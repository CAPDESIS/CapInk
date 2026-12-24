//! Offline-first signed update manifest (`CAPINK-UPDATE-V1`) verification via pure-Rust Ed25519 + SHA-256.

use crate::ed25519;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use subtle::ConstantTimeEq as _;
use thiserror::Error;

/// Domain-separation prefix prepended before signing or verifying update manifests.
pub const UPDATE_MANIFEST_PREFIX: &str = "CAPINK-UPDATE-V1";

/// Default maximum size accepted when verifying a downloaded update artifact (256 MiB).
pub const MAX_ARTIFACT_VERIFY_BYTES: u64 = 256 * 1024 * 1024;

/// Streaming buffer size used by [`verify_artifact_reader`].
const ARTIFACT_READ_BUF_BYTES: usize = 64 * 1024;

/// Signed metadata describing a downloadable CapInk release artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedUpdateManifest {
    /// Semantic version string of the release artifact.
    pub version: String,
    /// Release channel (for example `stable` or `beta`).
    pub channel: String,
    /// Target platform identifier.
    pub platform: String,
    /// Expected filename of the downloaded artifact.
    pub artifact_name: String,
    /// Lowercase hexadecimal SHA-256 digest of the artifact bytes.
    pub sha256_hex: String,
    /// HTTPS download URL for the release artifact.
    pub download_url: String,
    /// Unix timestamp (seconds) when the manifest was signed.
    pub issued_at_unix: u64,
    /// URL-safe base64-encoded Ed25519 signature over the canonical manifest bytes.
    pub signature_b64: String,
}

/// Errors produced while validating a [`SignedUpdateManifest`] or release artifact.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum UpdateError {
    /// Required manifest field was empty, malformed, or violated format rules.
    #[error("invalid update manifest field: {0}")]
    InvalidManifest(&'static str),
    /// Manifest signature was not valid base64.
    #[error("invalid base64 encoding in manifest signature")]
    InvalidBase64,
    /// Supplied Ed25519 public key was invalid.
    #[error("invalid Ed25519 public key")]
    InvalidKey,
    /// Manifest Ed25519 signature did not verify.
    #[error("invalid Ed25519 signature on update manifest")]
    InvalidSignature,
    /// Expected SHA-256 hex digest was invalid.
    #[error("invalid hex digest: {0}")]
    InvalidHex(&'static str),
    /// Computed artifact SHA-256 did not match `sha256_hex`.
    #[error("artifact SHA-256 mismatch")]
    HashMismatch,
    /// Artifact size exceeded the configured verification limit.
    #[error("artifact exceeds {max_bytes} byte verification cap")]
    ArtifactTooLarge {
        /// Configured maximum accepted artifact size in bytes.
        max_bytes: u64,
    },
    /// I/O error encountered while reading the artifact stream or file.
    #[error("failed to read artifact: {0}")]
    ArtifactIo(String),
    /// Manifest violated an enforced [`UpdatePolicy`] constraint.
    #[error("update manifest failed policy check: {0}")]
    PolicyViolation(&'static str),
}

/// Policy constraints enforced when verifying a [`SignedUpdateManifest`].
#[derive(Debug, Clone, Default)]
pub struct UpdatePolicy<'a> {
    /// Hostnames permitted in `download_url`.
    pub allowed_hosts: &'a [&'a str],
    /// Required release channel, if constrained.
    pub expected_channel: Option<&'a str>,
    /// Required target platform, if constrained.
    pub expected_platform: Option<&'a str>,
    /// Minimum accepted semantic version (anti-downgrade floor).
    pub min_version: Option<&'a str>,
    /// Current clock (unix seconds). When set, `issued_at_unix` is checked against it.
    pub now_unix: Option<u64>,
    /// Maximum accepted manifest age in seconds (only enforced when `now_unix` is set).
    pub max_age_secs: Option<u64>,
}

/// Clock skew tolerated for manifests issued slightly in the future.
pub const MANIFEST_FUTURE_SKEW_SECS: u64 = 300;
/// Default maximum manifest age (one year) used by callers that do not pick their own.
pub const DEFAULT_MANIFEST_MAX_AGE_SECS: u64 = 365 * 86_400;

