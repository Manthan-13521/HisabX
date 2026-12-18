//! Finance projections updated in the same SQLite transaction as the source rows.
use rusqlite::{types::Type, Connection, Row};

const PAISE_PER_PART: i64 = 1_000_000_000;

pub(crate) fn read_amount(row: &Row<'_>, column: usize) -> rusqlite::Result<i64> {
    let billions = i128::from(row.get::<_, i64>(column)?);
    let remainder = i128::from(row.get::<_, i64>(column + 1)?);
    i64::try_from(billions * i128::from(PAISE_PER_PART) + remainder).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Integer, Box::new(error))
    })
}

pub(crate) fn install(tx: &Connection) -> rusqlite::Result<()> {
    tx.execute_batch(include_str!(
        "../migrations/022_hisab_financial_daily_totals.sql"
    ))?;

    for (table, scope, update_columns) in [
        (
            "journal_lines",
            "line_id",
            "id, entry_id, account_id, debit_paise, credit_paise",
        ),
        ("journal_entries", "entry_id", "entry_date_epoch_ms"),
    ] {
        install_triggers(tx, table, update_columns, |row, sign| {
            format!(
                "INSERT INTO journal_daily_totals
                 SELECT day_ms, account_id,
                        {sign} * SUM(debit_paise / {PAISE_PER_PART}),
                        {sign} * SUM(debit_paise % {PAISE_PER_PART}),
                        {sign} * SUM(credit_paise / {PAISE_PER_PART}),
                        {sign} * SUM(credit_paise % {PAISE_PER_PART})
                 FROM journal_daily_contribution WHERE {scope} = {row}.id GROUP BY day_ms, account_id
                 ON CONFLICT(day_ms, account_id) DO UPDATE SET
                 debit_billions = debit_billions + excluded.debit_billions,
                 debit_remainder = debit_remainder + excluded.debit_remainder,
                 credit_billions = credit_billions + excluded.credit_billions,
                 credit_remainder = credit_remainder + excluded.credit_remainder;"
            )
        })?;
    }

    const MONEY: [&str; 5] = ["gross", "returns", "freight", "adjustments", "cost"];
    let columns = MONEY
        .iter()
        .flat_map(|amount| [format!("{amount}_billions"), format!("{amount}_remainder")])
        .chain(["costed_count".to_string(), "uncosted_count".to_string()]);
    let updates = columns
        .map(|name| format!("{name} = {name} + excluded.{name}"))
        .collect::<Vec<_>>()
        .join(", ");
    for (table, changes, columns) in [
        (
            "transactions",
            &[("pnl_posting_contribution", "transaction_id"), ("pnl_item_contribution", "transaction_id")][..],
            "id, tx_date_epoch_ms, is_reversed, doc_kind, category, transaction_type, received_kind, subtotal_paise, outward_freight_paise, amount_paise",
        ),
        (
            "transaction_items",
            &[("pnl_item_contribution", "item_id")][..],
            "id, transaction_id, direct_cost_paise, qty_milli",
        ),
    ] {
        install_triggers(tx, table, columns, |row, sign| {
            let sums = MONEY.iter().flat_map(|amount| [
                format!("{sign} * SUM({amount}_paise / {PAISE_PER_PART})"),
                format!("{sign} * SUM({amount}_paise % {PAISE_PER_PART})"),
            ]).chain([
                format!("{sign} * SUM(costed_count)"),
                format!("{sign} * SUM(uncosted_count)"),
            ]).collect::<Vec<_>>().join(", ");
            changes.iter().map(|(view, scope)| format!(
                "INSERT INTO pnl_daily_totals
                 SELECT day_ms, {sums} FROM {view} WHERE {scope} = {row}.id GROUP BY day_ms
                 ON CONFLICT(day_ms) DO UPDATE SET {updates};"
            )).collect::<Vec<_>>().join("\n")
        })?;
    }
    Ok(())
}

