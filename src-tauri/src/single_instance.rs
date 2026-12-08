//! Single-instance guard, focus handoff, WebView2 directory isolation,
//! bounded close/reopen lock recovery, and persistent startup diagnostics.

use crate::error::{AppError, AppResult};
use crate::state::{ensure_isolated_data_dir, is_fail_closed_isolation_enabled};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread;
use std::time::{Duration, Instant};

const APP_IDENTIFIER: &str = "com.hisab.business";
const MAX_STARTUP_LOG_BYTES: u64 = 2 * 1024 * 1024;
const INSTANCE_LOCK_FILENAME: &str = ".hisab-instance.lock";
const INSTANCE_IPC_FILENAME: &str = ".hisab-instance.ipc";
const INSTANCE_PID_FILENAME: &str = ".hisab-instance.pid";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct InstanceIpcInfo {
    pid: u32,
    port: u16,
    secret: String,
    started_at: String,
}

pub enum InstanceAcquireResult<F: Fn() + Send + Sync + 'static> {
    Acquired(SingleInstanceGuard<F>),
    FocusedExisting { pid: Option<u32> },
}

pub struct SingleInstanceGuard<F: Fn() + Send + Sync + 'static> {
    data_dir: PathBuf,
    lock_file: Option<File>,
    stop: Arc<AtomicBool>,
    focus_handler: Arc<Mutex<Option<Arc<F>>>>,
    listener_thread: Option<thread::JoinHandle<()>>,
}

impl<F: Fn() + Send + Sync + 'static> SingleInstanceGuard<F> {
    pub fn set_focus_handler(&self, handler: F) {
        if let Ok(mut slot) = self.focus_handler.lock() {
            *slot = Some(Arc::new(handler));
        }
    }

    pub fn ipc_port(&self) -> Option<u16> {
        read_ipc_info(&self.data_dir).map(|i| i.port)
    }

    pub fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(info) = read_ipc_info(&self.data_dir) {
            let addr: SocketAddr = ([127, 0, 0, 1], info.port).into();
            let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(100));
        }
        if let Some(handle) = self.listener_thread.take() {
            let _ = handle.join();
        }
        let _ = fs::remove_file(self.data_dir.join(INSTANCE_IPC_FILENAME));
        let _ = fs::remove_file(self.data_dir.join(INSTANCE_PID_FILENAME));
        if let Some(file) = self.lock_file.take() {
            let _ = file.unlock();
        }
    }
}

impl<F: Fn() + Send + Sync + 'static> Drop for SingleInstanceGuard<F> {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Resolves the exact default per-user application data directory matching Tauri's
/// `app_local_data_dir()` (`%LOCALAPPDATA%\com.hisab.business` on Windows,
/// `~/Library/Application Support/com.hisab.business` on macOS, `~/.local/share/com.hisab.business` on Linux).
pub fn resolve_default_local_data_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(v) = std::env::var("LOCALAPPDATA") {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed).join(APP_IDENTIFIER));
            }
        }
        if let Ok(v) = std::env::var("USERPROFILE") {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(
                    PathBuf::from(trimmed)
                        .join("AppData")
                        .join("Local")
                        .join(APP_IDENTIFIER),
                );
            }
        }
        None
    }
    #[cfg(target_os = "macos")]
    {
        std::env::var("HOME")
            .ok()
            .filter(|h| !h.trim().is_empty())
            .map(|h| {
                PathBuf::from(h.trim())
                    .join("Library")
                    .join("Application Support")
                    .join(APP_IDENTIFIER)
            })
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            let trimmed = xdg.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed).join(APP_IDENTIFIER));
            }
        }
        std::env::var("HOME")
            .ok()
            .filter(|h| !h.trim().is_empty())
            .map(|h| {
                PathBuf::from(h.trim())
                    .join(".local")
                    .join("share")
                    .join(APP_IDENTIFIER)
            })
    }
}

/// Resolves the target data directory before Tauri creates any WebView2 browser window.
pub fn resolve_startup_data_dir() -> AppResult<(PathBuf, Option<PathBuf>)> {
    let default_dir = resolve_default_local_data_dir();
    let env_dir = std::env::var("HISAB_DATA_DIR").ok();
    let target = match env_dir {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p.trim()),
        _ if is_fail_closed_isolation_enabled() => {
            return Err(AppError::PreconditionFailed(
                "Fail-closed isolation active: HISAB_DATA_DIR must be explicitly set and non-empty".into(),
            ));
        }
        _ => default_dir
            .clone()
            .ok_or_else(|| AppError::Storage("Failed to resolve local application data directory".into()))?,
    };
    ensure_isolated_data_dir(&target, default_dir.as_deref())?;
    Ok((target, default_dir))
}