fn parse_semver3(v: &str) -> Option<(u64, u64, u64)> {
    let mut parts = v.trim().strip_prefix('v').unwrap_or(v.trim()).split('.');
    let maj = parts.next()?.parse::<u64>().ok()?;
    let min = parts.next()?.parse::<u64>().ok()?;
    let pat = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((maj, min, pat))
}

fn https_url_host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let host = authority.split(':').next()?;
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
    {
        return None;
    }
    Some(host)
}

fn has_control_or_newline(s: &str) -> bool {
    s.chars().any(|c| c.is_control())
}

fn validate_manifest_fields(manifest: &SignedUpdateManifest) -> Result<(), UpdateError> {
    if manifest.version != manifest.version.trim()
        || manifest.channel != manifest.channel.trim()
        || manifest.platform != manifest.platform.trim()
        || manifest.artifact_name != manifest.artifact_name.trim()
        || manifest.sha256_hex != manifest.sha256_hex.trim()
        || manifest.download_url != manifest.download_url.trim()
    {
        return Err(UpdateError::InvalidManifest("whitespace"));
    }
    let ver = manifest.version.as_str();
    let ch = manifest.channel.as_str();
    let plat = manifest.platform.as_str();
    let art = manifest.artifact_name.as_str();
    let hash = manifest.sha256_hex.as_str();
    let url = manifest.download_url.as_str();

    if ver.is_empty() || ver.len() > 64 || has_control_or_newline(ver) {
        return Err(UpdateError::InvalidManifest("version"));
    }
    if ch.is_empty() || ch.len() > 32 || has_control_or_newline(ch) {
        return Err(UpdateError::InvalidManifest("channel"));
    }
    if plat.is_empty() || plat.len() > 64 || has_control_or_newline(plat) {
        return Err(UpdateError::InvalidManifest("platform"));
    }
    if art.is_empty()
        || art.len() > 128
        || art.starts_with('.')
        || has_control_or_newline(art)
        || !art
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        || art.contains("..")
    {
        return Err(UpdateError::InvalidManifest("artifact_name"));
    }
    // Only the canonical lowercase form is accepted: normalising here would let several
    // distinct JSON documents verify against one signature.
    if hash.len() != 64 || !hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(UpdateError::InvalidManifest("sha256_hex"));
    }
    if url.len() > 512
        || has_control_or_newline(url)
        || url.chars().any(char::is_whitespace)
        || https_url_host(url).is_none()
    {
        return Err(UpdateError::InvalidManifest("download_url"));
    }
    Ok(())
}

/// Canonical domain-separated signing payload for `CAPINK-UPDATE-V1` manifests.
pub fn canonical_manifest_payload(manifest: &SignedUpdateManifest) -> String {
    format!(
        "{UPDATE_MANIFEST_PREFIX}\nversion={}\nchannel={}\nplatform={}\nartifact={}\nsha256={}\nurl={}\nissued_at={}",
        manifest.version.trim(),
        manifest.channel.trim(),
        manifest.platform.trim(),
        manifest.artifact_name.trim(),
        manifest.sha256_hex.trim().to_ascii_lowercase(),
        manifest.download_url.trim(),
        manifest.issued_at_unix,
    )
}

/// Decodes a 64-character hex string into a 32-byte array.
pub fn parse_hex_32(hex: &str) -> Result<[u8; 32], UpdateError> {
    let trimmed = hex.trim();
    if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(UpdateError::InvalidHex("expected 64 hex chars"));
    }
    let mut out = [0u8; 32];
    let bytes = trimmed.as_bytes();
    for (i, slot) in out.iter_mut().enumerate() {
        let hi = (bytes[i * 2] as char)
            .to_digit(16)
            .ok_or(UpdateError::InvalidHex("invalid hex char"))?;
        let lo = (bytes[i * 2 + 1] as char)
            .to_digit(16)
            .ok_or(UpdateError::InvalidHex("invalid hex char"))?;
        *slot = ((hi << 4) | lo) as u8;
    }
    Ok(out)
}

/// Signs `manifest` in-place using the Ed25519 private 32-byte seed.
pub fn sign_manifest(
    manifest: &mut SignedUpdateManifest,
    seed_32: &[u8; 32],
) -> Result<(), UpdateError> {
    validate_manifest_fields(manifest)?;
    let payload = canonical_manifest_payload(manifest);
    let sig = ed25519::sign(seed_32, payload.as_bytes());
    manifest.signature_b64 = URL_SAFE_NO_PAD.encode(sig);
    Ok(())
}

