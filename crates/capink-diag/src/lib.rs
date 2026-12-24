#![forbid(unsafe_code)]
#![deny(missing_docs)]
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
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

/// Maximum combined byte length accepted for `settings_json` and `logs_raw` when building `diag.zip`.
pub const MAX_DIAG_INPUT_BYTES: usize = 16 * 1024 * 1024;
const ZIP_UTF8_FLAG: u16 = 0x0800;

/// Errors returned while recording logs or exporting a diagnostic archive.
#[derive(Debug, Error)]
pub enum DiagError {
    /// Underlying filesystem or I/O error.
    #[error("I/O failure: {0}")]
    Io(#[from] std::io::Error),
    /// Serialization or deserialization error for JSON payloads inside `diag.zip`.
    #[error("JSON failure: {0}")]
    Json(#[from] serde_json::Error),
    /// Input or resulting archive exceeded `MAX_DIAG_INPUT_BYTES` or ZIP size limits.
    #[error("diagnostic archive exceeds size limits")]
    ArchiveTooLarge,
    /// Unrecognized log verbosity string passed to log-level parsing.
    #[error("invalid log level: {0}")]
    InvalidLogLevel(String),
}

/// Summary statistics computed from recent frame durations in [`TelemetryRing`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PerfSummary {
    /// Number of frame samples currently retained in the ring buffer.
    pub sample_count: usize,
    /// 50th-percentile (median) frame duration in microseconds.
    pub p50_us: u64,
    /// 95th-percentile frame duration in microseconds.
    pub p95_us: u64,
    /// 99th-percentile frame duration in microseconds.
    pub p99_us: u64,
    /// Maximum frame duration observed in the current window, in microseconds.
    pub max_us: u64,
    /// Estimated frames per second derived from the recorded samples.
    pub estimated_fps: f32,
    /// Cumulative count of frames whose duration exceeded the configured drop budget.
    pub dropped_frames: u64,
    /// Cumulative count of idle repaints recorded by the host.
    pub idle_repaints: u64,
    /// Active rendering quality tier when the summary was captured.
    pub quality_tier: QualityTier,
}

/// Fixed-capacity ring buffer storing recent frame durations and counters.
#[derive(Debug, Clone)]
pub struct TelemetryRing {
    capacity: usize,
    samples_us: VecDeque<u64>,
    /// Cumulative count of frames exceeding `drop_budget_us`.
    pub dropped_frames: u64,
    /// Cumulative count of idle repaints recorded by the host.
    pub idle_repaints: u64,
    /// Active rendering quality tier reported in [`PerfSummary`].
    pub quality_tier: QualityTier,
    drop_budget_us: u64,
}

impl TelemetryRing {
    /// Creates a ring retaining at least 16 frame samples with the given drop budget in microseconds.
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

    /// Updates the frame-drop threshold in microseconds (clamped to `1_000..=100_000`).
    #[inline]
    pub fn set_drop_budget_us(&mut self, budget_us: u64) {
        self.drop_budget_us = budget_us.clamp(1_000, 100_000);
    }

    /// Records one frame duration in microseconds, incrementing `dropped_frames` if over budget.
    pub fn record_frame_us(&mut self, duration_us: u64) {
        if duration_us > self.drop_budget_us {
            self.dropped_frames += 1;
        }
        if self.samples_us.len() == self.capacity {
            self.samples_us.pop_front();
        }
        self.samples_us.push_back(duration_us);
    }