/// Returns an isolated per-dataset WebView2 user-data folder unless explicitly overridden
/// via `WEBVIEW2_USER_DATA_FOLDER`.
pub fn resolve_webview_data_dir(data_dir: &Path) -> PathBuf {
    if let Ok(explicit) = std::env::var("WEBVIEW2_USER_DATA_FOLDER") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    data_dir.join("ebwebview")
}

pub fn startup_log_path(data_dir: Option<&Path>) -> PathBuf {
    if let Some(dir) = data_dir {
        return dir.join("logs").join("startup.log");
    }
    if let Some(def) = resolve_default_local_data_dir() {
        return def.join("logs").join("startup.log");
    }
    std::env::temp_dir().join("hisab-startup.log")
}

pub fn append_startup_log(data_dir: Option<&Path>, message: &str) {
    let path = startup_log_path(data_dir);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len() > MAX_STARTUP_LOG_BYTES {
            let rotated = path.with_extension("log.1");
            let _ = fs::rename(&path, rotated);
        }
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(
            file,
            "[{} pid={}] {}",
            Utc::now().to_rfc3339(),
            std::process::id(),
            message
        );
    }
}

pub fn install_startup_panic_hook(data_dir: PathBuf) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("FATAL PANIC: {info}");
        append_startup_log(Some(&data_dir), &msg);
        show_startup_error_dialog(
            "Hisab Startup Error",
            &format!(
                "Hisab encountered an unexpected startup error and had to close.\n\nDetails: {info}\n\nLog file: {}",
                startup_log_path(Some(&data_dir)).display()
            ),
        );
        prev(info);
    }));
}

pub fn show_startup_error_dialog(title: &str, message: &str) {
    append_startup_log(None, &format!("UI Error Dialog [{title}]: {message}"));
    #[cfg(windows)]
    {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

        let w_title: Vec<u16> = OsStr::new(title).encode_wide().chain(Some(0)).collect();
        let w_msg: Vec<u16> = OsStr::new(message).encode_wide().chain(Some(0)).collect();
        unsafe {
            MessageBoxW(
                std::ptr::null_mut(),
                w_msg.as_ptr(),
                w_title.as_ptr(),
                MB_OK | MB_ICONERROR,
            );
        }
    }
    #[cfg(not(windows))]
    {
        eprintln!("[{title}] {message}");
    }
}

fn read_ipc_info(data_dir: &Path) -> Option<InstanceIpcInfo> {
    let raw = fs::read_to_string(data_dir.join(INSTANCE_IPC_FILENAME)).ok()?;
    serde_json::from_str(&raw).ok()
}

fn read_pid_file(data_dir: &Path) -> Option<u32> {
    let raw = fs::read_to_string(data_dir.join(INSTANCE_PID_FILENAME)).ok()?;
    raw.trim().parse::<u32>().ok()
}

