//! Opt-in QA of the real archive limit with incompressible synthetic bytes.
use hisab_desktop_lib::{cloud::crypto::encrypt_backup_folder_to_file, error::AppError};
use rand::{rngs::StdRng, RngCore, SeedableRng};
use std::{fs::File, io::Write, time::Instant};

#[test]
#[ignore = "opt-in; writes just over 1 GiB of synthetic test data"]
fn over_one_gib_compressed_backup_fails_without_publishing_an_archive() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("backup");
    std::fs::create_dir(&source).unwrap();
    std::fs::write(source.join("manifest.json"), b"{}").unwrap();
    let mut local_backup = File::create(source.join("hisab.db")).unwrap();
    let mut generator = StdRng::seed_from_u64(0x51_AB_2026);
    let mut buffer = vec![0u8; 1024 * 1024];
    for _ in 0..1025 {
        generator.fill_bytes(&mut buffer);
        local_backup.write_all(&buffer).unwrap();
    }
    local_backup.sync_all().unwrap();
    drop(local_backup);
    let destination = root.path().join("rejected.hisab.enc");
    let started = Instant::now();
    let result = encrypt_backup_folder_to_file(
        &source,
        &destination,
        "SyntheticCloudQA#1",
        "synthetic-business",
        "Synthetic Business",
        "synthetic-backup",
        "2026-12-05T00:00:00Z",
        "synthetic-fingerprint",
    );
    assert!(
        matches!(result, Err(AppError::Validation(message)) if message.contains("1 GiB cloud archive limit"))
    );
    assert!(!destination.exists());
    assert!(!destination.with_extension("enc.tmp").exists());
    assert_eq!(
        std::fs::metadata(source.join("hisab.db")).unwrap().len(),
        1025 * 1024 * 1024
    );
    println!(
        "synthetic_input_bytes={} rejection_ms={}",
        1025 * 1024 * 1024u64,
        started.elapsed().as_millis()
    );
}
