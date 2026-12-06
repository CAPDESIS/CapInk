# Contributing to CapInk

Thank you for contributing to **CapInk**! Please read this guide along with our [Code of Conduct](CODE_OF_CONDUCT.md) and [Security Policy](SECURITY.md) before opening a pull request.

## Prerequisites

- **Rust `1.90+`** (MSRV `1.90`, pinned via `rust-toolchain.toml` with `rustfmt` and `clippy`).
- **Windows 10/11 (MSVC)** to build and test the live `Direct2D 1.1 + DirectComposition` GPU overlay, Win32 input (`GetPointerPenInfoHistory` / `Wintab32`), global hotkeys, and system tray.
- **macOS or Linux** for cross-platform core, software renderer, protocol, diagnostics, license verifier, FFI, and CLI `--smoke --bench` testing.
- **Node.js `22+`** (only if modifying `web/site` or `scripts/generate-icons.mjs`).

## Local Development & Testing Notes (Windows vs. Unix)

### Windows vs. Linux / macOS Test Coverage

- **Windows (`145+` workspace tests):** Runs all cross-platform crates **plus** Windows-only `Direct2D` / `DirectWrite` / `DirectComposition` GPU tests in `capink-render` and Win32 pointer/hotkey/tray/window tests in `capink-platform`.
- **Linux & macOS (`112+` cross-platform tests):** Runs `capink-core`, `capink-license`, `capink-protocol`, `capink-diag`, `capink-ffi`, `SoftwareTiledRenderer`, platform probe adapters, and `apps/desktop` CLI/protocol/config tests cleanly without needing Win32 APIs.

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
npm run build
```

## Architecture & Safety Rules

1. **Maintain `#![forbid(unsafe_code)]`** on `capink-core`, `capink-license`, `capink-protocol`, and `capink-diag`.
2. **Document every `unsafe` block** in `capink-render`, `capink-platform`, and `capink-ffi` with an explicit `// SAFETY:` comment explaining the invariants.
3. **Never add heavy runtime/WebView dependencies** (`tracing-subscriber`, `tokio`, `winit`, `egui`, Chromium/WebView2) to `capink`. CI enforces `cargo tree -p capink --depth 2` checks and a `< 2.5 MiB` (`2,621,440` bytes) single-arch release binary ceiling.
4. **Performance & Input Rules:** Changes affecting rendering latency, DPI scaling, palm rejection, or hotkey bindings must include unit tests, keep `0` idle repaints, preserve LATAM `AltGr` (`Ctrl + RightAlt`) safety, and pass `--smoke --bench`.
5. **No Secrets or Deprecated Domains:** Never commit credentials, private keys, or deprecated `.com` domain references (always use `https://capink.pro/`).

## Pull Request Checklist

- [ ] `cargo fmt --all -- --check` passes with zero diffs.
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passes with zero warnings.
- [ ] `cargo test --workspace` passes with non-tautological unit tests covering edge and negative cases.
- [ ] `cargo run --release --bin capink -- --smoke --bench` passes all P01–P08 checks.
- [ ] Relevant documentation (`README.md`, `docs/*.md`) and `CHANGELOG.md` are updated when public behavior or APIs change.
- [ ] Every new `unsafe` block has a clear `// SAFETY:` invariant comment.

## License

By contributing, you agree that your contributions will be dual-licensed under `MIT OR Apache-2.0` (`LICENSE-MIT` and `LICENSE-APACHE`).
