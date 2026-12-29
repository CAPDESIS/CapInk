# Monetization, Account Licensing & Signed Continuous Auto-Updates

CapInk uses an **open-core distribution model**: the full desktop drawing engine (`MIT / Apache-2.0`) compiles from source with zero telemetry and complete tool parity, while **CapInk Pro** funds ongoing development by providing convenience binary builds, priority support, and **continuous cryptographically verified auto-updates** via an activated account license.

---

## Comparison: Open-Source Manual vs CapInk Pro Account

| Capability | Open-Source (Free, MIT / Apache-2.0) | CapInk Pro (Paid Account) |
| :--- | :--- | :--- |
| **Drawing Tools & Render Speed** | All 13 tools, Direct2D GPU + multi-core CPU | Identical (zero artificial feature locks) |
| **Download & Purchase Bundle** | Native binary + `CapInk-User-Manual.pdf` + `USER_MANUAL.md` + licenses | Same App + User Manual bundle + Ed25519 account token & priority support |
| **Account Login / Activation** | Not required | Offline-first Ed25519 `CAPINK1` activation (`capink --activate`) |
| **Updates** | **Manual** via GitHub Releases / source builds | **Continuous** via signed `CAPINK-UPDATE-V1` manifests |
| **Update Verification** | Manual SHA-256 verification against `SHA256SUMS.txt` | Automated Ed25519 manifest + constant-time SHA-256 artifact check |
| **Diagnostics Privacy** | Scrubs paths, `auth_token`, emails | Scrubs paths, `auth_token`, `license_token`, emails, masked email |

---

## Implemented Today (Offline-First Cryptographic Core)

The desktop runtime and CLI enforce two independent Ed25519 signature layers in pure Rust (`#![forbid(unsafe_code)]` in `capink-license`) with **zero external HTTP/TLS bloat added to the desktop binary**:

### 1. Offline-First License Token (`CAPINK1`)
Implemented in [`crates/capink-license/src/lib.rs`](../crates/capink-license/src/lib.rs):
- Compact format: `CAPINK1.<base64url_payload>.<base64url_ed25519_sig>`.
- Verifies issuer Ed25519 signature (`ed25519::verify_checked`), product string (`"capink"`), license tier (`Personal`, `AllPlatformsBundle`, `Team5Seats`), issuance timestamp (`300s` clock-skew tolerance), expiration, and `offline_grace_days`.
- `holder_hash` is an opaque non-PII holder identifier (not machine/device binding). The production signing key and issuance live outside this repository; `sign_token` exists in the crate for tests/tooling only. All drawing tools stay unlocked regardless of `LicenseTier` or `LicenseChannel` (open-core parity).
- Stored safely under `AppConfig::account` (`crates/capink-core/src/config.rs`) with atomic temporary-file writes and symlink / Windows reparse-point refusal.

### 2. Signed Continuous Update Manifest (`CAPINK-UPDATE-V1`)
Implemented in [`crates/capink-license/src/update.rs`](../crates/capink-license/src/update.rs):
- Domain-separated canonical payload:
  ```text
  CAPINK-UPDATE-V1
  version=<semver>
  channel=<channel>
  platform=<target>
  artifact=<filename>
  sha256=<64-hex-lowercase>
  url=https://...
  issued_at=<unix>
  ```
