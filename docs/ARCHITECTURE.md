# CapInk System Architecture (v2.1)

## 1. Crate Dependency Graph & Safety Boundaries

```text
           apps/desktop (capink CLI + AppConfig + Tray + Global Hotkeys + OSC/TCP + Overlay)
                  /               |                 |                \
      capink-platform       capink-render     capink-protocol     capink-diag
    (OS-isolated unsafe)   (D2D/DW + CPU)    (forbid unsafe)    (forbid unsafe)
             |                    |                 |                |
             +----------+---------+-----------------+----------------+
                        |
                   capink-core (#![forbid(unsafe_code)])  <--- capink-ffi (C-ABI: Android & iOS)
                        |
                   capink-license (#![forbid(unsafe_code)])
```

- `#![forbid(unsafe_code)]` is strictly enforced on `capink-core`, `capink-license`, `capink-protocol`, and `capink-diag`.
- `unsafe` blocks are strictly isolated to Win32/COM/FFI boundaries in `capink-platform`, `capink-render`, and `capink-ffi`, each documented with explicit `// SAFETY:` invariants and clippy-checked in CI on both `ubuntu-latest` and `windows-latest`.

---

## 2. Live Ink, Authoring & Rendering Pipeline

1. **Input Ingestion (`capink-platform`):**
   - **Windows:** `WM_POINTERDOWN/UPDATE/UP/LEAVE` using `GetPointerPenInfoHistory` for high-frequency MPP/Windows Ink (`ELAN9008`, Surface Pen, Wacom in Windows Ink mode), paired with a dynamic `Wintab32.dll` loader (`WintabLoader`) when Windows Ink is disabled.
   - `WM_POINTERLEAVE` clears active pen proximity state immediately so palm rejection recovers cleanly when the stylus leaves digitizer hover range.
   - **macOS / Linux:** Platform probe adapters ready (`NSEvent` / `zwp_tablet_manager_v2` / `XInput2` native overlay shells in progress).
2. **Palm Rejection, Filtering & Vector Authoring (`capink-core`):**
   - `PalmRejectionState` drops `PointerSource::Touch` while pen proximity is active or within a `350 ms` post-lift guard window; `PenButton::EraserTip` routes directly to stroke removal.
   - `OneEuroFilter2D` attenuates low-speed jitter without introducing lag on fast strokes.
   - `StrokeRibbon` tessellates variable-width geometry from normalized pressure and tilt.
   - **v2.1 Authoring Tools:**
     - **Shift-constrained shapes:** Lines, arrows, rectangles, and ellipses with `Shift` axis/aspect snapping plus configurable **filled** and **dashed** stroke styles.
     - **Numbered Step Callouts (`1, 2, 3`):** Sequential auto-incrementing callout markers for step-by-step live explanations.
     - **Interactive DirectWrite Text & Markdown/Code Blocks:** On-screen interactive text editing and Markdown/code-styled blocks rendered crisply via DirectWrite on GPU and bitmap/layout fallback on CPU.
     - **Multi-Board `BoardDeck`:** Multiple switchable boards with independent backgrounds (Transparent, Whiteboard, Blackboard, and **Grid backgrounds**).
3. **Incremental Dirty-Tile Invalidation (`256×256`):**
   - `TileGrid` records only the `256×256` tiles touched by active strokes, shapes, text blocks, step callouts, or laser decay.
   - When idle (`take_dirty_tiles().is_empty()`), **0 repaints** occur (`0%` CPU).

---

## 3. GPU Composition, Freeze+Zoom & Desktop Shell

1. **Overlay HWND & DirectComposition (`capink-render` + `capink-platform`):**
   - `WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` (+ toggleable `WS_EX_TRANSPARENT` click-through) backed by `Direct2D 1.1 + DirectWrite + DirectComposition` (`DXGI_ALPHA_MODE_PREMULTIPLIED`) and `DWMWA_CLOAK` instant show/hide without GDI layered-window flicker.
2. **Real Freeze + Live Zoom (`BitBlt` + `ID2D1Bitmap1` + `Matrix3x2`):**
   - Entering Freeze+Zoom captures the live desktop region via GDI `BitBlt` into an RGBA buffer, uploads it to a GPU `ID2D1Bitmap1`, and transforms both the frozen desktop backdrop and vector annotations together via `Matrix3x2` pan/zoom transforms.
3. **Draggable DPI-Aware Stealth Toolbar (`WDA_EXCLUDEFROMCAPTURE`):**
   - Separate `WS_EX_NOACTIVATE` floating HWND scaled per-monitor via Per-Monitor DPI v2, draggable across monitors, never stealing focus from IDEs/slides, with `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE | WDA_NONE)` to stay invisible in OBS/Zoom/Teams while annotations remain visible.
