# CapInk (`v0.2.1`) — System Architecture (Architecture v2.1)

**Public Release:** `v0.2.1` · **Internal Architecture Specification:** `v2.1`

## 1. Crate Dependency Graph & Safety Boundaries

```text
           apps/desktop (capink CLI + AppConfig + Tray + Global Hotkeys + OSC/TCP + Overlay)
                  /               |                 |                \
      capink-platform       capink-render     capink-protocol     capink-diag
    (OS-isolated unsafe)   (D2D/DW + CPU)    (forbid unsafe)    (forbid unsafe)
             |                    |                 |                |
             +----------+---------+-----------------+----------------+
                        |
                   capink-core (#![forbid(unsafe_code)])  <--- capink-ffi (C-ABI + include/capink.h)
                        |
                   capink-license (#![forbid(unsafe_code)])
```

- `#![forbid(unsafe_code)]` is strictly enforced on `capink-core`, `capink-license`, `capink-protocol`, and `capink-diag`.
- `unsafe` blocks are strictly isolated to Win32/COM/FFI boundaries in `capink-platform`, `capink-render`, and `capink-ffi`, each documented with explicit `// SAFETY:` invariants and clippy-checked (`-D warnings`) in CI across `ubuntu-latest`, `windows-latest`, and `macos-latest`.
- `cargo tree --locked -p capink --edges normal --prefix none` (full transitive normal dependency graph) is verified in CI to remain free of banned heavy runtime/UI crates (`tracing-subscriber`, `tokio`, `winit`, `egui`).

---

## 2. Live Ink, Authoring & Rendering Pipeline

1. **Input Ingestion (`capink-platform`):**
   - **Windows:** `WM_POINTERDOWN/UPDATE/UP/LEAVE` using `GetPointerPenInfoHistory` for high-frequency (`240Hz+`) MPP/Windows Ink stylus input, paired with a dynamic `Wintab32.dll` loader (`WintabLoader`) when Windows Ink is disabled.
   - `WM_POINTERLEAVE` clears active pen proximity state immediately so palm rejection recovers cleanly when the stylus leaves digitizer hover range.
   - **macOS / Linux:** Platform probe adapters and headless control bridge ready (`NSEvent` / `zwp_tablet_manager_v2` / `XInput2` native overlay shells in progress).
2. **Palm Rejection, Filtering & Vector Authoring (`capink-core`):**
   - `PalmRejectionState` drops `PointerSource::Touch` while pen proximity is active or within a `350 ms` post-lift guard window; `PenButton::EraserTip` routes directly to stroke removal.
   - `OneEuroFilter2D` attenuates low-speed jitter without introducing lag on fast strokes.
   - `StrokeRibbon` tessellates variable-width geometry from normalized pressure and tilt.
   - **Authoring Tools:**
     - **Shift-constrained shapes:** Lines, arrows, rectangles, and ellipses with `Shift` axis/aspect snapping plus configurable **filled** and **dashed** stroke styles.
     - **Numbered Step Callouts (`1, 2, 3`):** Sequential auto-incrementing callout markers for step-by-step live explanations.
     - **Interactive DirectWrite Text & Markdown/Code Blocks:** On-screen interactive text editing and Markdown/code-styled blocks rendered crisply via DirectWrite on GPU and bitmap/layout fallback on CPU.
     - **Multi-Board `BoardDeck`:** Multiple switchable boards with independent backgrounds (`Transparent`, `Whiteboard`, `Blackboard`, `FrozenScreen`) and **Grid styles** (`Blank`, `Dots`, `Ruled`, `Grid`).
