//! Account license badge resolution shared by the Windows tray/overlay.
//!
//! `config.json` is user-editable, so a badge is only allowed to show Pro after
//! `capink_license::verify_token` succeeds against the build-embedded Ed25519 public key
//! (`CAPINK_EMBEDDED_LICENSE_PUBKEY_HEX`), mirroring `build_account_status_report` in
//! `apps/desktop/src/main.rs`. Missing keys, unverified tokens, and expired tokens fail closed.

use capink_core::{AccountLicenseBadge, AccountLicenseConfig, AppConfig};
use capink_license::{parse_hex_32, verify_token};
use std::path::Path;

/// Computes the tray badge from `account` against `embedded_pubkey_hex` at `now_unix`.
///
/// - No configured token: `OssManual`.
/// - No embedded key (or empty/blank key): `OssManual` (fallback, never Pro).
/// - Failed verification (self-signed, tampered, malformed, wrong product, expired past grace,
///   malformed key): `Invalid`.
/// - Verified token: `ProGrace` inside the offline grace window, else `ProAutoUpdate`.
pub fn resolve_account_badge(
    account: &AccountLicenseConfig,
    embedded_pubkey_hex: Option<&str>,
    now_unix: u64,
) -> AccountLicenseBadge {
    let token = account.license_token.trim();
    if token.is_empty() {
        return AccountLicenseBadge::OssManual;
    }
    let Some(pk_hex) = embedded_pubkey_hex.map(str::trim).filter(|s| !s.is_empty()) else {
        // No public key to verify against: never trust the unverified config token.
        return account.fallback_badge();
    };
    match parse_hex_32(pk_hex)
        .ok()
        .and_then(|pk| verify_token(token, &pk, now_unix).ok())
    {
        Some(verified) if verified.in_grace_period => AccountLicenseBadge::ProGrace,
        Some(_) => AccountLicenseBadge::ProAutoUpdate,
        None => AccountLicenseBadge::Invalid,
    }
}

/// Observes `wall_unix` into the anti-rollback `last_seen_unix` floor, resolves the badge at the
/// effective (`max(wall_unix, last_seen_unix)`) time, and best-effort persists the advanced floor.
///
/// Persistence is a locked merge of only `account.last_seen_unix`, so concurrent settings writes
/// from the overlay/toolbar/settings window are preserved. Failures to persist never panic and
/// never change the computed badge.
pub fn refresh_account_badge(
    account: &mut AccountLicenseConfig,
    embedded_pubkey_hex: Option<&str>,
    wall_unix: u64,
    config_path: Option<&Path>,
) -> AccountLicenseBadge {
    let previous_seen = account.last_seen_unix;
    let now_unix = account.observe_time(wall_unix);
    let badge = resolve_account_badge(account, embedded_pubkey_hex, now_unix);
    if now_unix > previous_seen
        && let Some(path) = config_path
    {
        let _ = AppConfig::update_locked(path, |cfg| {
            cfg.account.observe_time(now_unix);
        });
    }
    badge
}

#[cfg(test)]
mod tests {
    use super::*;
    use capink_core::{ToolbarTheme, UpdateChannel};
    use capink_license::{
        LicenseChannel, LicensePayload, LicenseTier, public_key_from_seed, sign_token,
    };
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn hex(bytes: &[u8; 32]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn test_payload(expires_at_unix: Option<u64>, offline_grace_days: u32) -> LicensePayload {
        LicensePayload {
            license_id: "lic_tray_badge_137".to_owned(),
            holder_hash: "sha256:test".to_owned(),
            product: "capink".to_owned(),
            tier: LicenseTier::Personal,
            channels: vec![LicenseChannel::StripeWeb],
            issued_at_unix: 1_700_000_000,
            expires_at_unix,
            offline_grace_days,
        }
    }

    fn temp_config_path(tag: &str) -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "capink_account_badge_{tag}_{}_{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("config.json")
    }

    #[test]
    fn valid_token_signed_by_embedded_key_yields_pro_auto_update() {
        let seed = [11u8; 32];
        let pk_hex = hex(&public_key_from_seed(&seed).unwrap());
        let account = AccountLicenseConfig {
            license_token: sign_token(&test_payload(None, 14), &seed).unwrap(),
            update_channel: UpdateChannel::ProAutoUpdate,
            ..Default::default()
        };
        assert_eq!(
            resolve_account_badge(&account, Some(&pk_hex), 1_760_000_000),
            AccountLicenseBadge::ProAutoUpdate
        );

        // Same as build_account_status_report: grace window -> ProGrace, past it -> Invalid.
        let exp = 1_750_000_000u64;
        let expiring = AccountLicenseConfig {
            license_token: sign_token(&test_payload(Some(exp), 14), &seed).unwrap(),
            ..Default::default()
        };
        assert_eq!(
            resolve_account_badge(&expiring, Some(&pk_hex), exp + 86_400),
            AccountLicenseBadge::ProGrace
        );
        assert_eq!(
            resolve_account_badge(&expiring, Some(&pk_hex), exp + 15 * 86_400),
            AccountLicenseBadge::Invalid
        );
    }

