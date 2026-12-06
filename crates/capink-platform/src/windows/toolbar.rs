use crate::{CaptureVisibility, PlatformError};
use capink_core::{BoardMode, CapInkEngine, ColorRgba, ToolKind};
use parking_lot::Mutex;
use std::sync::Arc;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DEFAULT_GUI_FONT, DT_CENTER, DT_SINGLELINE, DT_VCENTER,
    DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect, GetStockObject, InvalidateRect,
    PAINTSTRUCT, ScreenToClient, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, GWLP_USERDATA, GetWindowLongPtrW, HTCAPTION,
    HWND_TOPMOST, IDC_HAND, LoadCursorW, MA_NOACTIVATE, PostMessageW, RegisterClassW,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow, WDA_EXCLUDEFROMCAPTURE,
    WDA_NONE, WM_APP, WM_CREATE, WM_DPICHANGED, WM_LBUTTONDOWN, WM_MOUSEACTIVATE, WM_NCDESTROY,
    WM_NCHITTEST, WM_PAINT, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

/// Window message sent from OS to suppress touch flicks/hold-right-click on toolbar.
const WM_TABLET_QUERYSYSTEMGESTURESTATUS: u32 = 0x02CC;

/// Shared custom messages posted from toolbar to `overlay_hwnd`.
pub(crate) const WM_APP_SYNC_AND_RENDER: u32 = WM_APP + 1;
pub(crate) const WM_APP_EXEC_ACTION: u32 = WM_APP + 2;

pub(crate) const EXEC_ACTION_TOGGLE_FREEZE_ZOOM: usize = 1;
pub(crate) const EXEC_ACTION_TOGGLE_OVERLAY: usize = 2;
pub(crate) const EXEC_ACTION_QUIT: usize = 3;

const BASE_GRIP_W: i32 = 24;
const BASE_BTN_W: i32 = 38;
const BASE_BTN_H: i32 = 36;
const ACTION_BUTTON_COUNT: i32 = 16;

struct ToolbarState {
    engine: Arc<Mutex<CapInkEngine>>,
    overlay_hwnd: HWND,
    visibility: CaptureVisibility,
    palette: Vec<ColorRgba>,
    dpi: u32,
}

pub struct ToolbarWindow {
    pub hwnd: HWND,
}

#[inline]
fn scale_px(dip: i32, dpi: u32) -> i32 {
    ((dip as f32) * (dpi.max(96) as f32 / 96.0))
        .round()
        .max(1.0) as i32
}

#[inline]
fn toolbar_dimensions(dpi: u32) -> (i32, i32, i32, i32) {
    let grip_w = scale_px(BASE_GRIP_W, dpi);
    let btn_w = scale_px(BASE_BTN_W, dpi);
    let btn_h = scale_px(BASE_BTN_H, dpi);
    let total_w = grip_w + ACTION_BUTTON_COUNT * btn_w;
    (grip_w, btn_w, btn_h, total_w)
}

#[inline]
fn color_to_colorref(c: ColorRgba) -> COLORREF {
    COLORREF(u32::from(c.r) | (u32::from(c.g) << 8) | (u32::from(c.b) << 16))
}

impl ToolbarWindow {
    pub fn create(
        hinstance: HINSTANCE,
        engine: Arc<Mutex<CapInkEngine>>,
        overlay_hwnd: HWND,
        visibility: CaptureVisibility,
    ) -> Result<Self, PlatformError> {
        Self::create_with_options(
            hinstance,
            engine,
            overlay_hwnd,
            visibility,
            ColorRgba::default_palette().to_vec(),
            32,
            32,
        )
    }

