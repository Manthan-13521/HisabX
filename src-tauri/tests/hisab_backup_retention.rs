//! Comprehensive regression & durability tests for Hisab strict rolling 3-count
//! automatic backup & pre-restore snapshot retention.

use hisab_desktop_lib::{
    backup,
    models::CreateCustomerInput,
    services::customers,
    state::AppState,
    storage,
};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::thread;

const VALID_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, 0x49, 0x44, 0x41, 0x54,
    0x78, 0x9c, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0d, 0x0a, 0x2d, 0xb4, 0, 0, 0, 0, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

fn count_managed_dirs(backups_dir: &Path, prefix: &str) -> Vec<String> {
    let mut names = Vec::new();
    for entry in fs::read_dir(backups_dir).unwrap() {
        let entry = entry.unwrap();
        let meta = fs::symlink_metadata(entry.path()).unwrap();
        if meta.is_dir() && !meta.file_type().is_symlink() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(prefix) {
                names.push(name);
            }
        }
    }
    names.sort();
    names
}

#[test]
fn ten_consecutive_same_day_backups_retain_strictly_latest_three_and_stay_restorable() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    // Seed attachment so backup manifest attachment verification is also exercised
    let att = state
        .with_conn(|conn| storage::store_attachment_bytes(conn, &state.paths, "bill.png", VALID_PNG))
        .unwrap();

    let mut created_ids = Vec::new();
    for i in 1..=10 {
        state
            .with_conn(|conn| {
                customers::create_customer(
                    conn,
                    CreateCustomerInput {
                        name: format!("Customer {i}"),
                        phone: None,
                        business_name: None,
                        gst_number: None,
                        address: None,
                        notes: None,
                        opening_balance_paise: Some(i * 1000),
                        opening_date: None,
                    },
                )?;
                let entry = backup::create_backup(conn, &state.paths, None, &format!("manual_{i}"))?;
                created_ids.push(entry.backup_id);
                assert_eq!(backup::apply_backup_retention(&state.paths)?, usize::from(i > 3));
                Ok(())
            })
            .unwrap();
        thread::sleep(std::time::Duration::from_millis(5));
    }

    let disk_backups = count_managed_dirs(&state.paths.backups_dir, "hisab_backup_");
    assert_eq!(disk_backups.len(), 3, "Strictly 3 regular backups must remain on disk");

    let listed = backup::list_backups(&state.paths, None).unwrap();
    assert_eq!(listed.len(), 3);
    assert_eq!(listed[0].backup_id, created_ids[9]);
    assert_eq!(listed[1].backup_id, created_ids[8]);
    assert_eq!(listed[2].backup_id, created_ids[7]);
    assert!(listed.iter().all(|b| b.manifest_valid));

    // Verify all 3 surviving backups actually contain expected data and remain restorable
    state
        .restore_from_backup_folder(Path::new(&listed[2].path))
        .unwrap();
    state
        .with_conn(|conn| {
            let count: i64 = conn.query_row("SELECT COUNT(*) FROM customers", [], |r| r.get(0))?;
            assert_eq!(count, 8, "8th backup should restore cleanly with 8 customers");
            let p = storage::resolve_attachment_path(conn, &state.paths, &att.id)?;
            assert!(p.exists());
            Ok(())
        })
        .unwrap();
}

