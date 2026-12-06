# CLAUDE.md — CapInk Workspace Guide

This file is the concise entrypoint for **Claude Code**, **OpenCode**, and autonomous coding agents working in `CAPDESIS/CapInk`. Read [`AGENTS.md`](AGENTS.md) for the complete specification.

## Essential Verification Commands

```bash
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release -p capink
./target/release/capink --smoke --bench --json
./target/release/capink --check-env
```

For `web/site` or `plugins/streamdeck`:

```bash
node -c plugins/streamdeck/com.capdesis.capink.sdPlugin/bridge.js
cd web/site && npm ci && npm run build
```

## Workspace Map

- `crates/capink-core` (`#![forbid(unsafe_code)]`): Vector model (`BoardDeck`), `OneEuroFilter2D`, `PalmRejectionState`, `256×256` `TileGrid`, `QualityController` (`Q3Ultra`→`Q0LowLatency`), `HardwareProfileSpec`/`PerformanceProfile`, `i18n` (`Locale::{En, Es}`, `UiKey`, `tr`), `ToolbarPalette` (`Dark`/`Light`/`HighContrast`), `ActionDebouncer`, US/LATAM hotkeys, `AppConfig`, WinAnsi PDF 1.4 export.
- `crates/capink-license` (`#![forbid(unsafe_code)]`): Pure-Rust constant-time RFC 8032 Ed25519 offline verifier (`CAPINK1.*`, small-order rejection) + `CAPINK-UPDATE-V1` manifest verification.
- `crates/capink-protocol` (`#![forbid(unsafe_code)]`): OSC 1.0 UDP (`127.0.0.1:9001`), TCP JSON-RPC (`127.0.0.1:9002`), LAN mobile packets, XML-AST `sanitize_svg`.
- `crates/capink-diag` (`#![forbid(unsafe_code)]`): `TelemetryRing`, `RollingLogger`, `scrub_sensitive` (`CAPINK1.*`, `auth_token`, `license_token`), `diag.zip` generator.
- `crates/capink-render`: `SoftwareTiledRenderer` (`256×256` per-tile clipping, PNG export) + `WindowsD2dSurface` (`Direct2D 1.1 + DirectWrite + DirectComposition`, `committed_cache`, Freeze+Zoom).
- `crates/capink-platform`: Trait adapters (`traits.rs`: `DisplayProbe`) + `windows/`, `macos.rs`, `linux.rs`.
- `crates/capink-ffi`: 40-function C-ABI bridge (`include/capink.h`).
- `apps/desktop` (`#![forbid(unsafe_code)]` in `src/main.rs`): `capink` binary (`< 2.5 MiB` / `2,621,440` bytes release ceiling), `P01–P09` suite.
- `plugins/streamdeck/com.capdesis.capink.sdPlugin`: Stream Deck SDK v2 `manifest.json` (23 actions) + `bridge.js`.
- `web/site`: Astro + Tailwind v4 landing page & interactive canvas demo (`https://capink.pro/`).

## Non-Negotiable Safety & Policy Invariants

1. **Unsafe Isolation:** Keep `#![forbid(unsafe_code)]` on `capink-core`, `capink-license`, `capink-protocol`, `capink-diag`, and `apps/desktop/src/main.rs`. Every `unsafe` block in `capink-render`, `capink-platform`, or `capink-ffi` requires a `// SAFETY:` comment.
2. **MITRE `T1056.001` Ban:** Never call `SetWindowsHookEx`, `GetAsyncKeyState`, or `GetKeyboardState`. Use `RegisterHotKey` with LATAM `AltGr`-safe defaults.
3. **Banned Crates:** Never add `tokio`, `winit`, `egui`, `tracing-subscriber`, or WebView dependencies.
4. **Zero Hardcoded Strings/Colors:** Route all UI strings through `capink_core::i18n::tr(locale, UiKey::...)` (both `Locale::En` and `Locale::Es` in `UiKey::ALL`) and all toolbar/tooltip colors through `ToolbarPalette::for_theme`.
5. **Web CSP & Canonical Domain:** Use `https://capink.pro/` (zero deprecated `.com` domain references). Keep `web/site` compliant with `script-src 'self'` (no executable `<script is:inline>` without `src=`, no `<script set:html>` without `type="application/ld+json"`, no `on*=` attributes, no `innerHTML`).

## Step-by-Step Recipe for Extending CapInk Cleanly

1. **Model & Pure Logic First (`capink-core`):** Add config fields to `AppConfig` with `sanitize()` bounds, UI keys to `UiKey` + `UiKey::ALL` + `tr(En|Es)`, colors to `ToolbarPalette`, and unit tests covering edge/negative cases.
2. **Platform Abstraction (`capink-platform`):** Define or extend a trait in `crates/capink-platform/src/traits.rs` before adding Win32/macOS/Linux implementations. Document every Win32/COM `unsafe` call with `// SAFETY:`.
3. **Rendering (`capink-render`):** Keep `256×256` dirty-tile incremental rendering and `0` idle repaints intact; maintain parity between `WindowsD2dSurface` and `SoftwareTiledRenderer`.
4. **Verify Full Gate:** Run `cargo fmt --all -- --check`, `cargo clippy`, `cargo test --workspace`, and `capink --smoke --bench --json` (confirming `P01–P09` pass and release size `< 2,621,440` bytes).
