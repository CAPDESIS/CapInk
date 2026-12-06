# CapInk (`v0.1.0`)

> **Ultra-low-latency native Rust screen annotation overlay for live coding, teaching, and technical presentations.** *(Architecture v2.1)*

[![CI](https://github.com/CAPDESIS/CapInk/actions/workflows/ci.yml/badge.svg)](https://github.com/CAPDESIS/CapInk/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/CAPDESIS/CapInk?display_name=tag)](https://github.com/CAPDESIS/CapInk/releases)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Website](https://img.shields.io/badge/web-capink.pro-4F7CFF.svg)](https://capink.pro/)
[![Homebrew Formula](https://img.shields.io/badge/homebrew-capink.rb-FBB040.svg)](distribution/homebrew/capink.rb)

CapInk is a pure-Rust, zero-WebView screen annotation workspace engineered by **CAPDESIS S.A. de C.V.** for educators, developers, and live streamers.

- **Website:** [https://capink.pro/](https://capink.pro/) (including [Interactive Feature & Competitor Comparison](https://capink.pro/#compare))
- **Releases & Prebuilt Binaries:** [GitHub Releases](https://github.com/CAPDESIS/CapInk/releases) · [Homebrew Formula Template](distribution/homebrew/capink.rb)
- **Docs:** [Architecture](docs/ARCHITECTURE.md) · [Competitor Comparison](docs/COMPARISON.md) · [Hardware Profiles](docs/HARDWARE_PROFILES.md) · [Master Plan](docs/PLAN.md) · [Security & Compliance](docs/SECURITY_COMPLIANCE.md) · [Mobile FFI](docs/MOBILE_FFI.md) · [Changelog](CHANGELOG.md)

---

## What's Included in `v0.1.0` (Architecture v2.1)

- **Live GPU Composition + Freeze & Live Zoom:** `Direct2D 1.1 + DirectWrite + DirectComposition` overlay with real desktop Freeze+Live Zoom (`BitBlt` capture -> `ID2D1Bitmap1` -> `Matrix3x2` pan/zoom), `DWMWA_CLOAK` instant toggle, full-cache incremental composition (`committed_cache`), and `256×256` dirty-tile invalidation (`240Hz+` stylus input · **0 idle repaints**).
- **Rich Teaching Toolkit & Multi-Board `BoardDeck`:**
  - Pressure-sensitive pen, highlighter, **Rainbow Ink**, **Privacy Redact / Mosaic**, stroke/area eraser, laser fade, spotlight vignette, **Zoom Loupe**, **Click Ripples**, **Break Timer**, and **keylogger-free Action HUD**.
  - Shift-constrained shapes (lines, arrows, rectangles, ellipses) with filled and dashed styles.
  - Numbered **Step callouts (`1, 2, 3`)** for live step-by-step walkthroughs.
  - Interactive **DirectWrite** on-screen text and Markdown/code blocks.
  - Switchable board backgrounds: Transparent overlay, Whiteboard, Blackboard, and **Grid backgrounds** (`Blank`, `Dots`, `Ruled`, `Grid`).
  - Multi-board `BoardDeck` with **multi-page WinAnsi PDF 1.4 export**, PNG export, and JSON `AppConfig` persistence.
- **High-Frequency Stylus + Strict Palm Rejection:** Windows `GetPointerPenInfoHistory` + dynamic `Wintab32` loader + `WM_POINTERLEAVE` palm proximity reset (`350 ms` post-lift touch guard) and automatic `PEN_FLAG_ERASER` routing.
- **Desktop Shell, Themes, EN/ES i18n, Multi-Monitor & Accessibility:**
  - Full **English & Spanish (`system` / `en-US` / `es-ES`)** localization (`capink_core::i18n`) across tooltips, tray/context menus, window titles, and hardware advisories, plus **Light / Dark / High-Contrast / System** live theme switching (`WM_SETTINGCHANGE`, `WM_SYSCOLORCHANGE`, `WM_THEMECHANGED`).
  - **Multi-monitor & Ultrawide support:** Span across `AllMonitors` (`virtual_desktop_rect`), follow `ActiveMonitor` under cursor on reveal, or lock to `SpecificMonitor { index }`, with responsive clamping on compact screens and ergonomic corner insets on ultrawide displays (`3440×1440` / `5120×1440`).
  - **Accessibility & Click Protection:** Respects OS `prefers-reduced-motion` (`SPI_GETCLIENTAREAANIMATION` + user override) and includes `ActionDebouncer` (`220ms` toggle cooldown, `350ms`+single-flight export lock, zero lag on `Undo`/`Redo`/`Color`).
  - **Hardware-Adaptive CPU & GPU Scaling:** Runtime probes for 1–64+ logical CPU cores (work-stealing `SoftwareTiledRenderer`), SIMD tier, RAM, AC/battery power, and NVIDIA/AMD/Intel DXGI adapters (`Auto` / `Eco` / `Balanced` / `Performance` / `Ultra` profiles with honest user overrides and non-blocking `ProfileAdvisory`).
  - Win32 Global Hotkeys (`RegisterHotKey` with **US ANSI** and **LATAM `AltGr`-safe** profiles), System Tray (`Shell_NotifyIconW` with **`Board Mode`**, **`Monitor Target`**, **`Theme`**, **`Language`**, **`Performance Profile`**, **`Reduced Motion`**, and **`Export Diagnostics (diag.zip)`**), and a DPI-aware `WS_EX_NOACTIVATE` Stealth Toolbar (`WDA_EXCLUDEFROMCAPTURE`).
- **Hardened Security, Protocol & Diagnostics:**
  - Pure-Rust constant-time **RFC 8032 Ed25519** offline license verifier with small-order point rejection (`capink-license`).
  - **XML-AST allowlist SVG sanitizer** (`capink-protocol`) rejecting scripts, event handlers, and unsafe URIs.
  - Hardened **TCP JSON-RPC (`127.0.0.1:9002`) & OSC 1.0 (`127.0.0.1:9001`)** control plane for Stream Deck / Bitfocus Companion / Mobile Companion (`require_auth: true` default enforces constant-time SHA-256 `auth_token` checks on TCP and rejects unauthenticated side-effect OSC commands `ExportPdf`, `ScreenshotClipboard`, and `ToggleToolbarCaptureVisibility`).
  - Privacy-first `diag.zip` exporter with **user-path, email, and token scrubber** (`capink-diag`).
  - **Compliance & Binary Hardening ([`docs/SECURITY_COMPLIANCE.md`](docs/SECURITY_COMPLIANCE.md)):** Traceability to **NIST SP 800-218 (SSDF)**, **MITRE ATT&CK**, and **OWASP Top 10 / ASVS**, enforced by `cargo audit` + `npm audit` zero-CVE CI gates, Windows `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` DLL hardening, MSVC Control Flow Guard (`/guard:cf`) + `/CETCOMPAT` & Linux Full RELRO, and a strict `<meta>` CSP on `https://capink.pro/`.

---

## Verified Metrics & Release Targets (`v0.1.0`)

- **Test Suite:** **`298` tests on Windows** (full workspace unit, WARP/D2D, Win32 HWND, FFI, CLI & TCP concurrency suites) plus **`200+` cross-platform tests on Linux & macOS**.
- **Code Coverage:** Automated **`cargo-llvm-cov`** CI gates enforce **`>= 85%` line coverage on both Windows and Linux** (`--fail-under-lines 85`).
- **Binary & Memory Footprint:** **`2,456,064` bytes (`2.34 MiB`) measured Windows x64 single-arch release** (`< 2.5 MiB` / `2,621,440` bytes hard CI ceiling; **`~3.4 MB` macOS Universal** Mach-O); **`9,188 KiB` (`~9.0 MiB`) measured startup RSS** (`<= 24 MiB` Win / `<= 16 MiB` Unix `P09` gate) and **`~20–45 MB` active GPU working set**.
- **Latency Budgets:** **`29 µs p50` / `87 µs p95`** (`P07` 120 Hz incremental frame) and **`1,218 µs` (`1.22 ms`) `p95`** (`413 µs` `p50`, `20,270 seg/s` on Zenbook Intel Arc 140V; `< 16 ms` CI gate) on the 10,000-segment CPU benchmark via `--smoke --bench --json`, paired with **`< 10 ms`** live interactive GPU overlay target (`240Hz+` stylus input · `0` idle repaints / `0%` idle CPU).

### Release Targets (6 OS × Arch Targets + Universal)

| Artifact | Target Triple | Status |
|---|---|---|
| `capink-windows-x86_64.exe` | `x86_64-pc-windows-msvc` | **Native GPU Live** |
| `capink-windows-arm64.exe` | `aarch64-pc-windows-msvc` | **Native GPU Live** |
| `capink-macos-arm64` | `aarch64-apple-darwin` | **Core / CLI / Headless Control Bridge Ready · Native Overlay In Progress** |
| `capink-macos-x86_64` | `x86_64-apple-darwin` | **Core / CLI / Headless Control Bridge Ready · Native Overlay In Progress** |
| `capink-macos-universal` | `arm64` + `x86_64` (`lipo`) | **Core / CLI / Headless Control Bridge Ready · Verified on both arches** |
| `capink-linux-x86_64` | `x86_64-unknown-linux-gnu` | **Core / CLI / Headless Control Bridge Ready · Native Overlay In Progress** |
| `capink-linux-arm64` | `aarch64-unknown-linux-gnu` | **Core / CLI / Headless Control Bridge Ready · Native Overlay In Progress** |
| `capink-ffi` (`dll` / `dylib` / `so` + `capink.h`) | All 6 targets + mobile cross-compile | **FFI Ready** (38 C-ABI exports; Android `.so` / iOS `.xcframework` shells downstream) |

---

## Platform Status (Honest Matrix)

| Platform | Current Status | Details |
|---|---|---|
| **Windows 10 / 11 (`x86_64` & `arm64`)** | **Native GPU Live** | Full `Direct2D 1.1 + DirectWrite + DirectComposition` overlay (`committed_cache`), Freeze+Zoom (`BitBlt` + `ID2D1Bitmap1` + `Matrix3x2`), `GetPointerPenInfoHistory` + `Wintab32` + `WM_POINTERLEAVE`, `RegisterHotKey`, `Shell_NotifyIconW` tray (`Board Mode`, `Switch Monitor`, `diag.zip`), active-monitor draggable DPI-aware Stealth Toolbar (`WDA_EXCLUDEFROMCAPTURE`). |
| **macOS (`arm64`, `x86_64`, `universal`)** | **Core / CLI / Headless Control Bridge Ready · Native Overlay In Progress** | Core engine, `SoftwareTiledRenderer`, multi-page PDF/PNG export, `AppConfig`, Ed25519 licensing, OSC/TCP control bridge, diagnostics, and `P01–P09` `--smoke --bench` CLI pass natively; `NSWindow` / `NSEvent` overlay shell in progress. |
| **Linux (`x86_64` & `arm64`)** | **Core / CLI / Headless Control Bridge Ready · Native Overlay In Progress** | Core engine, `SoftwareTiledRenderer`, multi-page PDF/PNG export, `AppConfig`, Ed25519 licensing, OSC/TCP control bridge, diagnostics, and `P01–P09` `--smoke --bench` CLI pass natively; `XShape` / `zwlr_layer_shell_v1` overlay shell in progress. |
| **Android & iOS / iPadOS** | **FFI Ready** | Stable 38-function C-ABI bridge (`crates/capink-ffi` + `crates/capink-ffi/include/capink.h`) ready for downstream Android (`SYSTEM_ALERT_WINDOW` / `.so`) and iOS/iPadOS (`PencilKit` companion / `.xcframework`) shells. See [docs/MOBILE_FFI.md](docs/MOBILE_FFI.md). |

---

## Workspace Architecture

| Crate / App | Role | Safety |
|---|---|---|
| `crates/capink-core` | Normalized vector model, `BoardDeck`, One-Euro filter, palm rejection, 256px dirty tiles, `Q3→Q0` hysteresis quality controller, Shift-constrained filled/dashed shapes, Step callouts, Grid backgrounds, `ToolbarConfig` compact mode + responsive ultrawide layout, EN/ES `i18n`, `hardware` profiles, `ActionDebouncer`, US/LATAM hotkeys, undo/redo, multi-page WinAnsi PDF 1.4 export | `#![forbid(unsafe_code)]` |
| `crates/capink-render` | `Direct2D 1.1 + DirectWrite + DirectComposition` GPU backend with DXGI vendor/tier adapter selection, dynamic DirectWrite locale, `committed_cache` + Freeze+Zoom (`ID2D1Bitmap1` + `Matrix3x2`) & work-stealing up-to-64-thread 256px `SoftwareTiledRenderer` + PNG encoder | GPU Win32 / Safe CPU |
| `crates/capink-platform` | Per-monitor DPI v2, `AllMonitors`/`ActiveMonitor`/`SpecificMonitor`, live Light/Dark/High-Contrast OS theme & locale probes, `GetPointerPenInfoHistory` + `Wintab32` + `WM_POINTERLEAVE`, CPU/RAM/GPU/power probes, `DWMWA_CLOAK`, `WDA_EXCLUDEFROMCAPTURE` stealth toolbar, `RegisterHotKey`, `Shell_NotifyIconW`, `BitBlt` capture; macOS & Linux adapters | OS-isolated `unsafe` |
| `crates/capink-license` | Pure-Rust constant-time RFC 8032 Ed25519 offline-first license verifier with small-order rejection (Stripe/Store billing integrations *Planned for v0.2+*) | `#![forbid(unsafe_code)]` |
| `crates/capink-protocol` | Hardened OSC 1.0 parser/serializer, TCP Stream Deck / Companion JSON-RPC, Mobile Companion sync, XML-AST allowlist SVG sanitizer | `#![forbid(unsafe_code)]` |
| `crates/capink-diag` | Telemetry ring (`p50/p95/p99`), rolling daily logger, privacy-scrubbed `diag.zip` generator (path + email + token redaction) | `#![forbid(unsafe_code)]` |
| `crates/capink-ffi` | Stable 38-function C-ABI bridge (`include/capink.h`) for downstream Android (`.so` / `SYSTEM_ALERT_WINDOW`) and iOS/iPadOS (`.xcframework` / `PencilKit`) apps | C-ABI boundary |
| `apps/desktop` | `capink` binary (`AppConfig` persistence, CLI overrides `--profile`/`--lang`/`--theme`/`--monitor`, tray, global hotkeys, hardened OSC/TCP listeners, overlay + toolbar, `P01–P09` `--smoke`, `--bench`, `--check-env`, `--diag-zip`) | `#![forbid(unsafe_code)]` |
| `plugins/streamdeck` | `com.capdesis.capink.sdPlugin` Stream Deck SDK v2 plugin (21 actions with multi-state icons, Property Inspector `pi.html`/`pi.js`, & TCP JSON-RPC bridge `127.0.0.1:9002`) | JS/JSON |
| `web/site` | Official landing page, Light/Dark/System zero-FOUC theme switcher, full EN/ES UI, `#compare` matrix, & HTML5 pressure-ink canvas demo for [`capink.pro`](https://capink.pro/) (Astro + Tailwind v4) | Static Web |

---

## Quick Start (Build & Verify from Source)

### Prerequisites
- Rust `1.90+` (stable toolchain via `rust-toolchain.toml`, MSRV `1.90`)
- Windows 10/11 (MSVC toolchain) for live native GPU overlay / macOS / Linux for Core, CLI & Headless Control Bridge
- Node.js `22+` (only for `web/site` and `scripts/generate-icons.mjs`)

### Build, Test, and Deterministic Anti-False-Positive Suite

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --bin capink

# Run deterministic P01–P09 smoke + benchmark suite
./target/release/capink --smoke --bench

# Inspect live monitors, CPU/GPU hardware profile, DPI scales, Wintab32 & Direct2D availability
./target/release/capink --check-env

# Override language, theme, hardware profile, or target monitor from CLI
./target/release/capink --lang es --theme dark --profile auto --monitor active --check-env --json

# Launch interactive overlay + tray + global hotkeys + OSC/TCP bridge
./target/release/capink
```

### Homebrew Release Formula Template (macOS / Linux)

`distribution/homebrew/capink.rb` is a **release formula template**: its `sha256` digests must be populated from `SHA256SUMS.txt` once the `v0.1.0` GitHub Release tag is published before installing from a tap or formula:

```bash
# After populating v0.1.0 sha256 digests from SHA256SUMS.txt:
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
- [Security & Compliance Mapping (`docs/SECURITY_COMPLIANCE.md`)](docs/SECURITY_COMPLIANCE.md)
- [Code of Conduct (`CODE_OF_CONDUCT.md`)](CODE_OF_CONDUCT.md)
- [Master Architecture & Product Plan (`docs/PLAN.md`)](docs/PLAN.md)
- [System Architecture (`docs/ARCHITECTURE.md`)](docs/ARCHITECTURE.md)
- [Mobile FFI Guide (`docs/MOBILE_FFI.md`)](docs/MOBILE_FFI.md)
- [Competitor Comparison (`docs/COMPARISON.md`)](docs/COMPARISON.md)
- [Hardware & Multi-Core GPU Profiles (`docs/HARDWARE_PROFILES.md`)](docs/HARDWARE_PROFILES.md)
- [AI Coding Agent Guides (`AGENTS.md`, `CLAUDE.md`)](AGENTS.md)
- [Homebrew Formula Template (`distribution/homebrew/capink.rb`)](distribution/homebrew/capink.rb)

---

## Resumen en Español

**CapInk `v0.1.0`** *(Arquitectura v2.1)* es una aplicación open source en **Rust nativo** para anotar sobre cualquier pantalla en clases en vivo de programación, matemáticas y arquitectura de sistemas. Elimina por completo WebView/Electron para ofrecer un overlay GPU en vivo en Windows (`Direct2D 1.1 + DirectWrite + DirectComposition` con selección de adaptador NVIDIA/AMD/Intel DXGI, entrada de lápiz `240Hz+`, `0` repintados en reposo y `< 1.3 ms p95` observado / `< 1 ms p95` base pre-superset en el benchmark sintético incremental de CPU de 10k segmentos — `< 16 ms` gate CI, con rasterizador paralelo multi-núcleo `RenderWorkerPool` y perfiles `Auto`/`Eco`/`Balanced`/`Performance`/`Ultra` con advertencias locales no bloqueantes), Zoom+Congelado real (`BitBlt` BGRA + `ID2D1Bitmap1` + `Matrix3x2` + paneo), **Privacy Redact/Mosaic**, **Break Timer**, **Zoom Loupe**, **Click Ripples**, **Rainbow Ink**, **Action HUD sin keylogging**, texto interactivo con Markdown/código, callouts numerados (`1, 2, 3`), figuras geométricas con relleno/guiones y restricción `Shift`, fondos con cuadrícula, multi-pizarra `BoardDeck` con exportación PDF multipágina y PNG, idioma **Inglés/Español (`EN/ES`)** reactivo sin strings hardcodeados, temas **Sistema / Claro / Oscuro / Alto Contraste** reactivos en vivo, soporte **multi-monitor (`AllMonitors` / `ActiveMonitor` / `SpecificMonitor`) y ultrawide**, accesibilidad `prefers-reduced-motion`, antirrebote sin asignaciones (`ActionDebouncer`), rechazo estricto de palma, mini-toolbar horizontal/vertical con auto-ocultamiento ocultable en OBS/Zoom/Teams (`WDA_EXCLUDEFROMCAPTURE`), hotkeys globales compatibles con **LATAM `AltGr`**, bandeja del sistema con menú completo y autostart, plugin Stream Deck SDK v2 (21 acciones), verificador Ed25519 RFC 8032, sanitizador SVG por AST XML, trazabilidad de cumplimiento ([`docs/SECURITY_COMPLIANCE.md`](docs/SECURITY_COMPLIANCE.md)), comparativa transparente de 9 herramientas ([`docs/COMPARISON.md`](docs/COMPARISON.md) y `https://capink.pro/#compare`), **`>= 85%` gate de cobertura en CI (`90%+` objetivo)**, RSS inicial `<= 24 MiB` Win (`~9.0 MiB` medido) / `<= 16 MiB` Unix (`P09`) y binarios de `< 2.5 MiB` (`2,456,064` bytes medido) junto con 38 exportaciones FFI C-ABI para Android e iOS/iPadOS.

---

## License

Dual-licensed under either:

- MIT License ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option. Copyright (c) 2026 **CAPDESIS S.A. de C.V.**
