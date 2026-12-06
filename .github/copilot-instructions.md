# GitHub Copilot & Codex Instructions for CapInk

Follow [`AGENTS.md`](../AGENTS.md) for all architecture, safety, performance, and compliance rules in `CAPDESIS/CapInk`.

## Core Engineering Rules

- **Safety Boundaries:**
  - Preserve `#![forbid(unsafe_code)]` on `capink-core`, `capink-license`, `capink-protocol`, `capink-diag`, and `apps/desktop/src/main.rs`.
  - Every `unsafe` block in `capink-render`, `capink-platform`, or `capink-ffi` must have an immediate `// SAFETY:` comment explaining the invariants.
- **No Banned Crates or Keylogger APIs:**
  - Never add `tokio`, `winit`, `egui`, `tracing-subscriber`, or WebView crates.
  - Never use `SetWindowsHookEx[AW]?`, `GetAsyncKeyState`, or `GetKeyboardState` (MITRE `T1056.001`). Use `RegisterHotKey` with LATAM `AltGr`-safe bindings (`Modifiers::collides_with_alt_gr`).
- **Performance & Size Budgets (`P01–P09`):**
  - Keep `256×256` dirty-tile invalidation (`TileGrid`), `0` idle repaints, and `< 2.5 MiB` (`2,621,440` bytes) single-arch release binary size.
  - Hardware scaling lives in `crates/capink-core/src/hardware.rs` (`HardwareProfileSpec`, `PerformanceProfile`, `recommend_profile`); explicit user overrides above recommended tier must remain non-blocking and emit `ProfileAdvisory`.
- **i18n, Theme & Accessibility:**
  - Zero hardcoded UI strings: add new labels to `capink_core::i18n::UiKey` + `UiKey::ALL` with both `Locale::En` and `Locale::Es` translations in `tr()`.
  - Zero hardcoded dark colors: use `ToolbarPalette::for_theme(ResolvedTheme::{Dark, Light, HighContrast})`.
  - Use `ActionDebouncer` for discrete toggles/exports and `compute_responsive_toolbar_layout` for multi-monitor/ultrawide scaling.
- **Web (`web/site`) & Domain:**
  - Canonical domain is `https://capink.pro/` — never introduce deprecated `.com` domain references (`capink[.]com`).
  - `web/site` (Astro + Tailwind v4) enforces `<meta http-equiv="Content-Security-Policy" ... script-src 'self'>`: never use executable `<script is:inline>` without `src=`, `<script set:html>` without `type="application/ld+json"`, inline `on*=` attributes, or `innerHTML`.
- **Stream Deck Bridge (`plugins/streamdeck`):**
  - Keep `127.0.0.1:9002` loopback defaults, refuse non-loopback `auth_token` transmission without explicit `allowRemote` opt-in, and enforce `MAX_RESPONSE_BYTES = 8192`.

## Verification Commands

```bash
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked --release -p capink
./target/release/capink --smoke --bench --json
```
