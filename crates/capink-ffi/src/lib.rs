#![deny(missing_docs)]
//! Stable C-ABI bridge exposing `capink-core` and `capink-license` to Android (JNI/Kotlin)
//! and iOS/iPadOS (Swift/PencilKit).

use capink_core::{
    BoardMode, CapInkEngine, ColorRgba, EngineConfig, GridStyle, MonitorId, MonitorRect, PenButton,
    PointSample, PointerPhase, PointerResolution, PointerSource, StrokeStyleKind, ToolKind,
    export_deck_to_pdf,
};
use capink_license::verify_token;
use parking_lot::Mutex;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::panic::{AssertUnwindSafe, catch_unwind};

const MAX_LICENSE_TOKEN_BYTES: usize = 16_384;
const MAX_LOAD_JSON_BYTES: usize = 16 * 1024 * 1024;
const MAX_PANIC_LOG_CONTEXT_BYTES: usize = 128;
const MAX_PANIC_LOG_PAYLOAD_BYTES: usize = 512;
const PANIC_LOG_TRUNCATED_SUFFIX: &str = "...<truncated>";
const VERSION_CSTR: &CStr =
    match CStr::from_bytes_with_nul(concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes()) {
        Ok(s) => s,
        Err(_) => panic!("CARGO_PKG_VERSION contains interior NUL byte"),
    };

/// Catches a panic escaping a C-ABI entry point, emits one bounded diagnostic line to stderr
/// carrying `context` and the panic payload, and returns `None` so the caller can return its
/// documented fallback (`null`, `-1`, `false`, ...). Non-panicking calls return `Some(value)`.
fn ffi_catch<T>(context: &str, f: impl FnOnce() -> T) -> Option<T> {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(value) => Some(value),
        Err(payload) => {
            eprintln!("{}", format_caught_panic(context, payload.as_ref()));
            None
        }
    }
}

fn escape_bounded(raw: &str, max_bytes: usize) -> String {
    let mut escaped = String::with_capacity(raw.len().min(max_bytes));
    let mut truncated = false;
    for ch in raw.chars() {
        let before = escaped.len();
        match ch {
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            ch if ch.is_control() => {
                escaped.push_str(&format!("\\u{{{:x}}}", u32::from(ch)));
            }
            ch => escaped.push(ch),
        }
        if escaped.len() > max_bytes {
            escaped.truncate(before);
            truncated = true;
            break;
        }
    }
    if truncated {
        escaped.push_str(PANIC_LOG_TRUNCATED_SUFFIX);
    }
    escaped
}

fn format_caught_panic(context: &str, payload: &(dyn std::any::Any + Send)) -> String {
    let raw = if let Some(message) = payload.downcast_ref::<&'static str>() {
        *message
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.as_str()
    } else {
        "<non-string panic payload>"
    };
    let payload = if raw.is_empty() {
        "<empty panic payload>".to_owned()
    } else {
        escape_bounded(raw, MAX_PANIC_LOG_PAYLOAD_BYTES)
    };
    format!(
        "[capink-ffi] panic caught in {}: {payload}",
        escape_bounded(context, MAX_PANIC_LOG_CONTEXT_BYTES)
    )
}

fn is_valid_monitor_params(width_dip: u32, height_dip: u32, dpi_scale: f32) -> bool {
    (1..=16_384).contains(&width_dip)
        && (1..=16_384).contains(&height_dip)
        && dpi_scale.is_finite()
        && (0.25..=8.0).contains(&dpi_scale)
}

/// # Safety
/// `ptr` must be non-null and readable up to the first NUL byte or `max_bytes + 1` bytes.
unsafe fn read_bounded_cstr<'a>(ptr: *const c_char, max_bytes: usize) -> Option<&'a str> {
    let mut len = 0usize;
    loop {
        // SAFETY: Caller guarantees `ptr` is readable up to the NUL terminator or `max_bytes + 1`.
        let byte = unsafe { *ptr.cast::<u8>().add(len) };
        if byte == 0 {
            break;
        }
        len += 1;
        if len > max_bytes {
            return None;
        }
    }
    // SAFETY: `0..len` contains non-NUL bytes within the caller-supplied buffer.
    let bytes = unsafe { std::slice::from_raw_parts(ptr.cast::<u8>(), len) };
    std::str::from_utf8(bytes).ok()
}

/// C-ABI tool ids (`CapInkToolId` in `capink.h`) mapped to core tools. This table is the single
/// source of truth: the core `ToolKind` declaration order is NOT the ABI order, so no code may
/// cast between the two by ordinal. `tool_table_matches_header` pins it to `capink.h`.
pub(crate) const TOOL_ABI_TABLE: [(i64, ToolKind); 13] = [
    (0, ToolKind::Pen),
    (1, ToolKind::Highlighter),
    (2, ToolKind::EraserStroke),
    (3, ToolKind::EraserArea),
    (4, ToolKind::Arrow),
    (5, ToolKind::Rect),
    (6, ToolKind::Ellipse),
    (7, ToolKind::Line),
    (8, ToolKind::TextBlock),
    (9, ToolKind::StepBadge),
    (10, ToolKind::Laser),
    (11, ToolKind::Spotlight),
    (12, ToolKind::Redact),
];

fn tool_from_abi_id(id: i64) -> Option<ToolKind> {
    TOOL_ABI_TABLE
        .iter()
        .find_map(|(abi, tool)| (*abi == id).then_some(*tool))
}

/// Addresses of engine handles created by `capink_engine_new` and not yet freed. Lets
/// `capink_engine_free` ignore a second free (or a pointer that never came from this library)
/// instead of aborting the host process.
static LIVE_HANDLES: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// Outstanding PDF buffers as `(address, length)`. `capink_bytes_free` takes the length from
/// here and ignores the caller-supplied one, so a wrong `len` can no longer corrupt the heap.
static LIVE_BYTES: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

#[cfg(test)]
static FORCE_ENGINE_NEW_PANIC: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Addresses of JSON C strings handed out by `capink_engine_export_json` and not yet freed.
/// `capink_string_free` only reclaims registered addresses, so a second free (or a foreign
/// pointer) is ignored instead of reconstructing a freed `CString`, double-free UB (#216).
static LIVE_STRINGS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

/// Opaque thread-safe handle to a `CapInkEngine` instance.
pub struct CapInkHandle {
    engine: Mutex<CapInkEngine>,
}

/// Returns a static NUL-terminated UTF-8 string containing the `capink-ffi` crate version.
/// Returns `null` if an unexpected panic is caught at the FFI boundary.
#[unsafe(no_mangle)]
pub extern "C" fn capink_version() -> *const c_char {
    ffi_catch("capink_version", || VERSION_CSTR.as_ptr()).unwrap_or(std::ptr::null())
}

/// Creates a new `CapInkHandle` for the given logical DIP dimensions and DPI scale.
/// Returns `null` if `width_dip`/`height_dip` are outside `1..=16384` or `dpi_scale` is
/// non-finite / outside `0.25..=8.0`.
///
/// # Safety
/// Caller must eventually free the returned pointer with `capink_engine_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_new(
    width_dip: u32,
    height_dip: u32,
    dpi_scale: f32,
) -> *mut CapInkHandle {
    ffi_catch("capink_engine_new", || {
        #[cfg(test)]
        if FORCE_ENGINE_NEW_PANIC.swap(false, std::sync::atomic::Ordering::SeqCst) {
            panic!("synthetic panic for FFI logging test");
        }
        if !is_valid_monitor_params(width_dip, height_dip, dpi_scale) {
            return std::ptr::null_mut();
        }
        let Ok(mon) = MonitorRect::new(MonitorId(1), 0, 0, width_dip, height_dip, dpi_scale) else {
            return std::ptr::null_mut();
        };
        let boxed = Box::new(CapInkHandle {
            engine: Mutex::new(CapInkEngine::new(mon, EngineConfig::default())),
        });
        let raw = Box::into_raw(boxed);
        LIVE_HANDLES.lock().push(raw as usize);
        raw
    })
    .unwrap_or(std::ptr::null_mut())
}

/// Frees a handle. Safe to call with `NULL`, and a second free of the same pointer (or a pointer
/// this library never returned) is ignored. The handle must not be used by any thread while or
/// after it is freed, and once freed its address may be reused by a later `capink_engine_new`.
///
/// # Safety
/// `handle` must be null or a pointer created by `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_free(handle: *mut CapInkHandle) {
    let _ = ffi_catch("capink_engine_free", || {
        if handle.is_null() {
            return;
        }
        let was_live = {
            let mut live = LIVE_HANDLES.lock();
            match live.iter().position(|addr| *addr == handle as usize) {
                Some(i) => {
                    live.swap_remove(i);
                    true
                }
                None => false,
            }
        };
        if was_live {
            // SAFETY: Pointer was allocated via `Box::into_raw` in `capink_engine_new` and was
            // still registered, so it has not been freed before.
            drop(unsafe { Box::from_raw(handle) });
        }
    });
}

/// Feeds a normalized `[0.0..1.0]` pointer event.
/// `source`: `0=Pen`, `1=Touch`, `2=Mouse`; `phase`: `0=Down`, `1=Move`, `2=Up`;
/// `is_eraser_tip`: `0=Primary`, non-zero=`EraserTip`.
/// Returns `1` if applied, `0` if ignored (palm rejection / click-through),
/// `-1` on invalid/null handle or panic, and `-2` on invalid arguments (`source > 2`,
/// `phase > 2`, or non-finite coordinates/pressure/tilt).
///
/// # Safety
/// `handle` must be a valid non-null pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_pointer_event(
    handle: *mut CapInkHandle,
    source: i32,
    is_eraser_tip: u8,
    phase: i32,
    nx: f32,
    ny: f32,
    pressure: f32,
    tilt_x: f32,
    tilt_y: f32,
    timestamp_us: u64,
) -> i32 {
    ffi_catch("capink_engine_pointer_event", || {
        if handle.is_null() {
            return -1;
        }
        let src = match source {
            0 => PointerSource::Pen,
            1 => PointerSource::Touch,
            2 => PointerSource::Mouse,
            _ => return -2,
        };
        let ph = match phase {
            0 => PointerPhase::Down,
            1 => PointerPhase::Move,
            2 => PointerPhase::Up,
            _ => return -2,
        };
        if !nx.is_finite()
            || !ny.is_finite()
            || !pressure.is_finite()
            || !tilt_x.is_finite()
            || !tilt_y.is_finite()
        {
            return -2;
        }
        let btn = if is_eraser_tip != 0 {
            PenButton::EraserTip
        } else {
            PenButton::Primary
        };

        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut engine = unsafe { &(*handle).engine }.lock();
        let sample = PointSample::new(nx, ny, pressure, timestamp_us).with_tilt(tilt_x, tilt_y);
        match engine.handle_pointer(src, btn, ph, sample) {
            PointerResolution::Applied => 1,
            PointerResolution::IgnoredPalm | PointerResolution::IgnoredClickThrough => 0,
        }
    })
    .unwrap_or(-1)
}