    /// Computes percentile and throughput statistics across the currently buffered samples.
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
        let percentile = |p: usize| -> u64 {
            let idx = (n * p).div_ceil(100).saturating_sub(1).min(n - 1);
            sorted[idx]
        };
        let p50 = percentile(50);
        let p95 = percentile(95);
        let p99 = percentile(99);
        let max_us = *sorted.last().unwrap_or(&0);
        let avg_us = (sorted.iter().map(|&v| u128::from(v)).sum::<u128>() / (n as u128)) as f32;
        let fps = if avg_us > 0.0 {
            (1_000_000.0 / avg_us).min(1000.0)
        } else {
            1000.0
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

/// Structural bytes that end a home path token (punctuation and every ASCII control byte,
/// including OSC terminators `ESC`/`BEL` and line breaks).
#[inline]
fn is_home_path_stop(b: u8) -> bool {
    b < 0x20
        || b == 0x7f
        || matches!(
            b,
            b'"' | b'\'' | b',' | b'}' | b']' | b')' | b';' | b'<' | b'>'
        )
}

/// End of a home path starting at `start`: consumes the username and every trailing path
/// segment, preserving following `*=` fields and `*@*` emails for their own scrubbers.
fn home_path_end(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    while i < bytes.len() {
        let b = bytes[i];
        if is_home_path_stop(b) {
            break;
        }
        if b == b' ' {
            let mut j = i;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if j >= bytes.len() || is_home_path_stop(bytes[j]) {
                break;
            }
            let mut k = j;
            while k < bytes.len() && bytes[k] != b' ' && !is_home_path_stop(bytes[k]) {
                k += 1;
            }
            let tok = &bytes[j..k];
            if tok.contains(&b'=') || tok.contains(&b'@') {
                break;
            }
            i = j;
        } else {
            i += 1;
        }
    }
    i
}

/// Zero-allocation case-insensitive ASCII substring search (`needle_lower` must be lowercase ASCII).
#[inline]
fn find_ascii_ci(haystack: &[u8], needle_lower: &[u8]) -> Option<usize> {
    if needle_lower.is_empty() || haystack.len() < needle_lower.len() {
        return None;
    }
    let first = needle_lower[0];
    let first_upper = first.to_ascii_uppercase();
    let limit = haystack.len() - needle_lower.len();
    let mut i = 0usize;
    while i <= limit {
        let b = haystack[i];
        if (b == first || b == first_upper)
            && haystack[i..i + needle_lower.len()].eq_ignore_ascii_case(needle_lower)
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn redact_home_paths(s: &mut String) {
    let mut cursor = 0usize;
    loop {
        let tail = &s.as_bytes()[cursor..];
        let next_users = find_ascii_ci(tail, b"users").map(|i| (cursor + i, 5usize));
        let next_home = find_ascii_ci(tail, b"home").map(|i| (cursor + i, 4usize));
        let Some((kw_pos, kw_len)) = (match (next_users, next_home) {
            (Some(u), Some(h)) => Some(if u.0 <= h.0 { u } else { h }),
            (Some(u), None) => Some(u),
            (None, Some(h)) => Some(h),
            (None, None) => None,
        }) else {
            break;
        };

        let bytes = s.as_bytes();
        let mut after = kw_pos + kw_len;
        // The keyword may follow a separator (`/Users/u`) or stand alone at a word boundary
        // (`Users/u/x`, `home\u`); a keyword glued to an identifier (`ghome/`) is not a home dir.
        let boundary_ok = kw_pos == 0
            || matches!(bytes[kw_pos - 1], b'/' | b'\\')
            || !(bytes[kw_pos - 1].is_ascii_alphanumeric()
                || matches!(bytes[kw_pos - 1], b'_' | b'-' | b'.'));
        if !boundary_ok {
            cursor = after;
            continue;
        }
        if after >= bytes.len() || !matches!(bytes[after], b'/' | b'\\') {
            cursor = after;
            continue;
        }
        while after < bytes.len() && matches!(bytes[after], b'/' | b'\\') {
            after += 1;
        }
        if after >= bytes.len() || bytes[after].is_ascii_whitespace() {
            cursor = after;
            continue;
        }
        let end = if s[after..].starts_with("<USER>") {
            let marker_end = after + 6;
            if marker_end < bytes.len() && matches!(bytes[marker_end], b'/' | b'\\') {
                home_path_end(s.as_bytes(), marker_end)
            } else {
                cursor = marker_end;
                continue;
            }
        } else if is_home_path_stop(bytes[after]) {
            cursor = after;
            continue;
        } else {
            home_path_end(s.as_bytes(), after)
        };
        if end > after && &s[after..end] != "<USER>" {
            s.replace_range(after..end, "<USER>");
        }
        cursor = after + 6;
    }
}

/// Redacts `~user/...`, `~/...`, `~user\\...` and `~\\...` home paths down to `~<USER>`.
fn redact_tilde_users(s: &mut String) {
    let mut cursor = 0usize;
    while cursor < s.len() {
        let Some(rel) = s[cursor..].find('~') else {
            break;
        };
        let pos = cursor + rel;
        let bytes = s.as_bytes();
        let prev_ok = pos == 0
            || !(bytes[pos - 1].is_ascii_alphanumeric() || matches!(bytes[pos - 1], b'_' | b'.'));
        let start = pos + 1;
        if !prev_ok || start >= bytes.len() {
            cursor = start;
            continue;
        }
        if s[start..].starts_with("<USER>") {
            let marker_end = start + 6;
            if marker_end < bytes.len() && matches!(bytes[marker_end], b'/' | b'\\') {
                let end = home_path_end(bytes, marker_end);
                if end > marker_end {
                    s.replace_range(start..end, "<USER>");
                }
            }
            cursor = start + 6;
            continue;
        }
        let first_ok = !bytes[start].is_ascii_whitespace() && !is_home_path_stop(bytes[start]);
        let mut has_sep = false;
        if first_ok {
            let mut j = start;
            while j < bytes.len() && !is_home_path_stop(bytes[j]) {
                if matches!(bytes[j], b'/' | b'\\') {
                    has_sep = j == start || !bytes[j - 1].is_ascii_whitespace();
                    break;
                }
                j += 1;
            }
        }
        if !has_sep {
            cursor = start;
            continue;
        }
        let end = home_path_end(bytes, start);
        if end > start && &s[start..end] != "<USER>" {
            s.replace_range(start..end, "<USER>");
        }
        cursor = start + 6;
    }
}

/// Redacts the `user[:password]@` part of URLs (`scheme://user:pw@host/`).
fn redact_url_userinfo(s: &mut String) {
    let mut cursor = 0usize;
    while cursor < s.len() {
        let Some(rel) = s[cursor..].find("://") else {
            break;
        };
        let auth_start = cursor + rel + 3;
        let auth_end = s[auth_start..]
            .find([
                '/', '?', '#', '"', '\'', ' ', '\t', '\r', '\n', '<', '>', ',', ')',
            ])
            .map_or(s.len(), |i| auth_start + i);
        if let Some(at_rel) = s[auth_start..auth_end].rfind('@') {
            let at = auth_start + at_rel;
            if at > auth_start && &s[auth_start..at] != "<USER>" {
                s.replace_range(auth_start..at, "<USER>");
                cursor = auth_start + "<USER>".len();
                continue;
            }
        }
        cursor = auth_start;
    }
}

/// True for an alphanumeric run that looks like a bare secret: 32+ chars that are either all hex
/// (session ids, API keys) or random base62 mixing digits, upper and lower case letters.
fn looks_like_bare_token(run: &str) -> bool {
    if run.len() < 32 {
        return false;
    }
    if run.bytes().all(|b| b.is_ascii_hexdigit()) {
        return true;
    }
    run.bytes().any(|b| b.is_ascii_digit())
        && run.bytes().any(|b| b.is_ascii_uppercase())
        && run.bytes().any(|b| b.is_ascii_lowercase())
}

/// Redacts bare secrets (see [`looks_like_bare_token`]) that have no key in front of them.
fn redact_bare_hex_tokens(s: &mut String) {
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0usize;
    let mut changed = false;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphanumeric() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
                i += 1;
            }
            let run = &s[start..i];
            if looks_like_bare_token(run) {
                out.push_str("<REDACTED>");
                changed = true;
            } else {
                out.push_str(run);
            }
        } else {
            let ch = s[i..].chars().next().unwrap_or('\u{FFFD}');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    if changed {
        *s = out;
    }
}

/// Redacts HTTP credentials written as `Bearer <token>` / `Basic <token>` (for example a logged
/// `Authorization` header), whatever key precedes them.
fn redact_http_auth_schemes(s: &mut String) {
    const SCHEMES: [&[u8]; 2] = [b"bearer", b"basic"];
    const PLACEHOLDER: &str = "<REDACTED>";
    for scheme in SCHEMES {
        let mut cursor = 0usize;
        while cursor < s.len() {
            let Some(rel) = find_ascii_ci(&s.as_bytes()[cursor..], scheme) else {
                break;
            };
            let pos = cursor + rel;
            let bytes = s.as_bytes();
            let mut idx = pos + scheme.len();
            let prev_ident =
                pos > 0 && (bytes[pos - 1].is_ascii_alphanumeric() || bytes[pos - 1] == b'_');
            let mut ws = 0usize;
            while idx < bytes.len() && matches!(bytes[idx], b' ' | b'\t') {
                idx += 1;
                ws += 1;
            }
            let start = idx;
            while idx < bytes.len()
                && (bytes[idx].is_ascii_alphanumeric()
                    || matches!(bytes[idx], b'-' | b'.' | b'_' | b'~' | b'+' | b'/' | b'='))
            {
                idx += 1;
            }
            if prev_ident || ws == 0 || idx - start < 8 || &s[start..idx] == PLACEHOLDER {
                cursor = pos + scheme.len();
                continue;
            }
            s.replace_range(start..idx, PLACEHOLDER);
            cursor = start + PLACEHOLDER.len();
        }
    }
}

/// Redacts the string value of free-form `"label_text"` keys in JSON settings.
fn redact_label_text_values(s: &mut String) {
    const KEY: &[u8] = b"\"label_text\"";
    let mut cursor = 0usize;
    while cursor < s.len() {
        let Some(rel) = find_ascii_ci(&s.as_bytes()[cursor..], KEY) else {
            break;
        };
        let mut idx = cursor + rel + KEY.len();
        let bytes = s.as_bytes();
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if idx >= bytes.len() || bytes[idx] != b':' {
            cursor = idx.max(cursor + 1);
            continue;
        }
        idx += 1;
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if idx >= bytes.len() || bytes[idx] != b'"' {
            cursor = idx.max(cursor + 1);
            continue;
        }
        let mut end = idx + 1;
        let mut escaped = false;
        while end < bytes.len() {
            let b = bytes[end];
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                break;
            }
            end += 1;
        }
        let close = if end < bytes.len() {
            end + 1
        } else {
            bytes.len()
        };
        if &s[idx..close] != "\"<REDACTED>\"" {
            s.replace_range(idx..close, "\"<REDACTED>\"");
        }
        cursor = idx + "\"<REDACTED>\"".len();
    }
}

fn find_rust_debug_some_end(bytes: &[u8]) -> Option<usize> {
    let mut i = 0usize;
    let mut in_quotes = false;
    let mut escaped = false;
    let mut depth = 1usize;
    while i < bytes.len() {
        let b = bytes[i];
        if in_quotes {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_quotes = false;
            }
        } else if b == b'"' {
            in_quotes = true;
        } else if b == b'(' {
            depth += 1;
        } else if b == b')' {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn redact_auth_tokens(s: &mut String) {
    redact_key_tokens(s, b"auth_token", "auth_token");
    redact_key_tokens(s, b"authtoken", "authToken");
    redact_key_tokens(s, b"license_token", "license_token");
    redact_key_tokens(s, b"licensetoken", "licenseToken");
}

fn redact_key_tokens(s: &mut String, key_bytes: &[u8], key_str: &str) {
    let mut cursor = 0usize;
    while cursor < s.len() {
        let Some(rel) = find_ascii_ci(&s.as_bytes()[cursor..], key_bytes) else {
            break;
        };
        let tok_pos = cursor + rel;
        let after_tok = tok_pos + key_bytes.len();
        let bytes = s.as_bytes();

        let (key_start, mut idx, is_quoted_key, is_escaped_json) = if tok_pos >= 2
            && &bytes[tok_pos - 2..tok_pos] == br#"\""#
            && bytes[after_tok..].starts_with(br#"\""#)
        {
            (tok_pos - 2, after_tok + 2, true, true)
        } else if tok_pos >= 1
            && matches!(bytes[tok_pos - 1], b'"' | b'\'')
            && (tok_pos < 2 || bytes[tok_pos - 2] != b'\\')
            && bytes[after_tok..].starts_with(&[bytes[tok_pos - 1]])
        {
            (tok_pos - 1, after_tok + 1, true, false)
        } else {
            let prev_ident = tok_pos > 0
                && (bytes[tok_pos - 1].is_ascii_alphanumeric() || bytes[tok_pos - 1] == b'_');
            let next_ident = after_tok < bytes.len()
                && (bytes[after_tok].is_ascii_alphanumeric() || bytes[after_tok] == b'_');
            if prev_ident || next_ident {
                cursor = after_tok;
                continue;
            }
            (tok_pos, after_tok, false, false)
        };

        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if idx >= bytes.len() {
            cursor = idx;
            continue;
        }
        let sep = bytes[idx];
        if is_quoted_key && sep != b':' {
            cursor = idx;
            continue;
        }
        if !is_quoted_key && !matches!(sep, b':' | b'=') {
            cursor = idx;
            continue;
        }
        idx += 1;
        while idx < bytes.len() && bytes[idx].is_ascii_whitespace() {
            idx += 1;
        }
        if idx >= bytes.len() {
            cursor = idx;
            continue;
        }

        if is_escaped_json {
            if !bytes[idx..].starts_with(br#"\""#) {
                cursor = idx;
                continue;
            }
            let mut val_end = idx + 2;
            let mut closed_end: Option<usize> = None;
            while val_end < bytes.len() {
                if bytes[val_end] == b'\\' {
                    if val_end + 1 < bytes.len() && bytes[val_end + 1] == b'"' {
                        closed_end = Some(val_end + 1);
                        break;
                    }
                    if val_end + 3 < bytes.len()
                        && bytes[val_end + 1] == b'\\'
                        && bytes[val_end + 2] == b'\\'
                        && bytes[val_end + 3] == b'"'
                    {
                        val_end += 4;
                        continue;
                    }
                    if val_end + 1 < bytes.len() && bytes[val_end + 1] < 0x80 {
                        val_end += 2;
                    } else {
                        val_end += 1;
                    }
                    continue;
                }
                if bytes[val_end] == b'"' {
                    break;
                }
                val_end += 1;
            }
            let replace_end = closed_end.map(|e| e + 1).unwrap_or(val_end);
            let replacement = format!(r#"\"{key_str}\":\"<REDACTED>\""#);
            s.replace_range(key_start..replace_end, &replacement);
            cursor = key_start + replacement.len();
        } else if bytes[idx] == b'"' {
            let mut val_end = idx + 1;
            let mut escaped = false;
            while val_end < bytes.len() {
                let b = bytes[val_end];
                if escaped {
                    escaped = false;
                    val_end += 1;
                    continue;
                }
                if b == b'\\' {
                    escaped = true;
                    val_end += 1;
                    continue;
                }
                if b == b'"' {
                    break;
                }
                val_end += 1;
            }
            let replace_end = if val_end < bytes.len() {
                val_end + 1
            } else {
                bytes.len()
            };
            if is_quoted_key {
                let replacement = format!("\"{key_str}\":\"<REDACTED>\"");
                s.replace_range(key_start..replace_end, &replacement);
                cursor = key_start + replacement.len();
            } else {
                let replacement = "\"<REDACTED>\"";
                s.replace_range(idx..replace_end, replacement);
                cursor = idx + replacement.len();
            }
        } else if is_quoted_key && bytes[idx] != b'\'' {
            cursor = idx;
            continue;
        } else if bytes[idx] == b'\'' {
            let mut val_end = idx + 1;
            let mut escaped = false;
            while val_end < bytes.len() {
                let b = bytes[val_end];
                if escaped {
                    escaped = false;
                    val_end += 1;
                    continue;
                }
                if b == b'\\' {
                    escaped = true;
                    val_end += 1;
                    continue;
                }
                if b == b'\'' {
                    break;
                }
                val_end += 1;
            }
            let replace_end = if val_end < bytes.len() {
                val_end + 1
            } else {
                bytes.len()
            };
            let replacement = "'<REDACTED>'";
            s.replace_range(idx..replace_end, replacement);
            cursor = idx + replacement.len();
        } else if s[idx..].starts_with("Some(") {
            let inner_start = idx + 5;
            if let Some(close_rel) = find_rust_debug_some_end(&bytes[inner_start..]) {
                let replace_end = inner_start + close_rel + 1;
                let replacement = "Some(\"<REDACTED>\")";
                s.replace_range(idx..replace_end, replacement);
                cursor = idx + replacement.len();
            } else {
                cursor = inner_start;
            }
        } else {
            let val_end = s[idx..]
                .find(['"', '\'', ' ', '\t', ',', '}', ']', ')', ';', '\r', '\n'])
                .map(|i| idx + i)
                .unwrap_or(s.len());
            let val = &s[idx..val_end];
            if val.is_empty() || val.eq_ignore_ascii_case("null") || val == "None" {
                cursor = if val_end > idx {
                    val_end
                } else {
                    s[idx..]
                        .chars()
                        .next()
                        .map_or(s.len(), |c| idx + c.len_utf8())
                };
                continue;
            }
            let replacement = "<REDACTED>";
            s.replace_range(idx..val_end, replacement);
            cursor = idx + replacement.len();
        }
    }
}

fn is_email_local_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '.' | '_' | '%' | '+' | '-')
}

fn is_email_domain_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-')
}

fn is_valid_email_parts(local: &str, domain: &str) -> bool {
    if local.is_empty()
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local.chars().any(char::is_alphanumeric)
    {
        return false;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() == 1 {
        // TLD-less hosts (`user@localhost`, `user@intranet`) still identify a person.
        let lbl = labels[0];
        return lbl.len() >= 2
            && !lbl.starts_with('-')
            && !lbl.ends_with('-')
            && lbl.bytes().any(|b| b.is_ascii_alphabetic());
    }
    if labels.len() < 2 {
        return false;
    }
    if labels
        .iter()
        .any(|lbl| lbl.is_empty() || lbl.starts_with('-') || lbl.ends_with('-'))
    {
        return false;
    }
    let tld = labels.last().copied().unwrap_or("");
    if tld.len() > 4 && tld[..4].eq_ignore_ascii_case("xn--") {
        tld[4..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            && tld[4..].bytes().any(|b| b.is_ascii_alphanumeric())
    } else {
        tld.len() >= 2 && tld.bytes().all(|b| b.is_ascii_alphabetic())
    }
}

fn redact_emails(s: &mut String) {
    let mut cursor = 0usize;
    while cursor < s.len() {
        let Some(rel_at) = s[cursor..].find('@') else {
            break;
        };
        let at = cursor + rel_at;

        let mut local_start = at;
        for (idx, ch) in s[..at].char_indices().rev() {
            if is_email_local_char(ch) {
                local_start = idx;
            } else {
                break;
            }
        }
        while local_start < at && s[local_start..].starts_with('.') {
            local_start += 1;
        }

        let mut domain_end = at + 1;
        for (idx, ch) in s[at + 1..].char_indices() {
            if is_email_domain_char(ch) {
                domain_end = at + 1 + idx + ch.len_utf8();
            } else {
                break;
            }
        }
        while domain_end > at + 1 && s[..domain_end].ends_with('.') {
            domain_end -= 1;
        }

        let local = &s[local_start..at];
        let domain = &s[at + 1..domain_end];
        if is_valid_email_parts(local, domain) {
            s.replace_range(local_start..domain_end, "<EMAIL>");
            cursor = local_start + "<EMAIL>".len();
        } else {
            cursor = at + 1;
        }
    }
}

fn redact_license_tokens(s: &mut String) {
    let mut tok_cursor = 0usize;
    while tok_cursor < s.len() {
        let Some(rel) = find_ascii_ci(&s.as_bytes()[tok_cursor..], b"capink") else {
            break;
        };
        let pos = tok_cursor + rel;
        let bytes = s.as_bytes();
        if pos > 0 && bytes[pos - 1].is_ascii_alphanumeric() {
            tok_cursor = pos + 6;
            continue;
        }
        let mut idx = pos + 6;
        let digit_start = idx;
        while idx < bytes.len() && bytes[idx].is_ascii_digit() {
            idx += 1;
        }
        if idx == digit_start || idx >= bytes.len() || bytes[idx] != b'.' {
            tok_cursor = idx;
            continue;
        }
        let end = s[pos..]
            .find(['"', '\'', ' ', '\t', ',', '}', ']', ')', ';', '\r', '\n'])
            .map(|i| pos + i)
            .unwrap_or(s.len());
        let replacement = format!("{}.<REDACTED>", &s[pos..idx]);
        s.replace_range(pos..end, &replacement);
        tok_cursor = pos + replacement.len();
    }
}

/// Scrubs user paths, `auth_token` secrets, `CAPINK*.*` license tokens, and email addresses.
pub fn scrub_sensitive(input: &str) -> String {
    let mut s = input.to_owned();
    // Redact Windows/Unix/UNC user home paths across arbitrary slash/backslash runs
    redact_home_paths(&mut s);
    redact_tilde_users(&mut s);
    // Redact URL userinfo before emails so `user:pw@host` is not half-matched as an address
    redact_url_userinfo(&mut s);
    // Redact JSON (including multiline), JSON-escaped, Rust Debug, camelCase, and env secrets
    redact_auth_tokens(&mut s);
    redact_http_auth_schemes(&mut s);
    redact_label_text_values(&mut s);
    redact_bare_hex_tokens(&mut s);
    // Redact email addresses
    redact_emails(&mut s);
    // Redact CAPINK<digits>.* license tokens (case-insensitive)
    redact_license_tokens(&mut s);
    let mut out = String::with_capacity(s.len() + 1);
    for line in s.lines() {
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[cfg(unix)]
const UNIX_O_NOFOLLOW: i32 = {
    #[cfg(all(
        any(target_os = "linux", target_os = "android"),
        any(target_arch = "x86", target_arch = "x86_64", target_arch = "riscv64")
    ))]
    {
        0x0002_0000
    }
    #[cfg(all(
        any(target_os = "linux", target_os = "android"),
        any(target_arch = "aarch64", target_arch = "arm")
    ))]
    {
        // Linux ARM/AArch64 UAPI `asm/fcntl.h`: `O_NOFOLLOW == 0o100000` (`0x0000_8000`).
        0x0000_8000
    }
    #[cfg(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        0x0100
    }
    #[cfg(not(any(
        all(
            any(target_os = "linux", target_os = "android"),
            any(
                target_arch = "x86",
                target_arch = "x86_64",
                target_arch = "riscv64",
                target_arch = "aarch64",
                target_arch = "arm"
            )
        ),
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    )))]
    {
        0
    }
};

