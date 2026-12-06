# Changelog

All notable changes to **CapInk** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- **Localization (`EN`/`ES`) & Zero Hardcoded UI Strings:** Centralized `capink_core::i18n` (`Locale::{En, Es}`, `LanguageSetting`, `UiKey`) powering tooltips, tray/context menus, window titles, DirectWrite locale tags, and CLI advisories, alongside 100% EN/ES parity on `capink.pro`.
- **Adaptive Themes & Reduced Motion Accessibility:** Live `System` / `Dark` / `Light` / `HighContrast` palette resolution reacting to `WM_SETTINGCHANGE` / `WM_SYSCOLORCHANGE` / `WM_THEMECHANGED`, `SPI_GETCLIENTAREAANIMATION` + `MotionPreference` reduced-motion sync, and CSP-safe anti-FOUC Light/Dark/System theme switching on `capink.pro`.
- **Multi-Monitor, Ultrawide Responsive Scaling & Click Debouncing:** Support for `AllMonitors` (`virtual_desktop_rect`), `ActiveMonitor` (cursor tracking), and `SpecificMonitor { index }`, responsive toolbar clamping + ultrawide corner comfort insets (`3440×1440` / `5120×1440`), and `ActionDebouncer` (`220ms` toggle cooldown, `350ms`+single-flight export guard).
- **Multi-Core (up to 64 threads) & Vendor-Aware GPU Profiles:** Work-stealing `SoftwareTiledRenderer` (`>= 4` dirty tiles), DXGI GPU adapter enumeration & preference (`NVIDIA`/`AMD`/`Intel`/`WARP`), and `Auto` / `Eco` / `Balanced` / `Performance` / `Ultra` hardware profiles with CLI overrides (`--profile`, `--lang`, `--theme`, `--monitor`), enriched `--check-env`, and non-blocking `ProfileAdvisory` warnings.
- **Full Feature Completion, Rendering Speedup & UI/Brand Polish (`Architecture v2.1`):**
  - **Software & GPU Engine:** Persistent zero-alloc `RenderWorkerPool` (`Condvar` wakeups), bit-exact `div255_round` + `UNPREMUL_RECIP` LUT, O(1) incremental `committed_cache` append on Direct2D, cached grid bitmap brushes & spotlight geometry, direct BGRA Freeze+Zoom upload (`sync_frozen_premul_bgra`), zero-copy `iter_markdown_lines`, and zoomed dirty-tile projection + `O(1)` `PointerPhase::Up`.
  - **Toolbar, Tray & `AppConfig` 100% Runtime Wiring:** Horizontal & Vertical toolbar orientations (`TopLeft`/`BottomLeft`/`TopCenter`/`TopRight`/`BottomCenter`/`BottomRight`), expanded 23-item `full_items`, AA-contrast light-theme active pills/icons, auto-hide while drawing, GPU cursor ring, middle-drag Freeze+Zoom panning, text caret `Left`/`Right`/`Home`/`End`/`Delete`, HKCU `Run` autostart, Save Snapshot PNG, single-flight async PDF/PNG/diag exports, and ink-preserving `SetProfile(Auto)`.
  - **Competitor Superset Features & Stream Deck v2 (21 Actions):** Added **Privacy Redact / Mosaic** (CPU + D2D + PDF redaction fill), **Break Timer (`MM:SS` zero-idle-repaint HUD)**, **Click Ripples**, **2.5× Zoom Loupe**, **HSV Rainbow Ink**, and **keylogger-free Action HUD** (zero MITRE `T1056.001` hooks), wired across tray, hotkeys (`Ctrl+Shift+R/F8/L/I`), OSC routes, expanded **38-export C-ABI FFI**, **21-action Stream Deck SDK v2** plugin (`redact`, `timer`, `loupe`, `rainbow`), and the 9-tool evidence-backed comparison on `https://capink.pro/#compare`.
  - **Ecosystem & Landing Parity:** Expanded **38-export C-ABI FFI** (`capink_engine_toggle_shape_filled`, `capink_engine_cycle_stroke_style`, `capink_engine_toggle_timer`, `capink_engine_adjust_timer_secs`, `capink_engine_reset_timer`, `capink_engine_toggle_loupe`, `capink_engine_toggle_rainbow_ink`, `set_tool` clears `click_through`), full **21-action Stream Deck SDK v2** plugin (`States` + `pi.html`/`pi.js`), OSC routes (`/capink/shape/filled`, `/capink/stroke/style`, `/capink/snapshot/png`, `/capink/timer/*`, `/capink/loupe/toggle`, `/capink/ink/rainbow`), unified 45°-parallel vector brand geometry across ICO/ICNS/Tray/Web, and raster `og-preview.png` (`1200×630`) + `favicon.ico` + `apple-touch-icon.png` on `capink.pro`.
