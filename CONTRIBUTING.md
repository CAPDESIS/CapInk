# Contributing to CapInk

Thank you for contributing to **CapInk**! Please read this guide along with our [Code of Conduct](CODE_OF_CONDUCT.md) and [Security Policy](SECURITY.md) before opening a pull request.

## Prerequisites

- **Rust `1.95+`** (MSRV `1.95`, set by `parking_lot` 0.13; pinned via `rust-toolchain.toml` with `rustfmt` and `clippy`).
- **Windows 10/11 (MSVC)** to build and test the live `Direct2D 1.1 + DirectComposition` GPU overlay, Win32 input (`GetPointerPenInfoHistory` / `Wintab32`), global hotkeys, and system tray.
- **macOS or Linux** for cross-platform core, software renderer, protocol, diagnostics, license verifier, FFI, and CLI `--smoke --bench` testing.
- **Node.js `22+`** (only if modifying `web/site` or `scripts/generate-icons.mjs`).

## Local Development & Testing Notes (Windows vs. Unix)

### Windows vs. Linux / macOS Test Coverage

- **Windows (`346` workspace tests, same measured run as [README.md](README.md#measured-multi-platform-benchmarks--coverage)):** Runs all cross-platform crates **plus** Windows-only `Direct2D` / `DirectWrite` / `DirectComposition` / `DXGI` GPU tests in `capink-render` and Win32 pointer/hotkey/tray/theme/monitor/window tests in `capink-platform`.
- **Linux & macOS (cross-platform workspace tests):** Runs `capink-core`, `capink-license`, `capink-protocol`, `capink-diag`, `capink-ffi`, work-stealing `SoftwareTiledRenderer`, platform/hardware probe adapters, and `apps/desktop` CLI/protocol/config tests cleanly without needing Win32 APIs.

### Verification Commands

Run these checks locally before pushing:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run --release --bin capink -- --smoke --bench
```

If you modify `web/site`:

```bash
cd web/site
npm ci
npm audit --audit-level=moderate
npm run build
```

For AI coding assistants & automated review guardrails, see [`AGENTS.md`](AGENTS.md), [`CLAUDE.md`](CLAUDE.md), [`.github/copilot-instructions.md`](.github/copilot-instructions.md), and [`.cursor/rules/capink.mdc`](.cursor/rules/capink.mdc).

## Architecture & Safety Rules

1. **Maintain `#![forbid(unsafe_code)]`** on `capink-core`, `capink-license`, `capink-protocol`, `capink-diag`, and `apps/desktop/src/main.rs`.
2. **Document every `unsafe` block** in `capink-render`, `capink-platform`, and `capink-ffi` with an explicit `// SAFETY:` comment explaining the invariants.
3. **Never add heavy runtime/WebView dependencies** (`tracing-subscriber`, `tokio`, `winit`, `egui`, Chromium/WebView2) to `capink`. CI enforces `cargo tree --locked -p capink --edges normal --prefix none` checks and a `< 2.5 MiB` (`2,621,440` bytes) single-arch release binary ceiling.
4. **Performance, i18n, Theme & Input Rules:** Keep all UI copy localized via `capink_core::i18n` (EN/ES, zero hardcoded user strings), support `System` / `Dark` / `Light` / `HighContrast` themes, `prefers-reduced-motion`, click debouncing (`ActionDebouncer`), multi-monitor/ultrawide scaling, `0` idle repaints, LATAM `AltGr` safety, and `--smoke --bench` (`P01–P09`).
5. **No Secrets or Deprecated Domains:** Never commit credentials, private keys, or deprecated `.com` domain references (always use `https://capink.pro/`).

## Pull Request Checklist

- [ ] `cargo fmt --all -- --check` passes with zero diffs.
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes with zero warnings.
- [ ] `cargo test --workspace` passes with non-tautological unit tests covering edge and negative cases.
- [ ] `cargo run --release --bin capink -- --smoke --bench` passes all `P01–P09` checks.
- [ ] New UI strings exist in both `Locale::En` and `Locale::Es` (`capink_core::i18n` and `web/site` when touched).
- [ ] Relevant documentation (`README.md`, `docs/*.md`) and `CHANGELOG.md` are updated when public behavior or APIs change.
- [ ] Every new `unsafe` block has a clear `// SAFETY:` invariant comment.

## License

By contributing, you agree that your contributions will be dual-licensed under `MIT OR Apache-2.0` (`LICENSE-MIT` and `LICENSE-APACHE`).

## Known duplicate dependencies

`cargo tree -d` reports a few crates that appear twice. They are accepted on purpose because the older copy is pinned by an upstream crate we do not control; re-check them when bumping the parents:

| Duplicate | Pulled in by | Why it stays |
|---|---|---|
| `miniz_oxide` 0.8.x and 0.9.x | `png` 0.18 (0.8.x) and `flate2` 1.1 (0.9.x) | `png` has not moved to 0.9 yet; both are small pure-Rust crates. Drop the 0.8 copy when `png` releases against `miniz_oxide` 0.9. |
| `syn` 2.x and 3.x (Windows target only) | `windows-implement` / `windows-interface` (2.x) and `clap_derive` / `serde_derive` (3.x) | Proc-macro crates that only exist at build time and never reach the shipped binary. Resolves itself when the `windows` crates move to `syn` 3. |
