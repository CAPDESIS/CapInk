# Mobile FFI Integration Guide (Android & iOS/iPadOS)

`crates/capink-ffi` exposes a stable, panic-safe, zero-allocation-leak C-ABI (`crates/capink-ffi/include/capink.h`) wrapping `capink-core` and `capink-license` so downstream mobile apps share the exact same One-Euro stroke smoothing, strict palm rejection, `256×256` dirty-tile invalidation, multi-page PDF 1.4 export, and RFC 8032 Ed25519 license verification.

> **Workspace Scope:** The native mobile app shells (`android/` Kotlin/JNI and `ios/` Swift/PencilKit) live **downstream** outside this core Rust workspace. This repository builds and tests the shared `capink-ffi` library (`.so`, `.dylib`, `.dll`, static `.a`, and `crates/capink-ffi/include/capink.h`).

---

## 1. C-ABI Surface (All 40 Exports in `crates/capink-ffi/include/capink.h`)

Always include `crates/capink-ffi/include/capink.h` as the canonical header for exact C types, enums (`CapInkPointerSource`, `CapInkPointerPhase`, `CapInkToolId`, `CapInkStrokeStyle`, `CapInkBoardMode`, `CapInkGridStyle`), and parameter signatures. All **40** exported C-ABI functions are listed below:

- **Version & Lifecycle (5):**
  - `const char *capink_version(void)` — static NUL-terminated crate SemVer string (`"0.2.1"`).
  - `CapInkHandle *capink_engine_new(uint32_t width_dip, uint32_t height_dip, float dpi_scale)` — allocate an opaque thread-safe `CapInkHandle` (`Mutex<CapInkEngine>`) for logical DIP dimensions (`1..=16384`) and DPI scale (`0.25..=8.0`). Returns `NULL` on invalid arguments.
  - `void capink_engine_free(CapInkHandle *handle)` — free a `CapInkHandle` (safe to pass `NULL`; a second free of the same pointer, or a pointer this library never returned, is ignored).
  - `int32_t capink_engine_resize(CapInkHandle *handle, uint32_t width_dip, uint32_t height_dip, float dpi_scale)` — update logical DIP dimensions and DPI scale when rotating or moving across displays.
  - `bool capink_engine_tick(CapInkHandle *handle, uint64_t now_us)` — advance time-based state (e.g., laser / fading-ink decay); returns `true` if visual output changed.
- **Pointer Input, Proximity & Click-Through (3):**
  - `int32_t capink_engine_pointer_event(CapInkHandle *handle, int32_t source, uint8_t is_eraser_tip, int32_t phase, float nx, float ny, float pressure, float tilt_x, float tilt_y, uint64_t timestamp_us)` — feed normalized `[0.0..1.0]` coordinates, pressure, tilt (`tilt_x`, `tilt_y`), pointer source (`0=Pen`, `1=Touch`, `2=Mouse`), eraser-tip flag (`uint8_t`, `0`=tip, non-zero=eraser), phase (`0=Down`, `1=Move`, `2=Up`), and microsecond timestamp (`timestamp_us`). Returns `1` if applied, `0` if ignored, `-1` on null/panic, `-2` on invalid arguments.
  - `int32_t capink_engine_set_pen_proximity(CapInkHandle *handle, uint8_t in_proximity, uint64_t timestamp_us)` — update stylus proximity state (`uint8_t`: `0`=out, non-zero=in) for palm rejection.
  - `int32_t capink_engine_set_click_through(CapInkHandle *handle, uint8_t enabled)` — enable (`!= 0`) or disable (`0`) click-through passthrough mode (`uint8_t`).
