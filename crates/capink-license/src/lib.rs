#![forbid(unsafe_code)]
#![deny(missing_docs)]
//! Offline-first pure-Rust Ed25519 license token validation (`CAPINK1.<payload_b64>.<sig_b64>`).
//!
//! # Example
//!
//! ```
//! use capink_license::{TOKEN_PREFIX, parse_hex_32};
//!
//! assert_eq!(TOKEN_PREFIX, "CAPINK1");
//! let key = parse_hex_32(&"ab".repeat(32)).unwrap();
//! assert_eq!(key, [0xab; 32]);
//! assert!(parse_hex_32("not hex").is_err());
//! ```

mod ed25519;
/// Signed update-manifest and streaming release-artifact verification.
pub mod update;

pub use update::{
    DEFAULT_MANIFEST_MAX_AGE_SECS, MANIFEST_FUTURE_SKEW_SECS, MAX_ARTIFACT_VERIFY_BYTES,
    SignedUpdateManifest, UPDATE_MANIFEST_PREFIX, UpdateError, UpdatePolicy,
    canonical_manifest_payload, parse_hex_32, sign_manifest, verify_artifact_bytes,
    verify_artifact_file, verify_artifact_reader, verify_manifest, verify_manifest_with_policy,
};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Versioned prefix expected on every compact license token (`CAPINK1.<payload>.<sig>`).
pub const TOKEN_PREFIX: &str = "CAPINK1";

/// Production license-verification public key (64 hex chars), baked in at build time via the
/// `CAPINK_EMBEDDED_LICENSE_PUBKEY_HEX` environment variable. `None` when the build did not
/// provide it; callers must then fail closed (no Pro).
pub const EMBEDDED_LICENSE_PUBKEY_HEX: Option<&str> =
    option_env!("CAPINK_EMBEDDED_LICENSE_PUBKEY_HEX");

/// Production update-manifest public key (64 hex chars), baked in at build time via
/// `CAPINK_EMBEDDED_UPDATE_PUBKEY_HEX`. `None` when not provided (fail closed).
pub const EMBEDDED_UPDATE_PUBKEY_HEX: Option<&str> =
    option_env!("CAPINK_EMBEDDED_UPDATE_PUBKEY_HEX");

/// Distribution or billing channel authorized by a license token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LicenseChannel {
    /// Direct web checkout processed via Stripe.
    StripeWeb,
    /// Microsoft Store distribution channel.
    MicrosoftStore,
    /// Apple App Store distribution channel.
    AppleAppStore,
    /// Google Play distribution channel.
    GooglePlay,
    /// Unofficial or self-compiled open-source build channel.
    OpenSourceSelfBuild,
}

/// Entitlement tier granted by a license token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LicenseTier {
    /// Single-user personal license.
    Personal,
    /// Cross-platform personal bundle.
    AllPlatformsBundle,
    /// Team license covering up to five seats.
    Team5Seats,
}

/// Signed claims encoded inside a `CAPINK1` license token.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LicensePayload {
    /// Unique identifier for this license grant.
    pub license_id: String,
    /// Opaque hash identifying the license holder without embedding raw PII.
    pub holder_hash: String,
    /// Product slug the token applies to.
    pub product: String,
    /// Entitled license tier.
    pub tier: LicenseTier,
    /// Authorized distribution or purchase channels.
    pub channels: Vec<LicenseChannel>,
    /// Unix timestamp (seconds) when the token was issued.
    pub issued_at_unix: u64,
    /// Optional Unix timestamp (seconds) when the token expires.
    pub expires_at_unix: Option<u64>,
    /// Days after `expires_at_unix` during which offline verification remains accepted.
    pub offline_grace_days: u32,
}

/// Result returned when a license token passes signature and policy verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedLicense {
    /// Decoded and verified license payload.
    pub payload: LicensePayload,
    /// `true` when the token is past `expires_at_unix` but still within `offline_grace_days`.
    pub in_grace_period: bool,
}

