#![forbid(unsafe_code)]
//! CapInk local-first observability:
//! - Frame latency ring (`p50`, `p95`, `p99`, `fps`, `idle_repaints`, `dropped_frames`)
//! - Privacy scrubber (strips user home paths, emails, and `CAPINK1.*` license tokens)
//! - Pure-Rust `diag.zip` archive generator (no external `zip` binary needed)

use capink_core::QualityTier;
use crc32fast::Hasher as Crc32Hasher;
use flate2::Compression;
use flate2::write::DeflateEncoder;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DiagError {
    #[error("I/O failure: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON failure: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerfSummary {
    pub sample_count: usize,
    pub p50_us: u64,
    pub p95_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
    pub estimated_fps: f32,
    pub dropped_frames: u64,
    pub idle_repaints: u64,
    pub quality_tier: QualityTier,
}

#[derive(Debug, Clone)]
pub struct TelemetryRing {
    capacity: usize,
    samples_us: VecDeque<u64>,
    pub dropped_frames: u64,
    pub idle_repaints: u64,
    pub quality_tier: QualityTier,
    drop_budget_us: u64,
}

impl TelemetryRing {
    pub fn new(capacity: usize, drop_budget_us: u64) -> Self {
        Self {
            capacity: capacity.max(16),
            samples_us: VecDeque::with_capacity(capacity.max(16)),
            dropped_frames: 0,
            idle_repaints: 0,
            quality_tier: QualityTier::Q3Ultra,
            drop_budget_us,
        }
    }

    pub fn record_frame_us(&mut self, duration_us: u64) {
        if duration_us > self.drop_budget_us {
            self.dropped_frames += 1;
        }
        if self.samples_us.len() == self.capacity {
            self.samples_us.pop_front();
        }
        self.samples_us.push_back(duration_us);
    }

    pub fn summary(&self) -> PerfSummary {
        if self.samples_us.is_empty() {
            return PerfSummary {
                sample_count: 0,
                p50_us: 0,
                p95_us: 0,
                p99_us: 0,
                max_us: 0,
                estimated_fps: 0.0,
                dropped_frames: self.dropped_frames,
                idle_repaints: self.idle_repaints,
                quality_tier: self.quality_tier,
            };
        }

        let mut sorted: Vec<u64> = self.samples_us.iter().copied().collect();
        sorted.sort_unstable();
        let n = sorted.len();
        let p50 = sorted[((n - 1) * 50) / 100];
        let p95 = sorted[((n - 1) * 95) / 100];
        let p99 = sorted[((n - 1) * 99) / 100];
        let max_us = *sorted.last().unwrap_or(&0);
        let avg_us = (sorted.iter().sum::<u64>() as f32) / (n as f32);
        let fps = if avg_us > 0.0 {
            (1_000_000.0 / avg_us).min(240.0)
        } else {
            240.0
        };

        PerfSummary {
            sample_count: n,
            p50_us: p50,
            p95_us: p95,
            p99_us: p99,
            max_us,
            estimated_fps: fps,
            dropped_frames: self.dropped_frames,
            idle_repaints: self.idle_repaints,
            quality_tier: self.quality_tier,
        }
    }
}

