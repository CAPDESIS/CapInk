<div align="center">
  <img src="assets/icons/capink-icon.svg" alt="CapInk Logo" width="88" height="88" />
  <h1>CapInk (<code>v0.2.1</code>)</h1>
  <p>
    <strong>Ultra-low-latency native Rust screen annotation overlay for live coding, teaching, and technical presentations.</strong>
    <br />
    <em>(Architecture v2.1 · Zero WebView · Zero Idle Repaints)</em>
  </p>

  <p>
    <a href="https://github.com/CAPDESIS/CapInk/actions/workflows/ci.yml"><img src="https://github.com/CAPDESIS/CapInk/actions/workflows/ci.yml/badge.svg" alt="CI" /></a>
    <a href="https://github.com/CAPDESIS/CapInk/releases"><img src="https://img.shields.io/github/v/release/CAPDESIS/CapInk?display_name=tag" alt="Release" /></a>
    <a href="#license"><img src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg" alt="License: MIT OR Apache-2.0" /></a>
    <a href="https://capink.pro/"><img src="https://img.shields.io/badge/web-capink.pro-4F7CFF.svg" alt="Website capink.pro" /></a>
    <a href="distribution/homebrew/capink.rb"><img src="https://img.shields.io/badge/homebrew-capink.rb-FBB040.svg" alt="Homebrew Formula" /></a>
  </p>

  <p>
    <a href="https://capink.pro/">Live Demo &amp; Website</a> ·
    <a href="#screenshots--feature-showcase">Screenshots</a> ·
    <a href="#measured-multi-platform-benchmarks--coverage">Benchmarks &amp; Coverage</a> ·
    <a href="#packaging--release-assets">Packaging &amp; Downloads</a> ·
    <a href="docs/COMPARISON.md">9-Tool Comparison</a> ·
    <a href="#resumen-en-español">Español</a>
  </p>
</div>

---

CapInk is a pure-Rust, zero-WebView screen annotation workspace engineered by **CAPDESIS S.A. de C.V.** for educators, developers, and live streamers.

