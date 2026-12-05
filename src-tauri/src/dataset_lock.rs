//! Cross-process guard for Hisab desktop. The lock file is never removed.
use crate::error::{AppError, AppResult};
use std::fs::{self, File, OpenOptions};
use std::path::Path;

pub struct DatasetLock {
    file: File,
}

impl DatasetLock {
    fn open(root: &Path) -> AppResult<File> {
        crate::db::ensure_real_dir(root)?;
        Ok(OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join(".hisab-dataset.lock"))?)
    }

    pub(crate) fn shared(root: &Path) -> AppResult<Self> {
        let file = Self::open(root)?;
        file.try_lock_shared().map_err(|err| {
            AppError::Conflict(format!("Hisab data is in use or being restored: {err}"))
        })?;
        Ok(Self { file })
    }

    pub(crate) fn exclusive(root: &Path) -> AppResult<Self> {
        let file = Self::open(root)?;
        file.try_lock().map_err(|err| {
            AppError::Conflict(format!(
                "Close other Hisab desktop sessions before restoring: {err}"
            ))
        })?;
        Ok(Self { file })
    }

    pub fn for_cli(root: &Path) -> AppResult<Self> {
        let lock = Self::shared(root)?;
        crate::backup::require_no_pending_restore(root)?;
        Ok(lock)
    }

    pub(crate) fn release(self) -> AppResult<()> {
        Ok(self.file.unlock()?)
    }
}
