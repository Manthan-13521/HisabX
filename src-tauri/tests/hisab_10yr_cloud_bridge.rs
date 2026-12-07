//! Opt-in Live Dual-Cloud (Google Drive + Cloudflare R2) Bridge for 10-Year Adaptive QA.
//! Designed to cross-compile for x86_64-pc-windows-msvc and execute inside the clean
//! Windows VM session holding real OS keyring tokens, or on Mac if keyring tokens exist.

use hisab_desktop_lib::{
    backup::validate_and_restore_backup,
    cloud::{
        crypto::{decrypt_backup_file_to_folder, read_encrypted_archive_header},
        google_drive,
        r2::{self, R2Config},
        secrets::OsKeyringStore,
        sort_remote_backups_desc, CloudRemoteBackup, CLOUD_RETENTION_KEEP_COUNT,
    },
    db::{open_connection, verify_db_integrity, verify_foreign_keys},
    services::{accounting::get_trial_balance, health::count_balance_mismatches},
    state::AppState,
    storage::{reconcile_attachments, sha256_file},
};
use rusqlite::Connection;
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

fn env_or_panic(k: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| panic!("Missing required env var {k}"))
}

fn find_windows_hisab_db() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    for env_key in ["LOCALAPPDATA", "APPDATA"] {
        if let Some(base) = std::env::var_os(env_key).map(PathBuf::from) {
            for sub in ["com.hisab.business", "com.hisab.desktop", "Hisab Desktop", "Hisab", "hisab-desktop"] {
                candidates.push(base.join(sub).join("hisab.db"));
                candidates.push(base.join(sub).join("data").join("hisab.db"));
            }
        }
    }
    candidates.into_iter().find(|p| p.is_file())
}

fn load_google_client_config() -> (String, String, Option<String>) {
    if let Ok(cid) = std::env::var("HISAB_GOOGLE_CLIENT_ID") {
        let ep = std::env::var("HISAB_GOOGLE_ENDPOINT_OVERRIDE").unwrap_or_default();
        let fid = std::env::var("HISAB_GOOGLE_FOLDER_ID").ok().filter(|s| !s.is_empty());
        return (cid, ep, fid);
    }
    if let Some(dbp) = find_windows_hisab_db() {
        if let Ok(conn) = Connection::open(&dbp) {
            if let Ok((cid, ep, fid)) = conn.query_row(
                "SELECT google_client_id, google_endpoint_override, google_folder_id FROM cloud_backup_settings WHERE id = 1",
                [],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
            ) {
                if !cid.trim().is_empty() {
                    return (
                        cid,
                        ep,
                        if fid.trim().is_empty() { None } else { Some(fid) },
                    );
                }
            }
        }
    }
    panic!("Google client_id not found in HISAB_GOOGLE_CLIENT_ID or local Hisab DB");
}

fn load_r2_config(secrets: &OsKeyringStore) -> R2Config {
    if let (Ok(account_id), Ok(bucket_name), Ok(access_key_id), Ok(secret_access_key)) = (
        std::env::var("HISAB_R2_ACCOUNT_ID"),
        std::env::var("HISAB_R2_BUCKET"),
        std::env::var("HISAB_R2_ACCESS_KEY_ID"),
        std::env::var("HISAB_R2_SECRET_ACCESS_KEY"),
    ) {
        return R2Config {
            account_id,
            bucket_name,
            access_key_id,
            secret_access_key,
            endpoint_override: std::env::var("HISAB_R2_ENDPOINT_OVERRIDE").unwrap_or_default(),
        };
    }
    if let (Ok(acc), Ok(bucket)) = (
        std::env::var("HISAB_R2_ACCOUNT_ID"),
        std::env::var("HISAB_R2_BUCKET"),
    ) {
        let ep = std::env::var("HISAB_R2_ENDPOINT_OVERRIDE").unwrap_or_default();
        return R2Config::load_from_secrets(secrets, &acc, &bucket, &ep).unwrap();
    }
    if let Some(dbp) = find_windows_hisab_db() {
        if let Ok(conn) = Connection::open(&dbp) {
            if let Ok((acc, bucket, ep)) = conn.query_row(
                "SELECT r2_account_id, r2_bucket_name, r2_endpoint_override FROM cloud_backup_settings WHERE id = 1",
                [],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
            ) {
                if let Ok(cfg) = R2Config::load_from_secrets(secrets, &acc, &bucket, &ep) {
                    return cfg;
                }
            }
        }
    }
    panic!("R2 config not provided via env vars or OS keyring");
}