/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_clear(handle: *mut CapInkHandle) {
    let _ = ffi_catch("capink_engine_clear", || {
        if !handle.is_null() {
            // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
            unsafe { &(*handle).engine }.lock().clear();
        }
    });
}

/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_undo(handle: *mut CapInkHandle) -> bool {
    ffi_catch("capink_engine_undo", || {
        if handle.is_null() {
            return false;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }.lock().undo()
    })
    .unwrap_or(false)
}

/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_redo(handle: *mut CapInkHandle) -> bool {
    ffi_catch("capink_engine_redo", || {
        if handle.is_null() {
            return false;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }.lock().redo()
    })
    .unwrap_or(false)
}

/// Sets the active tool (`0=Pen`, `1=Highlighter`, `2=EraserStroke`, `3=EraserArea`,
/// `4=Arrow`, `5=Rect`, `6=Ellipse`, `7=Line`, `8=TextBlock`, `9=StepBadge`,
/// `10=Laser`, `11=Spotlight`, `12=Redact`). Returns `0` on success, `-1` on null/panic, `-2` on invalid `tool_id`.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_set_tool(handle: *mut CapInkHandle, tool_id: i32) -> i32 {
    ffi_catch("capink_engine_set_tool", || {
        if handle.is_null() {
            return -1;
        }
        let Some(tool) = tool_from_abi_id(i64::from(tool_id)) else {
            return -2;
        };
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut eng = unsafe { &(*handle).engine }.lock();
        eng.set_active_tool(tool);
        0
    })
    .unwrap_or(-1)
}

/// Sets the active RGBA color. Returns `0` on success, `-1` on null/panic.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_set_color(
    handle: *mut CapInkHandle,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
) -> i32 {
    ffi_catch("capink_engine_set_color", || {
        if handle.is_null() {
            return -1;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }.lock().active_color = ColorRgba::new(r, g, b, a);
        0
    })
    .unwrap_or(-1)
}

/// Sets base pen width (`0.5..=64.0` DIP) and highlighter width (`2.0..=128.0` DIP).
/// Returns `0` on success, `-1` on null/panic, `-2` on non-finite or out-of-range widths.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_set_pen_width(
    handle: *mut CapInkHandle,
    base_dip: f32,
    highlighter_dip: f32,
) -> i32 {
    ffi_catch("capink_engine_set_pen_width", || {
        if handle.is_null() {
            return -1;
        }
        if !base_dip.is_finite()
            || !highlighter_dip.is_finite()
            || !(0.5..=64.0).contains(&base_dip)
            || !(2.0..=128.0).contains(&highlighter_dip)
        {
            return -2;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut engine = unsafe { &(*handle).engine }.lock();
        engine.config.base_pen_width_dip = base_dip;
        engine.config.highlighter_width_dip = highlighter_dip;
        engine.set_tool_width_dip(ToolKind::Pen, base_dip);
        engine.set_tool_width_dip(ToolKind::Highlighter, highlighter_dip);
        0
    })
    .unwrap_or(-1)
}

/// Adjusts width (or Spotlight radius) for the currently active tool by `delta_steps` (`-64.0..=64.0`).
/// Returns `0` on success, `-1` on null/panic, `-2` on non-finite or out-of-range `delta_steps`.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_adjust_width(
    handle: *mut CapInkHandle,
    delta_steps: f32,
) -> i32 {
    ffi_catch("capink_engine_adjust_width", || {
        if handle.is_null() {
            return -1;
        }
        if !delta_steps.is_finite() || !(-64.0..=64.0).contains(&delta_steps) {
            return -2;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut engine = unsafe { &(*handle).engine }.lock();
        capink_core::adjust_active_tool_width(&mut engine, delta_steps);
        0
    })
    .unwrap_or(-1)
}

/// Sets width override (0.5..=128.0 DIP) for `tool_id` (`0..=12`, matching `capink_engine_set_tool`).
/// Returns `0` on success, `-1` on null/panic, `-2` on invalid `tool_id` or width.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_set_tool_width(
    handle: *mut CapInkHandle,
    tool_id: u32,
    width_dip: f32,
) -> i32 {
    ffi_catch("capink_engine_set_tool_width", || {
        if handle.is_null() {
            return -1;
        }
        if !width_dip.is_finite() || !(0.5..=128.0).contains(&width_dip) {
            return -2;
        }
        let Some(tool) = tool_from_abi_id(i64::from(tool_id)) else {
            return -2;
        };
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut engine = unsafe { &(*handle).engine }.lock();
        if engine.apply_explicit_tool_width_dip(tool, width_dip) {
            0
        } else {
            -2
        }
    })
    .unwrap_or(-1)
}

/// Sets stroke dash style (`0=Solid`, `1=Dashed`, `2=Dotted`) and whether closed shapes are filled
/// (`0=unfilled`, non-zero=`filled`).
/// Returns `0` on success, `-1` on null/panic, `-2` on invalid `style`.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_set_stroke_style(
    handle: *mut CapInkHandle,
    style: i32,
    shape_filled: u8,
) -> i32 {
    ffi_catch("capink_engine_set_stroke_style", || {
        if handle.is_null() {
            return -1;
        }
        let kind = match style {
            0 => StrokeStyleKind::Solid,
            1 => StrokeStyleKind::Dashed,
            2 => StrokeStyleKind::Dotted,
            _ => return -2,
        };
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut engine = unsafe { &(*handle).engine }.lock();
        engine.stroke_style = kind;
        engine.shape_filled = shape_filled != 0;
        0
    })
    .unwrap_or(-1)
}

/// Toggles whether closed shapes (Rect/Ellipse) are filled.
/// Returns `1` if filled after toggle, `0` if unfilled, `-1` on null/panic.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_toggle_shape_filled(handle: *mut CapInkHandle) -> i32 {
    ffi_catch("capink_engine_toggle_shape_filled", || {
        if handle.is_null() {
            return -1;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut engine = unsafe { &(*handle).engine }.lock();
        engine.shape_filled = !engine.shape_filled;
        i32::from(engine.shape_filled)
    })
    .unwrap_or(-1)
}

/// Cycles stroke dash style (`0=Solid` -> `1=Dashed` -> `2=Dotted` -> `0=Solid`).
/// Returns the new style discriminant (`0`, `1`, or `2`), or `-1` on null/panic.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_cycle_stroke_style(handle: *mut CapInkHandle) -> i32 {
    ffi_catch("capink_engine_cycle_stroke_style", || {
        if handle.is_null() {
            return -1;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut engine = unsafe { &(*handle).engine }.lock();
        let (next, code) = match engine.stroke_style {
            StrokeStyleKind::Solid => (StrokeStyleKind::Dashed, 1),
            StrokeStyleKind::Dashed => (StrokeStyleKind::Dotted, 2),
            StrokeStyleKind::Dotted => (StrokeStyleKind::Solid, 0),
        };
        engine.stroke_style = next;
        code
    })
    .unwrap_or(-1)
}

/// Toggles the presenter break timer visibility/running state.
/// Returns `1` if visible & running, `0` if hidden, `-1` on null/panic.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_toggle_timer(handle: *mut CapInkHandle) -> i32 {
    ffi_catch("capink_engine_toggle_timer", || {
        if handle.is_null() {
            return -1;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut engine = unsafe { &(*handle).engine }.lock();
        engine.toggle_timer_now();
        i32::from(engine.timer.visible)
    })
    .unwrap_or(-1)
}

/// Adjusts the presenter break timer by `delta_secs` seconds (clamped to `10..=5999`).
/// Returns the updated duration in seconds, or `-1` on null/panic.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_adjust_timer_secs(
    handle: *mut CapInkHandle,
    delta_secs: i32,
) -> i32 {
    ffi_catch("capink_engine_adjust_timer_secs", || {
        if handle.is_null() {
            return -1;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut engine = unsafe { &(*handle).engine }.lock();
        engine.timer_adjust_secs(delta_secs);
        engine.timer.duration_secs as i32
    })
    .unwrap_or(-1)
}

/// Resets and starts the presenter break timer from its configured duration.
/// Returns duration in seconds, or `-1` on null/panic.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_reset_timer(handle: *mut CapInkHandle) -> i32 {
    ffi_catch("capink_engine_reset_timer", || {
        if handle.is_null() {
            return -1;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut engine = unsafe { &(*handle).engine }.lock();
        engine.timer_reset();
        engine.timer.duration_secs as i32
    })
    .unwrap_or(-1)
}

/// Toggles the magnifier loupe lens.
/// Returns `1` if enabled, `0` if disabled, `-1` on null/panic.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_toggle_loupe(handle: *mut CapInkHandle) -> i32 {
    ffi_catch("capink_engine_toggle_loupe", || {
        if handle.is_null() {
            return -1;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut engine = unsafe { &(*handle).engine }.lock();
        engine.toggle_loupe();
        i32::from(engine.loupe_enabled())
    })
    .unwrap_or(-1)
}

/// Toggles dynamic Rainbow Ink stroke cycling.
/// Returns `1` if enabled, `0` if disabled, `-1` on null/panic.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_toggle_rainbow_ink(handle: *mut CapInkHandle) -> i32 {
    ffi_catch("capink_engine_toggle_rainbow_ink", || {
        if handle.is_null() {
            return -1;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut engine = unsafe { &(*handle).engine }.lock();
        engine.toggle_rainbow_ink();
        i32::from(engine.rainbow_ink)
    })
    .unwrap_or(-1)
}

/// Sets board mode (`0=Transparent`, `1=Whiteboard`, `2=Blackboard`, `3=FrozenScreen`,
/// `4=CustomColor`).
/// Returns `0` on success, `-1` on null/panic, `-2` on invalid `mode`.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_set_board_mode(handle: *mut CapInkHandle, mode: i32) -> i32 {
    ffi_catch("capink_engine_set_board_mode", || {
        if handle.is_null() {
            return -1;
        }
        let board_mode = match mode {
            0 => BoardMode::Transparent,
            1 => BoardMode::Whiteboard,
            2 => BoardMode::Blackboard,
            3 => BoardMode::FrozenScreen,
            4 => BoardMode::CustomColor,
            _ => return -2,
        };
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }
            .lock()
            .set_board_mode(board_mode);
        0
    })
    .unwrap_or(-1)
}

