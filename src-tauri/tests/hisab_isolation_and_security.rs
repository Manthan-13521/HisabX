//! Phase 1 & Phase 5 tests: Hisab isolation, schema completeness, auth hardening,
//! attachment magic-byte checks, cross-app restore rejection, and recovery acceptance.

use hisab_desktop_lib::{
    auth, backup,
    error::AppError,
    models::CreateCustomerInput,
    services::{customers, health},
    state::AppState,
    storage,
};
use std::fs;

const VALID_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, 0x49, 0x44, 0x41, 0x54,
    0x78, 0x9c, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0d, 0x0a, 0x2d, 0xb4, 0, 0, 0, 0, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

#[test]
fn schema_isolation_and_zero_excluded_tables() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    assert!(dir.path().join("data/hisab.db").exists());
    assert!(dir.path().join(".hisab-initialized").exists());
    assert!(dir.path().join(".hisab-dataset.lock").exists());
    assert!(!dir.path().join("data/aquasync.db").exists());

    state
        .with_conn(|conn| {
            let diag = health::get_diagnostics(conn, &state.paths)?;
            assert!(diag.db_integrity_ok);
            assert!(diag.foreign_key_ok);
            assert_eq!(diag.schema_version, 1);
            assert_eq!(diag.app_version, "1.0.0");
            assert_eq!(
                diag.source_baseline,
                "aquasync-350367573691f29294153e1e901bac2cdbf72ec9"
            );

            // Excluded AquaSync ERP tables must not exist in Hisab DB
            for excluded in [
                "inventory_items",
                "inventory_transactions",
                "orders",
                "order_items",
                "order_dispatches",
                "boms",
                "production_batches",
                "ai_proposals",
                "agent_sessions",
            ] {
                let exists: bool = conn.query_row(
                    "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name = ?1",
                    [excluded],
                    |r| r.get(0),
                )?;
                assert!(!exists, "Excluded table '{excluded}' must not exist in Hisab");
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn auth_argon2_lockout_and_password_rotation() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            let h = auth::hash_password("HisabPass#1")?;
            conn.execute(
                "UPDATE auth_account SET password_hash = ?1 WHERE username = 'business'",
                [&h],
            )?;

            // Wrong password attempts fail with Unauthorized and then AccountLocked after 5 tries
            for i in 0..4 {
                let res = auth::login(conn, "business", format!("wrong{i}"));
                assert!(matches!(res, Err(AppError::Unauthorized)));
            }
            let locked = auth::login(conn, "business", "wrong4".into());
            assert!(matches!(locked, Err(AppError::AccountLocked { .. })));

            // Reset lock for valid login test
            conn.execute(
                "UPDATE auth_account SET failed_attempts = 0, locked_until = NULL",
                [],
            )?;
            let s1 = auth::login(conn, "business", "HisabPass#1".into())?;
            let s2 = auth::login(conn, "business", "HisabPass#1".into())?;

            auth::change_password(conn, &s1.token, "HisabPass#1".into(), "HisabPass#2".into())?;
            // Other session is invalidated on password change
            assert!(matches!(
                auth::require_session(conn, &s2.token),
                Err(AppError::Unauthorized)
            ));
            assert!(auth::require_session(conn, &s1.token).is_ok());
            Ok(())
        })
        .unwrap();
}

#[test]
fn attachments_enforce_magic_bytes_and_safe_paths() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    state
        .with_conn(|conn| {
            // Executable or forged script disguised with .png extension is rejected
            let forged = b"#!/bin/sh\nrm -rf /\n";
            assert!(storage::store_attachment_bytes(conn, &state.paths, "evil.png", forged).is_err());
            assert!(storage::store_attachment_bytes(conn, &state.paths, "script.sh", VALID_PNG).is_err());

            // Valid PNG succeeds and stores SHA-256 cleanly
            let ok = storage::store_attachment_bytes(conn, &state.paths, "../../receipt.png", VALID_PNG)?;
            assert_eq!(ok.mime_type, "image/png");
            assert_eq!(ok.original_filename, "receipt.png");
            assert!(ok.file_exists);
            Ok(())
        })
        .unwrap();
}

#[test]
fn backup_and_restore_rejects_cross_app_and_missing_payloads() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    // Missing DB on initialized dir fails closed
    let db_path = state.paths.db_path.clone();
    drop(state);
    let parked = db_path.with_file_name("parked.db");
    fs::rename(&db_path, &parked).unwrap();
    assert!(matches!(
        AppState::initialize(dir.path().to_path_buf()),
        Err(AppError::Storage(msg)) if msg.contains("database is missing")
    ));
    fs::rename(&parked, &db_path).unwrap();

    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();
    let att = state
        .with_conn(|conn| storage::store_attachment_bytes(conn, &state.paths, "r.png", VALID_PNG))
        .unwrap();
    let bkp = state
        .with_conn(|conn| backup::create_backup(conn, &state.paths, None, "test-good"))
        .unwrap();

    // Mutate manifest appId to "aquasync" -> must reject!
    let cross_dir = tempfile::tempdir().unwrap();
    let cross_bkp = cross_dir.path().join("aquasync_bkp");
    fs::create_dir_all(cross_bkp.join("attachments")).unwrap();
    fs::copy(
        std::path::Path::new(&bkp.path).join("hisab.db"),
        cross_bkp.join("hisab.db"),
    )
    .unwrap();
    let mut manifest: backup::BackupManifest =
        serde_json::from_slice(&fs::read(std::path::Path::new(&bkp.path).join("manifest.json")).unwrap())
            .unwrap();
    manifest.app_id = "aquasync".into();
    fs::write(
        cross_bkp.join("manifest.json"),
        serde_json::to_vec_pretty(&manifest).unwrap(),
    )
    .unwrap();
    assert!(state.restore_from_backup_folder(&cross_bkp).is_err());

    // Mutate live DB, restore valid backup -> exact previous state recovered
    state
        .with_conn(|conn| {
            customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "After Backup Customer".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(50_000),
                    opening_date: None,
                },
            )?;
            Ok(())
        })
        .unwrap();

    state
        .restore_from_backup_folder(std::path::Path::new(&bkp.path))
        .unwrap();

    state
        .with_conn(|conn| {
            let cnt: i64 = conn.query_row("SELECT COUNT(*) FROM customers", [], |r| r.get(0))?;
            assert_eq!(cnt, 0);
            let p = storage::resolve_attachment_path(conn, &state.paths, &att.id)?;
            assert!(p.exists());
            Ok(())
        })
        .unwrap();

    // Pre-restore snapshot created during restore is discoverable and restorable
    let pre_restores = backup::list_pre_restores(&state.paths).unwrap();
    assert_eq!(pre_restores.len(), 1);
    assert!(pre_restores[0].valid);
    assert!(pre_restores[0].snapshot_id.starts_with("pre_restore_"));

    let stage_dir = state
        .paths
        .backups_dir
        .join(format!(".hisab-pre-restore-stage-{}", uuid::Uuid::new_v4()));
    let verified = backup::stage_pre_restore_backup(
        &state.paths,
        std::path::Path::new(&pre_restores[0].path),
        &stage_dir,
    )
    .unwrap();
    state.restore_from_backup_folder(&verified).unwrap();
    let _ = fs::remove_dir_all(&stage_dir);

    // Restoring that pre-restore snapshot recovers the deleted post-backup customer cleanly!
    state
        .with_conn(|conn| {
            let cnt: i64 = conn.query_row("SELECT COUNT(*) FROM customers", [], |r| r.get(0))?;
            assert_eq!(cnt, 1);
            Ok(())
        })
        .unwrap();
}
