# Mobile FFI Integration Guide (Android & iOS/iPadOS)

`crates/capink-ffi` exposes a stable, panic-safe, zero-allocation-leak C-ABI (`crates/capink-ffi/include/capink.h`) wrapping `capink-core` and `capink-license` so downstream mobile apps share the exact same One-Euro stroke smoothing, strict palm rejection, `256×256` dirty-tile invalidation, multi-page PDF 1.4 export, and RFC 8032 Ed25519 license verification.

> **Workspace Scope:** The native mobile app shells (`android/` Kotlin/JNI and `ios/` Swift/PencilKit) live **downstream** outside this core Rust workspace. This repository builds and tests the shared `capink-ffi` library (`.so`, `.dylib`, `.dll`, static `.a`, and `crates/capink-ffi/include/capink.h`).

---

## 1. C-ABI Surface (`crates/capink-ffi/include/capink.h`)

Always include `crates/capink-ffi/include/capink.h` as the canonical header for exact C types and parameter signatures. The exported C-ABI covers:

- **Version & Lifecycle:**
  - `capink_version` — static NUL-terminated crate SemVer string (`"0.1.0"`).
  - `capink_engine_new` / `capink_engine_free` — allocate and free an opaque thread-safe `CapInkHandle` (`Mutex<CapInkEngine>`).
  - `resize` (`capink_engine_resize`) — update logical DIP dimensions and DPI scale when rotating or moving across displays.
  - `tick` (`capink_engine_tick`) — advance time-based state (e.g., laser / fading-ink decay) and dirty-tile tracking.
- **Pointer Input, Proximity & Click-Through:**
  - `capink_engine_pointer_event` — feed normalized `[0.0..1.0]` coordinates, pressure, tilt (`tilt_x`, `tilt_y`), pointer source (`Pen`, `Touch`, `Mouse`), phase (`Down`, `Move`, `Up`), eraser-tip flag, and microsecond timestamp (`timestamp_us`).
  - `set_pen_proximity` (`capink_engine_set_pen_proximity`) — notify palm-rejection state when stylus hover enters or leaves digitizer range.
  - `set_click_through` (`capink_engine_set_click_through`) — toggle pass-through mode (`FLAG_NOT_TOUCHABLE` / overlay hit-test bypass).
- **Tools, Palette, Board & View Controls:**
  - `set_tool` (`capink_engine_set_tool`) — switch active `ToolKind` (Pen, Highlighter, EraserStroke, EraserArea, Line, Arrow, Rect, Ellipse, TextBlock, StepBadge, Laser, Spotlight).
  - `set_color` (`capink_engine_set_color`) — set active RGBA stroke/shape color.
  - `set_board_mode` (`capink_engine_set_board_mode`) — switch `BoardMode` (`Transparent`, `Whiteboard`, `Blackboard`, `FrozenScreen`).
  - `set_grid_style` (`capink_engine_set_grid_style`) — switch `GridStyle` (`Blank`, `Dots`, `Ruled`, `Grid`).
  - `set_fading_ink` (`capink_engine_set_fading_ink`) — enable/disable ephemeral fading ink and configure lifetime.
  - `set_zoom` (`capink_engine_set_zoom`) — adjust viewport pan/zoom transform.
- **Undo/Redo & Multi-Page `BoardDeck`:**
  - `capink_engine_clear` — clear the active board.
  - `capink_engine_undo` / `redo` (`capink_engine_redo`) — step backward and forward through the bounded undo/redo stack.
  - `add_page` / `switch_page` / `next_page` / `prev_page` — manage multi-page boards inside `BoardDeck`.
- **Serialization, PDF Export & Memory Ownership:**
  - `capink_engine_export_json` + `capink_string_free` — serialize board state to UTF-8 JSON and free the C string.
  - `load_json` (`capink_engine_load_json`) — restore board state from JSON.
  - `export_pdf` (`capink_engine_export_pdf`) + `bytes_free` (`capink_bytes_free`) — export multi-page WinAnsi PDF 1.4 bytes and free the returned buffer safely across the FFI boundary.
- **Offline License Verification:**
  - `capink_verify_license` — constant-time RFC 8032 Ed25519 verification of `CAPINK1.*` tokens (bounded `<= 16,384` byte scan, small-order key rejection).

---

## 2. Android (`SYSTEM_ALERT_WINDOW` Overlay + Companion — Downstream Shell)

- **Build `.so` libraries from this workspace:**
  ```bash
  cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o <downstream-android-repo>/app/src/main/jniLibs build --release -p capink-ffi
  ```
- **System Overlay Permission:** Request `Settings.ACTION_MANAGE_OVERLAY_PERMISSION` and attach a `WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY` surface (`FLAG_NOT_FOCUSABLE`, toggling `FLAG_NOT_TOUCHABLE` via `set_click_through`).
- **Stylus & Palm Rejection:** Inspect `MotionEvent.getToolType(i) == MotionEvent.TOOL_TYPE_STYLUS` (map `TOOL_TYPE_ERASER` to `EraserTip`), forward `pressure`, `AXIS_TILT`, and **`eventTimeNanos / 1000`** (converting nanoseconds to `timestamp_us` microseconds!) into `capink_engine_pointer_event(...)`. Also forward hover enter/exit events to `set_pen_proximity`.
- **Billing (`Planned` for `v0.2+`):** Google Play Billing Library in the downstream Android shell exchanging purchase tokens for signed `CAPINK1.*` Ed25519 offline tokens verified via `capink_verify_license`.

---

## 3. iOS / iPadOS (`PencilKit` 120Hz Companion + Whiteboard/PDF — Downstream Shell)

iPadOS does not provide a public third-party system-wide overlay API over other apps. Downstream iOS/iPadOS shells ship:
1. **Wireless 120Hz Companion Mode:** Captures Apple Pencil strokes (`PKCanvasView` / `UITouch` coalesced samples with `force`, `altitudeAngle`, `azimuthAngle`) and streams normalized `MobileStrokePacket` frames (`capink-protocol`) over LAN UDP/WebSocket (`< 50 ms`) to the Desktop overlay.
2. **Presentation Whiteboard & PDF Annotator:** Uses `capink-ffi` + Metal (`crates/capink-ffi/include/capink.h`) for AirPlay/HDMI/Zoom screen-shared teaching, including `export_pdf` + `bytes_free` for sharing annotated decks.

- **Build `.xcframework`:**
  ```bash
  cargo build --release --target aarch64-apple-ios -p capink-ffi
  cargo build --release --target aarch64-apple-ios-sim -p capink-ffi
  xcodebuild -create-xcframework \
    -library target/aarch64-apple-ios/release/libcapink_ffi.a -headers crates/capink-ffi/include \
    -library target/aarch64-apple-ios-sim/release/libcapink_ffi.a -headers crates/capink-ffi/include \
    -output CapInkFFI.xcframework
  ```
- **Billing (`Planned` for `v0.2+`):** StoreKit 2 IAP verified via CAPDESIS billing backend and cached locally as an offline-first `CAPINK1.*` token verified via `capink_verify_license`.