- **Website:** [https://capink.pro/](https://capink.pro/) (including [Interactive Canvas Demo](https://capink.pro/#demo) & [9-Tool Competitor Comparison](https://capink.pro/#compare))
- **Releases & Prebuilt Binaries:** [GitHub Releases](https://github.com/CAPDESIS/CapInk/releases) · [Homebrew Formula (`v0.2.1`)](distribution/homebrew/capink.rb)
- **Docs:** [User Manual (Markdown)](docs/USER_MANUAL.md) · [User Manual (PDF)](docs/CapInk-User-Manual.pdf) · [Architecture](docs/ARCHITECTURE.md) · [Competitor Comparison](docs/COMPARISON.md) · [Hardware Profiles](docs/HARDWARE_PROFILES.md) · [Master Plan](docs/PLAN.md) · [Security & Compliance](docs/SECURITY_COMPLIANCE.md) · [Mobile FFI](docs/MOBILE_FFI.md) · [Changelog](CHANGELOG.md)

---

## Screenshots & Feature Showcase

### Native Rust Ink Engine (`1440×810` Blackboard + Dot-Grid Render)

Rendered directly by `SoftwareTiledRenderer::export_png_bytes()` from `CapInkEngine` (`256×256` dirty tiles): Markdown & code cards, amber highlighter sweep, HSV Rainbow Ink wave, circular Zoom Loupe (`2.5×`), translucent filled/dashed geometry, numbered Step callouts (`1, 2, 3`), Privacy Redact mosaic, Break Timer HUD, Click Ripple ring, and keylogger-free Action HUD.

<p align="center">
  <img src="docs/screenshots/capink-engine-showcase.png" alt="CapInk native engine showcase: Markdown code card, Rainbow Ink, Zoom Loupe, Privacy Redact Mosaic, Break Timer HUD, Click Ripples, Step Callouts, and Action HUD" width="100%" />
</p>

### Interactive Stealth Pill Toolbar & Canvas (`capink.pro/#demo`)

<table>
  <tr>
    <td width="50%" align="center">
      <img src="docs/screenshots/capink-demo-dark.png" alt="CapInk Dark Mode interactive demo with 256px Dirty Tiles, Break Timer, Rainbow Ink, Redact Mosaic, and Step badges" width="100%" />
      <br />
      <sub><strong>Dark Theme:</strong> <code>256px</code> Dirty-Tile grid overlay, live <code>BREAK</code> Timer HUD, Redact Mosaic, Step callouts, and Rainbow Ink.</sub>
    </td>
    <td width="50%" align="center">
      <img src="docs/screenshots/capink-demo-light.png" alt="CapInk Light Mode interactive demo with active Stealth Pill slider, Privacy Redact mosaic, and Rainbow Ink" width="100%" />
      <br />
      <sub><strong>Light Theme (WCAG AA+):</strong> Animated active pill slider, system-synced light palette, Privacy Redact mosaic, and Rainbow Ink.</sub>
    </td>
  </tr>
</table>

### Measured Proof Cards & 9-Tool Competitor Matrix (`capink.pro/#compare`)

<p align="center">
  <img src="docs/screenshots/capink-compare-matrix.png" alt="CapInk Measured Reproducible Proof Cards and 9-tool technical comparison matrix against Epic Pen Pro, ZoomIt, Presentify, ScreenBrush, Cursor Pro, ppInk/gInk, Flameshot, and Gromit-MPX" width="100%" />
</p>

---

## What's Included in `v0.2.1` (Architecture v2.1)

- **Live GPU Composition + Adaptive Refresh (`60–480Hz+`) + Freeze & Live Zoom:** `Direct2D 1.1 + DirectWrite + DirectComposition` overlay (`Present(0, 0)` unthrottled under `Auto` / `Uncapped`, adaptive `Auto / 60 / 120 / 144 / 240 / 360 / Uncapped` FPS cap via Tray or `--max-fps`) with real desktop Freeze+Live Zoom (`BitBlt` capture -> `ID2D1Bitmap1` -> `Matrix3x2` pan/zoom), `DWMWA_CLOAK` instant toggle, full-cache incremental composition (`committed_cache`), and `256×256` dirty-tile invalidation (`240Hz+` stylus input · **0 idle repaints**).
- **Rich Teaching Toolkit & Multi-Board `BoardDeck`:**
  - Pressure-sensitive pen, highlighter, **Rainbow Ink**, **Privacy Redact / Mosaic**, stroke/area eraser, laser fade, spotlight vignette, **Zoom Loupe**, **Click Ripples**, **Break Timer**, and **keylogger-free Action HUD**.
  - Shift-constrained shapes (lines, arrows, rectangles, ellipses) with filled and dashed styles.
  - Numbered **Step callouts (`1, 2, 3`)** for live step-by-step walkthroughs.
  - Interactive **DirectWrite** on-screen text and Markdown/code blocks with selectable Windows/preset fonts (`Segoe UI`, `Consolas`, `Cascadia Code`, `Georgia`, etc.), bold/italic, optional contrast backdrop card, clipboard paste, and double-click re-editing with Undo/Redo.
  - **Text Fonts & Styling Controls:** 10 curated presets + full DirectWrite system font enumeration on Windows, `Ctrl+B`/`Ctrl+I`/`Ctrl+K`/`Ctrl+V`, multi-line caret navigation, live formatting while typing, PDF Base-14 Bold/Italic + backdrop card export, Win32 Settings window controls, Tray `Text Style` submenu, OSC `/capink/text_font` + `/capink/text_backdrop`, 41 AltGr-safe hotkey actions (`CycleTextFont`, `ToggleTextBackdrop`, `ToggleCursorHighlight`, `ToggleCameraBubble`, `ToggleKeyCastHud`), and interactive web demo typography controls.
  - **Presenter Studio Pack (`Cursor Halo`, `Floating Camera Bubble`, `KeyCast HUD`):**
    - **Persistent Click-Through Cursor Highlight Halo (`Ctrl+Shift+Alt+H`):** Direct2D/CPU glow ring tracking the pointer even during `click_through` mode (`CURSOR_HALO_TIMER_ID`, zero repaints when stationary), customizable amber/blue/pink/green palette & size via Tray, Settings, and OSC `/capink/cursor_highlight`.
    - **Native Floating Camera Bubble (`Ctrl+Shift+Alt+V`):** Windows Media Foundation (`IMFSourceReader`, `NV12`/`YUY2`/`RGB24`/`RGB32`) premultiplied `UpdateLayeredWindow` studio bubble with **6 shapes** (Circle, Rounded Square, Squircle, Oval, 3:4 Portrait, 16:9), **5 color LUT filters** (compile-time const LUTs), **4 ring lights**, `1.0x-3.0x` zoom (`Ctrl+Wheel`), soft shadow, opacity, name tag, `WDA_EXCLUDEFROMCAPTURE` OBS hide toggle, division-free DDA resampling, immediate capture shutdown before `DestroyWindow` (hardware LED off), and strict MITRE `T1125` privacy defaults (never starts open on launch; unauthenticated OSC `/capink/camera/toggle` blocked under `require_auth: true`).
    - **100% Keylogger-Free Multi-Pill KeyCast HUD (`Ctrl+Shift+Alt+K`):** Displays up to 4 expiring shortcut/mouse pills (`RegisterHotKey` actions, `Ctrl+B/I/F/K/V`, `Esc`, canvas clicks/wheel, and OSC `/capink/keycast`) with strict `0` MITRE `T1056.001` keyboard hooks.
  - Switchable board backgrounds: Transparent overlay, Whiteboard, Blackboard, and **Grid backgrounds** (`Blank`, `Dots`, `Ruled`, `Grid`).
  - Multi-board `BoardDeck` with **multi-page WinAnsi PDF 1.4 export**, PNG export, and JSON `AppConfig` persistence.
- **High-Frequency Stylus + Strict Palm Rejection:** Windows `GetPointerPenInfoHistory` + dynamic `Wintab32` loader + `WM_POINTERLEAVE` palm proximity reset (`350 ms` post-lift touch guard) and automatic `PEN_FLAG_ERASER` routing.
- **Desktop Shell, Themes, EN/ES i18n, Multi-Monitor & Accessibility:**
  - Full **English & Spanish (`system` / `en-US` / `es-ES`)** localization (`capink_core::i18n`) across tooltips, tray/context menus, window titles, and hardware advisories, plus **Light / Dark / High-Contrast / System** live theme switching (`WM_SETTINGCHANGE`, `WM_SYSCOLORCHANGE`, `WM_THEMECHANGED`).
  - **Multi-monitor & Ultrawide support:** Span across `AllMonitors` (`virtual_desktop_rect`), follow `ActiveMonitor` under cursor on reveal, or lock to `SpecificMonitor { index }`, with responsive clamping on compact screens and ergonomic corner insets on ultrawide displays (`3440×1440` / `5120×1440`).
  - **Accessibility & Click Protection:** Respects OS `prefers-reduced-motion` (`SPI_GETCLIENTAREAANIMATION` + user override) and includes `ActionDebouncer` (`220ms` toggle cooldown, `350ms`+single-flight export lock, zero lag on `Undo`/`Redo`/`Color`).
  - **Hardware-Adaptive CPU & GPU Scaling:** Runtime probes for 1–64+ logical CPU cores (work-stealing `SoftwareTiledRenderer`), SIMD tier, RAM, AC/battery power, and NVIDIA/AMD/Intel DXGI adapters (`Auto` / `Eco` / `Balanced` / `Performance` / `Ultra` profiles with honest user overrides and non-blocking `ProfileAdvisory`).
  - Win32 Global Hotkeys (`RegisterHotKey` with **US ANSI** and **LATAM `AltGr`-safe** profiles), System Tray (`Shell_NotifyIconW`), and a DPI-aware `WS_EX_NOACTIVATE` Stealth Toolbar (`WDA_EXCLUDEFROMCAPTURE`).
- **Hardened Security, Protocol & Diagnostics:**
  - Pure-Rust constant-time **RFC 8032 Ed25519** offline license verifier with small-order point rejection (`capink-license`).
  - **XML-AST allowlist SVG sanitizer** (`capink-protocol`) rejecting scripts, event handlers, and unsafe URIs.
  - Hardened **TCP JSON-RPC (`127.0.0.1:9002`) & OSC 1.0 (`127.0.0.1:9001`)** control plane for the **23-action Stream Deck SDK v2** plugin (`require_auth: true` default enforces constant-time SHA-256 `auth_token` checks).
  - Privacy-first `diag.zip` exporter with **user-path, email, and token (`CAPINK1.*`, `auth_token`, `license_token`) scrubber** (`capink-diag`).
  - Cryptographic **`CAPINK-UPDATE-V1`** update manifest verifier (`Ed25519` + constant-time `SHA-256`) and dual **Free OSS (manual GitHub Releases)** vs. **Pro Account (signed continuous auto-updates)** channel model ([`docs/MONETIZATION_AND_UPDATES.md`](docs/MONETIZATION_AND_UPDATES.md)).
  - **Compliance & Binary Hardening ([`docs/SECURITY_COMPLIANCE.md`](docs/SECURITY_COMPLIANCE.md)):** Traceability to **NIST SP 800-218 (SSDF)**, **MITRE ATT&CK**, and **OWASP Top 10 / ASVS**, `cargo audit` + `npm audit` zero-CVE CI gates, Windows DLL hardening, MSVC `/guard:cf` + `/CETCOMPAT`, Linux Full RELRO, and `<meta>` CSP (`script-src 'self'`) on `https://capink.pro/`.

---

## Measured Multi-Platform Benchmarks & Coverage

- **Test Suite & Code Coverage (CI run [`48624236792`](https://github.com/CAPDESIS/CapInk/actions/runs/48624236792), `main` @ `22304c0`):** `346` passing workspace tests on Windows (`windows-x86_64` and `windows-arm64`) and `250` on Linux and macOS (`0` failed). Raw `cargo llvm-cov` line coverage: **`92.20%` Linux / `86.30%` Windows** (`TOTAL` row of the `Code Coverage` jobs). The CI gate (`--fail-under-lines 85`) now runs on `ubuntu-latest`, `windows-latest` and `macos-latest`, with extra per-module floors for the Windows overlay and camera modules (`windows/overlay.rs` `>= 65%`, `windows/camera.rs` `>= 60%`) and the macOS platform module (`capink-platform/src/macos.rs` `>= 85%`). These figures change with every merge: the latest values are always in the Step Summary of the newest `CI` run on `main`.
- **Measured `--smoke --bench --json` Results (same CI run `48624236792`, GitHub-hosted runners, release builds; `P03` = 10k-segment frame bench, `P09` = startup RSS):**

| Target / Environment | `P03` 10k-Seg `p50` | `P03` 10k-Seg `p95` | `P09` Startup RSS | Throughput | Status / Gate (`< 16 ms p95`, `< 2.5 MiB`) |
|---|---|---|---|---|---|
| **`windows-x86_64` (`windows-latest` CI)** | `220 µs` | **`661 µs`** | `10,232 KiB` | `37,849 seg/s` | smoke pass · `< 2.5 MiB` verified |
| **`windows-arm64` (`windows-11-arm` CI)** | `180 µs` | **`533 µs`** | `12,764 KiB` | `46,544 seg/s` | smoke pass · `< 2.5 MiB` verified |
| **`linux-x86_64` (`ubuntu-latest` CI)** | `178 µs` | **`531 µs`** | `3,188 KiB` | `46,822 seg/s` | smoke pass · `< 2.5 MiB` verified |
| **`linux-arm64` (`ubuntu-24.04-arm` CI)** | `204 µs` | **`615 µs`** | `2,248 KiB` | `41,223 seg/s` | smoke pass · `< 2.5 MiB` verified |
| **`macos-arm64` (`macos-latest` CI)** | `178 µs` | **`939 µs`** | `5,856 KiB` | `36,387 seg/s` | smoke pass · `< 2.5 MiB` verified |
| **`macos-x86_64` (`macos-latest` Rosetta CI)** | `249 µs` | **`943 µs`** | `3,684 KiB` | `29,421 seg/s` | smoke pass · `< 2.5 MiB` verified |

Published binary sizes per release are listed in [`CHANGELOG.md`](CHANGELOG.md) and on the GitHub Release page.

---

## Packaging & Release Assets

Every release workflow ([`.github/workflows/release.yml`](.github/workflows/release.yml)) builds, tests, packages, and verifies checksums (`sha256sum -c SHA256SUMS.txt`) for:

| Artifact | Target / Format | Role |
|---|---|---|
| `capink-windows-x86_64.exe` & `.zip` | `x86_64-pc-windows-msvc` | Standalone binary (`< 2.5 MiB`) & portable ZIP (binary + `CapInk-User-Manual.pdf` + `USER_MANUAL.md` + licenses) |
| `capink-windows-arm64.exe` & `.zip` | `aarch64-pc-windows-msvc` | Native Windows on ARM standalone binary & portable ZIP (with PDF/Markdown manual) |
| `capink-linux-x86_64` & `.tar.gz` | `x86_64-unknown-linux-gnu` | Standalone ELF binary (`Full RELRO`) & portable tarball (with PDF/Markdown manual) |
| `capink-linux-arm64` & `.tar.gz` | `aarch64-unknown-linux-gnu` | ARM64 ELF binary & portable tarball (with PDF/Markdown manual) |
| `capink-macos-arm64` / `x86_64` / `capink-macos-universal` & `.tar.gz` | Apple Silicon + Intel `lipo` | Standalone Mach-O binaries + Universal fat binary + PDF/Markdown manual (`--smoke --bench` verified) |
| `CapInk-User-Manual.pdf` & `USER_MANUAL.md` | Cross-platform Docs Bundle | Complete User Manual (also hosted at `https://capink.pro/CapInk-User-Manual.pdf` & opened from Windows tray) |
| `capink-ffi-*` (`.dll` / `.so` / `.dylib`) + `capink.h` | All 6 targets + `universal.dylib` | 40-export C-ABI libraries for Android (`.so`) and iOS/iPadOS (`.xcframework`) |
| `capink-streamdeck-plugin.streamDeckPlugin` | Elgato Stream Deck SDK v2 | 23-action plugin package (`com.capdesis.capink.sdPlugin`, `bridge.js`, `pi.html`/`pi.js`) |
| `SHA256SUMS.txt`, `*.sha256`, `Cargo.lock`, `package-lock.json` | Integrity & provenance | Verified end-to-end with `sha256sum -c` + [Homebrew formula](distribution/homebrew/capink.rb) (`v0.2.1` digests verified) |

---

## Platform Status (Honest Matrix)

| Platform | Current Status | Details |
|---|---|---|
| **Windows 10 / 11 (`x86_64` & `arm64`)** | **Native GPU Live** | Full `Direct2D 1.1 + DirectWrite + DirectComposition` overlay (`committed_cache`), Freeze+Zoom (`BitBlt` + `ID2D1Bitmap1` + `Matrix3x2`), `GetPointerPenInfoHistory` + `Wintab32` + `WM_POINTERLEAVE`, `RegisterHotKey`, `Shell_NotifyIconW` tray (`Board Mode`, `Switch Monitor`, `diag.zip`), active-monitor draggable DPI-aware Stealth Toolbar (`WDA_EXCLUDEFROMCAPTURE`). |
| **macOS (`arm64`, `x86_64`, `universal`)** | **Core / CLI / Headless Control Bridge Ready · Native Overlay In Progress** | Core engine, `SoftwareTiledRenderer`, multi-page PDF/PNG export, `AppConfig`, Ed25519 licensing, OSC/TCP control bridge, diagnostics, and `P01–P09` `--smoke --bench` CLI pass natively; `NSWindow` / `NSEvent` overlay shell in progress. |
| **Linux (`x86_64` & `arm64`)** | **Core / CLI / Headless Control Bridge Ready · Native Overlay In Progress** | Core engine, `SoftwareTiledRenderer`, multi-page PDF/PNG export, `AppConfig`, Ed25519 licensing, OSC/TCP control bridge, diagnostics, and `P01–P09` `--smoke --bench` CLI pass natively; `XShape` / `zwlr_layer_shell_v1` overlay shell in progress. |
| **Android & iOS / iPadOS** | **FFI Ready** | Stable 40-function C-ABI bridge (`crates/capink-ffi` + `crates/capink-ffi/include/capink.h`) ready for downstream Android (`SYSTEM_ALERT_WINDOW` / `.so`) and iOS/iPadOS (`PencilKit` companion / `.xcframework`) shells. See [docs/MOBILE_FFI.md](docs/MOBILE_FFI.md). |

---

## Workspace Architecture

| Crate / App | Role | Safety |
|---|---|---|
| `crates/capink-core` | Normalized vector model, `BoardDeck`, One-Euro filter, palm rejection, 256px dirty tiles, `Q3→Q0` hysteresis quality controller, Shift-constrained filled/dashed shapes, Step callouts, Redact mosaic, Break Timer, Zoom Loupe, Click Ripples, Rainbow Ink, Grid backgrounds, EN/ES `i18n`, `hardware` profiles, `ActionDebouncer`, US/LATAM hotkeys, multi-page WinAnsi PDF 1.4 export | `#![forbid(unsafe_code)]` |
| `crates/capink-render` | `Direct2D 1.1 + DirectWrite + DirectComposition` GPU backend with DXGI adapter selection, dynamic DirectWrite locale, `committed_cache` + Freeze+Zoom & work-stealing up-to-64-thread 256px `SoftwareTiledRenderer` + PNG encoder | GPU Win32 / Safe CPU |
| `crates/capink-platform` | Per-monitor DPI v2, `AllMonitors`/`ActiveMonitor`/`SpecificMonitor`, live Light/Dark/High-Contrast OS theme & locale probes, `GetPointerPenInfoHistory` + `Wintab32` + `WM_POINTERLEAVE`, CPU/RAM/GPU/power probes, `DWMWA_CLOAK`, `WDA_EXCLUDEFROMCAPTURE` stealth toolbar, `RegisterHotKey`, `Shell_NotifyIconW`, `BitBlt` capture; macOS & Linux adapters | OS-isolated `unsafe` |
| `crates/capink-license` | Pure-Rust constant-time RFC 8032 Ed25519 offline license + `CAPINK-UPDATE-V1` signed manifest verifier with small-order rejection (hosted Stripe + Cloudflare portal *Planned for v0.3+*; see [docs/MONETIZATION_AND_UPDATES.md](docs/MONETIZATION_AND_UPDATES.md)) | `#![forbid(unsafe_code)]` |
| `crates/capink-protocol` | Hardened OSC 1.0 parser/serializer, TCP Stream Deck / Companion JSON-RPC, Mobile Companion sync, XML-AST allowlist SVG sanitizer | `#![forbid(unsafe_code)]` |
| `crates/capink-diag` | Telemetry ring (`p50/p95/p99`), rolling daily logger, privacy-scrubbed `diag.zip` generator (path + email + `auth_token` + `license_token` redaction) | `#![forbid(unsafe_code)]` |
| `crates/capink-ffi` | Stable 40-function C-ABI bridge (`include/capink.h`) for downstream Android (`.so` / `SYSTEM_ALERT_WINDOW`) and iOS/iPadOS (`.xcframework` / `PencilKit`) apps | C-ABI boundary |
| `apps/desktop` | `capink` binary (`AppConfig` persistence, CLI overrides `--profile`/`--lang`/`--theme`/`--monitor`/`--activate`/`--account-status`/`--verify-update-manifest` with policy defaults plus explicit `--min-version`/`--platform`/`--channel` audit overrides, tray, global hotkeys, hardened OSC/TCP listeners, overlay + toolbar, `P01–P09` `--smoke`, `--bench`, `--check-env`, `--diag-zip`) | `#![forbid(unsafe_code)]` |
| `plugins/streamdeck` | `com.capdesis.capink.sdPlugin` Stream Deck SDK v2 plugin (23 actions with multi-state `@1x`/`@2x` icons, Property Inspector `pi.html`/`pi.js`, Node 20 RFC 6455 localhost WS fallback + `showAlert`, & TCP JSON-RPC bridge `127.0.0.1:9002`) | JS/JSON |
| `web/site` | Official landing page, Light/Dark/System zero-FOUC theme switcher, full EN/ES UI, `#compare` matrix, & HTML5 pressure-ink canvas demo for [`capink.pro`](https://capink.pro/) (Astro + Tailwind v4 + `_headers`) | Static Web |

---

## Quick Start (Build & Verify from Source)

### Prerequisites
- Rust `1.95+` (stable toolchain via `rust-toolchain.toml`, MSRV `1.95`, set by `parking_lot` 0.13)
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

### Homebrew Formula (Local Checkout Only; No Public Tap)

There is no public Homebrew tap for CapInk (`brew tap CAPDESIS/capink` and `brew install capink` do not resolve). The formula lives in this repository at [`distribution/homebrew/capink.rb`](distribution/homebrew/capink.rb) and includes verified `v0.2.1` `sha256` checksums from `SHA256SUMS.txt`. Install it only from a local checkout by passing the formula path from the repository root:

```bash
git clone https://github.com/CAPDESIS/CapInk.git
cd CapInk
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

- [Official User Manual (`docs/USER_MANUAL.md` · `docs/CapInk-User-Manual.pdf`)](docs/USER_MANUAL.md)
- [Changelog (`CHANGELOG.md`)](CHANGELOG.md)
- [Contributing Guide (`CONTRIBUTING.md`)](CONTRIBUTING.md)
- [Security Policy (`SECURITY.md`)](SECURITY.md)
- [Security & Compliance Mapping (`docs/SECURITY_COMPLIANCE.md`)](docs/SECURITY_COMPLIANCE.md)
- [Code of Conduct (`CODE_OF_CONDUCT.md`)](CODE_OF_CONDUCT.md)
- [Master Architecture & Product Plan (`docs/PLAN.md`)](docs/PLAN.md)
- [System Architecture (`docs/ARCHITECTURE.md`)](docs/ARCHITECTURE.md)
- [Mobile FFI Guide (`docs/MOBILE_FFI.md`)](docs/MOBILE_FFI.md)
- [Competitor Comparison (`docs/COMPARISON.md`)](docs/COMPARISON.md)
- [Monetization & Signed Auto-Updates (`docs/MONETIZATION_AND_UPDATES.md`)](docs/MONETIZATION_AND_UPDATES.md)
- [Hardware & Multi-Core GPU Profiles (`docs/HARDWARE_PROFILES.md`)](docs/HARDWARE_PROFILES.md)
- [AI Coding Agent Guides (`AGENTS.md`, `CLAUDE.md`)](AGENTS.md)
- [Homebrew Formula (`distribution/homebrew/capink.rb`)](distribution/homebrew/capink.rb)

---

## Resumen en Español

**CapInk `v0.2.1`** *(Arquitectura v2.1)* es una aplicación open source en **Rust nativo** para anotar sobre cualquier pantalla en clases en vivo de programación, matemáticas y arquitectura de sistemas. Elimina por completo WebView/Electron para ofrecer un overlay GPU en vivo en Windows (`Direct2D 1.1 + DirectWrite + DirectComposition` con selección de adaptador NVIDIA/AMD/Intel DXGI, detección automática del refresco del monitor `60–480Hz+` o límite personalizado `Auto / 60 / 120 / 144 / 240 / 360 / Sin límite` en bandeja o `--max-fps`, entrada de lápiz `240Hz+`, `0` repintados en reposo y **`841 µs` (`0.84 ms`) `p95` / `211 µs p50` (`32,014 seg/s`)** en Zenbook, con **`16 µs p50`** en frame incremental P07 — gate CI `< 16 ms`, rasterizador paralelo multi-núcleo `RenderWorkerPool` y perfiles `Auto`/`Eco`/`Balanced`/`Performance`/`Ultra`), Zoom+Congelado real (`BitBlt` BGRA + `ID2D1Bitmap1` + `Matrix3x2` + paneo), **control continuo de grosor por herramienta** (atajos `[`/`]`, rueda del ratón, barra flotante y menú `XS..XL` en bandeja), **Presenter Studio Pack** (**Halo de Cursor persistente** `Ctrl+Shift+Alt+H`, **Cámara Flotante Windows Media Foundation** `Ctrl+Shift+Alt+V` con 6 formas, 5 filtros LUT y 4 aros de luz + apagado inmediato de LED físico + guarda MITRE `T1125`, y **KeyCast Studio multiformato sin keyloggers** `Ctrl+Shift+Alt+K`), **Tinta con Desvanecimiento (Auto-Borrado 1.5s-8.0s)**, **Privacy Redact/Mosaic**, **Break Timer**, **Zoom Loupe**, **Click Ripples**, **Rainbow Ink**, **Action HUD sin keylogging**, texto interactivo con Markdown/código, fuentes instaladas en Windows vía **DirectWrite** + 10 presets, Negrita/Cursiva, tarjeta de contraste, pegado `Ctrl+V` y doble clic para re-editar con Undo/Redo, callouts numerados (`1, 2, 3`), figuras geométricas con relleno/guiones y restricción `Shift`, fondos con cuadrícula, multi-pizarra `BoardDeck` con exportación PDF multipágina y PNG, idioma **Inglés/Español (`EN/ES`)** reactivo sin strings hardcodeados, temas **Sistema / Claro / Oscuro / Alto Contraste** reactivos en vivo, soporte **multi-monitor (`AllMonitors` / `ActiveMonitor` / `SpecificMonitor`) y ultrawide**, accesibilidad `prefers-reduced-motion`, antirrebote sin asignaciones (`ActionDebouncer`), rechazo estricto de palma, mini-toolbar horizontal/vertical con auto-ocultamiento ocultable en OBS/Zoom/Teams (`WDA_EXCLUDEFROMCAPTURE`), hotkeys globales compatibles con **LATAM `AltGr`** (`41` acciones configurables), bandeja del sistema con menú completo y estado de cuenta (`--activate`, `--account-status`, `--verify-update-manifest`), plugin Stream Deck SDK v2 (23 acciones + fallback RFC 6455 Node 20 + paquete `.streamDeckPlugin`), verificador Ed25519 RFC 8032 + `CAPINK-UPDATE-V1`, sanitizador SVG por AST XML, trazabilidad de cumplimiento ([`docs/SECURITY_COMPLIANCE.md`](docs/SECURITY_COMPLIANCE.md)), comparativa transparente de 9 herramientas ([`docs/COMPARISON.md`](docs/COMPARISON.md) y `https://capink.pro/#compare`), ventana nativa de **Configuración y Atajos (`EN`/`ES`, 3 columnas sin solapamientos)** con KeyCast Studio preview en vivo, relleno de figuras activable (`ToggleFill`, desactivado por defecto) y atajos mnemotécnicos seguros para `AltGr`, **Manual Oficial de Usuario (`USER_MANUAL.md` + `CapInk-User-Manual.pdf`)** incluido en cada descarga/compra y accesible desde la bandeja, gates CI **`>= 85%`** (`cargo-llvm-cov` con **`346` tests en Windows** y **`200+` en Linux/macOS**), RSS inicial **`11,196 KiB` Win** (`<= 24 MiB`) / `<= 16 MiB` Unix (`P09`), binario single-arch de **`2,493,440` bytes (`2.38 MiB`, `< 2.5 MiB`)**, archivos portables `.zip`/`.tar.gz` verificados con `SHA256SUMS.txt` y **40 exportaciones FFI C-ABI** para Android e iOS/iPadOS.

---

## License

Dual-licensed under either:

- MIT License ([LICENSE-MIT](LICENSE-MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))

at your option. Copyright (c) 2026 **CAPDESIS S.A. de C.V.**

The dual-license SPDX expression `MIT OR Apache-2.0` is declared in `Cargo.toml`
(`[workspace.package] license`). Both full license texts are kept at the repository
root: `LICENSE-MIT` and `LICENSE-APACHE`. There is no separate root `LICENSE` file
because neither option replaces the other.

**GitHub license metadata note:** GitHub's license detector may report `Other`
(`NOASSERTION`) for this dual-license layout until it recognizes the two separate
license files as `MIT OR Apache-2.0`. That metadata does not change the license
terms above. You can verify the declared SPDX expression in `Cargo.toml` and inspect
the current GitHub metadata with:

```bash
gh api repos/CAPDESIS/CapInk/license --jq '.license.spdx_id' # may report NOASSERTION
gh api repos/CAPDESIS/CapInk/contents/Cargo.toml --jq '.content' | base64 --decode | grep '^license'
```
