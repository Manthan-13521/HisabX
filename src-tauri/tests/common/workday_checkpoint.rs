use super::{CompactShadowOracle, DayAccum};
use chrono::{Datelike, Duration, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs, path::Path};

pub(super) const LEGACY_COMMITTED: usize = 2039;
pub(super) const LEGACY_RESTARTED: usize = LEGACY_COMMITTED - 1;
pub(super) const FISCAL: [(usize, i32); 5] =
    [(366, 1), (1827, 5), (3653, 10), (5479, 15), (7305, 20)];
const CLEANUPS: [(usize, &str); 3] = [
    (1827, "2010-04-01"),
    (3653, "2015-04-01"),
    (5479, "2020-04-01"),
];

fn date(offset: usize) -> NaiveDate {
    NaiveDate::from_ymd_opt(2007, 4, 1).unwrap() + Duration::days(offset as i64)
}

#[derive(Debug, PartialEq, Eq)]
struct Posting {
    party: usize,
    date: String,
    category: String,
    direction: String,
    amount: i64,
    paid: i64,
    reversed: bool,
}

pub(super) struct Replay {
    pub oracle: CompactShadowOracle,
    pub weekdays: usize,
    pub posted: i64,
    pub deleted: i64,
    pub expense_count: usize,
    pub reversals: i64,
    live: HashMap<String, Posting>,
    expenses: HashMap<String, (String, bool)>,
    audit: Vec<(String, Option<String>, Option<String>, i64, i64)>,
}