/// Verifies a `SignedUpdateManifest` against a 32-byte Ed25519 public key.
pub fn verify_manifest(
    manifest: &SignedUpdateManifest,
    pubkey_32: &[u8; 32],
) -> Result<(), UpdateError> {
    validate_manifest_fields(manifest)?;
    let sig_b64 = manifest.signature_b64.as_str();
    if sig_b64 != sig_b64.trim() {
        return Err(UpdateError::InvalidManifest("whitespace"));
    }
    if sig_b64.len() != 86 {
        return Err(UpdateError::InvalidBase64);
    }
    let mut sig_arr = [0u8; 64];
    URL_SAFE_NO_PAD
        .decode_slice(sig_b64, &mut sig_arr)
        .map_err(|_| UpdateError::InvalidBase64)?;

    let payload = canonical_manifest_payload(manifest);
    ed25519::verify_checked(pubkey_32, payload.as_bytes(), &sig_arr).map_err(|err| match err {
        ed25519::VerifyError::InvalidKey => UpdateError::InvalidKey,
        ed25519::VerifyError::InvalidSignature => UpdateError::InvalidSignature,
    })?;
    Ok(())
}

/// Verifies a `SignedUpdateManifest` cryptographically AND enforces channel, platform,
/// allowed HTTPS hostnames, and monotonic version non-downgrade policy.
pub fn verify_manifest_with_policy(
    manifest: &SignedUpdateManifest,
    pubkey_32: &[u8; 32],
    policy: &UpdatePolicy<'_>,
) -> Result<(), UpdateError> {
    verify_manifest(manifest, pubkey_32)?;
    if let Some(now) = policy.now_unix {
        if manifest.issued_at_unix > now.saturating_add(MANIFEST_FUTURE_SKEW_SECS) {
            return Err(UpdateError::PolicyViolation("issued_at_future"));
        }
        if let Some(max_age) = policy.max_age_secs
            && now.saturating_sub(manifest.issued_at_unix) > max_age
        {
            return Err(UpdateError::PolicyViolation("issued_at_expired"));
        }
    }
    if let Some(ch) = policy.expected_channel
        && manifest.channel != ch
    {
        return Err(UpdateError::PolicyViolation("channel"));
    }
    if let Some(plat) = policy.expected_platform
        && manifest.platform != plat
    {
        return Err(UpdateError::PolicyViolation("platform"));
    }
    if !policy.allowed_hosts.is_empty() {
        let host =
            https_url_host(&manifest.download_url).ok_or(UpdateError::PolicyViolation("host"))?;
        if !policy
            .allowed_hosts
            .iter()
            .any(|allowed| host.eq_ignore_ascii_case(allowed))
        {
            return Err(UpdateError::PolicyViolation("host"));
        }
    }
    if let Some(min_v) = policy.min_version {
        let Some(min_parsed) = parse_semver3(min_v) else {
            return Err(UpdateError::PolicyViolation("min_version"));
        };
        let Some(cur_parsed) = parse_semver3(&manifest.version) else {
            return Err(UpdateError::PolicyViolation("version"));
        };
        if cur_parsed < min_parsed {
            return Err(UpdateError::PolicyViolation("downgrade"));
        }
    }
    Ok(())
}

fn verify_digest_constant_time(actual: &[u8; 32], expected: &[u8; 32]) -> Result<(), UpdateError> {
    if bool::from(actual.ct_eq(expected)) {
        Ok(())
    } else {
        Err(UpdateError::HashMismatch)
    }
}

/// Verifies an in-memory update artifact payload against its expected SHA-256 hex digest in
/// constant time.
///
/// Callers handling untrusted or downloaded artifacts should prefer [`verify_artifact_reader`] or
/// [`verify_artifact_file`], which stream the bytes and enforce a size cap.
pub fn verify_artifact_bytes(bytes: &[u8], expected_sha256_hex: &str) -> Result<(), UpdateError> {
    let expected = parse_hex_32(expected_sha256_hex)?;
    let actual: [u8; 32] = Sha256::digest(bytes).into();
    verify_digest_constant_time(&actual, &expected)
}

