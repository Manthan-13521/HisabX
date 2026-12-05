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
