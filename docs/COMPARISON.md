# CapInk vs. Screen Annotation Alternatives

This document provides an engineering and feature comparison between **CapInk (`v0.1.0`)** and widely used desktop screen annotation tools: **Epic Pen Pro**, **Microsoft Sysinternals ZoomIt**, **Presentify**, **ScreenBrush**, and **Gromit-MPX**.

> **Honest Scope Note:** CapInk's **Windows 10/11 (`x86_64` & `arm64`)** desktop GPU overlay is **live** today. **macOS** (`arm64`, `x86_64`, `universal`) and **Linux** (`x86_64`, `arm64`) have full **Core / CLI / `SoftwareTiledRenderer` / PDF+PNG Export / Headless OSC+TCP Bridge** parity verified in CI (`P01–P09`), with native OS overlay shells (`NSWindow` / `XShape` / `zwlr_layer_shell_v1`) in progress, and **Android / iOS** supported downstream via the 31-function C-ABI `capink-ffi` crate.

---

## 1. Architecture & Platform Matrix

| Capability | **CapInk (`v0.1.0`)** | **Epic Pen Pro** | **ZoomIt (Sysinternals)** | **Presentify** | **ScreenBrush** | **Gromit-MPX** |
|---|---|---|---|---|---|---|
| **License / Model** | **MIT OR Apache-2.0** (Open Source) | Proprietary (Freemium / Paid Pro) | Proprietary Freeware | Proprietary (Paid App Store) | Proprietary (Freemium / Paid) | GPLv2 (Open Source) |
| **Core Stack** | **Pure Rust + Direct2D 1.1 + DirectComposition** (zero WebView) | .NET / WPF (Windows) + native macOS wrapper | Win32 GDI | Swift / Cocoa | Swift / Cocoa | C / GTK3 / XInput2 |
| **Windows Support** | **Live GPU (`x86_64` & `arm64`)** | Yes (`x86_64`) | Yes (`x86_64` / `arm64`) | No | No | No |
| **macOS Support** | Core/CLI/FFI Ready (Native overlay in progress) | Yes | No | Yes | Yes | No |
| **Linux Support** | Core/CLI/FFI Ready (Native overlay in progress) | No | No | No | No | Yes (X11 / XWayland) |
| **Mobile FFI** | **Yes (`capink-ffi` C-ABI, 31 exports)** | No | No | No | No | No |
| **Binary Size** | **`< 2.5 MiB`** (`~1.5–2.0 MB` single-arch) | ~40–100+ MB runtime/installer | ~1–2 MB | ~15–25 MB | ~15–25 MB | < 1 MB (+ GTK deps) |
| **Startup RSS** | **`<= 24 MiB` Win / `<= 16 MiB` Unix** | ~100–250+ MB | ~10–25 MB | ~40–90 MB | ~40–90 MB | ~25–60 MB |
| **Idle Repaints** | **`0` repaints (`256×256` dirty-tile bitset)** | Event/timer driven | Snapshot-based | Cocoa layer redraw | Cocoa layer redraw | XShape/Cairo |
| **Stylus Pipeline** | **`240Hz+` `GetPointerPenInfoHistory` + `Wintab32` + `WM_POINTERLEAVE`** | Basic mouse/Windows Ink | Mouse / basic pen | Apple Pencil (Sidecar) / mouse | Mouse / trackpad / Sidecar | XInput2 |
| **Strict Palm Rejection** | **Yes (`Touch` blocked during `Pen` + `350 ms` guard + `EraserTip`)** | OS-dependent | No | No | No | No |
| **LATAM `AltGr` Hotkey Safety** | **Validated `UsAnsi` & `LatamEs` profiles (`Ctrl+RAlt` conflict check)** | Manual conflict risk | Fixed Win32 shortcuts | macOS shortcuts | macOS shortcuts | Fixed X11 keys |
| **Stealth Toolbar (OBS/Zoom)** | **Yes (`WDA_EXCLUDEFROMCAPTURE` + `WS_EX_NOACTIVATE`)** | Basic hide toggle | No persistent toolbar | Dock/menubar controls | Floating toolbar | None (hotkey driven) |
| **Freeze + Live Zoom** | **Yes (`BitBlt` + `ID2D1Bitmap1` + `Matrix3x2` pan/zoom)** | Screenshot / board tools | Yes (LiveZoom) | No | No | No |
| **Hardware-Adaptive Scaling** | **Yes (`1–32+` cores, DXGI GPU probe, `Auto/Eco/Balanced/Performance/Ultra`)** | No | No | No | No | No |
| **Remote / Stream Deck Control** | **Hardened localhost TCP JSON-RPC + OSC 1.0 + Stream Deck SDK v2** | No | No | No | No | No |
| **Multi-Board & PDF Export** | **Multi-page `BoardDeck` + pure-Rust WinAnsi PDF 1.4 + PNG** | PNG screenshot | PNG save | No multi-page PDF | No | No |

