#![cfg_attr(not(any(windows, test)), allow(dead_code))]
//! Portable, std-only helpers for writing user exports (PNG, PDF, diagnostics) safely.
//!
//! Exports are written to a sibling temp file and renamed over the destination. There is
//! deliberately NO in-place `File::create` fallback: if the rename cannot complete the caller gets
//! an error and the destination is left untouched, never half written.

use crate::PlatformError;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static EXPORT_FILE_SEQ: AtomicU64 = AtomicU64::new(1);

/// Highest numeric suffix tried by [`unique_export_candidate`] (`name-2` .. `name-99`).
pub(crate) const MAX_EXPORT_SUFFIX: u32 = 99;

fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// Writes `bytes` to `path` via temp file + rename. Refuses symlinked parents/targets and returns
/// an error (leaving `path` untouched and removing the temp file) if the rename cannot complete.
pub(crate) fn write_file_atomic(path: &Path, bytes: &[u8], tag: &str) -> Result<(), PlatformError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if is_symlink(parent) {
        return Err(PlatformError::Os(format!(
            "refusing to write {tag} under symlink directory"
        )));
    }
    if is_symlink(path) {
        return Err(PlatformError::Os(format!(
            "refusing to write {tag} through symlink"
        )));
    }
    // Clear stale temp files left by a crashed export (`.capink-snap-*`, `.capink-pdf-*`).
    let _ = capink_core::tmpsweep::sweep_export_tmp(parent);
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let seq = EXPORT_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(
        ".capink-{tag}-{}-{nonce}-{seq}.tmp",
        std::process::id()
    ));
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| PlatformError::Os(e.to_string()))?;
    if let Err(e) = f
        .write_all(bytes)
        .and_then(|()| f.flush())
        .and_then(|()| f.sync_all())
    {
        drop(f);
        let _ = std::fs::remove_file(&tmp);
        return Err(PlatformError::Os(e.to_string()));
    }
    drop(f);
    let mut last_err = None;
    for attempt in 0..16u64 {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(err) => {
                // AV/Defender may briefly hold the temp file; only these errors are retried.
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
    let _ = std::fs::remove_file(&tmp);
    Err(PlatformError::Os(last_err.map_or_else(
        || "rename failed".to_owned(),
        |e| e.to_string(),
    )))
}

/// First free `stem.ext`, `stem-2.ext` .. `stem-99.ext`; `None` once every suffix is taken so the
/// caller reports an error instead of overwriting the base file.
pub(crate) fn unique_export_candidate(base: PathBuf) -> Option<PathBuf> {
    if std::fs::symlink_metadata(&base).is_err() {
        return Some(base);
    }
    let stem = base
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("capink-export")
        .to_owned();
    let ext = base.extension().and_then(|e| e.to_str()).unwrap_or("");
    (2..=MAX_EXPORT_SUFFIX).find_map(|idx| {
        let name = if ext.is_empty() {
            format!("{stem}-{idx}")
        } else {
            format!("{stem}-{idx}.{ext}")
        };
        let candidate = base.with_file_name(name);
        std::fs::symlink_metadata(&candidate)
            .is_err()
            .then_some(candidate)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "capink-export-io-{name}-{}-{}",
            std::process::id(),
            EXPORT_FILE_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn atomic_write_replaces_file_and_leaves_no_temp() {
        let dir = scratch("ok");
        let out = dir.join("a.pdf");
        std::fs::write(&out, b"old").unwrap();
        write_file_atomic(&out, b"new-bytes", "pdf").unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), b"new-bytes");
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn failed_rename_returns_error_and_never_writes_in_place() {
        let dir = scratch("rename-fail");
        // A non-empty directory at the destination makes the rename fail on every OS.
        let out = dir.join("blocked.png");
        std::fs::create_dir_all(out.join("child")).unwrap();
        let err = write_file_atomic(&out, b"payload", "png");
        assert!(err.is_err(), "rename onto a directory must fail");
        assert!(out.is_dir(), "destination must be untouched");
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "temp file must be cleaned up");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn unique_candidate_returns_none_after_all_suffixes_collide() {
        let dir = scratch("collide");
        let base = dir.join("capink-20261206-120000.pdf");
        assert_eq!(unique_export_candidate(base.clone()), Some(base.clone()));
        std::fs::write(&base, b"x").unwrap();
        assert_eq!(
            unique_export_candidate(base.clone()),
            Some(dir.join("capink-20261206-120000-2.pdf"))
        );
        for idx in 2..=MAX_EXPORT_SUFFIX {
            std::fs::write(dir.join(format!("capink-20261206-120000-{idx}.pdf")), b"x").unwrap();
        }
        // 100 files now collide (base + suffixes 2..=99): the base must not be returned.
        assert_eq!(unique_export_candidate(base), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
