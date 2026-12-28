#[path = "common/receipt_fixture.rs"]
mod receipt_fixture;

use base64::{engine::general_purpose::STANDARD, Engine as _};
use hisab_desktop_lib::{
    backup, db, models::{CreateCustomerInput, CreatePaymentInput},
    services::{customers, housekeeping, ledger}, state::AppState, storage,
};
use std::{fs, sync::Barrier, thread};

fn payment(party: &str, attachment: &str, amount: i64) -> CreatePaymentInput {
    CreatePaymentInput {
        customer_id: party.into(), payment_type: "received".into(),
        amount_paise: amount, payment_method: "bank".into(), reference_no: "QA-RECEIPT".into(),
        date: Some("2026-12-01".into()), notes: None, receipt_attachment_id: Some(attachment.into()),
        idempotency_key: "qa-compression-payment".into(), allow_duplicate: false,
    }
}

#[test]
fn uploads_share_exact_pixels_and_keep_original_fingerprints_across_restore() {
    let temp = tempfile::tempdir().unwrap();
    let restored_dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(temp.path().to_path_buf()).unwrap();
    let original = receipt_fixture::receipt_png(false, false);
    let alternate = receipt_fixture::receipt_png(true, false);
    assert_ne!(original, alternate);
    let (snapshot, attachment_id, raw_sha) = state.with_conn(|conn| {
        let pending = storage::store_attachment_from_base64(
            conn, &state.paths, "receipt.png", &STANDARD.encode(&original), false,
        )?;
        assert_eq!((pending.status.as_str(), pending.mime_type.as_str()), ("STAGING", "image/webp"));
        assert!(pending.size_bytes < original.len() as i64);
        let raw_sha = storage::sha256_bytes(&original);
        assert_ne!(pending.sha256, raw_sha);
        let other = storage::store_attachment_from_base64(
            conn, &state.paths, "alternate.png", &STANDARD.encode(&alternate), false,
        )?;
        assert_eq!(other.id, pending.id, "same decoded pixels must share one validated blob");
        let object = fs::read(storage::resolve_attachment_path(conn, &state.paths, &pending.id)?)?;
        assert_eq!(storage::sha256_bytes(&object), pending.sha256);
        assert_eq!(image::load_from_memory(&object).unwrap().to_rgba8(),
                   image::load_from_memory(&original).unwrap().to_rgba8());
        let preview = storage::get_attachment_preview(conn, &state.paths, &pending.id, false)?;
        assert_eq!(preview.data_url, format!("data:image/webp;base64,{}", STANDARD.encode(&object)));
        assert!(storage::get_attachment_preview(conn, &state.paths, &pending.id, true)?.is_thumbnail);

        let party = customers::create_customer(conn, CreateCustomerInput {
            name: "Compression QA".into(), phone: None, business_name: None, gst_number: None,
            address: None, notes: None, opening_balance_paise: Some(120_000), opening_date: None,
        })?;
        let before = customers::get_customer_by_id(conn, &party.id)?.current_due_paise;
        assert!(ledger::create_payment(conn, payment(&party.id, &pending.id, 0)).is_err());
        assert_eq!(customers::get_customer_by_id(conn, &party.id)?.current_due_paise, before);
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM transactions WHERE category='PAYMENT'", [], |r| r.get::<_,i64>(0))?, 0);
        assert_eq!(storage::get_attachment_preview(conn, &state.paths, &pending.id, false)?.info.status, "STAGING");
        let (paid, created) = ledger::create_payment(conn, payment(&party.id, &pending.id, 47_865))?;
        assert!(created);
        assert_eq!(paid.receipt_attachment_id.as_deref(), Some(pending.id.as_str()));
        assert_eq!(customers::get_customer_by_id(conn, &party.id)?.current_due_paise, 72_135);

        for upload in [&original, &alternate] {
            let hits = storage::check_attachment_duplicates(conn, upload)?;
            assert_eq!((hits.len(), hits[0].match_kind.as_str()), (1, "EXACT_SHA256"));
            assert_eq!(hits[0].attachment_id, pending.id);
        }
        let similar = receipt_fixture::receipt_png(false, true);
        assert!(storage::check_attachment_duplicates(conn, &similar)?
            .iter().any(|hit| hit.match_kind == "SIMILAR_IMAGE" && hit.attachment_id == pending.id));
        let raw = storage::store_attachment_from_base64(
            conn, &state.paths, "original.png", &STANDARD.encode(&original), true,
        )?;
        assert_ne!(raw.id, pending.id);
        assert_eq!(fs::read(storage::resolve_attachment_path(conn, &state.paths, &raw.id)?)?, original);
        assert!(storage::find_duplicate_payment_candidates(
            conn, &party.id, 1, "2026-12-02", "", Some(&raw.id),
        )?.has_potential_duplicate);

        assert!(!storage::find_duplicate_payment_candidates(
            conn, "different-customer", 47_865, "2026-12-01", "QA-RECEIPT", Some(&raw.id),
        )?.has_potential_duplicate);
        assert!(!storage::find_duplicate_payment_candidates_excluding(
            conn, &party.id, 47_865, "2026-12-01", "QA-RECEIPT", Some(&raw.id), Some(&paid.id),
        )?.has_potential_duplicate);
        let mut another = payment(&party.id, &pending.id, 47_865);
        another.reference_no.clear();
        another.idempotency_key = "confirmed-receipt".into();
        assert!(matches!(ledger::create_payment(conn, another.clone()),
            Err(hisab_desktop_lib::error::AppError::Conflict(_))));
        another.allow_duplicate = true;
        assert!(ledger::create_payment(conn, another.clone())?.1);
        assert!(!ledger::create_payment(conn, another)?.1);
        assert_eq!(customers::get_customer_by_id(conn, &party.id)?.current_due_paise, 24_270);
        let backup = backup::create_backup(conn, &state.paths, None, "compression")?;
        assert_eq!(backup.attachment_count, 1, "cancelled original belongs outside backups");
        let raw_path = storage::resolve_attachment_path(conn, &state.paths, &raw.id)?;
        conn.execute("UPDATE attachments SET created_at='2001-01-01T00:00:00Z' WHERE id=?1", [&raw.id])?;
        let hk = housekeeping::run_automatic_housekeeping(conn, &state.paths)?;
        assert_eq!(hk.stale_staging_attachments_deleted, 1);
        assert!(!raw_path.exists());
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM attachment_upload_fingerprints WHERE attachment_id=?1",
            [&raw.id], |r| r.get::<_,i64>(0))?, 0);
        assert!(storage::resolve_attachment_path(conn, &state.paths, &pending.id)?.is_file());
        Ok((backup.path, pending.id, raw_sha))
    }).unwrap();
    let restored = AppState::initialize(restored_dir.path().to_path_buf()).unwrap();
    restored.restore_from_backup_folder(std::path::Path::new(&snapshot)).unwrap();
    restored.with_conn(|conn| {
        let hits = storage::check_attachment_duplicates(conn, &alternate)?;
        assert_eq!((hits.len(), hits[0].attachment_id.as_str()), (1, attachment_id.as_str()));
        let preview = storage::get_attachment_preview(conn, &restored.paths, &attachment_id, false)?;
        assert_eq!(preview.info.mime_type, "image/webp");
        assert_ne!(preview.info.sha256, raw_sha);
        assert_eq!(storage::sha256_file(&storage::resolve_attachment_path(conn, &restored.paths, &attachment_id)?)?, preview.info.sha256);
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM attachments", [], |r| r.get::<_,i64>(0))?, 1);
        assert_eq!(conn.query_row("SELECT current_due_paise FROM customers", [], |r| r.get::<_,i64>(0))?, 24_270);
        assert!(db::verify_foreign_keys(conn)?);
        Ok(())
    }).unwrap();
}