    pub fn create_with_options(
        hinstance: HINSTANCE,
        engine: Arc<Mutex<CapInkEngine>>,
        overlay_hwnd: HWND,
        visibility: CaptureVisibility,
        palette: Vec<ColorRgba>,
        origin_x: i32,
        origin_y: i32,
    ) -> Result<Self, PlatformError> {
        let palette = if palette.is_empty() {
            ColorRgba::default_palette().to_vec()
        } else {
            palette
        };

        // SAFETY: Creating independent floating owned toolbar window (`WS_EX_NOACTIVATE`) with capture exclusion.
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

            let initial_dpi = GetDpiForWindow(overlay_hwnd).max(96);
            let (_, _, btn_h, total_w) = toolbar_dimensions(initial_dpi);

            // Ownership (`Option<Box<ToolbarState>>`) guarantees zero leaks even if `CreateWindowExW` fails.
            let mut init_state = Some(Box::new(ToolbarState {
                engine,
                overlay_hwnd,
                visibility,
                palette,
                dpi: initial_dpi,
            }));

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name,
                w!("CapInk Toolbar"),
                WS_POPUP,
                origin_x,
                origin_y,
                total_w,
                btn_h,
                Some(overlay_hwnd), // Owner HWND ensures toolbar always stays above overlay in Z-order
                None,
                Some(hinstance),
                Some((&mut init_state as *mut Option<Box<ToolbarState>>).cast()),
            )
            .map_err(|e| PlatformError::Os(e.to_string()))?;

