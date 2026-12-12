//! Opt-in round trip above the legacy encrypted archive ceiling.
use hisab_desktop_lib::{cloud::crypto::{decrypt_backup_file_to_folder, encrypt_backup_folder_to_file, read_encrypted_archive_header}, storage::sha256_file};
use rand::{rngs::StdRng, RngCore, SeedableRng};
use std::{fs::File, io::Write, time::Instant};

#[test]
#[ignore = "opt-in; writes just over 1 GiB of synthetic test data"]
fn streams_and_restores_over_one_gib_compressed_archive() {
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
    let destination = root.path().join("large.hisab.enc");
    let started = Instant::now();
    let written = encrypt_backup_folder_to_file(
        &source,
        &destination,
        "SyntheticCloudQA#1",
        "synthetic-business",
        "Synthetic Business",
        "synthetic-backup",
        "2026-12-05T00:00:00Z",
        "synthetic-fingerprint",
    ).unwrap();
    let encryption_ms = started.elapsed().as_millis();
    assert_eq!(written.header.format_version, 2);
    assert!(written.header.plaintext_size_bytes > 1024 * 1024 * 1024);
    assert_eq!(read_encrypted_archive_header(&destination).unwrap().plaintext_size_bytes,
        written.header.plaintext_size_bytes);
    let extracted = root.path().join("restored");
    let decrypted = decrypt_backup_file_to_folder(&destination, "SyntheticCloudQA#1", &extracted).unwrap();
    assert_eq!(decrypted.plaintext_sha256, written.header.plaintext_sha256);
    assert_eq!(sha256_file(&source.join("hisab.db")).unwrap(),sha256_file(&extracted.join("hisab.db")).unwrap());
    assert_eq!(std::fs::read(extracted.join("manifest.json")).unwrap(),b"{}");
    println!("archive_bytes={} compressed_bytes={} encryption_ms={} total_ms={}",
        written.ciphertext_size_bytes, written.header.plaintext_size_bytes,
        encryption_ms, started.elapsed().as_millis());
}
