use crate::{
    auth, backup,
    cloud::secrets::MemorySecretStore,
    db::{self, DbPaths},
    error::AppResult,
    models::{CreateCustomerInput, PostSaleInput, SaleItemInput, UpdateSaleInput},
    restore_fault_tests::{populated, snapshot},
    services::{
        accounting, customers,
        data_management::{
            execute_cleanup, expected_confirmation_phrase, get_cleanup_generation, preview_cleanup,
            CleanupExecuteRequest, CleanupPreviewRequest,
        },
        engine,
    },
    state::AppState,
    storage,
};
use rusqlite::Connection;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

const FIXTURE_ENV: &str = "HISAB_CRASH_TEST_FIXTURE";
const STOP_ENV: &str = "HISAB_CRASH_TEST_STOP";
const FIXTURE_KIND: &str = "hisab-process-crash-fixture";
const PIN: &str = "Synthetic-qa-pin-61!";
const BASE_SALE: &str = "crash-fixture-original-sale";
const NEW_SALE: &str = "crash-fixture-new-sale";
const DELETE_SALE: &str = "crash-fixture-deletion-sale";

fn at(point: &str) -> bool {
    std::env::var(STOP_ENV).as_deref() == Ok(point)
}

pub(super) fn before_commit(point: &str, conn: &Connection) -> AppResult<()> {
    if at(point) {
        conn.cache_flush()?;
        pause_at(point)?;
    }
    Ok(())
}

pub(super) fn pause_at(point: &str) -> AppResult<()> {
    if at(point) {
        let root = PathBuf::from(std::env::var_os(FIXTURE_ENV).unwrap());
        fs::write(root.join("ready.tmp"), point)?;
        fs::rename(root.join("ready.tmp"), root.join("ready"))?;
        loop {
            thread::park();
        }
    }
    Ok(())
}

fn open(root: &Path) -> AppState {
    AppState::initialize_with_secrets(root.to_owned(), Arc::new(MemorySecretStore::new())).unwrap()
}

struct CrashChild(Child);

impl Drop for CrashChild {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn interrupt(root: &Path, point: &str) {
    fs::write(root.join("fixture-kind"), FIXTURE_KIND).unwrap();
    let log = fs::File::create(root.join("child.log")).unwrap();
    let start = Instant::now();
    let mut child = CrashChild(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "crash_recovery_tests::isolated_crash_child",
                "--nocapture",
            ])
            .env("HISAB_FAIL_CLOSED_ISOLATION", "1")
            .env(FIXTURE_ENV, root)
            .env(STOP_ENV, point)
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap(),
    );
    let marker = root.join("ready");
    while !marker.exists() {
        assert!(
            child.0.try_wait().unwrap().is_none() && start.elapsed() < Duration::from_secs(45),
            "{point} did not reach its interruption point: {}",
            fs::read_to_string(root.join("child.log")).unwrap()
        );
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(fs::read_to_string(marker).unwrap(), point);
    let wal_bytes = fs::metadata(root.join("live/data/hisab.db-wal"))
        .map(|m| m.len())
        .unwrap_or(0);
    if point.ends_with("-before-commit") {
        assert!(
            wal_bytes > 32,
            "{point} did not spill database pages to the WAL"
        );
    }
    child.0.kill().unwrap();
    assert!(!child.0.wait().unwrap().success());
    println!(
        "{point}: hard kill at {} ms, WAL {wal_bytes} bytes",
        start.elapsed().as_millis()
    );
}

fn item(amount: i64) -> SaleItemInput {
    SaleItemInput {
        product_id: None,
        name: "Synthetic crash fixture item".into(),
        unit: "Pcs".into(),
        qty_milli: 1000,
        price_paise: amount,
        discount_paise: 0,
        tax_bps: 0,
        hsn_code: String::new(),
        direct_cost_paise: Some(0),
    }
}

fn customer(conn: &mut Connection, name: &str) -> AppResult<String> {
    Ok(customers::create_customer(
        conn,
        CreateCustomerInput {
            name: name.into(),
            phone: None,
            business_name: None,
            gst_number: None,
            address: None,
            notes: None,
            opening_balance_paise: None,
            opening_date: None,
        },
    )?
    .id)
}