fn create_private_dir_all(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true).mode(0o700);
        builder.create(dir)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(dir)
    }
}

fn open_private_file(path: &Path, append: bool, truncate: bool) -> std::io::Result<fs::File> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        create_private_dir_all(parent)?;
    }
    if let Ok(meta) = fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "refusing to open symlink as private file",
            ));
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt as _;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "refusing to open reparse point as private file",
                ));
            }
        }
    }

    let mut opts = OpenOptions::new();
    opts.create(true).write(true);
    if append {
        opts.append(true);
    }
    if truncate {
        opts.truncate(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
        opts.mode(0o600).custom_flags(UNIX_O_NOFOLLOW);
        let file = opts.open(path)?;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        Ok(file)
    }
    #[cfg(not(unix))]
    {
        opts.open(path)
    }
}

/// Parses the `VmRSS:` line (in kB) from Linux `/proc/<pid>/status` text.
pub fn parse_proc_status_rss_kb(status_text: &str) -> Option<u64> {
    for line in status_text.lines() {
        let Some(rest) = line.trim_start().strip_prefix("VmRSS:") else {
            continue;
        };
        let mut parts = rest.split_whitespace();
        let num_str = parts.next()?;
        let val = num_str.parse::<u64>().ok()?;
        if let Some(unit) = parts.next()
            && !unit.eq_ignore_ascii_case("kb")
        {
            return None;
        }
        return Some(val);
    }
    None
}

/// Environment variable selecting the maximum verbosity written by [`RollingLogger::new`].
pub const LOG_LEVEL_ENV: &str = "CAPINK_LOG_LEVEL";

/// Default maximum verbosity when [`LOG_LEVEL_ENV`] is unset or not a recognized level.
pub const DEFAULT_LOG_LEVEL: LogLevel = LogLevel::Info;

/// Severity levels accepted by [`RollingLogger::append_line`].
///
/// Ordered from most severe (`Error`) to most verbose (`Trace`); ordering defines verbosity
/// filtering (`Error <= Warn <= Info <= Debug <= Trace`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LogLevel {
    /// Critical failures that prevent an operation from completing.
    Error,
    /// Recoverable issues or unexpected conditions worth investigating.
    Warn,
    /// High-level lifecycle and state-transition messages.
    Info,
    /// Diagnostic details useful when troubleshooting.
    Debug,
    /// Fine-grained tracing output.
    Trace,
}

impl LogLevel {
    /// Canonical uppercase label written to rolling log lines.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
            Self::Trace => "TRACE",
        }
    }

    /// Parses a level case-insensitively, ignoring surrounding whitespace.
    ///
    /// Only the canonical names `error`, `warn`, `info`, `debug` and `trace` are accepted;
    /// anything else returns `None` so malformed values are never written verbatim.
    pub fn parse(value: &str) -> Option<Self> {
        let value = value.trim();
        if value.eq_ignore_ascii_case("error") {
            Some(Self::Error)
        } else if value.eq_ignore_ascii_case("warn") {
            Some(Self::Warn)
        } else if value.eq_ignore_ascii_case("info") {
            Some(Self::Info)
        } else if value.eq_ignore_ascii_case("debug") {
            Some(Self::Debug)
        } else if value.eq_ignore_ascii_case("trace") {
            Some(Self::Trace)
        } else {
            None
        }
    }

    /// Resolves [`LOG_LEVEL_ENV`] case-insensitively.
    ///
    /// An unset, non-Unicode or unrecognized value falls back to [`DEFAULT_LOG_LEVEL`] (`INFO`).
    pub fn from_env() -> Self {
        let raw = std::env::var(LOG_LEVEL_ENV).ok();
        Self::from_env_value(raw.as_deref())
    }

    fn from_env_value(raw: Option<&str>) -> Self {
        raw.and_then(Self::parse).unwrap_or(DEFAULT_LOG_LEVEL)
    }

    /// Returns `true` when a record at `level` is emitted under `self` as maximum verbosity.
    #[must_use]
    pub const fn permits(self, level: Self) -> bool {
        level as u8 <= self as u8
    }
}

impl std::fmt::Display for LogLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for LogLevel {
    type Err = DiagError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s).ok_or_else(|| DiagError::InvalidLogLevel(s.to_owned()))
    }
}

impl TryFrom<&str> for LogLevel {
    type Error = DiagError;

    fn try_from(value: &str) -> Result<Self, DiagError> {
        value.parse()
    }
}

/// Daily rolling logger keeping at most 7 `capink-*.log` files and 20 MB total.
///
/// Lines are written with canonical uppercase levels from [`LogLevel`] and filtered against the
/// logger's maximum verbosity (`CAPINK_LOG_LEVEL` for [`RollingLogger::new`], default `INFO`).
pub struct RollingLogger {
    dir: PathBuf,
    max_files: usize,
    max_total_bytes: u64,
    max_level: LogLevel,
    lock: Mutex<()>,
}

impl RollingLogger {
    /// Creates a logger honoring [`LOG_LEVEL_ENV`] (`CAPINK_LOG_LEVEL`, case-insensitive).
    ///
    /// Defaults to `INFO`; invalid or non-Unicode values fall back to `INFO`.
    pub fn new(dir: PathBuf) -> Result<Self, DiagError> {
        Self::with_max_level(dir, LogLevel::from_env())
    }

    /// Creates a logger emitting records at `max_level` and above (`Error` is most severe).
    pub fn with_max_level(dir: PathBuf, max_level: LogLevel) -> Result<Self, DiagError> {
        create_private_dir_all(&dir)?;
        Ok(Self {
            dir,
            max_files: 7,
            max_total_bytes: 20 * 1024 * 1024,
            max_level,
            lock: Mutex::new(()),
        })
    }

    /// Appends one scrubbed line when `level` passes the configured verbosity filter.
    ///
    /// Filtered records are dropped silently and return `Ok(())` without creating or touching
    /// the active log file.
    pub fn append_line(&self, level: LogLevel, message: &str) -> Result<(), DiagError> {
        if !self.max_level.permits(level) {
            return Ok(());
        }
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let (y, m, d, hh, mm, ss) = unix_secs_to_utc_parts(secs);
        let active_name = format!("capink-{y:04}-{m:02}-{d:02}.log");
        let file_path = self.dir.join(&active_name);

        let scrubbed = scrub_sensitive(message);
        let clean_msg: String = scrubbed
            .trim_end_matches(['\r', '\n'])
            .chars()
            .map(|c| if matches!(c, '\r' | '\n') { ' ' } else { c })
            .collect();

        {
            let mut f = open_private_file(&file_path, true, false)?;
            writeln!(
                f,
                "{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z [{}] {clean_msg}",
                level.as_str()
            )?;
        }

        self.cap_active_file(&file_path)?;
        self.prune_old_files(&active_name)?;
        Ok(())
    }

    fn cap_active_file(&self, file_path: &Path) -> Result<(), DiagError> {
        let meta = fs::symlink_metadata(file_path)?;
        if meta.file_type().is_symlink() {
            return Err(DiagError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "refusing symlinked active log file",
            )));
        }
        let len = meta.len();
        if len <= self.max_total_bytes {
            return Ok(());
        }
        let bytes = fs::read(file_path)?;
        if (bytes.len() as u64) <= self.max_total_bytes {
            return Ok(());
        }
        let budget = usize::try_from(self.max_total_bytes).unwrap_or(usize::MAX);
        let slice = if budget == 0 {
            &[][..]
        } else {
            let min_start = bytes.len() - budget;
            let start = if min_start > 0 && bytes[min_start - 1] == b'\n' {
                min_start
            } else if let Some(rel_nl) = bytes[min_start..bytes.len().saturating_sub(1)]
                .iter()
                .position(|&b| b == b'\n')
            {
                min_start + rel_nl + 1
            } else {
                let mut start = min_start;
                while start < bytes.len() && (bytes[start] & 0xC0) == 0x80 {
                    start += 1;
                }
                start
            };
            &bytes[start..]
        };
        let mut f = open_private_file(file_path, false, true)?;
        f.write_all(slice)?;
        Ok(())
    }

    fn prune_old_files(&self, active_file_name: &str) -> Result<(), DiagError> {
        let mut entries: Vec<(PathBuf, String, u64, SystemTime)> = Vec::new();
        let mut active_bytes = 0u64;
        let mut active_exists = false;

        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let path = entry.path();
            let Some(name_str) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let name = name_str.to_owned();
            if !(name.starts_with("capink-") && name.ends_with(".log")) {
                continue;
            }
            let meta = fs::symlink_metadata(&path)?;
            if meta.file_type().is_symlink() || !meta.is_file() {
                continue;
            }
            if name == active_file_name {
                active_bytes = meta.len();
                active_exists = true;
                continue;
            }
            let modified = meta.modified().unwrap_or(UNIX_EPOCH);
            entries.push((path, name, meta.len(), modified));
        }

        entries.sort_by(|a, b| a.3.cmp(&b.3).then_with(|| a.1.cmp(&b.1)));

        let active_count = usize::from(active_exists);
        let mut total_bytes: u64 =
            active_bytes.saturating_add(entries.iter().map(|(_, _, len, _)| *len).sum::<u64>());

        while !entries.is_empty()
            && (entries.len() + active_count > self.max_files || total_bytes > self.max_total_bytes)
        {
            let (oldest, _, len, _) = entries.remove(0);
            let _ = fs::remove_file(oldest);
            total_bytes = total_bytes.saturating_sub(len);
        }
        Ok(())
    }
}

/// Host environment metadata included as `system.json` inside `diag.zip`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiagSystemInfo {
    /// Application semantic version string.
    pub app_version: String,
    /// Operating system identifier.
    pub os: String,
    /// CPU architecture identifier.
    pub arch: String,
    /// Number of detected display monitors.
    pub monitors_count: usize,
    /// Active graphics/rendering backend name.
    pub backend: String,
}

/// Builds a standard PKZIP archive containing `system.json`, `perf.json`, `settings.json`, and `logs.txt`.
pub fn build_diag_zip_bytes(
    system: &DiagSystemInfo,
    perf: &PerfSummary,
    settings_json: &str,
    logs_raw: &str,
) -> Result<Vec<u8>, DiagError> {
    if settings_json.len().saturating_add(logs_raw.len()) > MAX_DIAG_INPUT_BYTES {
        return Err(DiagError::ArchiveTooLarge);
    }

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

/// Builds a scrubbed `diag.zip` archive and writes it atomically to `output_path`.
pub fn export_diag_zip(
    output_path: &Path,
    system: &DiagSystemInfo,
    perf: &PerfSummary,
    settings_json: &str,
    logs_raw: &str,
) -> Result<(), DiagError> {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let bytes = build_diag_zip_bytes(system, perf, settings_json, logs_raw)?;
    if let Some(parent) = output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        create_private_dir_all(parent)?;
    }
    // Check destination symlink/reparse before writing sibling temp file
    if let Ok(meta) = fs::symlink_metadata(output_path) {
        if meta.file_type().is_symlink() {
            return Err(DiagError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "refusing to overwrite symlink diag zip path",
            )));
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt as _;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                return Err(DiagError::Io(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "refusing to overwrite reparse-point diag zip path",
                )));
            }
        }
    }

    let pid = std::process::id();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let mut tmp_os = output_path.as_os_str().to_os_string();
    tmp_os.push(format!(".{pid}.{seq}.tmp"));
    let tmp_path = PathBuf::from(tmp_os);

    let write_res = (|| -> std::io::Result<()> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            opts.mode(0o600).custom_flags(UNIX_O_NOFOLLOW);
        }
        let mut f = opts.open(&tmp_path)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            f.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    if let Err(err) = fs::rename(&tmp_path, output_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    capink_core::config::sync_parent_dir(output_path);
    Ok(())
}