fn verify_restored_archive(enc_path: &Path, recovery_pass: &str, label: &str) {
    let stage_dir = tempfile::tempdir().unwrap();
    let decrypted_dir = stage_dir.path().join("unpacked");
    let header = decrypt_backup_file_to_folder(enc_path, recovery_pass, &decrypted_dir).unwrap();

    let restore_root = stage_dir.path().join("restored_profile");
    let app = AppState::initialize(restore_root.clone()).unwrap();
    let paths = app.paths.clone();
    drop(app);

    validate_and_restore_backup(&paths, &decrypted_dir).unwrap();
    let conn = open_connection(&paths.db_path).unwrap();
    verify_db_integrity(&conn).unwrap();
    verify_foreign_keys(&conn).unwrap();
    assert_eq!(count_balance_mismatches(&conn).unwrap(), 0);
    let tb = get_trial_balance(&conn, None).unwrap();
    assert!(
        tb.is_balanced,
        "[{label}] trial balance out of balance: dr={} cr={}",
        tb.total_debit_paise, tb.total_credit_paise
    );
    assert!(
        reconcile_attachments(&conn, &paths).unwrap().is_empty(),
        "[{label}] reconcile_attachments reported missing or orphaned attachments"
    );
    let tx_count: i64 = conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0)).unwrap();
    let att_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM attachments WHERE status = 'COMMITTED'", [], |r| r.get(0))
        .unwrap();
    println!(
        "RESTORE_VERIFIED[{label}] biz={} backup_id={} tb_dr={} tx_count={} committed_att={}",
        header.business_id, header.backup_id, tb.total_debit_paise, tx_count, att_count
    );
}

fn open_secrets() -> OsKeyringStore {
    let ns = std::env::var("HISAB_KEYRING_NAMESPACE").unwrap_or_else(|_| "com.hisab.business".into());
    OsKeyringStore::new(ns)
}

#[test]
#[ignore = "live Google Drive + Cloudflare R2 connectivity preflight"]
fn cloud_01_connectivity_preflight() {
    let prov = std::env::var("HISAB_PROVIDER").unwrap_or_else(|_| "all".into());
    let secrets = open_secrets();
    if prov == "all" || prov == "gdrive" {
        let (client_id, ep, fid) = load_google_client_config();
        let quota = google_drive::get_quota_and_user(&secrets, &client_id, &ep).unwrap();
        let folder_id = google_drive::ensure_hisab_folder(&secrets, &client_id, &ep, fid.as_deref()).unwrap();
        let drive_list = google_drive::list_managed_backups(&secrets, &client_id, &ep, Some(&folder_id), None).unwrap();
        println!(
            "PREFLIGHT_GDRIVE_OK email={} folder={} used={:?} limit={:?} backups={}",
            quota.email, folder_id, quota.quota_used_bytes, quota.quota_limit_bytes, drive_list.len()
        );
    }
    if prov == "all" || prov == "r2" {
        let r2_cfg = load_r2_config(&secrets);
        r2::test_connection(&r2_cfg).unwrap();
        let r2_list = r2::list_managed_backups(&r2_cfg, None).unwrap();
        println!(
            "PREFLIGHT_R2_OK bucket={} backups={}",
            r2_cfg.bucket_name, r2_list.len()
        );
    }
}