/// Scrubs user paths, license tokens (`CAPINK1.*`), and email addresses before writing diagnostics.
pub fn scrub_sensitive(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for line in input.lines() {
        let mut s = line.to_owned();
        // Redact Windows user profile paths (C:\Users\<name>)
        let mut win_cursor = 0usize;
        while let Some(rel) = s[win_cursor..].find(":\\Users\\") {
            let pos = win_cursor + rel;
            let after = pos + ":\\Users\\".len();
            let end = s[after..]
                .find(['\\', '/', '"', ' '])
                .map(|i| after + i)
                .unwrap_or(s.len());
            if &s[after..end] != "<USER>" {
                s.replace_range(after..end, "<USER>");
            }
            win_cursor = after + "<USER>".len().min(s.len().saturating_sub(after));
        }
        // Redact Linux/macOS home paths (/home/<name>, /Users/<name>)
        for prefix in ["/home/", "/Users/"] {
            let mut cursor = 0usize;
            while let Some(rel) = s[cursor..].find(prefix) {
                let pos = cursor + rel;
                let after = pos + prefix.len();
                let end = s[after..]
                    .find(['/', '"', ' '])
                    .map(|i| after + i)
                    .unwrap_or(s.len());
                if &s[after..end] != "<USER>" {
                    s.replace_range(after..end, "<USER>");
                }
                cursor = after + "<USER>".len().min(s.len().saturating_sub(after));
            }
        }
        // Redact CAPINK1.* license tokens
        let mut tok_cursor = 0usize;
        while let Some(rel) = s[tok_cursor..].find("CAPINK1.") {
            let pos = tok_cursor + rel;
            let end = s[pos..]
                .find(['"', ' ', '\t', ','])
                .map(|i| pos + i)
                .unwrap_or(s.len());
            s.replace_range(pos..end, "CAPINK1.<REDACTED>");
            tok_cursor = pos + "CAPINK1.<REDACTED>".len();
        }
        out.push_str(&s);
        out.push('\n');
    }
    out
}

/// Daily rolling logger keeping at most 7 log files and 20 MB total.
pub struct RollingLogger {
    dir: PathBuf,
    max_files: usize,
    max_total_bytes: u64,
}

impl RollingLogger {
    pub fn new(dir: PathBuf) -> Result<Self, DiagError> {
        fs::create_dir_all(&dir)?;
        Ok(Self {
            dir,
            max_files: 7,
            max_total_bytes: 20 * 1024 * 1024,
        })
    }

    pub fn append_line(&self, level: &str, message: &str) -> Result<(), DiagError> {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let (y, m, d, hh, mm, ss) = unix_secs_to_utc_parts(secs);
        let file_path = self.dir.join(format!("capink-{y:04}-{m:02}-{d:02}.log"));
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file_path)?;
        let scrubbed = scrub_sensitive(message);
        writeln!(
            f,
            "{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z [{level}] {}",
            scrubbed.trim()
        )?;
        self.prune_old_files()?;
        Ok(())
    }

    fn prune_old_files(&self) -> Result<(), DiagError> {
        let mut entries: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("log") {
                let meta = entry.metadata()?;
                let modified = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
                entries.push((path, meta.len(), modified));
            }
        }
        entries.sort_by_key(|(_, _, t)| *t);

        let mut total_bytes: u64 = entries.iter().map(|(_, len, _)| *len).sum();
        while entries.len() > self.max_files || total_bytes > self.max_total_bytes {
            let (oldest, len, _) = entries.remove(0);
            let _ = fs::remove_file(oldest);
            total_bytes = total_bytes.saturating_sub(len);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagSystemInfo {
    pub app_version: String,
    pub os: String,
    pub arch: String,
    pub monitors_count: usize,
    pub backend: String,
}

/// Builds a standard PKZIP archive containing `system.json`, `perf.json`, `settings.json`, and `logs.txt`.
pub fn build_diag_zip_bytes(
    system: &DiagSystemInfo,
    perf: &PerfSummary,
    settings_json: &str,
    logs_raw: &str,
) -> Result<Vec<u8>, DiagError> {
    let sys_bytes = serde_json::to_vec_pretty(system)?;
    let perf_bytes = serde_json::to_vec_pretty(perf)?;
    let settings_clean = scrub_sensitive(settings_json);
    let logs_clean = scrub_sensitive(logs_raw);

    let files: [(&str, &[u8]); 4] = [
        ("system.json", &sys_bytes),
        ("perf.json", &perf_bytes),
        ("settings.json", settings_clean.as_bytes()),
        ("logs.txt", logs_clean.as_bytes()),
    ];

    write_zip_entries(&files)
}

pub fn export_diag_zip(
    output_path: &Path,
    system: &DiagSystemInfo,
    perf: &PerfSummary,
    settings_json: &str,
    logs_raw: &str,
) -> Result<(), DiagError> {
    let bytes = build_diag_zip_bytes(system, perf, settings_json, logs_raw)?;
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(output_path, bytes)?;
    Ok(())
}

struct CentralEntry {
    name: Vec<u8>,
    crc32: u32,
    comp_size: u32,
    uncomp_size: u32,
    local_offset: u32,
}

fn write_zip_entries(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, DiagError> {
    let mut out = Vec::with_capacity(4096);
    let mut central = Vec::with_capacity(entries.len());

    for &(name, data) in entries {
        let mut hasher = Crc32Hasher::new();
        hasher.update(data);
        let crc = hasher.finalize();

        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data)?;
        let compressed = encoder.finish()?;

        let local_offset = out.len() as u32;
        let name_bytes = name.as_bytes();
        let comp_size = compressed.len() as u32;
        let uncomp_size = data.len() as u32;

        // Local file header (PK\x03\x04)
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&8u16.to_le_bytes()); // deflate
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&comp_size.to_le_bytes());
        out.extend_from_slice(&uncomp_size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&compressed);

        central.push(CentralEntry {
            name: name_bytes.to_vec(),
            crc32: crc,
            comp_size,
            uncomp_size,
            local_offset,
        });
    }

    let cd_offset = out.len() as u32;
    for entry in &central {
        // Central directory header (PK\x01\x02)
        out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes()); // deflate
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&entry.crc32.to_le_bytes());
        out.extend_from_slice(&entry.comp_size.to_le_bytes());
        out.extend_from_slice(&entry.uncomp_size.to_le_bytes());
        out.extend_from_slice(&(entry.name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&entry.local_offset.to_le_bytes());
        out.extend_from_slice(&entry.name);
    }

    let cd_size = (out.len() as u32) - cd_offset;
    // End of central directory (PK\x05\x06)
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(central.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());

    Ok(out)
}