fn unix_secs_to_dos_datetime(secs: u64) -> (u16, u16) {
    let (year, month, day, hh, mm, ss) = unix_secs_to_utc_parts(secs);
    let clamped_year = year.clamp(1980, 2107) as u32;
    let dos_date = (((clamped_year - 1980) << 9) | (month << 5) | day) as u16;
    let dos_time = ((hh << 11) | (mm << 5) | (ss >> 1)) as u16;
    (dos_time, dos_date)
}

struct CentralEntry {
    name: Vec<u8>,
    crc32: u32,
    comp_size: u32,
    uncomp_size: u32,
    local_offset: u32,
}

fn write_zip_entries(entries: &[(&str, &[u8])]) -> Result<Vec<u8>, DiagError> {
    let entry_count = u16::try_from(entries.len()).map_err(|_| DiagError::ArchiveTooLarge)?;
    let mut total_raw_bytes = 0usize;
    for &(_, data) in entries {
        total_raw_bytes = total_raw_bytes
            .checked_add(data.len())
            .ok_or(DiagError::ArchiveTooLarge)?;
        if total_raw_bytes > MAX_DIAG_INPUT_BYTES {
            return Err(DiagError::ArchiveTooLarge);
        }
    }

    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(315_532_800);
    let (dos_time, dos_date) = unix_secs_to_dos_datetime(now_secs);

    let mut out = Vec::with_capacity(4096);
    let mut central = Vec::with_capacity(entries.len());

    for &(name, data) in entries {
        let mut hasher = Crc32Hasher::new();
        hasher.update(data);
        let crc = hasher.finalize();

        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data)?;
        let compressed = encoder.finish()?;

        let local_offset = u32::try_from(out.len()).map_err(|_| DiagError::ArchiveTooLarge)?;
        let name_bytes = name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).map_err(|_| DiagError::ArchiveTooLarge)?;
        let comp_size = u32::try_from(compressed.len()).map_err(|_| DiagError::ArchiveTooLarge)?;
        let uncomp_size = u32::try_from(data.len()).map_err(|_| DiagError::ArchiveTooLarge)?;

        // Local file header (PK\x03\x04)
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&ZIP_UTF8_FLAG.to_le_bytes()); // UTF-8 filename flag
        out.extend_from_slice(&8u16.to_le_bytes()); // deflate
        out.extend_from_slice(&dos_time.to_le_bytes()); // mod time
        out.extend_from_slice(&dos_date.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&comp_size.to_le_bytes());
        out.extend_from_slice(&uncomp_size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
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

    let cd_offset = u32::try_from(out.len()).map_err(|_| DiagError::ArchiveTooLarge)?;
    for entry in &central {
        let name_len = u16::try_from(entry.name.len()).map_err(|_| DiagError::ArchiveTooLarge)?;
        // Central directory header (PK\x01\x02)
        out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&ZIP_UTF8_FLAG.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes()); // deflate
        out.extend_from_slice(&dos_time.to_le_bytes());
        out.extend_from_slice(&dos_date.to_le_bytes());
        out.extend_from_slice(&entry.crc32.to_le_bytes());
        out.extend_from_slice(&entry.comp_size.to_le_bytes());
        out.extend_from_slice(&entry.uncomp_size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&entry.local_offset.to_le_bytes());
        out.extend_from_slice(&entry.name);
    }

    let cd_end = u32::try_from(out.len()).map_err(|_| DiagError::ArchiveTooLarge)?;
    let cd_size = cd_end
        .checked_sub(cd_offset)
        .ok_or(DiagError::ArchiveTooLarge)?;
    // End of central directory (PK\x05\x06)
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
    out.extend_from_slice(&entry_count.to_le_bytes());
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
    use flate2::read::DeflateDecoder;
    use std::collections::BTreeMap;
    use std::io::Read as _;

    fn parse_and_inflate_zip(zip: &[u8]) -> BTreeMap<String, String> {
        let mut cursor = 0usize;
        let mut files = BTreeMap::new();

        while cursor + 4 <= zip.len() && &zip[cursor..cursor + 4] == b"PK\x03\x04" {
            let flags = u16::from_le_bytes(zip[cursor + 6..cursor + 8].try_into().unwrap());
            assert_eq!(flags, ZIP_UTF8_FLAG);
            let method = u16::from_le_bytes(zip[cursor + 8..cursor + 10].try_into().unwrap());
            assert_eq!(method, 8);
            let crc = u32::from_le_bytes(zip[cursor + 14..cursor + 18].try_into().unwrap());
            let comp_size =
                u32::from_le_bytes(zip[cursor + 18..cursor + 22].try_into().unwrap()) as usize;
            let uncomp_size =
                u32::from_le_bytes(zip[cursor + 22..cursor + 26].try_into().unwrap()) as usize;
            let name_len =
                u16::from_le_bytes(zip[cursor + 26..cursor + 28].try_into().unwrap()) as usize;
            let extra_len =
                u16::from_le_bytes(zip[cursor + 28..cursor + 30].try_into().unwrap()) as usize;

            let name_start = cursor + 30;
            let name_end = name_start + name_len;
            let name = std::str::from_utf8(&zip[name_start..name_end])
                .unwrap()
                .to_owned();
            let data_start = name_end + extra_len;
            let data_end = data_start + comp_size;

            let mut decoder = DeflateDecoder::new(&zip[data_start..data_end]);
            let mut inflated = Vec::new();
            decoder.read_to_end(&mut inflated).unwrap();
            assert_eq!(inflated.len(), uncomp_size);

            let mut hasher = Crc32Hasher::new();
            hasher.update(&inflated);
            assert_eq!(hasher.finalize(), crc);

            files.insert(name, String::from_utf8(inflated).unwrap());
            cursor = data_end;
        }

        // Verify central directory + EOCD follow immediately
        assert!(zip[cursor..].starts_with(b"PK\x01\x02"));
        assert!(zip.windows(4).any(|w| w == b"PK\x05\x06"));
        files
    }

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
            app_version: "0.2.1".to_owned(),
            os: "windows".to_owned(),
            arch: "x86_64".to_owned(),
            monitors_count: 1,
            backend: "Direct2D+DirectComposition".to_owned(),
        };
        let zip = build_diag_zip_bytes(
            &sys,
            &summary,
            r#"{"token":"CAPINK1.secret.sig","home":"C:\\Users\\jorge\\AppData","email":"jorge.perez@capdesis.com"}"#,
            "opened C:\\Users\\jorge\\file.capink for teacher@school.edu.mx",
        )
        .unwrap();

        assert!(zip.starts_with(b"PK\x03\x04"));
        let entries = parse_and_inflate_zip(&zip);
        assert_eq!(entries.len(), 4);
        assert!(entries.contains_key("system.json"));
        assert!(entries.contains_key("perf.json"));

        let settings = &entries["settings.json"];
        assert!(!settings.contains("jorge"));
        assert!(!settings.contains("secret.sig"));
        assert!(!settings.contains("capdesis.com"));
        assert!(settings.contains(r#"C:\\Users\\<USER>"#));
        assert!(settings.contains("<EMAIL>"));
        assert!(settings.contains("CAPINK1.<REDACTED>"));

        let logs = &entries["logs.txt"];
        assert!(!logs.contains("jorge"));
        assert!(!logs.contains("school.edu.mx"));
        assert!(logs.contains(r"C:\Users\<USER>"));
        assert!(logs.contains("<EMAIL>"));
    }

    #[test]
    fn scrub_sensitive_handles_paths_emails_tokens_and_delimiters() {
        let raw = concat!(
            r"win1=C:\Users\jorge\docs ",
            r#"win2="C:\\Users\\jorge\\AppData" "#,
            "win3=c:/users/jorge/Desktop; ",
            "nix=/home/jorge/work) ",
            "mac=/Users/jorge/Library] ",
            "mail=alice+1@sub.example.org, ",
            "tok=CAPINK1.abc.def}"
        );
        let scrubbed = scrub_sensitive(raw);
        assert!(!scrubbed.contains("jorge"));
        assert!(!scrubbed.contains("alice+1"));
        assert!(!scrubbed.contains("example.org"));
        assert!(!scrubbed.contains("abc.def"));
        assert!(scrubbed.contains(r"win1=C:\Users\<USER> "));
        assert!(scrubbed.contains(r#"win2="C:\\Users\\<USER>" "#));
        assert!(scrubbed.contains("win3=c:/users/<USER>; "));
        assert!(scrubbed.contains("nix=/home/<USER>) "));
        assert!(scrubbed.contains("mac=/Users/<USER>] "));
        assert!(scrubbed.contains("mail=<EMAIL>, "));
        assert!(scrubbed.contains("tok=CAPINK1.<REDACTED>}"));
    }

    #[test]
    fn build_diag_zip_rejects_inputs_above_16mb() {
        let ring = TelemetryRing::new(16, 16_000);
        let sys = DiagSystemInfo {
            app_version: "0.2.1".to_owned(),
            os: "windows".to_owned(),
            arch: "x86_64".to_owned(),
            monitors_count: 1,
            backend: "Software".to_owned(),
        };
        let huge = "a".repeat(MAX_DIAG_INPUT_BYTES + 1);
        let err = build_diag_zip_bytes(&sys, &ring.summary(), "{}", &huge).unwrap_err();
        assert!(matches!(err, DiagError::ArchiveTooLarge));
    }

    struct TempDirGuard(PathBuf);

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn make_temp_dir(prefix: &str) -> TempDirGuard {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let leaf = format!("{prefix}_{}_{unique}", std::process::id());
        let mut candidates = vec![std::env::temp_dir()];
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd);
        }
        if let Some(exe_dir) = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
        {
            candidates.push(exe_dir);
        }
        for base in candidates {
            let dir = base.join(&leaf);
            let _ = fs::remove_dir_all(&dir);
            if fs::create_dir_all(&dir).is_ok() {
                return TempDirGuard(dir);
            }
        }
        panic!("failed to create temp dir for {leaf}");
    }

    #[test]
    fn rolling_logger_sanitizes_newlines_and_prunes_only_capink_logs() {
        let dir_guard = make_temp_dir("capink_diag_test");
        let dir = &dir_guard.0;

        // Create an unrelated log file and 8 old capink-*.log files
        let unrelated = dir.join("other.log");
        fs::write(&unrelated, "keep me\n").unwrap();
        for i in 1..=8 {
            let p = dir.join(format!("capink-2020-01-{i:02}.log"));
            fs::write(p, format!("old {i}\n")).unwrap();
        }

        let logger = RollingLogger::new(dir.clone()).unwrap();
        logger
            .append_line(
                LogLevel::Info,
                "hello C:\\Users\\jorge\\doc\r\n2026-01-01T00:00:00Z [FAKE] forged user@example.com",
            )
            .unwrap();

        // Unrelated log file must remain untouched
        assert!(unrelated.exists());

        // Active log file must exist and contain exactly 1 sanitized line
        let mut capink_logs: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("capink-") && n.ends_with(".log"))
            })
            .collect();
        capink_logs.sort();
        assert_eq!(capink_logs.len(), 7);
        assert!(!dir.join("capink-2020-01-01.log").exists());
        assert!(!dir.join("capink-2020-01-02.log").exists());

        let active = capink_logs.last().unwrap();
        let contents = fs::read_to_string(active).unwrap();
        let lines: Vec<&str> = contents.lines().collect();
        assert_eq!(lines.len(), 1);
        assert!(!lines[0].contains("jorge"));
        assert!(!lines[0].contains("user@example.com"));
        assert!(lines[0].contains("[INFO]"));
        assert!(lines[0].contains("<USER>"));
        assert!(lines[0].contains("<EMAIL>"));
    }

    #[test]
    fn log_level_parse_renders_canonical_and_rejects_invalid() {
        let cases = [
            (LogLevel::Error, "ERROR"),
            (LogLevel::Warn, "WARN"),
            (LogLevel::Info, "INFO"),
            (LogLevel::Debug, "DEBUG"),
            (LogLevel::Trace, "TRACE"),
        ];
        for (level, label) in cases {
            assert_eq!(level.as_str(), label);
            assert_eq!(level.to_string(), label);
            assert_eq!(LogLevel::parse(label), Some(level));
            assert_eq!(LogLevel::parse(&label.to_ascii_lowercase()), Some(level));
            assert_eq!(format!("  {label} \n").parse::<LogLevel>().unwrap(), level);
        }
        assert_eq!(LogLevel::parse("wArN"), Some(LogLevel::Warn));

        // Malformed values (including newline injection) are rejected instead of being
        // written verbatim; FromStr/TryFrom surface a typed error.
        for invalid in [
            "",
            "   ",
            "verbose",
            "INFO\nFAKE",
            "WARN\r\nINJ",
            "warning",
            "TRACE!",
        ] {
            assert_eq!(LogLevel::parse(invalid), None, "must reject {invalid:?}");
            let err = invalid.parse::<LogLevel>().unwrap_err();
            assert!(matches!(err, DiagError::InvalidLogLevel(_)));
            let err = LogLevel::try_from(invalid).unwrap_err();
            assert!(matches!(err, DiagError::InvalidLogLevel(_)));
        }

        // Ordering and filtering: Error <= Warn <= Info <= Debug <= Trace.
        assert!(LogLevel::Error < LogLevel::Warn);
        assert!(LogLevel::Warn < LogLevel::Info);
        assert!(LogLevel::Info < LogLevel::Debug);
        assert!(LogLevel::Debug < LogLevel::Trace);
        assert!(LogLevel::Info.permits(LogLevel::Error));
        assert!(LogLevel::Info.permits(LogLevel::Info));
        assert!(!LogLevel::Info.permits(LogLevel::Debug));
        assert!(LogLevel::Trace.permits(LogLevel::Trace));
        assert!(LogLevel::Error.permits(LogLevel::Error));
        assert!(!LogLevel::Error.permits(LogLevel::Warn));

        // Env resolution: case-insensitive; unset/invalid values fall back to default INFO.
        assert_eq!(DEFAULT_LOG_LEVEL, LogLevel::Info);
        assert_eq!(LogLevel::from_env_value(None), LogLevel::Info);
        assert_eq!(LogLevel::from_env_value(Some("")), LogLevel::Info);
        assert_eq!(
            LogLevel::from_env_value(Some("not-a-level")),
            LogLevel::Info
        );
        assert_eq!(LogLevel::from_env_value(Some("INFO\nFAKE")), LogLevel::Info);
        assert_eq!(LogLevel::from_env_value(Some("warn")), LogLevel::Warn);
        assert_eq!(LogLevel::from_env_value(Some(" DeBuG ")), LogLevel::Debug);
        assert_eq!(LogLevel::from_env_value(Some("TRACE")), LogLevel::Trace);
        assert_eq!(LogLevel::from_env_value(Some("error")), LogLevel::Error);
    }

    #[test]
    fn rolling_logger_filters_by_max_level_and_drops_without_writing() {
        let dir_guard = make_temp_dir("capink_diag_filter");
        let logger = RollingLogger::with_max_level(dir_guard.0.clone(), LogLevel::Warn).unwrap();
        for (level, message) in [
            (LogLevel::Error, "err-line"),
            (LogLevel::Warn, "warn-line"),
            (LogLevel::Info, "info-line"),
            (LogLevel::Debug, "debug-line"),
            (LogLevel::Trace, "trace-line"),
        ] {
            logger.append_line(level, message).unwrap();
        }
        let logs: Vec<PathBuf> = fs::read_dir(&dir_guard.0)
            .unwrap()
            .filter_map(|e| e.ok().map(|x| x.path()))
            .collect();
        assert_eq!(logs.len(), 1);
        let content = fs::read_to_string(&logs[0]).unwrap();
        let lines: Vec<&str> = content.lines().collect();
        assert_eq!(lines.len(), 2, "unexpected log content: {content:?}");
        assert!(lines[0].contains("[ERROR] err-line"));
        assert!(lines[1].contains("[WARN] warn-line"));
        assert!(!content.contains("info-line"));
        assert!(!content.contains("debug-line"));
        assert!(!content.contains("trace-line"));

        // Dropping every record must not create or touch the active log file.
        let dropped_guard = make_temp_dir("capink_diag_filter_drop");
        let error_only =
            RollingLogger::with_max_level(dropped_guard.0.clone(), LogLevel::Error).unwrap();
        error_only.append_line(LogLevel::Info, "dropped").unwrap();
        error_only
            .append_line(LogLevel::Trace, "dropped-too")
            .unwrap();
        assert_eq!(fs::read_dir(&dropped_guard.0).unwrap().count(), 0);
    }

    #[test]
    fn telemetry_ring_empty_eviction_unsorted_drops_and_fps() {
        let mut ring = TelemetryRing::new(4, 10_000);
        let empty = ring.summary();
        assert_eq!(empty.sample_count, 0);
        assert_eq!(empty.estimated_fps, 0.0);
        assert_eq!(empty.dropped_frames, 0);

        let mut zero_ring = TelemetryRing::new(16, 10_000);
        zero_ring.record_frame_us(0);
        assert_eq!(zero_ring.summary().estimated_fps, 1000.0);

        // Exact drop budget boundary: 10_000 -> 0 drops, 10_001 -> 1 drop
        ring.record_frame_us(10_000);
        assert_eq!(ring.summary().dropped_frames, 0);
        ring.record_frame_us(10_001);
        assert_eq!(ring.summary().dropped_frames, 1);

        // Push 14 more high values to fill capacity (clamped to 16), then 16 unsorted values to evict all oldest 16
        for _ in 0..14 {
            ring.record_frame_us(9_999);
        }
        let unsorted = [
            1600, 100, 1500, 200, 1400, 300, 1300, 400, 1200, 500, 1100, 600, 1000, 700, 900, 800,
        ];
        for us in unsorted {
            ring.record_frame_us(us);
        }

        let summary = ring.summary();
        assert_eq!(summary.sample_count, 16);
        assert_eq!(summary.dropped_frames, 1);
        assert_eq!(summary.p50_us, 800);
        assert_eq!(summary.p95_us, 1600);
        assert_eq!(summary.p99_us, 1600);
        assert_eq!(summary.max_us, 1600);
    }

    #[test]
    fn export_diag_zip_writes_and_validates_full_cd_and_eocd() {
        let dir_guard = make_temp_dir("capink_diag_zip");
        let zip_path = dir_guard.0.join("nested").join("sub").join("diag.zip");

        let ring = TelemetryRing::new(16, 16_000);
        let sys = DiagSystemInfo {
            app_version: "0.2.1".to_owned(),
            os: "windows".to_owned(),
            arch: "x86_64".to_owned(),
            monitors_count: 1,
            backend: "Software".to_owned(),
        };
        export_diag_zip(&zip_path, &sys, &ring.summary(), "{}", "log line").unwrap();
        let zip = fs::read(&zip_path).unwrap();

        // Parse local file headers
        let mut cursor = 0usize;
        let mut local_records: Vec<(String, u32, u32, u32, u32)> = Vec::new();
        while cursor + 4 <= zip.len() && &zip[cursor..cursor + 4] == b"PK\x03\x04" {
            let local_offset = u32::try_from(cursor).unwrap();
            let crc = u32::from_le_bytes(zip[cursor + 14..cursor + 18].try_into().unwrap());
            let comp_size = u32::from_le_bytes(zip[cursor + 18..cursor + 22].try_into().unwrap());
            let uncomp_size = u32::from_le_bytes(zip[cursor + 22..cursor + 26].try_into().unwrap());
            let name_len =
                u16::from_le_bytes(zip[cursor + 26..cursor + 28].try_into().unwrap()) as usize;
            let extra_len =
                u16::from_le_bytes(zip[cursor + 28..cursor + 30].try_into().unwrap()) as usize;
            let name = std::str::from_utf8(&zip[cursor + 30..cursor + 30 + name_len])
                .unwrap()
                .to_owned();
            cursor = cursor + 30 + name_len + extra_len + (comp_size as usize);
            local_records.push((name, crc, comp_size, uncomp_size, local_offset));
        }
        assert_eq!(local_records.len(), 4);

        // Parse Central Directory headers
        let cd_start = cursor;
        let mut cd_count = 0usize;
        while cursor + 4 <= zip.len() && &zip[cursor..cursor + 4] == b"PK\x01\x02" {
            let flags = u16::from_le_bytes(zip[cursor + 8..cursor + 10].try_into().unwrap());
            assert_eq!(flags, ZIP_UTF8_FLAG);
            let method = u16::from_le_bytes(zip[cursor + 10..cursor + 12].try_into().unwrap());
            assert_eq!(method, 8);
            let crc = u32::from_le_bytes(zip[cursor + 16..cursor + 20].try_into().unwrap());
            let comp_size = u32::from_le_bytes(zip[cursor + 20..cursor + 24].try_into().unwrap());
            let uncomp_size = u32::from_le_bytes(zip[cursor + 24..cursor + 28].try_into().unwrap());
            let name_len =
                u16::from_le_bytes(zip[cursor + 28..cursor + 30].try_into().unwrap()) as usize;
            let extra_len =
                u16::from_le_bytes(zip[cursor + 30..cursor + 32].try_into().unwrap()) as usize;
            let comment_len =
                u16::from_le_bytes(zip[cursor + 32..cursor + 34].try_into().unwrap()) as usize;
            let local_offset =
                u32::from_le_bytes(zip[cursor + 42..cursor + 46].try_into().unwrap());
            let name = std::str::from_utf8(&zip[cursor + 46..cursor + 46 + name_len])
                .unwrap()
                .to_owned();

            assert_eq!(
                (name, crc, comp_size, uncomp_size, local_offset),
                local_records[cd_count]
            );
            cursor = cursor + 46 + name_len + extra_len + comment_len;
            cd_count += 1;
        }
        assert_eq!(cd_count, 4);
        let cd_end = cursor;

        // Parse EOCD
        assert_eq!(&zip[cursor..cursor + 4], b"PK\x05\x06");
        let disk_entries = u16::from_le_bytes(zip[cursor + 8..cursor + 10].try_into().unwrap());
        let total_entries = u16::from_le_bytes(zip[cursor + 10..cursor + 12].try_into().unwrap());
        let cd_size = u32::from_le_bytes(zip[cursor + 12..cursor + 16].try_into().unwrap());
        let cd_offset = u32::from_le_bytes(zip[cursor + 16..cursor + 20].try_into().unwrap());
        let comment_len = u16::from_le_bytes(zip[cursor + 20..cursor + 22].try_into().unwrap());
        assert_eq!(disk_entries, 4);
        assert_eq!(total_entries, 4);
        assert_eq!(cd_offset as usize, cd_start);
        assert_eq!(cd_size as usize, cd_end - cd_start);
        assert_eq!(comment_len, 0);
        assert_eq!(cursor + 22, zip.len());

        // Error when parent path is an existing regular file
        let blocker = dir_guard.0.join("not_a_dir");
        fs::write(&blocker, b"file").unwrap();
        let err_io = export_diag_zip(
            &blocker.join("diag.zip"),
            &sys,
            &ring.summary(),
            "{}",
            "log",
        )
        .unwrap_err();
        assert!(matches!(err_io, DiagError::Io(_)));

        // settings + logs == MAX_DIAG_INPUT_BYTES triggers ArchiveTooLarge inside write_zip_entries
        let exact_logs = "z".repeat(MAX_DIAG_INPUT_BYTES - 2);
        let err_limit = build_diag_zip_bytes(&sys, &ring.summary(), "{}", &exact_logs).unwrap_err();
        assert!(matches!(err_limit, DiagError::ArchiveTooLarge));
    }

    #[test]
    fn rolling_logger_enforces_byte_budget_ignores_dirs_and_is_threadsafe() {
        let dir_guard = make_temp_dir("capink_diag_budget");
        let dir = &dir_guard.0;

        // Directory matching capink-*.log must be ignored, never removed
        let dir_entry = dir.join("capink-2020-01-00.log");
        fs::create_dir_all(&dir_entry).unwrap();

        // Seed 4 files totaling 200 bytes (50 bytes each)
        let payload_50 = "x".repeat(50);
        for i in 1..=4 {
            fs::write(dir.join(format!("capink-2020-01-{i:02}.log")), &payload_50).unwrap();
        }

        let logger = RollingLogger {
            dir: dir.clone(),
            max_files: 7,
            max_total_bytes: 100,
            max_level: LogLevel::Trace,
            lock: Mutex::new(()),
        };
        logger.append_line(LogLevel::Info, "active").unwrap();

        assert!(dir_entry.is_dir());
        let mut total_file_bytes = 0u64;
        let mut file_names = Vec::new();
        for entry in fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let meta = entry.metadata().unwrap();
            if meta.is_file() {
                total_file_bytes += meta.len();
                file_names.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        assert!(
            total_file_bytes <= 100,
            "total_file_bytes={total_file_bytes}"
        );
        // Oldest files pruned; active log kept
        assert!(!dir.join("capink-2020-01-01.log").exists());
        assert!(!dir.join("capink-2020-01-02.log").exists());
        assert!(!file_names.is_empty());

        // Concurrent append_line across 4 threads
        let conc_guard = make_temp_dir("capink_diag_conc");
        let conc_logger = std::sync::Arc::new(RollingLogger::new(conc_guard.0.clone()).unwrap());
        let threads: Vec<_> = (0..4)
            .map(|tid| {
                let lg = std::sync::Arc::clone(&conc_logger);
                std::thread::spawn(move || {
                    for i in 0..10 {
                        lg.append_line(LogLevel::Warn, &format!("t{tid}-{i}"))
                            .unwrap();
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }

        let total_lines: usize = fs::read_dir(&conc_guard.0)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.metadata().is_ok_and(|m| m.is_file()))
            .map(|e| fs::read_to_string(e.path()).unwrap().lines().count())
            .sum();
        assert_eq!(total_lines, 40);
    }

    #[test]
    fn utc_calendar_and_scrubber_edge_cases() {
        assert_eq!(unix_secs_to_utc_parts(0), (1970, 1, 1, 0, 0, 0));
        // 2000-02-29T00:00:00Z
        assert_eq!(unix_secs_to_utc_parts(951_782_400), (2000, 2, 29, 0, 0, 0));
        // 2024-02-29T00:00:00Z
        assert_eq!(
            unix_secs_to_utc_parts(1_709_164_800),
            (2024, 2, 29, 0, 0, 0)
        );
        // 2100-03-01T00:00:00Z (2100 is not a leap year)
        assert_eq!(unix_secs_to_utc_parts(4_107_542_400), (2100, 3, 1, 0, 0, 0));
        // 2025-12-31T23:59:59Z
        assert_eq!(
            unix_secs_to_utc_parts(1_767_225_599),
            (2025, 12, 31, 23, 59, 59)
        );

        let sample = concat!(
            r"win=C:\Users\josé\a ",
            "home=/home/ ",
            "bad1=a..b@example.com ",
            "bad2=-@example.com ",
            "bad3=user@host ",
            "bad4=user@bad-.com ",
            "bad5=user@example.12 ",
            "tok1=CAPINK1.p1.s1 ",
            "tok2=CAPINK1.p2.s2",
        );
        let once = scrub_sensitive(sample);
        let twice = scrub_sensitive(&once);
        assert_eq!(once, twice);
        assert!(once.contains(r"win=C:\Users\<USER> "));
        assert!(once.contains("home=/home/ "));
        assert!(once.contains("bad1=a..b@example.com "));
        assert!(once.contains("bad2=-@example.com "));
        assert!(once.contains("bad3=<EMAIL> "));
        assert!(once.contains("bad4=user@bad-.com "));
        assert!(once.contains("bad5=user@example.12 "));
        assert!(once.contains("tok1=CAPINK1.<REDACTED> "));
        assert!(once.contains("tok2=CAPINK1.<REDACTED>\n"));
    }

    #[test]
    fn scrub_multi_word_usernames_auth_tokens_and_email_dots() {
        let raw = concat!(
            r"win=C:\Users\Jorge Perez\AppData\Local ",
            r#"win_json="C:\\Users\\Jorge Perez\\AppData" "#,
            "mac=/Users/Maria Garcia/Docs ",
            "nix=/home/Ana Maria/notes ",
            r"unc=\home\Juan Carlos\work ",
            r#"tok1={"id":1,"auth_token":"secret-xyz-123"} "#,
            r#"tok2={"id":2,"auth_token": "spaced-\"secret\""} "#,
            r#"tok3={"id":3,"auth_token": null} "#,
            "mail=...user@example.com.",
        );
        let scrubbed = scrub_sensitive(raw);
        assert_eq!(scrub_sensitive(&scrubbed), scrubbed);

        assert!(!scrubbed.contains("Jorge"));
        assert!(!scrubbed.contains("Perez"));
        assert!(!scrubbed.contains("Maria"));
        assert!(!scrubbed.contains("Garcia"));
        assert!(!scrubbed.contains("Ana"));
        assert!(!scrubbed.contains("Juan"));
        assert!(!scrubbed.contains("Carlos"));
        assert!(!scrubbed.contains("secret-xyz-123"));
        assert!(!scrubbed.contains("spaced-"));
        assert!(!scrubbed.contains("user@example.com"));

        assert!(scrubbed.contains(r"win=C:\Users\<USER> "));
        assert!(scrubbed.contains(r#"win_json="C:\\Users\\<USER>" "#));
        assert!(scrubbed.contains("mac=/Users/<USER> "));
        assert!(scrubbed.contains("nix=/home/<USER> "));
        assert!(scrubbed.contains(r"unc=\home\<USER> "));
        assert!(scrubbed.contains(r#"tok1={"id":1,"auth_token":"<REDACTED>"} "#));
        assert!(scrubbed.contains(r#"tok2={"id":2,"auth_token":"<REDACTED>"} "#));
        assert!(scrubbed.contains(r#"tok3={"id":3,"auth_token": null} "#));
        assert!(scrubbed.contains("mail=...<EMAIL>."));
    }

    #[test]
    fn rolling_logger_caps_active_file_growth_to_max_total_bytes() {
        let dir_guard = make_temp_dir("capink_diag_active_cap");
        let logger = RollingLogger {
            dir: dir_guard.0.clone(),
            max_files: 7,
            max_total_bytes: 120,
            max_level: LogLevel::Trace,
            lock: Mutex::new(()),
        };

        for i in 0..8 {
            logger
                .append_line(LogLevel::Info, &format!("entry-{i:02}-payload"))
                .unwrap();
        }

        let files: Vec<PathBuf> = fs::read_dir(&dir_guard.0)
            .unwrap()
            .filter_map(|e| e.ok().map(|x| x.path()))
            .collect();
        assert_eq!(files.len(), 1);
        let meta = fs::metadata(&files[0]).unwrap();
        assert!(
            meta.len() <= 120,
            "active log exceeded cap: {} bytes",
            meta.len()
        );
        let contents = fs::read_to_string(&files[0]).unwrap();
        assert!(contents.contains("entry-07-payload"));
        assert!(!contents.contains("entry-00-payload"));
    }

    #[test]
    fn parse_proc_status_rss_kb_parses_valid_and_rejects_invalid() {
        let sample = "Name:\tcapink\nVmPeak:\t   99999 kB\nVmRSS:\t   42168 kB\nThreads:\t4\n";
        assert_eq!(parse_proc_status_rss_kb(sample), Some(42_168));
        assert_eq!(parse_proc_status_rss_kb("VmRSS: 0 KB\n"), Some(0));
        assert_eq!(parse_proc_status_rss_kb("VmRSS: 512\n"), Some(512));
        assert_eq!(parse_proc_status_rss_kb("VmRSS_Extra: 100 kB\n"), None);
        assert_eq!(parse_proc_status_rss_kb("VmRSS: 100 MB\n"), None);
        assert_eq!(parse_proc_status_rss_kb("VmRSS: bad kB\n"), None);
        assert_eq!(parse_proc_status_rss_kb("VmSize: 1024 kB\n"), None);
        assert_eq!(parse_proc_status_rss_kb(""), None);
    }

    #[test]
    fn telemetry_nearest_rank_n60_percentiles() {
        let mut ring = TelemetryRing::new(64, 20_000);
        for us in 1..=60 {
            ring.record_frame_us(us);
        }
        let summary = ring.summary();
        assert_eq!(summary.sample_count, 60);
        // Nearest-rank ceil: ((60 * p).div_ceil(100)).saturating_sub(1).min(59)
        // p50 -> idx 29 (30), p95 -> idx 56 (57), p99 -> idx 59 (60)
        assert_eq!(summary.p50_us, 30);
        assert_eq!(summary.p95_us, 57);
        assert_eq!(summary.p99_us, 60);
    }

    #[test]
    fn scrub_sensitive_paths_tokens_emails_and_unicode() {
        let standalone = r"C:\\\\Users\\\\alice, C:\Users/alice, C:/Users\alice";
        let standalone_scrubbed = scrub_sensitive(standalone);
        assert_eq!(
            standalone_scrubbed,
            "C:\\\\\\\\Users\\\\\\\\<USER>, C:\\Users/<USER>, C:/Users\\<USER>\n"
        );

        let raw = concat!(
            r"deep=C:\\\\Users\\\\alice\\\\Docs ",
            r"mix1=C:\Users/alice/file ",
            r"mix2=C:/Users\alice\file ",
            r"case_home=/HOME/Bob/notes ",
            r#"dbg=Config { auth_token: "secret-abc", port: 1 } "#,
            "env=AUTH_TOKEN=env-secret-999 ",
            r#"esc="{\"auth_token\":\"escaped-secret\"}" "#,
            r"opt=Config { auth_token: None } ",
            "keep=my_auth_token=stay ",
            "uemail=josé@example.com ",
            "puny=ivan@example.xn--p1ai ",
            "tok=capink2.abc.def ",
            "tok10=CAPINK10.x.y ",
            "not_tok=capink-2026-01-01.log",
        );
        let scrubbed = scrub_sensitive(raw);
        assert_eq!(scrub_sensitive(&scrubbed), scrubbed);

        assert!(!scrubbed.contains("alice"));
        assert!(!scrubbed.contains("Bob"));
        assert!(!scrubbed.contains("secret-abc"));
        assert!(!scrubbed.contains("env-secret-999"));
        assert!(!scrubbed.contains("escaped-secret"));
        assert!(!scrubbed.contains("josé@example.com"));
        assert!(!scrubbed.contains("ivan@example.xn--p1ai"));
        assert!(!scrubbed.contains("abc.def"));
        assert!(!scrubbed.contains(".x.y"));

        assert!(scrubbed.contains(r"deep=C:\\\\Users\\\\<USER> "));
        assert!(scrubbed.contains(r"mix1=C:\Users/<USER> "));
        assert!(scrubbed.contains(r"mix2=C:/Users\<USER> "));
        assert!(scrubbed.contains("case_home=/HOME/<USER> "));
        assert!(scrubbed.contains(r#"dbg=Config { auth_token: "<REDACTED>", port: 1 } "#));
        assert!(scrubbed.contains("env=AUTH_TOKEN=<REDACTED> "));
        assert!(scrubbed.contains(r#"esc="{\"auth_token\":\"<REDACTED>\"}" "#));
        assert!(scrubbed.contains("opt=Config { auth_token: None } "));
        assert!(scrubbed.contains("keep=my_auth_token=stay "));
        assert!(scrubbed.contains("uemail=<EMAIL> "));
        assert!(scrubbed.contains("puny=<EMAIL> "));
        assert!(scrubbed.contains("tok=capink2.<REDACTED> "));
        assert!(scrubbed.contains("tok10=CAPINK10.<REDACTED> "));
        assert!(scrubbed.contains("not_tok=capink-2026-01-01.log\n"));
    }

    #[test]
    fn cap_active_file_aligns_mid_utf8_boundary() {
        let dir_guard = make_temp_dir("capink_diag_utf8_cap");
        let logger = RollingLogger {
            dir: dir_guard.0.clone(),
            max_files: 7,
            max_total_bytes: 50,
            max_level: LogLevel::Trace,
            lock: Mutex::new(()),
        };
        // Single long line with 4-byte UTF-8 emojis so min_start lands mid-codepoint.
        let msg = "🦀".repeat(25);
        logger.append_line(LogLevel::Info, &msg).unwrap();

        let files: Vec<PathBuf> = fs::read_dir(&dir_guard.0)
            .unwrap()
            .filter_map(|e| e.ok().map(|x| x.path()))
            .collect();
        assert_eq!(files.len(), 1);
        let meta = fs::metadata(&files[0]).unwrap();
        assert!(
            meta.len() <= 50,
            "capped file exceeded 50 bytes: {}",
            meta.len()
        );
        let text = fs::read_to_string(&files[0]).unwrap();
        assert!(text.ends_with("🦀\n"));
    }

    #[cfg(unix)]
    #[test]
    fn open_private_file_rejects_symlinks_and_enforces_0600_mode() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir_guard = make_temp_dir("capink_diag_symlink");
        let target = dir_guard.0.join("target.txt");
        fs::write(&target, "keep").unwrap();
        let link = dir_guard.0.join("link.txt");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let err = open_private_file(&link, false, true).unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");

        // Pre-existing permissive file must be tightened to 0o600 on open
        let priv_file = dir_guard.0.join("sub").join("private.log");
        fs::create_dir_all(priv_file.parent().unwrap()).unwrap();
        fs::write(&priv_file, "x").unwrap();
        fs::set_permissions(&priv_file, fs::Permissions::from_mode(0o644)).unwrap();

        let _f = open_private_file(&priv_file, true, false).unwrap();
        let mode = fs::metadata(&priv_file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        // Freshly created parent directory must get 0o700
        let nested_file = dir_guard.0.join("new_private_dir").join("nested.log");
        let _f2 = open_private_file(&nested_file, false, true).unwrap();
        let dir_mode = fs::metadata(nested_file.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700);
    }

    #[test]
    fn telemetry_ring_summary_handles_u64_max_without_overflow() {
        let mut ring = TelemetryRing::new(16, 16_000);
        for _ in 0..16 {
            ring.record_frame_us(u64::MAX);
        }
        let summary = ring.summary();
        assert_eq!(summary.sample_count, 16);
        assert_eq!(summary.dropped_frames, 16);
        assert_eq!(summary.p50_us, u64::MAX);
        assert_eq!(summary.p95_us, u64::MAX);
        assert_eq!(summary.p99_us, u64::MAX);
        assert_eq!(summary.max_us, u64::MAX);
        assert!(summary.estimated_fps.is_finite());
        assert!(summary.estimated_fps >= 0.0 && summary.estimated_fps < 0.001);

        let mut mixed = TelemetryRing::new(16, 16_000);
        mixed.record_frame_us(u64::MAX);
        mixed.record_frame_us(u64::MAX);
        mixed.record_frame_us(1_000_000);
        let mixed_summary = mixed.summary();
        assert_eq!(mixed_summary.sample_count, 3);
        assert_eq!(mixed_summary.dropped_frames, 3);
        assert_eq!(mixed_summary.max_us, u64::MAX);
        assert_eq!(mixed_summary.p50_us, u64::MAX);
        assert!(mixed_summary.estimated_fps.is_finite());
        assert!(mixed_summary.estimated_fps >= 0.0 && mixed_summary.estimated_fps < 0.001);
    }

    #[test]
    fn scrub_sensitive_covers_multiline_non_matching_and_token_variants() {
        assert_eq!(scrub_sensitive(""), "");

        let multiline = "line1 /home/alice/a\r\nline2 /Users/bob/b\nplain line\n";
        let scrubbed_multiline = scrub_sensitive(multiline);
        assert_eq!(
            scrubbed_multiline,
            "line1 /home/<USER>\nline2 /Users/<USER>\nplain line\n"
        );

        let raw = concat!(
            // Non-matching home path variants
            "p1=users/alice/doc ",
            "p2=/users_dir/alice/doc ",
            "p3=/users ",
            "p4=/home/ ",
            // Non-matching auth_token variants
            "t1=auth_token_id=stay ",
            "t2=auth_token without_sep ",
            r#"t3="auth_token"=stay "#,
            r#"t4="{\"auth_token\":123}" "#,
            // Matching auth_token variants (single-quoted, Debug Some, escaped JSON, unquoted null)
            r"t5=auth_token='single-\'secret\'' ",
            r#"t6=Cfg { auth_token: Some("dbg-(inner)"), ok: 1 } "#,
            "t7=auth_token=null ",
            "t8=auth_token=NULL ",
            r#"t9="{\"auth_token\":\"esc\\\"val\"}" "#,
            "t10=auth_token: Some(unclosed ",
            // Non-matching emails and license tokens
            "e1=___@example.com ",
            "e2=@example.com ",
            "e3=user@example.xn-- ",
            "k1=mycapink1.secret ",
            "k2=capink1 ",
            "tail=auth_token=",
        );
        let scrubbed = scrub_sensitive(raw);
        assert_eq!(scrub_sensitive(&scrubbed), scrubbed);

        assert!(scrubbed.contains("p1=users/<USER> "));
        assert!(scrubbed.contains("p2=/users_dir/alice/doc "));
        assert!(scrubbed.contains("p3=/users "));
        assert!(scrubbed.contains("p4=/home/ "));
        assert!(scrubbed.contains("t1=auth_token_id=stay "));
        assert!(scrubbed.contains("t2=auth_token without_sep "));
        assert!(scrubbed.contains(r#"t3="auth_token"=stay "#));
        assert!(scrubbed.contains(r#"t4="{\"auth_token\":123}" "#));
        assert!(scrubbed.contains("t5=auth_token='<REDACTED>' "));
        assert!(!scrubbed.contains("single-"));
        assert!(scrubbed.contains(r#"t6=Cfg { auth_token: Some("<REDACTED>"), ok: 1 } "#));
        assert!(!scrubbed.contains("dbg-(inner)"));
        assert!(scrubbed.contains("t7=auth_token=null "));
        assert!(scrubbed.contains("t8=auth_token=NULL "));
        assert!(scrubbed.contains(r#"t9="{\"auth_token\":\"<REDACTED>\"}" "#));
        assert!(!scrubbed.contains("esc\\"));
        assert!(scrubbed.contains("t10=auth_token: Some(unclosed "));
        assert!(scrubbed.contains("e1=___@example.com "));
        assert!(scrubbed.contains("e2=@example.com "));
        assert!(scrubbed.contains("e3=user@example.xn-- "));
        assert!(scrubbed.contains("k1=mycapink1.secret "));
        assert!(scrubbed.contains("k2=capink1 "));
        assert!(scrubbed.ends_with("tail=auth_token=\n"));
    }

    #[test]
    fn rolling_logger_pruning_and_capping_edge_cases() {
        let dir_guard = make_temp_dir("capink_diag_edge");
        let dir = &dir_guard.0;

        // Non-matching log names that share prefix or suffix must remain untouched
        let keep1 = dir.join("capink-2020-01-01.txt");
        let keep2 = dir.join("other-2020-01-01.log");
        let keep3 = dir.join("capink-2020-01-01.log.bak");
        fs::write(&keep1, "k1").unwrap();
        fs::write(&keep2, "k2").unwrap();
        fs::write(&keep3, "k3").unwrap();

        // Seed 3 old matching logs; max_files = 1 must prune all 3 when active file is appended
        for i in 1..=3 {
            fs::write(dir.join(format!("capink-2020-01-0{i}.log")), "old\n").unwrap();
        }

        let logger = RollingLogger {
            dir: dir.clone(),
            max_files: 1,
            max_total_bytes: 4096,
            max_level: LogLevel::Trace,
            lock: Mutex::new(()),
        };
        logger
            .append_line(
                LogLevel::Warn,
                "line1\nline2\r\nline3 C:\\Users\\alice\\secret",
            )
            .unwrap();

        assert!(keep1.exists());
        assert!(keep2.exists());
        assert!(keep3.exists());
        for i in 1..=3 {
            assert!(!dir.join(format!("capink-2020-01-0{i}.log")).exists());
        }

        let active_files: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("capink-") && n.ends_with(".log"))
            })
            .collect();
        assert_eq!(active_files.len(), 1);
        let active_text = fs::read_to_string(&active_files[0]).unwrap();
        assert_eq!(active_text.lines().count(), 1);
        assert!(active_text.contains("[WARN]"));
        assert!(active_text.contains("line1 line2 line3 C:\\Users\\<USER>"));
        assert!(!active_text.contains("alice"));

        // cap_active_file exact newline boundary (bytes[min_start - 1] == b'\n')
        let nl_file = dir.join("capink-exact-nl.log");
        fs::write(&nl_file, "12345\n67890abcde").unwrap();
        let exact_logger = RollingLogger {
            dir: dir.clone(),
            max_files: 7,
            max_total_bytes: 10,
            max_level: LogLevel::Trace,
            lock: Mutex::new(()),
        };
        exact_logger.cap_active_file(&nl_file).unwrap();
        assert_eq!(fs::read_to_string(&nl_file).unwrap(), "67890abcde");

        // cap_active_file with max_total_bytes = 0 truncates to empty
        let zero_logger = RollingLogger {
            dir: dir.clone(),
            max_files: 7,
            max_total_bytes: 0,
            max_level: LogLevel::Trace,
            lock: Mutex::new(()),
        };
        zero_logger.cap_active_file(&nl_file).unwrap();
        assert_eq!(fs::read_to_string(&nl_file).unwrap(), "");
    }

    #[test]
    fn scrub_sensitive_scales_linearly_on_large_payload() {
        let mut payload = String::with_capacity(128 * 1024);
        for i in 0..400 {
            payload.push_str(&format!(
                "path=C:\\Users\\alice{i}\\doc.txt auth_token=\"tok_{i}\" license_token=\"CAPINK1.pay{i}.sig{i}\" CAPINK99.secret_{i} user{i}@example.com\n"
            ));
        }
        let scrubbed = scrub_sensitive(&payload);
        assert!(!scrubbed.contains("alice0"));
        assert!(!scrubbed.contains("tok_399"));
        assert!(!scrubbed.contains("pay399"));
        assert!(!scrubbed.contains("secret_399"));
        assert!(!scrubbed.contains("@example.com"));
        assert!(scrubbed.contains("C:\\Users\\<USER>"));
        assert!(scrubbed.contains("CAPINK99.<REDACTED>"));
        assert!(
            scrubbed.contains("\"license_token\":\"<REDACTED>\"")
                || scrubbed.contains("license_token=\"<REDACTED>\"")
        );
    }

    #[test]
    fn scrub_sensitive_blocks_multiline_single_quote_camelcase_and_spaced_users() {
        let tricky = concat!(
            "path=C:\\Users\\John Doe\\file.txt\n",
            "home=C:\\Users\\Jane Smith\n",
            "{\n  \"auth_token\":\n    \"tok-multiline-123\",\n  \"authToken\": \"tok-camel-456\",\n",
            "  'license_token': 'CAPINK1.secret.sig'\n}\n"
        );
        let cleaned = scrub_sensitive(tricky);
        assert!(!cleaned.contains("John Doe"));
        assert!(!cleaned.contains("Doe"));
        assert!(!cleaned.contains("Jane Smith"));
        assert!(!cleaned.contains("Smith"));
        assert!(!cleaned.contains("tok-multiline-123"));
        assert!(!cleaned.contains("tok-camel-456"));
        assert!(!cleaned.contains("CAPINK1.secret.sig"));
        assert!(cleaned.contains("C:\\Users\\<USER>"));
        assert!(cleaned.contains("C:\\Users\\<USER>"));
    }

    #[test]
    fn scrub_sensitive_redacts_single_quoted_values_after_quoted_keys() {
        let raw = concat!(
            r"{'auth_token': 'my-local-secret', ",
            r#""authToken": 'second-secret', "#,
            r"'license_token': 'non-prefix-secret', ",
            r#""licenseToken": 'camel-quoted-secret', "#,
            r#"'auth_token': "double-value-secret", "#,
            r"'auth_token': 'escaped-\'quote-secret', ",
            r#""auth_token": 'escaped-\"quote-secret', "#,
            r#""auth_token": null, "#,
            r"'auth_token': null, ",
            r"auth_token='unquoted-single-secret', ",
            r#"auth_token="unquoted-double-secret", "#,
            r#""auth_token": 123, "auth_token": true}"#,
        );
        let cleaned = scrub_sensitive(raw);
        for secret in [
            "my-local-secret",
            "second-secret",
            "non-prefix-secret",
            "camel-quoted-secret",
            "double-value-secret",
            "quote-secret",
            "unquoted-single-secret",
            "unquoted-double-secret",
        ] {
            assert!(!cleaned.contains(secret), "leaked {secret}: {cleaned}");
        }

        assert!(cleaned.contains("{'auth_token': '<REDACTED>'"), "{cleaned}");
        assert!(
            cleaned.contains(r#""authToken": '<REDACTED>'"#),
            "{cleaned}"
        );
        assert!(
            cleaned.contains("'license_token': '<REDACTED>'"),
            "{cleaned}"
        );
        assert!(
            cleaned.contains(r#""licenseToken": '<REDACTED>'"#),
            "{cleaned}"
        );
        assert!(
            cleaned.contains(r#""auth_token":"<REDACTED>""#),
            "{cleaned}"
        );
        assert!(
            cleaned.contains(r#""auth_token": '<REDACTED>'"#),
            "{cleaned}"
        );
        assert!(cleaned.contains(r#""auth_token": null"#), "{cleaned}");
        assert!(cleaned.contains("'auth_token': null"), "{cleaned}");
        assert!(cleaned.contains("auth_token='<REDACTED>'"), "{cleaned}");
        assert!(cleaned.contains(r#"auth_token="<REDACTED>""#), "{cleaned}");
        assert!(cleaned.contains(r#""auth_token": 123"#), "{cleaned}");
        assert!(cleaned.contains(r#""auth_token": true"#), "{cleaned}");
        assert_eq!(cleaned.matches("'<REDACTED>'").count(), 7, "{cleaned}");
        assert_eq!(cleaned.matches("\"<REDACTED>\"").count(), 2, "{cleaned}");
        assert_eq!(scrub_sensitive(&cleaned), cleaned);
    }

    #[cfg(unix)]
    #[test]
    fn unix_o_nofollow_matches_target_abi() {
        #[cfg(all(
            any(target_os = "linux", target_os = "android"),
            any(target_arch = "aarch64", target_arch = "arm")
        ))]
        assert_eq!(UNIX_O_NOFOLLOW, 0x0000_8000);
        #[cfg(all(
            any(target_os = "linux", target_os = "android"),
            any(target_arch = "x86", target_arch = "x86_64", target_arch = "riscv64")
        ))]
        assert_eq!(UNIX_O_NOFOLLOW, 0x0002_0000);
    }

    #[test]
    fn scrub_stops_license_at_newline_and_zip_uses_valid_clamped_dos_datetime() {
        let raw = "tok=CAPINK1.alpha.sig\nnext=safe";
        let scrubbed = scrub_sensitive(raw);
        assert!(scrubbed.contains("CAPINK1.<REDACTED>\nnext=safe"));
        assert!(!scrubbed.contains("alpha.sig"));

        let (t_low, d_low) = unix_secs_to_dos_datetime(0);
        assert_eq!(t_low, 0);
        assert_eq!((d_low >> 9) + 1980, 1980);
        assert_eq!((d_low >> 5) & 0xF, 1);
        assert_eq!(d_low & 0x1F, 1);

        let dir_guard = make_temp_dir("capink_diag_dos_atomic");
        let zip_path = dir_guard.0.join("diag.zip");
        let sys = DiagSystemInfo {
            app_version: "0.2.1".to_owned(),
            os: "windows".to_owned(),
            arch: "x86_64".to_owned(),
            monitors_count: 1,
            backend: "Software".to_owned(),
        };
        let perf = TelemetryRing::new(16, 16_000).summary();
        export_diag_zip(&zip_path, &sys, &perf, "{}", raw).unwrap();
        let zip_bytes = fs::read(&zip_path).unwrap();
        let mod_date = u16::from_le_bytes(zip_bytes[12..14].try_into().unwrap());
        assert_ne!(mod_date, 0);
        assert!((mod_date & 0x1F) >= 1);
        assert!(((mod_date >> 5) & 0xF) >= 1);
    }

    #[test]
    fn scrub_covers_slashless_and_tilde_home_forms() {
        let raw = concat!(
            "a=Users/leakdir/proj ",
            r"b=Users\leakdir\proj ",
            "c=home/leakdir/x ",
            "d=~leakdir/Documents ",
            "e=/Users/leakdir/Documents ",
            "f=ghome/leakdir/x ",
            "g=~/Documents ",
        );
        let out = scrub_sensitive(raw);
        assert!(!out.contains("leakdir/Documents") || out.contains("<USER>"));
        assert!(out.contains("a=Users/<USER> "), "{out}");
        assert!(out.contains(r"b=Users\<USER> "), "{out}");
        assert!(out.contains("c=home/<USER> "), "{out}");
        assert!(out.contains("d=~<USER> "), "{out}");
        assert!(out.contains("e=/Users/<USER> "), "{out}");
        assert!(out.contains("f=ghome/leakdir/x "), "{out}");
        assert!(out.contains("g=~<USER> "), "{out}");
        assert_eq!(scrub_sensitive(&out), out);
    }

    #[test]
    fn scrub_redacts_bare_tokens_and_label_text() {
        let hex = "0123456789abcdef0123456789abcdef0123";
        let raw = format!(
            "session {hex} ended\nlicense_token=keyed-secret\n{{\"camera\":{{\"label_text\":\"tok LEAKTOKENLABEL42\",\"fps\":30}}}}\nshort deadbeef kept\n"
        );
        let out = scrub_sensitive(&raw);
        assert!(!out.contains(hex), "{out}");
        assert!(!out.contains("LEAKTOKENLABEL42"), "{out}");
        assert!(
            out.contains("\"label_text\":\"<REDACTED>\",\"fps\":30"),
            "{out}"
        );
        assert!(!out.contains("keyed-secret"), "{out}");
        assert!(out.contains("short deadbeef kept"), "{out}");
        assert_eq!(scrub_sensitive(&out), out);

        // Bare base62 secrets and HTTP auth schemes carry no key but are still secrets.
        let raw = concat!(
            "t1 LEAKTOKENabcDEF1234567890xyzQWERTY end\n",
            "t2 Authorization: Bearer LEAKAUTHabc123.def-456 end\n",
            "t3 header=basic dXNlcjpMRUFLQkFTSUM= end\n",
            "t4 the bearer of bad news\n",
            "t5 capink_platform_windows_overlay_dispatch keeps identifiers\n",
        );
        let out = scrub_sensitive(raw);
        assert!(!out.contains("LEAKTOKEN"), "{out}");
        assert!(!out.contains("LEAKAUTH"), "{out}");
        assert!(!out.contains("dXNlcjpMRUFLQkFTSUM"), "{out}");
        assert!(
            out.contains("Authorization: Bearer <REDACTED> end"),
            "{out}"
        );
        assert!(out.contains("t4 the bearer of bad news"), "{out}");
        assert!(
            out.contains("t5 capink_platform_windows_overlay_dispatch keeps identifiers"),
            "{out}"
        );
        assert_eq!(scrub_sensitive(&out), out);
    }

    #[test]
    fn scrub_redacts_tldless_email_and_url_userinfo() {
        let raw = concat!(
            "m1=leakprobe12@ejemplo ",
            "m2=alice@example.org ",
            "u1=https://leakuser23:pw9@host.example/path ",
            "u2=ftp://leakuser24@host.example/x ",
            "u3=https://host.example/a@b ",
        );
        let out = scrub_sensitive(raw);
        assert!(!out.contains("leakprobe12"), "{out}");
        assert!(!out.contains("leakuser23"), "{out}");
        assert!(!out.contains("leakuser24"), "{out}");
        assert!(!out.contains("pw9"), "{out}");
        assert!(out.contains("m2=<EMAIL> "), "{out}");
        assert!(
            out.contains("u1=https://<USER>@host.example/path "),
            "{out}"
        );
        assert!(out.contains("u3=https://host.example/a@b "), "{out}");
        assert_eq!(scrub_sensitive(&out), out);
    }

    #[test]
    fn scrub_sensitive_redacts_full_home_paths_and_tails() {
        let raw = concat!(
            "l1=/Users/u/LEAKDIR/file.txt\n",
            "l2=C:\\Users\\u\\LEAKDIR\\file.txt\n",
            "l3=C:/Users/u/LEAKDIR/file.txt\n",
            "l4=/home/u/LEAKDIR/file.txt\n",
            "l5=~/LEAKDIR/file.txt\n",
            "l6=~u/LEAKDIR/file.txt\n",
            "l7=~\\LEAKDIR\\file.txt\n",
            "l8=Users/u/LEAKDIR/file.txt\n",
            "l9=Users\\u\\LEAKDIR\\file.txt\n",
            "l10=home/u/LEAKDIR/file.txt\n",
            "l11=file:///Users/u/LEAKDIR/file.txt\n",
            "l12=C:\\\\Users\\\\u\\\\LEAKDIR\\\\file.txt\n",
            "l13=UNC \\\\host\\Users\\u\\LEAKDIR\\file.txt\n",
            "l14=/Users/Jorge Perez/LEAKDIR/file.txt\n",
            "l15=/Users/josé/LEAKDIR/file.txt\n",
            "l16=/Users/u/My Documents/LEAKDIR/file.txt\n",
            "l17=/Users/<USER>/LEAKDIR/file.txt\n",
            "l18=~<USER>/LEAKDIR/file.txt\n",
            "l19=\x1b]8;;file:///Users/u/LEAKOSCBIND88\x1b\\link\x1b]8;;\x1b\\\n",
            "l20=\\u001b]8;;file:///Users/u/LEAKOSCBIND88\\u001b\\\\\n",
            "keep=ghome/other/x home=/home/ plain\n",
        );
        let out = scrub_sensitive(raw);
        assert!(!out.contains("LEAKDIR"), "{out}");
        assert!(!out.contains("LEAKOSCBIND88"), "{out}");
        assert!(!out.contains("Jorge"), "{out}");
        assert!(!out.contains("Perez"), "{out}");
        assert!(!out.contains("josé"), "{out}");
        assert!(!out.contains("<USER>/LEAK"), "{out}");
        assert!(out.contains("l1=/Users/<USER>\n"), "{out}");
        assert!(out.contains("l2=C:\\Users\\<USER>\n"), "{out}");
        assert!(out.contains("l3=C:/Users/<USER>\n"), "{out}");
        assert!(out.contains("l4=/home/<USER>\n"), "{out}");
        assert!(out.contains("l5=~<USER>\n"), "{out}");
        assert!(out.contains("l6=~<USER>\n"), "{out}");
        assert!(out.contains("l7=~<USER>\n"), "{out}");
        assert!(out.contains("l8=Users/<USER>\n"), "{out}");
        assert!(out.contains("l9=Users\\<USER>\n"), "{out}");
        assert!(out.contains("l10=home/<USER>\n"), "{out}");
        assert!(out.contains("l11=file:///Users/<USER>\n"), "{out}");
        assert!(out.contains("l12=C:\\\\Users\\\\<USER>\n"), "{out}");
        assert!(out.contains("l13=UNC \\\\host\\Users\\<USER>\n"), "{out}");
        assert!(out.contains("l14=/Users/<USER>\n"), "{out}");
        assert!(out.contains("l15=/Users/<USER>\n"), "{out}");
        assert!(out.contains("l16=/Users/<USER>\n"), "{out}");
        assert!(out.contains("l17=/Users/<USER>\n"), "{out}");
        assert!(out.contains("l18=~<USER>\n"), "{out}");
        assert!(out.contains("\x1b\\link\x1b]8;;"), "{out}");
        assert!(
            out.contains("keep=ghome/other/x home=/home/ plain\n"),
            "{out}"
        );
        assert_eq!(scrub_sensitive(&out), out);
    }

    #[test]
    fn scrub_sensitive_diag_zip_removes_seeded_home_tails() {
        let settings_json = concat!(
            r#"{"paths":["C:\\Users\\u\\bindtail99\\settings.json","/Users/u/LEAKDIR","#,
            r#""~/LEAKDIR","Users/u/LEAKDIR"],"#,
            r#""osc":"\u001b]8;;file:///Users/u/LEAKOSCBIND88\u001b\\","#,
            r#""bind":"C:\\Users\\u\\bindtail99"}"#,
        );
        let logs_raw = concat!(
            "line1 /Users/u/LEAKDIR/a\n",
            "line2 C:\\Users\\u\\LEAKDIR\\b\n",
            "line3 /home/u/LEAKDIR/c\n",
            "line4 ~/LEAKDIR\n",
            "line5 ~u/LEAKDIR/d\n",
            "line6 Users/u/LEAKDIR/e\n",
            "line7 file:///Users/u/LEAKDIR/f\n",
            "line8 keep=ok\n",
            "line9=\x1b]7;file://host/Users/u/LEAKOSCBIND88\x07\n",
            "line10=C:\\Users\\u\\bindtail99\\settings.json\n",
        );
        let sys = DiagSystemInfo {
            app_version: "0.2.1".to_owned(),
            os: "macos".to_owned(),
            arch: "aarch64".to_owned(),
            monitors_count: 1,
            backend: "Software".to_owned(),
        };
        let perf = TelemetryRing::new(16, 16_000).summary();
        let zip = build_diag_zip_bytes(&sys, &perf, settings_json, logs_raw).unwrap();
        let entries = parse_and_inflate_zip(&zip);
        assert_eq!(entries.len(), 4);
        for (name, text) in &entries {
            for needle in ["LEAKDIR", "bindtail99", "LEAKOSCBIND88"] {
                assert!(
                    !text.contains(needle),
                    "{needle} leaked into {name}: {text}"
                );
            }
        }
        let settings = &entries["settings.json"];
        serde_json::from_str::<serde_json::Value>(settings).unwrap();
        assert_eq!(settings.matches("<USER>").count(), 6, "{settings}");
        let logs = &entries["logs.txt"];
        assert_eq!(logs.matches("<USER>").count(), 9, "{logs}");
        assert!(logs.contains("line8 keep=ok\n"), "{logs}");
        assert_eq!(scrub_sensitive(logs), *logs);
    }
}