3. **Incremental Composition & Dirty-Tile Invalidation (`256×256`):**
   - `TileGrid` records only the `256×256` tiles touched by active strokes, shapes, text blocks, step callouts, or laser decay. When idle (`take_dirty_tiles().is_empty()`), **0 repaints** occur (`0%` idle CPU).
   - **Windows GPU (`WindowsD2dSurface`):** Uses **incremental `committed_cache` composition**—committed non-fading strokes (`!stroke.fading`), shapes, text, step badges, grid lines, and any frozen BGRA backdrop (`ID2D1Bitmap1`) are cached and appended incrementally in O(1) when appending new committed strokes, while dynamic active strokes, fading ink, laser trails, click-through **Cursor Highlight Halo**, **Multi-Pill KeyCast HUD**, cursor ring, and spotlight vignette composite cleanly on top per frame.
   - **Native Floating Camera Window (`capink-platform::windows::camera`):** Standalone premultiplied layered window (`WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED`, `UpdateLayeredWindow`) fed by Windows Media Foundation (`IMFSourceReader`: `NV12`/`YUY2`/`RGB24`/`RGB32`) via division-free DDA zoomed resampling, compile-time `const` RGB LUT filters (5 filters), 4 virtual ring lights, `CameraMaskCache` fast-path with **6 shapes** (Circle / Rounded Square / Squircle / Oval / 3:4 Portrait / 16:9), drag corner snap, wheel-resize, mirror, border/shadow/label controls, `WDA_EXCLUDEFROMCAPTURE` OBS hide toggle, and strict MITRE `T1125` hardware LED shutdown on close.
   - **CPU / Headless (`SoftwareTiledRenderer`):** Performs **`256×256` per-tile clipping** across a persistent zero-alloc multi-threaded `RenderWorkerPool` (`div255_round` + `UNPREMUL_RECIP` LUT + `DisjointTileSurface`), only rasterizing and blending primitives whose padded bounding boxes intersect dirty tiles.

---

## 3. GPU Composition, Freeze+Zoom, Desktop Shell & `AppConfig`

1. **Overlay HWND & DirectComposition (`capink-render` + `capink-platform`):**
   - `WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` (+ toggleable `WS_EX_TRANSPARENT` click-through) backed by `Direct2D 1.1 + DirectWrite + DirectComposition` (`DXGI_ALPHA_MODE_PREMULTIPLIED`) and `DWMWA_CLOAK` instant show/hide without GDI layered-window flicker.
   - Animation timers adapt dynamically to the active monitor's native refresh rate (`60–480Hz+`, `4–33 ms` `SetTimer` intervals) or any user-selected FPS cap (`Auto / 60 / 120 / 144 / 240 / 360 / Uncapped`) only while fading/laser/ripple animations are active, paired with `240Hz+` stylus input ingestion (`Present(0, 0)` unthrottled under `Auto`/`Uncapped`) and **0 idle repaints** when stationary.
2. **Real Freeze + Live Zoom (`BitBlt` BGRA + `ID2D1Bitmap1` + `Matrix3x2` + Pan):**
   - Entering Freeze+Zoom captures the live desktop region via GDI `BitBlt` into an opaque BGRA buffer (`BgraScreenSnapshot`), uploads it directly to a GPU `ID2D1Bitmap1` without intermediate RGBA channel swizzling, and transforms both the frozen desktop backdrop and vector annotations together via `Matrix3x2` pan/zoom transforms (with middle-mouse drag zoom panning).
3. **Draggable DPI-Aware Stealth Toolbar with Compact/Full Modes (`WDA_EXCLUDEFROMCAPTURE`):**
   - Separate `WS_EX_NOACTIVATE` floating HWND scaled per-monitor via Per-Monitor DPI v2, supporting `ToolbarOrientation::Horizontal` & `Vertical`, `Dark`/`Light`/`System` themes, `auto_hide_while_drawing`, and **dragging within the active monitor** (switch monitors via the System Tray `Switch Monitor` submenu), never stealing focus from IDEs/slides, with `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE | WDA_NONE)` to stay invisible in OBS/Zoom/Teams while annotations remain visible.
   - **`ToolbarConfig` Compact & Full Modes:** Defaults to `compact: true` to keep the on-screen footprint minimal during live coding, with user-customizable `compact_items` and `full_items` (34-item default, up to 36 items) persisted in `AppConfig`.
