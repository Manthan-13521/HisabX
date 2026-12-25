//! Remediation regression suite for:
//! 1. Fail-closed isolation (default OS dir, symlink, keyring namespace, live cloud egress).
//! 2. Orphaned `.staging_*` and `.cloud-*` startup cleanup without touching active restores or valid backups.
//! 3. Interrupted/truncated cloud download cleanup & safe retry without corrupting local state.
//! 4. Large-archive in-place encryption/decryption & restore integrity.
//! 5. Scheduled cloud backup recovery across offline failures, app restart, and overdue triggers.

use hisab_desktop_lib::{
    backup,
    cloud::{
        crypto::{decrypt_backup_file_to_folder, encrypt_backup_folder_to_file},
        google_drive,
        r2::{self, R2Config},
        secrets::{
            MemorySecretStore, SecretStore, SECRET_R2_ACCESS_KEY_ID, SECRET_R2_SECRET_ACCESS_KEY,
            SECRET_RECOVERY_PASSWORD,
        },
        sync, CloudRemoteBackup,
    },
    models::CreateCustomerInput,
    services::customers,
    state::{ensure_isolated_data_dir, AppState},
    storage,
};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

static ENV_GUARD: Mutex<()> = Mutex::new(());

struct EnvRestoreGuard(Vec<(&'static str, Option<std::ffi::OsString>)>);

impl EnvRestoreGuard {
    fn set(pairs: &[(&'static str, Option<&str>)]) -> Self {
        let mut prev = Vec::new();
        for (k, v) in pairs {
            prev.push((*k, std::env::var_os(k)));
            match v {
                Some(val) => unsafe { std::env::set_var(k, val) },
                None => unsafe { std::env::remove_var(k) },
            }
        }
        Self(prev)
    }
}

impl Drop for EnvRestoreGuard {
    fn drop(&mut self) {
        for (k, v) in self.0.drain(..) {
            match v {
                Some(val) => unsafe { std::env::set_var(k, val) },
                None => unsafe { std::env::remove_var(k) },
            }
        }
    }
}

const VALID_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0a, 0x49, 0x44, 0x41, 0x54,
    0x78, 0x9c, 0x63, 0, 1, 0, 0, 5, 0, 1, 0x0d, 0x0a, 0x2d, 0xb4, 0, 0, 0, 0, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

#[test]
fn fail_closed_isolation_blocks_default_dirs_symlinks_default_keyring_and_live_cloud() {
    let _guard = ENV_GUARD.lock().unwrap();
    let temp = tempfile::tempdir().unwrap();
    let fake_home = temp.path().join("home");
    let default_mac = fake_home
        .join("Library")
        .join("Application Support")
        .join("com.hisab.business");
    let default_win = temp
        .path()
        .join("localappdata")
        .join("com.hisab.business");
    fs::create_dir_all(&default_mac).unwrap();
    fs::create_dir_all(&default_win).unwrap();

    let _env = EnvRestoreGuard::set(&[
        ("HISAB_FORBID_DEFAULT_DATA_DIR", Some("1")),
        ("HISAB_FAIL_CLOSED_ISOLATION", Some("1")),
        ("HOME", Some(fake_home.to_str().unwrap())),
        ("LOCALAPPDATA", Some(temp.path().join("localappdata").to_str().unwrap())),
        ("HISAB_SECRET_BACKEND", None),
        ("HISAB_KEYRING_NAMESPACE", None),
        ("HISAB_ALLOW_LIVE_CLOUD", None),
    ]);

    assert!(ensure_isolated_data_dir(&default_mac, None).is_err());
    assert!(ensure_isolated_data_dir(&default_win.join("data"), None).is_err());
    assert!(ensure_isolated_data_dir(temp.path().join("any").as_path(), Some(&temp.path().join("any"))).is_err());

    #[cfg(unix)]
    {
        let link_path = temp.path().join("sneaky-link");
        std::os::unix::fs::symlink(&default_mac, &link_path).unwrap();
        assert!(ensure_isolated_data_dir(&link_path.join("sub"), None).is_err());
    }

    let isolated_dir = temp.path().join("isolated-hisab-dataset");
    // Must refuse implicit keyring namespace under fail-closed isolation
    assert!(AppState::initialize(isolated_dir.clone()).is_err());

    // Must allow isolated dir + memory secret store
    let _env2 = EnvRestoreGuard::set(&[
        ("HISAB_FORBID_DEFAULT_DATA_DIR", Some("1")),
        ("HISAB_SECRET_BACKEND", Some("memory")),
        ("HISAB_ALLOW_LIVE_CLOUD", None),
    ]);
    let st = AppState::initialize(isolated_dir.clone()).unwrap();

    // Must refuse non-loopback cloud endpoints in isolated mode
    let r2_live = R2Config {
        account_id: "acct123".into(),
        bucket_name: "hisab-bucket".into(),
        access_key_id: "k".into(),
        secret_access_key: "s".into(),
        endpoint_override: String::new(),
    };
    assert!(r2_live.resolve_endpoint().is_err());
    assert!(google_drive::GoogleDriveEndpoints::resolve_checked("").is_err());

    // Must permit loopback mock endpoints in isolated mode
    let r2_local = R2Config {
        endpoint_override: "http://127.0.0.1:9999".into(),
        ..r2_live
    };
    assert!(r2_local.resolve_endpoint().is_ok());
    assert!(google_drive::GoogleDriveEndpoints::resolve_checked("http://127.0.0.1:9999").is_ok());
    drop(st);
}

#[test]
fn orphaned_staging_cleanup_respects_pending_restores_and_keeps_valid_backups() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_path_buf();

    let state = AppState::initialize_with_secrets(root.clone(), Arc::new(MemorySecretStore::new())).unwrap();
    let bkp = state
        .with_conn(|conn| backup::create_backup(conn, &state.paths, None, "valid_keep"))
        .unwrap();
    let orphan_bkp = state
        .paths
        .backups_dir
        .join(".staging_hisab_backup_20261205T000000Z_crashed");
    let orphan_cloud = state.paths.data_dir.join(".cloud-staging-crashed");
    let custom_dir = state.paths.backups_dir.join("external_user_folder");
    fs::create_dir_all(&orphan_bkp).unwrap();
    fs::write(orphan_bkp.join("hisab.db"), b"partial").unwrap();
    fs::create_dir_all(&orphan_cloud).unwrap();
    fs::create_dir_all(&custom_dir).unwrap();
    fs::write(custom_dir.join("notes.txt"), b"keep-me").unwrap();

    // When a restore lock/pending marker is present, cleanup must refuse to delete anything
    let pending_marker = state.paths.data_dir.join(".hisab-restore-pending");
    fs::write(&pending_marker, b"1").unwrap();
    assert_eq!(backup::cleanup_orphaned_staging_dirs(&state.paths).unwrap(), 0);
    assert!(orphan_bkp.exists());
    fs::remove_file(&pending_marker).unwrap();
    drop(state);

    // Next normal startup cleanly sweeps orphaned `.staging_*` and `.cloud-staging-*`
    let reopened =
        AppState::initialize_with_secrets(root, Arc::new(MemorySecretStore::new())).unwrap();
    assert!(!orphan_bkp.exists(), "Orphaned backup staging dir must be removed");
    assert!(!orphan_cloud.exists(), "Orphaned cloud staging dir must be removed");
    assert!(Path::new(&bkp.path).exists(), "Valid backup must be preserved");
    assert!(custom_dir.join("notes.txt").exists(), "Unrelated folder must be preserved");
    drop(reopened);
}

#[test]
fn interrupted_and_corrupted_cloud_downloads_leave_no_part_files_and_retry_cleanly() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let payload = vec![b'X'; 200_000];
    let payload_sha = {
        use sha2::{Digest, Sha256};
        hex::encode(Sha256::digest(&payload))
    };

    let attempt = Arc::new(Mutex::new(0usize));
    let attempt_srv = Arc::clone(&attempt);
    let payload_srv = payload.clone();
    let srv = thread::spawn(move || {
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            let mut n = attempt_srv.lock().unwrap();
            *n += 1;
            match *n {
                1 => {
                    // Truncated HTTP response claiming Content-Length = full size, dropping early
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload_srv.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&payload_srv[..32_768]);
                    let _ = stream.flush();
                }
                2 => {
                    // HTTP 507 Insufficient Storage / capacity error
                    let body = b"<Error><Code>InsufficientStorage</Code><Message>Quota exceeded</Message></Error>";
                    let head = format!(
                        "HTTP/1.1 507 Insufficient Storage\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(body);
                    let _ = stream.flush();
                }
                _ => {
                    let head = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        payload_srv.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(&payload_srv);
                    let _ = stream.flush();
                }
            }
        }
    });

    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("recovered.hisab.enc");
    let cfg = R2Config {
        account_id: "acct".into(),
        bucket_name: "bucket".into(),
        access_key_id: "ak".into(),
        secret_access_key: "sk".into(),
        endpoint_override: format!("http://127.0.0.1:{port}"),
    };
    let backup = CloudRemoteBackup {
        provider: "cloudflare_r2".into(),
        remote_id: "hisab/businesses/b1/backups/bkp.hisab.enc".into(),
        remote_name: "bkp.hisab.enc".into(),
        business_id: "b1".into(),
        business_name: "Test Biz".into(),
        backup_id: "bkp".into(),
        created_at: "2026-12-05T00:00:00Z".into(),
        ciphertext_size_bytes: payload.len() as u64,
        plaintext_size_bytes: 0,
        ciphertext_sha256: payload_sha,
        manifest_sha256: String::new(),
        dataset_fingerprint: String::new(),
        verified: true,
        attachments_included: true,
    };

    assert!(r2::download_verified_backup(&cfg, &backup, &dest).is_err());
    assert!(!dest.exists());
    assert!(!dest.with_extension("part").exists());

    assert!(r2::download_verified_backup(&cfg, &backup, &dest).is_err());
    assert!(!dest.exists());
    assert!(!dest.with_extension("part").exists());

    r2::download_verified_backup(&cfg, &backup, &dest).unwrap();
    assert_eq!(fs::read(&dest).unwrap(), payload);
    srv.join().unwrap();
}

#[test]
fn large_archive_in_place_encrypt_decrypt_and_restore_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let state =
        AppState::initialize_with_secrets(dir.path().to_path_buf(), Arc::new(MemorySecretStore::new()))
            .unwrap();

    // Seed 24 MiB of incompressible pseudo-random bytes across 6 attachments so tar.gz stays large
    let mut att_ids = Vec::new();
    for i in 0..6 {
        let mut blob = vec![0u8; 4 * 1024 * 1024];
        let mut seed =
            0x9e37_79b9_7f4a_7c15u64 ^ ((i as u64 + 1).wrapping_mul(0xbf58_476d_1ce4_e5b9));
        for chunk in blob.chunks_exact_mut(8) {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            chunk.copy_from_slice(&seed.to_le_bytes());
        }
        blob[..VALID_PNG.len()].copy_from_slice(VALID_PNG);
        let att = state
            .with_conn(|conn| {
                storage::store_attachment_bytes(conn, &state.paths, &format!("large_{i}.bin"), &blob)
            })
            .unwrap();
        att_ids.push((att.id, att.sha256));
    }

    let bkp = state
        .with_conn(|conn| {
            customers::create_customer(
                conn,
                CreateCustomerInput {
                    name: "Large Archive Customer".into(),
                    phone: None,
                    business_name: None,
                    gst_number: None,
                    address: None,
                    notes: None,
                    opening_balance_paise: Some(500_000),
                    opening_date: None,
                },
            )?;
            backup::create_backup(conn, &state.paths, None, "large_test")
        })
        .unwrap();

    let enc_path = dir.path().join("large_backup.hisab.enc");
    let summary = encrypt_backup_folder_to_file(
        Path::new(&bkp.path),
        &enc_path,
        "LargeArchivePass#2026",
        "biz-large",
        "Large Test",
        &bkp.backup_id,
        &bkp.created_at,
        "fp-large",
    )
    .unwrap();
    assert!(summary.ciphertext_size_bytes > 20 * 1024 * 1024);

    // Wrong password must fail cleanly without leaving partial output folder
    let bad_dest = dir.path().join("bad_extract");
    assert!(decrypt_backup_file_to_folder(&enc_path, "WrongPass#123", &bad_dest).is_err());
    assert!(!bad_dest.exists());

    // Valid in-place decrypt + restore
    let extract_dest = dir.path().join("good_extract");
    let hdr = decrypt_backup_file_to_folder(&enc_path, "LargeArchivePass#2026", &extract_dest).unwrap();
    assert_eq!(hdr.backup_id, bkp.backup_id);

    state.restore_from_backup_folder(&extract_dest).unwrap();
    state
        .with_conn(|conn| {
            for (id, expected_sha) in &att_ids {
                let path = storage::resolve_attachment_path(conn, &state.paths, id)?;
                assert_eq!(storage::sha256_file(&path)?, *expected_sha);
            }
            Ok(())
        })
        .unwrap();
}

