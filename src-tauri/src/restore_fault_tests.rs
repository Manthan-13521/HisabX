use crate::backup::{self, restore_pending};
use crate::dataset_lock::DatasetLock;
use crate::db::{get_db_instance_id, verify_db_integrity, verify_foreign_keys, SCHEMA_VERSION};
use crate::models::*;
use crate::services::{accounting, customers, engine, exports, product_catalog};
use crate::state::AppState;
use crate::storage;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, 0x49, 0x44, 0x41, 0x54,
    0x78, 0x9c, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0d, 0x0a, 0x2d, 0xb4, 0, 0, 0, 0, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

pub(super) fn populated(state: &AppState, generation: u8) {
    state
        .with_conn(|conn| {
            let buyer = customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: format!("Fixture {generation} Customer"),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: None,
                    opening_date: None,
                },
            )?;
            let item = product_catalog::upsert_product(
                conn,
                UpsertProductCatalogInput {
                    id: None,
                    name: format!("Fixture Product {generation}"),
                    unit: Some("Pcs".into()),
                    default_sell_price_paise: Some(725),
                    default_direct_cost_paise: Some(Some(350)),
                    hsn_code: None,
                    default_gst_bps: Some(0),
                    is_active: Some(true),
                },
            )?;
            let mut bytes = PNG.to_vec();
            bytes.push(generation);
            let receipt =
                storage::store_attachment_bytes(conn, &state.paths, "fixture.png", &bytes)?;

            let sale = engine::post_sale(
                conn,
                PostSaleInput {
                    customer_id: buyer.id,
                    sale_type: "sent".into(),
                    items: vec![SaleItemInput {
                        product_id: Some(item.id),
                        name: item.name,
                        unit: "Pcs".into(),
                        qty_milli: 1_000 + i64::from(generation) * 1_000,
                        price_paise: 725,
                        discount_paise: 0,
                        tax_bps: 0,
                        hsn_code: String::new(),
                        direct_cost_paise: Some(350),
                    }],
                    transportation_cost_paise: 0,
                    bill_discount_paise: 0,
                    cgst_paise: 0,
                    sgst_paise: 0,
                    igst_paise: 0,
                    paid_amount_paise: 200,
                    payment_method: Some("cash".into()),
                    reference_no: String::new(),
                    date: None,
                    receipt_attachment_id: Some(receipt.id),
                    idempotency_key: format!("restore-sale-fixture-{generation}"),
                    notes: String::new(),
                },
            )?;
            exports::generate_linked_invoice_pdf(
                conn,
                GenerateLinkedInvoiceInput {
                    invoice_number: None,
                    sale_transaction_id: sale.tx_id,
                    is_gst_invoice: true,
                    cgst_bps: 0,
                    sgst_bps: 0,
                    igst_bps: 0,
                    notes: None,
                    terms: None,
                },
            )?;
            if generation == 2 {
                conn.execute("UPDATE business_profile SET invoice_next_seq = 7", [])?;
            }
            Ok(())
        })
        .unwrap();
}

pub(super) fn snapshot(state: &AppState) -> Value {
    state
        .with_conn(|conn| {
            verify_db_integrity(conn)?;
            assert!(verify_foreign_keys(conn)?);
            let version: i64 =
                conn.query_row("SELECT max(version) FROM schema_migrations", [], |r| r.get(0))?;
            assert_eq!(version, SCHEMA_VERSION);
            let rows = |sql: &str| -> rusqlite::Result<Vec<String>> {
                conn.prepare(sql)?.query_map([], |r| r.get(0))?.collect()
            };
            let receipts = conn
                .prepare("SELECT id, sha256, relative_path FROM attachments WHERE status='COMMITTED' ORDER BY id")?
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })?
                .collect::<Result<Vec<_>, _>>()?;
            for (_, sha, relative) in &receipts {
                assert_eq!(
                    &storage::sha256_file(&state.paths.attachments_dir.join(relative))?,
                    sha
                );
            }
            assert!(!receipts.is_empty());
            let trial = accounting::get_trial_balance(conn, None)?;
            assert!(trial.is_balanced);
            Ok(json!({
                "identity": get_db_instance_id(conn)?,
                "version": version,
                "customers": rows("SELECT json_array(id,name,current_due_paise) FROM customers ORDER BY id")?,
                "transactions": rows("SELECT json_array(id,category,amount_paise,paid_amount_paise) FROM transactions ORDER BY id")?,
                "products": rows("SELECT json_array(id,name,default_sell_price_paise) FROM product_catalog ORDER BY id")?,
                "journals": rows("SELECT json_array(id,entry_id,account_id,debit_paise,credit_paise) FROM journal_lines ORDER BY id")?,
                "invoices": rows("SELECT json_array(id,invoice_number,linked_sale_tx_id) FROM invoices ORDER BY id")?,
                "sequence": rows("SELECT CAST(invoice_next_seq AS TEXT) FROM business_profile")?,
                "receipts": receipts,
                "trial": trial,
            }))
        })
        .unwrap()
}