4. **Global Hotkeys, System Tray & `AppConfig` Wiring (`apps/desktop` + `capink-platform`):**
   - Win32 Global Hotkeys via `RegisterHotKey` driven by validated **US ANSI** and **LATAM `AltGr`-safe** profiles (`HotkeyProfile`).
   - Native System Tray via `Shell_NotifyIconW` (using the embedded CapInk brand icon scaled to `SM_CXSMICON`) providing Overlay toggle, Click-Through toggle, Toolbar Capture Visibility, Auto-Hide While Drawing, Cursor Ring, Launch at Login (`HKCU\...\Run` autostart), Freeze+Zoom, **`Board Mode`** switching (`Transparent Overlay`, `Whiteboard`, `Blackboard`), **`Switch Monitor`** submenu (on multi-monitor setups), Save Snapshot PNG, Screenshot to Clipboard, Export PDF, Clear Board, **`Export Diagnostics (diag.zip)...`**, and Quit (all localized dynamically via `set_locale`).
   - **Persistent `AppConfig` Fields Wired at Runtime:** `input.*` (`pressure_gamma`, `pressure_min_width_ratio`, `tilt_shading_strength`, `eraser_tip_enabled`, `smoothing_enabled`, `min_cutoff_hz`, `beta`, `d_cutoff_hz`, `palm_rejection`, `tablet_backend`), `tools.*` (base/highlighter/laser/shape widths, opacities, `per_tool_widths`, `per_tool_opacities`, `shape_filled_default`, `default_stroke_style`, `snap_angle_deg`, `text_font_size_dip`, `step_badge_radius_dip`, `eraser_radius_norm`), `canvas.*` (`default_board_mode`, `grid_style`, `spotlight.enabled` / `radius_norm` / `dim_opacity`, `fading_ink`, `cursor_ring`), `toolbar.*` (`visible`, `position`, `orientation`, `theme`, `opacity`, `scale`, `excluded_from_capture`, `auto_hide_while_drawing`, `compact`, `compact_items`, `full_items`), `performance.*` (`profile` with live `Auto` re-apply, `quality_policy`, `max_undo_depth`, `max_worker_threads`, `renderer` Direct2D vs WARP/Software fallback), `system.*` (`autostart`, `language`), `hotkeys.*`, `network.*`, and `palette.*`.

---

## 4. Adaptive Quality Tiers (`Q3 → Q0`)

`QualityController` (`capink-core::quality`) uses hysteresis around `QualityPolicy` defaults (`target_frame_budget_us = 16_000` [16 ms], `force_q0_on_battery = true`):

| Condition / Tier | Hysteresis & Power Trigger | Renderer Behavior |
|---|---|---|
| **Step Down (`Q3 → Q2 → Q1 → Q0`)** | **3 consecutive frames `> 16 ms`** (`> target_frame_budget_us`) step down one tier | Deadband `[8 ms, 16 ms]` resets both counters without oscillating |
| **Step Up (`Q0 → Q1 → Q2 → Q3`)** | **12 consecutive frames `< 8 ms`** (`< target_frame_budget_us / 2`) step up one tier | Prevents rapid tier ping-pong under bursty stylus loads |
| **Battery Override (`Q0LowLatency`)** | Win32 `GetSystemPowerStatus` + `WM_POWERBROADCAST` (`PBT_APMPOWERSTATUSCHANGE`) immediately forces `Q0LowLatency` when `force_q0_on_battery: true` | Restores adaptive tier immediately on AC reconnect |
| **`Q3Ultra` / `Q2High`** | Default AC tier (`Q3Ultra`) or single-step degraded (`Q2High`) | `WindowsD2dSurface`: `PER_PRIMITIVE` AA + laser halo; `SoftwareTiledRenderer`: edge AA + laser halo |
| **`Q1Balanced`** | After 2 step-downs (`3 + 3` over-budget frames) | `WindowsD2dSurface` & `SoftwareTiledRenderer` skip laser halo; standard AA preserved |
| **`Q0LowLatency`** | After 3 step-downs or while on battery | `WindowsD2dSurface` switches to `D2D1_ANTIALIAS_MODE_ALIASED` and skips laser halo; `SoftwareTiledRenderer` disables edge AA (reduced supersampling) and skips laser halo |

---

## 5. Security, Licensing & Diagnostics Hardening

