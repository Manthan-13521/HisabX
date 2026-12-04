use aquasync_business_desktop_lib::{
    backup, db, error::AppError, models::CreateCustomerInput, services::customers, state::AppState,
    storage,
};
use rusqlite::Connection;
use std::{fs, path::Path};

const RECEIPT_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, 0x49, 0x44, 0x41, 0x54,
    0x78, 0x9c, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0d, 0x0a, 0x2d, 0xb4, 0, 0, 0, 0, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

#[test]
fn initialized_data_directory_fails_closed_when_database_is_missing() {
    let fixture = tempfile::tempdir().unwrap();
    let state = AppState::initialize(fixture.path().to_path_buf()).unwrap();
    let db_path = state.paths.db_path.clone();
    let instance = state
        .with_conn(|conn| db::get_db_instance_id(conn))
        .unwrap();
    drop(state);

    let moved_path = db_path.with_file_name("parked-fixture.db");
    fs::rename(&db_path, &moved_path).unwrap();
    assert!(matches!(
        AppState::initialize(fixture.path().to_path_buf()),
        Err(AppError::Storage(message)) if message.contains("database is missing")
    ));
    assert!(!db_path.exists());

    fs::rename(moved_path, db_path).unwrap();
    let reopened = AppState::initialize(fixture.path().to_path_buf()).unwrap();
    assert_eq!(
        reopened.with_conn(|c| db::get_db_instance_id(c)).unwrap(),
        instance
    );
}

#[test]
fn backup_creation_rejects_missing_committed_attachment_without_publication() {
    let fixture = tempfile::tempdir().unwrap();
    let state = AppState::initialize(fixture.path().to_path_buf()).unwrap();
    let attachment = state
        .with_conn(|conn| {
            storage::store_attachment_bytes(conn, &state.paths, "receipt.png", RECEIPT_PNG)
        })
        .unwrap();
    let relative_path: String = state
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT relative_path FROM attachments WHERE id = ?1",
                [&attachment.id],
                |r| r.get(0),
            )?)
        })
        .unwrap();
    fs::remove_file(state.paths.attachments_dir.join(relative_path)).unwrap();

    assert!(matches!(
        state.with_conn(|conn| backup::create_backup(conn, &state.paths, None, "missing")),
        Err(AppError::Storage(message)) if message.contains("Cannot back up attachment")
    ));
    assert!(fs::read_dir(&state.paths.backups_dir)
        .unwrap()
        .next()
        .is_none());
    assert_eq!(
        state
            .with_conn(|conn| {
                Ok(conn.query_row(
                    "SELECT status FROM attachments WHERE id = ?1",
                    [&attachment.id],
                    |r| r.get::<_, String>(0),
                )?)
            })
            .unwrap(),
        "COMMITTED"
    );
}

#[test]
fn incomplete_backup_is_rejected_before_replacing_live_database_and_attachment() {
    let fixture = tempfile::tempdir().unwrap();
    let state = AppState::initialize(fixture.path().to_path_buf()).unwrap();
    let attachment = state
        .with_conn(|conn| {
            storage::store_attachment_bytes(conn, &state.paths, "receipt.png", RECEIPT_PNG)
        })
        .unwrap();
    let backup_entry = state
        .with_conn(|conn| backup::create_backup(conn, &state.paths, None, "partial"))
        .unwrap();
    let backup_path = Path::new(&backup_entry.path);
    let manifest_path = backup_path.join("manifest.json");
    let mut manifest: backup::BackupManifest =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    assert_eq!(manifest.attachments.len(), 1);
    let file = backup_path
        .join("attachments")
        .join(&manifest.attachments[0].relative_path);
    manifest.attachments.clear();
    fs::write(manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    fs::remove_file(file).unwrap();

    let db_before = state
        .with_conn(|conn| db::get_db_instance_id(conn))
        .unwrap();
    assert!(matches!(
        state.restore_from_backup_folder(backup_path),
        Err(AppError::Validation(message)) if message.contains("does not match the database attachment records")
    ));
    assert!(!fs::read_dir(&state.paths.backups_dir)
        .unwrap()
        .any(|entry| entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("pre_restore_")));
    let preview = state
        .with_conn(|conn| {
            storage::get_attachment_preview(conn, &state.paths, &attachment.id, false)
        })
        .unwrap();
    assert_eq!(preview.info.sha256, storage::sha256_bytes(RECEIPT_PNG));
    assert_eq!(
        state
            .with_conn(|conn| db::get_db_instance_id(conn))
            .unwrap(),
        db_before
    );
    assert_integrity(&state);
}

#[test]
fn restore_filesystem_conflict_keeps_existing_database_and_record() {
    let fixture = tempfile::tempdir().unwrap();
    let source = AppState::initialize(fixture.path().join("source")).unwrap();
    let backup_entry = source
        .with_conn(|conn| backup::create_backup(conn, &source.paths, None, "restore-fixture"))
        .unwrap();
    let target = AppState::initialize(fixture.path().join("target")).unwrap();
    let instance = target
        .with_conn(|conn| db::get_db_instance_id(conn))
        .unwrap();
    let customer = target
        .with_conn(|conn| {
            customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Existing fixture customer".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                },
            )
        })
        .unwrap();

    fs::remove_dir(&target.paths.objects_dir).unwrap();
    let conflicting_bytes = b"A regular file at the synthetic attachment storage path";
    fs::write(&target.paths.objects_dir, conflicting_bytes).unwrap();
    assert!(matches!(
        target.restore_from_backup_folder(Path::new(&backup_entry.path)),
        Err(AppError::Storage(_)),
    ));
    assert_eq!(
        target
            .with_conn(|conn| db::get_db_instance_id(conn))
            .unwrap(),
        instance
    );
    let name = target
        .with_conn(|conn| {
            Ok(conn.query_row(
                "SELECT name FROM customers WHERE id=?1",
                [&customer.id],
                |r| r.get::<_, String>(0),
            )?)
        })
        .unwrap();
    assert_eq!(name, customer.name);
    assert_eq!(
        fs::read(&target.paths.objects_dir).unwrap(),
        conflicting_bytes
    );
    assert_integrity(&target);
}

fn assert_integrity(state: &AppState) {
    state
        .with_conn(|conn: &mut Connection| {
            db::verify_db_integrity(conn)?;
            assert!(db::verify_foreign_keys(conn)?);
            Ok(())
        })
        .unwrap();
}
