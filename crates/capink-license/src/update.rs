//! Offline-first signed update manifest (`CAPINK-UPDATE-V1`) verification via pure-Rust Ed25519 + SHA-256.

use crate::ed25519;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use subtle::ConstantTimeEq as _;
use thiserror::Error;

pub const UPDATE_MANIFEST_PREFIX: &str = "CAPINK-UPDATE-V1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignedUpdateManifest {
    pub version: String,
    pub channel: String,
    pub platform: String,
    pub artifact_name: String,
    pub sha256_hex: String,
    pub download_url: String,
    pub issued_at_unix: u64,
    pub signature_b64: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum UpdateError {
    #[error("invalid update manifest field: {0}")]
    InvalidManifest(&'static str),
    #[error("invalid base64 encoding in manifest signature")]
    InvalidBase64,
    #[error("invalid Ed25519 public key")]
    InvalidKey,
    #[error("invalid Ed25519 signature on update manifest")]
    InvalidSignature,
    #[error("invalid hex digest: {0}")]
    InvalidHex(&'static str),
    #[error("artifact SHA-256 mismatch")]
    HashMismatch,
    #[error("update manifest failed policy check: {0}")]
    PolicyViolation(&'static str),
}

#[derive(Debug, Clone, Default)]
pub struct UpdatePolicy<'a> {
    pub allowed_hosts: &'a [&'a str],
    pub expected_channel: Option<&'a str>,
    pub expected_platform: Option<&'a str>,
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

/// Verifies an update artifact payload against its expected SHA-256 hex digest in constant time.
pub fn verify_artifact_bytes(bytes: &[u8], expected_sha256_hex: &str) -> Result<(), UpdateError> {
    let expected = parse_hex_32(expected_sha256_hex)?;
    let actual: [u8; 32] = Sha256::digest(bytes).into();
    if bool::from(actual.ct_eq(&expected)) {
        Ok(())
    } else {
        Err(UpdateError::HashMismatch)
    }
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
}
