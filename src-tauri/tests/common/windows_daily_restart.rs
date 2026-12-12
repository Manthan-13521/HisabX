use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use windows_sys::core::BOOL;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
    },
};

pub(super) struct WindowsDesktop {
    executable: PathBuf,
}

impl WindowsDesktop {
    pub(super) fn from_env(root: &Path) -> Self {
        assert!(root.join("HISAB_DISPOSABLE_WORKDAY_QA").is_file());
        let executable = PathBuf::from(
            std::env::var_os("HISAB_WORKDAY_DESKTOP_EXE").expect("verified desktop payload"),
        )
        .canonicalize()
        .unwrap();
        assert!(executable.starts_with(root));
        let expected = std::env::var("HISAB_WORKDAY_DESKTOP_SHA256").unwrap();
        assert_eq!(expected.len(), 64);
        let actual = format!("{:x}", Sha256::digest(fs::read(&executable).unwrap()));
        assert_eq!(actual, expected, "unexpected Windows desktop executable");
        Self { executable }
    }

    pub(super) fn restart(
        &self,
        data: &Path,
        day: usize,
        abrupt: bool,
    ) -> super::checkpoint::RestartProof {
        let log = data.join("logs/startup.log");
        // Preserve older segments before the application's rotation threshold.
        let mut log_start = fs::metadata(&log).map_or(0, |m| m.len());
        if log_start >= 1024 * 1024 {
            let segment = log.with_file_name(format!("startup-before-day-{day:04}.log"));
            assert!(!segment.exists(), "duplicate startup log segment");
            fs::rename(&log, segment).unwrap();
            log_start = 0;
        }
        let mut desktop = ScopedDesktop(
            Command::new(&self.executable)
                .current_dir(self.executable.parent().unwrap())
                .env("HISAB_DATA_DIR", data)
                .env("HISAB_DOWNLOADS_DIR", data.join("qa-downloads"))
                .env("HISAB_FAIL_CLOSED_ISOLATION", "1")
                .env("HISAB_SECRET_BACKEND", "memory")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(120);
        let mut window = MainWindow {
            pid: desktop.0.id(),
            hwnd: std::ptr::null_mut(),
        };
        loop {
            assert!(
                desktop.0.try_wait().unwrap().is_none(),
                "desktop exited during startup"
            );
            unsafe { EnumWindows(Some(find_desktop_window), &mut window as *mut _ as LPARAM) };
            if !window.hwnd.is_null() {
                break;
            }
            assert!(Instant::now() < deadline, "Hisab window did not open");
            thread::sleep(Duration::from_millis(75));
        }

        if abrupt {
            desktop.0.kill().unwrap();
            desktop.0.wait().unwrap();
        } else {
            assert_ne!(unsafe { PostMessageW(window.hwnd, WM_CLOSE, 0, 0) }, 0);
            let deadline = Instant::now() + Duration::from_secs(180);
            loop {
                if let Some(status) = desktop.0.try_wait().unwrap() {
                    assert!(status.success(), "desktop shutdown failed: {status}");
                    break;
                }
                assert!(Instant::now() < deadline, "desktop failed to close cleanly");
                thread::sleep(Duration::from_millis(75));
            }
        }

        let mut log = fs::File::open(&log).unwrap();
        let mut current_run = String::new();
        log.seek(SeekFrom::Start(log_start)).unwrap();
        log.read_to_string(&mut current_run).unwrap();
        let pid = format!(" pid={}]", window.pid);
        let has_line = |message: &str| {
            current_run
                .lines()
                .any(|line| line.contains(&pid) && line.contains(message))
        };
        assert!(has_line("Launching Hisab Desktop"));
        assert!(has_line("Acquired single-instance lock"));
        assert!(!current_run.contains("failed:") && !current_run.contains("panic"));
        assert_eq!(has_line("Clean application exit"), !abrupt);
        super::checkpoint::RestartProof {
            pid: window.pid,
            log_start,
            log_end: log.stream_position().unwrap(),
            abrupt,
            startup_lines: current_run
                .lines()
                .filter(|line| line.contains(&pid))
                .map(str::to_owned)
                .collect(),
        }
    }
}

struct ScopedDesktop(Child);
impl Drop for ScopedDesktop {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

struct MainWindow {
    pid: u32,
    hwnd: HWND,
}

unsafe extern "system" fn find_desktop_window(hwnd: HWND, argument: LPARAM) -> BOOL {
    let target = &mut *(argument as *mut MainWindow);
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == target.pid {
        let mut title = [0u16; 128];
        let size = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
        if size > 0
            && String::from_utf16_lossy(&title[..size as usize]) == "Hisab — Business Made Simple"
        {
            target.hwnd = hwnd;
            return 0;
        }
    }
    1
}