- **Tools, Palette, Widths, Styles, Board & View Controls (17):**
  - `int32_t capink_engine_set_tool(CapInkHandle *handle, int32_t tool_id)` — switch active `CapInkToolId` (`0=Pen`, `1=Highlighter`, `2=EraserStroke`, `3=EraserArea`, `4=Arrow`, `5=Rect`, `6=Ellipse`, `7=Line`, `8=TextBlock`, `9=StepBadge`, `10=Laser`, `11=Spotlight`, `12=Redact`) and clear `click_through` so drawing can begin immediately.
  - `int32_t capink_engine_set_color(CapInkHandle *handle, uint8_t r, uint8_t g, uint8_t b, uint8_t a)` — set active RGBA stroke/shape color.
  - `int32_t capink_engine_set_pen_width(CapInkHandle *handle, float base_dip, float highlighter_dip)` — set base pen width (`0.5..=64.0` DIP) and highlighter width (`2.0..=128.0` DIP).
  - `int32_t capink_engine_adjust_width(CapInkHandle *handle, float delta_steps)` — adjust stroke width (or `Spotlight` radius) for the active tool by `delta_steps` (`-64.0..=64.0`).
  - `int32_t capink_engine_set_tool_width(CapInkHandle *handle, uint32_t tool_id, float width_dip)` — set per-tool stroke width override (`0.5..=128.0` DIP) for `tool_id` (`0..=12`).
  - `int32_t capink_engine_set_stroke_style(CapInkHandle *handle, int32_t style, uint8_t shape_filled)` — set stroke style (`int32_t`: `0=Solid`, `1=Dashed`, `2=Dotted`) and shape fill flag (`uint8_t`: `0=unfilled`, non-zero=`filled`).
  - `int32_t capink_engine_toggle_shape_filled(CapInkHandle *handle)` — toggle closed-shape fill mode (`1=filled`, `0=unfilled`, `-1` on null/panic).
  - `int32_t capink_engine_cycle_stroke_style(CapInkHandle *handle)` — cycle stroke dash style (`0=Solid -> 1=Dashed -> 2=Dotted -> 0=Solid`, `-1` on null/panic).
  - `int32_t capink_engine_set_board_mode(CapInkHandle *handle, int32_t mode)` — switch `CapInkBoardMode` (`0=Transparent`, `1=Whiteboard`, `2=Blackboard`, `3=FrozenScreen`, `4=CustomColor`).
  - `int32_t capink_engine_set_grid_style(CapInkHandle *handle, int32_t grid)` — switch `CapInkGridStyle` (`0=Blank`, `1=Dots`, `2=Ruled`, `3=Grid`).
  - `int32_t capink_engine_set_fading_ink(CapInkHandle *handle, uint8_t enabled)` — enable (`!= 0`) or disable (`0`) ephemeral fading ink mode (`uint8_t`).
  - `int32_t capink_engine_set_zoom(CapInkHandle *handle, float scale, float cx, float cy)` — set zoom scale (`> 0.0`, clamped to `1.0..=8.0`) and normalized zoom center (`cx`, `cy`).
  - `int32_t capink_engine_toggle_timer(CapInkHandle *handle)` — toggle the presenter break timer visibility/running state (`1`=visible & running, `0`=hidden, `-1` on null/panic).
  - `int32_t capink_engine_adjust_timer_secs(CapInkHandle *handle, int32_t delta_secs)` — adjust the presenter break timer by `delta_secs` seconds (clamped to `10..=5999` s).
  - `int32_t capink_engine_reset_timer(CapInkHandle *handle)` — reset and start the presenter break timer from its configured duration.
  - `int32_t capink_engine_toggle_loupe(CapInkHandle *handle)` — toggle the `2.5×` magnifier loupe lens (`1`=enabled, `0`=disabled, `-1` on null/panic).
  - `int32_t capink_engine_toggle_rainbow_ink(CapInkHandle *handle)` — toggle dynamic HSV Rainbow Ink stroke cycling (`1`=enabled, `0`=disabled, `-1` on null/panic).
- **Undo/Redo & Multi-Page `BoardDeck` (9):**
  - `void capink_engine_clear(CapInkHandle *handle)` — clear all items on the active board page.
  - `bool capink_engine_undo(CapInkHandle *handle)` — undo the last operation on the active page.
  - `bool capink_engine_redo(CapInkHandle *handle)` — redo the last undone operation on the active page.
  - `size_t capink_engine_add_page(CapInkHandle *handle)` — add a new page and switch to it (returns new page index, or `SIZE_MAX` on error).
  - `bool capink_engine_switch_page(CapInkHandle *handle, size_t index)` — switch to the specified page index.
  - `bool capink_engine_next_page(CapInkHandle *handle)` — advance to the next page if available.
  - `bool capink_engine_prev_page(CapInkHandle *handle)` — move to the previous page if available.
  - `size_t capink_engine_page_count(const CapInkHandle *handle)` — return the total number of pages in the deck (`0` on `NULL`).
  - `size_t capink_engine_active_page_index(const CapInkHandle *handle)` — return the active page index (`SIZE_MAX` on `NULL`).
