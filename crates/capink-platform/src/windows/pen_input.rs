use capink_core::{MonitorRect, PenButton, PointSample, PointerPhase, PointerSource};
use windows::Win32::Foundation::{FreeLibrary, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::Win32::UI::Input::Pointer::{
    GetPointerInfo, GetPointerPenInfo, POINTER_FLAG_DOWN, POINTER_FLAG_UP, POINTER_INFO,
    POINTER_PEN_INFO,
};
use windows::Win32::UI::WindowsAndMessaging::{PT_MOUSE, PT_PEN, PT_TOUCH};
use windows::core::w;

/// Win32 `PEN_FLAG_BARREL` (0x01) and `PEN_FLAG_ERASER` (0x04) per `winuser.h`.
const PEN_FLAG_BARREL: u32 = 0x0000_0001;
const PEN_FLAG_ERASER: u32 = 0x0000_0004;

#[derive(Debug, Clone)]
pub struct DecodedPointer {
    pub source: PointerSource,
    pub button: PenButton,
    pub phase: PointerPhase,
    pub sample: PointSample,
}

/// Safe dynamic probe/loader for `Wintab32.dll` (Wacom/Huion fallback when Windows Ink is disabled).
pub struct WintabLoader;

impl WintabLoader {
    pub fn is_present() -> bool {
        // SAFETY: Probing whether `Wintab32.dll` exists in the DLL search path and releasing it immediately.
        unsafe {
            match LoadLibraryW(w!("Wintab32.dll")) {
                Ok(hmod) => {
                    let _ = FreeLibrary(hmod);
                    true
                }
                Err(_) => false,
            }
        }
    }
}

/// Decodes `WM_POINTERDOWN`, `WM_POINTERUPDATE`, and `WM_POINTERUP` into normalized `CapInkEngine` samples,
/// extracting MPP pressure (`0..=1024`), tilt `(-90..=90)`, eraser tip (`PEN_FLAG_ERASER`), and touch/pen source.
pub fn decode_wm_pointer(
    hwnd: HWND,
    monitor: MonitorRect,
    wparam: WPARAM,
    _lparam: LPARAM,
    timestamp_us: u64,
    fallback_phase: PointerPhase,
) -> Option<DecodedPointer> {
    let pointer_id = (wparam.0 & 0xFFFF) as u32;
    let mut info = POINTER_INFO::default();
    // SAFETY: Querying Win32 pointer info for a live `WM_POINTER*` message.
    if unsafe { GetPointerInfo(pointer_id, &mut info) }.is_err() {
        return None;
    }

    let mut pt = info.ptPixelLocation;
    // SAFETY: Converting screen coordinates to client surface coordinates of `hwnd`.
    let _ = unsafe { ScreenToClient(hwnd, &mut pt) };

    let nx = ((pt.x as f32) / (monitor.physical_width() as f32)).clamp(0.0, 1.0);
    let ny = ((pt.y as f32) / (monitor.physical_height() as f32)).clamp(0.0, 1.0);

    let phase = if (info.pointerFlags.0 & POINTER_FLAG_DOWN.0) != 0 {
        PointerPhase::Down
    } else if (info.pointerFlags.0 & POINTER_FLAG_UP.0) != 0 {
        PointerPhase::Up
    } else {
        fallback_phase
    };

    let source = match info.pointerType {
        t if t == PT_PEN => PointerSource::Pen,
        t if t == PT_TOUCH => PointerSource::Touch,
        t if t == PT_MOUSE => PointerSource::Mouse,
        _ => PointerSource::Mouse,
    };

    if source == PointerSource::Pen {
        let mut pen = POINTER_PEN_INFO::default();
        // SAFETY: Querying pen-specific pressure/tilt/flags for `PT_PEN`.
        if unsafe { GetPointerPenInfo(pointer_id, &mut pen) }.is_ok() {
            let pressure = if pen.pressure > 0 {
                (pen.pressure as f32 / 1024.0).clamp(0.05, 1.0)
            } else {
                0.5
            };
            let button = if (pen.penFlags & PEN_FLAG_ERASER) != 0 {
                PenButton::EraserTip
            } else if (pen.penFlags & PEN_FLAG_BARREL) != 0 {
                PenButton::Barrel
            } else {
                PenButton::Primary
            };
            let sample = PointSample::new(nx, ny, pressure, timestamp_us)
                .with_tilt(pen.tiltX as f32, pen.tiltY as f32);
            return Some(DecodedPointer {
                source,
                button,
                phase,
                sample,
            });
        }
    }

    Some(DecodedPointer {
        source,
        button: PenButton::Primary,
        phase,
        sample: PointSample::new(nx, ny, 0.5, timestamp_us),
    })
}