struct Fixture {
    dir: tempfile::TempDir,
    original: Value,
    replacement: Value,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("fixture-kind"), "hisab-restore-fault-test").unwrap();
        let live = AppState::initialize(dir.path().join("live")).unwrap();
        let replacement = AppState::initialize(dir.path().join("source")).unwrap();
        populated(&live, 1);
        populated(&replacement, 2);
        let original = snapshot(&live);
        let desired = snapshot(&replacement);
        assert_ne!(original, desired);
        let backed = replacement
            .with_conn(|conn| {
                backup::create_backup(conn, &replacement.paths, None, "restore-fault-fixture")
            })
            .unwrap();
        fs::rename(backed.path, dir.path().join("backup")).unwrap();
        Self {
            dir,
            original,
            replacement: desired,
        }
    }

    fn live(&self) -> PathBuf {
        self.dir.path().join("live")
    }

    fn child(&self, action: &str, stop: &str) -> std::process::Output {
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "restore_fault_tests::isolated_restore_child",
                "--nocapture",
            ])
            .env("HISAB_RESTORE_TEST_FIXTURE", self.dir.path())
            .env("HISAB_RESTORE_TEST_ACTION", action)
            .env("HISAB_TEST_RESTORE_STOP", stop)
            .output()
            .unwrap()
    }

    fn interrupt(&self, action: &str, point: &str) {
        let output = self.child(action, point);
        assert_eq!(
            output.status.code(),
            Some(95),
            "{point}: {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn assert_recovers(&self, expected: &Value) {
        let app = AppState::initialize(self.live()).unwrap();
        assert_eq!(snapshot(&app), *expected);
        assert!(!restore_pending(&self.live()).unwrap());
        drop(app);
        assert_eq!(
            snapshot(&AppState::initialize(self.live()).unwrap()),
            *expected
        );
    }
}

#[test]
fn isolated_restore_child() {
    let Some(root) = std::env::var_os("HISAB_RESTORE_TEST_FIXTURE").map(PathBuf::from) else {
        return;
    };
    assert!(root
        .canonicalize()
        .unwrap()
        .starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert_eq!(
        fs::read_to_string(root.join("fixture-kind")).unwrap(),
        "hisab-restore-fault-test"
    );
    match std::env::var("HISAB_RESTORE_TEST_ACTION").unwrap().as_str() {
        "restore" => {
            AppState::initialize(root.join("live"))
                .unwrap()
                .restore_from_backup_folder(&root.join("backup"))
                .unwrap();
        }
        "restore-with-sidecar" => {
            let paths = crate::db::DbPaths::from_data_dir(root.join("live")).unwrap();
            fs::write(paths.db_dir.join("hisab.db-wal"), []).unwrap();
            backup::validate_and_restore_backup(&paths, &root.join("backup")).unwrap();
        }
        "startup" => {
            AppState::initialize(root.join("live")).unwrap();
        }
        "cli-denied" => {
            assert!(DatasetLock::for_cli(&root.join("live")).is_err());
        }
        _ => panic!("unknown test action"),
    }
}

#[test]
fn abrupt_exit_at_each_transition_recovers_one_complete_generation() {
    for point in [
        "before-publish",
        "after-publish",
        "after-recovery-validation",
        "after-staging-database",
        "before-receipt-replacement",
        "after-receipt-replacement",
        "before-sidecar-parking",
        "after-sidecar-parking",
        "before-database-replacement",
        "after-database-replacement",
        "before-commit",
        "after-commit",
        "during-cleanup",
    ] {
        let fixture = Fixture::new();
        let action = if point.contains("sidecar") {
            "restore-with-sidecar"
        } else {
            "restore"
        };
        fixture.interrupt(action, point);
        let expected = if point == "before-publish" {
            &fixture.original
        } else {
            &fixture.replacement
        };
        fixture.assert_recovers(expected);
    }
}

#[test]
fn repeated_interruption_during_replay_and_cleanup() {
    let fixture = Fixture::new();
    fixture.interrupt("restore", "after-publish");
    for point in [
        "after-recovery-validation",
        "after-receipt-replacement",
        "after-database-replacement",
        "before-commit",
        "during-cleanup",
    ] {
        fixture.interrupt("startup", point);
    }
    fixture.assert_recovers(&fixture.replacement);
}

#[test]
fn bad_journal_or_payload_fails_closed_without_clearing_recovery() {
    for damaged in ["manifest", "db", "receipt", "live-directory"] {
        let fixture = Fixture::new();
        fixture.interrupt("restore", "after-receipt-replacement");
        let live = fixture.live();
        let journal = live.join(".hisab-restore-pending");
        let manifest = journal.join("manifest.json");
        let path = match damaged {
            "manifest" => manifest,
            "db" => journal.join("hisab.db"),
            "receipt" => {
                let manifest: backup::BackupManifest =
                    serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
                journal
                    .join("attachments")
                    .join(&manifest.attachments[0].relative_path)
            }
            _ => live.join(".hisab-restore-install"),
        };
        let parked = path.with_extension("fixture-parked");
        fs::rename(&path, &parked).unwrap();
        if damaged != "db" {
            fs::write(&path, b"synthetic damaged recovery fixture").unwrap();
        }
        assert!(AppState::initialize(live.clone()).is_err(), "{damaged}");
        assert!(restore_pending(&live).unwrap());
        assert!(DatasetLock::for_cli(&live).is_err());
        if path.exists() {
            fs::remove_file(&path).unwrap();
        }
        fs::rename(&parked, &path).unwrap();
        fixture.assert_recovers(&fixture.replacement);
    }
}

#[test]
fn separate_process_cli_is_blocked_through_restore_ownership_and_replay() {
    let fixture = Fixture::new();
    let guard = DatasetLock::exclusive(&fixture.live()).unwrap();
    assert!(fixture.child("cli-denied", "").status.success());
    drop(guard);
    let state = AppState::initialize(fixture.live()).unwrap();
    let other = DatasetLock::for_cli(&fixture.live()).unwrap();
    assert!(state
        .restore_from_backup_folder(&fixture.dir.path().join("backup"))
        .is_err());
    assert_eq!(snapshot(&state), fixture.original);
    drop(other);
    drop(state);
    fixture.interrupt("restore", "after-database-replacement");
    assert!(fixture.child("cli-denied", "").status.success());
    fixture.assert_recovers(&fixture.replacement);
    assert!(DatasetLock::for_cli(Path::new(&fixture.live())).is_ok());
}