/// Sets background grid style (`0=Blank`, `1=Dots`, `2=Ruled`, `3=Grid`).
/// Returns `0` on success, `-1` on null/panic, `-2` on invalid `grid`.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_set_grid_style(handle: *mut CapInkHandle, grid: i32) -> i32 {
    ffi_catch("capink_engine_set_grid_style", || {
        if handle.is_null() {
            return -1;
        }
        let grid_style = match grid {
            0 => GridStyle::Blank,
            1 => GridStyle::Dots,
            2 => GridStyle::Ruled,
            3 => GridStyle::Grid,
            _ => return -2,
        };
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }
            .lock()
            .set_grid_style(grid_style);
        0
    })
    .unwrap_or(-1)
}

/// Adds a new page and switches to it, returning its index (or `SIZE_MAX` on null/error).
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_add_page(handle: *mut CapInkHandle) -> usize {
    ffi_catch("capink_engine_add_page", || {
        if handle.is_null() {
            return usize::MAX;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }
            .lock()
            .try_add_page()
            .unwrap_or(usize::MAX)
    })
    .unwrap_or(usize::MAX)
}

/// Switches to page `index`. Returns `false` if `handle` is null or `index` is out of bounds.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_switch_page(
    handle: *mut CapInkHandle,
    index: usize,
) -> bool {
    ffi_catch("capink_engine_switch_page", || {
        if handle.is_null() {
            return false;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }.lock().switch_page(index)
    })
    .unwrap_or(false)
}

/// Advances to the next page if one exists.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_next_page(handle: *mut CapInkHandle) -> bool {
    ffi_catch("capink_engine_next_page", || {
        if handle.is_null() {
            return false;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }.lock().next_page()
    })
    .unwrap_or(false)
}

/// Moves to the previous page if not already on page 0.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_prev_page(handle: *mut CapInkHandle) -> bool {
    ffi_catch("capink_engine_prev_page", || {
        if handle.is_null() {
            return false;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }.lock().prev_page()
    })
    .unwrap_or(false)
}

/// Returns the number of pages in the deck (or `0` on null/panic).
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_page_count(handle: *const CapInkHandle) -> usize {
    ffi_catch("capink_engine_page_count", || {
        if handle.is_null() {
            return 0;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }.lock().page_count()
    })
    .unwrap_or(0)
}

/// Returns the active page index (or `SIZE_MAX` on null/panic).
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_active_page_index(handle: *const CapInkHandle) -> usize {
    ffi_catch("capink_engine_active_page_index", || {
        if handle.is_null() {
            return usize::MAX;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }.lock().active_page_index()
    })
    .unwrap_or(usize::MAX)
}

/// Exports the board document as a newly allocated C string (free via `capink_string_free`).
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_export_json(handle: *const CapInkHandle) -> *mut c_char {
    ffi_catch("capink_engine_export_json", || {
        if handle.is_null() {
            return std::ptr::null_mut();
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let Ok(json) = unsafe { &(*handle).engine }.lock().save_json() else {
            return std::ptr::null_mut();
        };
        match CString::new(json) {
            Ok(cstring) => {
                let raw = cstring.into_raw();
                LIVE_STRINGS.lock().push(raw as usize);
                raw
            }
            Err(_) => std::ptr::null_mut(),
        }
    })
    .unwrap_or(std::ptr::null_mut())
}

/// Loads a serialized `BoardDocument` JSON string into the active page.
/// Returns `0` on success, `-1` on null/panic, `-2` on invalid UTF-8, oversized input, or JSON error.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`, and `json_utf8` must be
/// null or a NUL-terminated UTF-8 C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_load_json(
    handle: *mut CapInkHandle,
    json_utf8: *const c_char,
) -> i32 {
    ffi_catch("capink_engine_load_json", || {
        if handle.is_null() || json_utf8.is_null() {
            return -1;
        }
        // SAFETY: Caller guarantees `json_utf8` is a NUL-terminated string.
        let Some(json) = (unsafe { read_bounded_cstr(json_utf8, MAX_LOAD_JSON_BYTES) }) else {
            return -2;
        };
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        match unsafe { &(*handle).engine }.lock().load_json(json) {
            Ok(()) => 0,
            Err(_) => -2,
        }
    })
    .unwrap_or(-1)
}

/// Exports the entire multi-page `BoardDeck` as PDF 1.4 bytes using the engine's monitor dimensions.
/// Writes the byte length to `*out_len` and returns a heap buffer freed with `capink_bytes_free`.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`; `out_len` must be null or
/// a valid writable `usize` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_export_pdf(
    handle: *const CapInkHandle,
    out_len: *mut usize,
) -> *mut u8 {
    if out_len.is_null() {
        return std::ptr::null_mut();
    }
    // Zero `*out_len` before entering `ffi_catch` so a panic never leaves stale/uninitialized length.
    // SAFETY: `out_len` is verified non-null and caller guarantees it is writable.
    unsafe { *out_len = 0 };
    ffi_catch("capink_engine_export_pdf", || {
        if handle.is_null() {
            return std::ptr::null_mut();
        }
        let (pages, w, h) = {
            // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
            let engine = unsafe { &(*handle).engine }.lock();
            (
                engine.export_deck_pages(),
                engine.doc.monitor.width as f32,
                engine.doc.monitor.height as f32,
            )
        };
        let pdf = export_deck_to_pdf(&pages, w, h);
        let boxed: Box<[u8]> = pdf.into_boxed_slice();
        let len = boxed.len();
        let raw_slice = Box::into_raw(boxed);
        LIVE_BYTES
            .lock()
            .push((raw_slice.cast::<u8>() as usize, len));
        // SAFETY: `out_len` is verified non-null and caller guarantees it is writable.
        unsafe { *out_len = len };
        raw_slice.cast::<u8>()
    })
    .unwrap_or(std::ptr::null_mut())
}

/// Frees a byte buffer previously returned by `capink_engine_export_pdf`. The allocation length is
/// tracked internally, so `_len` is accepted for source compatibility but never trusted; a pointer
/// that is unknown or already freed is ignored.
///
/// # Safety
/// `ptr` must be null or a pointer returned by `capink_engine_export_pdf`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_bytes_free(ptr: *mut u8, _len: usize) {
    let _ = ffi_catch("capink_bytes_free", || {
        if ptr.is_null() {
            return;
        }
        let tracked_len = {
            let mut live = LIVE_BYTES.lock();
            live.iter()
                .position(|(addr, _)| *addr == ptr as usize)
                .map(|i| live.swap_remove(i).1)
        };
        if let Some(len) = tracked_len {
            let raw_slice = std::ptr::slice_from_raw_parts_mut(ptr, len);
            // SAFETY: Pointer and tracked length came from `Box::into_raw` on `Box<[u8]>` in
            // `capink_engine_export_pdf` and the entry was still registered (not yet freed).
            drop(unsafe { Box::from_raw(raw_slice) });
        }
    });
}

/// Frees a C string previously returned by `capink_engine_export_json`. Only registered
/// addresses are reclaimed; a pointer that is unknown or already freed is ignored.
///
/// # Safety
/// `ptr` must be null or created by `capink_engine_export_json`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_string_free(ptr: *mut c_char) {
    let _ = ffi_catch("capink_string_free", || {
        if ptr.is_null() {
            return;
        }
        let was_live = {
            let mut live = LIVE_STRINGS.lock();
            match live.iter().position(|addr| *addr == ptr as usize) {
                Some(i) => {
                    live.swap_remove(i);
                    true
                }
                None => false,
            }
        };
        if was_live {
            // SAFETY: Pointer came from `CString::into_raw` in
            // `capink_engine_export_json` and was still registered, so it has not been freed before.
            drop(unsafe { CString::from_raw(ptr) });
        }
    });
}

/// Enables (`!= 0`) or disables (`0`) click-through passthrough mode.
/// Returns `0` on success, `-1` on null/panic.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_set_click_through(
    handle: *mut CapInkHandle,
    enabled: u8,
) -> i32 {
    ffi_catch("capink_engine_set_click_through", || {
        if handle.is_null() {
            return -1;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }
            .lock()
            .set_click_through(enabled != 0);
        0
    })
    .unwrap_or(-1)
}

/// Enables (`!= 0`) or disables (`0`) fading ink mode.
/// Returns `0` on success, `-1` on null/panic.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_set_fading_ink(
    handle: *mut CapInkHandle,
    enabled: u8,
) -> i32 {
    ffi_catch("capink_engine_set_fading_ink", || {
        if handle.is_null() {
            return -1;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }.lock().fading_ink_enabled = enabled != 0;
        0
    })
    .unwrap_or(-1)
}

/// Advances fading ink / laser animations. Returns `true` only if visual pixels changed.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_tick(handle: *mut CapInkHandle, now_us: u64) -> bool {
    ffi_catch("capink_engine_tick", || {
        if handle.is_null() {
            return false;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }.lock().tick(now_us)
    })
    .unwrap_or(false)
}

