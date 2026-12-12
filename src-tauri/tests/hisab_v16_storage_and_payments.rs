use hisab_desktop_lib::{
    backup,
    cloud::secrets::MemorySecretStore,
    db,
    models::{CreateCustomerInput, CreatePaymentInput, DateRangeFilter, ReverseTransactionInput, TransactionFilter, UpdatePaymentInput},
    services::{analytics, customers, engine, ledger, system_health},
    state::AppState,
};
use rusqlite::{params, Connection};
use std::{path::Path, sync::Arc};

fn state(path: &Path) -> AppState {
    AppState::initialize_with_secrets(path.to_owned(), Arc::new(MemorySecretStore::new())).unwrap()
}

#[test]
fn v15_party_history_parity_failed_migration_rollback_and_legacy_restore() {
    let workspace = tempfile::tempdir().unwrap();
    let app = state(workspace.path());
    let (legacy_backup, old) = app.with_conn(|conn| {
        conn.execute_batch(include_str!("fixtures/drop_v17_performance_objects.sql"))?;
        conn.execute_batch("DROP TRIGGER payment_rollup_insert; DROP TRIGGER payment_rollup_delete;
            DROP TRIGGER payment_rollup_update; DROP TABLE payment_daily_rollups;
            DROP TABLE historical_party_daily_summaries; DELETE FROM schema_migrations WHERE version >= 16;")?;
        conn.execute_batch(include_str!("../migrations/010_hisab_simplified_ledger_maintenance.sql"))?;
        // Insert one party per day, with deliberate cross-party and adjustment values.
        conn.execute_batch("INSERT INTO historical_party_daily_summaries VALUES
            ('uuid-1','acct-a','Party A','2023-01-01',1672511400000,301,40,99,10,21,5,'created-a','updated-a'),
            ('uuid-2','acct-a','Party A','2023-01-02',1672597800000,108,70,301,80,1,6,'created-b','updated-b'),
            ('uuid-3','acct-b','Party B','2023-01-01',1672511400000,301,80,27,44,4,2,'created-c','updated-c');")?;
        let old = party_rows(conn)?;
        let before = backup::create_backup(conn, &app.paths, None, "legacy-v15")?;
        // A conflicting table forces failure after the history rows are copied.
        conn.execute_batch("CREATE TABLE payment_daily_rollups(unused INTEGER)")?;
        assert!(db::run_migrations(conn, &app.paths.db_path, &app.paths.backups_dir).is_err());
        assert_eq!(version(conn)?, 15);
        assert_eq!(party_rows(conn)?, old);
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM historical_party_daily_summaries WHERE id LIKE 'uuid-%'", [], |r| r.get::<_, i64>(0))?, 3);
        assert_eq!(conn.query_row("PRAGMA foreign_keys", [], |r| r.get::<_, i64>(0))?, 1);
        conn.execute_batch("DROP TABLE payment_daily_rollups")?;
        assert_eq!(db::run_migrations(conn, &app.paths.db_path, &app.paths.backups_dir)?, db::SCHEMA_VERSION);
        assert_eq!(party_rows(conn)?, old);
        let primary: i64 = conn.query_row("SELECT wr FROM pragma_table_list('historical_party_daily_summaries')", [], |r| r.get(0))?;
        assert_eq!(primary, 1);
        assert!(db::verify_foreign_keys(conn)?);
        db::verify_db_integrity(conn)?;
        Ok((before.path, old))
    }).unwrap();

    let isolated = tempfile::tempdir().unwrap();
    let recovered = state(isolated.path());
    recovered.restore_from_backup_folder(Path::new(&legacy_backup)).unwrap();
    recovered.with_conn(|conn| {
        assert_eq!(version(conn)?, db::SCHEMA_VERSION);
        assert_eq!(party_rows(conn)?, old);
        Ok(())
    }).unwrap();
}

fn version(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |row| row.get(0))
}

fn party_rows(conn: &Connection) -> rusqlite::Result<Vec<Vec<rusqlite::types::Value>>> {
    let mut stmt = conn.prepare(
        "SELECT customer_id, customer_name, summary_date, summary_date_epoch_ms,
                sales_sent_amount_paise, products_received_amount_paise, payments_received_paise,
                payments_given_paise, adj_receivable_paise, adj_payable_paise, created_at, updated_at
         FROM historical_party_daily_summaries ORDER BY customer_id, summary_date",
    )?;
    let rows = stmt.query_map([], |row| (0..12).map(|i| row.get(i)).collect())?.collect();
    rows
}

#[test]
fn payment_rollup_reconciles_post_edit_reverse_delete_and_restore() {
    let root = tempfile::tempdir().unwrap();
    let app = state(root.path());
    let party = app.with_conn(|conn| customers::create_customer(conn, CreateCustomerInput {
        name: "V16 QA Party".into(), phone: None, business_name: None, gst_number: None, address: None,
        notes: None, opening_balance_paise: Some(40_000), opening_date: Some("2024-01-01".into()),
    })).unwrap();
    let filter = TransactionFilter { include_reversed: Some(false), ..Default::default() };
    let oracle = |app: &AppState, expected: (i64, i64, i64)| app.with_conn(|conn| {
        let assert_result = |f: &TransactionFilter, (count, receipts, given)| -> hisab_desktop_lib::error::AppResult<()> {
            let result = ledger::list_payments_with_summary(conn, f)?;
            assert_eq!((result.total, result.summary.total_receipts_paise, result.summary.total_disbursements_paise), (count, receipts, given));
            Ok(())
        };
        assert_result(&filter, expected)?;
        // A party filter must read the live transactions, even when the global result is identical.
        assert_result(&TransactionFilter { customer_id: Some(party.id.clone()), ..filter.clone() }, expected)?;
        let dashboard = analytics::get_dashboard_stats(conn, &DateRangeFilter::default())?;
        assert_eq!((dashboard.payments_received_paise, dashboard.payments_given_paise), (expected.1, expected.2));
        let health = system_health::get_system_health_summary(conn, &app.paths)?;
        let sql_count = conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get::<_, i64>(0))?;
        assert_eq!(health.transaction_count, sql_count);
        let (dr, cr) = conn.query_row(
            "SELECT COALESCE(SUM(debit_paise),0), COALESCE(SUM(credit_paise),0) FROM journal_lines",
            [], |r| Ok((r.get::<_,i64>(0)?, r.get::<_,i64>(1)?)),
        )?;
        assert_eq!(dr, cr);
        Ok(())
    }).unwrap();

    oracle(&app,(0,0,0));
    let (payment, original) = app.with_conn(|conn| {
        let (payment, _) = ledger::create_payment(conn, CreatePaymentInput {
            customer_id: party.id.clone(), payment_type: "received".into(), payment_method: "upi".into(),
            amount_paise: 7_198, reference_no: "v16-orig-ref".into(), date: Some("2026-05-02".into()),
            notes: Some("old marker".into()), receipt_attachment_id: None, idempotency_key: "v16-rollup-create".into(),
            allow_duplicate:false,
        })?;
        let original = backup::create_backup(conn, &app.paths, None, "before-edit")?;
        Ok((payment, original))
    }).unwrap();
    oracle(&app,(1,7_198,0));

    app.with_conn(|conn| {
        ledger::update_payment(conn, UpdatePaymentInput {
            tx_id: payment.id.clone(), expected_revision: payment.revision, customer_id: party.id.clone(),
            payment_type: "paid".into(), payment_method: "bank".into(), amount_paise: 3_505,
            date: Some("2026-05-04".into()), reference_no: "v16-edit-ref".into(),
            notes: Some("updated marker".into()), receipt_attachment_id: None, allow_duplicate: false,
        })?;
        for (day, method, direction, expected) in [
            ("2026-05-02", "upi", "payment_received", 0),
            ("2026-05-04", "bank", "payment_given", 3_505),
        ] {
            let filtered = TransactionFilter {
                start_date: Some(day.to_owned()), end_date: Some(day.to_owned()), payment_method: Some(method.into()),
                transaction_type: Some(direction.into()), ..filter.clone()
            };
            let result = ledger::list_payments_with_summary(conn, &filtered)?;
            assert_eq!(result.summary.total_disbursements_paise, expected);
            assert_eq!(result.total, i64::from(expected > 0));
        }
        Ok(())
    }).unwrap();
    oracle(&app,(1,0,3_505));

    app.with_conn(|conn| {
        engine::reverse_transaction(conn, ReverseTransactionInput {
            original_tx_id: payment.id, reason: "v16 QA reversal".into(),
            date: Some("2026-05-05".into()), idempotency_key: "v16-rollup-reversal".into(),
        })?;
        Ok(())
    }).unwrap();
    oracle(&app,(0,0,0));
    app.restore_from_backup_folder(Path::new(&original.path)).unwrap();
    oracle(&app,(1,7_198,0));

    // Test the delete trigger (same primitive used by cleanup) inside a
    // rolled-back transaction so no customer or journal records are changed.
    app.with_conn(|conn| {
        let tx = conn.transaction()?;
        assert_eq!(tx.execute("DELETE FROM transactions WHERE reference_no=?1", params!["v16-orig-ref"])?, 1);
        assert_eq!(ledger::list_payments_with_summary(&tx, &filter)?.total, 0);
        assert_eq!(analytics::get_dashboard_stats(&tx, &DateRangeFilter::default())?.payments_received_paise, 0);
        let system = system_health::get_system_health_summary(&tx, &app.paths)?;
        assert_eq!(system.transaction_count, 1, "Only the opening row remains inside the transaction");
        tx.rollback()?;
        Ok(())
    }).unwrap();
    oracle(&app,(1,7_198,0));
}

