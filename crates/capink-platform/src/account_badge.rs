//! License activation and badge resolution shared by the CLI and the Windows tray/settings.
//!
//! `config.json` is user-editable, so a badge is only allowed to show Pro after
//! `capink_license::verify_token` succeeds against the build-embedded Ed25519 public key
//! (`CAPINK_EMBEDDED_LICENSE_PUBKEY_HEX`), mirroring `build_account_status_report` in
//! `apps/desktop/src/main.rs`. Missing keys, unverified tokens, and expired tokens fail closed.

use crate::token_store::{open_token, reseal, seal_token};
use capink_core::UpdateChannel;
use capink_core::{AccountLicenseBadge, AccountLicenseConfig, AppConfig};
use capink_license::{
    LicenseChannel, LicenseError, LicenseGateError, VerifiedLicense, enforce_license_gate,
    parse_hex_32, verify_token,
};
use std::path::Path;

/// Verifies `token` and records it in `account` and in the config at `config_path`. Only the
/// license fields are merged, so the settings of a running overlay are kept. On any error
/// nothing is written.
pub fn activate_license(
    config_path: &Path,
    account: &mut AccountLicenseConfig,
    token: &str,
    email: Option<&str>,
    pubkey_hex: &str,
    now_unix: u64,
) -> Result<VerifiedLicense, String> {
    activate_with(
        config_path,
        account,
        token,
        email,
        pubkey_hex,
        now_unix,
        seal_token,
    )
}

fn activate_with(
    config_path: &Path,
    account: &mut AccountLicenseConfig,
    token: &str,
    email: Option<&str>,
    pubkey_hex: &str,
    now_unix: u64,
    seal: fn(&str) -> Option<String>,
) -> Result<VerifiedLicense, String> {
    let token = token.trim();
    let pk = parse_hex_32(pubkey_hex).map_err(|e| format!("invalid --pubkey-hex: {e}"))?;
    let verified = verify_token(token, &pk, now_unix)
        .map_err(|e| format!("license verification failed: {e}"))?;
    account.license_token =
        seal(token).ok_or("could not protect the license token; nothing was saved")?;
    if let Some(email) = email {
        account.email = email.trim().to_owned();
    }
    account.update_channel = UpdateChannel::ProAutoUpdate;
    account.auto_check_updates = true;
    account.sanitize();
    AppConfig::update_locked(config_path, |cfg| {
        cfg.account.license_token.clone_from(&account.license_token);
        cfg.account.email.clone_from(&account.email);
        cfg.account.update_channel = account.update_channel;
        cfg.account.auto_check_updates = account.auto_check_updates;
        cfg.account.observe_time(account.last_seen_unix);
    })
    .map_err(|e| e.to_string())?;
    Ok(verified)
}

/// Computes the tray badge from `account` against `embedded_pubkey_hex` at `now_unix`.
///
/// - No configured token: `OssManual`.
/// - No embedded key (or empty/blank key): `OssManual` (fallback, never Pro).
/// - Failed verification (self-signed, tampered, malformed, wrong product, expired past grace,
///   malformed key) or a stored token this user cannot open: `Invalid`.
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
        .and_then(|pk| verify_token(&open_token(token)?, &pk, now_unix).ok())
    {
        Some(verified) if verified.in_grace_period => AccountLicenseBadge::ProGrace,
        Some(_) => AccountLicenseBadge::ProAutoUpdate,
        None => AccountLicenseBadge::Invalid,
    }
}

/// Outcome of the startup license enforcement gate (#149).
#[derive(Debug, PartialEq, Eq)]
pub enum StartupLicenseVerdict {
    /// No token configured: plain OSS/manual mode, config untouched.
    NoLicense,
    /// Token verified for the expected channel; Pro granted (grace flagged inside).
    Granted(VerifiedLicense),
    /// Token configured but denied; the account was degraded to ManualOss.
    Denied(LicenseGateError),
}