/// Verifies a streamed update artifact against its expected SHA-256 hex digest in constant time,
/// rejecting payloads larger than `max_bytes`.
///
/// The digest is compared after the full bounded stream is read; an artifact whose byte count
/// exceeds `max_bytes` fails with [`UpdateError::ArtifactTooLarge`] before hashing beyond the cap.
pub fn verify_artifact_reader<R: Read + ?Sized>(
    reader: &mut R,
    expected_sha256_hex: &str,
    max_bytes: u64,
) -> Result<(), UpdateError> {
    let expected = parse_hex_32(expected_sha256_hex)?;
    verify_artifact_reader_with_digest(reader, &expected, max_bytes)
}

fn verify_artifact_reader_with_digest<R: Read + ?Sized>(
    reader: &mut R,
    expected: &[u8; 32],
    max_bytes: u64,
) -> Result<(), UpdateError> {
    let mut hasher = Sha256::new();
    let mut buf = [0u8; ARTIFACT_READ_BUF_BYTES];
    let mut total_read = 0u64;
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|err| UpdateError::ArtifactIo(err.to_string()))?;
        if n == 0 {
            break;
        }
        total_read = total_read.saturating_add(n as u64);
        if total_read > max_bytes {
            return Err(UpdateError::ArtifactTooLarge { max_bytes });
        }
        hasher.update(&buf[..n]);
    }
    let actual: [u8; 32] = hasher.finalize().into();
    verify_digest_constant_time(&actual, expected)
}