fn try_send_focus_signal(info: &InstanceIpcInfo) -> bool {
    let addr: SocketAddr = ([127, 0, 0, 1], info.port).into();
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(450)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(2500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
    let line = format!("{} FOCUS\n", info.secret);
    if stream.write_all(line.as_bytes()).is_err() {
        return false;
    }
    let mut reader = BufReader::new(stream);
    let mut reply = String::new();
    if reader.read_line(&mut reply).is_ok() && reply.trim() == "OK" {
        return true;
    }
    false
}

/// Acquires single-instance ownership for `data_dir` or focuses an already-running
/// instance of Hisab using the same `data_dir`. Includes bounded recovery for rapid
/// close/reopen and safe cleanup of hung/hidden Hisab processes when needed.
pub fn acquire_or_focus_existing<F: Fn() + Send + Sync + 'static>(
    data_dir: &Path,
) -> AppResult<InstanceAcquireResult<F>> {
    crate::db::ensure_real_dir(data_dir)?;
    let lock_path = data_dir.join(INSTANCE_LOCK_FILENAME);
    let start = Instant::now();
    let timeout = Duration::from_secs(8);
    let mut attempted_hung_recovery = false;

    loop {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)?;

        match file.try_lock() {
            Ok(()) => {
                // Ownership acquired! Write PID + bind local focus listener.
                let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| {
                    AppError::Internal(format!("Failed to bind single-instance IPC listener: {e}"))
                })?;
                let port = listener.local_addr()?.port();
                let secret = format!(
                    "{}{}",
                    uuid::Uuid::new_v4().simple(),
                    uuid::Uuid::new_v4().simple()
                );
                let info = InstanceIpcInfo {
                    pid: std::process::id(),
                    port,
                    secret: secret.clone(),
                    started_at: Utc::now().to_rfc3339(),
                };
                let ipc_path = data_dir.join(INSTANCE_IPC_FILENAME);
                let ipc_tmp = data_dir.join(format!("{INSTANCE_IPC_FILENAME}.tmp"));
                fs::write(&ipc_tmp, serde_json::to_vec(&info).unwrap_or_default())?;
                fs::rename(&ipc_tmp, &ipc_path)?;
                let _ = fs::write(
                    data_dir.join(INSTANCE_PID_FILENAME),
                    std::process::id().to_string(),
                );

                let stop = Arc::new(AtomicBool::new(false));
                let stop_clone = Arc::clone(&stop);
                let focus_handler: Arc<Mutex<Option<Arc<F>>>> = Arc::new(Mutex::new(None));
                let handler_clone = Arc::clone(&focus_handler);
                let data_dir_log = data_dir.to_path_buf();

                let handle = thread::Builder::new()
                    .name("hisab-single-instance".into())
                    .spawn(move || {
                        let _ = listener.set_nonblocking(true);
                        while !stop_clone.load(Ordering::Relaxed) {
                            match listener.accept() {
                                Ok((mut stream, _)) => {
                                    let _ = stream.set_nonblocking(false);
                                    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
                                    let mut line = String::new();
                                    let mut reader = BufReader::new(&stream);
                                    if reader.read_line(&mut line).is_ok() {
                                        let expected = format!("{secret} FOCUS");
                                        if line.trim() == expected {
                                            // Wait briefly if primary window is still finishing creation
                                            let wait_start = Instant::now();
                                            let mut fired = false;
                                            while wait_start.elapsed() < Duration::from_secs(3) {
                                                let cb = handler_clone
                                                    .lock()
                                                    .ok()
                                                    .and_then(|g| g.clone());
                                                if let Some(f) = cb {
                                                    f();
                                                    fired = true;
                                                    break;
                                                }
                                                if stop_clone.load(Ordering::Relaxed) {
                                                    break;
                                                }
                                                thread::sleep(Duration::from_millis(40));
                                            }
                                            if fired {
                                                append_startup_log(
                                                    Some(&data_dir_log),
                                                    "Focused existing window from secondary launch",
                                                );
                                            }
                                            let _ = stream.write_all(b"OK\n");
                                            let _ = stream.flush();
                                        }
                                    }
                                }
                                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                                    thread::sleep(Duration::from_millis(50));
                                }
                                Err(_) => break,
                            }
                        }
                    })?;

                append_startup_log(
                    Some(data_dir),
                    &format!(
                        "Acquired single-instance lock (port={port}, ebwebview={})",
                        resolve_webview_data_dir(data_dir).display()
                    ),
                );
                return Ok(InstanceAcquireResult::Acquired(SingleInstanceGuard {
                    data_dir: data_dir.to_path_buf(),
                    lock_file: Some(file),
                    stop,
                    focus_handler,
                    listener_thread: Some(handle),
                }));
            }
            Err(_) => {
                // Another process holds `.hisab-instance.lock`!
                if let Some(info) = read_ipc_info(data_dir) {
                    #[cfg(windows)]
                    if info.pid != std::process::id() {
                        allow_foreground_for_pid(info.pid);
                    }
                    if try_send_focus_signal(&info) {
                        append_startup_log(
                            Some(data_dir),
                            &format!(
                                "Secondary launch focused active Hisab instance (pid={})",
                                info.pid
                            ),
                        );
                        return Ok(InstanceAcquireResult::FocusedExisting {
                            pid: Some(info.pid),
                        });
                    }
                }

                // If the holder is stuck/hidden on Windows with no working IPC after ~3.5s,
                // inspect ONLY the specific PID recorded in `.hisab-instance.ipc`/`.pid`.
                if !attempted_hung_recovery && start.elapsed() >= Duration::from_millis(3500) {
                    attempted_hung_recovery = true;
                    let holder_pid = read_ipc_info(data_dir)
                        .map(|i| i.pid)
                        .or_else(|| read_pid_file(data_dir));
                    if let Some(pid) = holder_pid {
                        if pid != std::process::id() {
                            #[cfg(windows)]
                            {
                                if is_hisab_process(pid) {
                                    if try_focus_win32_windows_by_pid(pid) {
                                        append_startup_log(
                                            Some(data_dir),
                                            &format!("Focused Win32 window of running Hisab instance (pid={pid})"),
                                        );
                                        return Ok(InstanceAcquireResult::FocusedExisting {
                                            pid: Some(pid),
                                        });
                                    }
                                    append_startup_log(
                                        Some(data_dir),
                                        &format!("Terminating unresponsive hidden Hisab instance (pid={pid})"),
                                    );
                                    terminate_conflicting_hisab_tree(pid);
                                }
                            }
                        }
                    }
                }

                if start.elapsed() >= timeout {
                    return Err(AppError::Conflict(format!(
                        "Another Hisab instance is currently holding {} and did not respond within {}s. Check startup log at {}.",
                        data_dir.display(),
                        timeout.as_secs(),
                        startup_log_path(Some(data_dir)).display()
                    )));
                }
                thread::sleep(Duration::from_millis(120));
            }
        }
    }
}