/// Degrades `account` to OSS/manual in memory and, when `persist` is set,
/// on disk — but only if the token on disk is still the one evaluated
/// (`expected_stored`; `""` for the no-token case), so a concurrent valid
/// activation is never clobbered. Returns whether the account was degraded.
fn degrade_to_manual(
    config_path: &Path,
    account: &mut AccountLicenseConfig,
    expected_stored: &str,
    persist: bool,
) -> bool {
    if account.update_channel == UpdateChannel::ManualOss && !account.auto_check_updates {
        return false;
    }
    account.update_channel = UpdateChannel::ManualOss;
    account.auto_check_updates = false;
    if persist {
        let expected = expected_stored.to_owned();
        let _ = AppConfig::update_locked(config_path, |cfg| {
            if cfg.account.license_token.trim() == expected {
                cfg.account.update_channel = UpdateChannel::ManualOss;
                cfg.account.auto_check_updates = false;
            }
        });
    }
    true
}

/// Enforces the license at application startup (#149).
///
/// Until now verification only fed a display badge: the interactive app
/// started complete without any license, and a hand-edited `config.json`
/// could keep `ProAutoUpdate` forever. This gate is the production decision
/// point: with a token configured it runs
/// [`capink_license::enforce_license_gate`] against the embedded key;
/// on a real rejection (bad signature, expired, wrong channel) it forces
/// `ManualOss` + `auto_check_updates = false` in memory and persists only
/// those two fields via a locked merge guarded by the evaluated token, so a
/// concurrent valid activation is never clobbered (the token itself is kept
/// so the operator can inspect/replace it). With no token it still strips a
/// residual hand-edited `ProAutoUpdate`. Environment failures (no embedded
/// key, unopenable sealed token) deny in memory only — a transient build/env
/// problem must not permanently degrade a legitimate Pro account on disk.
/// Persistence failures never panic; the in-memory degradation still applies.
pub fn enforce_startup_license(
    config_path: &Path,
    account: &mut AccountLicenseConfig,
    embedded_pubkey_hex: Option<&str>,
    now_unix: u64,
    required_channel: LicenseChannel,
) -> StartupLicenseVerdict {
    let stored = account.license_token.trim().to_owned();
    if stored.is_empty() {
        // No token: OSS verdict, but strip any residual ProAutoUpdate left
        // by hand-editing config.json (legit OSS users are already ManualOss
        // with auto-check off, so this stays a no-op write-free path).
        degrade_to_manual(config_path, account, "", true);
        return StartupLicenseVerdict::NoLicense;
    }
    // (verdict, persist_degradation): only a real token rejection persists;
    // missing/malformed key or an unopenable sealed token denies in memory.
    let (verdict, persist) =
        match embedded_pubkey_hex.map(str::trim).filter(|s| !s.is_empty()) {
            Some(pk_hex) => match parse_hex_32(pk_hex) {
                Ok(pk) => match open_token(&stored) {
                    Some(opened) => {
                        (enforce_license_gate(&opened, &pk, now_unix, required_channel), true)
                    }
                    None => (
                        Err(LicenseGateError::InvalidToken(LicenseError::MalformedFormat)),
                        false,
                    ),
                },
                Err(_) => (
                    Err(LicenseGateError::InvalidToken(LicenseError::InvalidKey)),
                    false,
                ),
            },
            None => (
                Err(LicenseGateError::InvalidToken(LicenseError::InvalidKey)),
                false,
            ),
        };
    match verdict {
        Ok(granted) => StartupLicenseVerdict::Granted(granted),
        Err(err) => {
            degrade_to_manual(config_path, account, &stored, persist);
            StartupLicenseVerdict::Denied(err)
        }
    }
}