#[test]
fn scheduled_cloud_sync_recovers_pending_upload_after_offline_restart() {
    // 1. Initialize dataset configured for R2 pointing at closed ephemeral port (offline simulation)
    let dead_listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = dead_listener.local_addr().unwrap().port();
    drop(dead_listener);

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let secrets = Arc::new(MemorySecretStore::new());
    secrets.set_secret(SECRET_RECOVERY_PASSWORD, "OfflineRecover#2026").unwrap();
    secrets.set_secret(SECRET_R2_ACCESS_KEY_ID, "r2key").unwrap();
    secrets.set_secret(SECRET_R2_SECRET_ACCESS_KEY, "r2sec").unwrap();

    {
        let st = AppState::initialize_with_secrets(root.clone(), secrets.clone()).unwrap();
        st.with_conn(|conn| {
            conn.execute(
                "UPDATE cloud_backup_settings
                 SET auto_cloud_enabled = 1, interval_hours = 6,
                     r2_enabled = 1, r2_account_id = 'acc1', r2_bucket_name = 'bkt1',
                     r2_endpoint_override = ?1, recovery_key_configured = 1
                 WHERE id = 1",
                [format!("http://127.0.0.1:{port}")],
            )?;
            Ok(())
        })
        .unwrap();

        let run1 = sync::run_cloud_sync(&st, false, None, "scheduler_offline").unwrap();
        assert!(!run1.skipped_unchanged);
        assert!(!run1.r2_result.unwrap().success);

        let ov = sync::get_cloud_overview(&st).unwrap();
        assert!(ov.cloudflare_r2.pending_upload);
        assert_eq!(ov.cloudflare_r2.consecutive_failures, 1);
    }

    // 2. Reopen after restart; once minimal mock R2 comes online on the same port, scheduled check drains pending upload
    let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
    let uploaded: Arc<Mutex<BTreeMap<String, (Vec<u8>, Vec<(String, String)>)>>> =
        Arc::new(Mutex::new(BTreeMap::new()));
    let up_srv = Arc::clone(&uploaded);
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_srv = Arc::clone(&stop);
    listener.set_nonblocking(true).unwrap();

    let srv = thread::spawn(move || {
        while !stop_srv.load(std::sync::atomic::Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let mut buf = Vec::new();
                    let mut tmp = [0u8; 8192];
                    let hdr_end;
                    loop {
                        let n = stream.read(&mut tmp).unwrap_or(0);
                        if n == 0 {
                            hdr_end = 0;
                            break;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            hdr_end = pos + 4;
                            break;
                        }
                    }
                    if hdr_end == 0 {
                        continue;
                    }
                    let hdr_txt = String::from_utf8_lossy(&buf[..hdr_end]).into_owned();
                    let first = hdr_txt.lines().next().unwrap_or("").to_string();
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("").to_string();
                    let raw_target = parts.next().unwrap_or("").to_string();
                    let path_only = raw_target.split('?').next().unwrap_or(raw_target.as_str());
                    let key = path_only.trim_start_matches('/').strip_prefix("bkt1/").unwrap_or(path_only).to_string();
                    let meta_hdrs: Vec<(String, String)> = hdr_txt
                        .lines()
                        .filter_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            let kl = k.trim().to_ascii_lowercase();
                            kl.starts_with("x-amz-meta-").then(|| (kl, v.trim().to_string()))
                        })
                        .collect();
                    let clen: usize = hdr_txt
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse().ok())?
                        })
                        .unwrap_or(0);
                    while buf.len() < hdr_end + clen {
                        let n = stream.read(&mut tmp).unwrap_or(0);
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                    }
                    let body = &buf[hdr_end..buf.len().min(hdr_end + clen)];
                    if method == "PUT" {
                        up_srv.lock().unwrap().insert(key, (body.to_vec(), meta_hdrs));
                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nETag: \"ok\"\r\nConnection: close\r\n\r\n");
                    } else if method == "HEAD" {
                        let guard = up_srv.lock().unwrap();
                        if let Some((data, hdrs)) = guard.get(&key) {
                            let mut resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n", data.len());
                            for (k, v) in hdrs {
                                resp.push_str(&format!("{k}: {v}\r\n"));
                            }
                            resp.push_str("\r\n");
                            let _ = stream.write_all(resp.as_bytes());
                        } else {
                            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                        }
                    } else {
                        let guard = up_srv.lock().unwrap();
                        let mut contents = String::new();
                        for (k, (data, _)) in guard.iter() {
                            contents.push_str(&format!(
                                "<Contents><Key>{k}</Key><Size>{}</Size><LastModified>2026-12-05T00:00:00Z</LastModified></Contents>",
                                data.len()
                            ));
                        }
                        let xml = format!(
                            "<?xml version=\"1.0\"?><ListBucketResult><IsTruncated>false</IsTruncated>{contents}</ListBucketResult>"
                        );
                        let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: application/xml\r\nConnection: close\r\n\r\n", xml.len());
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.write_all(xml.as_bytes());
                    }
                    let _ = stream.flush();
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    });

    let reopened = AppState::initialize_with_secrets(root, secrets).unwrap();
    reopened.with_conn(|c| {
        c.execute("INSERT OR REPLACE INTO app_metadata(key,value) VALUES ('daily_backup_time','00:00')",[])?;
        Ok(())
    }).unwrap();
    sync::run_scheduled_cloud_sync_if_due(&reopened.paths, &reopened, "startup");
    let ov_after = sync::get_cloud_overview(&reopened).unwrap();
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = srv.join();
    assert!(!ov_after.cloudflare_r2.pending_upload);
    assert_eq!(ov_after.cloudflare_r2.consecutive_failures, 0);
    assert_eq!(ov_after.cloudflare_r2.active_backup_count, 1);
}
