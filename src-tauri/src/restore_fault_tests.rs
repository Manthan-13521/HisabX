use crate::backup::{self, restore_pending};
use crate::dataset_lock::DatasetLock;
use crate::db::{get_db_instance_id, verify_db_integrity, verify_foreign_keys, SCHEMA_VERSION};
use crate::models::*;
use crate::services::{accounting, customers, engine, exports, inventory};
use crate::state::AppState;
use crate::storage;
use rusqlite::Connection;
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

fn populated(state: &AppState, generation: u8) {
    state
        .with_conn(|conn| {
            let party = |conn: &mut Connection, role: &str| {
                customers::create_party(
                    conn,
                    CreatePartyInput {
                        name: format!("Fixture {generation} {role}"),
                        phone: None,
                        business_name: None,
                        gst_number: None,
                        address: None,
                        party_role: Some(role.into()),
                    },
                )
            };
            let buyer = party(conn, "CUSTOMER")?;
            let supplier = party(conn, "SUPPLIER")?;
            let item = inventory::create_inventory_item_v2(
                conn,
                CreateStockItemV2Input {
                    name: format!("Fixture stock {generation}"),
                    sku: format!("RESTORE-{generation}"),
                    category: None,
                    unit: "pcs".into(),
                    minimum_stock_milli: 0,
                    item_type: Some("FINISHED_GOOD".into()),
                    hsn_code: None,
                    default_gst_bps: None,
                    default_sell_price_paise: None,
                    opening_stock_milli: None,
                    opening_unit_cost_paise: None,
                },
            )?;
            let mut bytes = PNG.to_vec();
            bytes.push(generation);
            let receipt =
                storage::store_attachment_bytes(conn, &state.paths, "fixture.png", &bytes)?;
            engine::post_purchase(
                conn,
                CreatePurchaseInput {
                    supplier_id: supplier.id,
                    items: vec![PurchaseItemInputDto {
                        item_id: item.id.clone(),
                        name: item.name.clone(),
                        qty_milli: 5_000,
                        unit_cost_paise: 210 + i64::from(generation),
                        discount_paise: 0,
                        hsn_code: String::new(),
                    }],
                    inward_freight_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    date: None,
                    receipt_attachment_id: Some(receipt.id),
                    idempotency_key: "restore-purchase-fixture".into(),
                    notes: String::new(),
                },
            )?;
            let sale = engine::post_sale_v2(
                conn,
                PostSaleV2Input {
                    customer_id: buyer.id,
                    sale_type: "sent".into(),
                    items: vec![SaleItemV2Input {
                        item_id: Some(item.id),
                        name: item.name,
                        qty_milli: 1_000 + i64::from(generation) * 1000,
                        price_paise: 725,
                        discount_paise: 0,
                        hsn_code: String::new(),
                    }],
                    outward_freight_paise: 0,
                    paid_amount_paise: 0,
                    payment_method: None,
                    date: None,
                    receipt_attachment_id: None,
                    idempotency_key: "restore-sale-fixture".into(),
                    notes: String::new(),
                    doc_kind: None,
                },
            )?;
            exports::generate_linked_invoice_pdf(
                conn,
                GenerateLinkedInvoiceInput {
                    invoice_number: None,
                    sale_transaction_id: sale.tx_id,
                    dc_number: String::new(),
                    order_number: String::new(),
                    vehicle_number: String::new(),
                    waybill_number: String::new(),
                    cgst_bps: 0,
                    sgst_bps: 0,
                    igst_bps: 0,
                },
            )?;
            if generation == 2 {
                conn.execute("UPDATE business_profile SET invoice_next_seq = 7", [])?;
            }
            Ok(())
        })
        .unwrap();
}

fn snapshot(state: &AppState) -> Value {
    state.with_conn(|conn| {
        verify_db_integrity(conn)?;
        assert!(verify_foreign_keys(conn)?);
        let version: i64 = conn.query_row("SELECT max(version) FROM schema_migrations", [], |r| r.get(0))?;
        assert_eq!(version, SCHEMA_VERSION);
        let rows = |sql: &str| -> rusqlite::Result<Vec<String>> {
            conn.prepare(sql)?.query_map([], |r| r.get(0))?.collect()
        };
        let receipts = conn.prepare("SELECT id, sha256, relative_path FROM attachments WHERE status='COMMITTED' ORDER BY id")?
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        for (_, sha, relative) in &receipts {
            assert_eq!(&storage::sha256_file(&state.paths.attachments_dir.join(relative))?, sha);
        }
        assert!(!receipts.is_empty());
        let trial = accounting::get_trial_balance(conn, None)?;
        let balance = accounting::get_balance_sheet(conn, None)?;
        Ok(json!({
            "identity": get_db_instance_id(conn)?, "version": version,
            "parties": rows("SELECT json_array(id,name,current_due_paise) FROM customers ORDER BY id")?,
            "transactions": rows("SELECT json_array(id,category,amount_paise,paid_amount_paise) FROM transactions ORDER BY id")?,
            "stock": rows("SELECT json_array(id,current_stock_milli,total_stock_value_paise) FROM inventory_items ORDER BY id")?,
            "journals": rows("SELECT json_array(id,entry_id,account_id,debit_paise,credit_paise) FROM journal_lines ORDER BY id")?,
            "invoices": rows("SELECT json_array(id,invoice_number,sale_transaction_id) FROM invoices ORDER BY id")?,
            "sequence": rows("SELECT CAST(invoice_next_seq AS TEXT) FROM business_profile")?,
            "receipts": receipts,
            "trial": trial, "balance": balance,
        }))
    }).unwrap()
}