/// Errors produced while signing, decoding, or verifying a license token.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum LicenseError {
    /// Token did not match the three-segment `CAPINK1.<payload>.<sig>` structure.
    #[error("malformed license token format")]
    MalformedFormat,
    /// Payload or signature segment was not valid URL-safe base64 without padding.
    #[error("invalid base64 encoding")]
    InvalidBase64,
    /// Decoded payload failed JSON parsing or schema validation.
    #[error("invalid JSON payload: {0}")]
    InvalidPayload(String),
    /// Token `product` claim did not match the expected product identifier.
    #[error("wrong product '{0}'")]
    WrongProduct(String),
    /// Ed25519 signature verification failed.
    #[error("invalid Ed25519 signature")]
    InvalidSignature,
    /// Supplied public key bytes were invalid or wrong length.
    #[error("invalid Ed25519 key")]
    InvalidKey,
    /// Current time exceeded `expires_at_unix` plus `offline_grace_days`.
    #[error("license expired beyond offline grace window")]
    Expired,
    /// Current time preceded `issued_at_unix` beyond allowed clock skew.
    #[error("license token is not valid yet (issued_at_unix is in the future)")]
    NotYetValid,
}

/// Derives the 32-byte Ed25519 public key from a 32-byte private seed.
pub fn public_key_from_seed(seed_32: &[u8; 32]) -> Result<[u8; 32], LicenseError> {
    Ok(ed25519::public_key_from_seed(seed_32))
}

/// Signs a `LicensePayload` into a compact `CAPINK1.<payload_b64>.<sig_b64>` token.
pub fn sign_token(payload: &LicensePayload, seed_32: &[u8; 32]) -> Result<String, LicenseError> {
    let json =
        serde_json::to_vec(payload).map_err(|e| LicenseError::InvalidPayload(e.to_string()))?;
    let payload_b64 = URL_SAFE_NO_PAD.encode(&json);
    let signing_input = format!("{TOKEN_PREFIX}.{payload_b64}");
    let sig = ed25519::sign(seed_32, signing_input.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(sig);
    Ok(format!("{TOKEN_PREFIX}.{payload_b64}.{sig_b64}"))
}

/// Verifies an offline-first CapInk token against a 32-byte Ed25519 public key.
pub fn verify_token(
    token: &str,
    pubkey_32: &[u8; 32],
    now_unix: u64,
) -> Result<VerifiedLicense, LicenseError> {
    if token.len() > 16_384 {
        return Err(LicenseError::MalformedFormat);
    }
    let parts: Vec<&str> = token.trim().split('.').collect();
    if parts.len() != 3 || parts[0] != TOKEN_PREFIX || parts[1].is_empty() || parts[2].len() != 86 {
        return Err(LicenseError::MalformedFormat);
    }

    let payload_b64 = parts[1];
    let mut sig_arr = [0u8; 64];
    URL_SAFE_NO_PAD
        .decode_slice(parts[2], &mut sig_arr)
        .map_err(|_| LicenseError::InvalidBase64)?;

    let signing_input = format!("{TOKEN_PREFIX}.{payload_b64}");
    ed25519::verify_checked(pubkey_32, signing_input.as_bytes(), &sig_arr).map_err(
        |err| match err {
            ed25519::VerifyError::InvalidKey => LicenseError::InvalidKey,
            ed25519::VerifyError::InvalidSignature => LicenseError::InvalidSignature,
        },
    )?;

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| LicenseError::InvalidBase64)?;
    let payload: LicensePayload = serde_json::from_slice(&payload_bytes)
        .map_err(|e| LicenseError::InvalidPayload(e.to_string()))?;

    if payload.product != "capink" {
        return Err(LicenseError::WrongProduct(payload.product));
    }

    if payload.license_id.trim().is_empty() {
        return Err(LicenseError::InvalidPayload(
            "license_id is empty".to_owned(),
        ));
    }
    if payload.holder_hash.trim().is_empty() {
        return Err(LicenseError::InvalidPayload(
            "holder_hash is empty".to_owned(),
        ));
    }
    if payload.channels.is_empty() {
        return Err(LicenseError::InvalidPayload("channels is empty".to_owned()));
    }

    if let Some(exp) = payload.expires_at_unix
        && exp < payload.issued_at_unix
    {
        return Err(LicenseError::InvalidPayload(
            "expires_at_unix precedes issued_at_unix".to_owned(),
        ));
    }

    if now_unix.saturating_add(300) < payload.issued_at_unix {
        return Err(LicenseError::NotYetValid);
    }

    let mut in_grace_period = false;
    if let Some(exp) = payload.expires_at_unix
        && now_unix > exp
    {
        let grace_secs = u64::from(payload.offline_grace_days).saturating_mul(86_400);
        if now_unix <= exp.saturating_add(grace_secs) {
            in_grace_period = true;
        } else {
            return Err(LicenseError::Expired);
        }
    }

    Ok(VerifiedLicense {
        payload,
        in_grace_period,
    })
}

