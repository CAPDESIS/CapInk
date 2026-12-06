use crate::{CaptureVisibility, PlatformError};
use capink_core::{BoardMode, CapInkEngine, ColorRgba, ToolKind};
use parking_lot::Mutex;
use std::sync::Arc;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetStockObject, InvalidateRect,
    PAINTSTRUCT, SetBkMode, SetTextColor, TRANSPARENT, TextOutW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GWLP_USERDATA, GetWindowLongPtrW, HWND_TOPMOST, IDC_HAND,
    LoadCursorW, RegisterClassW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow, WDA_EXCLUDEFROMCAPTURE,
    WDA_NONE, WM_CREATE, WM_LBUTTONDOWN, WM_PAINT, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

struct ToolbarState {
    engine: Arc<Mutex<CapInkEngine>>,
    overlay_hwnd: HWND,
    visibility: CaptureVisibility,
}

pub struct ToolbarWindow {
    pub hwnd: HWND,
}

const BUTTON_COUNT: i32 = 9;
const BTN_W: i32 = 44;
const BTN_H: i32 = 38;

impl ToolbarWindow {
    pub fn create(
        hinstance: HINSTANCE,
        engine: Arc<Mutex<CapInkEngine>>,
        overlay_hwnd: HWND,
        visibility: CaptureVisibility,
    ) -> Result<Self, PlatformError> {
        // SAFETY: Creating independent floating toolbar window (`WS_EX_NOACTIVATE`) with capture exclusion.
        unsafe {
            let class_name = w!("CapInkStealthToolbar");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(toolbar_wnd_proc),
                hInstance: hinstance,
                hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let state_ptr = Box::into_raw(Box::new(ToolbarState {
                engine,
                overlay_hwnd,
                visibility,
            }));

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name,
                w!("CapInk Toolbar"),
                WS_POPUP,
                32,
                32,
                BUTTON_COUNT * BTN_W,
                BTN_H,
                None,
                None,
                Some(hinstance),
                Some(state_ptr.cast()),
            )
            .map_err(|e| PlatformError::Os(e.to_string()))?;

            apply_capture_visibility(hwnd, visibility);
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
            Ok(Self { hwnd })
        }
    }
}

pub fn apply_capture_visibility(hwnd: HWND, visibility: CaptureVisibility) {
    let flag = match visibility {
        CaptureVisibility::ExcludedFromCapture => WDA_EXCLUDEFROMCAPTURE,
        CaptureVisibility::VisibleInCapture => WDA_NONE,
    };
    // SAFETY: `SetWindowDisplayAffinity` hides or shows the toolbar in OBS/Zoom/Teams captures.
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd, flag);
    }
}

unsafe extern "system" fn toolbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        // SAFETY: Storing boxed `ToolbarState` pointer from `CREATESTRUCTW`.
        unsafe {
            let cs = &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::CREATESTRUCTW);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        }
        return LRESULT(0);
    }

    // SAFETY: Retrieving valid `ToolbarState` pointer stored in GWLP_USERDATA.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ToolbarState };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let st = unsafe { &mut *ptr };

    match msg {
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let idx = (x / BTN_W).clamp(0, BUTTON_COUNT - 1);
            {
                let mut eng = st.engine.lock();
                match idx {
                    0 => eng.active_tool = ToolKind::Pen,
                    1 => eng.active_tool = ToolKind::Highlighter,
                    2 => eng.active_tool = ToolKind::EraserStroke,
                    3 => eng.active_tool = ToolKind::Arrow,
                    4 => eng.active_tool = ToolKind::Laser,
                    5 => {
                        let next = match eng.doc.mode {
                            BoardMode::Blackboard => BoardMode::Transparent,
                            _ => BoardMode::Blackboard,
                        };
                        eng.set_board_mode(next);
                    }
                    6 => {
                        let palette = ColorRgba::default_palette();
                        let pos = palette
                            .iter()
                            .position(|&c| c == eng.active_color)
                            .unwrap_or(0);
                        eng.active_color = palette[(pos + 1) % palette.len()];
                    }
                    7 => {
                        eng.clear();
                    }
                    8 => {
                        st.visibility = match st.visibility {
                            CaptureVisibility::ExcludedFromCapture => {
                                CaptureVisibility::VisibleInCapture
                            }
                            CaptureVisibility::VisibleInCapture => {
                                CaptureVisibility::ExcludedFromCapture
                            }
                        };
                        eng.toolbar_excluded_from_capture =
                            matches!(st.visibility, CaptureVisibility::ExcludedFromCapture);
                        apply_capture_visibility(hwnd, st.visibility);
                    }
                    _ => {}
                }
            }
            // SAFETY: Request repaint of toolbar and overlay without activating either window.
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
                let _ = InvalidateRect(Some(st.overlay_hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let labels = ["Pen", "Hi", "Ers", "Arr", "Las", "Blk", "Col", "Clr", "Eye"];
            // SAFETY: Painting crisp minimal dark toolbar buttons using Win32 GDI.
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let bg = CreateSolidBrush(COLORREF(0x001E_1814));
                let full = RECT {
                    left: 0,
                    top: 0,
                    right: BUTTON_COUNT * BTN_W,
                    bottom: BTN_H,
                };
                FillRect(hdc, &full, bg);
                let _ = DeleteObject(bg.into());

                let _ = SetBkMode(hdc, TRANSPARENT);
                let _ = SetTextColor(hdc, COLORREF(0x00FF_FAFC));
                let _ = GetStockObject(windows::Win32::Graphics::Gdi::DEFAULT_GUI_FONT);

                for (i, label) in labels.iter().enumerate() {
                    let wide: Vec<u16> = label.encode_utf16().collect();
                    let _ = TextOutW(hdc, (i as i32) * BTN_W + 8, 11, &wide);
                }

                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