---

## 2. Where Each Tool Fits — and Why CapInk Wins for Engineering & Teaching

### vs. Epic Pen Pro
- **Epic Pen Pro** is the incumbent cross-platform commercial tool, but its Windows implementation relies on heavy managed desktop runtimes, lacks hardware-adaptive `Q3→Q0` hysteresis + multi-core tile scaling, has no `WDA_EXCLUDEFROMCAPTURE` OBS-invisible floating toolbar, and gates shapes, whiteboard/blackboard, and arrows behind a proprietary paid license.
- **CapInk** delivers a single-file `< 2.5 MiB` native Rust binary (`MIT OR Apache-2.0`), hardware-composited `Direct2D + DirectComposition`, true `256×256` dirty-tile incremental rendering (`0` idle repaints), Shift-constrained shapes, Step callouts (`1, 2, 3`), DirectWrite Markdown/code blocks, and multi-page PDF export out of the box.

### vs. Microsoft ZoomIt
- **ZoomIt** is legendary for simplicity and tiny footprint on Windows, and excels at quick screen magnification. However, ZoomIt lacks pressure-sensitive stylus ribbons (`GetPointerPenInfoHistory` + `Wintab32`), `OneEuroFilter2D` smoothing, strict palm rejection, multi-board `BoardDeck` decks, persistent compact stealth toolbars, Stream Deck / OSC automation, and cross-platform core/FFI reuse.
- **CapInk** combines ZoomIt-grade instant Freeze + Live Zoom (`Matrix3x2` GPU zoom) and tiny footprint (`< 2.5 MiB`, `<= 24 MiB` RSS) with full `240Hz+` pen physics and rich classroom authoring.

### vs. Presentify & ScreenBrush
- **Presentify** and **ScreenBrush** are polished macOS-only utilities, making them unavailable to Windows engineering teams, Linux instructors, and mixed-OS studios.
- **CapInk** shares one `#![forbid(unsafe_code)]` Rust engine (`capink-core`) across Windows (live GPU today), macOS/Linux (core/CLI/headless bridge ready, native overlays in progress), and Android/iOS (`capink-ffi`), while adding Stream Deck JSON-RPC/OSC automation and `P01–P09` deterministic verification.

### vs. Gromit-MPX
- **Gromit-MPX** is a lightweight open-source Linux X11 annotator, but lacks Windows/macOS support, pressure-tessellated variable-width ribbons, DirectWrite text/Markdown blocks, Freeze+Zoom, multi-page PDF export, and Wayland-native layering.
- **CapInk** targets modern hardware-composited pipelines across platforms with strict memory safety (`#![forbid(unsafe_code)]` on core/protocol/license/diag), zero global keylogger hooks (`MITRE T1056.001`), and privacy-scrubbed diagnostics.

---

## 3. Core CapInk Differentiators

1. **Zero-WebView Native Speed (`P01–P09` Verified):** `256×256` dirty-tile invalidation ensures `0` repaints when stationary and `< 1 ms p95` on the 10k-segment incremental CPU benchmark (`< 10 ms` live GPU interactive target).
2. **High-Frequency Stylus + Strict Palm Rejection:** Coalesced `GetPointerPenInfoHistory` + dynamic `Wintab32.dll` (`LOAD_LIBRARY_SEARCH_SYSTEM32`) + `WM_POINTERLEAVE` hover exit reset + `350 ms` post-lift touch guard + `EraserTip` routing.
3. **Built for LATAM & International Keyboards:** Default shortcuts are statically validated via `Modifiers::collides_with_alt_gr()` so Spanish/LATAM programmers never lose `{ } [ ] @ \ | ~`.
4. **Stealth OBS / Zoom / Teams Toolbar:** Owned `WS_EX_NOACTIVATE` pill never steals IDE focus and uses `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` so presenters see their controls while students/viewers see only crisp ink.
5. **Hardware-Adaptive Scaling (`1` to `32+` Cores):** Detects CPU core count, SIMD tier, DXGI GPU vendor (`NVIDIA`, `AMD`, `Intel`, `Apple`, `Software/WARP`), and AC/Battery state—scaling automatically while always honoring explicit user overrides with non-blocking advisories.
