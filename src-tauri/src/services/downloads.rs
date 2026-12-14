use crate::error::{AppError, AppResult};
use crate::models::{DownloadEntry, SaveDownloadResult};
use crate::services::housekeeping;
use crate::state;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use uuid::Uuid;

pub const MAX_RECENT_DOWNLOADS: usize = 10;
pub const RECENT_DOWNLOADS_KEY: &str = "recent_downloads_v1";
const ALLOWED_EXTENSIONS: &[&str] = &["pdf", "xlsx", "json", "csv", "png", "jpg", "jpeg", "txt"];

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredDownloadEntry {
    id: String,
    filename: String,
    file_path: String,
    mime_type: String,
    size_bytes: u64,
    downloaded_at: String,
}

pub fn strip_verbatim_prefix(path: &Path) -> PathBuf {
    let raw = path.to_string_lossy();
    if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    if let Some(rest) = raw.strip_prefix(r"\\?\") {
        return PathBuf::from(rest);
    }
    path.to_path_buf()
}

fn normalize_no_verbatim(path: &Path) -> PathBuf {
    let stripped = strip_verbatim_prefix(path);
    let mut out = PathBuf::new();
    for comp in stripped.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            _ => out.push(comp.as_os_str()),
        }
    }
    out
}

pub fn resolve_downloads_dir(
    app_downloads: Option<PathBuf>,
    data_dir: &Path,
) -> AppResult<PathBuf> {
    let chosen = if let Ok(explicit) = std::env::var("HISAB_DOWNLOADS_DIR") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            PathBuf::from(trimmed)
        } else {
            default_downloads_candidate(app_downloads, data_dir)
        }
    } else if state::is_fail_closed_isolation_enabled() {
        data_dir.join("downloads")
    } else {
        default_downloads_candidate(app_downloads, data_dir)
    };

    fs::create_dir_all(&chosen).map_err(|e| {
        AppError::Internal(format!(
            "Could not prepare Downloads directory {}: {e}",
            chosen.display()
        ))
    })?;
    Ok(strip_verbatim_prefix(
        &fs::canonicalize(&chosen).unwrap_or(chosen),
    ))
}

fn default_downloads_candidate(app_downloads: Option<PathBuf>, data_dir: &Path) -> PathBuf {
    if let Some(dir) = app_downloads {
        if !dir.as_os_str().is_empty() {
            return dir;
        }
    }
    for env_key in ["USERPROFILE", "HOME"] {
        if let Ok(home) = std::env::var(env_key) {
            let trimmed = home.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed).join("Downloads");
            }
        }
    }
    data_dir.join("downloads")
}

pub fn sanitize_export_filename(raw: &str) -> AppResult<String> {
    let leaf = Path::new(raw.trim())
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .trim();
    if leaf.is_empty() || leaf == "." || leaf == ".." {
        return Err(AppError::Validation("Invalid export filename".into()));
    }
    let cleaned: String = leaf
        .chars()
        .map(|ch| match ch {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect::<String>()
        .trim_matches([' ', '.'])
        .to_string();

    if cleaned.is_empty() {
        return Err(AppError::Validation("Invalid export filename".into()));
    }
    let ext = Path::new(&cleaned)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !ALLOWED_EXTENSIONS.contains(&ext.as_str()) {
        return Err(AppError::Validation(format!(
            "Unsupported export extension '.{ext}'"
        )));
    }
    Ok(cleaned)
}

fn create_unique_export_file(downloads_dir: &Path, filename: &str, bytes: &[u8]) -> AppResult<(String, PathBuf)> {
    let path_obj = Path::new(filename);
    let stem = path_obj
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("hisab_export");
    let ext = path_obj
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("bin");

    for suffix in 0..=999usize {
        let candidate_name = if suffix == 0 {
            filename.to_string()
        } else {
            format!("{stem} ({suffix}).{ext}")
        };
        let target = downloads_dir.join(&candidate_name);
        match OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(mut file) => {
                if let Err(err) = file.write_all(bytes).and_then(|_| file.sync_all()) {
                    let _ = fs::remove_file(&target);
                    return Err(AppError::Internal(format!(
                        "Failed writing exported file {}: {err}",
                        target.display()
                    )));
                }
                return Ok((candidate_name, strip_verbatim_prefix(&target)));
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(AppError::Internal(format!(
                    "Failed creating exported file {}: {err}",
                    target.display()
                )));
            }
        }
    }

    let fallback_name = format!("{stem}_{}.{ext}", Utc::now().timestamp_millis());
    let fallback_path = downloads_dir.join(&fallback_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&fallback_path)
        .map_err(|e| AppError::Internal(format!("Failed creating exported file: {e}")))?;
    if let Err(err) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        let _ = fs::remove_file(&fallback_path);
        return Err(AppError::Internal(format!(
            "Failed writing exported file {}: {err}",
            fallback_path.display()
        )));
    }
    Ok((fallback_name, strip_verbatim_prefix(&fallback_path)))
}

