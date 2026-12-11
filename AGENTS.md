# CapInk Agent & Contributor Engineering Guide

> **Repository:** [`CAPDESIS/CapInk`](https://github.com/CAPDESIS/CapInk) · **Canonical Website:** [`https://capink.pro/`](https://capink.pro/) · **License:** `MIT OR Apache-2.0` · **Rust MSRV:** `1.95` (Edition `2024`)

This guide defines the non-negotiable architecture, safety, localization, theming, hardware-scaling, web CSP, and verification rules for human contributors and AI coding agents working on CapInk.

---

## 1. Workspace Architecture & Safety Boundaries

| Path | Responsibility | Safety Policy |
|---|---|---|
| `crates/capink-core` | Vector ink model (`BoardDeck`, `BoardDocument`, `Stroke`, `ShapeItem`, `TextItem`, `StepBadgeItem`), `OneEuroFilter2D`, `PalmRejectionState`, `256×256` `TileGrid` bitset, `QualityController` (`Q3Ultra`→`Q0LowLatency`), `HardwareProfileSpec` / `PerformanceProfile`, `i18n` (`Locale`, `UiKey`, `tr`), `ToolbarPalette` / `ResponsiveToolbarLayout`, `ActionDebouncer`, US/LATAM hotkeys, `AppConfig`, WinAnsi PDF 1.4 export | **`#![forbid(unsafe_code)]`** |
| `crates/capink-license` | Pure-Rust constant-time RFC 8032 Ed25519 offline verifier (`CAPINK1.<payload>.<sig>`, small-order point rejection, `subtle` + `zeroize`) & `CAPINK-UPDATE-V1` manifest + constant-time SHA-256 verification | **`#![forbid(unsafe_code)]`** |
| `crates/capink-protocol` | Hardened OSC 1.0 UDP parser (`127.0.0.1:9001`), TCP JSON-RPC bridge (`127.0.0.1:9002`), LAN Mobile Companion stroke packets, XML-AST allowlist `sanitize_svg` | **`#![forbid(unsafe_code)]`** |
| `crates/capink-diag` | `TelemetryRing` (`p50/p95/p99`), daily `RollingLogger`, `scrub_sensitive` (home paths, emails, `CAPINK1.*`, `auth_token`, `license_token`), pure-Rust `diag.zip` builder | **`#![forbid(unsafe_code)]`** |
| `apps/desktop` | `capink` binary: CLI (`--smoke`, `--bench`, `--json`, `--check-env`, `--diag-zip`, `--config`, `--activate`, `--account-status`, `--verify-update-manifest`), `AppConfig` persistence, OSC/TCP listeners, overlay + tray + hotkeys launch | **`#![forbid(unsafe_code)]`** (`apps/desktop/src/main.rs`) |
| `crates/capink-render` | `SoftwareTiledRenderer` (`256×256` per-tile clipping, PNG encoder) + `WindowsD2dSurface` (`Direct2D 1.1 + DirectWrite + DirectComposition`, `committed_cache`, Freeze+Zoom) | Safe CPU; Win32/COM `unsafe` isolated to `windows_d2d.rs` with `// SAFETY:` |
| `crates/capink-platform` | Cross-platform traits (`traits.rs`: `DisplayProbe`, `PlatformMonitorProbe`) + OS modules (`windows/`, `macos.rs`, `linux.rs`) | OS-isolated `unsafe` with `// SAFETY:` |
| `crates/capink-ffi` | Stable 40-function C-ABI bridge + `include/capink.h` for Android (`.so`) and iOS/iPadOS (`.xcframework`) | C-ABI `unsafe` with `// SAFETY:` |
| `plugins/streamdeck` | `com.capdesis.capink.sdPlugin` Stream Deck SDK v2 manifest (23 actions) + Node.js TCP JSON-RPC bridge (`bridge.js`) | JS/JSON |
| `web/site` | Static Astro + Tailwind v4 landing page & interactive HTML5 canvas demo for `https://capink.pro/` | Strict CSP (`script-src 'self'`) |

### Hard Invariants
1. **Never remove `#![forbid(unsafe_code)]`** from `capink-core`, `capink-license`, `capink-protocol`, `capink-diag`, or `apps/desktop/src/main.rs`.
2. **Every `unsafe` block** in `capink-render`, `capink-platform`, or `capink-ffi` **must** carry an immediately preceding `// SAFETY:` comment explaining the upheld invariants.
3. **Cross-Platform Trait Pattern vs. Windows Impl:** New OS capabilities must be modeled behind pure-Rust traits or platform-agnostic structs (e.g., `crates/capink-platform/src/traits.rs` with `DisplayProbe`, and `crates/capink-core/src/hardware.rs` with `HardwareProfileSpec`), with OS-specific implementations isolated under `crates/capink-platform/src/windows/`, `macos.rs`, and `linux.rs`. Never leak `windows::*` Win32 types into `capink-core` or `apps/desktop`.
4. **Banned Heavy Crates:** Never add `tracing-subscriber`, `tokio`, `winit`, `egui`, or WebView/Chromium crates to `capink`. CI verifies `cargo tree --locked -p capink --edges normal --prefix none`.

---

## 2. Performance Budgets (`P01–P09`) & Binary Ceiling

- **Zero WebView / Zero Idle Repaints:** Never allocate full-screen clears or run animations when idle. All canvas updates flow through `256×256` dirty tiles (`capink_core::tiles::TileGrid`).
- **Release Binary Ceiling:** Every single-arch `capink` release binary **must remain strictly `< 2.5 MiB` (`2,621,440` bytes)**.
- **Deterministic Anti-False-Positive Suite (`P01–P09`):**

| Check | Budget / Invariant | Verification |
|---|---|---|
| **P01** | `0` idle repaints (`dirty_tiles == 0`, `engine.tick(10_000) == false`) | `capink --smoke` |
| **P02** | Strict palm rejection (`Touch` dropped during `Pen` + `350 ms` guard), `60 Hz` stroke, `EraserTip` erasure, PNG pixel decode | `capink --smoke` |
| **P03** | 10,000-segment incremental CPU benchmark (`p95 < 16 ms` & `p99 < 16 ms` release; `207 µs p50`, `595 µs p95`, `42,046 seg/s` observed Zenbook Intel Arc 140V) | `capink --smoke --bench` |
| **P04 + P08** | Multi-monitor non-zero origins + mixed DPI (`150%`, `100%`, `175%`) + live `150% → 200%` switch (`< 0.5 dip` roundtrip error) | `capink --smoke` |
| **P05** | Cold init (`CapInkEngine` + `SoftwareTiledRenderer`) + `AppConfig` JSON roundtrip/sanitize `< 50 ms` release | `capink --smoke` |
| **P06** | Battery forces `Q0LowLatency`; load hysteresis degrades `Q3 → Q0` (3 frames `> 16 ms`) & recovers `Q0 → Q3` (12 frames `< 8 ms`) | `capink --smoke` |
| **P07** | 120 Hz single-segment incremental frame budget (`p50 < 8_333 µs` and `p95 < 8_333 µs` release) | `capink --smoke` |
| **P09** | Startup RSS `<= 24 MiB` (`24,576 KiB`) Windows / `<= 16 MiB` (`16,384 KiB`) Unix; post-engine delta `<= 4 MiB` release | `capink --smoke` |

---

## 3. Hardware Profiles & Multi-Core Tile Parallelism

- Hardware capability classification lives in `crates/capink-core/src/hardware.rs` (`HardwareProfileSpec`, `GpuAdapterInfo`, `GpuVendor`, `GpuClass`, `SimdTier`, `PowerSource`, `PerformanceProfile`, `recommend_profile`).
- **Profile Tiers:** `Auto` (default), `Eco`, `Balanced`, `Performance`, `Ultra`.
  - **Worker / Tile Parallelism:** `recommend_profile` scales `max_worker_threads` from `1`–`2` (`Eco`), `cores / 2` clamped `1..=16` (`Balanced`), `cores - 1` clamped `1..=32` (`Performance`, targeting up to 32-core tile parallelism), and `cores.clamp(1, 64)` (`Ultra`). `PerformanceConfig::max_worker_threads = 0` means auto-scaled; explicit overrides sanitize up to `64`.
  - **Non-Blocking Overrides:** Explicit user selection above the hardware-recommended tier **is always honored** and emits a localized non-blocking `ProfileAdvisory` (`ProfileAdvisoryCode::{OnBattery, LowRam, SoftwareGpuOnly, IntegratedGpuForUltra, LowCoreCount}`).
- See [`docs/HARDWARE_PROFILES.md`](docs/HARDWARE_PROFILES.md) for full details.

---

## 4. Localization (`i18n`), Themes, Accessibility & Keyboard Safety

1. **Zero Hardcoded User-Facing Strings (`UiKey` Rule):**
   - All toolbar tooltips, tray/context menu labels, window titles, GDI fallback labels, and hardware advisories **must** use `capink_core::i18n::{Locale, LanguageSetting, UiKey, tr}`.
   - Every new `UiKey` variant **must** be added to `UiKey::ALL` and translated for both `Locale::En` and `Locale::Es` (verified by `every_ui_key_has_non_empty_en_and_es_translations`).
2. **Theme Rule (`ToolbarPalette` — `System` / `Dark` / `Light` / `HighContrast`):**
   - Never hardcode obsidian/dark colors in toolbar, tooltip, or UI rendering paths. Resolve `ToolbarTheme::{System, Dark, Light, HighContrast}` into `ResolvedTheme::{Dark, Light, HighContrast}` and read colors exclusively from `ToolbarPalette::for_theme(resolved_theme)`.
   - Support Windows high-contrast (`HighContrast` AAA palette) and `MotionPreference::{System, Reduced, Full}` (`ToolbarAnimState::set_reduced_motion`).
3. **Click Debounce & Responsive Multi-Monitor Layout:**
   - Guard discrete toggle/export actions with `ActionDebouncer` (`DebounceKey`) to suppress accidental double-clicks/single-flight races.
   - Compute toolbar geometry with `compute_responsive_toolbar_layout` + `compute_toolbar_origin_responsive` so ultrawide (`>= 2560 px`) and narrow displays stay ergonomic and never clip off-screen.
4. **LATAM `AltGr` Hotkey Safety:**
   - Default hotkeys (`HotkeyProfile::default_for`) must pass `Modifiers::collides_with_alt_gr()` checks (`Ctrl+RightAlt` without `Shift`/`Meta`) so LATAM Spanish `{ } [ ] @ \ | ~` typing is never hijacked.

---

## 5. Security, MITRE `T1056.001`, Stream Deck Bridge & Diagnostics

1. **Banned Keylogger / Hook APIs (`MITRE T1056.001`):**
   - **Never** use `SetWindowsHookEx`, `SetWindowsHookExA`, `SetWindowsHookExW`, `GetAsyncKeyState`, `GetKeyboardState`, `RegisterRawInputDevices`, or `GetRawInputData` anywhere in `crates/` or `apps/`. Use scoped `RegisterHotKey` only.
2. **Windows DLL Search-Order Hardening (`MITRE T1574.001`):**
   - Keep `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` at startup and `LOAD_LIBRARY_SEARCH_SYSTEM32` for dynamic loads (`Wintab32.dll`).
3. **Stream Deck Bridge Rules (`plugins/streamdeck/com.capdesis.capink.sdPlugin/`):**
   - `bridge.js` must enforce loopback-only defaults (`127.0.0.1:9002`), refuse sending `auth_token` to non-loopback hosts unless `allowRemote: true` / `CAPINK_ALLOW_REMOTE=1` is explicitly set, validate ports (`1..=65535`), and cap responses at `MAX_RESPONSE_BYTES = 8192`.
   - `apps/desktop` keeps `tcp_enabled = false`, `osc_enabled = false`, and `require_auth = true` by default with constant-time SHA-256 token verification and bounded frames (`8192` TCP / `1536` OSC).
   - Validate changes with `node -c plugins/streamdeck/com.capdesis.capink.sdPlugin/bridge.js` and `JSON.parse` on `manifest.json`.
4. **Privacy-Scrubbed Diagnostics & Secrets:**
   - Never log pointer coordinates, stroke payloads, screenshots, emails, `CAPINK1.*` tokens, or `auth_token`. All diagnostic exports must flow through `capink_diag::scrub_sensitive`.
   - Keep `.gitleaks.toml` clean; never commit live secrets or unallowlisted token literals.

---

## 6. Web (`web/site`) & Canonical Domain Rules

1. **Canonical Domain:** Always use **`https://capink.pro/`**. **Zero deprecated `.com` domain** references (`capink[.]com`) anywhere in the repository (enforced by CI).
2. **Stack:** `web/site` uses **Astro + Tailwind v4** (`@tailwindcss/vite` + `@import "tailwindcss";`, `@astrojs/sitemap`).
3. **Strict CSP (`script-src 'self'`):**
   - `web/site/src/layouts/BaseLayout.astro` (and `web/site/public/_headers`) enforces `<meta http-equiv="Content-Security-Policy" content="default-src 'self'; script-src 'self'; ... upgrade-insecure-requests">`.
   - **No inline executable scripts:** Never add executable inline `<script>` blocks (`<script is:inline>` without `src=` or `<script set:html>` without `type="application/ld+json"`), inline `onclick=`/`onload=`/`onerror=` attributes, `eval()`, or `innerHTML` sinks. External `<script is:inline src="/...">` assets from `public/`, JSON-LD `<script type="application/ld+json">`, and bundled Astro `<script>` modules (`/ _astro/*.js`) comply with `script-src 'self'`. Use `.textContent` for dynamic DOM text and enforce `prefers-reduced-motion`.

---

## 7. Exact Verification Commands

Run these before committing or opening a PR:

```bash
# Rust formatting, strict clippy, C11 FFI header check, and workspace tests
cargo fmt --all -- --check
cc -std=c11 -Wall -Wextra -Werror -fsyntax-only crates/capink-ffi/include/capink.h
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace

# Release build + P01-P09 smoke & benchmark suite + < 2.5 MiB binary ceiling check
cargo build --locked --release -p capink
./target/release/capink --smoke --bench --json
./target/release/capink --check-env

# Security & domain checks (also enforced in CI)
cargo tree --locked -p capink --edges normal --prefix none

# Stream Deck plugin & web/site verification (when touching plugins/ or web/site/)
node -c plugins/streamdeck/com.capdesis.capink.sdPlugin/bridge.js
node -e 'JSON.parse(require("fs").readFileSync("plugins/streamdeck/com.capdesis.capink.sdPlugin/manifest.json","utf8"))'
cd web/site && npm ci && npm run build
```

Offline / local sandbox variant (when `--locked` offline cache is active): use `cargo test --offline --workspace` and `cargo clippy --offline --workspace --all-targets -- -D warnings`.
