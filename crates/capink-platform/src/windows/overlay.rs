use super::monitors::enumerate_monitors;
use super::pen_input::decode_wm_pointer;
use super::toolbar::ToolbarWindow;
use crate::{CaptureVisibility, PlatformError};
use capink_core::{CapInkEngine, MonitorRect, PenButton, PointSample, PointerPhase, PointerSource};
use capink_render::WindowsD2dSurface;
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::Instant;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DispatchMessageW, GWL_EXSTYLE,
    GWLP_USERDATA, GetClientRect, GetMessageW, GetWindowLongPtrW, HWND_TOPMOST, IDC_CROSS,
    LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, WM_CREATE, WM_DESTROY, WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_POINTERDOWN, WM_POINTERUP, WM_POINTERUPDATE, WNDCLASSW, WS_EX_NOACTIVATE,
    WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

/// Window message forwarded from OS to disallow touch flicks/hold-right-click during pen ink.
const WM_TABLET_QUERYSYSTEMGESTURESTATUS: u32 = 0x02CC;

struct OverlayState {
    engine: Arc<Mutex<CapInkEngine>>,
    monitor: MonitorRect,
    surface: Option<WindowsD2dSurface>,
    start_instant: Instant,
    mouse_down: bool,
    toolbar: Option<ToolbarWindow>,
}

pub struct OverlayHandle {
    pub hwnd: HWND,
}

impl OverlayHandle {
    pub fn set_click_through(&self, click_through: bool) {
        // SAFETY: Toggles WS_EX_TRANSPARENT on live overlay HWND without stealing focus.
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let next = if click_through {
                ex | (WS_EX_TRANSPARENT.0 as isize)
            } else {
                ex & !(WS_EX_TRANSPARENT.0 as isize)
            };
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, next);
            let _ = SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn set_cloaked(&self, hidden: bool) {
        let val: i32 = if hidden { 1 } else { 0 };
        // SAFETY: DWMWA_CLOAK hides/reveals the overlay instantly without white flash.
        unsafe {
            let _ = DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_CLOAK,
                (&val as *const i32).cast(),
                std::mem::size_of::<i32>() as u32,
            );
        }
    }
}