#[test]
fn v17_upgrade_rolls_back_derived_objects_and_restores_v16_exactly() {
    let workspace = tempfile::tempdir().unwrap();
    let app = state(workspace.path());
    let period = DateRangeFilter {
        start_date: Some("2026-05-02".into()), end_date: Some("2026-05-02".into())
    };
    let legacy = app.with_conn(|conn| {
        let party = customers::create_customer(conn, CreateCustomerInput {
            name: "V17 migration fixture".into(), phone: None, business_name: None,
            gst_number: None, address: None, notes: None, opening_balance_paise: None,
            opening_date: None,
        })?;
        let (payment, _) = ledger::create_payment(conn, CreatePaymentInput {
            customer_id: party.id, payment_type: "received".into(), payment_method: "cash".into(),
            amount_paise: 5011, reference_no: "migration-proof".into(), date: Some("2026-05-02".into()),
            notes: None, receipt_attachment_id: None, idempotency_key: "v17-test-proof".into(),
            allow_duplicate: false,
        })?;
        conn.execute_batch(include_str!("fixtures/drop_v17_performance_objects.sql"))?;
        conn.execute("DELETE FROM schema_migrations WHERE version >= 17", [])?;
        let backup = backup::create_backup(conn, &app.paths, None, "v16-migration-proof")?;
        conn.execute("CREATE TABLE dashboard_daily_totals (obstruction INTEGER)", [])?;
        assert!(db::run_migrations(conn, &app.paths.db_path, &app.paths.backups_dir).is_err());
        assert_eq!(version(conn)?, 16);
        let derived: i64 = conn.query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE name IN ('idx_tx_items_name_tx', 'idx_tx_active_sale_search_total', 'dashboard_posting_values')",
            [], |r| r.get(0),
        )?;
        assert_eq!(derived, 0);
        assert_eq!(conn.query_row("SELECT amount_paise FROM transactions WHERE id=?1", [&payment.id], |r| r.get::<_,i64>(0))?, 5011);
        conn.execute("DROP TABLE dashboard_daily_totals", [])?;
        assert_eq!(db::run_migrations(conn, &app.paths.db_path, &app.paths.backups_dir)?, db::SCHEMA_VERSION);
        assert_eq!(analytics::get_dashboard_stats(conn, &period)?.payments_received_paise, 5011);
        assert_eq!(system_health::get_system_health_summary(conn, &app.paths)?.transaction_count, 1);
        Ok(backup.path)
    }).unwrap();

    let replacement = tempfile::tempdir().unwrap();
    let restored = state(replacement.path());
    restored.restore_from_backup_folder(Path::new(&legacy)).unwrap();
    restored.with_conn(|conn| {
        assert_eq!(version(conn)?, db::SCHEMA_VERSION);
        assert_eq!(analytics::get_dashboard_stats(conn, &period)?.payments_received_paise, 5011);
        assert_eq!(system_health::get_system_health_summary(conn, &restored.paths)?.transaction_count, 1);
        assert!(db::verify_foreign_keys(conn)?);
        Ok(())
    }).unwrap();
}

