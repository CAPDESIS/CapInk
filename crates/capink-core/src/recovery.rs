//! Atomic, bounded multi-page session recovery snapshot helpers.
//!
//! Writes go through a sibling temp file (`<name>.<pid>.<seq>.tmp`) with owner-only permissions
//! on Unix, `sync_all()`, and an atomic rename, reusing [`crate::tmpsweep::sweep_config_tmp`] to
//! clear stale temp files left by a crash. Symlinked parents or targets are always refused, and
//! reads are size-capped so a corrupted or adversarial file cannot exhaust memory.
//!
//! Enabling automatic recovery snapshots remains opt-in via
//! [`crate::config::CanvasConfig::auto_save_sessions`] (default `false`). [`CrashRecovery`] drives
//! the snapshot for hosts that honor that opt-in.

use crate::engine::CapInkEngine;
use crate::model::BoardMode;
use crate::tmpsweep;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

/// Default recovery snapshot filename stored alongside `config.json`.
pub const RECOVERY_FILE_NAME: &str = "recovery-session.json";

/// Hard upper bound on serialized recovery snapshot size (32 MiB).
pub const MAX_RECOVERY_BYTES: u64 = 32 * 1024 * 1024;

/// Errors returned when saving, loading, or removing a recovery snapshot.
#[derive(Debug, Error)]
pub enum RecoveryError {
    /// Filesystem I/O failure.
    #[error("recovery I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// JSON serialization, deserialization, or validation failure.
    #[error("recovery JSON error: {0}")]
    Json(#[from] serde_json::Error),
    /// Refused to follow or write through a symbolic link.
    #[error("refusing to access recovery snapshot via symlink: {0}")]
    Symlink(&'static str),
    /// Recovery payload or file exceeded [`MAX_RECOVERY_BYTES`].
    #[error("recovery snapshot size {size} bytes exceeds limit {limit} bytes")]
    TooLarge {
        /// Observed or serialized byte count.
        size: u64,
        /// Configured upper bound in bytes.
        limit: u64,
    },
}

/// Returns the default recovery snapshot path alongside `config_path`.
pub fn recovery_path_for_config(config_path: &Path) -> PathBuf {
    match config_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(RECOVERY_FILE_NAME),
        _ => PathBuf::from(RECOVERY_FILE_NAME),
    }
}

fn ensure_not_symlink(path: &Path, label: &'static str) -> Result<(), RecoveryError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Err(RecoveryError::Symlink(label)),
        Ok(_) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

fn check_parent_not_symlink(path: &Path) -> Result<(), RecoveryError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        ensure_not_symlink(parent, "parent directory")?;
    }
    Ok(())
}

/// Atomically persists the engine's full multi-page deck to `path`.
///
/// The existing snapshot at `path` stays untouched if serialization exceeds
/// [`MAX_RECOVERY_BYTES`] or if writing/renaming the temp file fails.
pub fn save_recovery_atomic(engine: &CapInkEngine, path: &Path) -> Result<(), RecoveryError> {
    static RECOVERY_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _parent_existed = parent.exists();
        fs::create_dir_all(parent)?;
        ensure_not_symlink(parent, "parent directory")?;
        #[cfg(unix)]
        if !_parent_existed {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
        }
    }

    ensure_not_symlink(path, "snapshot path")?;
    let json = engine.save_deck_json()?;
    let size = json.len() as u64;
    if size > MAX_RECOVERY_BYTES {
        return Err(RecoveryError::TooLarge {
            size,
            limit: MAX_RECOVERY_BYTES,
        });
    }

    let _ = tmpsweep::sweep_config_tmp(path);

    let seq = RECOVERY_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let mut tmp_os = path.as_os_str().to_os_string();
    tmp_os.push(format!(".{pid}.{seq}.tmp"));
    let tmp_path = PathBuf::from(tmp_os);

    let write_result = (|| -> std::io::Result<()> {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp_path)?;
        file.write_all(json.as_bytes())?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }

    let rename_result = ensure_not_symlink(path, "snapshot path").and_then(|()| {
        let mut last_err = None;
        for attempt in 0..16u64 {
            match fs::rename(&tmp_path, path) {
                Ok(()) => return Ok(()),
                Err(err) => {
                    let transient = err.kind() == std::io::ErrorKind::PermissionDenied
                        || matches!(err.raw_os_error(), Some(5 | 32));
                    if transient && attempt < 15 {
                        std::thread::sleep(std::time::Duration::from_millis(20 * (attempt + 1)));
                        last_err = Some(err);
                        continue;
                    }
                    last_err = Some(err);
                    break;
                }
            }
        }
        Err(RecoveryError::Io(last_err.unwrap_or_else(|| {
            std::io::Error::other("recovery rename failed")
        })))
    });

    if let Err(err) = rename_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    Ok(())
}