- **Planned (`v0.2+`):** Native Cocoa/Metal overlay adapter (`macOS`), Wayland `zwlr_layer_shell_v1` / X11 `XShape` overlay adapters (`Linux`), signed desktop installers, downstream mobile shells (`Android` Kotlin / `iOS` Swift `PencilKit`) backed by `capink-ffi`, and Stripe MX / Microsoft Store / Apple App Store / Google Play monetization.

## [0.1.0] - 2026-12-06 (Architecture v2.1)

### Added
- **Core Ink Engine (`capink-core`, `#![forbid(unsafe_code)]`):**
  - Normalized vector stroke model with pressure-sensitive pen, highlighter, stroke/area eraser, fade laser, and spotlight vignette.
  - One-Euro stroke smoothing, `256×256` dirty-tile invalidation (**0 idle repaints / 0% idle CPU**), and adaptive `Q3→Q0` hysteresis quality controller (`target_frame_budget_us = 16_000`, 3 over-budget frames step down, 12 under-budget `< 8 ms` frames step up, plus battery override).
  - Multi-board `BoardDeck` supporting Transparent, Whiteboard, Blackboard, FrozenScreen, and Grid backgrounds (`Blank`, `Dots`, `Ruled`, `Grid`), Shift-constrained filled/dashed shapes (line, arrow, rectangle, ellipse), numbered Step callouts (`1, 2, 3`), interactive text blocks, undo/redo, JSON `AppConfig` persistence, PNG export, and multi-page WinAnsi PDF 1.4 export.
  - `ToolbarConfig` Compact Mode (`compact: true` default with customizable `compact_items` and `full_items`).
  - Strict palm rejection state machine (`350 ms` post-lift touch guard + automatic eraser-tip routing) and **US ANSI / LATAM `AltGr`-safe** global hotkey profiles.
- **Direct2D GPU Overlay & Windows Input (`capink-render`, `capink-platform`):**
  - Zero-WebView `Direct2D 1.1 + DirectWrite + DirectComposition` transparent overlay (`WS_EX_NOREDIRECTIONBITMAP`, `DXGI_ALPHA_MODE_PREMULTIPLIED`, `DWMWA_CLOAK`) with full-cache incremental composition (`committed_cache`), eliminating white flashes and Chromium multi-process overhead.
  - Real desktop Freeze & Live Zoom (`BitBlt` capture -> `ID2D1Bitmap1` -> `Matrix3x2` pan/zoom) and `256×256` per-tile-clipped `SoftwareTiledRenderer` for CPU fallback and headless export.
  - High-frequency (`240Hz+`) stylus pipeline via `GetPointerPenInfoHistory` + dynamic `Wintab32` loader + `WM_POINTERLEAVE` palm proximity reset, plus Win32 `GetSystemPowerStatus` + `WM_POWERBROADCAST` battery detection forcing `Q0LowLatency`.
