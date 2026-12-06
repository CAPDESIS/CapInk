# Changelog

All notable changes to **CapInk** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Planned native Cocoa/Metal overlay adapter (`macOS`) and Wayland `zwlr_layer_shell_v1` / X11 `XShape` overlay adapters (`Linux`).
- Planned signed desktop installers and mobile companions (`Android` Kotlin / `iOS` Swift `PencilKit`) backed by `capink-ffi`.

## [0.1.0] - 2026-12-06 (Architecture v2.1)

### Added
- **Core Ink Engine (`capink-core`, `#![forbid(unsafe_code)]`):**
  - Normalized vector stroke model with pressure-sensitive pen, highlighter, stroke/area eraser, fade laser, and spotlight vignette.
  - One-Euro stroke smoothing, `256×256` dirty-tile invalidation (**0 idle repaints / 0% idle CPU**), and adaptive `Q3→Q0` quality controller.
  - Multi-board `BoardDeck` supporting Transparent, Whiteboard, Blackboard, and Dot-Grid backgrounds, Shift-constrained filled/dashed shapes (line, arrow, rectangle, ellipse), numbered Step callouts (`1, 2, 3`), interactive text blocks, undo/redo, JSON `AppConfig` persistence, PNG export, and multi-page WinAnsi PDF 1.4 export.
  - Strict palm rejection state machine (`350 ms` post-lift touch guard + automatic eraser-tip routing) and **US ANSI / LATAM `AltGr`-safe** global hotkey profiles.
- **Direct2D GPU Overlay & Windows Input (`capink-render`, `capink-platform`):**
  - Zero-WebView `Direct2D 1.1 + DirectWrite + DirectComposition` transparent overlay (`WS_EX_NOREDIRECTIONBITMAP`, `DXGI_ALPHA_MODE_PREMULTIPLIED`, `DWMWA_CLOAK`) eliminating white flashes and Chromium multi-process overhead.
  - Real desktop Freeze & Live Zoom (`BitBlt` capture -> `ID2D1Bitmap1` -> `Matrix3x2` pan/zoom) and incremental `SoftwareTiledRenderer` for CPU fallback and headless export.
  - High-frequency stylus pipeline via `GetPointerPenInfoHistory` + dynamic `Wintab32` loader + `WM_POINTERLEAVE` palm proximity reset.
- **Stealth Pill Toolbar & Desktop Shell (`apps/desktop`):**
  - Draggable, per-monitor DPI-aware `WS_EX_NOACTIVATE` Stealth Pill Toolbar with crisp tool/palette iconography and single-click `WDA_EXCLUDEFROMCAPTURE` invisibility in OBS, Zoom, and Teams.
  - Windows System Tray (`Shell_NotifyIconW`), global hotkeys (`RegisterHotKey`), and deterministic `--smoke --bench`, `--check-env`, and `--diag-zip` CLI modes.
- **Security, Protocol & Diagnostics (`capink-license`, `capink-protocol`, `capink-diag`, `#![forbid(unsafe_code)]`):**
  - Pure-Rust constant-time **RFC 8032 Ed25519** offline-first license verifier with small-order point rejection (`capink-license`).
  - **XML-AST allowlist SVG sanitizer** rejecting scripts, event handlers, and unsafe URIs, plus hardened TCP JSON-RPC and OSC 1.0 listeners for Stream Deck (`plugins/streamdeck`) and mobile companions (`capink-protocol`).
  - Telemetry ring (`p50/p95/p99`), rolling daily logger, and privacy-first `diag.zip` exporter with email and JSON-path scrubbing (`capink-diag`).
  - Stable C-ABI bridge (`capink-ffi`) for Android (`SYSTEM_ALERT_WINDOW`) and iOS/iPadOS (`PencilKit`).
- **CI/CD, Quality Telemetry & Landing Site (`web/site`, `capink.pro`):**
  - Automated CI across **6 release targets** (`windows-x86_64`, `windows-arm64`, `linux-x86_64`, `linux-arm64`, `macos-arm64`, `macos-x86_64` + `macos-universal` `lipo` binary) producing `1.5–1.9 MB` native release binaries.
  - Verified `cargo-llvm-cov` core line coverage of **94.3%** with **142+ automated workspace tests** and `< 1 ms p95` 10k-segment ink benchmark (`848 µs` Windows x64, `621–749 µs` macOS ARM64, `878–947 µs` Linux).
  - Official landing site and interactive HTML5 pressure-ink canvas demo at [capink.pro](https://capink.pro/) and source repository at [github.com/CAPDESIS/CapInk](https://github.com/CAPDESIS/CapInk).

[Unreleased]: https://github.com/CAPDESIS/CapInk/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/CAPDESIS/CapInk/releases/tag/v0.1.0
