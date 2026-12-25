//! Phase 1 & Phase 5 tests: Hisab isolation, schema completeness, auth hardening,
//! attachment magic-byte checks, cross-app restore rejection, and recovery acceptance.

use hisab_desktop_lib::{
    auth, backup,
    error::AppError,
    models::{CreateCustomerInput, CreateLabourInput},
    services::{customers, health, labour},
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
fn backup_excludes_sessions_and_recovery_requires_fresh_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();
    let (session, saved) = state
        .with_conn(|conn| {
            let hash = auth::hash_password("HisabPass#1")?;
            conn.execute(
                "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE username = 'business'",
                [hash],
            )?;
            let session = auth::login(conn, "business", "HisabPass#1".into())?;
            conn.execute("UPDATE app_metadata SET value='7' WHERE key='cleanup_generation'", [])?;
            let saved = backup::create_backup(conn, &state.paths, None, "signed_in")?;
            auth::require_session(conn, &session.token)?;
            Ok((session, saved))
        })
        .unwrap();
    let saved_db = std::path::Path::new(&saved.path).join("hisab.db");
    let copy = rusqlite::Connection::open_with_flags(
        saved_db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let count: i64 = copy
        .query_row("SELECT COUNT(*) FROM auth_sessions", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 0);
    drop(copy);

    let previous = state
        .restore_from_backup_folder(std::path::Path::new(&saved.path))
        .unwrap();
    state
        .with_conn(|conn| {
            assert!(matches!(
                auth::require_session(conn, &session.token),
                Err(AppError::Unauthorized)
            ));
            Ok(())
        })
        .unwrap();

    // Pre-restore snapshots preserve physical database state, including old sessions.
    let staged = dir.path().join("validated-previous");
    let import = backup::stage_pre_restore_backup(&state.paths, &previous, &staged).unwrap();
    assert_eq!(backup::read_backup_cleanup_generation(&import).unwrap(), 7);
    state.restore_from_backup_folder(&import).unwrap();
    state
        .with_conn(|conn| {
            assert!(matches!(
                auth::require_session(conn, &session.token),
                Err(AppError::Unauthorized)
            ));
            let fresh = auth::login(conn, "business", "HisabPass#1".into())?;
            auth::require_session(conn, &fresh.token)?;
            Ok(())
        })
        .unwrap();
}

#[test]
fn initial_pin_only_authorizes_replacement_and_revokes_all_initial_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();
    state.with_conn(|conn| {
        let current = "SyntheticInitialPin#1";
        let replacement = "SyntheticReplacementPin#2";
        // Give the bootstrap account a test-only PIN while leaving its rotation flag intact.
        conn.execute("UPDATE auth_account SET password_hash = ?1", [auth::hash_password(current)?])?;
        let first = auth::login(conn, "business", current.into())?;
        let other = auth::login(conn, "business", current.into())?;
        assert!(first.must_change_password);
        assert!(matches!(auth::require_session(conn, &first.token), Err(AppError::Forbidden(_))));
        let status = auth::auth_status(conn, Some(&first.token), true, None, vec![])?;
        assert!(status.authenticated && status.must_change_password);

        assert!(auth::change_password(conn, &first.token, current.into(), current.into()).is_err());
        assert!(auth::change_password(conn, &first.token, "incorrect".into(), replacement.into()).is_err());
        assert!(matches!(auth::require_session(conn, &first.token), Err(AppError::Forbidden(_))));
        auth::change_password(conn, &first.token, current.into(), replacement.into())?;
        for invalidated in [first.token, other.token] {
            assert!(matches!(auth::require_session(conn, &invalidated), Err(AppError::Unauthorized)));
        }
        assert!(matches!(auth::login(conn, "business", current.into()), Err(AppError::Unauthorized)));
        let ready = auth::login(conn, "business", replacement.into())?;
        assert!(!ready.must_change_password);
        auth::require_session(conn, &ready.token)?;
        Ok(())
    }).unwrap();
}