/// Loads and validates a recovery snapshot from `path` into `engine`.
///
/// Returns `Ok(false)` when no snapshot file exists. Returns `Err` without mutating `engine` if
/// the path is a symlink, exceeds [`MAX_RECOVERY_BYTES`], or fails deck validation.
pub fn load_recovery(engine: &mut CapInkEngine, path: &Path) -> Result<bool, RecoveryError> {
    check_parent_not_symlink(path)?;
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(err) => return Err(err.into()),
    };
    if meta.file_type().is_symlink() {
        return Err(RecoveryError::Symlink("snapshot path"));
    }
    if !meta.file_type().is_file() {
        return Err(RecoveryError::Io(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "recovery snapshot path is not a regular file",
        )));
    }
    if meta.len() > MAX_RECOVERY_BYTES {
        return Err(RecoveryError::TooLarge {
            size: meta.len(),
            limit: MAX_RECOVERY_BYTES,
        });
    }

    let file = fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(MAX_RECOVERY_BYTES + 1).read_to_end(&mut bytes)?;
    let size = bytes.len() as u64;
    if size > MAX_RECOVERY_BYTES {
        return Err(RecoveryError::TooLarge {
            size,
            limit: MAX_RECOVERY_BYTES,
        });
    }
    let raw = String::from_utf8(bytes)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    engine.load_deck_json(&raw)?;
    Ok(true)
}

/// Removes the recovery snapshot at `path` if present, refusing symbolic links.
pub fn clear_recovery(path: &Path) -> Result<(), RecoveryError> {
    check_parent_not_symlink(path)?;
    ensure_not_symlink(path, "snapshot path")?;
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.into()),
    }
}

/// Keeps the recovery snapshot of one interactive session up to date, for users who opted in
/// through `auto_save_sessions`.
///
/// The host calls [`Self::restore`] at startup, [`Self::checkpoint`] periodically and
/// [`Self::finish`] on a deliberate quit. A crash or a killed process never reaches `finish`,
/// so the next start finds the last checkpoint.
#[derive(Debug)]
pub struct CrashRecovery {
    path: PathBuf,
    /// Deck JSON that the snapshot on disk holds, when this session wrote or restored it.
    saved: Option<String>,
}

impl CrashRecovery {
    /// Tracks the snapshot stored alongside `config_path`.
    pub fn for_config(config_path: &Path) -> Self {
        Self {
            path: recovery_path_for_config(config_path),
            saved: None,
        }
    }

    /// Loads the snapshot left by a session that did not quit, returning whether it did.
    ///
    /// Does nothing without the opt-in. A snapshot that cannot be loaded is renamed to
    /// `*.unreadable` so the next checkpoint does not overwrite it, and the error is returned.
    pub fn restore(&mut self, engine: &mut CapInkEngine) -> Result<bool, RecoveryError> {
        if !engine.auto_save_sessions {
            return Ok(false);
        }
        match load_recovery(engine, &self.path) {
            Ok(false) => Ok(false),
            Ok(true) => {
                // The frozen screen capture is not part of the snapshot.
                if engine.doc.mode == BoardMode::FrozenScreen {
                    engine.set_board_mode(BoardMode::Transparent);
                }
                self.saved = Some(engine.save_deck_json()?);
                Ok(true)
            }
            Err(err) => {
                let mut aside = self.path.as_os_str().to_os_string();
                aside.push(".unreadable");
                let _ = fs::rename(&self.path, aside);
                Err(err)
            }
        }
    }

    /// Writes the snapshot if the deck changed since the last one.
    ///
    /// Removes the snapshot this session owns once the deck is empty or the user opted out.
    pub fn checkpoint(&mut self, engine: &CapInkEngine) -> Result<(), RecoveryError> {
        if !engine.auto_save_sessions
            || engine.export_deck_pages().iter().all(|page| {
                page.strokes.is_empty()
                    && page.shapes.is_empty()
                    && page.texts.is_empty()
                    && page.steps.is_empty()
            })
        {
            return self.finish();
        }
        let json = engine.save_deck_json()?;
        if self.saved.as_ref() != Some(&json) {
            save_recovery_atomic(engine, &self.path)?;
            self.saved = Some(json);
        }
        Ok(())
    }

    /// Removes the snapshot on a deliberate quit.
    ///
    /// A file this session neither wrote nor restored is left alone.
    pub fn finish(&mut self) -> Result<(), RecoveryError> {
        if self.saved.is_some() {
            clear_recovery(&self.path)?;
            self.saved = None;
        }
        Ok(())
    }
}