4. **Global Hotkeys, System Tray & `AppConfig` Persistence (`apps/desktop` + `capink-platform`):**
   - Win32 Global Hotkeys via `RegisterHotKey` driven by validated **US ANSI** and **LATAM `AltGr`-safe** profiles (`HotkeyProfile`).
   - Native System Tray via `Shell_NotifyIconW` for quick board switching, Freeze+Zoom, capture visibility, diagnostics export, and quit.
   - Persistent `AppConfig` JSON storage for layout, palette, board preferences, palm guard timings, and control-plane settings.

---

## 4. Adaptive Quality Tiers (`Q3 → Q0`)

| Tier | Trigger | Behavior |
|---|---|---|
| `Q3Ultra` | `p95 < 8 ms`, AC power | Full anti-aliased variable-width ribbons, DirectWrite text, soft laser halo, spotlight vignette |
| `Q2High` | `p95 >= 8 ms` | Standard AA strokes, reduced laser glow passes |
| `Q1Balanced` | `p95 >= 14 ms` | Fast polyline tessellation, simpler highlighter blend |
| `Q0LowLatency` | `p95 >= 20 ms` or `on_battery` | Minimum GPU/CPU work prioritizing sub-16ms pen-to-pixel response |

---

## 5. Security, Control Plane & Diagnostics Hardening

- **Pure-Rust Constant-Time RFC 8032 Ed25519 (`capink-license`):** Offline-first `CAPINK1.<payload>.<sig>` verifier implemented in pure safe Rust using constant-time curve/scalar primitives (`subtle` / `zeroize`) and explicit **small-order point rejection** to prevent signature malleability/forgeries.
- **XML-AST Allowlist SVG Sanitizer (`capink-protocol`):** Parses sticker SVGs through a strict XML-AST allowlist (permitted geometry elements and safe attributes only), rejecting `<script>`, `on*` event handlers, `<foreignObject>`, external entity/URI references, and malformed XML.
- **Hardened TCP / OSC Control Plane (`capink-protocol` + `apps/desktop`):**
  - Bound-checked OSC 1.0 UDP parser and localhost-default TCP JSON-RPC bridge for Stream Deck / Bitfocus Companion / Mobile Companion.
  - Enforced payload size caps, PIN pairing validation (`PairingChallenge`), and defensive error handling against malformed/oversized frames.
- **Privacy-Scrubbed Diagnostics (`capink-diag`):**
  - `TelemetryRing` (`p50/p95/p99`, `idle_repaints`), rolling daily `RollingLogger`, and `diag.zip` archive builder running `scrub_sensitive` with **email address + JSON-path / token redaction** before writing logs or system snapshots.

---

## 6. Multi-Page WinAnsi PDF 1.4 & PNG Export

- **`BoardDeck` → Multi-Page PDF 1.4 (`capink-core::export_pdf`):** Exports every board in the active `BoardDeck` as an individual page in a valid PDF 1.4 document with WinAnsi text encoding, grid/board backgrounds, filled/dashed Shift-constrained shapes, Step callouts, and pressure strokes.
- **PNG Export (`capink-render::software`):** Renders via `SoftwareTiledRenderer` (`256×256` premultiplied RGBA tiles) and encodes lossless PNG bytes.

---

## 7. Honest Platform Support Matrix

| Target | Core / CLI / Renderer / Tests | Native Overlay & Input Shell |
|---|---|---|
| **Windows 10/11 (`x86_64`)** | Ready & verified (`--smoke --bench --json`) | **Live:** Direct2D + DirectWrite + DirectComposition, Freeze+Zoom, `GetPointerPenInfoHistory` + `Wintab32` + `WM_POINTERLEAVE`, `RegisterHotKey`, `Shell_NotifyIconW`, draggable `WDA_EXCLUDEFROMCAPTURE` toolbar |
| **macOS (`aarch64` / `x86_64`)** | Ready & verified (`--smoke --bench --json`) | **In Progress:** `NSWindow` / `NSEvent` / `RegisterEventHotKey` overlay shell planned on top of `capink-platform::macos` |
| **Linux (`x86_64`)** | Ready & verified (`--smoke --bench --json`) | **In Progress:** `XShape` + `XInput2` and Wayland `zwlr_layer_shell_v1` + `zwp_tablet_manager_v2` planned on top of `capink-platform::linux` |
| **Android & iOS/iPadOS** | Ready via `capink-ffi` C-ABI | **FFI Ready:** Android `SYSTEM_ALERT_WINDOW` / `.so` and iOS `PencilKit` companion / `.xcframework` wrappers ready to bind |