- **Pure-Rust Constant-Time RFC 8032 Ed25519 (`capink-license`):** Offline-first `CAPINK1.<payload>.<sig>` verifier implemented in pure safe Rust using constant-time curve/scalar primitives (`subtle` / `zeroize`) and explicit **small-order point rejection** to prevent signature malleability/forgeries. *(Commercial billing integrations for Stripe MX, Microsoft Store, Apple App Store, and Google Play are **Planned** for `v0.3+`.)*
- **Sticker packs are not shipped (`capink-protocol`):** The product has no sticker loader, manifest validator, or SVG parser, so no SVG sanitizer control exists to claim. `capink-protocol` exposes only the `StickerManifest`/`StickerItem` serde types; the former dead `validate_manifest`/`sanitize_svg` subsystems and `PairingChallenge` PIN validation were removed (#213) rather than documented as live controls.
- **Hardened TCP / OSC Control Plane (`capink-protocol` + `apps/desktop`):**
  - Bound-checked OSC 1.0 UDP parser (`127.0.0.1:9001`, disabled by default) and localhost-default TCP JSON-RPC bridge (`127.0.0.1:9002`, disabled by default) for the 23-action Stream Deck SDK v2 plugin (`plugins/streamdeck`) / Bitfocus Companion / Mobile Companion.
  - Enforced payload size caps (`8192` bytes TCP line / `8192` bytes OSC packet), `require_auth: true` default enforcing constant-time SHA-256 `auth_token` comparison on TCP JSON-RPC and rejecting unauthenticated side-effect OSC commands (`ExportPdf`, `ScreenshotClipboard`, `SaveSnapshotPng`, `ToggleToolbarCapture`, `ToggleFreezeZoom`, `ToggleLoupe`, and `ToggleCameraBubble`), and defensive error handling against malformed/oversized frames.
- **Privacy-Scrubbed Diagnostics (`capink-diag`):**
  - `TelemetryRing` (`p50/p95/p99`, `idle_repaints`), rolling daily `RollingLogger` (typed `LogLevel` enum rendering canonical uppercase `ERROR`/`WARN`/`INFO`/`DEBUG`/`TRACE`, filtered by case-insensitive `CAPINK_LOG_LEVEL` with default `INFO` and invalid values falling back to `INFO`), and `diag.zip` archive builder running `scrub_sensitive` with **user home path, email address, `CAPINK1.*` token, and `network.auth_token` redaction** before writing logs or system snapshots.
- **Compliance Mapping & Binary/Web Hardening ([`docs/SECURITY_COMPLIANCE.md`](SECURITY_COMPLIANCE.md)):**
  - Maps technical controls to **NIST SP 800-218 (SSDF)**, **MITRE ATT&CK**, and **OWASP Top 10 / ASVS** traceability.
  - Enforces Windows DLL search-order hardening via `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` (and `LoadLibraryExW(..., LOAD_LIBRARY_SEARCH_SYSTEM32)`), MSVC Control Flow Guard (`/guard:cf`) + CET Shadow Stack (`/CETCOMPAT`) on Windows, Full RELRO (`-Wl,-z,relro,-z,now`) on Linux, continuous `cargo audit` + `npm audit` zero-CVE CI gates, and a strict `<meta>` Content Security Policy on `https://capink.pro/`.

---

## 6. Multi-Page WinAnsi PDF 1.4 & PNG Export

- **`BoardDeck` → Multi-Page PDF 1.4 (`capink-core::export_pdf`):** Exports every board in the active `BoardDeck` as an individual page in a valid PDF 1.4 document with WinAnsi text encoding, grid/board backgrounds, filled/dashed Shift-constrained shapes, Step callouts, and pressure strokes.
- **PNG Export (`capink-render::software`):** Renders via `SoftwareTiledRenderer` (`256×256` premultiplied RGBA tiles) and encodes lossless PNG bytes.

---

## 7. CI/CD, Coverage, Binary Size Ceiling & Repository Layout

- **CI & Release Matrix (`.github/workflows/ci.yml`, `release.yml`):**
  - **6 OS × arch targets** (`windows-x86_64` on `windows-latest`, `windows-arm64` on `windows-11-arm`, `linux-x86_64` on `ubuntu-latest`, `linux-arm64` on `ubuntu-24.04-arm`, `macos-arm64` on `macos-latest`, `macos-x86_64` on `macos-latest` via Rosetta) + **`macos-universal`** Mach-O (`lipo` verified under both `arm64` and `arch -x86_64` `P01–P09` smoke/bench runs).
  - **macOS CI scheduling**. Every push to `main` runs CI, including documentation and packaging changes. Both macOS build targets share one standard Apple Silicon runner. Each target has separate workspace tests, release builds, smoke and benchmark results, size checks, checksums and artifacts. Promotions from `fleet-release/` to `main` exercise Rosetta before merge, as do PRs changing the matrix or build action. Other PRs targeting `main` keep their five targets. PRs targeting `develop` run the separate admission workflow. Run `ruby scripts/check-ci-contract.rb` to check triggers and `node --test scripts/ci-plan.test.mjs` to check target selection. The release workflow is independent.
  - **Coverage Job (`cargo-llvm-cov`):** Runs on `ubuntu-latest`, `windows-latest`, and `macos-latest` (`--fail-under-lines 85` on Linux, Windows & macOS; target `>= 90%`), across the workspace unit and integration suites. Per-module line-coverage floors in `.github/workflows/ci.yml` enforce Windows `windows/overlay.rs` `>= 65%` and `windows/camera.rs` `>= 60%`, plus macOS `capink-platform/src/macos.rs` `>= 85%`.
  - **Hard Binary-Size Ceiling:** `< 2.5 MiB` (`2,621,440` bytes) enforced on every single-arch `capink` release binary (`2,493,440` B / `2.38 MiB` Win x64 observed; `3,172,656` B / `3.03 MiB` `macos-universal` v0.2.1, gated `< 5,242,880` B).
  - **Memory & Performance Distinction:** P09 enforces `<= 24 MiB` startup RSS on Windows (`11,196 KiB` startup / `11,908 KiB` post-engine observed) and `<= 16 MiB` on Unix, with `~20–45 MB` active GPU working set during live D2D sessions. `p95 = 841 µs` (`p50 = 211 µs`, `32,014 seg/s` on Zenbook Intel Arc 140V; `16 µs` p50 P07; `< 16 ms` CI gate) reflects the synthetic 10,000-segment incremental CPU `--smoke --bench` workload, whereas `< 10 ms` is the live interactive GPU overlay target (`240Hz+ stylus input · 0 idle repaints`).
  - **Supporting Infrastructure:** `CHANGELOG.md`, [`docs/SECURITY_COMPLIANCE.md`](SECURITY_COMPLIANCE.md), [`docs/MONETIZATION_AND_UPDATES.md`](MONETIZATION_AND_UPDATES.md), `.gitleaks.toml` (CI secret scan), `cargo audit` + `npm audit` zero-CVE gates, `.github/workflows/deploy-site.yml` (`https://capink.pro/`), `assets/icons/` + `scripts/generate-icons.mjs`, `distribution/homebrew/capink.rb` (verified `v0.2.1` `sha256` digests), and `crates/capink-ffi/include/capink.h` (40 C-ABI exports).

---

## 8. Honest Platform Support Matrix (`v0.2.1`)

| Target | Core / CLI / Renderer / Tests | Native Overlay & Input Shell |
|---|---|---|
| **Windows 10/11 (`x86_64` & `arm64`)** | Ready & verified (`P01–P09` `--smoke --bench --json`, workspace test suite) | **Live:** Direct2D + DirectWrite + DirectComposition (`committed_cache`), Freeze+Zoom (`BgraScreenSnapshot` + panning), `GetPointerPenInfoHistory` + `Wintab32` + `WM_POINTERLEAVE`, `GetSystemPowerStatus` / `WM_POWERBROADCAST`, `RegisterHotKey`, `Shell_NotifyIconW` (`Board Mode`, `Switch Monitor`, `SaveSnapshotPng`, `diag.zip`), active-monitor draggable Horizontal/Vertical `WDA_EXCLUDEFROMCAPTURE` toolbar, `HKCU` autostart |
| **macOS (`arm64`, `x86_64`, `universal`)** | **Core / CLI / Headless Control Bridge Ready** (`P01–P09` `--smoke --bench --json`) | **In Progress:** `NSWindow` / `NSEvent` / `RegisterEventHotKey` overlay shell planned on top of `capink-platform::macos` |
| **Linux (`x86_64` & `arm64`)** | **Core / CLI / Headless Control Bridge Ready** (`P01–P09` `--smoke --bench --json`) | **In Progress:** `XShape` + `XInput2` and Wayland `zwlr_layer_shell_v1` + `zwp_tablet_manager_v2` planned on top of `capink-platform::linux` |
| **Android & iOS/iPadOS** | Ready via `capink-ffi` C-ABI (40 exports in `include/capink.h`) | **FFI Ready:** Downstream Android (`SYSTEM_ALERT_WINDOW` / `.so`) and iOS (`PencilKit` companion / `.xcframework`) shells live outside this workspace |