/// Updates stylus hover/proximity state (`0=out`, non-zero=`in`) for strict palm rejection.
/// Returns `0` on success, `-1` on null/panic.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_set_pen_proximity(
    handle: *mut CapInkHandle,
    in_proximity: u8,
    timestamp_us: u64,
) -> i32 {
    ffi_catch("capink_engine_set_pen_proximity", || {
        if handle.is_null() {
            return -1;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }
            .lock()
            .set_pen_proximity(in_proximity != 0, timestamp_us);
        0
    })
    .unwrap_or(-1)
}

/// Resizes the engine surface dimensions (`1..=16384` DIP) and DPI scale (`0.25..=8.0`).
/// Returns `0` on success, `-1` on null/panic, `-2` on invalid dimensions or DPI scale.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_resize(
    handle: *mut CapInkHandle,
    width_dip: u32,
    height_dip: u32,
    dpi_scale: f32,
) -> i32 {
    ffi_catch("capink_engine_resize", || {
        if handle.is_null() {
            return -1;
        }
        if !is_valid_monitor_params(width_dip, height_dip, dpi_scale) {
            return -2;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let mut engine = unsafe { &(*handle).engine }.lock();
        let mon_id = engine.doc.monitor.id;
        let (x, y) = (engine.doc.monitor.x, engine.doc.monitor.y);
        let Ok(mon) = MonitorRect::new(mon_id, x, y, width_dip, height_dip, dpi_scale) else {
            return -2;
        };
        engine.set_monitor(mon);
        0
    })
    .unwrap_or(-1)
}

/// Sets zoom scale (`> 0.0`, clamped to `1.0..=8.0`) and normalized zoom center `(cx, cy)`.
/// Returns `0` on success, `-1` on null/panic, `-2` on non-finite floats or `scale <= 0.0`.
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_set_zoom(
    handle: *mut CapInkHandle,
    scale: f32,
    cx: f32,
    cy: f32,
) -> i32 {
    ffi_catch("capink_engine_set_zoom", || {
        if handle.is_null() {
            return -1;
        }
        if !scale.is_finite() || !cx.is_finite() || !cy.is_finite() || scale <= 0.0 {
            return -2;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }
            .lock()
            .set_zoom(scale, (cx, cy));
        0
    })
    .unwrap_or(-1)
}

/// Verifies an offline `CAPINK1.*` token against a 32-byte Ed25519 public key.
/// Bounded to `<= 16_384` bytes when scanning `token_utf8`.
///
/// # Safety
/// `token_utf8` must be a valid NUL-terminated UTF-8 string (or at least `16_385` readable bytes)
/// and `pubkey_32` must point to 32 readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_verify_license(
    token_utf8: *const c_char,
    pubkey_32: *const u8,
    now_unix: u64,
) -> bool {
    ffi_catch("capink_verify_license", || {
        if token_utf8.is_null() || pubkey_32.is_null() {
            return false;
        }
        // SAFETY: Caller guarantees `token_utf8` is readable up to NUL or `MAX_LICENSE_TOKEN_BYTES + 1`.
        let Some(token) = (unsafe { read_bounded_cstr(token_utf8, MAX_LICENSE_TOKEN_BYTES) })
        else {
            return false;
        };

        // SAFETY: Caller guarantees 32 readable bytes at `pubkey_32`.
        let key_bytes = unsafe { std::slice::from_raw_parts(pubkey_32, 32) };
        let Ok(arr): Result<[u8; 32], _> = key_bytes.try_into() else {
            return false;
        };
        verify_token(token, &arr, now_unix).is_ok()
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use capink_license::{
        LicenseChannel, LicensePayload, LicenseTier, public_key_from_seed, sign_token,
    };
    use std::ffi::CStr;

    #[test]
    fn tool_table_matches_header() {
        let header = include_str!("../include/capink.h");
        let mut seen = 0;
        for (id, tool) in TOOL_ABI_TABLE {
            let name = format!("{tool:?}");
            let line = header
                .lines()
                .find(|l| {
                    l.trim_start().starts_with("CAPINK_TOOL_") && l.contains(&format!("= {id},"))
                })
                .unwrap_or_else(|| panic!("no CAPINK_TOOL_* constant with value {id} in capink.h"));
            let c_name = line
                .split_whitespace()
                .next()
                .unwrap()
                .trim_start_matches("CAPINK_TOOL_");
            assert_eq!(
                c_name.replace('_', "").to_lowercase(),
                name.to_lowercase(),
                "id {id}"
            );
            seen += 1;
        }
        let declared = header
            .lines()
            .filter(|l| l.trim_start().starts_with("CAPINK_TOOL_"))
            .count();
        assert_eq!(
            declared, seen,
            "capink.h declares tools missing from TOOL_ABI_TABLE"
        );
        // ABI order differs from core declaration order for Line/Arrow; the table must not be an ordinal cast.
        assert_eq!(tool_from_abi_id(4), Some(ToolKind::Arrow));
        assert_eq!(tool_from_abi_id(7), Some(ToolKind::Line));
        assert_eq!(tool_from_abi_id(13), None);
        assert_eq!(tool_from_abi_id(-1), None);
    }

    #[test]
    fn header_declares_enum_params_as_int32() {
        let header = include_str!("../include/capink.h");
        for decl in [
            "int32_t source,",
            "int32_t phase,",
            "capink_engine_set_tool(CapInkHandle *handle, int32_t tool_id)",
            "int32_t style,",
            "capink_engine_set_board_mode(CapInkHandle *handle, int32_t mode)",
            "capink_engine_set_grid_style(CapInkHandle *handle, int32_t grid)",
        ] {
            assert!(header.contains(decl), "capink.h is missing `{decl}`");
        }
        for stale in [
            "uint8_t source",
            "uint8_t phase",
            "uint8_t tool_id",
            "uint8_t style",
            "uint8_t mode",
            "uint8_t grid",
        ] {
            assert!(!header.contains(stale), "capink.h still declares `{stale}`");
        }
    }

    #[test]
    fn enum_arguments_wider_than_u8_are_rejected_not_truncated() {
        // SAFETY: handle is created and freed within the test.
        unsafe {
            let h = capink_engine_new(800, 600, 1.0);
            assert!(!h.is_null());
            // 256 would truncate to 0 (a valid value) through a uint8_t parameter.
            assert_eq!(capink_engine_set_tool(h, 256), -2);
            assert_eq!(capink_engine_set_tool(h, -1), -2);
            assert_eq!(capink_engine_set_board_mode(h, 256), -2);
            assert_eq!(capink_engine_set_grid_style(h, 257), -2);
            assert_eq!(capink_engine_set_stroke_style(h, 256, 0), -2);
            assert_eq!(
                capink_engine_pointer_event(h, 256, 0, 0, 0.5, 0.5, 1.0, 0.0, 0.0, 1),
                -2
            );
            assert_eq!(
                capink_engine_pointer_event(h, 0, 0, 258, 0.5, 0.5, 1.0, 0.0, 0.0, 1),
                -2
            );
            capink_engine_free(h);
        }
    }

    #[test]
    fn double_free_and_foreign_pointers_are_ignored() {
        // SAFETY: only pointers returned by the library, plus one never-dereferenced fake address.
        unsafe {
            let h = capink_engine_new(800, 600, 1.0);
            assert!(!h.is_null());
            capink_engine_free(h);
            capink_engine_free(h);
            capink_engine_free(0x10 as *mut CapInkHandle);
            assert!(!LIVE_HANDLES.lock().contains(&(h as usize)));
        }
    }

    #[test]
    fn bytes_free_ignores_wrong_len_and_double_free() {
        // SAFETY: handle and buffer come from the library; the wrong length is never trusted.
        unsafe {
            let h = capink_engine_new(800, 600, 1.0);
            let mut len = 0usize;
            let p = capink_engine_export_pdf(h, &mut len);
            assert!(!p.is_null() && len > 0);
            assert!(LIVE_BYTES.lock().contains(&(p as usize, len)));
            capink_bytes_free(p, len + 4096);
            assert!(!LIVE_BYTES.lock().iter().any(|(a, _)| *a == p as usize));
            capink_bytes_free(p, len);
            capink_bytes_free(0x10 as *mut u8, 5);
            capink_engine_free(h);
        }
    }

    #[test]
    fn string_free_ignores_double_free_and_foreign_pointer() {
        // SAFETY: handle and string come from the library; the fake address is never dereferenced.
        unsafe {
            let h = capink_engine_new(800, 600, 1.0);
            assert!(!h.is_null());
            let s = capink_engine_export_json(h);
            assert!(!s.is_null());
            assert!(LIVE_STRINGS.lock().contains(&(s as usize)));
            capink_string_free(s);
            assert!(!LIVE_STRINGS.lock().contains(&(s as usize)));
            // Second free of the same pointer must be ignored, not UB.
            capink_string_free(s);
            capink_string_free(0x10 as *mut c_char);
            capink_string_free(std::ptr::null_mut());
            capink_engine_free(h);
        }
    }

    #[test]
    fn version_is_expected_semver() {
        // SAFETY: `capink_version` returns a static NUL-terminated C string.
        let ver = unsafe {
            let ptr = capink_version();
            assert!(!ptr.is_null());
            CStr::from_ptr(ptr).to_str().unwrap()
        };
        assert_eq!(ver, env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn engine_new_validates_dimensions_and_dpi_scale() {
        // SAFETY: Validating null returns for out-of-range inputs; no live handle is leaked.
        unsafe {
            assert!(capink_engine_new(0, 1080, 1.0).is_null());
            assert!(capink_engine_new(1920, 0, 1.0).is_null());
            assert!(capink_engine_new(16_385, 1080, 1.0).is_null());
            assert!(capink_engine_new(1920, 16_385, 1.0).is_null());
            assert!(capink_engine_new(u32::MAX, u32::MAX, 1.0).is_null());
            assert!(capink_engine_new(1920, 1080, f32::NAN).is_null());
            assert!(capink_engine_new(1920, 1080, f32::INFINITY).is_null());
            assert!(capink_engine_new(1920, 1080, f32::NEG_INFINITY).is_null());
            assert!(capink_engine_new(1920, 1080, 0.24).is_null());
            assert!(capink_engine_new(1920, 1080, 8.01).is_null());

            let min_ok = capink_engine_new(1, 1, 0.25);
            assert!(!min_ok.is_null());
            capink_engine_free(min_ok);

            let max_ok = capink_engine_new(16_384, 16_384, 8.0);
            assert!(!max_ok.is_null());
            capink_engine_free(max_ok);
        }
    }

    #[test]
    fn null_pointers_are_handled_safely_without_ub() {
        // SAFETY: Passing null pointers to every C-ABI entrypoint must return safe sentinels.
        unsafe {
            capink_engine_free(std::ptr::null_mut());
            capink_string_free(std::ptr::null_mut());
            capink_engine_clear(std::ptr::null_mut());
            assert!(!capink_engine_undo(std::ptr::null_mut()));
            assert!(capink_engine_export_json(std::ptr::null()).is_null());
            assert_eq!(
                capink_engine_pointer_event(
                    std::ptr::null_mut(),
                    0,
                    0,
                    0,
                    0.5,
                    0.5,
                    0.5,
                    0.0,
                    0.0,
                    100
                ),
                -1
            );

            let pk = [1u8; 32];
            let tok = c"CAPINK1.a.b";
            assert!(!capink_verify_license(std::ptr::null(), pk.as_ptr(), 100));
            assert!(!capink_verify_license(tok.as_ptr(), std::ptr::null(), 100));
            assert!(!capink_verify_license(
                std::ptr::null(),
                std::ptr::null(),
                100
            ));
        }
    }

    #[test]
    fn pointer_event_rejects_invalid_enum_and_non_finite_floats() {
        // SAFETY: Exercising valid handle with invalid arguments.
        unsafe {
            let h = capink_engine_new(1920, 1080, 1.0);
            assert!(!h.is_null());

            // Unknown source (> 2) -> -2
            assert_eq!(
                capink_engine_pointer_event(h, 3, 0, 0, 0.5, 0.5, 0.5, 0.0, 0.0, 100),
                -2
            );
            assert_eq!(
                capink_engine_pointer_event(h, 255, 0, 0, 0.5, 0.5, 0.5, 0.0, 0.0, 100),
                -2
            );

            // Unknown phase (> 2) -> -2
            assert_eq!(
                capink_engine_pointer_event(h, 0, 0, 3, 0.5, 0.5, 0.5, 0.0, 0.0, 100),
                -2
            );
            assert_eq!(
                capink_engine_pointer_event(h, 2, 0, 255, 0.5, 0.5, 0.5, 0.0, 0.0, 100),
                -2
            );

            // Non-finite floats in any float parameter -> -2
            let bad_cases = [
                (f32::NAN, 0.5, 0.5, 0.0, 0.0),
                (0.5, f32::INFINITY, 0.5, 0.0, 0.0),
                (0.5, 0.5, f32::NEG_INFINITY, 0.0, 0.0),
                (0.5, 0.5, 0.5, f32::NAN, 0.0),
                (0.5, 0.5, 0.5, 0.0, f32::INFINITY),
            ];
            for (nx, ny, p, tx, ty) in bad_cases {
                assert_eq!(
                    capink_engine_pointer_event(h, 0, 0, 0, nx, ny, p, tx, ty, 100),
                    -2
                );
            }

            capink_engine_free(h);
        }
    }

    #[test]
    fn c_abi_roundtrip_draws_erases_clears_and_undoes() {
        // SAFETY: Exercising our own C-ABI lifecycle in a single-threaded test.
        unsafe {
            let h = capink_engine_new(1920, 1080, 1.5);
            assert!(!h.is_null());

            // Touch blocked by strict palm rejection -> 0
            assert_eq!(
                capink_engine_pointer_event(h, 1, 0, 0, 0.2, 0.2, 0.5, 0.0, 0.0, 100),
                0
            );
            // Pen accepted -> 1
            assert_eq!(
                capink_engine_pointer_event(h, 0, 0, 0, 0.2, 0.2, 0.7, 0.0, 0.0, 200),
                1
            );
            assert_eq!(
                capink_engine_pointer_event(h, 0, 0, 2, 0.3, 0.3, 0.7, 0.0, 0.0, 1000),
                1
            );

            let json_ptr = capink_engine_export_json(h);
            assert!(!json_ptr.is_null());
            let json = CStr::from_ptr(json_ptr).to_str().unwrap().to_owned();
            assert!(json.contains("\"strokes\""));
            let mut verifier = CapInkEngine::new(
                MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.5).unwrap(),
                EngineConfig::default(),
            );
            verifier.load_json(&json).unwrap();
            assert_eq!(verifier.doc.strokes.len(), 1);
            capink_string_free(json_ptr);

            // Clear removes the stroke, undo restores it
            capink_engine_clear(h);
            let cleared_ptr = capink_engine_export_json(h);
            let cleared_json = CStr::from_ptr(cleared_ptr).to_str().unwrap().to_owned();
            capink_string_free(cleared_ptr);
            verifier.load_json(&cleared_json).unwrap();
            assert_eq!(verifier.doc.strokes.len(), 0);

            assert!(capink_engine_undo(h));
            let restored_ptr = capink_engine_export_json(h);
            let restored_json = CStr::from_ptr(restored_ptr).to_str().unwrap().to_owned();
            capink_string_free(restored_ptr);
            verifier.load_json(&restored_json).unwrap();
            assert_eq!(verifier.doc.strokes.len(), 1);

            // Eraser tip (is_eraser_tip = 1) at the stroke start erases the stroke
            assert_eq!(
                capink_engine_pointer_event(h, 0, 1, 0, 0.2, 0.2, 0.6, 0.0, 0.0, 2000),
                1
            );
            let erased_ptr = capink_engine_export_json(h);
            let erased_json = CStr::from_ptr(erased_ptr).to_str().unwrap().to_owned();
            capink_string_free(erased_ptr);
            verifier.load_json(&erased_json).unwrap();
            assert_eq!(verifier.doc.strokes.len(), 0);

            assert!(capink_engine_undo(h));
            assert!(capink_engine_undo(h));
            assert!(!capink_engine_undo(h));

            capink_engine_free(h);
        }
    }

    #[test]
    fn concurrent_handle_access_from_multiple_threads_is_safe() {
        let h_usize = {
            // SAFETY: Allocated handle is shared across worker threads and freed after join.
            unsafe { capink_engine_new(1280, 720, 1.0) as usize }
        };
        assert_ne!(h_usize, 0);

        let handles: Vec<_> = (0..4)
            .map(|tid| {
                std::thread::spawn(move || {
                    let h = h_usize as *mut CapInkHandle;
                    for step in 0..20u64 {
                        // SAFETY: `CapInkHandle` protects `CapInkEngine` with a `Mutex`.
                        unsafe {
                            let res = capink_engine_pointer_event(
                                h,
                                2,
                                0,
                                if step == 0 {
                                    0
                                } else if step == 19 {
                                    2
                                } else {
                                    1
                                },
                                0.1 + (tid as f32) * 0.2,
                                0.1 + (step as f32) * 0.02,
                                0.5,
                                0.0,
                                0.0,
                                tid * 10_000 + step * 100,
                            );
                            assert_eq!(res, 1);
                            let json = capink_engine_export_json(h);
                            assert!(!json.is_null());
                            capink_string_free(json);
                        }
                    }
                })
            })
            .collect();

        for th in handles {
            th.join().unwrap();
        }
        // SAFETY: All worker threads joined; reading final JSON and freeing handle once.
        unsafe {
            let h = h_usize as *mut CapInkHandle;
            let final_ptr = capink_engine_export_json(h);
            assert!(!final_ptr.is_null());
            let final_json = CStr::from_ptr(final_ptr).to_str().unwrap().to_owned();
            capink_string_free(final_ptr);

            let mut verifier = CapInkEngine::new(
                MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap(),
                EngineConfig::default(),
            );
            verifier.load_json(&final_json).unwrap();
            assert!(!verifier.doc.strokes.is_empty());

            capink_engine_free(h);
        }
    }

    #[test]
    fn pointer_event_mouse_move_tilt_clickthrough_and_precedence() {
        // SAFETY: Testing C-ABI handle lifecycle, precedence, tilt, click-through, and eraser.
        unsafe {
            // dpi_scale <= 0 rejected
            assert!(capink_engine_new(1920, 1080, 0.0).is_null());
            assert!(capink_engine_new(1920, 1080, -1.0).is_null());

            // Precedence: null handle with invalid source and NaN returns -1 (not -2)
            assert_eq!(
                capink_engine_pointer_event(
                    std::ptr::null_mut(),
                    255,
                    0,
                    255,
                    f32::NAN,
                    0.5,
                    0.5,
                    0.0,
                    0.0,
                    0
                ),
                -1
            );

            let h = capink_engine_new(1920, 1080, 1.0);
            assert!(!h.is_null());

            // undo on empty returns false
            assert!(!capink_engine_undo(h));

            // Mouse Down -> Move -> Up with tilt_x = 15.0, tilt_y = -20.0, pressure = 2.0 (clamped to 1.0), nx = 1.5
            assert_eq!(
                capink_engine_pointer_event(h, 2, 0, 0, 0.1, 0.2, 2.0, 15.0, -20.0, 1_000),
                1
            );
            assert_eq!(
                capink_engine_pointer_event(h, 2, 0, 1, 0.5, 0.5, 2.0, 15.0, -20.0, 17_000),
                1
            );
            assert_eq!(
                capink_engine_pointer_event(h, 2, 0, 2, 1.5, 0.8, 2.0, 15.0, -20.0, 33_000),
                1
            );

            let json_ptr = capink_engine_export_json(h);
            assert!(!json_ptr.is_null());
            let json = CStr::from_ptr(json_ptr).to_str().unwrap().to_owned();
            capink_string_free(json_ptr);

            let mut verifier = CapInkEngine::new(
                MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap(),
                EngineConfig::default(),
            );
            verifier.load_json(&json).unwrap();
            assert_eq!(verifier.doc.strokes.len(), 1);
            let stroke = &verifier.doc.strokes[0];
            assert!(stroke.points.len() >= 3);
            for pt in &stroke.points {
                assert_eq!(pt.tilt_x, 15.0);
                assert_eq!(pt.tilt_y, -20.0);
                assert_eq!(pt.pressure, 1.0);
                assert!(pt.x.is_finite() && pt.y.is_finite());
            }

            // click_through = true causes pointer events to return 0
            (*h).engine.lock().click_through = true;
            assert_eq!(
                capink_engine_pointer_event(h, 2, 0, 0, 0.5, 0.5, 0.5, 0.0, 0.0, 40_000),
                0
            );
            (*h).engine.lock().click_through = false;

            // is_eraser_tip = 255 erases the stroke at its start point
            assert_eq!(
                capink_engine_pointer_event(h, 0, 255, 0, 0.1, 0.2, 0.6, 0.0, 0.0, 50_000),
                1
            );
            let erased_ptr = capink_engine_export_json(h);
            let erased_json = CStr::from_ptr(erased_ptr).to_str().unwrap().to_owned();
            capink_string_free(erased_ptr);
            verifier.load_json(&erased_json).unwrap();
            assert_eq!(verifier.doc.strokes.len(), 0);

            capink_engine_free(h);
        }
    }

    #[test]
    fn verify_license_exact_16384_boundary_grace_invalid_key_and_unaligned_pk() {
        #[repr(align(8))]
        struct AlignedBuf([u8; 64]);

        let seed = [55u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let exp = 1_750_000_000u64;
        let payload = LicensePayload {
            license_id: "ffi-boundary".to_owned(),
            holder_hash: "sha256:boundary".to_owned(),
            product: "capink".to_owned(),
            tier: LicenseTier::Personal,
            channels: vec![LicenseChannel::StripeWeb],
            issued_at_unix: 1_700_000_000,
            expires_at_unix: Some(exp),
            offline_grace_days: 7,
        };
        let token = sign_token(&payload, &seed).unwrap();
        let c_token = CString::new(token).unwrap();

        // SAFETY: Passing valid pointers within allocated buffers.
        unsafe {
            // Exact MAX_LICENSE_TOKEN_BYTES + 1 non-NUL buffer returns false safely
            let exact_over = vec![b'A'; MAX_LICENSE_TOKEN_BYTES + 1];
            assert!(!capink_verify_license(
                exact_over.as_ptr().cast(),
                pk.as_ptr(),
                1_740_000_000
            ));

            // Exact MAX_LICENSE_TOKEN_BYTES non-NUL bytes + NUL terminator returns false
            let mut exact_max_bad = vec![b'A'; MAX_LICENSE_TOKEN_BYTES + 1];
            exact_max_bad[MAX_LICENSE_TOKEN_BYTES] = 0;
            assert!(!capink_verify_license(
                exact_max_bad.as_ptr().cast(),
                pk.as_ptr(),
                1_740_000_000
            ));

            // Empty token rejected
            assert!(!capink_verify_license(
                c"".as_ptr(),
                pk.as_ptr(),
                1_740_000_000
            ));

            // Valid within offline grace window (exp + 3 days <= exp + 7 days)
            assert!(capink_verify_license(
                c_token.as_ptr(),
                pk.as_ptr(),
                exp + 3 * 86_400
            ));

            // Small-order torsion pubkey rejected
            let small_order_pk = [0u8; 32];
            assert!(!capink_verify_license(
                c_token.as_ptr(),
                small_order_pk.as_ptr(),
                1_740_000_000
            ));

            // Unaligned pubkey pointer (&buf[1]) succeeds
            let mut aligned = AlignedBuf([0u8; 64]);
            aligned.0[1..33].copy_from_slice(&pk);
            assert!(capink_verify_license(
                c_token.as_ptr(),
                aligned.0[1..].as_ptr(),
                1_740_000_000
            ));
        }
    }

    #[test]
    fn verify_license_valid_invalid_and_bounded_scan() {
        let seed = [42u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let payload = LicensePayload {
            license_id: "ffi-001".to_owned(),
            holder_hash: "sha256:ffi".to_owned(),
            product: "capink".to_owned(),
            tier: LicenseTier::AllPlatformsBundle,
            channels: vec![LicenseChannel::GooglePlay],
            issued_at_unix: 1_700_000_000,
            expires_at_unix: Some(1_750_000_000),
            offline_grace_days: 7,
        };
        let token = sign_token(&payload, &seed).unwrap();
        let c_token = CString::new(token.clone()).unwrap();

        // SAFETY: Passing valid NUL-terminated CString and 32-byte pubkey.
        unsafe {
            assert!(capink_verify_license(
                c_token.as_ptr(),
                pk.as_ptr(),
                1_740_000_000
            ));

            // Wrong key rejected
            let wrong_pk = public_key_from_seed(&[7u8; 32]).unwrap();
            assert!(!capink_verify_license(
                c_token.as_ptr(),
                wrong_pk.as_ptr(),
                1_740_000_000
            ));

            // Expired beyond grace window rejected
            assert!(!capink_verify_license(
                c_token.as_ptr(),
                pk.as_ptr(),
                1_750_000_000 + 8 * 86_400
            ));

            // Invalid UTF-8 rejected cleanly
            let bad_utf8: [u8; 4] = [0xff, 0xfe, 0xfd, 0x00];
            assert!(!capink_verify_license(
                bad_utf8.as_ptr().cast(),
                pk.as_ptr(),
                1_740_000_000
            ));

            // Unterminated / >16384-byte buffer stops cleanly without reading past 16385 bytes
            let oversized = vec![b'A'; MAX_LICENSE_TOKEN_BYTES + 64];
            assert!(!capink_verify_license(
                oversized.as_ptr().cast(),
                pk.as_ptr(),
                1_740_000_000
            ));
        }
    }

    #[test]
    fn expanded_ffi_surface_validates_nulls_invalid_args_and_state() {
        // SAFETY: Exercising all expanded C-ABI entrypoints in single-threaded unit tests.
        unsafe {
            // Null-pointer safety across all new entrypoints
            assert!(!capink_engine_redo(std::ptr::null_mut()));
            assert_eq!(capink_engine_set_tool(std::ptr::null_mut(), 0), -1);
            assert_eq!(
                capink_engine_set_color(std::ptr::null_mut(), 255, 0, 0, 255),
                -1
            );
            assert_eq!(
                capink_engine_set_pen_width(std::ptr::null_mut(), 4.0, 18.0),
                -1
            );
            assert_eq!(
                capink_engine_set_stroke_style(std::ptr::null_mut(), 0, 0),
                -1
            );
            assert_eq!(capink_engine_set_board_mode(std::ptr::null_mut(), 0), -1);
            assert_eq!(capink_engine_set_grid_style(std::ptr::null_mut(), 0), -1);
            assert_eq!(capink_engine_add_page(std::ptr::null_mut()), usize::MAX);
            assert!(!capink_engine_switch_page(std::ptr::null_mut(), 0));
            assert!(!capink_engine_next_page(std::ptr::null_mut()));
            assert!(!capink_engine_prev_page(std::ptr::null_mut()));
            assert_eq!(capink_engine_page_count(std::ptr::null()), 0);
            assert_eq!(
                capink_engine_active_page_index(std::ptr::null()),
                usize::MAX
            );
            assert_eq!(
                capink_engine_load_json(std::ptr::null_mut(), c"{}".as_ptr()),
                -1
            );
            let mut out_len = 999usize;
            assert!(capink_engine_export_pdf(std::ptr::null(), &mut out_len).is_null());
            assert_eq!(out_len, 0);
            assert!(capink_engine_export_pdf(std::ptr::null(), std::ptr::null_mut()).is_null());
            capink_bytes_free(std::ptr::null_mut(), 0);
            assert_eq!(capink_engine_set_click_through(std::ptr::null_mut(), 1), -1);
            assert_eq!(capink_engine_set_fading_ink(std::ptr::null_mut(), 1), -1);
            assert!(!capink_engine_tick(std::ptr::null_mut(), 0));
            assert_eq!(
                capink_engine_set_pen_proximity(std::ptr::null_mut(), 1, 0),
                -1
            );
            assert_eq!(
                capink_engine_resize(std::ptr::null_mut(), 1920, 1080, 1.0),
                -1
            );
            assert_eq!(
                capink_engine_set_zoom(std::ptr::null_mut(), 1.0, 0.5, 0.5),
                -1
            );

            let h = capink_engine_new(1920, 1080, 1.0);
            assert!(!h.is_null());
            assert_eq!(capink_engine_load_json(h, std::ptr::null()), -1);
            assert!(capink_engine_export_pdf(h, std::ptr::null_mut()).is_null());

            // Tool mapping 0..=12 and invalid 13
            let expected_tools = [
                ToolKind::Pen,
                ToolKind::Highlighter,
                ToolKind::EraserStroke,
                ToolKind::EraserArea,
                ToolKind::Arrow,
                ToolKind::Rect,
                ToolKind::Ellipse,
                ToolKind::Line,
                ToolKind::TextBlock,
                ToolKind::StepBadge,
                ToolKind::Laser,
                ToolKind::Spotlight,
                ToolKind::Redact,
            ];
            for (id, expected) in expected_tools.iter().enumerate() {
                assert_eq!(capink_engine_set_tool(h, id as i32), 0);
                assert_eq!((*h).engine.lock().active_tool, *expected);
            }
            assert_eq!(capink_engine_set_tool(h, 13), -2);
            assert_eq!(capink_engine_set_tool(h, 255), -2);
            assert_eq!(capink_engine_set_tool(h, 0), 0);

            assert_eq!(capink_engine_toggle_timer(std::ptr::null_mut()), -1);
            assert_eq!(
                capink_engine_adjust_timer_secs(std::ptr::null_mut(), 30),
                -1
            );
            assert_eq!(capink_engine_reset_timer(std::ptr::null_mut()), -1);
            assert_eq!(capink_engine_toggle_loupe(std::ptr::null_mut()), -1);
            assert_eq!(capink_engine_toggle_rainbow_ink(std::ptr::null_mut()), -1);
            assert_eq!(capink_engine_toggle_timer(h), 1);
            assert_eq!(capink_engine_adjust_timer_secs(h, 60), 360);
            assert_eq!(capink_engine_reset_timer(h), 360);
            assert_eq!(capink_engine_toggle_timer(h), 0);
            assert_eq!(capink_engine_toggle_loupe(h), 1);
            assert_eq!(capink_engine_toggle_loupe(h), 0);
            assert_eq!(capink_engine_toggle_rainbow_ink(h), 1);
            assert_eq!(capink_engine_toggle_rainbow_ink(h), 0);

            // Color, pen width, stroke style
            assert_eq!(capink_engine_set_color(h, 10, 20, 30, 200), 0);
            assert_eq!(
                (*h).engine.lock().active_color,
                ColorRgba::new(10, 20, 30, 200)
            );
            assert_eq!(capink_engine_set_pen_width(h, 6.5, 24.0), 0);
            assert_eq!((*h).engine.lock().config.base_pen_width_dip, 6.5);
            assert_eq!((*h).engine.lock().config.highlighter_width_dip, 24.0);
            for (b, hl) in [
                (f32::NAN, 18.0),
                (4.0, f32::INFINITY),
                (0.0, 18.0),
                (65.0, 18.0),
                (4.0, 1.5),
                (4.0, 129.0),
            ] {
                assert_eq!(capink_engine_set_pen_width(h, b, hl), -2);
            }

            for (style_id, expected_style) in [
                (0i32, StrokeStyleKind::Solid),
                (1i32, StrokeStyleKind::Dashed),
                (2i32, StrokeStyleKind::Dotted),
            ] {
                assert_eq!(capink_engine_set_stroke_style(h, style_id, 1), 0);
                let eng = (*h).engine.lock();
                assert_eq!(eng.stroke_style, expected_style);
                assert!(eng.shape_filled);
            }
            assert_eq!(capink_engine_set_stroke_style(h, 3, 0), -2);
            assert_eq!(capink_engine_set_stroke_style(h, 0, 0), 0);

            // Board mode & grid style
            for (m_id, expected_mode) in [
                (0i32, BoardMode::Transparent),
                (1i32, BoardMode::Whiteboard),
                (2i32, BoardMode::Blackboard),
                (3i32, BoardMode::FrozenScreen),
                (4i32, BoardMode::CustomColor),
            ] {
                assert_eq!(capink_engine_set_board_mode(h, m_id), 0);
                assert_eq!((*h).engine.lock().doc.mode, expected_mode);
            }
            assert_eq!(capink_engine_set_board_mode(h, 5), -2);

            for (g_id, expected_grid) in [
                (0i32, GridStyle::Blank),
                (1i32, GridStyle::Dots),
                (2i32, GridStyle::Ruled),
                (3i32, GridStyle::Grid),
            ] {
                assert_eq!(capink_engine_set_grid_style(h, g_id), 0);
                assert_eq!((*h).engine.lock().doc.grid, expected_grid);
            }
            assert_eq!(capink_engine_set_grid_style(h, 4), -2);

            // Draw stroke on page 0 -> undo -> redo
            assert_eq!(
                capink_engine_pointer_event(h, 0, 0, 0, 0.2, 0.2, 0.8, 0.0, 0.0, 1_000),
                1
            );
            assert_eq!(
                capink_engine_pointer_event(h, 0, 0, 2, 0.4, 0.4, 0.8, 0.0, 0.0, 2_000),
                1
            );
            assert!(capink_engine_undo(h));
            assert_eq!((*h).engine.lock().doc.strokes.len(), 0);
            assert!(capink_engine_redo(h));
            assert!(!capink_engine_redo(h));
            assert_eq!((*h).engine.lock().doc.strokes.len(), 1);

            // Export JSON -> clear -> load_json restores stroke; invalid JSON -> -2
            let exported_ptr = capink_engine_export_json(h);
            assert!(!exported_ptr.is_null());
            let bad_utf8: [u8; 3] = [0xff, 0xfe, 0x00];
            assert_eq!(capink_engine_load_json(h, bad_utf8.as_ptr().cast()), -2);
            assert_eq!(capink_engine_load_json(h, c"{invalid".as_ptr()), -2);

            // Multi-page navigation
            assert_eq!(capink_engine_page_count(h), 1);
            assert_eq!(capink_engine_active_page_index(h), 0);
            assert!(!capink_engine_prev_page(h));
            assert!(!capink_engine_next_page(h));
            assert_eq!(capink_engine_add_page(h), 1);
            assert_eq!(capink_engine_page_count(h), 2);
            assert_eq!(capink_engine_active_page_index(h), 1);
            assert_eq!((*h).engine.lock().doc.strokes.len(), 0);
            assert_eq!(capink_engine_load_json(h, exported_ptr), 0);
            capink_string_free(exported_ptr);
            assert_eq!((*h).engine.lock().doc.strokes.len(), 1);
            assert!(capink_engine_prev_page(h));
            assert_eq!(capink_engine_active_page_index(h), 0);
            assert!(capink_engine_next_page(h));
            assert_eq!(capink_engine_active_page_index(h), 1);
            assert!(capink_engine_switch_page(h, 0));
            assert!(!capink_engine_switch_page(h, 99));

            // Multi-page PDF export + capink_bytes_free
            let mut pdf_len = 0usize;
            let pdf_ptr = capink_engine_export_pdf(h, &mut pdf_len);
            assert!(!pdf_ptr.is_null());
            assert!(pdf_len > 100);
            let pdf_slice = std::slice::from_raw_parts(pdf_ptr, pdf_len);
            assert!(pdf_slice.starts_with(b"%PDF-1.4"));
            assert!(pdf_slice.windows(8).any(|w| w == b"/Count 2"));
            capink_bytes_free(pdf_ptr, pdf_len);

            // Click-through + pen proximity
            assert_eq!(capink_engine_set_click_through(h, 1), 0);
            assert_eq!(
                capink_engine_pointer_event(h, 2, 0, 0, 0.5, 0.5, 0.5, 0.0, 0.0, 10_000),
                0
            );
            assert_eq!(capink_engine_set_click_through(h, 0), 0);
            assert_eq!(capink_engine_set_pen_proximity(h, 1, 15_000), 0);
            // Touch blocked while pen is in proximity
            assert_eq!(
                capink_engine_pointer_event(h, 1, 0, 0, 0.5, 0.5, 0.5, 0.0, 0.0, 16_000),
                0
            );
            assert_eq!(capink_engine_set_pen_proximity(h, 0, 17_000), 0);

            // Fading ink + tick
            assert_eq!(capink_engine_set_fading_ink(h, 1), 0);
            assert_eq!(
                capink_engine_pointer_event(h, 0, 0, 0, 0.6, 0.6, 0.7, 0.0, 0.0, 20_000),
                1
            );
            assert_eq!(
                capink_engine_pointer_event(h, 0, 0, 2, 0.7, 0.7, 0.7, 0.0, 0.0, 25_000),
                1
            );
            assert!(capink_engine_tick(h, 1_000_000));
            assert!(capink_engine_tick(h, 3_000_000));
            assert!(!capink_engine_tick(h, 4_000_000));
            assert_eq!(capink_engine_set_fading_ink(h, 0), 0);

            // Resize & Zoom
            assert_eq!(capink_engine_resize(h, 2560, 1440, 2.0), 0);
            assert_eq!((*h).engine.lock().doc.monitor.width, 2560);
            assert_eq!((*h).engine.lock().doc.monitor.height, 1440);
            assert_eq!((*h).engine.lock().doc.monitor.dpi_scale, 2.0);
            assert_eq!(capink_engine_resize(h, 0, 1080, 1.0), -2);
            assert_eq!(capink_engine_resize(h, 1920, 1080, f32::NAN), -2);
            assert_eq!(capink_engine_resize(h, 1920, 1080, 9.0), -2);

            assert_eq!(capink_engine_set_zoom(h, 2.5, 0.25, 0.75), 0);
            assert_eq!((*h).engine.lock().zoom_scale, 2.5);
            assert_eq!((*h).engine.lock().zoom_center, (0.25, 0.75));
            assert_eq!(capink_engine_set_zoom(h, 0.0, 0.5, 0.5), -2);
            assert_eq!(capink_engine_set_zoom(h, -1.0, 0.5, 0.5), -2);
            assert_eq!(capink_engine_set_zoom(h, f32::NAN, 0.5, 0.5), -2);
            assert_eq!(capink_engine_set_zoom(h, 2.0, f32::INFINITY, 0.5), -2);
            assert_eq!(capink_engine_set_zoom(h, 2.0, 0.5, f32::NEG_INFINITY), -2);

            capink_engine_free(h);
        }
    }

    #[test]
    fn non_canonical_u8_bool_inputs_are_treated_as_nonzero_true() {
        // SAFETY: Exercising valid C-ABI handle with non-0/1 byte values (0xFF).
        unsafe {
            let h = capink_engine_new(1920, 1080, 1.0);
            assert!(!h.is_null());

            assert_eq!(capink_engine_set_stroke_style(h, 0, 0xFF), 0);
            assert!((*h).engine.lock().shape_filled);
            assert_eq!(capink_engine_set_stroke_style(h, 0, 0), 0);
            assert!(!(*h).engine.lock().shape_filled);

            assert_eq!(capink_engine_set_click_through(h, 0xFF), 0);
            assert!((*h).engine.lock().click_through);
            assert_eq!(
                capink_engine_pointer_event(h, 2, 0, 0, 0.5, 0.5, 0.5, 0.0, 0.0, 1_000),
                0
            );
            assert_eq!(capink_engine_set_click_through(h, 0), 0);
            assert!(!(*h).engine.lock().click_through);

            assert_eq!(capink_engine_set_fading_ink(h, 0xFF), 0);
            assert!((*h).engine.lock().fading_ink_enabled);
            assert_eq!(capink_engine_set_fading_ink(h, 0), 0);
            assert!(!(*h).engine.lock().fading_ink_enabled);

            assert_eq!(capink_engine_set_pen_proximity(h, 0xFF, 2_000), 0);
            assert_eq!(
                capink_engine_pointer_event(h, 1, 0, 0, 0.5, 0.5, 0.5, 0.0, 0.0, 3_000),
                0
            );
            assert_eq!(capink_engine_set_pen_proximity(h, 0, 4_000), 0);

            capink_engine_free(h);
        }
    }

    #[test]
    fn load_json_rejects_oversized_physical_dimensions_without_oom() {
        let malicious = c"{\"schema_version\":1,\"monitor\":{\"id\":1,\"x\":0,\"y\":0,\"phys_x\":0,\"phys_y\":0,\"phys_width\":4294967295,\"phys_height\":4294967295,\"width\":1920,\"height\":1080,\"dpi_scale\":1.0}}";
        // SAFETY: Exercising valid C-ABI handle with malicious JSON payload.
        unsafe {
            let h = capink_engine_new(1920, 1080, 1.0);
            assert!(!h.is_null());

            let rc = capink_engine_load_json(h, malicious.as_ptr());
            assert_eq!(rc, -2);
            assert_eq!((*h).engine.lock().doc.monitor.width, 1920);
            assert_eq!((*h).engine.lock().doc.monitor.height, 1080);

            capink_engine_free(h);
        }
    }

    #[test]
    fn eight_thread_mixed_mutation_and_export_contention_is_safe() {
        // SAFETY: Allocates an isolated test handle validated non-null immediately below.
        let h_usize = unsafe { capink_engine_new(1920, 1080, 1.0) as usize };
        assert_ne!(h_usize, 0);

        // Null-pointer safety on new toggle/cycle/width exports
        // SAFETY: Passes explicit null pointers and the live handle on this single thread before spawning workers.
        unsafe {
            assert_eq!(capink_engine_toggle_shape_filled(std::ptr::null_mut()), -1);
            assert_eq!(capink_engine_cycle_stroke_style(std::ptr::null_mut()), -1);
            assert_eq!(capink_engine_adjust_width(std::ptr::null_mut(), 1.0), -1);
            assert_eq!(
                capink_engine_set_tool_width(std::ptr::null_mut(), 0, 4.0),
                -1
            );
            assert_eq!(
                capink_engine_adjust_width(h_usize as *mut CapInkHandle, f32::NAN),
                -2
            );
            assert_eq!(
                capink_engine_set_tool_width(h_usize as *mut CapInkHandle, 99, 8.0),
                -2
            );
            assert_eq!(
                capink_engine_set_tool_width(h_usize as *mut CapInkHandle, 0, 12.0),
                0
            );
            assert_eq!(
                capink_engine_adjust_width(h_usize as *mut CapInkHandle, 2.0),
                0
            );
            assert_eq!(
                capink_engine_set_click_through(h_usize as *mut CapInkHandle, 1),
                0
            );
            assert_eq!(capink_engine_set_tool(h_usize as *mut CapInkHandle, 5), 0);
            assert!(
                !(*(h_usize as *mut CapInkHandle))
                    .engine
                    .lock()
                    .click_through
            );
        }

        let workers: Vec<_> = (0..8)
            .map(|tid| {
                std::thread::spawn(move || {
                    let h = h_usize as *mut CapInkHandle;
                    for step in 0..16u64 {
                        // SAFETY: `h` stays live until all worker threads join; FFI exports synchronize via `parking_lot::Mutex`,
                        // and returned C strings / buffers are freed with matching deallocators below.
                        unsafe {
                            let phase = if step == 0 {
                                0
                            } else if step == 15 {
                                2
                            } else {
                                1
                            };
                            let _ = capink_engine_pointer_event(
                                h,
                                0,
                                0,
                                phase,
                                0.1 + (tid as f32) * 0.1,
                                0.1 + (step as f32) * 0.04,
                                0.6,
                                0.0,
                                0.0,
                                tid * 20_000 + step * 500,
                            );
                            let tool = ((tid + step) % 13) as i32;
                            assert_eq!(capink_engine_set_tool(h, tool), 0);
                            assert!(capink_engine_toggle_shape_filled(h) >= 0);
                            assert!(capink_engine_cycle_stroke_style(h) >= 0);
                            if step == 3 {
                                assert!(capink_engine_toggle_timer(h) >= 0);
                                assert!(capink_engine_adjust_timer_secs(h, 60) >= 10);
                                assert!(capink_engine_reset_timer(h) >= 10);
                                assert!(capink_engine_toggle_loupe(h) >= 0);
                                assert!(capink_engine_toggle_rainbow_ink(h) >= 0);
                            }
                            if step % 5 == 0 {
                                let _ = capink_engine_undo(h);
                                let _ = capink_engine_redo(h);
                            }
                            let json = capink_engine_export_json(h);
                            assert!(!json.is_null());
                            capink_string_free(json);
                            let mut pdf_len = 0usize;
                            let pdf = capink_engine_export_pdf(h, &mut pdf_len);
                            assert!(!pdf.is_null() && pdf_len > 16);
                            capink_bytes_free(pdf, pdf_len);
                        }
                    }
                })
            })
            .collect();

        for w in workers {
            w.join().unwrap();
        }
        // SAFETY: All worker threads joined above, so `h_usize` has exclusive ownership for final release.
        unsafe {
            capink_engine_free(h_usize as *mut CapInkHandle);
        }
    }

    #[test]
    fn caught_panic_formatter_sanitizes_and_bounds_payloads() {
        let static_value: &'static str = "static boom";
        let static_payload: &(dyn std::any::Any + Send) = &static_value;
        assert_eq!(
            format_caught_panic("capink_engine_new", static_payload),
            "[capink-ffi] panic caught in capink_engine_new: static boom"
        );

        let owned_payload: &(dyn std::any::Any + Send) = &String::from("owned boom");
        assert_eq!(
            format_caught_panic("capink_version", owned_payload),
            "[capink-ffi] panic caught in capink_version: owned boom"
        );

        let other_payload: &(dyn std::any::Any + Send) = &42u32;
        assert_eq!(
            format_caught_panic("capink_engine_tick", other_payload),
            "[capink-ffi] panic caught in capink_engine_tick: <non-string panic payload>"
        );

        let controls: &(dyn std::any::Any + Send) = &"line1\nline2\r\t\u{7}";
        let formatted = format_caught_panic("ctx\nforged", controls);
        assert_eq!(
            formatted,
            "[capink-ffi] panic caught in ctx\\nforged: line1\\nline2\\r\\t\\u{7}"
        );
        assert!(!formatted.contains('\n'));
        assert!(!formatted.contains('\r'));

        let huge = "x".repeat(MAX_PANIC_LOG_PAYLOAD_BYTES * 2);
        let huge_payload: &(dyn std::any::Any + Send) = &huge;
        let bounded = format_caught_panic("capink_engine_new", huge_payload);
        assert!(bounded.ends_with(PANIC_LOG_TRUNCATED_SUFFIX));
        assert!(
            bounded.len()
                <= "[capink-ffi] panic caught in capink_engine_new: ".len()
                    + MAX_PANIC_LOG_PAYLOAD_BYTES
                    + PANIC_LOG_TRUNCATED_SUFFIX.len()
        );

        let long_context = "c".repeat(MAX_PANIC_LOG_CONTEXT_BYTES * 2);
        let bounded_context = format_caught_panic(&long_context, static_payload);
        assert!(bounded_context.contains(PANIC_LOG_TRUNCATED_SUFFIX));
        assert!(bounded_context.len() < long_context.len());

        let empty_payload: &(dyn std::any::Any + Send) = &"";
        assert_eq!(
            format_caught_panic("capink_engine_load_json", empty_payload),
            "[capink-ffi] panic caught in capink_engine_load_json: <empty panic payload>"
        );
    }

    const PANIC_LOG_CHILD_ENV: &str = "CAPINK_FFI_PANIC_LOG_CHILD";

    #[test]
    fn panic_log_reports_context_and_payload_to_stderr() {
        if std::env::var_os(PANIC_LOG_CHILD_ENV).is_some() {
            std::panic::set_hook(Box::new(|_| {}));

            FORCE_ENGINE_NEW_PANIC.store(true, std::sync::atomic::Ordering::SeqCst);
            // SAFETY: Valid dimensions and DPI scale; the test hook forces the closure to unwind
            // before any allocation, so no handle is returned or leaked.
            let handle = unsafe { capink_engine_new(1920, 1080, 1.0) };
            assert!(handle.is_null());

            assert_eq!(
                ffi_catch("capink_verify_license", || -> () {
                    std::panic::panic_any(String::from("owned panic payload"))
                }),
                None
            );
            assert_eq!(
                ffi_catch("capink_version", || -> () {
                    std::panic::panic_any("static panic payload")
                }),
                None
            );
            assert_eq!(
                ffi_catch("capink_engine_export_pdf", || -> () {
                    std::panic::panic_any(7u32)
                }),
                None
            );
            assert_eq!(ffi_catch("capink_engine_tick", || 9i32), Some(9i32));
            return;
        }

        let exe = std::env::current_exe().expect("test executable path");
        let output = std::process::Command::new(exe)
            .arg("--exact")
            .arg("tests::panic_log_reports_context_and_payload_to_stderr")
            .arg("--nocapture")
            .env(PANIC_LOG_CHILD_ENV, "1")
            .output()
            .expect("run child test");
        assert!(
            output.status.success(),
            "child failed: status={:?}, stderr={}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        let lines: Vec<&str> = stderr
            .lines()
            .filter(|line| line.starts_with("[capink-ffi]"))
            .collect();
        assert_eq!(
            lines,
            vec![
                "[capink-ffi] panic caught in capink_engine_new: synthetic panic for FFI logging test",
                "[capink-ffi] panic caught in capink_verify_license: owned panic payload",
                "[capink-ffi] panic caught in capink_version: static panic payload",
                "[capink-ffi] panic caught in capink_engine_export_pdf: <non-string panic payload>",
            ],
            "stderr was: {stderr}"
        );
    }
}