/// Launches the native Win32 GPU overlay + independent stealth Mini-Toolbar on the calling thread.
pub fn run_overlay_event_loop(engine: Arc<Mutex<CapInkEngine>>) -> Result<(), PlatformError> {
    let mons = enumerate_monitors();
    let primary = mons[0];
    engine.lock().set_monitor(primary);

    // SAFETY: Creating native Win32 window class and DirectComposition-backed overlay window.
    unsafe {
        let hinstance = GetModuleHandleW(None).map_err(|e| PlatformError::Os(e.to_string()))?;
        let class_name = w!("CapInkOverlayWindow");

        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinstance.into(),
            hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let state = Box::new(OverlayState {
            engine: Arc::clone(&engine),
            monitor: primary,
            surface: None,
            start_instant: Instant::now(),
            mouse_down: false,
            toolbar: None,
        });
        let state_ptr = Box::into_raw(state);

        let ex_style =
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;

        let hwnd = CreateWindowExW(
            ex_style,
            class_name,
            w!("CapInk Overlay"),
            WS_POPUP,
            (primary.x as f32 * primary.dpi_scale).round() as i32,
            (primary.y as f32 * primary.dpi_scale).round() as i32,
            primary.physical_width() as i32,
            primary.physical_height() as i32,
            None,
            None,
            Some(hinstance.into()),
            Some(state_ptr.cast()),
        )
        .map_err(|e| PlatformError::Os(e.to_string()))?;

        let toolbar = ToolbarWindow::create(
            hinstance.into(),
            Arc::clone(&engine),
            hwnd,
            CaptureVisibility::ExcludedFromCapture,
        )
        .ok();
        (*state_ptr).toolbar = toolbar;

        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Cleanup boxed state
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
        if !ptr.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
        }
    }

    Ok(())
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        // SAFETY: `lparam` points to `CREATESTRUCTW` whose `lpCreateParams` is `Box<OverlayState>`.
        unsafe {
            let cs = &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
            let ptr = cs.lpCreateParams as *mut OverlayState;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
            if !ptr.is_null() {
                let st = &mut *ptr;
                st.surface = WindowsD2dSurface::new(
                    hwnd,
                    st.monitor.physical_width(),
                    st.monitor.physical_height(),
                    st.monitor.dpi_scale,
                )
                .ok();
                if let Some(surface) = st.surface.as_mut() {
                    let mut eng = st.engine.lock();
                    let _ = surface.render_if_dirty(&mut eng);
                }
            }
        }
        return LRESULT(0);
    }

    // SAFETY: Reading state pointer stored in GWLP_USERDATA during WM_CREATE.
    let state_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState };
    if state_ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *state_ptr };

    match msg {
        WM_TABLET_QUERYSYSTEMGESTURESTATUS => {
            // Suppress Windows press-and-hold / flicks so pen strokes have zero artificial delay.
            LRESULT(0x0000_0001 | 0x0000_0100 | 0x0001_0000)
        }
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP => {
            let fallback_phase = match msg {
                WM_POINTERDOWN => PointerPhase::Down,
                WM_POINTERUP => PointerPhase::Up,
                _ => PointerPhase::Move,
            };
            let ts = st.start_instant.elapsed().as_micros() as u64;
            if let Some(decoded) =
                decode_wm_pointer(hwnd, st.monitor, wparam, lparam, ts, fallback_phase)
            {
                let mut eng = st.engine.lock();
                eng.handle_pointer(
                    decoded.source,
                    decoded.button,
                    decoded.phase,
                    decoded.sample,
                );
                if let Some(surface) = st.surface.as_mut() {
                    let _ = surface.render_if_dirty(&mut eng);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => {
            let phase = match msg {
                WM_LBUTTONDOWN => {
                    st.mouse_down = true;
                    PointerPhase::Down
                }
                WM_LBUTTONUP => {
                    st.mouse_down = false;
                    PointerPhase::Up
                }
                _ => {
                    if !st.mouse_down {
                        return LRESULT(0);
                    }
                    PointerPhase::Move
                }
            };
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let nx = (x / st.monitor.physical_width() as f32).clamp(0.0, 1.0);
            let ny = (y / st.monitor.physical_height() as f32).clamp(0.0, 1.0);
            let ts = st.start_instant.elapsed().as_micros() as u64;

            let mut eng = st.engine.lock();
            eng.handle_pointer(
                PointerSource::Mouse,
                PenButton::Primary,
                phase,
                PointSample::new(nx, ny, 0.5, ts),
            );
            if let Some(surface) = st.surface.as_mut() {
                let _ = surface.render_if_dirty(&mut eng);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam.0 & 0xFFFF) as u32).max(96) as f32 / 96.0;
            // SAFETY: `lparam` points to Windows-suggested RECT for the new DPI.
            let suggested = unsafe { &*(lparam.0 as *const windows::Win32::Foundation::RECT) };
            let phys_w = (suggested.right - suggested.left).max(1) as u32;
            let phys_h = (suggested.bottom - suggested.top).max(1) as u32;
            if let Ok(updated) = MonitorRect::new(
                st.monitor.id,
                suggested.left,
                suggested.top,
                ((phys_w as f32) / new_dpi).round().max(1.0) as u32,
                ((phys_h as f32) / new_dpi).round().max(1.0) as u32,
                new_dpi,
            ) {
                st.monitor = updated;
                let mut eng = st.engine.lock();
                eng.set_monitor(updated);
                if let Some(surface) = st.surface.as_mut() {
                    let _ = surface.resize(phys_w, phys_h, new_dpi);
                    let _ = surface.render_if_dirty(&mut eng);
                }
            }
            // SAFETY: Repositions overlay window without activation.
            unsafe {
                let mut rc = windows::Win32::Foundation::RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    phys_w as i32,
                    phys_h as i32,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: Terminating overlay message loop cleanly.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