impl Replay {
    // Generate expectations from dates and inputs. Database identifiers are used only
    // to associate the deterministic party numbers with their opaque application IDs.
    pub fn from_schedule(ids: &[String], days: usize, fiscal_day: usize) -> Self {
        let mut result = Self {
            oracle: CompactShadowOracle::default(),
            weekdays: 0,
            posted: 0,
            deleted: 0,
            expense_count: 0,
            reversals: 0,
            live: HashMap::new(),
            expenses: HashMap::new(),
            audit: Vec::new(),
        };
        let mut balances = [0i64; 1250];
        for (index, balance) in balances.iter_mut().enumerate() {
            *balance = match index % 20 {
                0 => 10_000,
                1 => -5_000,
                _ => 0,
            };
        }
        for offset in 0..days {
            let day = date(offset);
            let day_str = day.to_string();
            if day.weekday().number_from_monday() <= 5 {
                result.weekdays += 1;
                let mut amounts = DayAccum::default();
                for k in 0..200 {
                    let mut party = (offset * 17 + k) % 1245 + 5;
                    if offset >= 1827 && party == 10 {
                        party = 11;
                    }
                    let (category, direction, amount, paid, delta) = match k % 20 {
                        n @ 0..=10 => {
                            let freight = if k % 40 == 0 { 1_000 } else { 0 };
                            let paid = if n % 3 == 0 { 10_000 } else { 0 };
                            amounts.gross_sales += 20_000;
                            amounts.freight_recovered += i128::from(freight);
                            amounts.cogs += 12_000;
                            amounts.costed_lines += 1;
                            amounts.payments_received += i128::from(paid);
                            amounts.cash_inflows += i128::from(paid);
                            (
                                "SALE",
                                "sent",
                                20_000 + freight,
                                paid,
                                20_000 + freight - paid,
                            )
                        }
                        11 => {
                            amounts.products_received_total += 8_000;
                            ("SALE", "received", 8_000, 0, -8_000)
                        }
                        12 => {
                            amounts.products_received_total += 5_000;
                            amounts.sales_returns += 5_000;
                            amounts.cogs -= 3_000;
                            amounts.costed_lines += 1;
                            ("SALE", "received", 5_000, 0, -5_000)
                        }
                        19 => {
                            amounts.adjustments_income += 500;
                            ("ADJUSTMENT", "adjustment", 500, 0, 500)
                        }
                        _ => {
                            amounts.payments_received += 15_000;
                            amounts.cash_inflows += 15_000;
                            ("PAYMENT", "received", 15_000, 15_000, -15_000)
                        }
                    };
                    balances[party] += delta;
                    result.live.insert(
                        format!("c20-tx-{:09}", offset * 200 + k),
                        Posting {
                            party,
                            date: day_str.clone(),
                            category: category.into(),
                            direction: direction.into(),
                            amount,
                            paid,
                            reversed: false,
                        },
                    );
                }
                result.posted += 200;
                if offset % 2 == 0 {
                    let paid = offset % 4 == 0;
                    result
                        .expenses
                        .insert(format!("c20-exp-{offset:05}"), (day_str.clone(), paid));
                    result.expense_count += 1;
                    amounts.operating_expenses += 2_500;
                    if paid {
                        amounts.expense_payments += 2_500;
                        amounts.cash_outflows += 2_500;
                    }
                }
                if offset > 0 && offset % 365 == 0 {
                    result.reversals += 1;
                    result.posted += 2;
                    for (label, direction) in [("ed", "sent"), ("rev", "received")] {
                        result.live.insert(
                            format!("c20-{label}-{offset:05}"),
                            Posting {
                                party: 20,
                                date: day_str.clone(),
                                category: "SALE".into(),
                                direction: direction.into(),
                                amount: 6_000,
                                paid: 0,
                                reversed: true,
                            },
                        );
                    }
                }
                result.oracle.days.insert(day_str, amounts);
            }
            let boundary = offset + 1;
            if boundary > fiscal_day {
                continue;
            }
            if boundary == 1827 {
                let amount = balances[10];
                if amount != 0 {
                    let day = result.oracle.days.entry("2011-05-01".into()).or_default();
                    if amount > 0 {
                        day.payments_received += i128::from(amount);
                        day.cash_inflows += i128::from(amount);
                    } else {
                        day.payments_given -= i128::from(amount);
                        day.cash_outflows -= i128::from(amount);
                    }
                    balances[10] = 0;
                    result.posted += 1;
                }
                let deleted = result.remove_postings(|p| p.party == 10) + i64::from(amount != 0);
                result.deleted += i64::from(amount != 0);
                result.audit.push((
                    "PERMANENT_DELETE_CUSTOMER".into(),
                    None,
                    None,
                    deleted + 1,
                    0,
                ));
                result
                    .oracle
                    .deleted_customer_ids
                    .insert(ids[10].clone(), true);
            }
            if let Some((_, cutoff)) = CLEANUPS.iter().find(|(at, _)| *at == boundary) {
                let deleted = result.remove_postings(|p| p.date.as_str() < *cutoff);
                let before = result.expenses.len();
                result
                    .expenses
                    .retain(|_, (date, paid)| !*paid || date.as_str() >= *cutoff);
                let deleted_expenses = (before - result.expenses.len()) as i64;
                result.audit.push((
                    "DELETE_RECORDS_BEFORE_DATE".into(),
                    None,
                    Some((*cutoff).into()),
                    deleted + deleted_expenses,
                    0,
                ));
                for party in 15..20 {
                    let deleted = result.remove_postings(|p| p.party == party);
                    result.audit.push((
                        "RESET_CUSTOMER_WITH_BALANCE".into(),
                        Some(ids[party].clone()),
                        None,
                        deleted,
                        balances[party],
                    ));
                }
            }
        }
        result.oracle.customer_balances =
            ids.iter().cloned().zip(balances.map(i128::from)).collect();
        assert_eq!(result.posted, result.live.len() as i64 + result.deleted);
        result
    }

    fn remove_postings(&mut self, filter: impl Fn(&Posting) -> bool) -> i64 {
        let before = self.live.len();
        self.live.retain(|_, p| !filter(p));
        let deleted = (before - self.live.len()) as i64;
        self.deleted += deleted;
        deleted
    }