- **Serialization, PDF Export & Memory Ownership (5):**
  - `char *capink_engine_export_json(const CapInkHandle *handle)` — serialize the active `BoardDocument` to a NUL-terminated UTF-8 JSON string.
  - `int32_t capink_engine_load_json(CapInkHandle *handle, const char *json_utf8)` — restore active page state from UTF-8 `BoardDocument` JSON.
  - `uint8_t *capink_engine_export_pdf(const CapInkHandle *handle, size_t *out_len)` — export the entire multi-page deck as WinAnsi PDF 1.4 bytes, writing byte length to `*out_len`.
  - `void capink_bytes_free(uint8_t *ptr, size_t len)` — free a byte buffer returned by `capink_engine_export_pdf` (safe to pass `NULL`; the length is tracked internally, `len` is ignored, and an unknown or already freed pointer is a no-op).
  - `void capink_string_free(char *ptr)` — free a C string returned by `capink_engine_export_json` (safe to pass `NULL`).
- **Offline License Verification (1):**
  - `bool capink_verify_license(const char *token_utf8, const uint8_t *pubkey_32, uint64_t now_unix)` — constant-time RFC 8032 Ed25519 verification of `CAPINK1.*` tokens against a 32-byte public key (bounded `<= 16,384` byte scan, small-order key rejection).

---

## 2. Android (`SYSTEM_ALERT_WINDOW` Overlay + Companion — Downstream Shell)

- **Build `.so` libraries from this workspace:**
  ```bash
  cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o <downstream-android-repo>/app/src/main/jniLibs build --release -p capink-ffi
  ```
- **System Overlay Permission:** Request `Settings.ACTION_MANAGE_OVERLAY_PERMISSION` and attach a `WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY` surface (`FLAG_NOT_FOCUSABLE`, toggling `FLAG_NOT_TOUCHABLE` via `capink_engine_set_click_through`).
- **Stylus & Palm Rejection:** Inspect `MotionEvent.getToolType(i) == MotionEvent.TOOL_TYPE_STYLUS` (map `TOOL_TYPE_ERASER` to `is_eraser_tip = 1`), forward `pressure`, `AXIS_TILT`, and **`eventTimeNanos / 1000`** (converting nanoseconds to `timestamp_us` microseconds) into `capink_engine_pointer_event(...)`. Also forward hover enter/exit events to `capink_engine_set_pen_proximity`.
- **Billing (`Planned` for `v0.3+`):** Google Play Billing Library in the downstream Android shell exchanging purchase tokens for signed `CAPINK1.*` Ed25519 offline tokens verified via `capink_verify_license`.

---

## 3. iOS / iPadOS (`PencilKit` Companion + Whiteboard/PDF — Downstream Shell)

iPadOS does not provide a public third-party system-wide overlay API over other apps. Downstream iOS/iPadOS shells ship:
1. **Wireless High-Frequency Companion Mode:** Captures Apple Pencil strokes (`PKCanvasView` / `UITouch` coalesced samples with `force`, `altitudeAngle`, `azimuthAngle`) and streams normalized `MobileStrokePacket` frames (`capink-protocol`) over LAN UDP/WebSocket (`< 50 ms`) to the Desktop overlay.
2. **Presentation Whiteboard & PDF Annotator:** Uses `capink-ffi` + Metal (`crates/capink-ffi/include/capink.h`) for AirPlay/HDMI/Zoom screen-shared teaching, including `capink_engine_export_pdf` + `capink_bytes_free` for sharing annotated decks.

- **Build `.xcframework`:**
  ```bash
  cargo build --release --target aarch64-apple-ios -p capink-ffi
  cargo build --release --target aarch64-apple-ios-sim -p capink-ffi
  xcodebuild -create-xcframework \
    -library target/aarch64-apple-ios/release/libcapink_ffi.a -headers crates/capink-ffi/include \
    -library target/aarch64-apple-ios-sim/release/libcapink_ffi.a -headers crates/capink-ffi/include \
    -output CapInkFFI.xcframework
  ```
- **Billing (`Planned` for `v0.3+`):** StoreKit 2 IAP verified via CAPDESIS billing backend and cached locally as an offline-first `CAPINK1.*` token verified via `capink_verify_license`.