    #[test]
    fn self_signed_token_yields_invalid() {
        let trusted_seed = [12u8; 32];
        let trusted_pk_hex = hex(&public_key_from_seed(&trusted_seed).unwrap());
        let attacker_seed = [13u8; 32];
        // A forged config hint must not matter: only cryptographic verification does.
        let account = AccountLicenseConfig {
            license_token: sign_token(&test_payload(None, 14), &attacker_seed).unwrap(),
            update_channel: UpdateChannel::ProAutoUpdate,
            ..Default::default()
        };
        assert_eq!(
            resolve_account_badge(&account, Some(&trusted_pk_hex), 1_760_000_000),
            AccountLicenseBadge::Invalid
        );
    }

    #[test]
    fn missing_or_empty_key_and_malformed_or_empty_token_fail_closed() {
        let seed = [14u8; 32];
        let pk_hex = hex(&public_key_from_seed(&seed).unwrap());
        let empty = AccountLicenseConfig::default();
        assert_eq!(
            resolve_account_badge(&empty, Some(&pk_hex), 1_760_000_000),
            AccountLicenseBadge::OssManual
        );
        let account = AccountLicenseConfig {
            license_token: sign_token(&test_payload(None, 14), &seed).unwrap(),
            ..Default::default()
        };
        assert_eq!(
            resolve_account_badge(&account, None, 1_760_000_000),
            AccountLicenseBadge::OssManual
        );
        assert_eq!(
            resolve_account_badge(&account, Some(""), 1_760_000_000),
            AccountLicenseBadge::OssManual
        );
        assert_eq!(
            resolve_account_badge(&account, Some("   "), 1_760_000_000),
            AccountLicenseBadge::OssManual
        );
        assert_eq!(
            resolve_account_badge(&account, Some("not-a-key"), 1_760_000_000),
            AccountLicenseBadge::Invalid
        );
        assert_eq!(
            resolve_account_badge(&account, Some(&"zz".repeat(32)), 1_760_000_000),
            AccountLicenseBadge::Invalid
        );
    }

    #[test]
    fn embedded_build_key_path_fails_closed_for_self_signed_token() {
        let attacker_seed = [16u8; 32];
        let account = AccountLicenseConfig {
            license_token: sign_token(&test_payload(None, 14), &attacker_seed).unwrap(),
            ..Default::default()
        };
        let embedded = capink_license::EMBEDDED_LICENSE_PUBKEY_HEX;
        let has_key = embedded.map(str::trim).is_some_and(|key| !key.is_empty());
        let expected = if has_key {
            AccountLicenseBadge::Invalid
        } else {
            AccountLicenseBadge::OssManual
        };
        assert_eq!(
            resolve_account_badge(&account, embedded, 1_760_000_000),
            expected
        );
    }

    #[test]
    fn refresh_account_badge_observes_time_and_persists_last_seen_without_clobbering_config() {
        let seed = [15u8; 32];
        let pk_hex = hex(&public_key_from_seed(&seed).unwrap());
        let exp = 1_750_000_000u64;
        let token = sign_token(&test_payload(Some(exp), 14), &seed).unwrap();
        let path = temp_config_path("persist");
        let mut cfg = AppConfig::default();
        cfg.toolbar.theme = ToolbarTheme::Light;
        cfg.account.last_seen_unix = 1_700_000_000;
        cfg.account.license_token = token.clone();
        cfg.save_atomic(&path).unwrap();

        let mut account = cfg.account.clone();
        // Active license: ProAutoUpdate and floor advanced via locked merge.
        assert_eq!(
            refresh_account_badge(&mut account, Some(&pk_hex), exp - 10, Some(&path)),
            AccountLicenseBadge::ProAutoUpdate
        );
        assert_eq!(account.last_seen_unix, exp - 10);
        let reloaded = AppConfig::load_or_default(&path);
        assert_eq!(reloaded.account.last_seen_unix, exp - 10);
        assert!(reloaded.account.license_token == token);
        assert_eq!(reloaded.toolbar.theme, ToolbarTheme::Light);

        // Time jumps past expiry + grace: Invalid and new floor persisted.
        let late = exp + 20 * 86_400;
        assert_eq!(
            refresh_account_badge(&mut account, Some(&pk_hex), late, Some(&path)),
            AccountLicenseBadge::Invalid
        );
        assert_eq!(
            AppConfig::load_or_default(&path).account.last_seen_unix,
            late
        );

        // Rolled-back system clock: observe_time returns the floor, never lowers it, badge stays
        // Invalid instead of reviving the expired license.
        assert_eq!(
            refresh_account_badge(&mut account, Some(&pk_hex), exp - 10, Some(&path)),
            AccountLicenseBadge::Invalid
        );
        assert_eq!(account.last_seen_unix, late);
        assert_eq!(
            AppConfig::load_or_default(&path).account.last_seen_unix,
            late
        );

        // Without a config path the floor is still observed in memory only.
        let mut memory_only = AccountLicenseConfig {
            license_token: token,
            ..Default::default()
        };
        assert_eq!(
            refresh_account_badge(&mut memory_only, Some(&pk_hex), exp - 10, None),
            AccountLicenseBadge::ProAutoUpdate
        );
        assert_eq!(memory_only.last_seen_unix, exp - 10);

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