#[test]
fn competing_connections_publish_one_blob_and_guard_invalid_images() {
    let root = tempfile::tempdir().unwrap();
    let app = AppState::initialize(root.path().to_path_buf()).unwrap();
    let fixture = receipt_fixture::receipt_png(false, false);
    let barrier = Barrier::new(2);
    let ids = thread::scope(|scope| {
        let jobs: Vec<_> = (0..2).map(|_| scope.spawn(|| {
            let conn = db::open_connection(&app.paths.db_path).unwrap();
            barrier.wait();
            storage::store_attachment_bytes(&conn, &app.paths, "same.png", &fixture).unwrap().id
        })).collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect::<Vec<_>>()
    });
    assert_eq!(ids[0], ids[1]);

    app.with_conn(|conn| {
        let bad = &fixture[..25];
        assert!(storage::store_attachment_bytes(conn, &app.paths, "invalid.png", bad).is_err());
        let mut excess = fixture.clone();
        excess[16..20].copy_from_slice(&10_000u32.to_be_bytes());
        // Fix the IHDR CRC to test the actual dimensions guard.
        let mut crc = !0u32;
        for &byte in &excess[12..29] {
            crc ^= u32::from(byte);
            for _ in 0..8 { crc = if crc & 1 != 0 { (crc >> 1) ^ 0xedb88320 } else { crc >> 1 }; }
        }
        excess[29..33].copy_from_slice(&(!crc).to_be_bytes());
        assert!(storage::store_attachment_bytes(conn, &app.paths, "oversized.png", &excess).is_err());
        let safe = storage::get_attachment_preview(conn, &app.paths, &ids[0], false)?;
        let already = STANDARD.decode(safe.data_url.split_once(',').unwrap().1).unwrap();
        assert_eq!(storage::store_attachment_bytes(conn, &app.paths, "optimized.webp", &already)?.sha256, safe.info.sha256);
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM attachments", [], |r| r.get::<_,i64>(0))?, 1);
        let pdf = b"%PDF-1.4\n% Synthetic preserved document\n%%EOF";
        let document = storage::store_attachment_bytes(conn, &app.paths, "document.pdf", pdf)?;
        assert_eq!(document.sha256, storage::sha256_bytes(pdf));
        assert_eq!(fs::read(storage::resolve_attachment_path(conn, &app.paths, &document.id)?)?, pdf);
        assert_eq!(fs::read_dir(&app.paths.staging_dir)?.count(), 0);
        Ok(())
    }).unwrap();
}