/// Opens and verifies an update artifact file with the same streaming size cap and constant-time
/// digest check as [`verify_artifact_reader`].
pub fn verify_artifact_file(
    path: &Path,
    expected_sha256_hex: &str,
    max_bytes: u64,
) -> Result<(), UpdateError> {
    let expected = parse_hex_32(expected_sha256_hex)?;
    let mut file = File::open(path).map_err(|err| UpdateError::ArtifactIo(err.to_string()))?;
    verify_artifact_reader_with_digest(&mut file, &expected, max_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public_key_from_seed;

    fn sample_bytes() -> &'static [u8] {
        b"CapInk signed pro release binary payload"
    }

    fn sample_manifest(seed: &[u8; 32]) -> SignedUpdateManifest {
        let digest = Sha256::digest(sample_bytes());
        let sha256_hex = digest
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let mut m = SignedUpdateManifest {
            version: "0.1.1".to_owned(),
            channel: "pro-auto-update".to_owned(),
            platform: "windows-x86_64".to_owned(),
            artifact_name: "capink-windows-x86_64.zip".to_owned(),
            sha256_hex,
            download_url: "https://capink.pro/releases/v0.1.1/capink-windows-x86_64.zip".to_owned(),
            issued_at_unix: 1_765_000_000,
            signature_b64: String::new(),
        };
        sign_manifest(&mut m, seed).unwrap();
        m
    }

    #[test]
    fn signed_manifest_and_artifact_verify_and_reject_tampering() {
        let seed = [17u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let manifest = sample_manifest(&seed);

        verify_manifest(&manifest, &pk).unwrap();
        verify_artifact_bytes(sample_bytes(), &manifest.sha256_hex).unwrap();

        // Tamper version
        let mut bad_ver = manifest.clone();
        bad_ver.version = "0.1.2".to_owned();
        assert_eq!(
            verify_manifest(&bad_ver, &pk),
            Err(UpdateError::InvalidSignature)
        );

        // Tamper sha256
        let mut bad_hash = manifest.clone();
        bad_hash.sha256_hex = "0".repeat(64);
        assert_eq!(
            verify_manifest(&bad_hash, &pk),
            Err(UpdateError::InvalidSignature)
        );

        // Tamper download URL
        let mut bad_url = manifest.clone();
        bad_url.download_url = "https://evil.example/capink.zip".to_owned();
        assert_eq!(
            verify_manifest(&bad_url, &pk),
            Err(UpdateError::InvalidSignature)
        );

        // Reject insecure http:// URL even before signature check
        let mut http_url = manifest.clone();
        http_url.download_url = "http://capink.pro/capink.zip".to_owned();
        assert_eq!(
            verify_manifest(&http_url, &pk),
            Err(UpdateError::InvalidManifest("download_url"))
        );

        // Wrong public key
        let wrong_pk = public_key_from_seed(&[19u8; 32]).unwrap();
        assert_eq!(
            verify_manifest(&manifest, &wrong_pk),
            Err(UpdateError::InvalidSignature)
        );

        // Truncated signature
        let mut trunc_sig = manifest.clone();
        trunc_sig.signature_b64.pop();
        assert_eq!(
            verify_manifest(&trunc_sig, &pk),
            Err(UpdateError::InvalidBase64)
        );

        // Corrupted artifact bytes
        assert_eq!(
            verify_artifact_bytes(b"corrupted bytes", &manifest.sha256_hex),
            Err(UpdateError::HashMismatch)
        );

        // Path traversal in artifact_name rejected
        let mut traversal = manifest.clone();
        traversal.artifact_name = "../capink.exe".to_owned();
        assert_eq!(
            verify_manifest(&traversal, &pk),
            Err(UpdateError::InvalidManifest("artifact_name"))
        );

        // Low-order identity public key rejected cleanly
        assert_eq!(
            verify_manifest(&manifest, &[0u8; 32]),
            Err(UpdateError::InvalidKey)
        );

        // Leading/trailing whitespace/CRLF smuggling rejected cleanly
        let mut ws_ver = manifest.clone();
        ws_ver.version = "\r\n0.1.1".to_owned();
        assert_eq!(
            verify_manifest(&ws_ver, &pk),
            Err(UpdateError::InvalidManifest("whitespace"))
        );
        let mut nl_url = manifest.clone();
        nl_url.download_url = format!("{}\n", nl_url.download_url);
        assert_eq!(
            verify_manifest(&nl_url, &pk),
            Err(UpdateError::InvalidManifest("whitespace"))
        );

        // Userinfo in download_url rejected
        let mut userinfo = manifest.clone();
        userinfo.download_url = "https://capink.pro@evil.example/capink.zip".to_owned();
        assert_eq!(
            verify_manifest(&userinfo, &pk),
            Err(UpdateError::InvalidManifest("download_url"))
        );

        // Policy enforcement: host allowlist, platform/channel match, and anti-downgrade
        let policy = UpdatePolicy {
            allowed_hosts: &["capink.pro", "github.com"],
            expected_channel: Some("pro-auto-update"),
            expected_platform: Some("windows-x86_64"),
            min_version: Some("0.1.1"),
            now_unix: Some(1_765_000_100),
            max_age_secs: Some(30 * 86_400),
        };
        verify_manifest_with_policy(&manifest, &pk, &policy).unwrap();

        // Stale manifest (older than the validity window) and future-dated manifest rejected
        let stale = UpdatePolicy {
            now_unix: Some(1_765_000_000 + 31 * 86_400),
            ..policy
        };
        assert_eq!(
            verify_manifest_with_policy(&manifest, &pk, &stale),
            Err(UpdateError::PolicyViolation("issued_at_expired"))
        );
        let future = UpdatePolicy {
            now_unix: Some(1_765_000_000 - 3_600),
            ..policy
        };
        assert_eq!(
            verify_manifest_with_policy(&manifest, &pk, &future),
            Err(UpdateError::PolicyViolation("issued_at_future"))
        );
        // Small forward skew is tolerated
        let skew = UpdatePolicy {
            now_unix: Some(1_765_000_000 - 200),
            ..policy
        };
        verify_manifest_with_policy(&manifest, &pk, &skew).unwrap();

        // Non-canonical forms must not verify: uppercase digest and padded signature
        let mut upper = manifest.clone();
        upper.sha256_hex = upper.sha256_hex.to_ascii_uppercase();
        assert_eq!(
            verify_manifest(&upper, &pk),
            Err(UpdateError::InvalidManifest("sha256_hex"))
        );
        let mut padded = manifest.clone();
        padded.signature_b64 = format!(" {}\n", padded.signature_b64);
        assert_eq!(
            verify_manifest(&padded, &pk),
            Err(UpdateError::InvalidManifest("whitespace"))
        );

        // Unknown JSON fields are rejected instead of silently ignored
        let mut json = serde_json::to_value(&manifest).unwrap();
        json["extra"] = serde_json::json!("x");
        assert!(serde_json::from_value::<SignedUpdateManifest>(json).is_err());

        let downgrade_policy = UpdatePolicy {
            min_version: Some("0.2.0"),
            ..policy
        };
        assert_eq!(
            verify_manifest_with_policy(&manifest, &pk, &downgrade_policy),
            Err(UpdateError::PolicyViolation("downgrade"))
        );

        let wrong_host_policy = UpdatePolicy {
            allowed_hosts: &["downloads.example.org"],
            ..policy
        };
        assert_eq!(
            verify_manifest_with_policy(&manifest, &pk, &wrong_host_policy),
            Err(UpdateError::PolicyViolation("host"))
        );
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
    }

    struct FailingReader {
        remaining: usize,
    }

    impl Read for FailingReader {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.remaining == 0 {
                return Err(std::io::Error::other("simulated read failure"));
            }
            let n = buf.len().min(self.remaining);
            buf[..n].fill(b'x');
            self.remaining -= n;
            Ok(n)
        }
    }

    #[test]
    fn streaming_artifact_verification_enforces_cap_boundary_and_detects_mismatch() {
        // Larger than the 64 KiB streaming buffer to exercise multiple read chunks.
        let data = vec![0x5au8; 100_000];
        let expected_hex = sha256_hex(&data);
        let data_len = data.len() as u64;

        // Exact cap boundary succeeds; one byte over the cap fails with the typed variant.
        verify_artifact_reader(&mut data.as_slice(), &expected_hex, data_len).unwrap();
        assert_eq!(
            verify_artifact_reader(&mut data.as_slice(), &expected_hex, data_len - 1),
            Err(UpdateError::ArtifactTooLarge {
                max_bytes: data_len - 1
            })
        );
        // Empty artifact at a zero cap succeeds only when the digest matches.
        let empty_hex = sha256_hex(b"");
        verify_artifact_reader(&mut b"".as_slice(), &empty_hex, 0).unwrap();
        assert_eq!(
            verify_artifact_reader(&mut b"x".as_slice(), &empty_hex, 0),
            Err(UpdateError::ArtifactTooLarge { max_bytes: 0 })
        );

        // Tampered payload with valid hex digest fails hash comparison.
        let mut tampered = data.clone();
        tampered[99_999] ^= 0xff;
        assert_eq!(
            verify_artifact_reader(&mut tampered.as_slice(), &expected_hex, data_len),
            Err(UpdateError::HashMismatch)
        );

        // Invalid hex is rejected by every artifact entry point, including bytes.
        for bad in ["abc", &"z".repeat(64), &"a".repeat(65)] {
            assert_eq!(
                verify_artifact_bytes(&data, bad),
                Err(UpdateError::InvalidHex("expected 64 hex chars"))
            );
            assert_eq!(
                verify_artifact_reader(&mut data.as_slice(), bad, data_len),
                Err(UpdateError::InvalidHex("expected 64 hex chars"))
            );
            assert_eq!(
                verify_artifact_file(Path::new("/nonexistent/capink-artifact"), bad, data_len),
                Err(UpdateError::InvalidHex("expected 64 hex chars"))
            );
        }
    }

    #[test]
    fn streaming_artifact_verification_maps_io_errors_and_verifies_files() {
        // Reader failure after some bytes surfaces as the typed IO variant.
        let mut failing = FailingReader {
            remaining: 128 * 1024,
        };
        let err = verify_artifact_reader(&mut failing, &"0".repeat(64), u64::MAX).unwrap_err();
        assert!(
            matches!(err, UpdateError::ArtifactIo(ref msg) if msg.contains("simulated read failure")),
            "{err:?}"
        );

        let path = std::env::temp_dir().join(format!(
            "capink-license-artifact-{}.bin",
            std::process::id()
        ));
        let data = vec![0x42u8; 70_000];
        let expected_hex = sha256_hex(&data);
        std::fs::write(&path, &data).unwrap();

        verify_artifact_file(&path, &expected_hex, data.len() as u64).unwrap();
        assert_eq!(
            verify_artifact_file(&path, &expected_hex, data.len() as u64 - 1),
            Err(UpdateError::ArtifactTooLarge {
                max_bytes: data.len() as u64 - 1
            })
        );
        std::fs::write(&path, b"corrupted").unwrap();
        assert_eq!(
            verify_artifact_file(&path, &expected_hex, u64::MAX),
            Err(UpdateError::HashMismatch)
        );

        let missing = std::env::temp_dir().join(format!(
            "capink-license-missing-artifact-{}.bin",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&missing);
        let err = verify_artifact_file(&missing, &expected_hex, u64::MAX).unwrap_err();
        assert!(matches!(err, UpdateError::ArtifactIo(_)), "{err:?}");

        let _ = std::fs::remove_file(&path);
    }
}