/// Why the production license gate denied a token (#149).
#[derive(Debug, Error, PartialEq, Eq)]
pub enum LicenseGateError {
    /// No license token is configured (empty/blank config value).
    #[error("no license configured")]
    NoLicense,
    /// A token is configured but failed cryptographic/policy verification.
    #[error("license verification failed: {0}")]
    InvalidToken(#[from] LicenseError),
    /// The verified token does not authorize the expected distribution channel.
    #[error("license channel not authorized for this build")]
    ChannelNotAuthorized,
}

/// Production enforcement gate (#149): a Pro feature may only unlock when a
/// token is present, verifies against `pubkey_32` at `now_unix`, and its
/// `channels` include `required_channel`.
///
/// This is the single decision point callers must consult instead of merely
/// displaying the tier: `verify_token` alone never checked the channel, and
/// no production path consulted the tier at all, so the binary ran complete
/// without a license. Missing/forged/expired tokens and channel mismatches
/// fail closed. A verified token inside its offline grace window still
/// passes, flagged via [`VerifiedLicense::in_grace_period`].
pub fn enforce_license_gate(
    token: &str,
    pubkey_32: &[u8; 32],
    now_unix: u64,
    required_channel: LicenseChannel,
) -> Result<VerifiedLicense, LicenseGateError> {
    if token.trim().is_empty() {
        return Err(LicenseGateError::NoLicense);
    }
    let verified = verify_token(token, pubkey_32, now_unix)?;
    if !verified.payload.channels.contains(&required_channel) {
        return Err(LicenseGateError::ChannelNotAuthorized);
    }
    Ok(verified)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_payload(expires_at_unix: Option<u64>) -> LicensePayload {
        LicensePayload {
            license_id: "lic_capink_001".to_owned(),
            holder_hash: "sha256:abc123".to_owned(),
            product: "capink".to_owned(),
            tier: LicenseTier::AllPlatformsBundle,
            channels: vec![LicenseChannel::StripeWeb, LicenseChannel::MicrosoftStore],
            issued_at_unix: 1_700_000_000,
            expires_at_unix,
            offline_grace_days: 14,
        }
    }

    #[test]
    fn perpetual_token_verifies_and_rejects_tampering() {
        let seed = [7u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let token = sign_token(&test_payload(None), &seed).unwrap();

        let verified = verify_token(&token, &pk, 1_800_000_000).unwrap();
        assert!(!verified.in_grace_period);
        assert_eq!(verified.payload.tier, LicenseTier::AllPlatformsBundle);

        let mut tampered = token.clone();
        tampered.replace_range(10..11, if &token[10..11] == "A" { "B" } else { "A" });
        assert_eq!(
            verify_token(&tampered, &pk, 1_800_000_000),
            Err(LicenseError::InvalidSignature)
        );

        let other_pk = public_key_from_seed(&[9u8; 32]).unwrap();
        assert_eq!(
            verify_token(&token, &other_pk, 1_800_000_000),
            Err(LicenseError::InvalidSignature)
        );
    }

    #[test]
    fn offline_grace_window_protects_teachers_then_expires() {
        let seed = [3u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let token = sign_token(&test_payload(Some(1_750_000_000)), &seed).unwrap();

        let grace = verify_token(&token, &pk, 1_750_000_000 + 2 * 86_400).unwrap();
        assert!(grace.in_grace_period);

        assert_eq!(
            verify_token(&token, &pk, 1_750_000_000 + 20 * 86_400),
            Err(LicenseError::Expired)
        );
    }

    #[test]
    fn rejects_malformed_format_and_oversized_tokens() {
        let seed = [7u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let valid_sig = "A".repeat(86);

        assert_eq!(
            verify_token("not-a-token", &pk, 0),
            Err(LicenseError::MalformedFormat)
        );
        assert_eq!(
            verify_token(&format!("CAPINK2.e30.{valid_sig}"), &pk, 0),
            Err(LicenseError::MalformedFormat)
        );
        assert_eq!(
            verify_token(&format!("{TOKEN_PREFIX}..{valid_sig}"), &pk, 0),
            Err(LicenseError::MalformedFormat)
        );
        // Signature part length != 86 must fail before base64 decoding
        assert_eq!(
            verify_token(&format!("{TOKEN_PREFIX}.e30.!!!!"), &pk, 0),
            Err(LicenseError::MalformedFormat)
        );
        assert_eq!(
            verify_token(&format!("{TOKEN_PREFIX}.e30.{}", "A".repeat(85)), &pk, 0),
            Err(LicenseError::MalformedFormat)
        );
        assert_eq!(
            verify_token(&format!("{TOKEN_PREFIX}.e30.{}", "A".repeat(87)), &pk, 0),
            Err(LicenseError::MalformedFormat)
        );

        let oversized = format!("{TOKEN_PREFIX}.{}.{valid_sig}", "A".repeat(16_385));
        assert!(oversized.len() > 16_384);
        assert_eq!(
            verify_token(&oversized, &pk, 0),
            Err(LicenseError::MalformedFormat)
        );
    }

    #[test]
    fn rejects_invalid_base64_and_binds_prefix() {
        let seed = [7u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();

        // 86-char invalid base64 in signature
        let bad_sig_tok = format!("{TOKEN_PREFIX}.e30.{}", "!".repeat(86));
        assert_eq!(
            verify_token(&bad_sig_tok, &pk, 0),
            Err(LicenseError::InvalidBase64)
        );

        // Signature over payload_b64 WITHOUT TOKEN_PREFIX must fail verification
        let json = serde_json::to_vec(&test_payload(None)).unwrap();
        let payload_b64 = URL_SAFE_NO_PAD.encode(&json);
        let raw_sig = ed25519::sign(&seed, payload_b64.as_bytes());
        let unbound_tok = format!(
            "{TOKEN_PREFIX}.{payload_b64}.{}",
            URL_SAFE_NO_PAD.encode(raw_sig)
        );
        assert_eq!(
            verify_token(&unbound_tok, &pk, 1_700_000_001),
            Err(LicenseError::InvalidSignature)
        );

        // Valid signature over invalid base64 payload hits InvalidBase64 on payload decode
        let bad_payload_b64 = "not!valid!base64";
        let signed_bad_payload = format!("{TOKEN_PREFIX}.{bad_payload_b64}");
        let sig = ed25519::sign(&seed, signed_bad_payload.as_bytes());
        let tok = format!("{signed_bad_payload}.{}", URL_SAFE_NO_PAD.encode(sig));
        assert_eq!(verify_token(&tok, &pk, 0), Err(LicenseError::InvalidBase64));
    }

    #[test]
    fn rejects_wrong_product_and_invalid_key() {
        let seed = [13u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let mut wrong_prod = test_payload(None);
        wrong_prod.product = "other-product".to_owned();
        let wrong_tok = sign_token(&wrong_prod, &seed).unwrap();
        assert_eq!(
            verify_token(&wrong_tok, &pk, 1_700_000_001),
            Err(LicenseError::WrongProduct("other-product".to_owned()))
        );

        let valid_tok = sign_token(&test_payload(None), &seed).unwrap();
        let mut identity_pk = [0u8; 32];
        identity_pk[0] = 1;
        assert_eq!(
            verify_token(&valid_tok, &identity_pk, 1_700_000_001),
            Err(LicenseError::InvalidKey)
        );
        assert_eq!(
            verify_token(&valid_tok, &[0xffu8; 32], 1_700_000_001),
            Err(LicenseError::InvalidKey)
        );
    }

    #[test]
    fn exact_expiration_and_grace_boundaries() {
        let seed = [19u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let exp = 1_750_000_000u64;
        let payload = test_payload(Some(exp));
        let grace_secs = u64::from(payload.offline_grace_days) * 86_400;
        let token = sign_token(&payload, &seed).unwrap();

        // now == exp -> valid, not in grace period
        let at_exp = verify_token(&token, &pk, exp).unwrap();
        assert!(!at_exp.in_grace_period);

        // now == exp + 1 -> valid, in grace period
        let just_after_exp = verify_token(&token, &pk, exp + 1).unwrap();
        assert!(just_after_exp.in_grace_period);

        // now == exp + grace -> valid, still in grace period
        let at_grace_end = verify_token(&token, &pk, exp + grace_secs).unwrap();
        assert!(at_grace_end.in_grace_period);

        // now == exp + grace + 1 -> expired
        assert_eq!(
            verify_token(&token, &pk, exp + grace_secs + 1),
            Err(LicenseError::Expired)
        );

        // offline_grace_days == 0 -> valid at exp, expired at exp + 1
        let mut zero_grace = test_payload(Some(exp));
        zero_grace.offline_grace_days = 0;
        let zero_tok = sign_token(&zero_grace, &seed).unwrap();
        assert!(!verify_token(&zero_tok, &pk, exp).unwrap().in_grace_period);
        assert_eq!(
            verify_token(&zero_tok, &pk, exp + 1),
            Err(LicenseError::Expired)
        );
    }

    #[test]
    fn rejects_signed_invalid_json_and_covers_all_tiers_channels() {
        let seed = [23u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();

        for bad_json in [b"{bad".as_slice(), b"{}".as_slice()] {
            let payload_b64 = URL_SAFE_NO_PAD.encode(bad_json);
            let signing_input = format!("{TOKEN_PREFIX}.{payload_b64}");
            let sig = ed25519::sign(&seed, signing_input.as_bytes());
            let tok = format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(sig));
            assert!(
                matches!(
                    verify_token(&tok, &pk, 1_700_000_000),
                    Err(LicenseError::InvalidPayload(_))
                ),
                "expected InvalidPayload for {:?}",
                std::str::from_utf8(bad_json)
            );
        }

        for tier in [
            LicenseTier::Personal,
            LicenseTier::AllPlatformsBundle,
            LicenseTier::Team5Seats,
        ] {
            let mut payload = test_payload(None);
            payload.tier = tier;
            payload.channels = vec![LicenseChannel::StripeWeb];
            let tok = sign_token(&payload, &seed).unwrap();
            let verified = verify_token(&tok, &pk, 1_700_000_001).unwrap();
            assert_eq!(verified.payload, payload);
            assert!(!verified.in_grace_period);
        }

        for channel in [
            LicenseChannel::StripeWeb,
            LicenseChannel::MicrosoftStore,
            LicenseChannel::AppleAppStore,
            LicenseChannel::GooglePlay,
            LicenseChannel::OpenSourceSelfBuild,
        ] {
            let mut payload = test_payload(None);
            payload.channels = vec![channel];
            let tok = sign_token(&payload, &seed).unwrap();
            let verified = verify_token(&tok, &pk, 1_700_000_001).unwrap();
            assert_eq!(verified.payload, payload);
            assert!(!verified.in_grace_period);
        }
    }

    #[test]
    fn handles_whitespace_4_parts_noncanonical_b64_and_u64_max_grace() {
        let seed = [29u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let payload = test_payload(None);
        let tok = sign_token(&payload, &seed).unwrap();

        let padded = format!("  {tok}\r\n");
        let verified = verify_token(&padded, &pk, 1_700_000_001).unwrap();
        assert_eq!(verified.payload, payload);
        assert!(!verified.in_grace_period);

        let four_parts = format!("{tok}.extra");
        assert_eq!(
            verify_token(&four_parts, &pk, 1_700_000_001),
            Err(LicenseError::MalformedFormat)
        );

        let noncanonical_sig = format!("{}B", "A".repeat(85));
        assert_eq!(noncanonical_sig.len(), 86);
        let bad_b64_tok = format!("{TOKEN_PREFIX}.e30.{noncanonical_sig}");
        assert_eq!(
            verify_token(&bad_b64_tok, &pk, 0),
            Err(LicenseError::InvalidBase64)
        );

        let mut max_grace = test_payload(Some(u64::MAX - 5));
        max_grace.offline_grace_days = u32::MAX;
        let max_tok = sign_token(&max_grace, &seed).unwrap();
        let verified_max = verify_token(&max_tok, &pk, u64::MAX).unwrap();
        assert!(verified_max.in_grace_period);
        assert_eq!(verified_max.payload, max_grace);
    }

    #[test]
    fn rejects_expires_before_issued_at() {
        let seed = [37u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();

        let mut payload = test_payload(Some(1_699_999_999));
        payload.issued_at_unix = 1_700_000_000;
        let tok = sign_token(&payload, &seed).unwrap();

        for now in [1_699_999_000, 1_699_999_999, 1_700_000_000, 1_800_000_000] {
            assert!(
                matches!(
                    verify_token(&tok, &pk, now),
                    Err(LicenseError::InvalidPayload(_))
                ),
                "expected InvalidPayload at now={now}"
            );
        }

        // Exact equality (expires_at_unix == issued_at_unix) is valid at issued_at_unix
        let eq_payload = test_payload(Some(1_700_000_000));
        let eq_tok = sign_token(&eq_payload, &seed).unwrap();
        let verified = verify_token(&eq_tok, &pk, 1_700_000_000).unwrap();
        assert!(!verified.in_grace_period);
    }

    #[test]
    fn rejects_future_issued_at_beyond_clock_skew() {
        let seed = [43u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let payload = test_payload(None);
        let issued_at = payload.issued_at_unix;
        let tok = sign_token(&payload, &seed).unwrap();

        // Beyond 300s clock skew -> NotYetValid
        assert_eq!(
            verify_token(&tok, &pk, issued_at - 301),
            Err(LicenseError::NotYetValid)
        );
        assert_eq!(verify_token(&tok, &pk, 0), Err(LicenseError::NotYetValid));

        // Exact 300s clock-skew boundary (now_unix + 300 == issued_at_unix) -> allowed
        let at_skew_limit = verify_token(&tok, &pk, issued_at - 300).unwrap();
        assert!(!at_skew_limit.in_grace_period);
        assert_eq!(at_skew_limit.payload, payload);

        // Strictly within 300s clock skew (issued_at - 299, where now_unix + 300 > issued_at_unix) -> allowed
        let within_skew = verify_token(&tok, &pk, issued_at - 299).unwrap();
        assert!(!within_skew.in_grace_period);

        // saturating_add(300) at u64::MAX must not overflow
        let at_max = verify_token(&tok, &pk, u64::MAX).unwrap();
        assert!(!at_max.in_grace_period);
    }
    fn sign_raw_json(json: &serde_json::Value, seed: &[u8; 32]) -> String {
        let payload_b64 = URL_SAFE_NO_PAD.encode(serde_json::to_vec(json).unwrap());
        let signing_input = format!("{TOKEN_PREFIX}.{payload_b64}");
        let sig = ed25519::sign(seed, signing_input.as_bytes());
        format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(sig))
    }

    #[test]
    fn rejects_signed_but_semantically_empty_payloads() {
        let seed = [21u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let now = 1_800_000_000;

        let mut no_channels = test_payload(None);
        no_channels.channels.clear();
        let tok = sign_token(&no_channels, &seed).unwrap();
        assert!(matches!(
            verify_token(&tok, &pk, now),
            Err(LicenseError::InvalidPayload(_))
        ));

        let mut no_id = test_payload(None);
        no_id.license_id = "  ".to_owned();
        let tok = sign_token(&no_id, &seed).unwrap();
        assert!(matches!(
            verify_token(&tok, &pk, now),
            Err(LicenseError::InvalidPayload(_))
        ));

        let mut no_holder = test_payload(None);
        no_holder.holder_hash = String::new();
        let tok = sign_token(&no_holder, &seed).unwrap();
        assert!(matches!(
            verify_token(&tok, &pk, now),
            Err(LicenseError::InvalidPayload(_))
        ));

        // Unknown tier is rejected by the closed enum.
        let mut raw = serde_json::to_value(test_payload(None)).unwrap();
        raw["tier"] = serde_json::json!("Enterprise");
        let tok = sign_raw_json(&raw, &seed);
        assert!(matches!(
            verify_token(&tok, &pk, now),
            Err(LicenseError::InvalidPayload(_))
        ));
    }

    #[test]
    fn rejects_unknown_payload_fields() {
        let seed = [22u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let mut raw = serde_json::to_value(test_payload(None)).unwrap();
        raw["machine_id"] = serde_json::json!("abc");
        let tok = sign_raw_json(&raw, &seed);
        assert!(matches!(
            verify_token(&tok, &pk, 1_800_000_000),
            Err(LicenseError::InvalidPayload(_))
        ));
        // Control: the same payload without the extra field verifies.
        let ok = sign_raw_json(&serde_json::to_value(test_payload(None)).unwrap(), &seed);
        verify_token(&ok, &pk, 1_800_000_000).unwrap();
    }

    // --- #149: production enforcement gate ---

    #[test]
    fn enforce_gate_denies_missing_forged_expired_and_wrong_channel() {
        let seed = [51u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let now = 1_800_000_000;

        // No token at all: no Pro, ever.
        assert_eq!(
            enforce_license_gate("", &pk, now, LicenseChannel::StripeWeb),
            Err(LicenseGateError::NoLicense)
        );
        assert_eq!(
            enforce_license_gate("   ", &pk, now, LicenseChannel::StripeWeb),
            Err(LicenseGateError::NoLicense)
        );

        // Self-signed with an attacker seed: signature failure, fail closed.
        let forged = sign_token(&test_payload(None), &[52u8; 32]).unwrap();
        assert_eq!(
            enforce_license_gate(&forged, &pk, now, LicenseChannel::StripeWeb),
            Err(LicenseGateError::InvalidToken(
                LicenseError::InvalidSignature
            ))
        );

        // Verified but for a different channel: tier/channel must gate.
        let mut payload = test_payload(None);
        payload.channels = vec![LicenseChannel::GooglePlay];
        let tok = sign_token(&payload, &seed).unwrap();
        assert_eq!(
            enforce_license_gate(&tok, &pk, now, LicenseChannel::StripeWeb),
            Err(LicenseGateError::ChannelNotAuthorized)
        );

        // Expired beyond grace: denied (verify_token already enforces).
        let mut payload = test_payload(Some(1_700_000_000));
        payload.offline_grace_days = 0;
        let tok = sign_token(&payload, &seed).unwrap();
        assert_eq!(
            enforce_license_gate(&tok, &pk, now, LicenseChannel::StripeWeb),
            Err(LicenseGateError::InvalidToken(LicenseError::Expired))
        );
    }

    #[test]
    fn enforce_gate_allows_verified_token_with_matching_channel() {
        let seed = [53u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let now = 1_800_000_000;

        // Every tier passes when the channel matches: tiers differ only in
        // seats/bundle scope, not in whether Pro features unlock.
        for tier in [
            LicenseTier::Personal,
            LicenseTier::AllPlatformsBundle,
            LicenseTier::Team5Seats,
        ] {
            let mut payload = test_payload(None);
            payload.tier = tier;
            let tok = sign_token(&payload, &seed).unwrap();
            let granted = enforce_license_gate(&tok, &pk, now, LicenseChannel::StripeWeb)
                .unwrap_or_else(|e| panic!("tier {tier:?} should pass the gate: {e:?}"));
            assert_eq!(granted.payload.tier, tier);
            assert!(
                granted
                    .payload
                    .channels
                    .contains(&LicenseChannel::StripeWeb)
            );
        }

        // Inside the offline grace window the gate still grants, flagged.
        let mut payload = test_payload(Some(now - 86_400));
        payload.offline_grace_days = 14;
        let tok = sign_token(&payload, &seed).unwrap();
        let granted = enforce_license_gate(&tok, &pk, now, LicenseChannel::StripeWeb).unwrap();
        assert!(granted.in_grace_period);
    }
}