#[test]
fn schema_seven_backup_restores_without_rewriting_legacy_attachment() {
    let dir = tempfile::tempdir().unwrap();
    let dest_dir = tempfile::tempdir().unwrap();
    let state = AppState::initialize(dir.path().to_path_buf()).unwrap();
    let original = receipt_fixture::receipt_png(false, false);
    let (path, id) = state.with_conn(|conn| {
        let att = storage::store_attachment_from_base64(conn, &state.paths, "legacy.png", &STANDARD.encode(&original), true)?;
        conn.execute("UPDATE attachments SET status='COMMITTED' WHERE id=?1", [&att.id])?;
        conn.execute_batch(include_str!("fixtures/drop_v23_product_analysis.sql"))?;
        conn.execute_batch(include_str!("fixtures/drop_v22_financial_daily_totals.sql"))?;
        conn.execute_batch(include_str!("fixtures/drop_v20_search_projections.sql"))?;
        conn.execute_batch(include_str!("fixtures/drop_v17_performance_objects.sql"))?;
        conn.execute_batch(
            "DROP TABLE attachment_upload_fingerprints;
             ALTER TABLE cloud_backup_settings DROP COLUMN include_attachments;
             ALTER TABLE cloud_backup_settings DROP COLUMN latest_cloud_archive_size_bytes;
             ALTER TABLE cloud_backup_settings DROP COLUMN latest_cloud_archive_attachments_included;
             ALTER TABLE cloud_backup_settings DROP COLUMN last_cloud_backup_at;
             ALTER TABLE cloud_backup_records DROP COLUMN attachments_included;
             DROP TRIGGER payment_rollup_insert;
             DROP TRIGGER payment_rollup_delete;
             DROP TRIGGER payment_rollup_update;
             DROP TABLE payment_daily_rollups;
             DELETE FROM schema_migrations WHERE version >= 8;"
        )?;
        let backup = backup::create_backup(conn, &state.paths, None, "v7")?;
        Ok((backup.path, att.id))
    }).unwrap();
    let dest = AppState::initialize(dest_dir.path().to_path_buf()).unwrap();
    dest.restore_from_backup_folder(std::path::Path::new(&path)).unwrap();
    dest.with_conn(|conn| {
        let object = storage::resolve_attachment_path(conn, &dest.paths, &id)?;
        assert_eq!(fs::read(&object)?, original);
        assert_eq!(storage::check_attachment_duplicates(conn, &original)?[0].attachment_id, id);
        assert_eq!(conn.query_row("SELECT MAX(version) FROM schema_migrations", [], |r| r.get::<_,i64>(0))?, db::SCHEMA_VERSION);
        assert!(db::verify_foreign_keys(conn)?);
        Ok(())
    }).unwrap();
}