fn read_stored_entries(conn: &Connection) -> AppResult<Vec<StoredDownloadEntry>> {
    let raw: Option<String> = conn
        .query_row(
            "SELECT value FROM app_metadata WHERE key = ?1",
            params![RECENT_DOWNLOADS_KEY],
            |r| r.get(0),
        )
        .optional()?;
    let Some(json_str) = raw else {
        return Ok(Vec::new());
    };
    let parsed: Vec<StoredDownloadEntry> = serde_json::from_str(&json_str).unwrap_or_default();
    Ok(parsed.into_iter().take(MAX_RECENT_DOWNLOADS).collect())
}

fn write_stored_entries(conn: &Connection, entries: &[StoredDownloadEntry]) -> AppResult<()> {
    let bounded: Vec<&StoredDownloadEntry> = entries.iter().take(MAX_RECENT_DOWNLOADS).collect();
    let json = serde_json::to_string(&bounded)
        .map_err(|e| AppError::Internal(format!("Failed serializing download history: {e}")))?;
    conn.execute(
        "INSERT OR REPLACE INTO app_metadata (key, value) VALUES (?1, ?2)",
        params![RECENT_DOWNLOADS_KEY, json],
    )?;
    Ok(())
}

fn hydrate_entries(entries: Vec<StoredDownloadEntry>) -> Vec<DownloadEntry> {
    entries
        .into_iter()
        .map(|e| {
            let exists = Path::new(&e.file_path).is_file();
            DownloadEntry {
                id: e.id,
                filename: e.filename,
                file_path: e.file_path,
                mime_type: e.mime_type,
                size_bytes: e.size_bytes,
                downloaded_at: e.downloaded_at,
                exists,
            }
        })
        .collect()
}

pub fn save_and_register_download(
    conn: &Connection,
    downloads_dir: &Path,
    filename: &str,
    mime_type: &str,
    data_b64: &str,
) -> AppResult<SaveDownloadResult> {
    let safe_name = sanitize_export_filename(filename)?;
    let bytes = B64
        .decode(data_b64.trim())
        .map_err(|_| AppError::Validation("Invalid exported file payload".into()))?;
    housekeeping::ensure_disk_space(
        downloads_dir,
        bytes.len() as u64 + 1024 * 1024,
        "saving downloaded report",
    )?;

    fs::create_dir_all(downloads_dir).map_err(|e| {
        AppError::Internal(format!(
            "Could not prepare Downloads directory {}: {e}",
            downloads_dir.display()
        ))
    })?;

    let (actual_filename, actual_path) = create_unique_export_file(downloads_dir, &safe_name, &bytes)?;
    register_published_download(conn, actual_filename, &actual_path, mime_type, bytes.len() as u64)
}

pub(crate) fn stage_encoded_download(
    downloads_dir: &Path,
    data_b64: &str,
) -> AppResult<(tempfile::NamedTempFile, u64)> {
    let bytes = B64.decode(data_b64.trim())
        .map_err(|_| AppError::Validation("Invalid exported file payload".into()))?;
    housekeeping::ensure_disk_space(
        downloads_dir, bytes.len() as u64 + 1024 * 1024, "saving downloaded report",
    )?;
    fs::create_dir_all(downloads_dir)?;
    let mut staged = tempfile::Builder::new().prefix(".hisab-report-").tempfile_in(downloads_dir)?;
    staged.write_all(&bytes)?;
    staged.as_file().sync_all()?;
    Ok((staged, bytes.len() as u64))
}

pub(crate) fn seal_staged_download(
    staged: &mut tempfile::NamedTempFile,
    signature: &[u8],
) -> AppResult<u64> {
    use std::io::{Read, Seek};
    staged.as_file_mut().sync_all()?;
    let size = staged.as_file().metadata()?.len();
    staged.as_file_mut().rewind()?;
    let mut actual = vec![0; signature.len()];
    staged.as_file_mut().read_exact(&mut actual)?;
    if actual != signature {
        return Err(AppError::Storage("Generated report failed file format validation".into()));
    }
    Ok(size)
}

