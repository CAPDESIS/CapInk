# CapInk vs. Leading Screen Annotation Software

> **Reproducible Claim Policy:** Every performance number below for CapInk comes directly from `./capink --smoke --bench --json` and release binary size checks rather than hand-waved estimates. Competitor pricing, OS support, and feature status reflect public product specifications as of December 2026; qualitative startup footprints where no public deterministic harness exists are clearly marked as typical GUI overhead rather than CapInk benchmark numbers.
>
> **Honest Scope Note:** CapInk's **Windows 10/11 (`x86_64` & `arm64`)** desktop GPU overlay is **live** today. **macOS** (`arm64`, `x86_64`, `universal`) and **Linux** (`x86_64`, `arm64`) ship full **Core / CLI / `SoftwareTiledRenderer` / PDF+PNG Export / Headless OSC+TCP Bridge** parity verified in CI (`P01–P09`), while native Cocoa/Metal and Wayland/X11 overlay shells are in active development. **Android / iOS** integrate via the **40-export** C-ABI `capink-ffi` bridge.

---

## 1. Measured Reproducible Proof (Zenbook Windows 11 · `Intel Arc 140V` · 8-Core AVX2 · `2880×1800` @ 175% DPI)

Reproduce locally from any release or source build:

```bash
capink --check-env --json
capink --smoke --bench --json
```

| Metric | Observed Measurement | Target / Ceiling | Verification |
|---|---|---|---|
| **Release Binary Size (`capink.exe`)** | **`2,489,344` bytes (`2.37 MiB`)** | `< 2,621,440` bytes (`2.5 MiB`) | Verified single-arch Win x64 release (`PE=2`) |
| **Startup Resident Memory (P09)** | **`10,672 KiB` (`~10.42 MiB`)** (`+668 KiB` engine delta) | `<= 24,576 KiB` Win / `<= 16,384 KiB` Unix | `P09_memory_footprint_rss` |
| **Idle CPU Repaints (P01)** | **`0` repainted tiles** (`engine.tick() == false`) | `0` idle repaints | `P01_idle_zero_repaints` |
| **Single-Segment Frame Headroom (P07)** | **`p50 = 17 us` / `p95 = 165 us`** (Zenbook baseline) | `< 8,333 us` (`120-480Hz+` headroom) | `P07_120hz_incremental_frame_budget` |
| **10k-Segment CPU Frame Bench (P03)** | **`p50 = 218 us` / `p95 = 885 us` / `p99 = 2,533 us`** (`29,360 seg/s`) | `< 16,000 us` (`p95`/`p99`) | `P03_10k_segments_full_frame_bench` |
| **Cold Init + Config Roundtrip (P05)** | **`27,280 us`** (`~27.3 ms`) | `< 50,000 us` | `P05_cold_init_and_config_roundtrip` |
| **Security & MITRE `T1056.001 + T1125`** | **`0` global keyboard hooks / keyloggers** · Scoped `RegisterHotKey` + privacy camera guard · `0` leaked tokens | Zero `SetWindowsHookEx` / `GetAsyncKeyState` | CI grep gate + `DIAG_ZIP_INFLATE_AND_PRIVACY` |

---

## 2. 9-Tool Superset Matrix