- Rejects non-`https://` URLs, control characters, path traversal (`..`, `/`, `\`), malformed digests, invalid Ed25519 keys/signatures, and constant-time (`subtle::ConstantTimeEq`) SHA-256 artifact mismatches.

### 3. CLI Activation, Account Status & Manifest Verification
**Trusted public keys.** Release builds verify only against keys embedded at build time via `CAPINK_EMBEDDED_LICENSE_PUBKEY_HEX` and `CAPINK_EMBEDDED_UPDATE_PUBKEY_HEX` (64 hex chars, public keys only). `--pubkey-hex` and the `CAPINK_LICENSE_PUBKEY_HEX` / `CAPINK_UPDATE_PUBKEY_HEX` environment variables are honored in debug builds only; a build without an embedded key fails closed (no Pro). The highest wall-clock time seen is persisted in `account.last_seen_unix` and used as a floor, so rolling the system clock back does not revive an expired license. An unverified token in `config.json` never shows a Pro badge; the Windows tray badge therefore shows OSS until it verifies against the embedded key. The release workflow passes the keys from the repository secrets `CAPINK_EMBEDDED_LICENSE_PUBKEY_HEX` and `CAPINK_EMBEDDED_UPDATE_PUBKEY_HEX`; when they are absent the release is a free-only build (warning in the run summary), and a malformed value fails the build.
Implemented in [`apps/desktop/src/main.rs`](../apps/desktop/src/main.rs):
- `capink --activate <CAPINK1_TOKEN> [--email <EMAIL>]` (`--pubkey-hex <64-HEX>` debug builds only)
  Verifies the token signature and expiration, records the license under `AppConfig::account`, switches `update_channel` to `ProAutoUpdate`, and saves `config.json` atomically. On Windows the token is stored sealed with DPAPI for the current user, and nothing is saved if sealing fails; on macOS and Linux it stays in the clear in a file created `0600`. A sealed token cannot be read by versions older than this one, which show it as needing activation again.
- `capink --account-status [--json]` (`--pubkey-hex <64-HEX>` debug builds only)
  Reports OSS Manual vs Pro Continuous Auto-Update badge, effective update channel (unverified or invalid tokens fail closed to `ManualOss`), and masked email (`al***@domain`), **never** printing the raw `license_token`. `auto_check_updates` is currently a saved preference only; this build has no background network update fetcher.
- `capink --verify-update-manifest <manifest.json> [--artifact <binary.zip>] [--min-version <semver>] [--platform <os-arch>] [--channel <channel>]` (`--pubkey-hex <64-HEX>` debug builds only)
  Verifies the Ed25519 manifest signature and optional artifact SHA-256 checksum (exiting non-zero on any tamper or mismatch). Policy checks are enforced by default: the manifest version must not be lower than this binary's version (anti-downgrade), its platform must match the host `<os>-<arch>` tag (e.g. `windows-x86_64`, `macos-aarch64`), and its channel must match the effective verified update channel (`pro-auto-update` only when `account.license_token` verifies against the license public key, otherwise failing closed to `manual-oss`). The explicit `--min-version`, `--platform`, and `--channel` flags override those safe defaults only for intentional offline cross-platform or cross-channel audits.

### 4. System Tray & Privacy Scrubbing
- **System Tray Status Row:** Displays localized (`EN` / `ES`) status (`OSS · Manual Updates`, `Pro · Continuous Auto-Updates`, `Pro · Offline Grace`, or `License · Re-verification Needed`). Choosing it opens Settings, where **Paste license and activate** takes the token from the clipboard and verifies it against the embedded key only.
- **3-Layer Token Redaction:** `license_token` and `CAPINK1.*` strings are scrubbed across `AccountLicenseConfig::fmt(Debug)`, `capink_diag::scrub_sensitive`, `apps/desktop/src/main.rs --diag-zip`, and `overlay.rs` tray diagnostic bundles.

---

## Planned Roadmap (`v0.3+` Cloud Checkout & Background Updater Service)

To preserve CapInk's `< 2.5 MiB` static binary ceiling and avoid shipping an unverified stub endpoint, the online hosted control plane is **intentionally scoped for `v0.3+`** rather than hardcoded into `v0.2`:
1. **Stripe Checkout & Customer Portal (`v0.3+`):** Stripe Checkout Session webhook signing `CAPINK1` entitlements upon subscription payment/renewal and serving the unified download bundle (**native binary + `CapInk-User-Manual.pdf` + `USER_MANUAL.md`**).
2. **Cloudflare Workers + D1 Account Portal (`v0.3+`):** Hosted behind `capink.pro` (on Cloudflare Pages/Workers) to exchange login magic links / Stripe customer sessions for refreshed `CAPINK1` tokens and serve signed `CAPINK-UPDATE-V1` release feeds (`stable` / `beta`).
3. **Background Delta Fetch & Staged Swap (`v0.3+`):** OS-native background fetcher (WinHTTP / `NSURLSession` / helper) feeding downloaded installers straight into `capink_license::update::verify_manifest` + `verify_artifact_bytes` before replacing the executable.
