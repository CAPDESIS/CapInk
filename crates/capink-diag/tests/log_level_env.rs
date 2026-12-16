use capink_diag::{LOG_LEVEL_ENV, LogLevel, RollingLogger};
use std::path::{Path, PathBuf};

fn all_records() -> [(LogLevel, &'static str); 5] {
    [
        (LogLevel::Error, "child-error"),
        (LogLevel::Warn, "child-warn"),
        (LogLevel::Info, "child-info"),
        (LogLevel::Debug, "child-debug"),
        (LogLevel::Trace, "child-trace"),
    ]
}

/// Child test executed in a separate process so `CAPINK_LOG_LEVEL` is set before the
/// logger is initialized without mutating the parent test process environment.
#[test]
fn env_filter_child() {
    let Some(dir) = std::env::var_os("CAPINK_DIAG_CHILD_DIR") else {
        return;
    };
    let logger = RollingLogger::new(PathBuf::from(dir)).expect("child logger must initialize");
    for (level, message) in all_records() {
        logger
            .append_line(level, message)
            .expect("append must succeed");
    }
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp_dir(prefix: &str) -> TempDirGuard {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("{prefix}_{}_{seq}_{unique}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    TempDirGuard(dir)
}

fn run_child(env_value: Option<&str>, dir: &Path) -> String {
    let mut cmd = std::process::Command::new(std::env::current_exe().expect("test exe"));
    cmd.arg("env_filter_child")
        .arg("--exact")
        .arg("--nocapture")
        .env_remove(LOG_LEVEL_ENV)
        .env("CAPINK_DIAG_CHILD_DIR", dir);
    if let Some(value) = env_value {
        cmd.env(LOG_LEVEL_ENV, value);
    }
    let output = cmd.output().expect("spawn child test process");
    assert!(
        output.status.success(),
        "child test failed for env {env_value:?}: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("read log dir")
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("capink-") && name.ends_with(".log"))
        })
        .collect();
    files.sort();
    files
        .iter()
        .map(|path| std::fs::read_to_string(path).expect("read log file"))
        .collect::<Vec<_>>()
        .join("")
}

#[test]
fn env_filter_is_case_insensitive_and_debug_trace_raise_verbosity() {
    let debug_guard = temp_dir("capink_diag_env_debug");
    let debug_log = run_child(Some("DeBuG"), &debug_guard.0);
    for expected in [
        "[ERROR] child-error",
        "[WARN] child-warn",
        "[INFO] child-info",
        "[DEBUG] child-debug",
    ] {
        assert!(
            debug_log.contains(expected),
            "missing {expected:?} in {debug_log:?}"
        );
    }
    assert!(!debug_log.contains("child-trace"), "{debug_log:?}");
    assert!(!debug_log.contains("[TRACE]"), "{debug_log:?}");

    let trace_guard = temp_dir("capink_diag_env_trace");
    let trace_log = run_child(Some("TRACE"), &trace_guard.0);
    for expected in [
        "[ERROR] child-error",
        "[WARN] child-warn",
        "[INFO] child-info",
        "[DEBUG] child-debug",
        "[TRACE] child-trace",
    ] {
        assert!(
            trace_log.contains(expected),
            "missing {expected:?} in {trace_log:?}"
        );
    }
}

#[test]
fn env_filter_warn_suppresses_info_debug_and_trace() {
    let guard = temp_dir("capink_diag_env_warn");
    let log = run_child(Some("warn"), &guard.0);
    assert!(log.contains("[ERROR] child-error"), "{log:?}");
    assert!(log.contains("[WARN] child-warn"), "{log:?}");
    assert!(!log.contains("child-info"), "{log:?}");
    assert!(!log.contains("child-debug"), "{log:?}");
    assert!(!log.contains("child-trace"), "{log:?}");
    assert_eq!(log.lines().count(), 2, "{log:?}");
}

#[test]
fn env_filter_invalid_or_unset_falls_back_to_info() {
    for env_value in [None, Some("LOUD-not-a-level"), Some("INFO\nFAKE")] {
        let guard = temp_dir("capink_diag_env_invalid");
        let log = run_child(env_value, &guard.0);
        for expected in [
            "[ERROR] child-error",
            "[WARN] child-warn",
            "[INFO] child-info",
        ] {
            assert!(
                log.contains(expected),
                "missing {expected:?} for env {env_value:?} in {log:?}"
            );
        }
        assert!(!log.contains("child-debug"), "{env_value:?}: {log:?}");
        assert!(!log.contains("child-trace"), "{env_value:?}: {log:?}");
        assert_eq!(log.lines().count(), 3, "{env_value:?}: {log:?}");
        if let Some(raw) = env_value {
            assert!(!log.contains(raw), "invalid env leaked verbatim: {log:?}");
        }
    }
}