#[test]
fn combined_retention_reports_each_type_of_removed_generation() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();
    let backups: Vec<_> = (0..4).map(|_| state.with_conn(|conn| {
        backup::create_backup(conn, &state.paths, None, "combined-counts")
    }).unwrap()).collect();
    let snapshot = state.paths.backups_dir.join("pre_restore_20000101T000000Z_qa");
    fs::create_dir(&snapshot).unwrap();
    fs::copy(Path::new(&backups[0].path).join("hisab.db"), snapshot.join("hisab.db")).unwrap();

    assert_eq!(backup::enforce_managed_retention(&state.paths).unwrap(), (1, 1));
    assert!(!snapshot.exists());
    let regular = count_managed_dirs(&state.paths.backups_dir, "hisab_backup_");
    assert_eq!(regular.len(), 3);

    let source = state.paths.backups_dir.join(&regular[0]).join("hisab.db");
    let snapshots: Vec<_> = (1..=4).map(|day| {
        let path = state.paths.backups_dir.join(format!("pre_restore_2000010{day}T000000Z_qa"));
        fs::create_dir(&path).unwrap();
        fs::copy(&source, path.join("hisab.db")).unwrap();
        path
    }).collect();
    assert_eq!(backup::apply_pre_restore_retention(&state.paths).unwrap(), 1);
    assert!(!snapshots[0].exists());
    assert!(snapshots[1..].iter().all(|snapshot| snapshot.is_dir()));
    assert_eq!(count_managed_dirs(&state.paths.backups_dir, "hisab_backup_"), regular);
}

#[test]
fn pre_restore_retention_is_independent_and_retains_latest_three() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    // Create 3 distinct valid backups
    for i in 1..=3 {
        state
            .with_conn(|conn| {
                customers::create_customer(
                    conn,
                    CreateCustomerInput {
                        name: format!("Snap Party {i}"),
                        phone: None,
                        business_name: None,
                        gst_number: None,
                        address: None,
                        notes: None,
                        opening_balance_paise: Some(100),
                        opening_date: None,
                    },
                )?;
                backup::create_backup(conn, &state.paths, None, &format!("b{i}"))?;
                Ok(())
            })
            .unwrap();
        thread::sleep(std::time::Duration::from_millis(5));
    }

    let initial_backups = backup::list_backups(&state.paths, None).unwrap();
    assert_eq!(initial_backups.len(), 3);

    // Stage one external copy of a valid backup so combined rotation inside backups_dir
    // can safely evict older internal backups across 5 consecutive restores.
    let ext_dir = tempfile::tempdir().unwrap();
    let ext_bkp = ext_dir.path().join("external_restore_source");
    std::fs::create_dir_all(ext_bkp.join("attachments").join("objects")).unwrap();
    for fname in ["hisab.db", "manifest.json"] {
        std::fs::copy(Path::new(&initial_backups[0].path).join(fname), ext_bkp.join(fname)).unwrap();
    }

    // Perform 5 consecutive restores -> combined local retention keeps strictly latest 3
    for _ in 0..5 {
        state.restore_from_backup_folder(&ext_bkp).unwrap();
        thread::sleep(std::time::Duration::from_millis(10));
    }

    let disk_backups = count_managed_dirs(&state.paths.backups_dir, "hisab_backup_");
    let disk_pre_restores = count_managed_dirs(&state.paths.backups_dir, "pre_restore_");
    assert_eq!(
        disk_backups.len() + disk_pre_restores.len(),
        3,
        "Combined local backups (regular + pre-restore) must stay at strictly 3"
    );

    let listed_pre = backup::list_pre_restores(&state.paths).unwrap();
    assert_eq!(listed_pre.len(), disk_pre_restores.len());
    assert!(listed_pre.iter().all(|p| p.valid));
}

