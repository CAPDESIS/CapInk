# CapInk System Architecture

## 1. Crate Dependency Graph

```text
                apps/desktop (capink CLI + Tray + Hotkeys + OSC/TCP + Overlay)
                 /            |               |              \
     capink-platform     capink-render   capink-protocol   capink-diag
            |                 |               |               |
            +--------+--------+---------------+---------------+
                     |
                capink-core (#![forbid(unsafe_code)])  <--- capink-ffi (C-ABI: Android & iOS)
                     |
                capink-license (#![forbid(unsafe_code)])
```

## 2. Live Ink & Rendering Pipeline

1. **Input Ingestion (`capink-platform`):**
   - Windows: `WM_POINTERDOWN/UPDATE/UP` (`GetPointerFramePenInfoHistory`) for MPP/Windows Ink (`ELAN9008`, Surface Pen, Wacom in Windows Ink mode) + dynamic `Wintab32.dll` loader (`WT_PACKET`) when Windows Ink is disabled.
   - macOS: `NSEvent` tablet pressure, tilt, and `pointingDeviceType`.
   - Linux: Wayland `zwp_tablet_manager_v2` / X11 `XInput2`.
2. **Palm Rejection & Filtering (`capink-core`):**
   - Strict `PalmRejectionState` drops `Touch` while pen proximity is active or within `350 ms` post-lift; `PenButton::EraserTip` routes directly to stroke removal.
   - `OneEuroFilter2D` stabilizes low-speed jitter while keeping fast sweeps lag-free.
   - `StrokeRibbon` tessellates variable-width geometry from normalized pressure & tilt.
3. **Incremental Dirty-Tile Invalidation (`256×256`):**
   - `TileGrid` records touched tiles per segment/shape/text update.
   - When idle (`take_dirty_tiles().is_empty()`), **0 repaints** occur (`0%` CPU).
4. **Window Composition:**
   - **Overlay HWND:** `WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` (+ toggleable `WS_EX_TRANSPARENT`) backed by `Direct2D 1.1 + DirectComposition` (`DXGI_ALPHA_MODE_PREMULTIPLIED`) and `DWMWA_CLOAK` instant show/hide.
   - **Mini-Toolbar HWND:** Independent `WS_EX_NOACTIVATE` floating window with `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE | WDA_NONE)` so presenters can hide the controls from OBS/Zoom/Teams while keeping annotations visible.

## 3. Adaptive Quality Tiers (`Q3 → Q0`)

| Tier | Trigger | Behavior |
|---|---|---|
| `Q3Ultra` | `p95 < 8 ms`, AC power | Full anti-aliased variable-width ribbons, soft laser halo, spotlight vignette |
| `Q2High` | `p95 >= 8 ms` | Standard AA strokes, reduced laser glow passes |
| `Q1Balanced` | `p95 >= 14 ms` | Fast polyline tessellation, simpler highlighter blend |
| `Q0LowLatency` | `p95 >= 20 ms` or `on_battery` | Minimum GPU/CPU work prioritizing sub-16ms pen-to-pixel response |