/// Observes `wall_unix` into the anti-rollback `last_seen_unix` floor, resolves the badge at the
/// effective (`max(wall_unix, last_seen_unix)`) time, and best-effort persists the advanced floor.
/// A token that an earlier version stored in the clear is sealed in the same write.
///
/// Persistence is a locked merge of only those two account fields, so concurrent settings writes
/// from the overlay/toolbar/settings window are preserved. Failures to persist never panic and
/// never change the computed badge.
pub fn refresh_account_badge(
    account: &mut AccountLicenseConfig,
    embedded_pubkey_hex: Option<&str>,
    wall_unix: u64,
    config_path: Option<&Path>,
) -> AccountLicenseBadge {
    refresh_with(
        account,
        embedded_pubkey_hex,
        wall_unix,
        config_path,
        seal_token,
    )
}

fn refresh_with(
    account: &mut AccountLicenseConfig,
    embedded_pubkey_hex: Option<&str>,
    wall_unix: u64,
    config_path: Option<&Path>,
    seal: fn(&str) -> Option<String>,
) -> AccountLicenseBadge {
    let previous_seen = account.last_seen_unix;
    let now_unix = account.observe_time(wall_unix);
    let badge = resolve_account_badge(account, embedded_pubkey_hex, now_unix);
    let sealed = reseal(&account.license_token, seal);
    if (now_unix > previous_seen || sealed.is_some())
        && let Some(path) = config_path
    {
        let clear = account.license_token.clone();
        let _ = AppConfig::update_locked(path, |cfg| {
            cfg.account.observe_time(now_unix);
            // Only the value that was read: a token written meanwhile stays as it is.
            if let Some(sealed) = &sealed
                && cfg.account.license_token == clear
            {
                cfg.account.license_token.clone_from(sealed);
            }
        });
    }
    if let Some(sealed) = sealed {
        account.license_token = sealed;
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
        let stored = &reloaded.account.license_token;
        assert!(crate::token_store::open_token(stored).as_deref() == Some(token.as_str()));
        // Windows seals the clear token of an earlier version on this same refresh.
        assert_eq!(*stored != token, cfg!(windows));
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

    #[test]
    fn refresh_seals_a_token_stored_in_the_clear() {
        let path = temp_config_path("reseal");
        let mut cfg = AppConfig::default();
        cfg.account.license_token = "CAPINK1.legacy.token".to_owned();
        cfg.account.last_seen_unix = 2_000;
        cfg.save_atomic(&path).unwrap();

        let mut account = cfg.account.clone();
        // The clock did not advance: sealing alone must be enough to write.
        refresh_with(&mut account, None, 1_000, Some(&path), |_| {
            Some("dpapi:abcd".to_owned())
        });

        assert_eq!(account.license_token, "dpapi:abcd");
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("CAPINK1.legacy.token"), "{raw}");
        assert_eq!(
            AppConfig::load_or_default(&path).account.license_token,
            "dpapi:abcd"
        );
        // Where nothing seals the token, only the owner can read the file.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn activation_records_the_license_and_keeps_other_settings() {
        let seed = [41u8; 32];
        let pk_hex: String = public_key_from_seed(&seed)
            .unwrap()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let token = sign_token(&test_payload(None, 14), &seed).unwrap();
        let path = temp_config_path("activate");
        let mut on_disk = AppConfig::default();
        on_disk.tools.base_pen_width_dip = 9.5;
        on_disk.save_atomic(&path).unwrap();

        let mut account = AccountLicenseConfig::default();
        // As pasted from a mail: surrounded by blank space.
        let pasted = format!("  {token}\r\n");
        activate_license(&path, &mut account, &pasted, None, &pk_hex, 1_760_000_000).unwrap();

        let saved = AppConfig::load_or_default(&path);
        assert_eq!(saved.tools.base_pen_width_dip, 9.5);
        assert_eq!(saved.account.update_channel, UpdateChannel::ProAutoUpdate);
        assert!(saved.account.auto_check_updates);
        assert_eq!(
            open_token(&saved.account.license_token).as_deref(),
            Some(token.as_str())
        );
        assert_eq!(saved.account, account);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn activation_saves_nothing_when_the_token_cannot_be_sealed() {
        let seed = [43u8; 32];
        let pk_hex = hex(&public_key_from_seed(&seed).unwrap());
        let token = sign_token(&test_payload(None, 14), &seed).unwrap();
        let path = temp_config_path("unsealable");
        let activate = |account: &mut AccountLicenseConfig| {
            activate_with(
                &path,
                account,
                &token,
                Some("buyer@example.test"),
                &pk_hex,
                1_760_000_000,
                |_| None,
            )
        };
        let mut account = AccountLicenseConfig::default();

        assert!(activate(&mut account).is_err());
        assert_eq!(account, AccountLicenseConfig::default());
        assert!(!path.exists());

        let mut on_disk = AppConfig::default();
        on_disk.account.license_token = "dpapi:previous".to_owned();
        on_disk.save_atomic(&path).unwrap();
        let before = std::fs::read(&path).unwrap();
        let mut account = on_disk.account.clone();

        assert!(activate(&mut account).is_err());
        assert_eq!(account, on_disk.account);
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn refresh_keeps_a_token_written_meanwhile() {
        let path = temp_config_path("meanwhile");
        let mut cfg = AppConfig::default();
        cfg.account.license_token = "CAPINK1.newer.token".to_owned();
        cfg.save_atomic(&path).unwrap();
        // Read before another process activated the newer token.
        let mut account = AccountLicenseConfig {
            license_token: "CAPINK1.older.token".to_owned(),
            ..Default::default()
        };

        refresh_with(&mut account, None, 1_000, Some(&path), |_| {
            Some("dpapi:older".to_owned())
        });

        let saved = AppConfig::load_or_default(&path).account;
        assert_eq!(saved.license_token, "CAPINK1.newer.token");
        assert_eq!(saved.last_seen_unix, 1_000, "the write itself happened");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_rejected_token_writes_nothing() {
        let path = temp_config_path("reject");
        let pk_hex: String = public_key_from_seed(&[41u8; 32])
            .unwrap()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let forged = sign_token(&test_payload(None, 14), &[42u8; 32]).unwrap();
        let mut account = AccountLicenseConfig::default();

        let err = activate_license(&path, &mut account, &forged, None, &pk_hex, 1_760_000_000);

        assert!(err.is_err());
        assert_eq!(account, AccountLicenseConfig::default());
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    // --- #149: startup enforcement gate ---

    #[test]
    fn startup_enforcement_degrades_invalid_token_and_keeps_valid_one() {
        let seed = [61u8; 32];
        let pk_hex = hex(&public_key_from_seed(&seed).unwrap());
        let now = 1_760_000_000;
        let path = temp_config_path("startup_gate");

        // Forged token + hand-edited Pro channel: must degrade to ManualOss
        // in memory AND on disk, and report the denial reason.
        let forged = sign_token(&test_payload(None, 14), &[62u8; 32]).unwrap();
        let mut on_disk = AppConfig::default();
        on_disk.account.license_token = forged.clone();
        on_disk.account.update_channel = UpdateChannel::ProAutoUpdate;
        on_disk.account.auto_check_updates = true;
        on_disk.save_atomic(&path).unwrap();

        let mut account = on_disk.account.clone();
        let verdict = enforce_startup_license(
            &path,
            &mut account,
            Some(&pk_hex),
            now,
            LicenseChannel::StripeWeb,
        );
        assert_eq!(
            verdict,
            StartupLicenseVerdict::Denied(LicenseGateError::InvalidToken(
                capink_license::LicenseError::InvalidSignature
            ))
        );
        assert_eq!(account.update_channel, UpdateChannel::ManualOss);
        assert!(!account.auto_check_updates);
        let reloaded = AppConfig::load_or_default(&path);
        assert_eq!(reloaded.account.update_channel, UpdateChannel::ManualOss);
        assert!(!reloaded.account.auto_check_updates);
        // The token itself is kept (operator can inspect/replace it), raw.
        assert_eq!(reloaded.account.license_token, forged);

        // Verified token for the expected channel: granted, channel untouched.
        let mut payload = test_payload(None, 14);
        payload.tier = LicenseTier::Team5Seats;
        let good = sign_token(&payload, &seed).unwrap();
        let mut account = AccountLicenseConfig {
            license_token: good,
            update_channel: UpdateChannel::ProAutoUpdate,
            auto_check_updates: true,
            ..Default::default()
        };
        let verdict = enforce_startup_license(
            &path,
            &mut account,
            Some(&pk_hex),
            now,
            LicenseChannel::StripeWeb,
        );
        assert!(matches!(verdict, StartupLicenseVerdict::Granted(_)));
        assert_eq!(account.update_channel, UpdateChannel::ProAutoUpdate);

        // Verified token for another channel only: denied, degraded.
        let mut payload = test_payload(None, 14);
        payload.channels = vec![LicenseChannel::GooglePlay];
        let mut account = AccountLicenseConfig {
            license_token: sign_token(&payload, &seed).unwrap(),
            update_channel: UpdateChannel::ProAutoUpdate,
            ..Default::default()
        };
        let verdict = enforce_startup_license(
            &path,
            &mut account,
            Some(&pk_hex),
            now,
            LicenseChannel::StripeWeb,
        );
        assert_eq!(
            verdict,
            StartupLicenseVerdict::Denied(LicenseGateError::ChannelNotAuthorized)
        );
        assert_eq!(account.update_channel, UpdateChannel::ManualOss);

        // No token: OSS verdict, config untouched (no write needed).
        let mut account = AccountLicenseConfig::default();
        let verdict = enforce_startup_license(
            &path,
            &mut account,
            Some(&pk_hex),
            now,
            LicenseChannel::StripeWeb,
        );
        assert_eq!(verdict, StartupLicenseVerdict::NoLicense);
        // Default account carries auto_check_updates=true; with no license
        // the gate turns it off (ManualOss already, so nothing persists).
        assert_eq!(account.update_channel, UpdateChannel::ManualOss);
        assert!(!account.auto_check_updates);

        // No embedded key + token present: fail closed in memory only; a
        // transient env/build problem must not permanently degrade on disk.
        // Seed disk with ProAutoUpdate first (earlier steps degraded it).
        let good_token = sign_token(&test_payload(None, 14), &seed).unwrap();
        let mut on_disk = AppConfig::default();
        on_disk.account.license_token = good_token.clone();
        on_disk.account.update_channel = UpdateChannel::ProAutoUpdate;
        on_disk.account.auto_check_updates = true;
        on_disk.save_atomic(&path).unwrap();
        let mut account = AccountLicenseConfig {
            license_token: good_token,
            update_channel: UpdateChannel::ProAutoUpdate,
            ..Default::default()
        };
        let verdict = enforce_startup_license(
            &path,
            &mut account,
            None,
            now,
            LicenseChannel::StripeWeb,
        );
        assert!(matches!(
            verdict,
            StartupLicenseVerdict::Denied(LicenseGateError::InvalidToken(_))
        ));
        assert_eq!(account.update_channel, UpdateChannel::ManualOss);
        assert_eq!(
            AppConfig::load_or_default(&path).account.update_channel,
            UpdateChannel::ProAutoUpdate,
            "env failure must not persist the degradation"
        );

        // No token but hand-edited ProAutoUpdate residual: stripped in
        // memory and on disk, verdict stays NoLicense.
        let mut on_disk = AppConfig::default();
        on_disk.account.license_token = String::new();
        on_disk.account.update_channel = UpdateChannel::ProAutoUpdate;
        on_disk.account.auto_check_updates = true;
        on_disk.save_atomic(&path).unwrap();
        let mut account = on_disk.account.clone();
        let verdict = enforce_startup_license(
            &path,
            &mut account,
            Some(&pk_hex),
            now,
            LicenseChannel::StripeWeb,
        );
        assert_eq!(verdict, StartupLicenseVerdict::NoLicense);
        assert_eq!(account.update_channel, UpdateChannel::ManualOss);
        assert!(!account.auto_check_updates);
        assert_eq!(
            AppConfig::load_or_default(&path).account.update_channel,
            UpdateChannel::ManualOss
        );

        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}