fn sale(customer_id: String, amount: i64, key: &str) -> PostSaleInput {
    PostSaleInput {
        customer_id,
        sale_type: "sent".into(),
        items: vec![item(amount)],
        transportation_cost_paise: 0,
        bill_discount_paise: 0,
        cgst_paise: 0,
        sgst_paise: 0,
        igst_paise: 0,
        paid_amount_paise: 0,
        payment_method: None,
        reference_no: key.into(),
        date: Some("2025-03-10".into()),
        receipt_attachment_id: None,
        idempotency_key: key.into(),
        notes: String::new(),
    }
}

fn original_sale(conn: &Connection) -> rusqlite::Result<(String, String)> {
    conn.query_row(
        "SELECT id, customer_id FROM transactions WHERE idempotency_key = ?1",
        [BASE_SALE],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
}

fn edit(conn: &Connection) -> AppResult<UpdateSaleInput> {
    let (tx_id, customer_id) = original_sale(conn)?;
    Ok(UpdateSaleInput {
        tx_id,
        expected_revision: 1,
        customer_id,
        sale_type: "sent".into(),
        items: vec![item(1700)],
        transportation_cost_paise: 0,
        bill_discount_paise: 0,
        cgst_paise: 0,
        sgst_paise: 0,
        igst_paise: 0,
        reference_no: BASE_SALE.into(),
        date: Some("2025-03-10".into()),
        receipt_attachment_id: None,
        notes: String::new(),
    })
}

fn cleanup_request(conn: &mut Connection) -> AppResult<(String, CleanupExecuteRequest)> {
    let (account_id, id): (String, String) = conn.query_row(
        "SELECT a.id, c.id FROM auth_account a CROSS JOIN customers c
         WHERE c.name = 'Synthetic deletion target'",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let operation = "PERMANENT_DELETE_CUSTOMER";
    let preview = preview_cleanup(
        conn,
        CleanupPreviewRequest {
            operation: operation.into(),
            customer_id: Some(id),
            cutoff_date: None,
            period_key: None,
            period_label: None,
            start_date: None,
            end_date: None,
            notes: None,
        },
    )?;
    assert!(preview.can_execute, "{:?}", preview.blockers);
    assert_eq!(
        (preview.transactions_to_delete, preview.parties_to_delete),
        (1, 1)
    );
    Ok((
        account_id,
        CleanupExecuteRequest {
            preview_id: preview.preview_id,
            pin: PIN.into(),
            confirmation_phrase: expected_confirmation_phrase(operation).into(),
            acknowledge_backup_copies: true,
        },
    ))
}

#[test]
fn isolated_crash_child() {
    let Some(root) = std::env::var_os(FIXTURE_ENV).map(PathBuf::from) else {
        return;
    };
    assert!(root
        .canonicalize()
        .unwrap()
        .starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert_eq!(
        fs::read_to_string(root.join("fixture-kind")).unwrap(),
        FIXTURE_KIND
    );
    let stop = std::env::var(STOP_ENV).unwrap();
    let (operation, _) = stop.split_once('-').unwrap();
    let state = open(&root.join("live"));
    state
        .with_conn(|conn| {
            match operation {
                "sale" => {
                    let (_, customer_id) = original_sale(conn)?;
                    engine::post_sale(conn, sale(customer_id, 700, NEW_SALE))?;
                }
                "edit" => {
                    engine::update_sale(conn, edit(conn)?)?;
                }
                "cleanup" => {
                    let (owner, request) = cleanup_request(conn)?;
                    execute_cleanup(conn, &state.paths, &owner, request)?;
                }
                "backup" => {
                    backup::create_backup(conn, &state.paths, None, "new-generation")?;
                }
                "migration" => {} // AppState startup already ran the migration.
                _ => panic!("Unknown crash fixture operation"),
            }
            Ok(())
        })
        .unwrap();
    pause_at(&format!("{operation}-acknowledged")).unwrap();
    panic!("Missed crash point {stop}");
}

fn setup_ledger(root: &Path, with_deletion_target: bool) -> (String, Option<PathBuf>) {
    let state = open(&root.join("live"));
    state
        .with_conn(|conn| {
            let id = customer(conn, "Synthetic retained customer")?;
            let baseline = engine::post_sale(conn, sale(id, 1000, BASE_SALE))?;
            let receipt = if with_deletion_target {
                conn.execute(
                    "UPDATE auth_account SET password_hash=?1",
                    [auth::hash_password(PIN)?],
                )?;
                let target = customer(conn, "Synthetic deletion target")?;
                let receipt = storage::store_attachment_bytes(
                    conn,
                    &state.paths,
                    "synthetic.pdf",
                    b"%PDF-1.4\n%%EOF\n",
                )?;
                let mut paid = sale(target, 600, DELETE_SALE);
                paid.date = Some("2010-03-10".into());
                paid.paid_amount_paise = 600;
                paid.payment_method = Some("cash".into());
                let relative: String = conn.query_row(
                    "SELECT relative_path FROM attachments WHERE id=?1",
                    [&receipt.id],
                    |row| row.get(0),
                )?;
                paid.receipt_attachment_id = Some(receipt.id);
                engine::post_sale(conn, paid)?;
                Some(state.paths.attachments_dir.join(relative))
            } else {
                None
            };
            Ok((baseline.tx_id, receipt))
        })
        .unwrap()
}

fn assert_ledger(
    conn: &Connection,
    baseline: &str,
    rows: &[(i64, i64)],
    due: i64,
) -> AppResult<()> {
    db::verify_db_integrity(conn)?;
    assert!(db::verify_foreign_keys(conn)?);
    let trial = accounting::get_trial_balance(conn, None)?;
    assert!(trial.is_balanced);
    let receivables = trial
        .rows
        .iter()
        .find(|row| row.account_id == accounting::ACC_AR)
        .unwrap();
    assert_eq!(
        receivables.net_debit_paise - receivables.net_credit_paise,
        due
    );
    assert_eq!(original_sale(conn)?.0, baseline);
    let register = conn.prepare(
        "SELECT amount_paise, revision FROM transactions WHERE category='SALE' ORDER BY amount_paise",
    )?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<Vec<_>, _>>()?;
    assert_eq!(register, rows);
    let actual: (i64, i64, i64, i64) = conn.query_row(
        "SELECT (SELECT SUM(current_due_paise) FROM customers),
                (SELECT COUNT(*) FROM transaction_items),
                (SELECT COALESCE(SUM(sale_count), 0) FROM sales_register_daily_totals),
                (SELECT COALESCE(SUM(sent_paise), 0) FROM sales_register_daily_totals)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    assert_eq!(
        actual,
        (
            due,
            rows.len() as i64,
            rows.len() as i64,
            rows.iter().map(|r| r.0).sum()
        )
    );
    Ok(())
}

#[test]
fn sale_and_edit_wal_rollback_and_acknowledged_durability() {
    for (point, expected, due) in [
        ("sale-before-commit", &[(1000, 1)][..], 1000),
        ("sale-acknowledged", &[(700, 1), (1000, 1)], 1700),
        ("edit-before-commit", &[(1000, 1)], 1000),
        ("edit-acknowledged", &[(1700, 2)], 1700),
    ] {
        let root = tempfile::tempdir().unwrap();
        let (baseline, _) = setup_ledger(root.path(), false);
        interrupt(root.path(), point);
        for _ in 0..2 {
            open(&root.path().join("live"))
                .with_conn(|conn| assert_ledger(conn, &baseline, expected, due))
                .unwrap();
        }
        let state = open(&root.path().join("live"));
        state
            .with_conn(|conn| {
                if point.starts_with("sale-") {
                    let (_, customer_id) = original_sale(conn)?;
                    let existing: Option<String> = conn.query_row(
                        "SELECT MAX(id) FROM transactions WHERE idempotency_key = ?1",
                        [NEW_SALE],
                        |r| r.get(0),
                    )?;
                    assert_eq!(existing.is_some(), point == "sale-acknowledged");
                    let request = sale(customer_id, 700, NEW_SALE);
                    let first = engine::post_sale(conn, request.clone())?;
                    if let Some(committed) = existing {
                        assert_eq!(first.tx_id, committed);
                    }
                    assert_eq!(first.tx_id, engine::post_sale(conn, request)?.tx_id);
                    assert_ledger(conn, &baseline, &[(700, 1), (1000, 1)], 1700)?;
                } else {
                    let request = edit(conn)?;
                    if point == "edit-before-commit" {
                        engine::update_sale(conn, request.clone())?;
                    }
                    assert!(matches!(
                        engine::update_sale(conn, request),
                        Err(crate::error::AppError::Conflict(_))
                    ));
                    assert_ledger(conn, &baseline, &[(1700, 2)], 1700)?;
                }
                Ok(())
            })
            .unwrap();
    }
}

#[test]
fn cleanup_keeps_rollback_data_and_resumes_queued_file_deletion() {
    for point in [
        "cleanup-before-commit",
        "cleanup-after-commit-before-housekeeping",
        "cleanup-acknowledged",
    ] {
        let root = tempfile::tempdir().unwrap();
        let (baseline, receipt) = setup_ledger(root.path(), true);
        let receipt = receipt.unwrap();
        let sha = storage::sha256_file(&receipt).unwrap();
        interrupt(root.path(), point);
        let rolled_back = point == "cleanup-before-commit";
        if point == "cleanup-after-commit-before-housekeeping" {
            assert_eq!(storage::sha256_file(&receipt).unwrap(), sha);
            let paths = DbPaths::from_data_dir(root.path().join("live")).unwrap();
            let conn = db::open_existing_connection(&paths.db_path).unwrap();
            assert_eq!(
                conn.query_row("SELECT COUNT(*) FROM pending_file_deletions", [], |r| r
                    .get::<_, i64>(0))
                    .unwrap(),
                1
            );
        }
        for _ in 0..2 {
            open(&root.path().join("live"))
                .with_conn(|conn| {
                    let rows: &[(i64, i64)] = if rolled_back {
                        &[(600, 1), (1000, 1)]
                    } else {
                        &[(1000, 1)]
                    };
                    assert_ledger(conn, &baseline, rows, 1000)?;
                    let counts: (i64, i64, i64, i64) = conn.query_row(
                    "SELECT (SELECT COUNT(*) FROM customers WHERE name='Synthetic deletion target'),
                            (SELECT COUNT(*) FROM data_cleanup_audit),
                            (SELECT COUNT(*) FROM attachments),
                            (SELECT COUNT(*) FROM pending_file_deletions)",
                    [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )?;
                    let kept = i64::from(rolled_back);
                    assert_eq!(counts, (kept, 1 - kept, kept, 0));
                    assert_eq!(get_cleanup_generation(conn).unwrap(), 1 - kept);
                    Ok(())
                })
                .unwrap();
            if rolled_back {
                assert_eq!(storage::sha256_file(&receipt).unwrap(), sha);
            } else {
                assert!(!receipt.exists());
            }
        }
    }
}

fn prior_schema(paths: &DbPaths) {
    // Reconstruct the v17 schema in a disposable populated database.
    let conn = db::open_existing_connection(&paths.db_path).unwrap();
    conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
    conn.execute_batch(include_str!("../tests/fixtures/drop_v23_product_analysis.sql")).unwrap();
    conn.execute_batch(include_str!("../tests/fixtures/drop_v22_financial_daily_totals.sql")).unwrap();
    conn.execute_batch(include_str!("../tests/fixtures/drop_v20_search_projections.sql")).unwrap();
    let triggers = conn.prepare(
        "SELECT name FROM sqlite_schema WHERE type='trigger' AND name LIKE 'cleanup_revision_%'",
    ).unwrap().query_map([], |row| row.get::<_, String>(0)).unwrap()
        .collect::<rusqlite::Result<Vec<_>>>().unwrap();
    for name in triggers {
        assert!(name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_'));
        conn.execute_batch(&format!("DROP TRIGGER {name};")).unwrap();
    }
    conn.execute_batch(
        "DROP TABLE cleanup_data_revision;
         DROP TRIGGER sales_register_daily_insert;
         DROP TRIGGER sales_register_daily_delete;
         DROP TRIGGER sales_register_daily_update_old;
         DROP TRIGGER sales_register_daily_update_new;
         DROP INDEX idx_tx_reference_narrow;
         DROP INDEX idx_tx_active_payment_id;
         DROP VIEW active_sales_register_posting;
         DROP TABLE sales_register_daily_totals;
         DELETE FROM schema_migrations WHERE version>=18;
         COMMIT;",
    )
    .unwrap();
}

fn migration_state(conn: &Connection) -> (i64, i64, i64, i64) {
    db::verify_db_integrity(conn).unwrap();
    assert!(db::verify_foreign_keys(conn).unwrap());
    conn.query_row(
        "SELECT (SELECT MAX(version) FROM schema_migrations),
                (SELECT COUNT(*) FROM sqlite_schema WHERE name LIKE 'sales_register_daily_%'
                 OR name IN ('active_sales_register_posting','idx_tx_reference_narrow','idx_tx_active_payment_id')),
                (SELECT SUM(amount_paise) FROM transactions WHERE category='SALE'),
                (SELECT SUM(current_due_paise) FROM customers)",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    ).unwrap()
}

#[test]
fn migration_rolls_back_atomically_and_restarts_with_exact_backfill() {
    for point in ["migration-before-commit", "migration-acknowledged"] {
        let root = tempfile::tempdir().unwrap();
        let (baseline, _) = setup_ledger(root.path(), false);
        let paths = DbPaths::from_data_dir(root.path().join("live")).unwrap();
        prior_schema(&paths);
        interrupt(root.path(), point);
        let saved = db::open_existing_connection(&paths.db_path).unwrap();
        let expected = if point == "migration-before-commit" {
            (17, 0, 1000, 1000)
        } else {
            (db::SCHEMA_VERSION, 8, 1000, 1000)
        };
        assert_eq!(migration_state(&saved), expected);
        drop(saved);
        let snapshots: Vec<_> = fs::read_dir(&paths.backups_dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("pre_migration_v17_")
            })
            .collect();
        assert_eq!(snapshots.len(), 1);
        assert_eq!(
            migration_state(&Connection::open(&snapshots[0]).unwrap()),
            (17, 0, 1000, 1000)
        );
        for _ in 0..2 {
            open(&paths.data_dir)
                .with_conn(|conn| {
                    assert_eq!(migration_state(conn), (db::SCHEMA_VERSION, 8, 1000, 1000));
                    assert_ledger(conn, &baseline, &[(1000, 1)], 1000)
                })
                .unwrap();
        }
    }
}

#[test]
fn local_backup_publication_preserves_prior_and_exposes_only_complete_generation() {
    for point in ["backup-before-publish", "backup-acknowledged"] {
        let root = tempfile::tempdir().unwrap();
        let live_path = root.path().join("live");
        let live = open(&live_path);
        populated(&live, 1);
        let original = snapshot(&live);
        let prior = live
            .with_conn(|conn| backup::create_backup(conn, &live.paths, None, "prior"))
            .unwrap();
        populated(&live, 2);
        let replacement = snapshot(&live);
        drop(live);
        interrupt(root.path(), point);
        let published = point == "backup-acknowledged";
        let paths = DbPaths::from_data_dir(live_path.clone()).unwrap();
        let visible = backup::list_backups(&paths, None).unwrap();
        assert_eq!(visible.len(), if published { 2 } else { 1 });
        assert!(visible.iter().all(|entry| entry.manifest_valid));
        assert!(visible
            .iter()
            .any(|entry| entry.backup_id == prior.backup_id));
        let staging = fs::read_dir(&paths.backups_dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with(".staging_hisab_backup_")
            });
        assert_eq!(staging.is_none(), published);
        if let Some(staging) = &staging {
            assert!(staging.join("manifest.json").is_file());
        }
        let live = open(&live_path);
        assert_eq!(snapshot(&live), replacement);
        assert_eq!(
            backup::list_backups(&paths, None).unwrap().len(),
            visible.len()
        );
        if let Some(staging) = staging {
            assert!(!staging.exists());
        }
        for (index, entry) in visible.iter().enumerate() {
            let expected = if entry.backup_id == prior.backup_id {
                &original
            } else {
                &replacement
            };
            let restore_path = root.path().join(format!("restored-{index}"));
            let restore = open(&restore_path);
            restore
                .restore_from_backup_folder(Path::new(&entry.path))
                .unwrap();
            assert_eq!(&snapshot(&restore), expected);
            drop(restore);
            assert_eq!(&snapshot(&open(&restore_path)), expected);
        }
    }
}
