# Mobile FFI Integration Guide (Android & iOS/iPadOS)

`crates/capink-ffi` exposes a stable, zero-allocation-leak C-ABI wrapping `capink-core` and `capink-license` so Android and iOS share the exact same stroke smoothing, palm rejection, tile dirtying, PDF export, and Ed25519 license verification.

## 1. Android (`SYSTEM_ALERT_WINDOW` Overlay + Companion)

- **Build `.so` libraries:**
  ```bash
  cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o android/app/src/main/jniLibs build --release -p capink-ffi
  ```
- **System Overlay Permission:** Request `Settings.ACTION_MANAGE_OVERLAY_PERMISSION` and attach a `WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY` surface (`FLAG_NOT_FOCUSABLE`, toggling `FLAG_NOT_TOUCHABLE` for click-through).
- **Stylus & Palm Rejection:** Inspect `MotionEvent.getToolType(i) == MotionEvent.TOOL_TYPE_STYLUS` (map `TOOL_TYPE_ERASER` to `EraserTip`), forward `pressure`, `AXIS_TILT`, and `eventTimeNanos * 1000` into `capink_engine_pointer_event(...)`.
- **Billing:** Google Play Billing Library; backend exchanges purchase token into a signed `CAPINK1.*` Ed25519 offline token.

## 2. iOS / iPadOS (`PencilKit` 120Hz Companion + Whiteboard/PDF)

iPadOS does not provide a public third-party system-wide overlay API over other apps. Instead, CapInk ships:
1. **Wireless 120Hz Companion Mode:** Captures Apple Pencil strokes (`PKCanvasView` / `UITouch` coalesced samples with `force`, `altitudeAngle`, `azimuthAngle`) and streams normalized `MobileStrokePacket` frames (`capink-protocol`) over LAN UDP/WebSocket (`<50 ms`) to the Desktop overlay.
2. **Presentation Whiteboard & PDF Annotator:** Uses `capink-ffi` + Metal for AirPlay/HDMI/Zoom screen-shared teaching.

- **Build `.xcframework`:**
  ```bash
  cargo build --release --target aarch64-apple-ios -p capink-ffi
  cargo build --release --target aarch64-apple-ios-sim -p capink-ffi
  xcodebuild -create-xcframework ...
  ```
- **Billing:** StoreKit 2 IAP verified via CAPDESIS billing backend and cached locally as an offline-first `CAPINK1.*` token.