pub(crate) fn publish_staged_download(
    mut staged: tempfile::NamedTempFile,
    downloads_dir: &Path,
    filename: &str,
) -> AppResult<(String, PathBuf)> {
    let safe_name = sanitize_export_filename(filename)?;
    let stem = Path::new(&safe_name).file_stem().and_then(|s| s.to_str()).unwrap_or("hisab_export");
    let ext = Path::new(&safe_name).extension().and_then(|s| s.to_str()).unwrap_or("bin");
    for suffix in 0..=1000 {
        let name = match suffix {
            0 => safe_name.clone(),
            1000 => format!("{stem}_{}.{ext}", Uuid::new_v4().simple()),
            _ => format!("{stem} ({suffix}).{ext}"),
        };
        let target = downloads_dir.join(&name);
        match staged.persist_noclobber(&target) {
            Ok(file) => {
                drop(file);
                return Ok((name, strip_verbatim_prefix(&target)));
            }
            Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
                staged = error.file;
            }
            Err(error) => return Err(error.error.into()),
        }
    }
    Err(AppError::Storage("Could not reserve a report filename".into()))
}

pub(crate) fn register_published_download(
    conn: &Connection,
    filename: String,
    path: &Path,
    mime_type: &str,
    size_bytes: u64,
) -> AppResult<SaveDownloadResult> {
    let new_item = StoredDownloadEntry {
        id: Uuid::new_v4().to_string(),
        filename,
        file_path: normalize_no_verbatim(path).to_string_lossy().to_string(),
        mime_type: mime_type.trim().to_string(),
        size_bytes,
        downloaded_at: Utc::now().to_rfc3339(),
    };
    let mut history = read_stored_entries(conn)?;
    history.insert(0, new_item.clone());
    history.truncate(MAX_RECENT_DOWNLOADS);
    write_stored_entries(conn, &history)?;

    let hydrated = hydrate_entries(history);
    let entry = hydrated
        .first()
        .cloned()
        .unwrap_or(DownloadEntry {
            id: new_item.id,
            filename: new_item.filename,
            file_path: new_item.file_path,
            mime_type: new_item.mime_type,
            size_bytes: new_item.size_bytes,
            downloaded_at: new_item.downloaded_at,
            exists: true,
        });
    Ok(SaveDownloadResult {
        entry,
        entries: hydrated,
    })
}

pub fn list_recent_downloads(conn: &Connection) -> AppResult<Vec<DownloadEntry>> {
    Ok(hydrate_entries(read_stored_entries(conn)?))
}

pub fn clear_download_history(conn: &Connection) -> AppResult<()> {
    conn.execute(
        "DELETE FROM app_metadata WHERE key = ?1",
        params![RECENT_DOWNLOADS_KEY],
    )?;
    Ok(())
}

fn is_path_inside_downloads(candidate: &Path, downloads_dir: &Path) -> bool {
    let cand = normalize_no_verbatim(candidate);
    let base = normalize_no_verbatim(downloads_dir);
    if cfg!(any(target_os = "windows", target_os = "macos")) {
        let c = cand.to_string_lossy().to_ascii_lowercase();
        let b = base
            .to_string_lossy()
            .to_ascii_lowercase()
            .trim_end_matches(['/', '\\'])
            .to_string();
        c == b || c.starts_with(&format!("{b}\\")) || c.starts_with(&format!("{b}/"))
    } else {
        cand == base || cand.starts_with(&base)
    }
}

pub fn resolve_validated_download_path(
    conn: &Connection,
    downloads_dir: &Path,
    id: &str,
) -> AppResult<PathBuf> {
    let history = read_stored_entries(conn)?;
    let item = history
        .into_iter()
        .find(|e| e.id == id)
        .ok_or_else(|| AppError::NotFound("Download entry not found".into()))?;

    let raw_path = PathBuf::from(&item.file_path);
    if !raw_path.is_file() {
        return Err(AppError::NotFound(
            "File unavailable. It may have been moved or deleted.".into(),
        ));
    }
    let canon_dir = strip_verbatim_prefix(
        &fs::canonicalize(downloads_dir).unwrap_or_else(|_| downloads_dir.to_path_buf()),
    );
    let canon_file = strip_verbatim_prefix(
        &fs::canonicalize(&raw_path).map_err(|_| {
            AppError::NotFound("File unavailable. It may have been moved or deleted.".into())
        })?,
    );
    if !is_path_inside_downloads(&canon_file, &canon_dir) {
        return Err(AppError::Validation(
            "Blocked file action outside validated Downloads directory".into(),
        ));
    }
    let ext = canon_file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !ALLOWED_EXTENSIONS.contains(&ext.as_str()) {
        return Err(AppError::Validation(
            "Blocked file action for unsupported file type".into(),
        ));
    }
    Ok(canon_file)
}