| Capability | **CapInk** | **Epic Pen Pro** | **ZoomIt** | **Presentify** | **ScreenBrush** | **Cursor Pro** | **ppInk / gInk** | **Flameshot** | **Gromit-MPX** |
|---|---|---|---|---|---|---|---|---|---|
| **License & Price** | **$0 • MIT / Apache-2.0 OSS** | Paid (~$25–$39) · Closed | $0 Freeware · Closed | Paid (~$7) · Closed | Freemium / Paid · Closed | Paid (~$15) · Closed | $0 • MIT Open Source | $0 • GPL-3.0 OSS | $0 • GPL-2.0 OSS |
| **Binary / Engine Architecture** | **Pure Rust + D2D/DComp (`2.37 MiB`, `~10.4 MiB` RSS)** | .NET / WebView UI (~100–250+ MB) | Win32 GDI (~1–3 MB) | AppKit / Metal | AppKit / Metal | AppKit / Metal | .NET WinForms / GDI+ | C++ Qt6 (snapshot-first) | C GTK3 / Cairo |
| **OS Architecture Coverage** | **Win Live GPU + Mac/Linux Core+Bridge + 40-fn C-ABI** | Win / macOS | Windows only | macOS only | macOS only | macOS only | Windows only | Win / macOS / Linux | Linux X11 / Wayland |
| **256×256 Dirty Tiles & 0 Idle Repaints** | **Yes (`0` idle repaints · `15 us` p50 frame)** | No (full-overlay redraw) | Static screen freeze | Standard window redraw | Standard window redraw | Overlay cursor loop | Full layered bitmap | Snapshot window redraw | Region invalidation (no GPU tiles) |
| **240Hz+ Stylus & Palm Rejection** | **Yes (`WM_POINTER` history + `Wintab32` + 350ms guard + `OneEuroFilter2D`)** | Basic pressure (Pro) | Mouse / basic pointer | Sidecar / trackpad | Mouse / tablet | Cursor tracking focus | InkCollector / tablet | Mouse / tablet | GTK pointer pressure |
| **Privacy Redact / Mosaic** | **Yes (Auto-capture mosaic on 1st drag + PDF redaction rects)** | No | No | No | No | No | No | Blur / Pixelate (snapshot only) | No |
| **Break / Presentation Timer** | **Yes (Zero-idle-repaint `MM:SS` HUD + tray/OSC)** | No | Yes (`Ctrl+3` break timer) | Timer / spotlight overlap | No | No | No | No | No |
| **Click Ripples, Halo, Camera & KeyCast HUD** | **Yes (Circle/Squircle Dashed Halo + 6-Shape/Filter/RingLight MF Cam + 6-Style Privacy-Safe KeyCast & LMB/RMB/MMB Ripples)** | Cursor click ring (Pro) | Cursor highlight | Click & keystroke overlays | Cursor spotlight | Configurable cursor ring & clicks | Pointer highlight | No | No |
| **Zoom Loupe + Freeze + Pan** | **Yes (Live GPU `Matrix3x2` zoom + 2.5× Loupe + Follow-Cursor Spotlight)** | No | Signature GDI Zoom (`Ctrl+1/4`) | Zoom / spotlight | Flashlight / spotlight | Hardware Magnifier glass | Snapshot zoom | Screen magnifier on capture | No |
| **Rainbow Ink, Vaporize & Click-Through Ink** | **Yes (HSV Rainbow Ink + Universal Fading + Custom Board Colors/Grids + Pass-through)** | Neon / highlighter | Pen shapes + typing | Gradient ink + shapes | Torch / fading ink | Cursor halo only | Dashed / arrows / steps | Snapshot shapes (no live click-through) | Pen / fading stroke |
| **Step Callouts (1, 2, 3) & Markdown/Code Cards** | **Yes (Auto-incrementing badges + syntax cards)** | No | Basic text typing | Text boxes | No | No | Number stamps (`ppInk`) | Number counters | No |
| **OBS-Invisible Toolbar (`WDA_EXCLUDEFROMCAPTURE`)** | **Yes (Live toggle + Stealth pill)** | No (UI captured in OBS) | No persistent bar | Menu bar driven | Hideable overlay | Menubar toggle | Toolbar visible unless hidden | Capture UI excluded during shot | No floating bar |
| **Multi-Monitor + Ultrawide Band + EN/ES + 4 Themes** | **Yes (`All`/`Active`/`Specific`, 21:9/32:9 band, System/Light/Dark/HC)** | Multi-screen span | Active monitor freeze | Multi-display macOS | Multi-display macOS | Multi-display macOS | Multi-screen GDI+ | Multi-screen Qt overlay | Config file only |
| **Automation (OSC / TCP JSON-RPC / Stream Deck)** | **Yes (Auth-hardened OSC + TCP JSON-RPC + 23-action Stream Deck v2)** | Hotkeys only | Hotkeys & CLI flags | macOS Shortcuts / AppleScript | Hotkeys only | Hotkeys only | Hotkeys only | CLI capture subcommands | Hotkeys / CLI toggle |
| **Deterministic Smoke + Bench CLI + Coverage** | **Yes (`--smoke --bench --json` `P01–P09`, `>= 85%` CI gate)** | Closed source | Closed source | Closed source | Closed source | Closed source | Manual builds | Unit tests | Basic C build |

---

## 3. Why CapInk Supersedes Every Niche Competitor

- **Versus ZoomIt:** Combines ZoomIt's instant Freeze+Zoom, break countdown timer (`Ctrl+Shift+Alt+T`), and sub-2.5 MiB native footprint (`2,489,344` bytes, `10,672 KiB` RSS) with adaptive `60-480Hz+` display refresh, `240Hz+` `OneEuroFilter2D` stylus smoothing, `350 ms` palm rejection, multi-board `BoardDeck` PDF/PNG export, Privacy Redact mosaic, and Stream Deck/OSC automation.
- **Versus Presentify, ScreenBrush, FaceScreen & Cursor Pro:** Delivers full pack parity across **Presentify** (Universal Auto-Erase / Fading Strokes+Shapes+Text+Steps, Custom Board Color + Grids, Spotlight Follow-Cursor + dimming, Dashed/Squircle Cursor Halo, Auto-Save PNG Sessions, Rainbow Ink, Alt-drag fill inversion, RMB/MMB ripples), **FaceScreen** (Native Media Foundation Floating Camera with 6 shapes, 1x-3x zoom, 5 color LUT filters, 4 virtual ring lights, drop shadow, name tag, opacity, OBS exclusion toggle, instant hardware LED shutoff), and **KeyScreen** (6 KeyCast styles, 6 positions, opacity/rows/compact symbols, strictly keylogger-free and MITRE `T1056.001` clean) inside a `#![forbid(unsafe_code)]` Rust engine (`capink-core`, `MIT OR Apache-2.0`).
- **Versus Epic Pen Pro & ppInk / gInk:** Eliminates `.NET`/WebView memory bloat (`~100-250+ MB` vs `10.4 MiB` startup RSS), runs on `256×256` dirty tiles with `0` idle repaints (`17 us` P07 / `29,360 seg/s` P03), adapts dynamically from AC/battery up to `32+` CPU threads and NVIDIA/AMD/Intel DXGI adapters, hides its floating bar cleanly from OBS (`WDA_EXCLUDEFROMCAPTURE`), and remains `100%` free and open source.
- **Versus Flameshot & Gromit-MPX:** Unlike snapshot-only tools (Flameshot), CapInk draws live over running windows with click-through ink; unlike config-file-only tools (Gromit-MPX), CapInk includes a full adaptive floating UI, Redact mosaic, Break Timer, Zoom Loupe, EN/ES localization, `System/Light/Dark/HighContrast` themes, Stream Deck v2 (23 actions), and a 40-export C-ABI mobile FFI bridge.
