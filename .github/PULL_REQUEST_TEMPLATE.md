## Summary

<!-- Describe what this PR changes, why it is needed, and reference any related issue (e.g. Fixes #123). -->

## Verification Checklist

### Build, Lint & Deterministic Suite (`P01–P09`)
- [ ] `cargo fmt --all -- --check` passes with no formatting diffs.
- [ ] `cargo clippy --locked --workspace --all-targets -- -D warnings` passes with zero warnings.
- [ ] `cargo test --locked --workspace` passes with non-tautological unit tests (edge & negative cases covered).
- [ ] `cargo run --locked --release --bin capink -- --smoke --bench --json` passes all deterministic **P01–P09** checks (`0` idle repaints, 10k-seg budget, 120Hz budget, RSS footprint).
- [ ] Single-arch release binary remains strictly **`< 2.5 MiB` (`2,621,440` bytes)**.

### Safety, Dependencies & Security (`MITRE T1056.001` / Privacy)
- [ ] `#![forbid(unsafe_code)]` is preserved on `capink-core`, `capink-license`, `capink-protocol`, `capink-diag`, and `apps/desktop/src/main.rs`.
- [ ] Every `unsafe` block in `capink-render`, `capink-platform`, or `capink-ffi` has a clear `// SAFETY:` comment immediately above it.
- [ ] Zero banned keylogger/hook APIs (`SetWindowsHookEx[AW]?`, `GetAsyncKeyState`, `GetKeyboardState` — MITRE `T1056.001`) and LATAM `AltGr` (`Ctrl+RAlt`) hotkey safety preserved.
- [ ] Zero banned heavy crates (`tracing-subscriber`, `tokio`, `winit`, `egui`, WebView) and zero secrets (`gitleaks` clean, privacy scrubber preserves redaction).
- [ ] Zero deprecated `.com` domain references — canonical domain is `https://capink.pro/`.

### i18n, Theme, Accessibility & Hardware Profiles
- [ ] **i18n (`UiKey`):** All new user-facing UI strings use `capink_core::i18n::{UiKey, tr}` and have non-empty `Locale::En` and `Locale::Es` entries in `UiKey::ALL` (no hardcoded strings).
- [ ] **Theme (`ToolbarPalette`):** UI rendering supports `System`, `Dark`, `Light`, and `HighContrast` via `ToolbarPalette::for_theme` plus `MotionPreference::Reduced` (`set_reduced_motion`).
- [ ] **Multi-Monitor & Responsive Layout:** Toolbar/overlay geometry handles mixed DPI, ultrawide comfort insets (`compute_responsive_toolbar_layout`), and `ActionDebouncer` single-flight/click guards.
- [ ] **Hardware Profiles:** `HardwareProfileSpec` / `PerformanceProfile` (`Auto`/`Eco`/`Balanced`/`Performance`/`Ultra`) scales worker threads safely and keeps explicit user overrides non-blocking (`ProfileAdvisory`).

### Web (`web/site`) & Stream Deck Bridge (`plugins/streamdeck`) *(if applicable)*
- [ ] **Web CSP & A11y:** `web/site` (`npm run build`) preserves `<meta http-equiv="Content-Security-Policy">` (`script-src 'self'`), zero executable `<script is:inline>` without `src=`, zero inline `on*=` handlers, `.textContent` instead of `innerHTML`, keyboard focus rings, and `prefers-reduced-motion`.
- [ ] **Stream Deck Bridge:** `node -c plugins/streamdeck/com.capdesis.capink.sdPlugin/bridge.js` passes, loopback-default (`127.0.0.1:9002`) and `8192`-byte response cap preserved.

### Multi-Agent PR Review & Docs
- [ ] Automated PR Guardrail workflow (`.github/workflows/pr-review.yml`) passes cleanly on this PR.
- [ ] Documentation (`AGENTS.md`, `README.md`, `docs/*.md`) and `CHANGELOG.md` are updated if user-facing behavior or public APIs changed.
