#![forbid(unsafe_code)]
//! Offline-first pure-Rust Ed25519 license token validation (`CAPINK1.<payload_b64>.<sig_b64>`).

mod ed25519;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const TOKEN_PREFIX: &str = "CAPINK1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LicenseChannel {
    StripeWeb,
    MicrosoftStore,
    AppleAppStore,
    GooglePlay,
    OpenSourceSelfBuild,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LicenseTier {
    Personal,
    AllPlatformsBundle,
    Team5Seats,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LicensePayload {
    pub license_id: String,
    pub holder_hash: String,
    pub product: String,
    pub tier: LicenseTier,
    pub channels: Vec<LicenseChannel>,
    pub issued_at_unix: u64,
    pub expires_at_unix: Option<u64>,
    pub offline_grace_days: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedLicense {
    pub payload: LicensePayload,
    pub in_grace_period: bool,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum LicenseError {
    #[error("malformed license token format")]
    MalformedFormat,
    #[error("invalid base64 encoding")]
    InvalidBase64,
    #[error("invalid JSON payload: {0}")]
    InvalidPayload(String),
    #[error("wrong product '{0}'")]
    WrongProduct(String),
    #[error("invalid Ed25519 signature")]
    InvalidSignature,
    #[error("invalid Ed25519 key")]
    InvalidKey,
    #[error("license expired beyond offline grace window")]
    Expired,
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
    let sig = ed25519::sign(seed_32, payload_b64.as_bytes());
    let sig_b64 = URL_SAFE_NO_PAD.encode(sig);
    Ok(format!("{TOKEN_PREFIX}.{payload_b64}.{sig_b64}"))
}

/// Verifies an offline-first CapInk token against a 32-byte Ed25519 public key.
pub fn verify_token(
    token: &str,
    pubkey_32: &[u8; 32],
    now_unix: u64,
) -> Result<VerifiedLicense, LicenseError> {
    let parts: Vec<&str> = token.trim().split('.').collect();
    if parts.len() != 3 || parts[0] != TOKEN_PREFIX {
        return Err(LicenseError::MalformedFormat);
    }

    let payload_b64 = parts[1];
    let sig_bytes = URL_SAFE_NO_PAD
        .decode(parts[2])
        .map_err(|_| LicenseError::InvalidBase64)?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| LicenseError::InvalidSignature)?;

    if !ed25519::verify(pubkey_32, payload_b64.as_bytes(), &sig_arr) {
        return Err(LicenseError::InvalidSignature);
    }

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(payload_b64)
        .map_err(|_| LicenseError::InvalidBase64)?;
    let payload: LicensePayload = serde_json::from_slice(&payload_bytes)
        .map_err(|e| LicenseError::InvalidPayload(e.to_string()))?;

    if payload.product != "capink" {
        return Err(LicenseError::WrongProduct(payload.product));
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
}