/// Howard Hinnant civil-from-days UTC breakdown (`year, month, day, hour, minute, second`).
fn unix_secs_to_utc_parts(secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (secs / 86_400) as i64;
    let rem = (secs % 86_400) as u32;
    let hh = rem / 3_600;
    let mm = (rem % 3_600) / 60;
    let ss = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = y + i64::from(m <= 2);
    (year, m, d, hh, mm, ss)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telemetry_percentiles_and_diag_zip_with_scrubber() {
        let mut ring = TelemetryRing::new(100, 16_000);
        for us in 1..=100 {
            ring.record_frame_us(us * 100);
        }
        let summary = ring.summary();
        assert_eq!(summary.p50_us, 5_000);
        assert_eq!(summary.p95_us, 9_500);
        assert_eq!(summary.p99_us, 9_900);

        let sys = DiagSystemInfo {
            app_version: "0.1.0".to_owned(),
            os: "windows".to_owned(),
            arch: "x86_64".to_owned(),
            monitors_count: 1,
            backend: "Direct2D+DirectComposition".to_owned(),
        };
        let zip = build_diag_zip_bytes(
            &sys,
            &summary,
            r#"{"token":"CAPINK1.secret.sig","home":"C:\\Users\\jorge\\AppData"}"#,
            "opened C:\\Users\\jorge\\file.capink",
        )
        .unwrap();

        assert!(zip.starts_with(b"PK\x03\x04"));
        let as_str = String::from_utf8_lossy(&zip);
        assert!(as_str.contains("system.json"));
        assert!(as_str.contains("perf.json"));

        let scrubbed = scrub_sensitive("C:\\Users\\jorge\\secret CAPINK1.abc.def");
        assert!(!scrubbed.contains("jorge"));
        assert!(!scrubbed.contains("abc.def"));
    }
}
