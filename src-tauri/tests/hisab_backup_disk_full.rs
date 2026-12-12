//! Opt-in QA. Run only with a separate, tiny test filesystem mounted for this purpose.
use hisab_desktop_lib::{backup, state::AppState};
use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    path::PathBuf,
};

#[test]
#[ignore = "requires a dedicated test volume, marked HISAB_QA_DISPOSABLE_VOLUME"]
fn disk_full_keeps_the_last_verified_local_backup() {
    let volume = PathBuf::from(
        std::env::var_os("HISAB_QA_TINY_VOLUME").expect("dedicated test volume path"),
    );
    assert_eq!(
        fs::read_to_string(volume.join("HISAB_QA_DISPOSABLE_VOLUME")).unwrap(),
        "synthetic Hisab backup QA\n"
    );
    let volume_fixture = tempfile::tempdir_in(&volume).unwrap();
    let volume = volume_fixture.path();
    let source = tempfile::tempdir().unwrap();
    let workspace = AppState::initialize(source.path().to_owned()).unwrap();
    let backups = volume.join("backups");
    assert!(!backups.exists());
    let original = workspace
        .with_conn(|conn| backup::create_backup(conn, &workspace.paths, Some(&backups), "manual"))
        .unwrap();
    let filler_path = volume.join("filler.bin");
    let mut filler = File::create_new(&filler_path).unwrap();
    let chunk = [0u8; 65536];
    let mut full = false;
    for _ in 0..512 {
        match filler.write_all(&chunk) {
            Ok(()) => continue,
            Err(err) if err.kind() == ErrorKind::StorageFull => {
                full = true;
                break;
            }
            Err(err) => panic!("unexpected filesystem error: {err}"),
        }
    }
    assert!(
        full,
        "test filesystem capacity exceeded the 32 MiB safety cap"
    );
    // Leave space for the staging directory and only a fraction of the database.
    filler
        .set_len(filler.metadata().unwrap().len() - chunk.len() as u64)
        .unwrap();
    drop(filler);
    let error = workspace
        .with_conn(|conn| backup::create_backup(conn, &workspace.paths, Some(&backups), "manual"))
        .unwrap_err();
    assert!(
        error.to_string().to_ascii_lowercase().contains("full")
            || error.to_string().to_ascii_lowercase().contains("no space"),
        "unexpected backup error: {error}"
    );
    let dirs = fs::read_dir(&backups)
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(
        dirs.len(),
        1,
        "no published partial backup or staging folder"
    );
    assert_eq!(dirs[0].file_name(), original.backup_id.as_str());
    let restore_temp = tempfile::tempdir().unwrap();
    let restored = AppState::initialize(restore_temp.path().to_owned()).unwrap();
    let restore_paths = restored.paths.clone();
    drop(restored);
    backup::validate_and_restore_backup(&restore_paths, &dirs[0].path()).unwrap();
    println!(
        "actual_enospc_error={error}; preserved_backup_bytes={}",
        original.db_size_bytes
    );
}

#[test]
#[ignore = "requires a dedicated test volume, marked HISAB_QA_DISPOSABLE_VOLUME"]
fn streaming_encryption_and_extraction_fail_cleanly_on_disk_full() {
    use hisab_desktop_lib::{
        cloud::crypto::{decrypt_backup_file_to_folder, encrypt_backup_folder_to_file},
        storage::sha256_file,
    };
    use rand::{rngs::StdRng, RngCore, SeedableRng};
    let volume = PathBuf::from(std::env::var_os("HISAB_QA_TINY_VOLUME").unwrap());
    assert_eq!(fs::read_to_string(volume.join("HISAB_QA_DISPOSABLE_VOLUME")).unwrap(), "synthetic Hisab backup QA\n");
    let volume_fixture = tempfile::tempdir_in(&volume).unwrap();
    let volume = volume_fixture.path();
    let disposable = tempfile::tempdir().unwrap();
    let source = disposable.path().join("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("manifest.json"), b"{}").unwrap();
    fs::write(source.join("hisab.db"), b"known good fixture").unwrap();
    let pack = |out: &std::path::Path| encrypt_backup_folder_to_file(
        &source, out, "synthetic-enospc-qa", "qa", "hisab", "qa-backup",
        "2026-12-12T04:00:00Z", "synthetic",
    );
    let verified = volume.join("previous.hisab.enc");
    let good_hash = pack(&verified).unwrap().ciphertext_sha256;

    let mut random = StdRng::seed_from_u64(0x2185);
    let mut chunk = vec![0; 1024 * 1024];
    let mut file = File::create(source.join("hisab.db")).unwrap();
    for _ in 0..8 {
        random.fill_bytes(&mut chunk);
        file.write_all(&chunk).unwrap();
    }
    drop(file);
    let external = disposable.path().join("test.hisab.enc");
    pack(&external).unwrap();

    let mut filler = File::create_new(volume.join("fill-for-streaming")).unwrap();
    let mut full = false;
    for _ in 0..32 {
        match filler.write_all(&chunk) {
            Ok(()) => (),
            Err(err) if err.kind() == ErrorKind::StorageFull => { full = true; break; }
            Err(err) => panic!("unexpected fill error: {err}"),
        }
    }
    assert!(full, "test volume exceeded safety cap");
    filler.set_len(filler.metadata().unwrap().len() - 2 * 1024 * 1024).unwrap();
    drop(filler);
    let existing = || {
        let mut names = fs::read_dir(&volume).unwrap().map(|entry| entry.unwrap().file_name()).collect::<Vec<_>>();
        names.sort();
        names
    };
    let before = existing();
    let error = pack(&volume.join("must-not-publish.hisab.enc")).unwrap_err();
    let restore_error = decrypt_backup_file_to_folder(
        &external, "synthetic-enospc-qa", &volume.join("must-not-extract"),
    ).unwrap_err();
    for err in [error, restore_error] {
        let detail = err.to_string().to_lowercase();
        assert!(detail.contains("no space") || detail.contains("full"), "{err}");
    }
    assert_eq!(existing(), before);
    assert_eq!(sha256_file(&verified).unwrap(), good_hash);
    let restored = disposable.path().join("restored");
    decrypt_backup_file_to_folder(&verified, "synthetic-enospc-qa", &restored).unwrap();
    assert_eq!(fs::read(restored.join("hisab.db")).unwrap(), b"known good fixture");
}