- **Stealth Pill Toolbar & Desktop Shell (`apps/desktop`):**
  - Per-monitor DPI-aware `WS_EX_NOACTIVATE` Stealth Pill Toolbar draggable within the active monitor, with crisp tool/palette iconography and single-click `WDA_EXCLUDEFROMCAPTURE` invisibility in OBS, Zoom, and Teams.
  - Windows System Tray (`Shell_NotifyIconW`) with `Board Mode` switching, `Switch Monitor` submenu, `Export Diagnostics (diag.zip)...`, global hotkeys (`RegisterHotKey`), and deterministic `P01–P09` `--smoke --bench`, `--check-env`, and `--diag-zip` CLI modes.
- **Security, Protocol, Diagnostics & FFI (`capink-license`, `capink-protocol`, `capink-diag`, `capink-ffi`):**
  - Pure-Rust constant-time **RFC 8032 Ed25519** offline-first license verifier with small-order point rejection (`capink-license`).
  - **XML-AST allowlist SVG sanitizer** rejecting scripts, event handlers, and unsafe URIs, plus hardened TCP JSON-RPC (`127.0.0.1:9002`, constant-time SHA-256 `auth_token` verification when `require_auth: true`) and OSC 1.0 (`127.0.0.1:9001`, rejecting unauthenticated side-effect commands `ExportPdf`, `ScreenshotClipboard`, and `ToggleToolbarCaptureVisibility` when `require_auth: true`) listeners for Stream Deck (`plugins/streamdeck`) and mobile companions (`capink-protocol`).
  - Telemetry ring (`p50/p95/p99`), rolling daily logger, and privacy-first `diag.zip` exporter with user-path, email, and token scrubbing (`capink-diag`).
  - Expanded C-ABI bridge (`crates/capink-ffi` + `crates/capink-ffi/include/capink.h`; expanded to **38 exports** with `CAPINK_TOOL_REDACT`, timer, loupe, and rainbow ink controls in `[Unreleased]`) for downstream Android (`SYSTEM_ALERT_WINDOW`) and iOS/iPadOS (`PencilKit`) wrappers.
  - Compliance & binary hardening documented in [`docs/SECURITY_COMPLIANCE.md`](docs/SECURITY_COMPLIANCE.md): **NIST SP 800-218 (SSDF)**, **MITRE ATT&CK**, and **OWASP Top 10 / ASVS** traceability, `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` DLL hardening, MSVC CFG (`/guard:cf`) + `/CETCOMPAT` & Linux Full RELRO, `cargo audit` + `npm audit` zero-CVE CI gates, and `<meta>` CSP on `https://capink.pro/`.
- **CI/CD, Quality Telemetry, Distribution & Landing Site (`web/site`, `capink.pro`):**
  - Automated CI/release workflows across **6 OS × arch targets** (`windows-x86_64`, `windows-arm64`, `linux-x86_64`, `linux-arm64`, `macos-arm64`, `macos-x86_64` + `macos-universal` `lipo` Mach-O) producing **`~1.5–2.0 MB` single-arch** (`< 2.5 MiB` ceiling) and **`~3.4 MB` macOS Universal** binaries.
  - Automated **`cargo-llvm-cov`** CI gates (**`>= 85%` Win / `>= 85%` Linux** line coverage) with **`298` tests on Windows / `200+` cross-platform tests on Linux & macOS**, **`<= 24 MiB` Windows (`9,188 KiB` measured) / `<= 16 MiB` Unix startup RSS** (`P09`), **`1.22 ms p95`** measured (`29 µs` P07 120Hz) on the 10k-segment incremental CPU benchmark (`< 16 ms` CI gate), and **`< 10 ms`** live GPU overlay responsiveness target (`240Hz+` stylus input · `0` idle repaints).
  - Homebrew release formula template (`distribution/homebrew/capink.rb`, awaiting `v0.1.0` `sha256` digests), SVG/ICO/ICNS icon generation pipeline (`scripts/generate-icons.mjs` -> `assets/icons/`), Gitleaks secret scanning (`.gitleaks.toml`), and official landing site at [https://capink.pro/](https://capink.pro/).

[Unreleased]: https://github.com/CAPDESIS/CapInk/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/CAPDESIS/CapInk/releases/tag/v0.1.0