#[test]
#[ignore = "live Google Drive + Cloudflare R2 archive upload, verification & latest-2 rotation"]
fn cloud_02_upload_and_rotate_archive() {
    let prov = std::env::var("HISAB_PROVIDER").unwrap_or_else(|_| "all".into());
    let enc_path = PathBuf::from(env_or_panic("HISAB_ENC_PATH"));
    let remote_name = std::env::var("HISAB_REMOTE_NAME").unwrap_or_else(|_| {
        enc_path.file_name().unwrap().to_string_lossy().into_owned()
    });
    let secrets = open_secrets();
    let (header, _, _) = read_encrypted_archive_header(&enc_path).unwrap();
    let enc_sha = sha256_file(&enc_path).unwrap();
    let enc_len = fs::metadata(&enc_path).unwrap().len();

    if prov == "all" || prov == "gdrive" {
        let (client_id, ep, fid) = load_google_client_config();
        let t_drv = Instant::now();
        let folder_id = google_drive::ensure_hisab_folder(&secrets, &client_id, &ep, fid.as_deref()).unwrap();
        let drv_up = google_drive::upload_and_verify_backup(
            &secrets,
            &client_id,
            &ep,
            &folder_id,
            &enc_path,
            &remote_name,
            &header.business_id,
            &header.business_name,
            &header.backup_id,
            &header.created_at,
            &enc_sha,
            &header.manifest_sha256,
            header.plaintext_size_bytes,
            &header.dataset_fingerprint,
        )
        .unwrap();
        let mut drv_list = google_drive::list_managed_backups(
            &secrets,
            &client_id,
            &ep,
            Some(&folder_id),
            Some(&header.business_id),
        )
        .unwrap();
        sort_remote_backups_desc(&mut drv_list);
        assert!(drv_list.iter().any(|b| b.remote_id == drv_up.remote_id && b.verified));
        let mut drv_rotated = 0usize;
        for old in drv_list.iter().skip(CLOUD_RETENTION_KEEP_COUNT) {
            google_drive::delete_managed_backup_permanently(
                &secrets,
                &client_id,
                &ep,
                &old.remote_id,
                &header.business_id,
            )
            .unwrap();
            drv_rotated += 1;
        }
        let drv_final = google_drive::list_managed_backups(
            &secrets,
            &client_id,
            &ep,
            Some(&folder_id),
            Some(&header.business_id),
        )
        .unwrap();
        assert!(drv_final.len() <= CLOUD_RETENTION_KEEP_COUNT);
        let drv_bytes: u64 = drv_final.iter().map(|b| b.ciphertext_size_bytes).sum();
        let drv_sec = t_drv.elapsed().as_secs_f64();
        let quota = google_drive::get_quota_and_user(&secrets, &client_id, &ep).unwrap();
        println!(
            "SYNC_GDRIVE_OK backup_id={} sha={} enc_bytes={enc_len} sec={drv_sec:.2} active={} rotated={drv_rotated} cloud_bytes={drv_bytes} quota_used={:?}",
            header.backup_id, enc_sha, drv_final.len(), quota.quota_used_bytes
        );
    }

    if prov == "all" || prov == "r2" {
        let r2_cfg = load_r2_config(&secrets);
        let t_r2 = Instant::now();
        let r2_up = r2::upload_and_verify_backup(
            &r2_cfg,
            &enc_path,
            &header.business_id,
            &header.business_name,
            &header.backup_id,
            &header.created_at,
            &enc_sha,
            &header.manifest_sha256,
            header.plaintext_size_bytes,
            &header.dataset_fingerprint,
        )
        .unwrap();
        let mut r2_list = r2::list_managed_backups(&r2_cfg, Some(&header.business_id)).unwrap();
        sort_remote_backups_desc(&mut r2_list);
        assert!(r2_list.iter().any(|b| b.remote_id == r2_up.remote_id && b.verified));
        let mut r2_rotated = 0usize;
        for old in r2_list.iter().skip(CLOUD_RETENTION_KEEP_COUNT) {
            r2::delete_managed_backup(&r2_cfg, &old.remote_id, &header.business_id).unwrap();
            r2_rotated += 1;
        }
        let r2_final = r2::list_managed_backups(&r2_cfg, Some(&header.business_id)).unwrap();
        assert!(r2_final.len() <= CLOUD_RETENTION_KEEP_COUNT);
        let r2_bytes: u64 = r2_final.iter().map(|b| b.ciphertext_size_bytes).sum();
        let r2_sec = t_r2.elapsed().as_secs_f64();
        println!(
            "SYNC_R2_OK backup_id={} sha={} enc_bytes={enc_len} sec={r2_sec:.2} active={} rotated={r2_rotated} cloud_bytes={r2_bytes}",
            header.backup_id, enc_sha, r2_final.len()
        );
    }
}

