//! Stable C-ABI bridge exposing `capink-core` and `capink-license` to Android (JNI/Kotlin)
//! and iOS/iPadOS (Swift/PencilKit).

use capink_core::{
    CapInkEngine, EngineConfig, MonitorId, MonitorRect, PenButton, PointSample, PointerPhase,
    PointerResolution, PointerSource,
};
use capink_license::verify_token;
use parking_lot::Mutex;
use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::panic::{AssertUnwindSafe, catch_unwind};

const MAX_LICENSE_TOKEN_BYTES: usize = 16_384;
const VERSION_CSTR: &CStr =
    match CStr::from_bytes_with_nul(concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes()) {
        Ok(s) => s,
        Err(_) => panic!("CARGO_PKG_VERSION contains interior NUL byte"),
    };

/// Opaque thread-safe handle to a `CapInkEngine` instance.
pub struct CapInkHandle {
    engine: Mutex<CapInkEngine>,
}

#[unsafe(no_mangle)]
pub extern "C" fn capink_version() -> *const c_char {
    catch_unwind(AssertUnwindSafe(|| VERSION_CSTR.as_ptr())).unwrap_or(std::ptr::null())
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
    catch_unwind(AssertUnwindSafe(|| {
        if !(1..=16_384).contains(&width_dip)
            || !(1..=16_384).contains(&height_dip)
            || !dpi_scale.is_finite()
            || !(0.25..=8.0).contains(&dpi_scale)
        {
            return std::ptr::null_mut();
        }
        let Ok(mon) = MonitorRect::new(MonitorId(1), 0, 0, width_dip, height_dip, dpi_scale) else {
            return std::ptr::null_mut();
        };
        let boxed = Box::new(CapInkHandle {
            engine: Mutex::new(CapInkEngine::new(mon, EngineConfig::default())),
        });
        Box::into_raw(boxed)
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `handle` must be null or a pointer created by `capink_engine_new` that has not yet been freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_free(handle: *mut CapInkHandle) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !handle.is_null() {
            // SAFETY: Pointer was allocated via `Box::into_raw` in `capink_engine_new`.
            drop(unsafe { Box::from_raw(handle) });
        }
    }));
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
    source: u8,
    is_eraser_tip: u8,
    phase: u8,
    nx: f32,
    ny: f32,
    pressure: f32,
    tilt_x: f32,
    tilt_y: f32,
    timestamp_us: u64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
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
    }))
    .unwrap_or(-1)
}

/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_clear(handle: *mut CapInkHandle) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !handle.is_null() {
            // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
            unsafe { &(*handle).engine }.lock().clear();
        }
    }));
}

/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_undo(handle: *mut CapInkHandle) -> bool {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return false;
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        unsafe { &(*handle).engine }.lock().undo()
    }))
    .unwrap_or(false)
}

/// Exports the board document as a newly allocated C string (free via `capink_string_free`).
///
/// # Safety
/// `handle` must be null or a valid pointer from `capink_engine_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_engine_export_json(handle: *const CapInkHandle) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return std::ptr::null_mut();
        }
        // SAFETY: Caller guarantees `handle` is live; `Mutex` synchronizes concurrent thread access.
        let Ok(json) = unsafe { &(*handle).engine }.lock().save_json() else {
            return std::ptr::null_mut();
        };
        CString::new(json)
            .map(CString::into_raw)
            .unwrap_or(std::ptr::null_mut())
    }))
    .unwrap_or(std::ptr::null_mut())
}

/// # Safety
/// `ptr` must be null or created by `capink_engine_export_json`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn capink_string_free(ptr: *mut c_char) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !ptr.is_null() {
            // SAFETY: Pointer came from `CString::into_raw`.
            drop(unsafe { CString::from_raw(ptr) });
        }
    }));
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
    catch_unwind(AssertUnwindSafe(|| {
        if token_utf8.is_null() || pubkey_32.is_null() {
            return false;
        }
        let mut len = 0usize;
        loop {
            // SAFETY: Caller guarantees `token_utf8` is readable up to the NUL terminator;
            // scan stops immediately on NUL or after `MAX_LICENSE_TOKEN_BYTES + 1` bytes.
            let byte = unsafe { *token_utf8.cast::<u8>().add(len) };
            if byte == 0 {
                break;
            }
            len += 1;
            if len > MAX_LICENSE_TOKEN_BYTES {
                return false;
            }
        }
        // SAFETY: `0..len` contains non-NUL bytes within the caller-supplied token buffer.
        let token_bytes = unsafe { std::slice::from_raw_parts(token_utf8.cast::<u8>(), len) };
        let Ok(token) = std::str::from_utf8(token_bytes) else {
            return false;
        };

        // SAFETY: Caller guarantees 32 readable bytes at `pubkey_32`.
        let key_bytes = unsafe { std::slice::from_raw_parts(pubkey_32, 32) };
        let Ok(arr): Result<[u8; 32], _> = key_bytes.try_into() else {
            return false;
        };
        verify_token(token, &arr, now_unix).is_ok()
    }))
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
}