#[test]
fn login_cloud_recovery_allows_empty_dataset_but_protects_payroll_data() {
    use hisab_desktop_lib::cloud::sync::is_fresh_or_damaged_for_login_recovery;

    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();
    assert!(is_fresh_or_damaged_for_login_recovery(&state));
    state.with_conn(|conn| {
        labour::create_labour_staff(conn, CreateLabourInput {
            name: "Synthetic payroll record".into(),
            role: None,
            phone: None,
            wage_type: Some("MONTHLY".into()),
            salary_paise: 45_000,
            notes: None,
        })?;
        Ok(())
    }).unwrap();
    assert!(!is_fresh_or_damaged_for_login_recovery(&state));
}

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
            assert_eq!(diag.schema_version, hisab_desktop_lib::db::SCHEMA_VERSION);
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
                "UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE username = 'business'",
                [&h],
            )?;

            for attempt in 1..=10 {
                let start = chrono::Utc::now();
                let result = auth::login(conn, "business", "wrong".into());
                if attempt <= 3 {
                    assert!(matches!(result, Err(AppError::Unauthorized)));
                    continue;
                }
                let err = result.err().unwrap();
                let AppError::AccountLocked { until } = &err else { panic!("expected lock") };
                let payload: serde_json::Value = serde_json::from_str(&err.to_ipc_string()).unwrap();
                assert_eq!(payload["lockedUntil"], until.as_str());
                let deadline = chrono::DateTime::parse_from_rfc3339(until).unwrap();
                let wait = chrono::Duration::minutes(if attempt <= 5 { 1 } else if attempt <= 8 { 10 } else { 15 });
                assert!(deadline >= start + wait && deadline <= chrono::Utc::now() + wait);
                assert!(matches!(auth::login(conn, "business", "HisabPass#1".into()),
                    Err(AppError::AccountLocked { until: ref same }) if same == until));
                // Simulate expiration without resetting the accumulated failures.
                conn.execute("UPDATE auth_account SET locked_until = '2000-01-01T00:00:00Z'", [])?;
            }
            let s1 = auth::login(conn, "business", "HisabPass#1".into())?;
            let failures: i64 = conn.query_row("SELECT failed_attempts FROM auth_account WHERE username='business'", [], |r| r.get(0))?;
            assert_eq!(failures, 0);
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

#[cfg(unix)]
#[test]
fn attachment_resolver_rejects_linked_managed_directories() {
    use std::os::unix::fs::symlink;

    let temp = tempfile::tempdir().unwrap();
    let managed = temp.path().join("managed");
    let linked = temp.path().join("other");
    std::fs::create_dir(&managed).unwrap();
    std::fs::create_dir(&linked).unwrap();
    symlink(&linked, managed.join("objects")).unwrap();
    assert!(storage::safe_resolve_within(&managed, "objects/receipt.png").is_err());
    assert!(storage::safe_resolve_within(&managed, "thumbs/receipt.png").is_ok());
}

#[test]
#[ignore = "Provide the temporary password and previous PIN on separate stdin lines with --nocapture"]
fn fresh_business_password_rotation_and_reopen() {
    let read_secret = || {
        let mut value = zeroize::Zeroizing::new(String::new());
        std::io::stdin().read_line(&mut value).unwrap();
        assert!(!value.trim_end().is_empty());
        zeroize::Zeroizing::new(value.trim_end().to_owned())
    };
    let current = read_secret();
    let previous = read_secret();
    let dir = tempfile::tempdir().unwrap();
    let replacement = uuid::Uuid::new_v4().to_string();
    {
        let state = AppState::initialize(dir.path().to_path_buf()).unwrap();
        state.with_conn(|conn| {
            assert!(matches!(auth::login(conn, "business", previous.to_string()), Err(AppError::Unauthorized)));
            let first = auth::login(conn, "business", current.to_string())?;
            assert!(first.must_change_password);
            assert!(matches!(auth::require_session(conn, &first.token), Err(AppError::Forbidden(_))));
            auth::change_password(conn, &first.token, current.to_string(), replacement.clone())?;
            Ok(())
        }).unwrap();
    }
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();
    state.with_conn(|conn| {
        assert!(matches!(auth::login(conn, "business", current.to_string()), Err(AppError::Unauthorized)));
        let ready = auth::login(conn, "business", replacement.clone())?;
        assert!(!ready.must_change_password);
        auth::require_session(conn, &ready.token)?;
        assert!(auth::change_password(conn, &ready.token, replacement.clone(), current.to_string()).is_err());
        // Simulate an earlier release which allowed reusing its initial PIN.
        conn.execute("UPDATE auth_account SET password_hash = ?1, must_change_password = 0 WHERE username = 'business'",
            [auth::hash_password(&previous)?])?;
        assert!(auth::login(conn, "business", previous.to_string())?.must_change_password);
        Ok(())
    }).unwrap();
}