    pub fn verify(mut self, conn: &Connection, ids: &[String], tag: &str) -> Self {
        let active = self.live.len();
        let expense_count = self.expenses.len();
        let indices: HashMap<_, _> = ids
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();
        {
            let mut stmt = conn
                .prepare(
                    "SELECT idempotency_key, customer_id, substr(tx_date,1,10), category,
                        transaction_type, amount_paise, paid_amount_paise, is_reversed
                   FROM transactions WHERE category != 'OPENING'",
                )
                .unwrap();
            let mut rows = stmt.query([]).unwrap();
            while let Some(row) = rows.next().unwrap() {
                let key: String = row.get(0).unwrap();
                let customer: String = row.get(1).unwrap();
                let expected = self
                    .live
                    .remove(&key)
                    .unwrap_or_else(|| panic!("{tag}: unexpected posting {key}"));
                let actual = Posting {
                    party: indices[customer.as_str()],
                    date: row.get(2).unwrap(),
                    category: row.get(3).unwrap(),
                    direction: row.get(4).unwrap(),
                    amount: row.get(5).unwrap(),
                    paid: row.get(6).unwrap(),
                    reversed: row.get(7).unwrap(),
                };
                assert_eq!(actual, expected, "{tag}: posting {key}");
            }
        }
        assert!(
            self.live.is_empty(),
            "{tag}: {} missing postings",
            self.live.len()
        );
        {
            let mut stmt = conn
                .prepare(
                    "SELECT idempotency_key, substr(expense_date,1,10), is_paid, amount_paise
                 FROM expenses",
                )
                .unwrap();
            let mut rows = stmt.query([]).unwrap();
            while let Some(row) = rows.next().unwrap() {
                let key: String = row.get(0).unwrap();
                assert_eq!(
                    self.expenses.remove(&key),
                    Some((row.get(1).unwrap(), row.get(2).unwrap())),
                    "{tag}: expense {key}"
                );
                assert_eq!(row.get::<_, i64>(3).unwrap(), 2_500, "{tag}: expense {key}");
            }
        }
        assert!(self.expenses.is_empty(), "{tag}: missing expenses");
        let archive: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM statutory_archived_transactions",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(archive, 0, "{tag}: non-statutory fixture");
        let mut stmt = conn.prepare(
            "SELECT operation,target_party_id,cutoff_date,records_deleted,opening_balance_after_paise,
                    opening_balance_before_paise, records_protected, cleanup_generation, status
             FROM data_cleanup_audit ORDER BY cleanup_generation",
        ).unwrap();
        let mut rows = stmt.query([]).unwrap();
        for (i, expected) in self.audit.iter().enumerate() {
            let row = rows.next().unwrap().expect("missing cleanup audit");
            assert_eq!(
                &(
                    row.get(0).unwrap(),
                    row.get(1).unwrap(),
                    row.get(2).unwrap(),
                    row.get(3).unwrap(),
                    row.get(4).unwrap()
                ),
                expected,
                "{tag}: cleanup {}",
                i + 1
            );
            assert_eq!(row.get::<_, i64>(5).unwrap(), expected.4);
            assert_eq!(row.get::<_, i64>(6).unwrap(), 0);
            assert_eq!(row.get::<_, i64>(7).unwrap(), (i + 1) as i64);
            assert_eq!(row.get::<_, String>(8).unwrap(), "COMMITTED");
        }
        assert!(
            rows.next().unwrap().is_none(),
            "{tag}: unexpected cleanup audit"
        );
        for (id, &expected) in &self.oracle.customer_balances {
            if !self.oracle.deleted_customer_ids.contains_key(id) {
                let details =
                    hisab_desktop_lib::services::customers::get_customer_detail(conn, id).unwrap();
                assert_eq!(
                    i128::from(details.financials.current_balance_paise),
                    expected,
                    "{tag}: party {id}"
                );
            }
        }
        self.oracle.verify_checkpoint(conn, tag);
        eprintln!("WORKDAY_RECONCILED tag={tag} weekdays={} posted={} active={active} deleted={} archived={archive} expenses_posted={} expenses_active={expense_count} reversal_pairs={}",
            self.weekdays, self.posted, self.deleted, self.expense_count, self.reversals);
        self
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct RestartProof {
    pub pid: u32,
    pub log_start: u64,
    pub log_end: u64,
    pub abrupt: bool,
    pub startup_lines: Vec<String>,
}

// The old runner blocked on each verified reopen before the next launch. Validate
// the full PID/exit sequence through the interruption, not just total log counts.
pub(super) fn verify_legacy_log(path: &Path) -> String {
    let log = fs::read_to_string(path).unwrap();
    let mut runs = Vec::new();
    for line in log.lines() {
        if line.contains("Launching Hisab Desktop") {
            let pid = line
                .split_once(" pid=")
                .unwrap()
                .1
                .split_once(']')
                .unwrap()
                .0;
            runs.push((pid, false, false));
        } else if line.contains("Acquired single-instance lock")
            || line.contains("Clean application exit")
        {
            let (pid, acquired, closed) = runs.last_mut().expect("launch precedes lock and exit");
            assert!(
                line.contains(&format!(" pid={pid}]")),
                "startup log PID sequence"
            );
            if line.contains("Acquired single-instance lock") {
                assert!(!*acquired && !*closed);
                *acquired = true;
            } else {
                assert!(*acquired && !*closed);
                *closed = true;
            }
        }
    }
    assert_eq!(runs.len(), LEGACY_COMMITTED);
    for (index, &(pid, locked, exited)) in runs.iter().enumerate() {
        let boundary = index + 1;
        assert!(locked, "lock missing at day {boundary}, pid {pid}");
        assert_eq!(
            exited,
            !matches!(boundary, 366 | 1827 | LEGACY_COMMITTED),
            "exit status at day {boundary}, pid {pid}"
        );
    }
    assert_eq!(runs.last().unwrap().0, "7764");
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(log.as_bytes()))
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Counters {
    pub weekdays: usize,
    pub posted: i64,
    pub deleted: i64,
    pub reversals: i64,
}

pub(super) fn setup(conn: &Connection) {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS qa_workday_daily (
             day INTEGER PRIMARY KEY, counters TEXT NOT NULL, day_ledger TEXT NOT NULL,
             restart_proof TEXT
         );
         CREATE TABLE IF NOT EXISTS qa_workday_position (
             id INTEGER PRIMARY KEY CHECK (id=1), seed_day INTEGER NOT NULL,
             seed_restarted INTEGER NOT NULL, legacy_log_hash TEXT NOT NULL,
             fiscal_day INTEGER NOT NULL, balances TEXT NOT NULL, seed_ledger TEXT NOT NULL
         );",
    )
    .unwrap();
}

pub(super) fn committed_day(conn: &Connection) -> usize {
    let day: String = conn
        .query_row(
            "SELECT value FROM app_metadata WHERE key='qa_last_calendar_day'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    day.parse().unwrap()
}

pub(super) fn position(conn: &Connection) -> Option<(usize, usize)> {
    conn.query_row(
        "SELECT seed_day, fiscal_day FROM qa_workday_position WHERE id=1",
        [],
        |r| Ok((r.get::<_, i64>(0)? as usize, r.get::<_, i64>(1)? as usize)),
    )
    .optional()
    .unwrap()
}

pub(super) fn record_posting(
    conn: &Connection,
    day: usize,
    counters: &Counters,
    oracle: &CompactShadowOracle,
) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO qa_workday_daily(day,counters,day_ledger) VALUES(?1,?2,?3)",
        params![
            day as i64,
            serde_json::to_string(counters).unwrap(),
            serde_json::to_string(&oracle.days.get(&date(day - 1).to_string())).unwrap()
        ],
    )?;
    conn.execute(
        "UPDATE qa_workday_position SET balances=?1 WHERE id=1",
        [serde_json::to_string(&oracle.customer_balances).unwrap()],
    )?;
    Ok(())
}

pub(super) fn verify_posting(conn: &Connection, day: usize, fiscal_day: usize, replay: &Replay) {
    let (counters, daily, balances): (String, String, String) = conn.query_row(
        "SELECT d.counters,d.day_ledger,p.balances FROM qa_workday_daily d CROSS JOIN qa_workday_position p WHERE d.day=?1 AND p.id=1",
        [day as i64], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
    ).unwrap();
    let counters: Counters = serde_json::from_str(&counters).unwrap();
    // Cleanup counters are written before the fiscal work on a milestone day.
    if fiscal_day != day {
        assert_eq!(counters.deleted, replay.deleted);
    }
    assert_eq!(
        (counters.weekdays, counters.posted, counters.reversals),
        (replay.weekdays, replay.posted, replay.reversals)
    );
    assert_eq!(
        serde_json::from_str::<Option<DayAccum>>(&daily)
            .unwrap()
            .as_ref(),
        replay.oracle.days.get(&date(day - 1).to_string())
    );
    assert_eq!(
        serde_json::from_str::<HashMap<String, i128>>(&balances).unwrap(),
        replay.oracle.customer_balances
    );
}
