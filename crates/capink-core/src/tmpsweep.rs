//! Bounded sweep of orphaned temporary files left behind by a crash between the temp write
//! and the atomic rename (`config.json.<pid>.<seq>.tmp`, `.capink-snap-*.tmp`, `.capink-pdf-*.tmp`).
//!
//! Only regular files (never symlinks) that match CapInk's own naming pattern **and** are older
//! than the given age are removed, in a single non-recursive directory pass.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

/// Minimum age before a temp file is considered orphaned (a live writer finishes in seconds).
pub const STALE_TMP_MIN_AGE: Duration = Duration::from_secs(60 * 60);
/// Upper bound on directory entries inspected per sweep.
const MAX_ENTRIES_SCANNED: usize = 4096;

/// True for `<base_name>.<digits>.<digits>.tmp`, the pattern `AppConfig::save_atomic` writes.
pub fn is_config_tmp_name(name: &str, base_name: &str) -> bool {
    let Some(rest) = name
        .strip_prefix(base_name)
        .and_then(|r| r.strip_prefix('.'))
    else {
        return false;
    };
    let Some(rest) = rest.strip_suffix(".tmp") else {
        return false;
    };
    let mut parts = rest.split('.');
    let (Some(pid), Some(seq), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    digits(pid) && digits(seq)
}

/// True for `.capink-snap-<pid>-<nonce>-<seq>.tmp` / `.capink-pdf-<pid>-<nonce>-<seq>.tmp`.
pub fn is_export_tmp_name(name: &str) -> bool {
    let Some(rest) = name
        .strip_prefix(".capink-snap-")
        .or_else(|| name.strip_prefix(".capink-pdf-"))
    else {
        return false;
    };
    let Some(rest) = rest.strip_suffix(".tmp") else {
        return false;
    };
    let mut n = 0usize;
    for part in rest.split('-') {
        if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        n += 1;
    }
    n == 3
}

/// Builds the `.capink-pdf-<pid>-<nonce>-<seq>.tmp` name accepted by [`is_export_tmp_name`].
pub fn export_pdf_tmp_name(pid: u32, nonce: u128, seq: u64) -> String {
    format!(".capink-pdf-{pid}-{nonce}-{seq}.tmp")
}

/// Removes stale temp files in `dir` whose file name satisfies `is_own_tmp`. Returns how many
/// were removed. Missing or unreadable directories are ignored.
pub fn sweep_stale_tmp(dir: &Path, min_age: Duration, is_own_tmp: impl Fn(&str) -> bool) -> usize {
    sweep_stale_tmp_at(dir, min_age, SystemTime::now(), is_own_tmp)
}

fn sweep_stale_tmp_at(
    dir: &Path,
    min_age: Duration,
    now: SystemTime,
    is_own_tmp: impl Fn(&str) -> bool,
) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0usize;
    for entry in entries.flatten().take(MAX_ENTRIES_SCANNED) {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if !is_own_tmp(&name) {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !meta.file_type().is_file() {
            continue;
        }
        let Ok(modified) = meta.modified() else {
            continue;
        };
        if now.duration_since(modified).unwrap_or_default() >= min_age
            && fs::remove_file(entry.path()).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

/// Sweeps stale `<config file name>.<pid>.<seq>.tmp` files next to `config_path`.
pub fn sweep_config_tmp(config_path: &Path) -> usize {
    let (Some(dir), Some(base)) = (
        config_path.parent().filter(|p| !p.as_os_str().is_empty()),
        config_path.file_name().and_then(|n| n.to_str()),
    ) else {
        return 0;
    };
    sweep_stale_tmp(dir, STALE_TMP_MIN_AGE, |n| is_config_tmp_name(n, base))
}

/// Sweeps stale `.capink-snap-*` / `.capink-pdf-*` temp files in an export directory.
pub fn sweep_export_tmp(dir: &Path) -> usize {
    sweep_stale_tmp(dir, STALE_TMP_MIN_AGE, is_export_tmp_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!(
            "capink-tmpsweep-{tag}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn name_patterns_match_only_own_temp_files() {
        assert!(is_config_tmp_name("config.json.123.4.tmp", "config.json"));
        assert!(!is_config_tmp_name("config.json.tmp", "config.json"));
        assert!(!is_config_tmp_name("config.json.1.2.3.tmp", "config.json"));
        assert!(!is_config_tmp_name("config.json.x.2.tmp", "config.json"));
        assert!(!is_config_tmp_name("other.json.1.2.tmp", "config.json"));
        assert!(is_export_tmp_name(".capink-snap-12-34567-8.tmp"));
        assert!(is_export_tmp_name(".capink-pdf-12-34567-8.tmp"));
        let generated = export_pdf_tmp_name(12, 34567, 8);
        assert_eq!(generated, ".capink-pdf-12-34567-8.tmp");
        assert!(is_export_tmp_name(&generated));
        assert!(!is_export_tmp_name(".capink-snap-12-34567.tmp"));
        assert!(!is_export_tmp_name("report.tmp"));
        assert!(!is_export_tmp_name(".capink-snap-a-b-c.tmp"));
    }

    #[test]
    fn removes_only_old_own_temp_files() {
        let dir = temp_dir("sweep");
        let own_old = dir.join("config.json.99.1.tmp");
        let foreign = dir.join("notes.tmp");
        let real_cfg = dir.join("config.json");
        for p in [&own_old, &foreign, &real_cfg] {
            fs::write(p, b"x").unwrap();
        }
        // Everything is brand new: nothing is removed.
        assert_eq!(sweep_config_tmp(&real_cfg), 0);
        assert!(own_old.exists());

        // Two hours later the own temp file is orphaned, foreign files are never touched.
        let later = SystemTime::now() + Duration::from_secs(2 * 3600);
        let removed = sweep_stale_tmp_at(&dir, STALE_TMP_MIN_AGE, later, |n| {
            is_config_tmp_name(n, "config.json")
        });
        assert_eq!(removed, 1);
        assert!(!own_old.exists());
        assert!(foreign.exists());
        assert!(real_cfg.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn never_follows_symlinks() {
        let dir = temp_dir("symlink");
        let victim = dir.join("victim.txt");
        fs::write(&victim, b"keep").unwrap();
        let link = dir.join("config.json.1.1.tmp");
        std::os::unix::fs::symlink(&victim, &link).unwrap();
        let later = SystemTime::now() + Duration::from_secs(2 * 3600);
        let removed = sweep_stale_tmp_at(&dir, STALE_TMP_MIN_AGE, later, |n| {
            is_config_tmp_name(n, "config.json")
        });
        assert_eq!(removed, 0);
        assert!(victim.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