struct Fixture {
    dir: tempfile::TempDir,
    original: Value,
    replacement: Value,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("fixture-kind"),
            "aquasync-restore-fault-test",
        )
        .unwrap();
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
            .env("AQUASYNC_RESTORE_TEST_FIXTURE", self.dir.path())
            .env("AQUASYNC_RESTORE_TEST_ACTION", action)
            .env("AQUASYNC_TEST_RESTORE_STOP", stop)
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
    let Some(root) = std::env::var_os("AQUASYNC_RESTORE_TEST_FIXTURE").map(PathBuf::from) else {
        return;
    };
    assert!(root
        .canonicalize()
        .unwrap()
        .starts_with(std::env::temp_dir().canonicalize().unwrap()));
    assert_eq!(
        fs::read_to_string(root.join("fixture-kind")).unwrap(),
        "aquasync-restore-fault-test"
    );
    match std::env::var("AQUASYNC_RESTORE_TEST_ACTION")
        .unwrap()
        .as_str()
    {
        "restore" => {
            AppState::initialize(root.join("live"))
                .unwrap()
                .restore_from_backup_folder(&root.join("backup"))
                .unwrap();
        }
        "restore-with-sidecar" => {
            let paths = crate::db::DbPaths::from_data_dir(root.join("live")).unwrap();
            fs::write(paths.db_dir.join("aquasync.db-wal"), []).unwrap();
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
        println!(
            "PASS {point} recovered {}",
            if point == "before-publish" {
                "original"
            } else {
                "replacement"
            }
        );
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
        println!("PASS restart interrupted again at {point}");
    }
    fixture.assert_recovers(&fixture.replacement);
}

#[test]
fn bad_journal_or_payload_fails_closed_without_clearing_recovery() {
    for damaged in ["manifest", "db", "receipt", "live-directory"] {
        let fixture = Fixture::new();
        fixture.interrupt("restore", "after-receipt-replacement");
        let live = fixture.live();
        let journal = live.join(".aquasync-restore-pending");
        let manifest = journal.join("manifest.json");
        let path = match damaged {
            "manifest" => manifest,
            "db" => journal.join("aquasync.db"),
            "receipt" => {
                let manifest: backup::BackupManifest =
                    serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
                journal
                    .join("attachments")
                    .join(&manifest.attachments[0].relative_path)
            }
            _ => live.join(".aquasync-restore-install"),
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
        println!("PASS {damaged} fails closed and is recoverable after correcting the fixture");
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

#[test]
fn export_disposable_windows_fixture() {
    let Some(root) = std::env::var_os("AQUASYNC_RESTORE_TEST_EXPORT").map(PathBuf::from) else {
        return;
    };
    fs::create_dir(&root).unwrap();
    let target = AppState::initialize(root.join("live")).unwrap();
    let source = AppState::initialize(root.join("source")).unwrap();
    populated(&target, 1);
    populated(&source, 2);
    source
        .with_conn(|conn| {
            // Make verification long enough for an external observer to see the atomic DB move.
            conn.execute_batch(
                "CREATE TABLE restore_fixture_padding(data BLOB NOT NULL);
            WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x<64)
            INSERT INTO restore_fixture_padding SELECT zeroblob(2097152) FROM n;",
            )?;
            Ok(())
        })
        .unwrap();
    let backup = source
        .with_conn(|conn| backup::create_backup(conn, &source.paths, None, "windows-crash-fixture"))
        .unwrap();
    let name = Path::new(&backup.path).file_name().unwrap().to_os_string();
    fs::rename(&backup.path, target.paths.backups_dir.join(name)).unwrap();
    drop(source);
    drop(target);
    fs::remove_dir_all(root.join("source")).unwrap();
    println!("Exported a synthetic Windows test fixture");
}
