//! Stable C-ABI bridge exposing `capink-core` and `capink-license` to Android (JNI/Kotlin)
//! and iOS/iPadOS (Swift/PencilKit).

use capink_core::{
    CapInkEngine, EngineConfig, MonitorId, MonitorRect, PenButton, PointSample, PointerPhase,
    PointerResolution, PointerSource,
};
use capink_license::verify_token;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;

#[repr(C)]
pub struct CapInkHandle {
    engine: CapInkEngine,
}

#[unsafe(no_mangle)]
pub extern "C" fn capink_version() -> *const c_char {
    c"0.1.0".as_ptr()
}

/// # Safety
/// Caller must eventually free the returned pointer with `capink_engine_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_new(
    width_dip: u32,
    height_dip: u32,
    dpi_scale: f32,
) -> *mut CapInkHandle {
    let Ok(mon) = MonitorRect::new(
        MonitorId(1),
        0,
        0,
        width_dip.max(1),
        height_dip.max(1),
        dpi_scale.max(0.5),
    ) else {
        return std::ptr::null_mut();
    };
    let boxed = Box::new(CapInkHandle {
        engine: CapInkEngine::new(mon, EngineConfig::default()),
    });
    Box::into_raw(boxed)
}

/// # Safety
/// `handle` must be null or a pointer created by `capink_engine_new` that has not yet been freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_free(handle: *mut CapInkHandle) {
    if !handle.is_null() {
        // SAFETY: Pointer was allocated via `Box::into_raw` in `capink_engine_new`.
        drop(unsafe { Box::from_raw(handle) });
    }
}

/// Feeds a normalized `[0.0..1.0]` pointer event.
/// `source`: `0=Pen`, `1=Touch`, `2=Mouse`; `phase`: `0=Down`, `1=Move`, `2=Up`.
/// Returns `1` if applied, `0` if ignored (palm rejection / click-through), `-1` on invalid pointer.
///
/// # Safety
/// `handle` must be a valid non-null pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_pointer_event(
    handle: *mut CapInkHandle,
    source: u8,
    is_eraser_tip: bool,
    phase: u8,
    nx: f32,
    ny: f32,
    pressure: f32,
    tilt_x: f32,
    tilt_y: f32,
    timestamp_us: u64,
) -> i32 {
    if handle.is_null() {
        return -1;
    }
    // SAFETY: Caller guarantees `handle` is live and non-aliased on the UI thread.
    let engine = unsafe { &mut (*handle).engine };
    let src = match source {
        0 => PointerSource::Pen,
        1 => PointerSource::Touch,
        _ => PointerSource::Mouse,
    };
    let btn = if is_eraser_tip {
        PenButton::EraserTip
    } else {
        PenButton::Primary
    };
    let ph = match phase {
        0 => PointerPhase::Down,
        1 => PointerPhase::Move,
        _ => PointerPhase::Up,
    };
    let sample = PointSample::new(nx, ny, pressure, timestamp_us).with_tilt(tilt_x, tilt_y);
    match engine.handle_pointer(src, btn, ph, sample) {
        PointerResolution::Applied => 1,
        PointerResolution::IgnoredPalm | PointerResolution::IgnoredClickThrough => 0,
    }
}

/// # Safety
/// `handle` must be a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_clear(handle: *mut CapInkHandle) {
    if !handle.is_null() {
        // SAFETY: Valid mutable borrow on live handle.
        unsafe { (*handle).engine.clear() };
    }
}

/// # Safety
/// `handle` must be a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_undo(handle: *mut CapInkHandle) -> bool {
    if handle.is_null() {
        return false;
    }
    // SAFETY: Valid mutable borrow on live handle.
    unsafe { (*handle).engine.undo() }
}

/// Exports the board document as a newly allocated C string (free via `capink_string_free`).
///
/// # Safety
/// `handle` must be a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_export_json(handle: *const CapInkHandle) -> *mut c_char {
    if handle.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: Valid shared borrow on live handle.
    let Ok(json) = (unsafe { &(*handle).engine }).save_json() else {
        return std::ptr::null_mut();
    };
    CString::new(json)
        .map(CString::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `ptr` must be null or created by `capink_engine_export_json`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_string_free(ptr: *mut c_char) {
    if !ptr.is_null() {
        // SAFETY: Pointer came from `CString::into_raw`.
        drop(unsafe { CString::from_raw(ptr) });
    }
}

/// Verifies an offline `CAPINK1.*` token against a 32-byte Ed25519 public key.
///
/// # Safety
/// `token_utf8` must be a valid NUL-terminated UTF-8 string and `pubkey_32` must point to 32 bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_verify_license(
    token_utf8: *const c_char,
    pubkey_32: *const u8,
    now_unix: u64,
) -> bool {
    if token_utf8.is_null() || pubkey_32.is_null() {
        return false;
    }
    // SAFETY: Caller guarantees valid NUL-terminated string and 32-byte key buffer.
    let Ok(token) = unsafe { CStr::from_ptr(token_utf8) }.to_str() else {
        return false;
    };
    // SAFETY: Caller guarantees 32 readable bytes at `pubkey_32`.
    let key_bytes = unsafe { std::slice::from_raw_parts(pubkey_32, 32) };
    let Ok(arr): Result<[u8; 32], _> = key_bytes.try_into() else {
        return false;
    };
    verify_token(token, &arr, now_unix).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn c_abi_roundtrip_draws_and_frees_cleanly() {
        // SAFETY: Exercising our own C-ABI lifecycle in a single-threaded test.
        unsafe {
            let h = capink_engine_new(1920, 1080, 1.5);
            assert!(!h.is_null());

            // Touch blocked by strict palm rejection -> 0
            assert_eq!(
                capink_engine_pointer_event(h, 1, false, 0, 0.2, 0.2, 0.5, 0.0, 0.0, 100),
                0
            );
            // Pen accepted -> 1
            assert_eq!(
                capink_engine_pointer_event(h, 0, false, 0, 0.2, 0.2, 0.7, 0.0, 0.0, 200),
                1
            );
            assert_eq!(
                capink_engine_pointer_event(h, 0, false, 2, 0.3, 0.3, 0.7, 0.0, 0.0, 1000),
                1
            );

            let json_ptr = capink_engine_export_json(h);
            assert!(!json_ptr.is_null());
            let json = CStr::from_ptr(json_ptr).to_str().unwrap().to_owned();
            assert!(json.contains("\"strokes\""));
            capink_string_free(json_ptr);

            assert!(capink_engine_undo(h));
            capink_engine_free(h);
        }
    }
}
