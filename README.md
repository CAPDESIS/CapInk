# CapInk

> **Ultra-low-latency native Rust screen annotation overlay for live coding, teaching, and technical presentations.**

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Website](https://img.shields.io/badge/web-capink.com-4F7CFF.svg)](https://capink.com)

CapInk is a pure-Rust, zero-WebView screen annotation workspace engineered by **CAPDESIS S.A. de C.V.** for educators, developers, and live streamers across **Windows, macOS, Linux, Android, and iOS/iPadOS**.

---

## Why CapInk?

- **Sub-10ms 120Hz Ink Pipeline:** Pure native rendering (`Direct2D 1.1 + DirectComposition` on Windows, `256×256` dirty-tile incremental rasterizer fallback across platforms) with **0 idle repaints** and **<15 MB** release binary.
- **Real Stylus + Strict Palm Rejection:** Dual Windows capture (`WM_POINTER` for MPP pens such as ELAN9008 + dynamic `Wintab32` loader for Wacom/Huion), macOS `NSEvent` tablet support, and Linux `zwp_tablet_manager_v2` / `XInput2`. Touch input is blocked while pen is active (`350 ms` post-lift guard) and eraser tips auto-route to stroke deletion.
- **Stealth Mini-Toolbar for OBS / Zoom / Teams:** Separate `WS_EX_NOACTIVATE` floating toolbar that never steals focus from VS Code or slides, with a single-click toggle for capture invisibility (`WDA_EXCLUDEFROMCAPTURE` / `NSWindow.sharingType = .none`).
- **US ANSI + LATAM (`AltGr`-Safe) Keyboard Profiles:** Validated default hotkeys that never collide with `Ctrl+RightAlt` combinations (`{ } [ ] @ \ | ~`) on Spanish/LATAM keyboards.
- **Full Teaching Toolkit:** Pressure-sensitive pen, highlighter, stroke/area eraser, lines, arrows, rectangles, ellipses, Markdown/code text blocks, laser fade, spotlight, whiteboard/blackboard, Freeze+Zoom, vector PDF 1.4 export, PNG export, OSC 1.0, Stream Deck & Bitfocus Companion JSON-RPC, SVG sanitizer, and local-first scrubbed `diag.zip` telemetry.
- **Open Source Core + No Subscriptions:** Compile freely under `MIT OR Apache-2.0`, or grab signed one-time binaries via `capink.com` (Stripe), Microsoft Store, Apple App Store, and Google Play with offline-first Ed25519 licensing.

---

## Workspace Architecture

| Crate / App | Role | Safety |
|---|---|---|
| `crates/capink-core` | Normalized vector model, One-Euro filter, palm rejection, 256px dirty tiles, `Q3→Q0` quality controller, US/LATAM hotkeys, undo/redo, PDF 1.4 export | `#![forbid(unsafe_code)]` |
| `crates/capink-render` | Direct2D + DirectComposition GPU backend (Windows) & incremental 256px `SoftwareTiledRenderer` + PNG encoder | GPU Win32 / Safe CPU |
| `crates/capink-platform` | Per-monitor DPI v2, `WM_POINTER` + `Wintab32`, `DWMWA_CLOAK`, `WDA_EXCLUDEFROMCAPTURE`, capture/freeze, macOS & Linux adapters | OS-isolated `unsafe` |
| `crates/capink-license` | Ed25519 offline-first license verifier across Stripe, MS Store, Apple IAP, Google Play | `#![forbid(unsafe_code)]` |
| `crates/capink-protocol` | OSC 1.0 parser/serializer, Stream Deck / Companion JSON-RPC, Mobile Companion sync, strict SVG sanitizer | `#![forbid(unsafe_code)]` |
| `crates/capink-diag` | Telemetry ring (`p50/p95/p99`), rolling daily logger, privacy-scrubbed `diag.zip` generator | `#![forbid(unsafe_code)]` |
| `crates/capink-ffi` | Stable C-ABI bridge for Android (`.so` / `SYSTEM_ALERT_WINDOW`) and iOS/iPadOS (`.xcframework` / `PencilKit`) | C-ABI boundary |
| `apps/desktop` | `capink` binary (tray, global hotkeys, OSC/TCP listeners, overlay + toolbar, `--smoke`, `--bench`, `--check-env`, `--diag-zip`) | Safe Rust |
| `plugins/streamdeck` | `com.capdesis.capink.sdPlugin` Stream Deck SDK v2 manifest and bridge | JS/JSON |
| `web/site` | Official landing page & interactive HTML5 pressure-ink canvas demo for `capink.com` (Astro + Tailwind v4) | Static Web |

---

## Quick Start (Build & Verify from Source)

### Prerequisites
- Rust `1.90+` (pinned in `rust-toolchain.toml` to `1.100.1`)
- Windows 10/11 (MSVC toolchain) / macOS / Linux (`libgtk-3-dev libayatana-appindicator3-dev libxdo-dev` for tray/hotkeys on Linux)
- Bun `1.4+` or Node.js `22+` (only for `web/site`)

### Build, Test, and Deterministic Anti-False-Positive Suite

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --bin capink

# Run deterministic P01–P08 smoke + benchmark suite
./target/release/capink --smoke --bench

# Inspect live monitors, DPI scales, Wintab32 & GPU Direct2D availability
./target/release/capink --check-env

# Launch interactive overlay + tray + OSC/TCP bridge
./target/release/capink
```

### Landing Website (`web/site`)

```bash
cd web/site
bun install
bun run build
```

---

## Resumen en Español

**CapInk** es una aplicación open source en **Rust nativo** para anotar sobre cualquier pantalla en clases en vivo de programación, matemáticas y arquitectura de sistemas. Elimina por completo WebView/Electron para ofrecer latencia sub-10ms, rechazo estricto de palma en pantallas táctiles y tabletas (ELAN MPP y Wacom), mini-toolbar ocultable en OBS/Zoom/Teams, atajos compatibles con teclados **LATAM (`AltGr`)** y **US**, exportación vectorial a PDF/PNG, integración con Stream Deck/OSC y soporte futuro unificado para Android e iOS/iPadOS vía `capink-ffi`.

---

## License

Dual-licensed under either:

- MIT License ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option. Copyright (c) 2026 **CAPDESIS S.A. de C.V.**