#[test]
#[ignore = "live independent provider failure isolation + wrong password rejection"]
fn cloud_03_failure_isolation_and_bad_password() {
    let enc_path = PathBuf::from(env_or_panic("HISAB_ENC_PATH"));
    let recovery_pass = env_or_panic("HISAB_RECOVERY_PASS");
    let secrets = open_secrets();
    let (client_id, ep, fid) = load_google_client_config();
    let (header, _, _) = read_encrypted_archive_header(&enc_path).unwrap();
    let enc_sha = sha256_file(&enc_path).unwrap();

    // 1. Failing R2 config (invalid secret/bucket) must not block Google Drive upload or listing
    let broken_r2 = R2Config {
        account_id: "invalidaccount0000".into(),
        bucket_name: "nonexistent-bucket".into(),
        access_key_id: "badkey".into(),
        secret_access_key: "badsecret".into(),
        endpoint_override: String::new(),
    };
    assert!(r2::test_connection(&broken_r2).is_err());

    let folder_id = google_drive::ensure_hisab_folder(&secrets, &client_id, &ep, fid.as_deref()).unwrap();
    let drv_list: Vec<CloudRemoteBackup> = google_drive::list_managed_backups(
        &secrets,
        &client_id,
        &ep,
        Some(&folder_id),
        Some(&header.business_id),
    )
    .unwrap();
    assert!(!drv_list.is_empty(), "Google Drive must remain operational despite broken R2");

    // 2. Wrong passphrase rejection test
    let bad_dir = tempfile::tempdir().unwrap();
    let res_bad = decrypt_backup_file_to_folder(&enc_path, "WrongPassphrase99!", bad_dir.path());
    assert!(res_bad.is_err(), "Wrong recovery passphrase must fail cleanly");

    // 3. Correct passphrase succeeds
    let ok_dir = tempfile::tempdir().unwrap();
    let ok_hdr = decrypt_backup_file_to_folder(&enc_path, &recovery_pass, ok_dir.path()).unwrap();
    assert_eq!(ok_hdr.business_id, header.business_id);
    assert_eq!(sha256_file(&enc_path).unwrap(), enc_sha);

    println!("ISOLATION_AND_WRONG_PASS_OK");
}

#[test]
#[ignore = "live Google Drive + R2 download, decrypt, and restore verification (both kept versions)"]
fn cloud_04_download_decrypt_and_restore() {
    let prov = std::env::var("HISAB_PROVIDER").unwrap_or_else(|_| "all".into());
    let biz_id = std::env::var("HISAB_BIZ_ID").unwrap_or_else(|_| "hisab-10yr-biz".into());
    let recovery_pass = env_or_panic("HISAB_RECOVERY_PASS");
    let secrets = open_secrets();
    let dl_tmp = tempfile::tempdir().unwrap();
    let mut drv_cnt = 0usize;
    let mut r2_cnt = 0usize;

    if prov == "all" || prov == "gdrive" {
        let (client_id, ep, fid) = load_google_client_config();
        let folder_id = google_drive::ensure_hisab_folder(&secrets, &client_id, &ep, fid.as_deref()).unwrap();
        let mut drv_list = google_drive::list_managed_backups(
            &secrets,
            &client_id,
            &ep,
            Some(&folder_id),
            Some(&biz_id),
        )
        .unwrap();
        sort_remote_backups_desc(&mut drv_list);
        assert!(!drv_list.is_empty(), "No Google Drive backups found for {biz_id}");
        drv_cnt = drv_list.len();
        for (idx, b) in drv_list.iter().enumerate() {
            let t0 = Instant::now();
            let dest = dl_tmp.path().join(format!("drv_{idx}.hisab.enc"));
            google_drive::download_verified_backup(&secrets, &client_id, &ep, b, &dest).unwrap();
            println!(
                "DRV_DL_OK idx={idx} backup_id={} sec={:.2} bytes={}",
                b.backup_id,
                t0.elapsed().as_secs_f64(),
                fs::metadata(&dest).unwrap().len()
            );
            verify_restored_archive(&dest, &recovery_pass, &format!("gdrive_v{idx}"));
        }
    }

    if prov == "all" || prov == "r2" {
        let r2_cfg = load_r2_config(&secrets);
        let mut r2_list = r2::list_managed_backups(&r2_cfg, Some(&biz_id)).unwrap();
        sort_remote_backups_desc(&mut r2_list);
        assert!(!r2_list.is_empty(), "No R2 backups found for {biz_id}");
        r2_cnt = r2_list.len();
        for (idx, b) in r2_list.iter().enumerate() {
            let t0 = Instant::now();
            let dest = dl_tmp.path().join(format!("r2_{idx}.hisab.enc"));
            r2::download_verified_backup(&r2_cfg, b, &dest).unwrap();
            println!(
                "R2_DL_OK idx={idx} backup_id={} sec={:.2} bytes={}",
                b.backup_id,
                t0.elapsed().as_secs_f64(),
                fs::metadata(&dest).unwrap().len()
            );
            verify_restored_archive(&dest, &recovery_pass, &format!("r2_v{idx}"));
        }
    }
    println!("CLOUD_RESTORE_ALL_VERSIONS_VERIFIED drv_count={drv_cnt} r2_count={r2_cnt}");
}