/// Build the Windows `CF_HDROP` (`DROPFILES`) clipboard payload for one validated path.
pub fn build_cf_hdrop_payload(clean_path: &str) -> Vec<u8> {
    #[repr(C)]
    struct DropFiles {
        p_files: u32,
        pt_x: i32,
        pt_y: i32,
        f_nc: i32,
        f_wide: i32,
    }
    let header_size = std::mem::size_of::<DropFiles>();
    let utf16: Vec<u16> = clean_path.encode_utf16().chain([0u16, 0u16]).collect();
    let mut payload = Vec::with_capacity(header_size + utf16.len() * 2);
    let header = DropFiles {
        p_files: header_size as u32,
        pt_x: 0,
        pt_y: 0,
        f_nc: 0,
        f_wide: 1,
    };
    let header_bytes: [u8; 20] = [
        header.p_files.to_le_bytes(),
        header.pt_x.to_le_bytes(),
        header.pt_y.to_le_bytes(),
        header.f_nc.to_le_bytes(),
        header.f_wide.to_le_bytes(),
    ]
    .concat()
    .try_into()
    .expect("DROPFILES header is 20 bytes");
    payload.extend_from_slice(&header_bytes);
    for unit in utf16 {
        payload.extend_from_slice(&unit.to_le_bytes());
    }
    payload
}

pub fn open_downloaded_file(conn: &Connection, downloads_dir: &Path, id: &str) -> AppResult<()> {
    let target = resolve_validated_download_path(conn, downloads_dir, id)?;
    os_open_path(&target, downloads_dir)
}

pub fn open_downloads_folder(downloads_dir: &Path) -> AppResult<()> {
    fs::create_dir_all(downloads_dir).map_err(|e| {
        AppError::Internal(format!(
            "Could not prepare Downloads directory {}: {e}",
            downloads_dir.display()
        ))
    })?;
    let clean = strip_verbatim_prefix(
        &fs::canonicalize(downloads_dir).unwrap_or_else(|_| downloads_dir.to_path_buf()),
    );
    os_open_path(&clean, &clean)
}

pub fn show_downloaded_file_in_folder(
    conn: &Connection,
    downloads_dir: &Path,
    id: &str,
) -> AppResult<()> {
    let target = resolve_validated_download_path(conn, downloads_dir, id)?;
    os_reveal_in_folder(&target)
}

pub fn copy_downloaded_file_to_clipboard(
    conn: &Connection,
    downloads_dir: &Path,
    id: &str,
) -> AppResult<()> {
    let target = resolve_validated_download_path(conn, downloads_dir, id)?;
    os_copy_file_to_clipboard(&target)
}

#[cfg(target_os = "windows")]
fn to_wide_null(s: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.as_os_str().encode_wide().chain([0u16]).collect()
}