#[test]
fn auto_daily_backups_and_startup_cleanup_enforce_three_count() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    // Create 5 auto-style daily backups (leaving 5 on disk initially to simulate pre-policy state)
    for i in 1..=5 {
        state
            .with_conn(|conn| {
                backup::create_backup(conn, &state.paths, None, "daily")?;
                if i < 5 {
                    conn.execute(
                        "UPDATE business_profile SET last_auto_backup_at = '2020-01-01T00:00:00Z' WHERE id = 1",
                        [],
                    )?;
                }
                Ok(())
            })
            .unwrap();
        thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(
        count_managed_dirs(&state.paths.backups_dir, "hisab_backup_").len(),
        5
    );

    // Also run auto backup due once (triggers 6th daily backup + retention cleanup)
    state
        .with_conn(|conn| {
            conn.execute("INSERT OR REPLACE INTO app_metadata(key,value) VALUES ('daily_backup_time','00:00')", [])?;
            conn.execute(
                "UPDATE business_profile SET last_auto_backup_at = '2020-01-01T00:00:00Z' WHERE id = 1",
                [],
            )?;
            Ok(())
        })
        .unwrap();
    state.run_auto_backup_if_due();
    assert_eq!(
        count_managed_dirs(&state.paths.backups_dir, "hisab_backup_").len(),
        3
    );

    // Now seed excess manual backups without cleaning yet, restart AppState -> startup cleanup trims to 3
    for _ in 0..2 {
        state
            .with_conn(|conn| backup::create_backup(conn, &state.paths, None, "extra"))
            .unwrap();
        thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(
        count_managed_dirs(&state.paths.backups_dir, "hisab_backup_").len(),
        5
    );
    drop(state);

    let restarted = AppState::initialize(dir.path().to_path_buf()).unwrap();
    assert_eq!(
        count_managed_dirs(&restarted.paths.backups_dir, "hisab_backup_").len(),
        3,
        "AppState::initialize must trim excess backups to 3 cleanly"
    );
}

#[test]
fn corrupted_backups_active_restore_unrelated_dirs_and_external_backups_are_protected() {
    let dir = tempfile::tempdir().unwrap();
    let external_dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();

    // Create 3 valid managed backups and 1 external exported backup
    let mut valid_ids = Vec::new();
    for i in 1..=3 {
        let entry = state
            .with_conn(|conn| backup::create_backup(conn, &state.paths, None, &format!("good_{i}")))
            .unwrap();
        valid_ids.push(entry.backup_id);
        thread::sleep(std::time::Duration::from_millis(5));
    }
    let ext_entry = state
        .with_conn(|conn| backup::create_backup(conn, &state.paths, Some(external_dir.path()), "export"))
        .unwrap();

    // Create unrelated user directory & corrupted hisab_backup_ directory inside backups_dir
    let unrelated = state.paths.backups_dir.join("notes_do_not_delete");
    fs::create_dir_all(&unrelated).unwrap();
    fs::write(unrelated.join("keep.txt"), b"important").unwrap();

    let corrupt = state.paths.backups_dir.join("hisab_backup_20990101T000000Z_corrupt");
    fs::create_dir_all(&corrupt).unwrap();
    fs::write(corrupt.join("hisab.db"), b"not-a-db").unwrap();
    fs::write(
        corrupt.join("manifest.json"),
        serde_json::json!({
            "formatVersion": 1,
            "appId": "hisab",
            "backupId": "hisab_backup_20990101T000000Z_corrupt",
            "label": "corrupt",
            "createdAt": "2099-01-01T00:00:00Z",
            "dbSha256": "deadbeef",
            "dbSizeBytes": 8,
            "attachments": []
        })
        .to_string(),
    )
    .unwrap();

    // Retention must NOT count the corrupted future-dated folder as valid and must preserve all 3 valid backups
    backup::enforce_managed_retention(&state.paths).unwrap();
    for id in &valid_ids {
        assert!(
            state.paths.backups_dir.join(id).exists(),
            "Valid backup {id} must NOT be evicted by a corrupted backup"
        );
    }
    assert!(unrelated.exists(), "Unrelated directories must remain untouched");
    assert!(
        Path::new(&ext_entry.path).exists(),
        "External exported backups must remain untouched"
    );

    // Failed backup attempt must preserve existing valid backups
    let invalid_dest = state.paths.backups_dir.join("not_a_dir_file");
    fs::write(&invalid_dest, b"file").unwrap();
    let failed = state.with_conn(|conn| {
        backup::create_backup(conn, &state.paths, Some(&invalid_dest), "will_fail")
    });
    assert!(failed.is_err());
    for id in &valid_ids {
        assert!(state.paths.backups_dir.join(id).exists());
    }

    // Active / interrupted restore (.hisab-restore-pending) blocks retention completely
    let valid_4th = state
        .with_conn(|conn| backup::create_backup(conn, &state.paths, None, "good_4"))
        .unwrap();
    let pending_marker = state.paths.data_dir.join(".hisab-restore-pending");
    fs::create_dir_all(&pending_marker).unwrap();
    let (removed_b, removed_p) = backup::enforce_managed_retention(&state.paths).unwrap();
    assert_eq!((removed_b, removed_p), (0, 0));
    assert!(state.paths.backups_dir.join(&valid_ids[0]).exists());
    assert!(state.paths.backups_dir.join(&valid_4th.backup_id).exists());
    fs::remove_dir_all(&pending_marker).unwrap();

    // Symlink safety: a symlink inside backups_dir must NEVER be followed/deleted
    #[cfg(unix)]
    {
        let external_target = tempfile::tempdir().unwrap();
        fs::write(external_target.path().join("secret.txt"), b"stay").unwrap();
        let sym_path = state
            .paths
            .backups_dir
            .join("hisab_backup_20000101T000000Z_symlink");
        std::os::unix::fs::symlink(external_target.path(), &sym_path).unwrap();
        backup::enforce_managed_retention(&state.paths).unwrap();
        assert!(external_target.path().join("secret.txt").exists());
    }
}

#[test]
fn concurrent_backups_serialize_cleanly_and_keep_strictly_three() {
    let dir = tempfile::tempdir().unwrap();
    let state = Arc::new(AppState::initialize(dir.path().to_path_buf()).unwrap());

    let mut handles = Vec::new();
    for worker in 0..4 {
        let st = Arc::clone(&state);
        handles.push(thread::spawn(move || {
            for round in 0..3 {
                let _guard = st.backup_lock.lock().unwrap();
                st.with_conn(|conn| {
                    backup::create_backup(
                        conn,
                        &st.paths,
                        None,
                        &format!("c_{worker}_{round}"),
                    )?;
                    backup::apply_backup_retention(&st.paths)?;
                    Ok(())
                })
                .unwrap();
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }

    let disk_backups = count_managed_dirs(&state.paths.backups_dir, "hisab_backup_");
    assert_eq!(disk_backups.len(), 3);
    assert!(state.paths.db_path.exists());
}

#[test]
fn audit_corrupt_receipt_and_corrupt_pre_restore_do_not_evict_valid_generations() {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_owned()).unwrap();
    let (valid, damaged, receipt_path) = state.with_conn(|conn| {
        let receipt = storage::store_attachment_bytes(conn, &state.paths, "receipt.png", VALID_PNG)?;
        let receipt_path: String = conn.query_row(
            "SELECT relative_path FROM attachments WHERE id=?1", [&receipt.id], |row| row.get(0),
        )?;
        let mut valid = Vec::new();
        for label in ["old", "middle", "new"] {
            valid.push(backup::create_backup(conn, &state.paths, None, label)?);
        }
        let damaged = backup::create_backup(conn, &state.paths, None, "damaged_receipt")?;
        Ok((valid, damaged, receipt_path))
    }).unwrap();
    let damaged_path = Path::new(&damaged.path).join("attachments").join(receipt_path);
    let mut bytes = fs::read(&damaged_path).unwrap();
    bytes[0] ^= 1; // Same length, different checksum.
    fs::write(&damaged_path, bytes).unwrap();

    let pre = state.paths.backups_dir.join("pre_restore_20990101T000000Z_incomplete");
    fs::create_dir(&pre).unwrap();
    fs::write(pre.join("hisab.db"), b"incomplete snapshot").unwrap();

    assert_eq!(backup::apply_backup_retention(&state.paths).unwrap(), 0);
    assert_eq!(backup::enforce_managed_retention(&state.paths).unwrap(), (0, 0));
    assert!(valid.iter().all(|backup| Path::new(&backup.path).is_dir()));
    assert!(pre.is_dir() && Path::new(&damaged.path).is_dir());
}