            let live_dpi = GetDpiForWindow(hwnd).max(96);
            if live_dpi != initial_dpi {
                let (_, _, h2, w2) = toolbar_dimensions(live_dpi);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    w2,
                    h2,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }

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

pub(crate) fn hit_test_button_index(x: i32, dpi: u32) -> i32 {
    let (grip_w, btn_w, _, _) = toolbar_dimensions(dpi);
    if x < grip_w {
        0
    } else {
        1 + ((x - grip_w) / btn_w).clamp(0, ACTION_BUTTON_COUNT - 1)
    }
}

unsafe extern "system" fn toolbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        // SAFETY: Moving boxed `ToolbarState` from `CREATESTRUCTW.lpCreateParams` into `GWLP_USERDATA`.
        unsafe {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            let init_ptr = cs.lpCreateParams as *mut Option<Box<ToolbarState>>;
            if !init_ptr.is_null()
                && let Some(mut boxed) = (*init_ptr).take()
            {
                let live_dpi = GetDpiForWindow(hwnd);
                if live_dpi >= 96 {
                    boxed.dpi = live_dpi;
                }
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(boxed) as isize);
            }
        }
        return LRESULT(0);
    }

    if msg == WM_NCDESTROY {
        // SAFETY: Reclaiming and dropping `ToolbarState` stored in `GWLP_USERDATA`.
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ToolbarState;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }

    // SAFETY: Retrieving valid `ToolbarState` pointer stored in `GWLP_USERDATA`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ToolbarState };
    if ptr.is_null() {
        // SAFETY: Forwarding messages before WM_CREATE / after WM_NCDESTROY to default Win32 proc.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` is uniquely owned by `hwnd` on the UI thread until `WM_NCDESTROY`.
    let st = unsafe { &mut *ptr };

    match msg {
        WM_TABLET_QUERYSYSTEMGESTURESTATUS => {
            // Suppress press-and-hold / flicks so stylus taps on toolbar buttons fire instantaneously.
            LRESULT(0x0000_0001 | 0x0000_0100 | 0x0001_0000)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_NCHITTEST => {
            let screen_x = (lparam.0 & 0xFFFF) as i16 as i32;
            let screen_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT {
                x: screen_x,
                y: screen_y,
            };
            // SAFETY: Converting screen hit-test coordinates to toolbar client space.
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            let (grip_w, _, btn_h, _) = toolbar_dimensions(st.dpi);
            if pt.x >= 0 && pt.x < grip_w && pt.y >= 0 && pt.y < btn_h {
                return LRESULT(HTCAPTION as isize);
            }
            // SAFETY: Forwarding non-grip hit-testing to default Win32 proc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam.0 & 0xFFFF) as u32).max(96);
            st.dpi = new_dpi;
            let (_, _, h, w) = toolbar_dimensions(new_dpi);
            // SAFETY: Resizing toolbar to match new monitor DPI without stealing activation.
            unsafe {
                let suggested = &*(lparam.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let idx = hit_test_button_index(x, st.dpi);
            // SAFETY: Querying instantaneous Shift state for Quit vs Hide toolbar action.
            let shift_held = unsafe {
                windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(
                    windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT.0 as i32,
                ) < 0
            };

            let mut post_exec: Option<usize> = None;
            {
                let mut eng = st.engine.lock();
                match idx {
                    1 => eng.active_tool = ToolKind::Pen,
                    2 => eng.active_tool = ToolKind::Highlighter,
                    3 => eng.active_tool = ToolKind::EraserStroke,
                    4 => eng.active_tool = ToolKind::Arrow,
                    5 => eng.active_tool = ToolKind::Rect,
                    6 => eng.active_tool = ToolKind::TextBlock,
                    7 => eng.active_tool = ToolKind::StepBadge,
                    8 => eng.active_tool = ToolKind::Laser,
                    9 => {
                        let next = match eng.doc.mode {
                            BoardMode::Transparent => BoardMode::Whiteboard,
                            BoardMode::Whiteboard => BoardMode::Blackboard,
                            BoardMode::Blackboard | BoardMode::FrozenScreen => {
                                BoardMode::Transparent
                            }
                        };
                        eng.set_board_mode(next);
                    }
                    10 => {
                        post_exec = Some(EXEC_ACTION_TOGGLE_FREEZE_ZOOM);
                    }
                    11 => {
                        let pos = st
                            .palette
                            .iter()
                            .position(|&c| c == eng.active_color)
                            .unwrap_or(0);
                        eng.active_color = st.palette[(pos + 1) % st.palette.len()];
                    }
                    12 => {
                        let _ = eng.undo();
                    }
                    13 => {
                        eng.clear();
                    }
                    14 => {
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
                    15 => {
                        eng.click_through = !eng.click_through;
                    }
                    16 => {
                        post_exec = Some(if shift_held {
                            EXEC_ACTION_QUIT
                        } else {
                            EXEC_ACTION_TOGGLE_OVERLAY
                        });
                    }
                    _ => {}
                }
            }

            // SAFETY: Posting sync/action messages to overlay and repainting toolbar without activation.
            unsafe {
                if let Some(action) = post_exec {
                    let _ = PostMessageW(
                        Some(st.overlay_hwnd),
                        WM_APP_EXEC_ACTION,
                        WPARAM(action),
                        LPARAM(0),
                    );
                } else {
                    let _ = PostMessageW(
                        Some(st.overlay_hwnd),
                        WM_APP_SYNC_AND_RENDER,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            paint_toolbar(hwnd, st);
            LRESULT(0)
        }
        // SAFETY: Forwarding unhandled toolbar messages to default Win32 proc.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn paint_toolbar(hwnd: HWND, st: &mut ToolbarState) {
    let (active_tool, active_color, board_mode, click_through, frozen, excluded) = {
        let eng = st.engine.lock();
        st.visibility = if eng.toolbar_excluded_from_capture {
            CaptureVisibility::ExcludedFromCapture
        } else {
            CaptureVisibility::VisibleInCapture
        };
        (
            eng.active_tool,
            eng.active_color,
            eng.doc.mode,
            eng.click_through,
            eng.frozen_frame.is_some() || eng.zoom_scale > 1.05,
            eng.toolbar_excluded_from_capture,
        )
    };

    let brd_label = match board_mode {
        BoardMode::Transparent | BoardMode::FrozenScreen => "Brd",
        BoardMode::Whiteboard => "Wht",
        BoardMode::Blackboard => "Blk",
    };

    let labels: [&str; 17] = [
        "::", "Pen", "Hi", "Ers", "Arr", "Rect", "Txt", "123", "Las", brd_label, "Frz", "Col",
        "Undo", "Clr", "Eye", "Clk", "X",
    ];

    let (grip_w, btn_w, btn_h, total_w) = toolbar_dimensions(st.dpi);

    // SAFETY: Painting DPI-scaled Win32 GDI toolbar with active highlights, color swatch, and restored stock font.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);

        let bg_brush = CreateSolidBrush(COLORREF(0x001E_1814));
        let active_brush = CreateSolidBrush(COLORREF(0x00FF_7C4F));
        let toggle_brush = CreateSolidBrush(COLORREF(0x005A_4432));
        let white_board_brush = CreateSolidBrush(COLORREF(0x00F0_E8E2));
        let border_brush = CreateSolidBrush(COLORREF(0x0046_3930));
        let danger_brush = CreateSolidBrush(COLORREF(0x004A_3558));

        let full = RECT {
            left: 0,
            top: 0,
            right: total_w,
            bottom: btn_h,
        };
        FillRect(hdc, &full, bg_brush);

        let font = GetStockObject(DEFAULT_GUI_FONT);
        let prev_obj = SelectObject(hdc, font);
        let _ = SetBkMode(hdc, TRANSPARENT);

        for (i, label) in labels.iter().enumerate() {
            let (left, right) = if i == 0 {
                (0, grip_w)
            } else {
                let l = grip_w + ((i as i32 - 1) * btn_w);
                (l, l + btn_w)
            };

            let mut cell = RECT {
                left: left + 2,
                top: 2,
                right: right - 2,
                bottom: btn_h - 2,
            };

            let is_active_tool = matches!(
                (i, active_tool),
                (1, ToolKind::Pen)
                    | (2, ToolKind::Highlighter)
                    | (3, ToolKind::EraserStroke | ToolKind::EraserArea)
                    | (4, ToolKind::Arrow)
                    | (5, ToolKind::Rect)
                    | (6, ToolKind::TextBlock)
                    | (7, ToolKind::StepBadge)
                    | (8, ToolKind::Laser)
            );

            let mut text_color = COLORREF(0x00FF_FAFC);
            if is_active_tool {
                FillRect(hdc, &cell, active_brush);
            } else if i == 9 && board_mode == BoardMode::Whiteboard {
                FillRect(hdc, &cell, white_board_brush);
                text_color = COLORREF(0x0027_1811);
            } else if (i == 9 && board_mode == BoardMode::Blackboard)
                || (i == 10 && frozen)
                || (i == 14 && excluded)
                || (i == 15 && click_through)
            {
                FillRect(hdc, &cell, toggle_brush);
            } else if i == 16 {
                FillRect(hdc, &cell, danger_brush);
            }

            if i == 11 {
                // Paint active color swatch bar inside the `Col` button
                let swatch_h = scale_px(6, st.dpi);
                let swatch_rect = RECT {
                    left: cell.left + 4,
                    top: cell.bottom - swatch_h - 2,
                    right: cell.right - 4,
                    bottom: cell.bottom - 2,
                };
                let swatch_brush = CreateSolidBrush(color_to_colorref(active_color));
                FillRect(hdc, &swatch_rect, swatch_brush);
                let _ = DeleteObject(swatch_brush.into());
                FrameRect(hdc, &swatch_rect, border_brush);
                cell.bottom -= swatch_h + 2;
            }

            if i > 0 {
                let div = RECT {
                    left,
                    top: 5,
                    right: left + 1,
                    bottom: btn_h - 5,
                };
                FillRect(hdc, &div, border_brush);
            }

            let _ = SetTextColor(hdc, text_color);
            let mut wide: Vec<u16> = label.encode_utf16().collect();
            let _ = DrawTextW(
                hdc,
                &mut wide,
                &mut cell,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }

        FrameRect(hdc, &full, border_brush);
        let _ = SelectObject(hdc, prev_obj);
        let _ = DeleteObject(bg_brush.into());
        let _ = DeleteObject(active_brush.into());
        let _ = DeleteObject(toggle_brush.into());
        let _ = DeleteObject(white_board_brush.into());
        let _ = DeleteObject(border_brush.into());
        let _ = DeleteObject(danger_brush.into());

        let _ = EndPaint(hwnd, &ps);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_to_colorref_packs_bgr_bytes() {
        assert_eq!(
            color_to_colorref(ColorRgba::new(0x12, 0x34, 0x56, 0xFF)),
            COLORREF(0x0056_3412)
        );
        assert_eq!(
            color_to_colorref(ColorRgba::new(0xFF, 0x00, 0x80, 0x40)),
            COLORREF(0x0080_00FF)
        );
    }

    #[test]
    fn toolbar_dpi_scaling_and_button_hit_testing_align() {
        for dpi in [0u32, 72, 96, 120, 144, 192, 384] {
            let (grip_w, btn_w, btn_h, total_w) = toolbar_dimensions(dpi);
            assert!(grip_w > 0);
            assert!(btn_w > 0);
            assert!(btn_h > 0);
            assert_eq!(total_w, grip_w + ACTION_BUTTON_COUNT * btn_w);

            for x in -5..=(total_w + 50) {
                let idx = hit_test_button_index(x, dpi);
                let expected = if x < grip_w {
                    0
                } else {
                    1 + ((x - grip_w) / btn_w).clamp(0, ACTION_BUTTON_COUNT - 1)
                };
                assert_eq!(idx, expected, "mismatch at x={x}, dpi={dpi}");
            }
        }
    }
}