// Subtract before a parent delete, when its children can still be queried.
// SQLite's cascade runs after the parent is removed and its contribution view
// is then empty for the cascading child deletes.
fn install_triggers(
    tx: &Connection,
    table: &str,
    columns: &str,
    effect: impl Fn(&str, i32) -> String,
) -> rusqlite::Result<()> {
    let remove = effect("OLD", -1);
    let add = effect("NEW", 1);
    tx.execute_batch(&format!(
        "CREATE TRIGGER financial_{table}_delete BEFORE DELETE ON {table} BEGIN {remove} END;
         CREATE TRIGGER financial_{table}_insert AFTER INSERT ON {table} BEGIN {add} END;
         CREATE TRIGGER financial_{table}_update_before BEFORE UPDATE OF {columns} ON {table} BEGIN {remove} END;
         CREATE TRIGGER financial_{table}_update_after AFTER UPDATE OF {columns} ON {table} BEGIN {add} END;"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projections_follow_edits_cascades_and_rollback() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE journal_entries(id TEXT PRIMARY KEY, entry_date_epoch_ms INTEGER);
             CREATE TABLE journal_lines(id TEXT PRIMARY KEY,
                 entry_id TEXT REFERENCES journal_entries(id) ON DELETE CASCADE,
                 account_id TEXT, debit_paise INTEGER, credit_paise INTEGER);
             CREATE TABLE transactions(id TEXT PRIMARY KEY, tx_date_epoch_ms INTEGER,
                 is_reversed INTEGER, doc_kind TEXT, category TEXT, transaction_type TEXT,
                 received_kind TEXT, subtotal_paise INTEGER, outward_freight_paise INTEGER,
                 amount_paise INTEGER);
             CREATE TABLE transaction_items(id TEXT PRIMARY KEY,
                 transaction_id TEXT REFERENCES transactions(id) ON DELETE CASCADE,
                 direct_cost_paise INTEGER, qty_milli INTEGER);
             INSERT INTO journal_entries VALUES ('j', 0);
             INSERT INTO journal_lines VALUES ('d', 'j', 'a', 123, 0), ('c', 'j', 'b', 0, 123);
             INSERT INTO transactions VALUES ('s', 0, 0, 'SALE', 'SALE', 'sent', NULL, 123, 10, 133);
             INSERT INTO transaction_items VALUES ('s1', 's', 19, 1500), ('s2', 's', NULL, 1000);",
        ).unwrap();
        install(&conn).unwrap();

        let profit = || {
            conn.query_row(
                "SELECT SUM(gross_billions), SUM(gross_remainder),
                    SUM(freight_billions), SUM(freight_remainder),
                    SUM(cost_billions), SUM(cost_remainder),
                    SUM(costed_count), SUM(uncosted_count) FROM pnl_daily_totals",
                [],
                |r| {
                    Ok((
                        read_amount(r, 0)?,
                        read_amount(r, 2)?,
                        read_amount(r, 4)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, i64>(7)?,
                    ))
                },
            )
            .unwrap()
        };
        let journal = || {
            conn.query_row(
            "SELECT SUM(debit_billions), SUM(debit_remainder), SUM(credit_billions), SUM(credit_remainder) FROM journal_daily_totals", [],
            |r| Ok((read_amount(r, 0)?, read_amount(r, 2)?)),
        ).unwrap()
        };
        assert_eq!(profit(), (123, 10, 29, 1, 1));
        assert_eq!(journal(), (123, 123));

        conn.execute_batch(
            "UPDATE transactions SET tx_date_epoch_ms = 86400000 WHERE id = 's';
             UPDATE journal_entries SET entry_date_epoch_ms = 86400000 WHERE id = 'j';
             UPDATE transaction_items SET direct_cost_paise = 20 WHERE id = 's2';
             UPDATE journal_lines SET debit_paise = 137 WHERE id = 'd';
             UPDATE journal_lines SET credit_paise = 137 WHERE id = 'c';",
        )
        .unwrap();
        assert_eq!(profit(), (123, 10, 49, 2, 0));
        assert_eq!(journal(), (137, 137));
        let old_day: i64 = conn.query_row(
            "SELECT (SELECT SUM(gross_billions + gross_remainder + cost_billions + cost_remainder) FROM pnl_daily_totals WHERE day_ms < 0) +
                    (SELECT SUM(debit_billions + debit_remainder + credit_billions + credit_remainder) FROM journal_daily_totals WHERE day_ms < 0)",
            [], |r| r.get(0),
        ).unwrap();
        assert_eq!(old_day, 0);

        conn.execute_batch(
            "BEGIN;
             UPDATE transactions SET is_reversed = 1 WHERE id = 's';
             DELETE FROM journal_entries WHERE id = 'j';",
        )
        .unwrap();
        assert_eq!(profit(), (0, 0, 0, 0, 0));
        assert_eq!(journal(), (0, 0));
        conn.execute_batch("ROLLBACK").unwrap();
        assert_eq!(profit(), (123, 10, 49, 2, 0));
        assert_eq!(journal(), (137, 137));

        conn.execute_batch("DELETE FROM transactions; DELETE FROM journal_entries;")
            .unwrap();
        assert_eq!(profit(), (0, 0, 0, 0, 0));
        assert_eq!(journal(), (0, 0));

        // Amounts that individually fit in i64 can exceed it when totaled.
        conn.execute_batch(
            "INSERT INTO journal_entries VALUES ('big', 0);
             INSERT INTO journal_lines VALUES ('a', 'big', 'x', 5000000000000000000, 0),
                 ('b', 'big', 'x', 5000000000000000000, 0);
             INSERT INTO transactions VALUES ('cost', 0, 0, 'SALE', 'SALE', 'sent', NULL, 0, 0, 0);
             INSERT INTO transaction_items VALUES ('wide', 'cost', 5000000000000000000, 1000);",
        )
        .unwrap();
        let gross_parts: (i64, i64) = conn.query_row(
            "SELECT debit_billions, debit_remainder FROM journal_daily_totals WHERE account_id='x'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).unwrap();
        assert_eq!(gross_parts, (10_000_000_000, 0));
        assert_eq!(profit(), (0, 0, 5_000_000_000_000_000_000, 1, 0));
    }
}
