//! One writer per project. Uses an OS file lock on `.creativity.lock`, which
//! the OS releases automatically if the process dies (no stale locks).

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum LockError {
    /// Another Creativity process holds the project.
    Busy(String),
    Io(creativity_core::Error),
}

impl std::fmt::Display for LockError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LockError::Busy(who) => write!(f, "el proyecto ya está abierto en otro proceso de Creativity ({who})"),
            LockError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for LockError {}

pub struct ProjectLock {
    _file: File,
    pub path: PathBuf,
}

impl ProjectLock {
    pub fn acquire(dir: &Path) -> Result<Self, LockError> {
        let path = dir.join(".creativity.lock");
        let mut file = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(&path).map_err(|e| LockError::Io(e.into()))?;
        match file.try_lock() {
            Ok(()) => {
                let _ = file.set_len(0);
                let _ = writeln!(file, "pid {}", std::process::id());
                Ok(Self { _file: file, path })
            }
            Err(std::fs::TryLockError::WouldBlock) => {
                let who = std::fs::read_to_string(&path).unwrap_or_default().trim().to_string();
                Err(LockError::Busy(if who.is_empty() { "desconocido".into() } else { who }))
            }
            Err(std::fs::TryLockError::Error(e)) => Err(LockError::Io(e.into())),
        }
    }
}
