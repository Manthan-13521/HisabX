//! Cross-process guard for the desktop and companion CLI. The lock file is never removed.
use crate::error::{AppError, AppResult};
use std::fs::{self, File, OpenOptions};
use std::path::Path;

pub struct DatasetLock {
    file: File,
}

impl DatasetLock {
    fn open(root: &Path) -> AppResult<File> {
        fs::create_dir_all(root)?;
        Ok(OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join(".aquasync-dataset.lock"))?)
    }

    pub(crate) fn shared(root: &Path) -> AppResult<Self> {
        let file = Self::open(root)?;
        file.try_lock_shared().map_err(|err| {
            AppError::Conflict(format!("AquaSync data is in use or being restored: {err}"))
        })?;
        Ok(Self { file })
    }

    pub(crate) fn exclusive(root: &Path) -> AppResult<Self> {
        let file = Self::open(root)?;
        file.try_lock().map_err(|err| {
            AppError::Conflict(format!(
                "Close other AquaSync desktop or CLI sessions before restoring: {err}"
            ))
        })?;
        Ok(Self { file })
    }

    pub fn for_cli(root: &Path) -> AppResult<Self> {
        let lock = Self::shared(root)?;
        crate::backup::require_no_pending_restore(root)?;
        Ok(lock)
    }

    // Explicitly unlock before reacquiring in another mode, after closed SQLite handles.
    pub(crate) fn release(self) -> AppResult<()> {
        Ok(self.file.unlock()?)
    }
}