#[test]
#[ignore = "requires the captured isolated 3M-row campaign snapshot"]
fn v16_identical_snapshot_payment_and_storage_profile() {
    use std::{fs, time::Instant};
    let snapshot = std::path::PathBuf::from(std::env::var_os("HISAB_V15_QA_SNAPSHOT").unwrap());
    // Check signature and data shape before copying. The source is never mutated.
    let source = Connection::open_with_flags(&snapshot, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    assert_eq!(version(&source).unwrap(), 15);
    assert_eq!(source.query_row("SELECT COUNT(*) FROM customers WHERE name LIKE 'Optimization party %'", [], |r| r.get::<_,i64>(0)).unwrap(),1250);
    assert_eq!(source.query_row("SELECT COUNT(*) FROM transactions WHERE id GLOB 'sc-????????'", [], |r| r.get::<_,i64>(0)).unwrap(),3_000_000);
    drop(source);
    assert_eq!(fs::metadata(snapshot.with_file_name("hisab.db-wal")).map(|m|m.len()).unwrap_or(0), 0);

    let root = tempfile::tempdir().unwrap();
    let paths = db::DbPaths::from_data_dir(root.path().to_owned()).unwrap();
    fs::copy(snapshot, &paths.db_path).unwrap();
    let mut conn = db::open_existing_connection(&paths.db_path).unwrap();
    let tx = conn.transaction().unwrap();
    {
        let mut stmt = tx.prepare_cached(
            "INSERT INTO historical_party_daily_summaries VALUES (?1,?2,?3,?4,?5,50000,12000,23456,3000,10,30,'created','updated')",
        ).unwrap();
        let day = chrono::NaiveDate::from_ymd_opt(2001, 1, 1).unwrap();
        for i in 0..50_000 {
            let date = (day + chrono::Duration::days(i / 1250)).to_string();
            stmt.execute(params![
                format!("fixture-old-uuid-{i:018}"),
                format!("synthetic-party-{:024}", i%1250),
                format!("QA party {}", i%1250),
                date,
                hisab_desktop_lib::services::ist_start_of_day_epoch_ms(&date).unwrap()
            ]).unwrap();
        }
    }
    tx.commit().unwrap();

    let measure = |label: &str, mut run: Box<dyn FnMut() -> (i64,i64,i64) + '_>| {
        let mut times = Vec::new();
        for _ in 0..11 {
            let now = Instant::now();
            assert_eq!(run(), (1_000_000, 25_000_000_000, 0));
            times.push(now.elapsed().as_secs_f64()*1000.0);
        }
        times.sort_unstable_by(f64::total_cmp);
        println!("{label} n=11 p50={:.3} p95={:.3} max={:.3} ms",times[5],times[10],times[10]);
    };
    let party_bytes = |c: &Connection| c.query_row(
        "SELECT SUM(pgsize) FROM dbstat WHERE name='historical_party_daily_summaries'
             OR name='idx_hparty_cust_date' OR name GLOB 'sqlite_autoindex_historical_party_daily_summaries_*'",
        [], |r| r.get::<_,i64>(0),
    ).unwrap();
    let old_size = party_bytes(&conn);
    measure("v15 raw active totals",Box::new(|| conn.query_row(
        "SELECT COUNT(*), COALESCE(SUM(CASE
          WHEN category='PAYMENT' AND transaction_type='received' THEN amount_paise
          WHEN category='SALE' AND transaction_type='sent' THEN paid_amount_paise ELSE 0 END),0),
          COALESCE(SUM(CASE WHEN category='PAYMENT' AND transaction_type IN ('paid','sent') THEN amount_paise
          WHEN category='SALE' AND transaction_type='received' THEN paid_amount_paise ELSE 0 END),0)
         FROM transactions INDEXED BY idx_tx_active_payments_view
         WHERE is_reversed=0 AND doc_kind!='REVERSAL' AND
         (category='PAYMENT' OR (category='SALE' AND paid_amount_paise>0))",
        [], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?)),
    ).unwrap()));

    let started=Instant::now();
    assert_eq!(db::run_migrations(&mut conn, &paths.db_path, &paths.backups_dir).unwrap(), db::SCHEMA_VERSION);
    let rollup_size = conn.query_row("SELECT SUM(pgsize) FROM dbstat WHERE name='payment_daily_rollups'",[],|r|r.get::<_,i64>(0)).unwrap();
    let parity: (i64,i64) = conn.query_row(
        "SELECT COUNT(*), SUM(sales_sent_amount_paise+products_received_amount_paise+payments_received_paise+
            payments_given_paise+adj_receivable_paise+adj_payable_paise) FROM historical_party_daily_summaries",
        [], |row| Ok((row.get(0)?,row.get(1)?)),
    ).unwrap();
    assert_eq!(parity, (50_000,50_000 * (50000+12000+23456+3000+10+30)));
    println!("latest migration_ms={} party_old_bytes={old_size} party_new_bytes={} rollup_bytes={rollup_size}",started.elapsed().as_millis(),party_bytes(&conn));
    measure("current rollup plus first page",Box::new(|| {
        let response=ledger::list_payments_with_summary(&conn,&TransactionFilter {
            include_reversed: Some(false), limit: Some(50), ..Default::default()
        }).unwrap();
        assert_eq!(response.data.len(),50);
        (response.total,response.summary.total_receipts_paise,response.summary.total_disbursements_paise)
    }));
    assert!(db::verify_foreign_keys(&conn).unwrap());
}
