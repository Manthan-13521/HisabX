//! Durable projections maintained in the same transaction as their source rows.
use crate::error::AppResult;
use rusqlite::Connection;

const ACTIVE: &str = "is_reversed = 0 AND doc_kind != 'REVERSAL'";

const PARTY_FIELDS: &[(&str, &str)] = &[
    ("posting_count", "1"),
    ("sale_count", "CASE WHEN @.category = 'SALE' THEN 1 ELSE 0 END"),
    ("sent_count", "CASE WHEN @.category = 'SALE' AND @.transaction_type = 'sent' THEN 1 ELSE 0 END"),
    ("received_count", "CASE WHEN @.category = 'SALE' AND @.transaction_type = 'received' THEN 1 ELSE 0 END"),
    ("sent_paise", "CASE WHEN @.category = 'SALE' AND @.transaction_type = 'sent' THEN @.amount_paise ELSE 0 END"),
    ("received_paise", "CASE WHEN @.category = 'SALE' AND @.transaction_type = 'received' THEN @.amount_paise ELSE 0 END"),
    ("payment_in_paise", "CASE WHEN @.category = 'PAYMENT' AND @.transaction_type = 'received' THEN @.amount_paise WHEN @.category = 'SALE' AND @.transaction_type = 'sent' THEN @.paid_amount_paise ELSE 0 END"),
    ("payment_out_paise", "CASE WHEN @.category = 'PAYMENT' AND @.transaction_type IN ('paid', 'sent') THEN @.amount_paise WHEN @.category = 'SALE' AND @.transaction_type = 'received' THEN @.paid_amount_paise ELSE 0 END"),
    ("opening_paise", "CASE WHEN @.category = 'OPENING' AND @.doc_kind = 'OPENING_RECEIVABLE' THEN @.amount_paise WHEN @.category = 'OPENING' AND @.doc_kind = 'OPENING_PAYABLE' THEN -@.amount_paise ELSE 0 END"),
    ("adjustments_paise", "CASE WHEN @.category = 'ADJUSTMENT' AND @.doc_kind = 'ADJ_RECEIVABLE' THEN @.amount_paise WHEN @.category = 'ADJUSTMENT' AND @.doc_kind = 'ADJ_PAYABLE' THEN -@.amount_paise ELSE 0 END"),
];

fn party_parts(f: impl FnMut(&(&str, &str)) -> String) -> String {
    PARTY_FIELDS.iter().map(f).collect::<Vec<_>>().join(", ")
}

fn active_row(row: &str) -> String {
    format!("{row}.is_reversed = 0 AND {row}.doc_kind != 'REVERSAL'")
}

