# CapInk (`v0.1.0`)

> **Ultra-low-latency native Rust screen annotation overlay for live coding, teaching, and technical presentations.** *(Architecture v2.1)*

[![CI](https://github.com/CAPDESIS/CapInk/actions/workflows/ci.yml/badge.svg)](https://github.com/CAPDESIS/CapInk/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/CAPDESIS/CapInk?display_name=tag)](https://github.com/CAPDESIS/CapInk/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Website](https://img.shields.io/badge/web-capink.pro-4F7CFF.svg)](https://capink.pro/)
[![Homebrew Formula](https://img.shields.io/badge/homebrew-capink.rb-FBB040.svg)](distribution/homebrew/capink.rb)

CapInk is a pure-Rust, zero-WebView screen annotation workspace engineered by **CAPDESIS S.A. de C.V.** for educators, developers, and live streamers.

- **Website:** [https://capink.pro/](https://capink.pro/)
- **Releases & Prebuilt Binaries:** [GitHub Releases](https://github.com/CAPDESIS/CapInk/releases) · [Homebrew Formula](distribution/homebrew/capink.rb)
- **Docs:** [Architecture](docs/ARCHITECTURE.md) · [Master Plan](docs/PLAN.md) · [Mobile FFI](docs/MOBILE_FFI.md) · [Changelog](CHANGELOG.md)

---

## What's Included in `v0.1.0` (Architecture v2.1)

- **Live GPU Composition + Freeze & Live Zoom:** `Direct2D 1.1 + DirectWrite + DirectComposition` overlay with real desktop Freeze+Live Zoom (`BitBlt` capture -> `ID2D1Bitmap1` -> `Matrix3x2` pan/zoom), `DWMWA_CLOAK` instant toggle, and `256×256` dirty-tile invalidation (**0 idle repaints**).
- **Rich Teaching Toolkit & Multi-Board `BoardDeck`:**
  - Pressure-sensitive pen, highlighter, stroke/area eraser, laser fade, and spotlight vignette.
  - Shift-constrained shapes (lines, arrows, rectangles, ellipses) with filled and dashed styles.
  - Numbered **Step callouts (`1, 2, 3`)** for live step-by-step walkthroughs.
  - Interactive **DirectWrite** on-screen text and Markdown/code blocks.
  - Switchable board backgrounds: Transparent overlay, Whiteboard, Blackboard, and **Grid backgrounds** (`Blank`, `Dots`, `Ruled`, `Grid`).
  - Multi-board `BoardDeck` with **multi-page WinAnsi PDF 1.4 export**, PNG export, and JSON `AppConfig` persistence.
- **High-Frequency Stylus + Strict Palm Rejection:** Windows `GetPointerPenInfoHistory` + dynamic `Wintab32` loader + `WM_POINTERLEAVE` palm proximity reset (`350 ms` post-lift touch guard) and automatic `PEN_FLAG_ERASER` routing.
- **Desktop Shell & Compact Stealth Toolbar:** Win32 Global Hotkeys (`RegisterHotKey` with **US ANSI** and **LATAM `AltGr`-safe** profiles), System Tray (`Shell_NotifyIconW`), and a draggable DPI-aware `WS_EX_NOACTIVATE` Stealth Toolbar (`ToolbarConfig` defaults to `compact: true` with customizable `compact_items` / `full_items`) with single-click `WDA_EXCLUDEFROMCAPTURE` invisibility in OBS/Zoom/Teams.
- **Hardened Security, Protocol & Diagnostics:**
  - Pure-Rust constant-time **RFC 8032 Ed25519** offline license verifier with small-order point rejection (`capink-license`).
  - **XML-AST allowlist SVG sanitizer** (`capink-protocol`) rejecting scripts, event handlers, and unsafe URIs.
  - Hardened **TCP JSON-RPC (`127.0.0.1:9002`) & OSC 1.0 (`127.0.0.1:9001`)** control plane for Stream Deck / Bitfocus Companion / Mobile Companion.
  - Privacy-first `diag.zip` exporter with **user-path, email, and token scrubber** (`capink-diag`).

---

## Verified Metrics & Release Targets (`v0.1.0`)

- **Test Suite:** **`145+` tests on Windows** (including GPU/Win32 platform suites) and **`112+` cross-platform tests on Linux & macOS**.
- **Code Coverage:** **`~94.3%` core/Unix line coverage** measured via `cargo-llvm-cov` (CI enforces `--fail-under-lines 85` on Linux and `--fail-under-lines 70` on Windows).
- **Binary Footprint:** **`~1.5–2.0 MB` single-arch** (`< 2.5 MiB` / `2,621,440` bytes hard CI ceiling) and **`~3.4 MB` macOS Universal** Mach-O.
- **Latency Budgets:** **`< 1 ms p95`** on the synthetic 10,000-segment incremental ink benchmark (`--smoke --bench`), paired with **`< 10 ms`** live overlay responsiveness (`0` idle repaints / `0%` idle CPU).

### Release Targets (6 OS × Arch Targets + Universal)

| Artifact | Target Triple | Status |
|---|---|---|
| `capink-windows-x86_64.exe` | `x86_64-pc-windows-msvc` | **Native GPU Live** |
| `capink-windows-arm64.exe` | `aarch64-pc-windows-msvc` | **Native GPU Live** |
| `capink-macos-arm64` | `aarch64-apple-darwin` | **Core / CLI Ready · Native Overlay In Progress** |
| `capink-macos-x86_64` | `x86_64-apple-darwin` | **Core / CLI Ready · Native Overlay In Progress** |
| `capink-macos-universal` | `arm64` + `x86_64` (`lipo`) | **Core / CLI Ready · Verified on both arches** |
| `capink-linux-x86_64` | `x86_64-unknown-linux-gnu` | **Core / CLI Ready · Native Overlay In Progress** |
| `capink-linux-arm64` | `aarch64-unknown-linux-gnu` | **Core / CLI Ready · Native Overlay In Progress** |
| `capink-ffi` (`dll` / `dylib` / `so` + `capink.h`) | All 6 targets + mobile cross-compile | **FFI Ready** (Android `.so` / iOS `.xcframework` shells downstream) |

---

## Platform Status (Honest Matrix)

| Platform | Current Status | Details |
|---|---|---|
| **Windows 10 / 11 (`x86_64` & `arm64`)** | **Native GPU Live** | Full `Direct2D 1.1 + DirectWrite + DirectComposition` overlay, Freeze+Zoom (`BitBlt` + `ID2D1Bitmap1` + `Matrix3x2`), `GetPointerPenInfoHistory` + `Wintab32` + `WM_POINTERLEAVE`, `RegisterHotKey`, `Shell_NotifyIconW` tray, draggable DPI-aware Stealth Toolbar (`WDA_EXCLUDEFROMCAPTURE`). |
| **macOS (`arm64`, `x86_64`, `universal`)** | **Core / CLI Ready · Native Overlay In Progress** | Core engine, `SoftwareTiledRenderer`, multi-page PDF/PNG export, `AppConfig`, Ed25519 licensing, protocol, diagnostics, and `--smoke --bench` CLI pass natively; `NSWindow` / `NSEvent` overlay shell in progress. |
| **Linux (`x86_64` & `arm64`)** | **Core / CLI Ready · Native Overlay In Progress** | Core engine, `SoftwareTiledRenderer`, multi-page PDF/PNG export, `AppConfig`, Ed25519 licensing, protocol, diagnostics, and `--smoke --bench` CLI pass natively; `XShape` / `zwlr_layer_shell_v1` overlay shell in progress. |
| **Android & iOS / iPadOS** | **FFI Ready** | Stable C-ABI bridge (`crates/capink-ffi` + `crates/capink-ffi/include/capink.h`) ready for downstream Android (`SYSTEM_ALERT_WINDOW` / `.so`) and iOS/iPadOS (`PencilKit` companion / `.xcframework`) shells. See [docs/MOBILE_FFI.md](docs/MOBILE_FFI.md). |

---

## Workspace Architecture

| Crate / App | Role | Safety |
|---|---|---|
| `crates/capink-core` | Normalized vector model, `BoardDeck`, One-Euro filter, palm rejection, 256px dirty tiles, `Q3→Q0` quality controller, Shift-constrained filled/dashed shapes, Step callouts, Grid backgrounds, `ToolbarConfig` compact mode, US/LATAM hotkeys, undo/redo, multi-page WinAnsi PDF 1.4 export | `#![forbid(unsafe_code)]` |
| `crates/capink-render` | `Direct2D 1.1 + DirectWrite + DirectComposition` GPU backend with Freeze+Zoom (`ID2D1Bitmap1` + `Matrix3x2`) & incremental 256px `SoftwareTiledRenderer` + PNG encoder | GPU Win32 / Safe CPU |
| `crates/capink-platform` | Per-monitor DPI v2, `GetPointerPenInfoHistory` + `Wintab32` + `WM_POINTERLEAVE`, `DWMWA_CLOAK`, `WDA_EXCLUDEFROMCAPTURE` draggable toolbar, `RegisterHotKey`, `Shell_NotifyIconW`, `BitBlt` capture; macOS & Linux adapters | OS-isolated `unsafe` |
| `crates/capink-license` | Pure-Rust constant-time RFC 8032 Ed25519 offline-first license verifier with small-order rejection (Stripe/Store billing integrations *Planned for v0.2+*) | `#![forbid(unsafe_code)]` |
| `crates/capink-protocol` | Hardened OSC 1.0 parser/serializer, TCP Stream Deck / Companion JSON-RPC, Mobile Companion sync, XML-AST allowlist SVG sanitizer | `#![forbid(unsafe_code)]` |
| `crates/capink-diag` | Telemetry ring (`p50/p95/p99`), rolling daily logger, privacy-scrubbed `diag.zip` generator (path + email + token redaction) | `#![forbid(unsafe_code)]` |
| `crates/capink-ffi` | Stable C-ABI bridge (`include/capink.h`) for downstream Android (`.so` / `SYSTEM_ALERT_WINDOW`) and iOS/iPadOS (`.xcframework` / `PencilKit`) apps | C-ABI boundary |
| `apps/desktop` | `capink` binary (`AppConfig` persistence, tray, global hotkeys, hardened OSC/TCP listeners, overlay + toolbar, `--smoke`, `--bench`, `--check-env`, `--diag-zip`) | Safe Rust |
| `plugins/streamdeck` | `com.capdesis.capink.sdPlugin` Stream Deck SDK v2 manifest and TCP JSON-RPC bridge (`127.0.0.1:9002`) | JS/JSON |
| `web/site` | Official landing page & interactive HTML5 pressure-ink canvas demo for [`capink.pro`](https://capink.pro/) (Astro + Tailwind v4) | Static Web |

---

## Quick Start (Build & Verify from Source)

### Prerequisites
- Rust `1.90+` (stable toolchain via `rust-toolchain.toml`, MSRV `1.90`)
- Windows 10/11 (MSVC toolchain) for live native GPU overlay / macOS / Linux for Core & CLI
- Node.js `22+` (only for `web/site` and `scripts/generate-icons.mjs`)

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

# Launch interactive overlay + tray + global hotkeys + OSC/TCP bridge
./target/release/capink
```

### Homebrew (macOS / Linux)

```bash
brew install --formula distribution/homebrew/capink.rb
```

### Landing Website (`web/site`)

```bash
cd web/site
npm ci
npm run build
```

---

## Documentation & Community

- [Changelog (`CHANGELOG.md`)](CHANGELOG.md)
- [Contributing Guide (`CONTRIBUTING.md`)](CONTRIBUTING.md)
- [Security Policy (`SECURITY.md`)](SECURITY.md)
- [Code of Conduct (`CODE_OF_CONDUCT.md`)](CODE_OF_CONDUCT.md)
- [Master Architecture & Product Plan (`docs/PLAN.md`)](docs/PLAN.md)
- [System Architecture (`docs/ARCHITECTURE.md`)](docs/ARCHITECTURE.md)
- [Mobile FFI Guide (`docs/MOBILE_FFI.md`)](docs/MOBILE_FFI.md)
- [Homebrew Formula (`distribution/homebrew/capink.rb`)](distribution/homebrew/capink.rb)

---

## Resumen en Español

**CapInk `v0.1.0`** *(Arquitectura v2.1)* es una aplicación open source en **Rust nativo** para anotar sobre cualquier pantalla en clases en vivo de programación, matemáticas y arquitectura de sistemas. Elimina por completo WebView/Electron para ofrecer una respuesta de overlay en vivo `< 10 ms` en Windows (`Direct2D 1.1 + DirectWrite + DirectComposition`, y `< 1 ms p95` en el benchmark sintético incremental de 10k segmentos), Zoom+Congelado real (`BitBlt` + `ID2D1Bitmap1` + `Matrix3x2`), texto interactivo con Markdown/código, callouts numerados (`1, 2, 3`), figuras geométricas con relleno/guiones y restricción `Shift`, fondos con cuadrícula, multi-pizarra `BoardDeck` con exportación PDF multipágina, `AppConfig` persistente (con modo compacto por defecto en la barra flotante), rechazo estricto de palma (`GetPointerPenInfoHistory` + `Wintab32` + `WM_POINTERLEAVE`), mini-toolbar arrastrable ocultable en OBS/Zoom/Teams (`WDA_EXCLUDEFROMCAPTURE`), hotkeys globales (`RegisterHotKey` compatibles con **LATAM `AltGr`** y **US**), bandeja del sistema (`Shell_NotifyIconW`), verificador Ed25519 RFC 8032 en tiempo constante, sanitizador SVG por AST XML, `145+` pruebas en Windows (`112+` multiplataforma en Linux/macOS) con `~94.3%` de cobertura de línea core/Unix y binarios de `~1.5–2.0 MB` (`~3.4 MB` macOS Universal) junto con FFI C-ABI para Android e iOS/iPadOS.

---

## License

Dual-licensed under either:

- MIT License ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option. Copyright (c) 2026 **CAPDESIS S.A. de C.V.**