/// Checks whether a Tauri/WebView2 error looks like a transient resource/lock conflict
/// (`HRESULT 0x800700AA` — "The requested resource is in use.") during rapid reopen.
pub fn is_webview_lock_conflict(err_msg: &str) -> bool {
    let lower = err_msg.to_ascii_lowercase();
    lower.contains("0x800700aa")
        || lower.contains("requested resource is in use")
        || lower.contains("webview")
        || lower.contains("user data folder")
        || lower.contains("lock")
}

#[cfg(windows)]
fn allow_foreground_for_pid(pid: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
    unsafe {
        AllowSetForegroundWindow(pid);
    }
}

#[cfg(windows)]
fn is_hisab_process(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(handle);
        if ok == 0 || size == 0 {
            return false;
        }
        let exe_path = String::from_utf16_lossy(&buf[..size as usize]).to_ascii_lowercase();
        exe_path.ends_with("\\hisab-desktop.exe") || exe_path.ends_with("/hisab-desktop.exe")
    }
}

#[cfg(windows)]
fn try_focus_win32_windows_by_pid(target_pid: u32) -> bool {
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, TRUE};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, EnumWindows, GetWindowThreadProcessId, IsWindowVisible,
        SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    struct EnumState {
        target_pid: u32,
        focused: bool,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state = &mut *(lparam as *mut EnumState);
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == state.target_pid && IsWindowVisible(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
            SetForegroundWindow(hwnd);
            state.focused = true;
            return 0;
        }
        TRUE
    }

    unsafe {
        AllowSetForegroundWindow(target_pid);
        let mut st = EnumState {
            target_pid,
            focused: false,
        };
        EnumWindows(Some(enum_cb), &mut st as *mut EnumState as LPARAM);
        st.focused
    }
}

#[cfg(windows)]
/// Terminates ONLY a specific conflicting/hung `hisab-desktop.exe` PID and any direct child
/// `msedgewebview2.exe` processes whose `th32ParentProcessID == hisab_pid`.
/// Never terminates unrelated WebView2 processes.
fn terminate_conflicting_hisab_tree(hisab_pid: u32) {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, TerminateProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    };

    if !is_hisab_process(hisab_pid) {
        return;
    }

    let mut child_webview_pids = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap != INVALID_HANDLE_VALUE {
            let mut pe: PROCESSENTRY32W = std::mem::zeroed();
            pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut pe) != 0 {
                loop {
                    if pe.th32ParentProcessID == hisab_pid {
                        let end = pe
                            .szExeFile
                            .iter()
                            .position(|&c| c == 0)
                            .unwrap_or(pe.szExeFile.len());
                        let name = String::from_utf16_lossy(&pe.szExeFile[..end])
                            .to_ascii_lowercase();
                        if name == "msedgewebview2.exe" {
                            child_webview_pids.push(pe.th32ProcessID);
                        }
                    }
                    if Process32NextW(snap, &mut pe) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }

        let hp = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, hisab_pid);
        if !hp.is_null() {
            let _ = TerminateProcess(hp, 1);
            CloseHandle(hp);
        }
        for cpid in child_webview_pids {
            let cp = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, cpid);
            if !cp.is_null() {
                let _ = TerminateProcess(cp, 1);
                CloseHandle(cp);
            }
        }
    }
    thread::sleep(Duration::from_millis(250));
}