pub(crate) fn install(conn: &Connection) -> AppResult<()> {
    let columns = party_parts(|(name, _)| name.to_string());
    let definition = party_parts(|(name, _)| format!("{name} INTEGER NOT NULL"));
    let aggregate = party_parts(|(_, value)| format!("SUM({})", value.replace('@', "t")));
    conn.execute_batch(&format!(
        "CREATE TABLE customer_active_postings (
             customer_id TEXT PRIMARY KEY REFERENCES customers(id) ON DELETE CASCADE,
             {definition}
         ) STRICT, WITHOUT ROWID;
         INSERT INTO customer_active_postings(customer_id, {columns})
         SELECT t.customer_id, {aggregate}
         FROM transactions t INDEXED BY idx_tx_cust_date
         WHERE t.is_reversed = 0 AND t.doc_kind != 'REVERSAL' GROUP BY t.customer_id;

         CREATE TABLE register_search_terms (
             id INTEGER PRIMARY KEY,
             phrase TEXT NOT NULL UNIQUE,
             refs INTEGER NOT NULL CHECK(refs >= 0)
         ) STRICT;
         CREATE INDEX idx_sale_long_notes_search ON transactions(LOWER(notes))
         WHERE is_reversed = 0 AND doc_kind != 'REVERSAL' AND LENGTH(notes) > 64;"
    ))?;

    // Populate distinct phrases before installing FTS maintenance triggers. A
    // common note or item name occupies one trigram document regardless of use.
    for (table, column, predicate) in [
        ("transactions", "notes", ACTIVE),
        ("transactions", "reference_no", ACTIVE),
        ("transaction_items", "name", "1"),
    ] {
        conn.execute_batch(&format!(
            "INSERT INTO register_search_terms(phrase, refs)
             SELECT LOWER({column}), 1 FROM {table} WHERE {predicate} AND {column} <> ''
             ON CONFLICT(phrase) DO UPDATE SET refs = refs + 1;"
        ))?;
    }
    conn.execute_batch(
        "CREATE VIRTUAL TABLE register_search_trigram USING fts5(
             phrase, content='register_search_terms', content_rowid='id', tokenize='trigram', detail=none
         );
         INSERT INTO register_search_trigram(register_search_trigram) VALUES ('rebuild');
         CREATE TRIGGER register_search_terms_insert AFTER INSERT ON register_search_terms
         BEGIN
             INSERT INTO register_search_trigram(rowid, phrase) VALUES (NEW.id, NEW.phrase);
         END;
         CREATE TRIGGER register_search_terms_delete AFTER DELETE ON register_search_terms
         BEGIN
             INSERT INTO register_search_trigram(register_search_trigram,rowid,phrase)
             VALUES ('delete', OLD.id, OLD.phrase);
         END;"
    )?;

    let values = party_parts(|(_, value)| value.replace('@', "NEW"));
    let add_fields = party_parts(|(name, _)| format!("{name} = {name} + excluded.{name}"));
    let subtract_fields = party_parts(|(name, value)| format!("{name} = {name} - ({})", value.replace('@', "OLD")));
    let add_party = format!(
        "INSERT INTO customer_active_postings(customer_id, {columns})
         SELECT NEW.customer_id, {values} WHERE {}
         ON CONFLICT(customer_id) DO UPDATE SET {add_fields};",
         active_row("NEW")
    );
    let subtract_party = format!(
        "UPDATE customer_active_postings SET {subtract_fields} WHERE customer_id=OLD.customer_id AND {};",
        active_row("OLD")
    );
    conn.execute_batch(&format!(
        "CREATE TRIGGER customer_active_postings_insert AFTER INSERT ON transactions
         BEGIN {add_party} END;
         CREATE TRIGGER customer_active_postings_update
         AFTER UPDATE OF customer_id,category,transaction_type,doc_kind,amount_paise,paid_amount_paise,is_reversed ON transactions
         BEGIN {subtract_party} {add_party} END;
         CREATE TRIGGER customer_active_postings_delete AFTER DELETE ON transactions
         BEGIN {subtract_party} END;"
    ))?;
    for (table, column, is_transaction) in [
        ("transactions", "notes", true),
        ("transactions", "reference_no", true),
        ("transaction_items", "name", false),
    ] {
        let old = if is_transaction { active_row("OLD") } else { "1".into() };
        let new = if is_transaction { active_row("NEW") } else { "1".into() };
        let insert = format!(
            "INSERT INTO register_search_terms(phrase, refs)
             SELECT LOWER(NEW.{column}), 1 WHERE ({new}) AND NEW.{column} <> ''
             ON CONFLICT(phrase) DO UPDATE SET refs = refs + 1;"
        );
        let delete = format!(
            "UPDATE register_search_terms SET refs=refs-1 WHERE phrase=LOWER(OLD.{column}) AND ({old});
             DELETE FROM register_search_terms WHERE phrase=LOWER(OLD.{column}) AND refs=0;"
        );
        let update_columns = if is_transaction {
            format!("{column}, is_reversed, doc_kind")
        } else {
            column.to_string()
        };
        conn.execute_batch(&format!(
            "CREATE TRIGGER indexed_search_{table}_{column}_insert AFTER INSERT ON {table}
             BEGIN {insert} END;
             CREATE TRIGGER indexed_search_{table}_{column}_update AFTER UPDATE OF {update_columns} ON {table}
             WHEN LOWER(NEW.{column}) IS NOT LOWER(OLD.{column}) OR ({new}) IS NOT ({old})
             BEGIN {delete} {insert} END;
             CREATE TRIGGER indexed_search_{table}_{column}_delete AFTER DELETE ON {table}
             BEGIN {delete} END;"
        ))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{
        db::{self, DbPaths},
        models::{CreateCustomerInput, TransactionFilter},
        services::{customers, ledger},
    };
    use rusqlite::{params, Connection};

    fn party(conn: &mut Connection, name: &str) -> String {
        customers::create_customer(conn, CreateCustomerInput {
            name: name.into(), phone: None, business_name: None, gst_number: None, address: None,
            notes: None, opening_balance_paise: Some(0), opening_date: None,
        }).unwrap().id
    }

    #[test]
    fn indexed_search_preserves_wildcards_totals_partition_and_posting_order() {
        let temp = tempfile::tempdir().unwrap();
        let paths = DbPaths::from_data_dir(temp.path().join("profile")).unwrap();
        let mut conn = db::open_connection(&paths.db_path).unwrap();
        db::run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap();
        db::seed_defaults(&conn, "unused").unwrap();
        let alpha = party(&mut conn, "Alpha Šhop");
        let beta = party(&mut conn, "Other party");
        let insert = |conn: &Connection, id: &str, party: &str, rank: i64, dir: &str, notes: &str, reference: &str| {
            conn.execute(
                "INSERT INTO transactions(id,customer_id,tx_date,tx_date_epoch_ms,category,transaction_type,
                    amount_paise,paid_amount_paise,notes,reference_no,created_at,updated_at)
                 VALUES (?1,?2,'2026-04-01',?3,'SALE',?4,105,19,?5,?6,'2026-04-01','2026-04-01')",
                params![id,party,rank,dir,notes,reference],
            ).unwrap();
        };
        for id in 0..64 {
            insert(&conn, &format!("alpha-{id:02}"), &alpha, id/2, "sent", if id < 2 { "Alpha wrench" } else { "" }, "");
        }
        insert(&conn, "beta-note", &beta, 51, "sent", &format!("{} alpha Šhop", "a".repeat(65)), "");
        insert(&conn, "beta-reference", &beta, 53, "received", "", "ALPHA#19");
        insert(&conn, "beta-item", &beta, 55, "received", "", "");
        insert(&conn, "beta-unrelated", &beta, 56, "sent", "unrelated", "");
        conn.execute("UPDATE transactions SET amount_paise=18 WHERE id='alpha-04'", []).unwrap();
        conn.execute("UPDATE transactions SET amount_paise=912 WHERE id='beta-item'", []).unwrap();
        conn.execute(
            "INSERT INTO transaction_items(transaction_id,name,qty_milli,price_paise)
             VALUES ('beta-item','Alpha Šhop spare',1000,105),('beta-item','Alpha wrench',1000,105)",
            [],
        ).unwrap();
        let verify = |conn: &Connection| {
            for term in ["alpha", "Alp_a", "alpha%shop", "Šhop", "šhop", "#19", "a", "%", "missing!"] {
                let payment_filter = TransactionFilter {
                    category: Some("PAYMENT_OR_INLINE".into()), include_reversed: Some(false),
                    search: Some(term.into()), limit: Some(200), ..Default::default()
                };
                let oracle = ledger::list_transactions(conn, &payment_filter).unwrap();
                let payments = ledger::list_payments_with_summary(conn, &payment_filter).unwrap();
                let exported = ledger::payments_register_for_export(conn, &payment_filter).unwrap();
                let ids = |rows: &[crate::models::TransactionRecord]| rows.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
                assert_eq!(ids(&payments.data), ids(&oracle.data), "{term}");
                assert_eq!(ids(&exported.data), ids(&oracle.data), "{term}");
                for (sort_by, dir) in [(None, "asc"), (None, "desc"), (Some("amount"), "asc"), (Some("amount"), "desc")] {
                    let filter = TransactionFilter {
                        category: Some("SALE".into()), include_reversed: Some(false),
                        search: Some(term.into()), sort_by: sort_by.map(str::to_owned),
                        sort_dir: Some(dir.into()), limit: Some(5),
                        ..Default::default()
                    };
                    for direction in ["sent", "received"] {
                        let scoped = TransactionFilter {
                            transaction_type: Some(direction.into()), ..filter.clone()
                        };
                        let register = ledger::list_sales_register(conn, &scoped).unwrap();
                        let export = ledger::sales_register_for_export(conn, &scoped).unwrap();
                        let expected = ledger::list_transactions(conn, &TransactionFilter {
                            limit: Some(200), ..scoped
                        }).unwrap();
                        assert_eq!(export.total, expected.total);
                        assert_eq!(register.total, expected.total);
                        assert_eq!(ids(&export.data), ids(&expected.data));
                        assert_eq!(ids(&register.data), ids(&expected.data[..expected.data.len().min(5)]));
                        assert_eq!(export.sent_total_paise + export.received_total_paise,
                            expected.data.iter().map(|t| t.amount_paise).sum::<i64>());
                    }
                    let global = ledger::list_sales_register(conn, &filter).unwrap();
                    let page = ledger::list_transactions(conn, &filter).unwrap();
                    let all = ledger::list_transactions(conn, &TransactionFilter { limit: Some(200), ..filter }).unwrap();
                    let ids = |rows: &[crate::models::TransactionRecord]| rows.iter().map(|t| t.id.clone()).collect::<Vec<_>>();
                    assert_eq!(global.total, all.total, "{term} {dir}");
                    assert_eq!(ids(&global.data), ids(&page.data), "{term} {dir}");
                    assert_eq!(global.sent_total_paise, all.data.iter().filter(|t| t.transaction_type=="sent").map(|t| t.amount_paise).sum::<i64>(), "{term}");
                    assert_eq!(global.received_total_paise, all.data.iter().filter(|t| t.transaction_type=="received").map(|t| t.amount_paise).sum::<i64>(), "{term}");
                }
            }
            for party in [&alpha, &beta] {
                let (detail, count) = customers::get_customer_workspace_detail(conn, party).unwrap();
                let baseline = customers::compute_customer_financials(conn, party).unwrap();
                assert_eq!(serde_json::to_value(detail.financials).unwrap(), serde_json::to_value(baseline).unwrap());
                let ledger = ledger::list_transactions(conn, &TransactionFilter {
                    customer_id: Some(party.clone()), include_reversed: Some(false), ..Default::default()
                }).unwrap();
                assert_eq!(count, ledger.total);
            }
        };
        verify(&conn);
        {
            let tx = conn.transaction().unwrap();
            tx.execute("UPDATE transactions SET customer_id=?1, amount_paise=409, is_reversed=1 WHERE id='alpha-00'", [&beta]).unwrap();
            tx.execute("UPDATE transaction_items SET name='No longer a match' WHERE transaction_id='beta-item'", []).unwrap();
            verify(&tx);
            tx.rollback().unwrap();
        }
        verify(&conn);
        conn.execute("DELETE FROM transactions WHERE id='beta-item'", []).unwrap();
        conn.execute("UPDATE transactions SET notes='Alpha moved', customer_id=?1, amount_paise=240 WHERE id='beta-unrelated'", [&alpha]).unwrap();
        verify(&conn);
        conn.execute("INSERT INTO register_search_trigram(register_search_trigram,rank) VALUES ('integrity-check',1)", []).unwrap();
        assert!(db::verify_foreign_keys(&conn).unwrap());
    }
}