#[cfg(target_os = "windows")]
fn os_open_path(target: &Path, work_dir: &Path) -> AppResult<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let file_w = to_wide_null(target);
    let dir_w = to_wide_null(work_dir);
    let hinst = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file_w.as_ptr(),
            std::ptr::null(),
            dir_w.as_ptr(),
            SW_SHOWNORMAL,
        )
    };
    if (hinst as isize) <= 32 {
        return Err(AppError::Internal(format!(
            "Windows could not open {} (ShellExecute code {})",
            target.display(),
            hinst as isize
        )));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn os_open_path(target: &Path, _work_dir: &Path) -> AppResult<()> {
    std::process::Command::new("open")
        .arg(target)
        .spawn()
        .map_err(|e| AppError::Internal(format!("Could not open {}: {e}", target.display())))?;
    Ok(())
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn os_open_path(target: &Path, _work_dir: &Path) -> AppResult<()> {
    std::process::Command::new("xdg-open")
        .arg(target)
        .spawn()
        .map_err(|e| AppError::Internal(format!("Could not open {}: {e}", target.display())))?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn os_reveal_in_folder(target: &Path) -> AppResult<()> {
    use std::os::windows::process::CommandExt;
    let clean = strip_verbatim_prefix(target);
    let raw = format!("/select,\"{}\"", clean.to_string_lossy());
    std::process::Command::new("explorer.exe")
        .raw_arg(raw)
        .spawn()
        .map_err(|e| AppError::Internal(format!("Could not open File Explorer: {e}")))?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn os_reveal_in_folder(target: &Path) -> AppResult<()> {
    std::process::Command::new("open")
        .arg("-R")
        .arg(target)
        .spawn()
        .map_err(|e| AppError::Internal(format!("Could not reveal {}: {e}", target.display())))?;
    Ok(())
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn os_reveal_in_folder(target: &Path) -> AppResult<()> {
    let parent = target.parent().unwrap_or(target);
    os_open_path(parent, parent)
}

#[cfg(target_os = "windows")]
fn os_copy_file_to_clipboard(target: &Path) -> AppResult<()> {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
    };

    const CF_HDROP: u32 = 15;
    let clean = strip_verbatim_prefix(target);
    let payload = build_cf_hdrop_payload(&clean.to_string_lossy());

    let mut opened = false;
    for _ in 0..8 {
        if unsafe { OpenClipboard(std::ptr::null_mut()) } != 0 {
            opened = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    if !opened {
        return Err(AppError::Internal(
            "Clipboard is currently busy in another application. Please try again.".into(),
        ));
    }

    let result: AppResult<()> = (|| {
        if unsafe { EmptyClipboard() } == 0 {
            return Err(AppError::Internal("Could not clear Windows clipboard".into()));
        }
        let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, payload.len()) };
        if hmem.is_null() {
            return Err(AppError::Internal("Could not allocate clipboard memory".into()));
        }
        let ptr = unsafe { GlobalLock(hmem) } as *mut u8;
        if ptr.is_null() {
            unsafe {
                GlobalFree(hmem);
            }
            return Err(AppError::Internal("Could not lock clipboard memory".into()));
        }
        unsafe {
            std::ptr::copy_nonoverlapping(payload.as_ptr(), ptr, payload.len());
            GlobalUnlock(hmem);
        }
        let set = unsafe { SetClipboardData(CF_HDROP, hmem) };
        if set.is_null() {
            unsafe {
                GlobalFree(hmem);
            }
            return Err(AppError::Internal("Could not place file on Windows clipboard".into()));
        }
        Ok(())
    })();

    unsafe {
        CloseClipboard();
    }
    result
}

#[cfg(target_os = "macos")]
fn os_copy_file_to_clipboard(target: &Path) -> AppResult<()> {
    let escaped = target
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    let script = format!("set the clipboard to (POSIX file \"{escaped}\")");
    let status = std::process::Command::new("osascript")
        .arg("-e")
        .arg(script)
        .status()
        .map_err(|e| AppError::Internal(format!("Clipboard helper failed: {e}")))?;
    if !status.success() {
        return Err(AppError::Internal("Failed copying file to macOS clipboard".into()));
    }
    Ok(())
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn os_copy_file_to_clipboard(_target: &Path) -> AppResult<()> {
    Err(AppError::Validation(
        "Copying files to clipboard is supported on Windows desktop".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{open_connection, run_migrations};
    use tempfile::tempdir;

    #[test]
    fn saves_retains_latest_10_without_deleting_files_and_detects_missing_files() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("hisab.db");
        let backups_dir = dir.path().join("backups");
        fs::create_dir_all(&backups_dir).unwrap();
        let downloads_dir = dir.path().join("downloads");
        let mut conn = open_connection(&db_path).unwrap();
        run_migrations(&mut conn, &db_path, &backups_dir).unwrap();

        let b64 = B64.encode(b"%PDF-1.4\n%Hisab Test\n");
        let mut created_paths = Vec::new();
        for idx in 1..=12 {
            let res = save_and_register_download(
                &conn,
                &downloads_dir,
                &format!("Report_{idx:02}.pdf"),
                "application/pdf",
                &b64,
            )
            .unwrap();
            created_paths.push(PathBuf::from(&res.entry.file_path));
            assert_eq!(res.entries.len(), idx.min(MAX_RECENT_DOWNLOADS));
            assert!(res.entry.exists);
        }

        let listed = list_recent_downloads(&conn).unwrap();
        assert_eq!(listed.len(), 10);
        assert_eq!(listed[0].filename, "Report_12.pdf");
        assert_eq!(listed[9].filename, "Report_03.pdf");

        // Oldest 2 files must NEVER be deleted from disk when evicted from history
        assert!(created_paths[0].is_file());
        assert!(created_paths[1].is_file());

        // Collision creates unique non-overwriting filename
        let dup = save_and_register_download(
            &conn,
            &downloads_dir,
            "Report_12.pdf",
            "application/pdf",
            &b64,
        )
        .unwrap();
        assert_eq!(dup.entry.filename, "Report_12 (1).pdf");
        assert!(Path::new(&dup.entry.file_path).is_file());

        // Reopening SQLite connection ("restart") retains latest 10 entries in exact order
        drop(conn);
        let conn_restarted = open_connection(&db_path).unwrap();
        let after_restart = list_recent_downloads(&conn_restarted).unwrap();
        assert_eq!(after_restart.len(), 10);
        assert_eq!(after_restart[0].id, dup.entry.id);

        // Deleting a file marks only exists=false and blocks open/copy gracefully
        let victim_id = dup.entry.id.clone();
        fs::remove_file(&dup.entry.file_path).unwrap();
        let after_del = list_recent_downloads(&conn_restarted).unwrap();
        assert_eq!(after_del[0].id, victim_id);
        assert!(!after_del[0].exists);
        let err = resolve_validated_download_path(&conn_restarted, &downloads_dir, &victim_id).unwrap_err();
        assert!(err.to_string().contains("File unavailable"));

        // Clearing history deletes metadata only, leaving files intact on disk
        let surviving = after_del[1].file_path.clone();
        clear_download_history(&conn_restarted).unwrap();
        assert!(list_recent_downloads(&conn_restarted).unwrap().is_empty());
        assert!(Path::new(&surviving).is_file());

        // Sibling prefix dir bypass (downloads_evil vs downloads) must be rejected
        let sibling_dir = dir.path().join("downloads_evil");
        fs::create_dir_all(&sibling_dir).unwrap();
        let sibling_file = sibling_dir.join("sneaky.pdf");
        fs::write(&sibling_file, b"%PDF-1.4").unwrap();
        let sib_json = serde_json::json!([{
            "id": "sib-id",
            "filename": "sneaky.pdf",
            "filePath": sibling_file.to_string_lossy(),
            "mimeType": "application/pdf",
            "sizeBytes": 8,
            "downloadedAt": "2026-12-11T09:00:00Z"
        }]);
        conn_restarted
            .execute(
                "INSERT OR REPLACE INTO app_metadata (key, value) VALUES (?1, ?2)",
                params![RECENT_DOWNLOADS_KEY, sib_json.to_string()],
            )
            .unwrap();
        assert!(resolve_validated_download_path(&conn_restarted, &downloads_dir, "sib-id").is_err());

        // Stored path outside Downloads directory is always rejected
        let outside_file = dir.path().join("outside.pdf");
        fs::write(&outside_file, b"%PDF-1.4").unwrap();
        let evil = serde_json::json!([{
            "id": "evil-id",
            "filename": "outside.pdf",
            "filePath": outside_file.to_string_lossy(),
            "mimeType": "application/pdf",
            "sizeBytes": 8,
            "downloadedAt": "2026-12-11T09:00:00Z"
        }]);
        conn_restarted
            .execute(
                "INSERT OR REPLACE INTO app_metadata (key, value) VALUES (?1, ?2)",
                params![RECENT_DOWNLOADS_KEY, evil.to_string()],
            )
            .unwrap();
        let evil_err = resolve_validated_download_path(&conn_restarted, &downloads_dir, "evil-id").unwrap_err();
        assert!(evil_err.to_string().contains("outside validated Downloads"));
    }

    #[test]
    fn sanitizes_paths_rejects_traversal_and_builds_valid_cf_hdrop() {
        assert_eq!(
            sanitize_export_filename("../../evil:report?.pdf").unwrap(),
            "evil_report_.pdf"
        );
        assert!(sanitize_export_filename("payload.exe").is_err());

        let payload = build_cf_hdrop_payload(r"C:\Users\Manthan\Downloads\Report.pdf");
        assert_eq!(u32::from_le_bytes(payload[0..4].try_into().unwrap()), 20);
        assert_eq!(u32::from_le_bytes(payload[16..20].try_into().unwrap()), 1);
        assert_eq!(&payload[payload.len() - 4..], &[0, 0, 0, 0]);
    }
}
