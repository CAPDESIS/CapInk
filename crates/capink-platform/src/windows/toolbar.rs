use crate::{CaptureVisibility, PlatformError};
use capink_core::toolbar::{
    COL_ACTIVE_COBALT, COL_BLACKBOARD_BG, COL_BORDER_SLATE, COL_CLICK_SKY, COL_CLOSE_ROSE,
    COL_DIVIDER, COL_FG_BRIGHT, COL_FG_ICON, COL_FG_MUTED, COL_FREEZE_AMBER, COL_HOVER_GLASS,
    COL_OBSIDIAN_BG, COL_STEALTH_EMERALD, COL_WHITE, COL_WHITEBOARD_BG,
};
pub use capink_core::toolbar::{
    ToolbarAnimState, ToolbarSlot, build_slots, button_tooltip_for_slot,
    compute_toolbar_origin_for_dims, compute_toolbar_origin_in_rect, effective_scale,
    hit_test_slot_index, is_divider_before, is_tool_slot, item_matches_tool, lerp_color,
    scale_px_with, slot_bounds_px, slot_left_px, tool_slot_index, toolbar_dimensions_for,
    toolbar_dimensions_for_scale,
};
use capink_core::{
    AppConfig, BoardMode, CapInkEngine, ColorRgba, HostEffect, HotkeyProfile, KeyboardLayout,
    MonitorRect, ToolKind, ToolbarConfig, ToolbarItem, ToolbarPosition, apply_toolbar_item,
};
use parking_lot::Mutex;
use std::cell::RefCell;
use std::mem::size_of;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use windows::Win32::Foundation::{
    COLORREF, D2DERR_RECREATE_TARGET, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID, D2D1_ELLIPSE,
    D2D1_FACTORY_OPTIONS, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_LINE_JOIN_ROUND, D2D1_PRESENT_OPTIONS_NONE, D2D1_QUADRATIC_BEZIER_SEGMENT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget,
    ID2D1PathGeometry, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_GUI_FONT,
    DEFAULT_PITCH, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW,
    EndPaint, FF_DONTCARE, FW_NORMAL, FillRect, FrameRect, GetDC, GetStockObject,
    GetTextExtentPoint32W, HFONT, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, ReleaseDC,
    SRCCOPY, ScreenToClient, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT,
    TrackMouseEvent, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, GWL_EXSTYLE, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW, GetWindowRect,
    HTCAPTION, HWND_TOPMOST, IDC_HAND, IDC_SIZEALL, KillTimer, LWA_ALPHA, LoadCursorW,
    MA_NOACTIVATE, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, PostMessageW,
    RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SetCursor, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer,
    SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_APP,
    WM_CAPTURECHANGED, WM_CREATE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_EXITSIZEMOVE,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST,
    WM_NCMOUSEMOVE, WM_NULL, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SHOWWINDOW, WM_TIMER,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP,
};
use windows::core::w;
use windows_numerics::{Matrix3x2, Vector2};

/// Window message sent from OS to suppress touch flicks/hold-right-click on toolbar.
const WM_TABLET_QUERYSYSTEMGESTURESTATUS: u32 = 0x02CC;
/// Win32 non-client mouse leave notification (`WinUser.h`).
const WM_NCMOUSELEAVE: u32 = 0x02A2;
/// Win32 non-client right mouse button release (`WinUser.h`).
const WM_NCRBUTTONUP: u32 = 0x00A5;

/// Shared custom messages posted between toolbar and `overlay_hwnd`.
pub(crate) const WM_APP_SYNC_AND_RENDER: u32 = WM_APP + 1;
pub(crate) const WM_APP_EXEC_ACTION: u32 = WM_APP + 2;
pub(crate) const WM_APP_SET_TOOLBAR_MONITOR: u32 = WM_APP + 3;
pub(crate) const WM_APP_SET_CAPTURE_VISIBILITY: u32 = WM_APP + 5;

pub const EXEC_ACTION_TOGGLE_FREEZE_ZOOM: usize = 1;
pub const EXEC_ACTION_TOGGLE_OVERLAY: usize = 2;
pub const EXEC_ACTION_QUIT: usize = 3;

const TIMER_TOOLBAR_ANIM: usize = 1;
const ANIM_TIMER_MS: u32 = 16;

// Right-click menu command IDs
const IDM_TB_COMPACT: usize = 5001;
const IDM_TB_STEALTH: usize = 5002;
const IDM_TB_SCALE_80: usize = 5010;
const IDM_TB_SCALE_100: usize = 5011;
const IDM_TB_SCALE_125: usize = 5012;
const IDM_TB_SCALE_150: usize = 5013;
const IDM_TB_POS_BOTTOM_CENTER: usize = 5020;
const IDM_TB_POS_TOP_CENTER: usize = 5021;
const IDM_TB_POS_TOP_RIGHT: usize = 5022;
const IDM_TB_POS_BOTTOM_RIGHT: usize = 5023;
const IDM_TB_RESET: usize = 5030;
const IDM_TB_QUIT: usize = 5031;

struct CachedIconGeometries {
    pen_nib: Option<ID2D1PathGeometry>,
    highlighter_body: Option<ID2D1PathGeometry>,
    eraser_block: Option<ID2D1PathGeometry>,
    arrow_head: Option<ID2D1PathGeometry>,
    undo_arc: Option<ID2D1PathGeometry>,
    undo_head: Option<ID2D1PathGeometry>,
    redo_arc: Option<ID2D1PathGeometry>,
    redo_head: Option<ID2D1PathGeometry>,
    trash_handle: Option<ID2D1PathGeometry>,
    trash_body: Option<ID2D1PathGeometry>,
    eye_almond: Option<ID2D1PathGeometry>,
    cursor_arrow: Option<ID2D1PathGeometry>,
    chevron_expand: Option<ID2D1PathGeometry>,
    chevron_collapse: Option<ID2D1PathGeometry>,
}

impl CachedIconGeometries {
    fn build(factory: &ID2D1Factory) -> Self {
        let v = |x: f32, y: f32| Vector2 { X: x, Y: y };
        // SAFETY: Building unit-DIP path geometries centered at `(0, 0)` once per D2D1Factory.
        unsafe {
            Self {
                pen_nib: build_polygon_geometry(
                    factory,
                    &[
                        v(-6.0, 6.0),
                        v(-4.5, 1.5),
                        v(3.5, -6.5),
                        v(6.5, -3.5),
                        v(-1.5, 4.5),
                    ],
                    true,
                ),
                highlighter_body: build_polygon_geometry(
                    factory,
                    &[
                        v(-5.5, 4.0),
                        v(-3.5, 0.5),
                        v(3.0, -6.0),
                        v(6.5, -2.5),
                        v(0.0, 4.0),
                    ],
                    true,
                ),
                eraser_block: build_polygon_geometry(
                    factory,
                    &[v(-6.0, 2.2), v(-1.0, -5.0), v(6.0, -1.5), v(1.0, 5.7)],
                    true,
                ),
                arrow_head: build_polygon_geometry(
                    factory,
                    &[v(0.5, -5.5), v(5.5, -5.5), v(5.5, -0.5)],
                    false,
                ),
                undo_arc: build_undo_arc_geometry(factory, false),
                undo_head: build_polygon_geometry(
                    factory,
                    &[v(-6.2, -5.2), v(-6.0, -1.2), v(-2.0, -1.0)],
                    false,
                ),
                redo_arc: build_undo_arc_geometry(factory, true),
                redo_head: build_polygon_geometry(
                    factory,
                    &[v(6.2, -5.2), v(6.0, -1.2), v(2.0, -1.0)],
                    false,
                ),
                trash_handle: build_polygon_geometry(
                    factory,
                    &[v(-2.2, -4.0), v(-2.2, -6.2), v(2.2, -6.2), v(2.2, -4.0)],
                    false,
                ),
                trash_body: build_polygon_geometry(
                    factory,
                    &[v(-4.2, -4.0), v(-3.3, 6.0), v(3.3, 6.0), v(4.2, -4.0)],
                    false,
                ),
                eye_almond: build_eye_geometry(factory),
                cursor_arrow: build_polygon_geometry(
                    factory,
                    &[
                        v(-4.0, -6.2),
                        v(-4.0, 5.2),
                        v(-1.0, 2.4),
                        v(1.6, 6.4),
                        v(3.4, 5.5),
                        v(0.9, 1.5),
                        v(5.0, 1.1),
                    ],
                    true,
                ),
                chevron_expand: build_double_chevron_geometry(factory, false),
                chevron_collapse: build_double_chevron_geometry(factory, true),
            }
        }
    }
}

struct TooltipState {
    text: String,
    font: Option<HFONT>,
    font_height: i32,
}

impl Drop for TooltipState {
    fn drop(&mut self) {
        if let Some(hfont) = self.font.take() {
            // SAFETY: Destroying owned GDI HFONT created via `CreateFontW`.
            unsafe {
                let _ = DeleteObject(hfont.into());
            }
        }
    }
}

fn create_tooltip_font(scale: f32) -> (Option<HFONT>, i32) {
    let height = -((12.0 * scale).round().max(10.0) as i32);
    // SAFETY: Creating a DPI-scaled `"Segoe UI"` GDI logical font for tooltip measurement and rendering.
    let hfont = unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            u32::from(DEFAULT_PITCH.0) | u32::from(FF_DONTCARE.0),
            w!("Segoe UI"),
        )
    };
    if hfont.is_invalid() {
        (None, 0)
    } else {
        (Some(hfont), height)
    }
}

struct ToolbarState {
    engine: Arc<Mutex<CapInkEngine>>,
    overlay_hwnd: HWND,
    monitor: MonitorRect,
    pending_monitor: Arc<Mutex<Option<MonitorRect>>>,
    config: ToolbarConfig,
    config_path: Option<PathBuf>,
    hotkeys: HotkeyProfile,
    slots: Vec<ToolbarSlot>,
    visibility: CaptureVisibility,
    palette: Vec<ColorRgba>,
    dpi: u32,
    anim: ToolbarAnimState,
    timer_active: bool,
    tracking_mouse_leave: bool,
    tracking_nc_mouse_leave: bool,
    press_anchor_idx: Option<usize>,
    tooltip_hwnd: Option<HWND>,
    tooltip_slot: Option<usize>,
    d2d_factory: Option<ID2D1Factory>,
    d2d_target: Option<ID2D1HwndRenderTarget>,
    d2d_brush: Option<ID2D1SolidColorBrush>,
    round_stroke: Option<ID2D1StrokeStyle>,
    cached_icons: Option<CachedIconGeometries>,
}

#[derive(Clone)]
pub struct ToolbarWindow {
    pub hwnd: HWND,
    pending_monitor: Arc<Mutex<Option<MonitorRect>>>,
}

#[inline]
fn is_toolbar_alive(hwnd: HWND) -> bool {
    // SAFETY: Non-zero `GWLP_USERDATA` indicates `ToolbarState` has not yet been reclaimed in `WM_NCDESTROY`.
    unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0 }
}

/// Clones the `Rc<RefCell<ToolbarState>>` stored in `GWLP_USERDATA` without taking ownership.
///
/// # Safety
/// Caller must invoke on the UI thread with a valid toolbar `hwnd`.
unsafe fn clone_toolbar_rc(hwnd: HWND) -> Option<Rc<RefCell<ToolbarState>>> {
    // SAFETY: `GWLP_USERDATA` holds `Rc::into_raw` until `WM_NCDESTROY` reclaims and zeroes it.
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<ToolbarState>;
        if ptr.is_null() {
            return None;
        }
        Rc::increment_strong_count(ptr);
        Some(Rc::from_raw(ptr))
    }
}

fn apply_toolbar_opacity(hwnd: HWND, opacity: f32) {
    let clamped = if opacity.is_finite() {
        opacity.clamp(0.2, 1.0)
    } else {
        1.0
    };
    // SAFETY: Applying `WS_EX_LAYERED` + `LWA_ALPHA` on the toolbar HWND (HwndRenderTarget/GDI, not DirectComposition).
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if clamped < 0.999 {
            let layered = ex | (WS_EX_LAYERED.0 as isize);
            if layered != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, layered);
            }
            let alpha = (clamped * 255.0).round().clamp(51.0, 255.0) as u8;
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
        } else if (ex & (WS_EX_LAYERED.0 as isize)) != 0 {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex & !(WS_EX_LAYERED.0 as isize));
        }
    }
}

#[inline]
fn color_to_colorref(c: ColorRgba) -> COLORREF {
    COLORREF(u32::from(c.r) | (u32::from(c.g) << 8) | (u32::from(c.b) << 16))
}

#[inline]
fn d2d_color(c: ColorRgba, alpha_mul: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(c.r) / 255.0,
        g: f32::from(c.g) / 255.0,
        b: f32::from(c.b) / 255.0,
        a: (f32::from(c.a) / 255.0) * alpha_mul.clamp(0.0, 1.0),
    }
}

fn apply_rounded_corners(hwnd: HWND) {
    let pref = DWMWCP_ROUND;
    // SAFETY: Enabling Windows 11 rounded corners when supported; safely ignored on Windows 10.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&pref as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
    }
}

fn create_d2d_factory_and_stroke() -> (Option<ID2D1Factory>, Option<ID2D1StrokeStyle>) {
    // SAFETY: Creating single-threaded Direct2D factory and round-cap/join stroke style.
    unsafe {
        let factory: Option<ID2D1Factory> = D2D1CreateFactory(
            D2D1_FACTORY_TYPE_SINGLE_THREADED,
            Some(&D2D1_FACTORY_OPTIONS::default()),
        )
        .ok();
        let stroke = factory.as_ref().and_then(|f| {
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 4.0,
                dashStyle: D2D1_DASH_STYLE_SOLID,
                dashOffset: 0.0,
            };
            f.CreateStrokeStyle(&props, None).ok()
        });
        (factory, stroke)
    }
}

fn create_tooltip_window(
    hinstance: HINSTANCE,
    owner: HWND,
    visibility: CaptureVisibility,
) -> Option<HWND> {
    // SAFETY: Creating owned floating non-activating tooltip HWND with click-through and capture affinity.
    unsafe {
        let class_name = w!("CapInkToolbarTooltip");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(tooltip_wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let (font, font_height) = create_tooltip_font(1.0);
        let mut init_state = Some(Box::new(TooltipState {
            text: String::new(),
            font,
            font_height,
        }));

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            class_name,
            w!("CapInk Tooltip"),
            WS_POPUP,
            0,
            0,
            100,
            24,
            Some(owner),
            None,
            Some(hinstance),
            Some((&mut init_state as *mut Option<Box<TooltipState>>).cast()),
        )
        .ok()?;

        apply_rounded_corners(hwnd);
        apply_capture_visibility(hwnd, visibility);
        Some(hwnd)
    }
}

unsafe extern "system" fn tooltip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        // SAFETY: Moving boxed `TooltipState` from `CREATESTRUCTW.lpCreateParams` into `GWLP_USERDATA`.
        unsafe {
            if lparam.0 != 0 && GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 0 {
                let cs = &*(lparam.0 as *const CREATESTRUCTW);
                let init_ptr = cs.lpCreateParams as *mut Option<Box<TooltipState>>;
                if !init_ptr.is_null()
                    && let Some(boxed) = (*init_ptr).take()
                {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(boxed) as isize);
                }
            }
        }
        return LRESULT(0);
    }

    if msg == WM_NCDESTROY {
        // SAFETY: Reclaiming and dropping `TooltipState` stored in `GWLP_USERDATA`.
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TooltipState;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }

    // SAFETY: Reading live `TooltipState` pointer stored in `GWLP_USERDATA`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TooltipState };
    if ptr.is_null() {
        // SAFETY: Forwarding messages before WM_CREATE / after WM_NCDESTROY to default Win32 proc.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` is uniquely owned by `hwnd` on the UI thread until `WM_NCDESTROY`.
    let st = unsafe { &mut *ptr };

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_PAINT => {
            // SAFETY: Double-buffered GDI paint for crisp tooltip pill.
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                if GetWindowRect(hwnd, &mut rc).is_ok() {
                    let w = (rc.right - rc.left).max(1);
                    let h = (rc.bottom - rc.top).max(1);
                    let mem_dc = CreateCompatibleDC(Some(hdc));
                    let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
                    let prev_bmp = SelectObject(mem_dc, mem_bmp.into());

                    let bg_brush = CreateSolidBrush(color_to_colorref(COL_OBSIDIAN_BG));
                    let border_brush = CreateSolidBrush(color_to_colorref(COL_BORDER_SLATE));
                    let mut full = RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    };
                    FillRect(mem_dc, &full, bg_brush);
                    FrameRect(mem_dc, &full, border_brush);

                    let font = st
                        .font
                        .map(Into::into)
                        .unwrap_or_else(|| GetStockObject(DEFAULT_GUI_FONT));
                    let prev_font = SelectObject(mem_dc, font);
                    let _ = SetBkMode(mem_dc, TRANSPARENT);
                    let _ = SetTextColor(mem_dc, color_to_colorref(COL_FG_BRIGHT));
                    let mut wide: Vec<u16> = st.text.encode_utf16().collect();
                    let _ = DrawTextW(
                        mem_dc,
                        &mut wide,
                        &mut full,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );

                    let _ = BitBlt(hdc, 0, 0, w, h, Some(mem_dc), 0, 0, SRCCOPY);
                    let _ = SelectObject(mem_dc, prev_font);
                    let _ = SelectObject(mem_dc, prev_bmp);
                    let _ = DeleteObject(mem_bmp.into());
                    let _ = DeleteDC(mem_dc);
                    let _ = DeleteObject(bg_brush.into());
                    let _ = DeleteObject(border_brush.into());
                }
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        // SAFETY: Forwarding unhandled messages to default Win32 proc.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn show_tooltip_for_slot(toolbar_hwnd: HWND, rc: &Rc<RefCell<ToolbarState>>, idx: usize) {
    let (tip_hwnd, label, slots_len, dpi, cfg_scale, monitor) = {
        let Ok(st) = rc.try_borrow() else {
            return;
        };
        let Some(tip_hwnd) = st.tooltip_hwnd else {
            return;
        };
        let Some(&slot) = st.slots.get(idx) else {
            return;
        };
        let label = button_tooltip_for_slot(slot, st.config.compact, Some(&st.hotkeys));
        (
            tip_hwnd,
            label,
            st.slots.len(),
            st.dpi,
            st.config.scale,
            st.monitor,
        )
    };

    if label.is_empty() {
        hide_tooltip(rc);
        return;
    }

    let (grip_w, btn_w, _, _) = toolbar_dimensions_for_scale(slots_len, dpi, cfg_scale);
    let (left_f, right_f) = slot_bounds_px(idx, grip_w, btn_w);
    let s = effective_scale(dpi, cfg_scale);
    let desired_font_height = -((12.0 * s).round().max(10.0) as i32);

    // SAFETY: Querying text metrics, positioning tooltip above/below hovered slot within monitor bounds.
    unsafe {
        let mut tb_rc = RECT::default();
        if GetWindowRect(toolbar_hwnd, &mut tb_rc).is_err() {
            return;
        }

        let ptr = GetWindowLongPtrW(tip_hwnd, GWLP_USERDATA) as *mut TooltipState;
        let tip_font = if !ptr.is_null() {
            let tip = &mut *ptr;
            if tip.font.is_none() || tip.font_height != desired_font_height {
                if let Some(old) = tip.font.take() {
                    let _ = DeleteObject(old.into());
                }
                let (new_font, new_h) = create_tooltip_font(s);
                tip.font = new_font;
                tip.font_height = new_h;
            }
            tip.text.clear();
            tip.text.push_str(&label);
            tip.font
        } else {
            None
        };

        let wide: Vec<u16> = label.encode_utf16().collect();
        let mut text_sz = SIZE { cx: 80, cy: 16 };
        let screen_dc = GetDC(None);
        if !screen_dc.is_invalid() {
            let font = tip_font
                .map(Into::into)
                .unwrap_or_else(|| GetStockObject(DEFAULT_GUI_FONT));
            let prev = SelectObject(screen_dc, font);
            let _ = GetTextExtentPoint32W(screen_dc, &wide, &mut text_sz);
            let _ = SelectObject(screen_dc, prev);
            ReleaseDC(None, screen_dc);
        }

        let pad_x = (12.0 * s).round() as i32;
        let pad_y = (8.0 * s).round() as i32;
        let tip_w = (text_sz.cx + pad_x * 2).max(40);
        let tip_h = (text_sz.cy + pad_y).max(20);
        let gap = (6.0 * s).round() as i32;

        let slot_cx = tb_rc.left + ((left_f + right_f) * 0.5).round() as i32;
        let mon_left = monitor.phys_x + 4;
        let mon_right = monitor.phys_x + (monitor.physical_width() as i32) - tip_w - 4;
        let tip_x = (slot_cx - tip_w / 2).clamp(mon_left, mon_right.max(mon_left));

        let mon_top = monitor.phys_y + 4;
        let mon_bottom = monitor.phys_y + (monitor.physical_height() as i32) - tip_h - 4;
        let above_y = tb_rc.top - tip_h - gap;
        let tip_y = if above_y >= mon_top {
            above_y
        } else {
            (tb_rc.bottom + gap).min(mon_bottom.max(mon_top))
        };

        let _ = SetWindowPos(
            tip_hwnd,
            Some(HWND_TOPMOST),
            tip_x,
            tip_y,
            tip_w,
            tip_h,
            SWP_NOACTIVATE,
        );
        let _ = ShowWindow(tip_hwnd, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(Some(tip_hwnd), None, false);
    }

    if is_toolbar_alive(toolbar_hwnd)
        && let Ok(mut st) = rc.try_borrow_mut()
    {
        st.tooltip_slot = Some(idx);
    }
}

fn hide_tooltip(rc: &Rc<RefCell<ToolbarState>>) {
    let tip_to_hide = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        if st.tooltip_slot.take().is_some() {
            st.tooltip_hwnd
        } else {
            None
        }
    };
    if let Some(tip_hwnd) = tip_to_hide {
        // SAFETY: Hiding tooltip window without activating it.
        unsafe {
            let _ = ShowWindow(tip_hwnd, SW_HIDE);
        }
    }
}

impl ToolbarWindow {
    pub fn create(
        hinstance: HINSTANCE,
        engine: Arc<Mutex<CapInkEngine>>,
        overlay_hwnd: HWND,
        visibility: CaptureVisibility,
    ) -> Result<Self, PlatformError> {
        let cfg = ToolbarConfig {
            excluded_from_capture: matches!(visibility, CaptureVisibility::ExcludedFromCapture),
            ..Default::default()
        };
        let fallback_mon = engine.lock().doc.monitor;
        Self::create_with_config(
            hinstance,
            engine,
            overlay_hwnd,
            fallback_mon,
            cfg,
            ColorRgba::default_palette().to_vec(),
            None,
            None,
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
        let cfg = ToolbarConfig {
            excluded_from_capture: matches!(visibility, CaptureVisibility::ExcludedFromCapture),
            ..Default::default()
        };
        let fallback_mon = engine.lock().doc.monitor;
        let tb = Self::create_with_config(
            hinstance,
            engine,
            overlay_hwnd,
            fallback_mon,
            cfg,
            palette,
            None,
            None,
        )?;
        // SAFETY: Honoring explicit caller origin `(origin_x, origin_y)` without changing size/activation.
        unsafe {
            let _ = SetWindowPos(
                tb.hwnd,
                None,
                origin_x,
                origin_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        Ok(tb)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_with_config(
        hinstance: HINSTANCE,
        engine: Arc<Mutex<CapInkEngine>>,
        overlay_hwnd: HWND,
        monitor: MonitorRect,
        mut toolbar_config: ToolbarConfig,
        palette: Vec<ColorRgba>,
        config_path: Option<PathBuf>,
        hotkeys: Option<&HotkeyProfile>,
    ) -> Result<Self, PlatformError> {
        toolbar_config.sanitize();
        let palette = if palette.is_empty() {
            ColorRgba::default_palette().to_vec()
        } else {
            palette
        };
        let visibility = if toolbar_config.excluded_from_capture {
            CaptureVisibility::ExcludedFromCapture
        } else {
            CaptureVisibility::VisibleInCapture
        };
        let toolbar_visible = toolbar_config.visible;
        let toolbar_opacity = toolbar_config.opacity;
        let slots = build_slots(&toolbar_config);
        let initial_tool = engine.lock().active_tool;
        let resolved_hotkeys = hotkeys
            .cloned()
            .unwrap_or_else(|| HotkeyProfile::default_for(KeyboardLayout::UsAnsi));
        let pending_monitor = Arc::new(Mutex::new(None));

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
            let (_, _, btn_h, total_w) =
                toolbar_dimensions_for_scale(slots.len(), initial_dpi, toolbar_config.scale);
            let (wx, wy, ww, wh) = super::monitors::work_rect_for_monitor(&monitor);
            let (origin_x, origin_y) = compute_toolbar_origin_in_rect(
                wx,
                wy,
                ww,
                wh,
                monitor.dpi_scale,
                toolbar_config.position,
                total_w,
                btn_h,
            );
            let (d2d_factory, round_stroke) = create_d2d_factory_and_stroke();
            let cached_icons = d2d_factory.as_ref().map(CachedIconGeometries::build);
            let anim =
                ToolbarAnimState::new(&slots, initial_tool, initial_dpi, toolbar_config.scale);

            // Ownership (`Option<Rc<RefCell<ToolbarState>>>`) guarantees zero leaks even if `CreateWindowExW` fails.
            let mut init_state = Some(Rc::new(RefCell::new(ToolbarState {
                engine,
                overlay_hwnd,
                monitor,
                pending_monitor: Arc::clone(&pending_monitor),
                config: toolbar_config,
                config_path,
                hotkeys: resolved_hotkeys,
                slots,
                visibility,
                palette,
                dpi: initial_dpi,
                anim,
                timer_active: false,
                tracking_mouse_leave: false,
                tracking_nc_mouse_leave: false,
                press_anchor_idx: None,
                tooltip_hwnd: None,
                tooltip_slot: None,
                d2d_factory,
                d2d_target: None,
                d2d_brush: None,
                round_stroke,
                cached_icons,
            })));

            let mut ex_style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            if toolbar_opacity < 0.999 {
                ex_style |= WS_EX_LAYERED;
            }

            let hwnd = CreateWindowExW(
                ex_style,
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
                Some((&mut init_state as *mut Option<Rc<RefCell<ToolbarState>>>).cast()),
            )
            .map_err(|e| PlatformError::Os(e.to_string()))?;

            apply_rounded_corners(hwnd);
            apply_capture_visibility(hwnd, visibility);
            apply_toolbar_opacity(hwnd, toolbar_opacity);

            let tip_hwnd = create_tooltip_window(hinstance, hwnd, visibility);
            if let Some(rc) = clone_toolbar_rc(hwnd) {
                let live_dpi = GetDpiForWindow(hwnd).max(96);
                let reposition = {
                    let Ok(mut st) = rc.try_borrow_mut() else {
                        return Ok(Self {
                            hwnd,
                            pending_monitor,
                        });
                    };
                    st.tooltip_hwnd = tip_hwnd;
                    if live_dpi != initial_dpi {
                        st.dpi = live_dpi;
                        let st_ref: &mut ToolbarState = &mut st;
                        let (_, _, h2, w2) = toolbar_dimensions_for_scale(
                            st_ref.slots.len(),
                            live_dpi,
                            st_ref.config.scale,
                        );
                        let (wx2, wy2, ww2, wh2) =
                            super::monitors::work_rect_for_monitor(&st_ref.monitor);
                        let (nx, ny) = compute_toolbar_origin_in_rect(
                            wx2,
                            wy2,
                            ww2,
                            wh2,
                            st_ref.monitor.dpi_scale,
                            st_ref.config.position,
                            w2,
                            h2,
                        );
                        st_ref
                            .anim
                            .sync_layout(&st_ref.slots, live_dpi, st_ref.config.scale);
                        Some((nx, ny, w2, h2))
                    } else {
                        None
                    }
                };
                if let Some((nx, ny, w2, h2)) = reposition {
                    let _ = SetWindowPos(hwnd, None, nx, ny, w2, h2, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            } else if let Some(tip) = tip_hwnd {
                let _ = DestroyWindow(tip);
            }

            if toolbar_visible {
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
            }
            Ok(Self {
                hwnd,
                pending_monitor,
            })
        }
    }

    /// Posts a capture visibility update so both the toolbar and its tooltip update on the UI thread.
    pub fn set_capture_visibility(&self, visibility: CaptureVisibility) {
        let flag = usize::from(matches!(visibility, CaptureVisibility::ExcludedFromCapture));
        // SAFETY: Posting capture-exclusion update to the toolbar UI thread.
        unsafe {
            if PostMessageW(
                Some(self.hwnd),
                WM_APP_SET_CAPTURE_VISIBILITY,
                WPARAM(flag),
                LPARAM(0),
            )
            .is_err()
            {
                apply_capture_visibility(self.hwnd, visibility);
            }
        }
    }

    /// Updates the toolbar's target monitor safely via the shared `pending_monitor` slot.
    pub fn reposition_to_monitor(&self, monitor: MonitorRect) {
        *self.pending_monitor.lock() = Some(monitor);
        // SAFETY: Notifying the toolbar HWND to take `pending_monitor` and reposition within work area.
        unsafe {
            let _ = PostMessageW(
                Some(self.hwnd),
                WM_APP_SET_TOOLBAR_MONITOR,
                WPARAM(0),
                LPARAM(0),
            );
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

fn sync_toolbar_timer(hwnd: HWND, rc: &Rc<RefCell<ToolbarState>>) {
    let timer_action = {
        let Ok(st) = rc.try_borrow() else {
            return;
        };
        let animating = st.anim.is_animating();
        if animating && !st.timer_active {
            Some(true)
        } else if !animating && st.timer_active {
            Some(false)
        } else {
            None
        }
    };
    let Some(start) = timer_action else {
        return;
    };
    if start {
        // SAFETY: Arming 60fps animation timer only while hover/press/slide transitions are active.
        unsafe {
            let _ = SetTimer(Some(hwnd), TIMER_TOOLBAR_ANIM, ANIM_TIMER_MS, None);
        }
    } else {
        // SAFETY: Killing animation timer immediately when settled for 0% idle CPU.
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_TOOLBAR_ANIM);
        }
    }
    if is_toolbar_alive(hwnd)
        && let Ok(mut st) = rc.try_borrow_mut()
    {
        st.timer_active = start;
    }
}

fn save_toolbar_config_snapshot(path: Option<&PathBuf>, tb_cfg: &ToolbarConfig) {
    let Some(path) = path else {
        return;
    };
    let mut cfg = AppConfig::load_or_default(path);
    cfg.toolbar = tb_cfg.clone();
    cfg.sanitize();
    let _ = cfg.save_atomic(path);
}

fn apply_toolbar_layout_change(hwnd: HWND, rc: &Rc<RefCell<ToolbarState>>) {
    let (visibility, tip_hwnd, monitor, pos, new_w, new_h, opacity) = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        st.config.sanitize();
        st.slots = build_slots(&st.config);
        st.visibility = if st.config.excluded_from_capture {
            CaptureVisibility::ExcludedFromCapture
        } else {
            CaptureVisibility::VisibleInCapture
        };
        let active_tool = {
            let mut eng = st.engine.lock();
            eng.toolbar_excluded_from_capture = st.config.excluded_from_capture;
            eng.active_tool
        };
        let st_ref: &mut ToolbarState = &mut st;
        st_ref
            .anim
            .reset_for_slots(&st_ref.slots, active_tool, st_ref.dpi, st_ref.config.scale);
        let (_, _, new_h, new_w) =
            toolbar_dimensions_for_scale(st.slots.len(), st.dpi, st.config.scale);
        (
            st.visibility,
            st.tooltip_hwnd,
            st.monitor,
            st.config.position,
            new_w,
            new_h,
            st.config.opacity,
        )
    };

    apply_capture_visibility(hwnd, visibility);
    if let Some(tip) = tip_hwnd {
        apply_capture_visibility(tip, visibility);
    }
    apply_toolbar_opacity(hwnd, opacity);

    let (wx, wy, ww, wh) = super::monitors::work_rect_for_monitor(&monitor);
    let (nx, ny) =
        compute_toolbar_origin_in_rect(wx, wy, ww, wh, monitor.dpi_scale, pos, new_w, new_h);

    // SAFETY: Resizing and repositioning toolbar HWND without holding a `RefCell` borrow.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            nx,
            ny,
            new_w,
            new_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    if !is_toolbar_alive(hwnd) {
        return;
    }

    if let Ok(mut st) = rc.try_borrow_mut()
        && let Some(rt) = st.d2d_target.as_ref()
    {
        let sz = D2D_SIZE_U {
            width: new_w.max(1) as u32,
            height: new_h.max(1) as u32,
        };
        // SAFETY: Resizing Direct2D render target to match new toolbar bounds.
        if unsafe { rt.Resize(&sz) }.is_err() {
            st.d2d_target = None;
            st.d2d_brush = None;
        }
    }

    // SAFETY: Requesting repaint after layout update.
    unsafe {
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    sync_toolbar_timer(hwnd, rc);
}

fn execute_slot_action(hwnd: HWND, rc: &Rc<RefCell<ToolbarState>>, idx: usize) {
    let slot_opt = {
        let Ok(st) = rc.try_borrow() else {
            return;
        };
        st.slots.get(idx).copied()
    };
    let Some(slot) = slot_opt else {
        return;
    };

    if matches!(slot, ToolbarSlot::ToggleCompact) {
        hide_tooltip(rc);
        if !is_toolbar_alive(hwnd) {
            return;
        }
        let save_data = {
            let Ok(mut st) = rc.try_borrow_mut() else {
                return;
            };
            st.config.compact = !st.config.compact;
            (st.config_path.clone(), st.config.clone())
        };
        apply_toolbar_layout_change(hwnd, rc);
        save_toolbar_config_snapshot(save_data.0.as_ref(), &save_data.1);
        return;
    }

    let ToolbarSlot::Item(item) = slot else {
        return;
    };

    // SAFETY: Querying instantaneous Shift state for Quit vs Hide toolbar action.
    let shift_held = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };

    let (overlay_hwnd, effect, stealth_update) = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        let (effect, active_tool_after, excluded_after) = {
            let mut eng = st.engine.lock();
            let eff = apply_toolbar_item(&mut eng, &st.palette, item, shift_held);
            (eff, eng.active_tool, eng.toolbar_excluded_from_capture)
        };
        let stealth_update = if matches!(item, ToolbarItem::StealthCapture) {
            st.config.excluded_from_capture = excluded_after;
            st.visibility = if excluded_after {
                CaptureVisibility::ExcludedFromCapture
            } else {
                CaptureVisibility::VisibleInCapture
            };
            Some((
                st.visibility,
                st.tooltip_hwnd,
                st.config_path.clone(),
                st.config.clone(),
            ))
        } else {
            None
        };
        let st_ref: &mut ToolbarState = &mut st;
        st_ref.anim.set_active_tool(
            &st_ref.slots,
            active_tool_after,
            st_ref.dpi,
            st_ref.config.scale,
        );
        (st_ref.overlay_hwnd, effect, stealth_update)
    };

    if let Some((vis, tip_hwnd, cfg_path, cfg_snap)) = stealth_update {
        apply_capture_visibility(hwnd, vis);
        if let Some(tip) = tip_hwnd {
            apply_capture_visibility(tip, vis);
        }
        save_toolbar_config_snapshot(cfg_path.as_ref(), &cfg_snap);
    }

    sync_toolbar_timer(hwnd, rc);

    // SAFETY: Posting sync/action messages to overlay and repainting toolbar without holding any borrow.
    unsafe {
        match effect {
            HostEffect::CaptureFreezeZoom => {
                let _ = PostMessageW(
                    Some(overlay_hwnd),
                    WM_APP_EXEC_ACTION,
                    WPARAM(EXEC_ACTION_TOGGLE_FREEZE_ZOOM),
                    LPARAM(0),
                );
            }
            HostEffect::Quit => {
                let _ = PostMessageW(
                    Some(overlay_hwnd),
                    WM_APP_EXEC_ACTION,
                    WPARAM(EXEC_ACTION_QUIT),
                    LPARAM(0),
                );
            }
            HostEffect::SyncOverlay => {
                let _ = PostMessageW(
                    Some(overlay_hwnd),
                    WM_APP_SYNC_AND_RENDER,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
            HostEffect::None
            | HostEffect::ScreenshotClipboard
            | HostEffect::ExportPdf
            | HostEffect::SwitchMonitor(_) => {}
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn show_toolbar_context_menu(hwnd: HWND, rc: &Rc<RefCell<ToolbarState>>) {
    hide_tooltip(rc);
    if !is_toolbar_alive(hwnd) {
        return;
    }

    let (compact, excluded_from_capture, scale, position, overlay_hwnd) = {
        let Ok(st) = rc.try_borrow() else {
            return;
        };
        (
            st.config.compact,
            st.config.excluded_from_capture,
            st.config.scale,
            st.config.position,
            st.overlay_hwnd,
        )
    };

    // SAFETY: Creating, populating, tracking, and destroying a native Win32 toolbar customization menu
    // with zero `RefCell` borrows active across `TrackPopupMenu`.
    let selected = unsafe {
        let Ok(hmenu) = CreatePopupMenu() else {
            return;
        };
        let check_flag =
            |checked: bool| MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };

        let _ = AppendMenuW(
            hmenu,
            check_flag(compact),
            IDM_TB_COMPACT,
            w!("Compact Mode"),
        );
        let _ = AppendMenuW(
            hmenu,
            check_flag(excluded_from_capture),
            IDM_TB_STEALTH,
            w!("Hide from Capture (OBS/Zoom)"),
        );

        if let Ok(scale_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                scale_menu,
                check_flag((scale - 0.8).abs() < 0.05),
                IDM_TB_SCALE_80,
                w!("80%"),
            );
            let _ = AppendMenuW(
                scale_menu,
                check_flag((scale - 1.0).abs() < 0.05),
                IDM_TB_SCALE_100,
                w!("100%"),
            );
            let _ = AppendMenuW(
                scale_menu,
                check_flag((scale - 1.25).abs() < 0.05),
                IDM_TB_SCALE_125,
                w!("125%"),
            );
            let _ = AppendMenuW(
                scale_menu,
                check_flag((scale - 1.5).abs() < 0.05),
                IDM_TB_SCALE_150,
                w!("150%"),
            );
            if AppendMenuW(hmenu, MF_POPUP, scale_menu.0 as usize, w!("Scale")).is_err() {
                let _ = DestroyMenu(scale_menu);
            }
        }

        if let Ok(pos_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                pos_menu,
                check_flag(matches!(position, ToolbarPosition::BottomCenter)),
                IDM_TB_POS_BOTTOM_CENTER,
                w!("Bottom Center"),
            );
            let _ = AppendMenuW(
                pos_menu,
                check_flag(matches!(position, ToolbarPosition::TopCenter)),
                IDM_TB_POS_TOP_CENTER,
                w!("Top Center"),
            );
            let _ = AppendMenuW(
                pos_menu,
                check_flag(matches!(position, ToolbarPosition::TopRight)),
                IDM_TB_POS_TOP_RIGHT,
                w!("Top Right"),
            );
            let _ = AppendMenuW(
                pos_menu,
                check_flag(matches!(position, ToolbarPosition::BottomRight)),
                IDM_TB_POS_BOTTOM_RIGHT,
                w!("Bottom Right"),
            );
            if AppendMenuW(hmenu, MF_POPUP, pos_menu.0 as usize, w!("Position")).is_err() {
                let _ = DestroyMenu(pos_menu);
            }
        }

        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(hmenu, MF_STRING, IDM_TB_RESET, w!("Reset Toolbar Defaults"));
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(hmenu, MF_STRING, IDM_TB_QUIT, w!("Quit CapInk"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            hmenu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(hmenu);
        cmd.0 as usize
    };

    if !is_toolbar_alive(hwnd) {
        return;
    }

    if selected == IDM_TB_QUIT {
        // SAFETY: Posting quit request to overlay HWND after user clicked Quit CapInk.
        unsafe {
            let _ = PostMessageW(
                Some(overlay_hwnd),
                WM_APP_EXEC_ACTION,
                WPARAM(EXEC_ACTION_QUIT),
                LPARAM(0),
            );
        }
        return;
    }

    let save_data = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        let changed = match selected {
            IDM_TB_COMPACT => {
                st.config.compact = !st.config.compact;
                true
            }
            IDM_TB_STEALTH => {
                st.config.excluded_from_capture = !st.config.excluded_from_capture;
                true
            }
            IDM_TB_SCALE_80 => {
                st.config.scale = 0.8;
                true
            }
            IDM_TB_SCALE_100 => {
                st.config.scale = 1.0;
                true
            }
            IDM_TB_SCALE_125 => {
                st.config.scale = 1.25;
                true
            }
            IDM_TB_SCALE_150 => {
                st.config.scale = 1.5;
                true
            }
            IDM_TB_POS_BOTTOM_CENTER => {
                st.config.position = ToolbarPosition::BottomCenter;
                true
            }
            IDM_TB_POS_TOP_CENTER => {
                st.config.position = ToolbarPosition::TopCenter;
                true
            }
            IDM_TB_POS_TOP_RIGHT => {
                st.config.position = ToolbarPosition::TopRight;
                true
            }
            IDM_TB_POS_BOTTOM_RIGHT => {
                st.config.position = ToolbarPosition::BottomRight;
                true
            }
            IDM_TB_RESET => {
                st.config = ToolbarConfig::default();
                true
            }
            _ => false,
        };
        if changed {
            Some((st.config_path.clone(), st.config.clone(), st.overlay_hwnd))
        } else {
            None
        }
    };

    if let Some((cfg_path, cfg_snap, ov_hwnd)) = save_data {
        apply_toolbar_layout_change(hwnd, rc);
        save_toolbar_config_snapshot(cfg_path.as_ref(), &cfg_snap);
        // SAFETY: Notifying overlay HWND to sync toolbar capture visibility/state.
        unsafe {
            let _ = PostMessageW(Some(ov_hwnd), WM_APP_SYNC_AND_RENDER, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn toolbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        // SAFETY: Moving `Rc<RefCell<ToolbarState>>` from `CREATESTRUCTW.lpCreateParams` into `GWLP_USERDATA`.
        unsafe {
            if lparam.0 != 0 && GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 0 {
                let cs = &*(lparam.0 as *const CREATESTRUCTW);
                let init_ptr = cs.lpCreateParams as *mut Option<Rc<RefCell<ToolbarState>>>;
                if !init_ptr.is_null()
                    && let Some(rc) = (*init_ptr).take()
                {
                    let live_dpi = GetDpiForWindow(hwnd);
                    if live_dpi >= 96
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.dpi = live_dpi;
                        let cfg_scale = st.config.scale;
                        let slots = st.slots.clone();
                        st.anim.sync_layout(&slots, live_dpi, cfg_scale);
                    }
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(rc) as isize);
                }
            }
        }
        return LRESULT(0);
    }

    if msg == WM_NCDESTROY {
        // SAFETY: Reclaiming owning `Rc<RefCell<ToolbarState>>` from `GWLP_USERDATA` and zeroing slot.
        // Any outer stack frame holding a cloned `Rc` keeps the state valid until it returns.
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<ToolbarState>;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Rc::from_raw(ptr));
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }

    // SAFETY: Cloning strong `Rc` handle so `ToolbarState` remains valid even if a nested loop triggers `WM_NCDESTROY`.
    let Some(rc) = (unsafe { clone_toolbar_rc(hwnd) }) else {
        // SAFETY: Forwarding messages before WM_CREATE / after WM_NCDESTROY to default Win32 proc.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };

    match msg {
        WM_TABLET_QUERYSYSTEMGESTURESTATUS => {
            // Suppress press-and-hold / flicks so stylus taps on toolbar buttons fire instantaneously.
            LRESULT(0x0000_0001 | 0x0000_0100 | 0x0001_0000)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SHOWWINDOW => {
            if wparam.0 == 0 {
                hide_tooltip(&rc);
            }
            // SAFETY: Forwarding show-window notification to default Win32 proc with zero borrows held.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_APP_SET_TOOLBAR_MONITOR => {
            let updated = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let maybe_mon = st.pending_monitor.lock().take();
                if let Some(new_mon) = maybe_mon {
                    st.monitor = new_mon;
                    st.dpi = (new_mon.dpi_scale * 96.0).round().max(96.0) as u32;
                    true
                } else {
                    false
                }
            };
            if updated {
                apply_toolbar_layout_change(hwnd, &rc);
            }
            LRESULT(0)
        }
        WM_APP_SET_CAPTURE_VISIBILITY => {
            let vis = if wparam.0 != 0 {
                CaptureVisibility::ExcludedFromCapture
            } else {
                CaptureVisibility::VisibleInCapture
            };
            let tip_hwnd = if let Ok(mut st) = rc.try_borrow_mut() {
                st.visibility = vis;
                st.config.excluded_from_capture =
                    matches!(vis, CaptureVisibility::ExcludedFromCapture);
                st.tooltip_hwnd
            } else {
                None
            };
            apply_capture_visibility(hwnd, vis);
            if let Some(tip) = tip_hwnd {
                apply_capture_visibility(tip, vis);
            }
            // SAFETY: Repainting toolbar stealth badge state.
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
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
            let dims = {
                let Ok(st) = rc.try_borrow() else {
                    return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
                };
                toolbar_dimensions_for_scale(st.slots.len(), st.dpi, st.config.scale)
            };
            let (grip_w, _, btn_h, _) = dims;
            if pt.x >= 0 && pt.x < grip_w && pt.y >= 0 && pt.y < btn_h {
                return LRESULT(HTCAPTION as isize);
            }
            // SAFETY: Forwarding non-grip hit-testing to default Win32 proc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SETCURSOR => {
            let hit = (lparam.0 & 0xFFFF) as u32;
            if hit == HTCAPTION {
                // SAFETY: Setting four-way move cursor when hovering the toolbar drag grip.
                unsafe {
                    if let Ok(cur) = LoadCursorW(None, IDC_SIZEALL) {
                        SetCursor(Some(cur));
                    }
                }
                return LRESULT(1);
            }
            // SAFETY: Forwarding non-grip cursor queries to default Win32 proc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_EXITSIZEMOVE => {
            let mut rect = RECT::default();
            // SAFETY: Querying final toolbar window bounds after user drag-move without holding a borrow.
            if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() && is_toolbar_alive(hwnd) {
                let save_data = {
                    let Ok(mut st) = rc.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    let (wx, wy, ww, wh) = super::monitors::work_rect_for_monitor(&st.monitor);
                    let x_norm = ((rect.left - wx) as f32 / (ww.max(1) as f32)).clamp(0.0, 1.0);
                    let y_norm = ((rect.top - wy) as f32 / (wh.max(1) as f32)).clamp(0.0, 1.0);
                    st.config.position = ToolbarPosition::Custom { x_norm, y_norm };
                    (st.config_path.clone(), st.config.clone())
                };
                save_toolbar_config_snapshot(save_data.0.as_ref(), &save_data.1);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if lparam.0 == 0 {
                return LRESULT(0);
            }
            // SAFETY: `lparam` is non-null and points to Win32 suggested RECT for the new DPI.
            let suggested = unsafe { *(lparam.0 as *const RECT) };
            let new_dpi = ((wparam.0 & 0xFFFF) as u32).max(96);
            let (w, h) = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let st_ref: &mut ToolbarState = &mut st;
                st_ref.dpi = new_dpi;
                st_ref
                    .anim
                    .sync_layout(&st_ref.slots, new_dpi, st_ref.config.scale);
                let (_, _, h, w) =
                    toolbar_dimensions_for_scale(st_ref.slots.len(), new_dpi, st_ref.config.scale);
                if let Some(rt) = st.d2d_target.as_ref() {
                    let sz = D2D_SIZE_U {
                        width: w.max(1) as u32,
                        height: h.max(1) as u32,
                    };
                    // SAFETY: Resizing live HwndRenderTarget to match new monitor DPI.
                    if unsafe { rt.Resize(&sz) }.is_err() {
                        st.d2d_target = None;
                        st.d2d_brush = None;
                    }
                }
                (w, h)
            };
            // SAFETY: Resizing toolbar to match new monitor DPI without stealing activation or holding borrow.
            unsafe {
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
        WM_NCMOUSEMOVE => {
            if wparam.0 == HTCAPTION as usize {
                let need_track = {
                    let Ok(st) = rc.try_borrow() else {
                        return LRESULT(0);
                    };
                    !st.tracking_nc_mouse_leave
                };
                if need_track {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_NONCLIENT | TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    // SAFETY: Registering one-shot WM_NCMOUSELEAVE notification for grip slot 0.
                    let tracked = unsafe { TrackMouseEvent(&mut tme) }.is_ok();
                    if tracked
                        && is_toolbar_alive(hwnd)
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.tracking_nc_mouse_leave = true;
                    }
                }
                let changed = {
                    let Ok(mut st) = rc.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    if st.anim.hovered_btn != Some(0) {
                        st.anim.set_hover(Some(0));
                        true
                    } else {
                        false
                    }
                };
                if changed {
                    sync_toolbar_timer(hwnd, &rc);
                    if is_toolbar_alive(hwnd) {
                        show_tooltip_for_slot(hwnd, &rc, 0);
                    }
                    if is_toolbar_alive(hwnd) {
                        // SAFETY: Repainting grip hover highlight.
                        unsafe {
                            let _ = InvalidateRect(Some(hwnd), None, false);
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_NCMOUSELEAVE => {
            let was_grip = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                st.tracking_nc_mouse_leave = false;
                if st.anim.hovered_btn == Some(0) {
                    st.anim.set_hover(None);
                    true
                } else {
                    false
                }
            };
            if was_grip {
                hide_tooltip(&rc);
                if is_toolbar_alive(hwnd) {
                    sync_toolbar_timer(hwnd, &rc);
                    // SAFETY: Repainting grip hover fade-out cleanly.
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let need_track = {
                let Ok(st) = rc.try_borrow() else {
                    return LRESULT(0);
                };
                !st.tracking_mouse_leave
            };
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: Registering one-shot WM_MOUSELEAVE notification for `hwnd`.
                let tracked = unsafe { TrackMouseEvent(&mut tme) }.is_ok();
                if tracked
                    && is_toolbar_alive(hwnd)
                    && let Ok(mut st) = rc.try_borrow_mut()
                {
                    st.tracking_mouse_leave = true;
                }
            }
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let changed_idx = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let idx = hit_test_slot_index(x, st.slots.len(), st.dpi, st.config.scale);
                if st.anim.hovered_btn != Some(idx) {
                    st.anim.set_hover(Some(idx));
                    Some(idx)
                } else {
                    None
                }
            };
            if let Some(idx) = changed_idx {
                sync_toolbar_timer(hwnd, &rc);
                if is_toolbar_alive(hwnd) {
                    show_tooltip_for_slot(hwnd, &rc, idx);
                }
                if is_toolbar_alive(hwnd) {
                    // SAFETY: Repainting hovered slot transition without erasing background.
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let should_clear = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                st.tracking_mouse_leave = false;
                if st.anim.hovered_btn != Some(0) {
                    st.anim.set_hover(None);
                    true
                } else {
                    false
                }
            };
            if should_clear {
                hide_tooltip(&rc);
                if is_toolbar_alive(hwnd) {
                    sync_toolbar_timer(hwnd, &rc);
                    // SAFETY: Repainting hover fade-out cleanly.
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let pressed = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let idx = hit_test_slot_index(x, st.slots.len(), st.dpi, st.config.scale);
                if idx > 0 && idx < st.slots.len() {
                    st.press_anchor_idx = Some(idx);
                    st.anim.set_pressed(Some(idx));
                    true
                } else {
                    false
                }
            };
            if pressed {
                hide_tooltip(&rc);
                if is_toolbar_alive(hwnd) {
                    // SAFETY: Capturing pointer until WM_LBUTTONUP/WM_CAPTURECHANGED without holding borrow.
                    unsafe {
                        let _ = SetCapture(hwnd);
                    }
                }
                if is_toolbar_alive(hwnd) {
                    // SAFETY: Repainting pressed tactile state.
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    sync_toolbar_timer(hwnd, &rc);
                }
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.press_anchor_idx = None;
                st.anim.set_pressed(None);
            }
            sync_toolbar_timer(hwnd, &rc);
            if is_toolbar_alive(hwnd) {
                // SAFETY: Repainting press release state cleanly.
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (anchor, slots_len, dpi, cfg_scale) = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let anchor = st.press_anchor_idx.take();
                st.anim.set_pressed(None);
                (anchor, st.slots.len(), st.dpi, st.config.scale)
            };
            // SAFETY: Releasing mouse capture on button up with zero borrows held.
            unsafe {
                let _ = ReleaseCapture();
            }
            if !is_toolbar_alive(hwnd) {
                return LRESULT(0);
            }
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (_, _, btn_h, total_w) = toolbar_dimensions_for_scale(slots_len, dpi, cfg_scale);
            if let Some(anchor_idx) = anchor
                && x >= 0
                && x < total_w
                && y >= 0
                && y < btn_h
            {
                let release_idx = hit_test_slot_index(x, slots_len, dpi, cfg_scale);
                if release_idx == anchor_idx {
                    execute_slot_action(hwnd, &rc, release_idx);
                }
            }
            if is_toolbar_alive(hwnd) {
                sync_toolbar_timer(hwnd, &rc);
                // SAFETY: Repainting tactile release spring.
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_NCRBUTTONUP => {
            if wparam.0 == HTCAPTION as usize {
                show_toolbar_context_menu(hwnd, &rc);
                return LRESULT(0);
            }
            // SAFETY: Forwarding non-grip non-client right-button release to default Win32 proc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_RBUTTONUP => {
            show_toolbar_context_menu(hwnd, &rc);
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_TOOLBAR_ANIM {
                let (changed, still_anim) = {
                    let Ok(mut st) = rc.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    (st.anim.step(0.016), st.anim.is_animating())
                };
                if changed {
                    // SAFETY: Requesting repaint only when animation state actually changed.
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                if !still_anim && is_toolbar_alive(hwnd) {
                    sync_toolbar_timer(hwnd, &rc);
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            paint_toolbar(hwnd, &rc);
            LRESULT(0)
        }
        WM_DESTROY => {
            hide_tooltip(&rc);
            let (tip_hwnd, was_timer) = if let Ok(mut st) = rc.try_borrow_mut() {
                let tip = st.tooltip_hwnd.take();
                let timer = st.timer_active;
                st.timer_active = false;
                (tip, timer)
            } else {
                (None, false)
            };
            if let Some(tip) = tip_hwnd {
                // SAFETY: Destroying owned tooltip window on toolbar teardown with zero borrows held.
                unsafe {
                    let _ = DestroyWindow(tip);
                }
            }
            if was_timer {
                // SAFETY: Killing active animation timer prior to toolbar window destruction.
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_TOOLBAR_ANIM);
                }
            }
            LRESULT(0)
        }
        // SAFETY: Forwarding unhandled toolbar messages to default Win32 proc.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[derive(Clone, Copy)]
struct ToolbarPaintSnapshot {
    active_tool: ToolKind,
    active_color: ColorRgba,
    board_mode: BoardMode,
    click_through: bool,
    frozen: bool,
    excluded: bool,
    compact: bool,
}

fn ensure_d2d_resources(hwnd: HWND, st: &mut ToolbarState, width: u32, height: u32) -> bool {
    let Some(factory) = st.d2d_factory.as_ref() else {
        return false;
    };
    if st.cached_icons.is_none() {
        st.cached_icons = Some(CachedIconGeometries::build(factory));
    }

    if st.d2d_target.is_none() {
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U {
                width: width.max(1),
                height: height.max(1),
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        // SAFETY: Creating Direct2D HWND render target and cached brush for `hwnd`.
        unsafe {
            match factory.CreateHwndRenderTarget(&rt_props, &hwnd_props) {
                Ok(rt) => {
                    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    let brush = rt
                        .CreateSolidColorBrush(&d2d_color(COL_FG_ICON, 1.0), None)
                        .ok();
                    if let Some(b) = brush {
                        st.d2d_target = Some(rt);
                        st.d2d_brush = Some(b);
                    } else {
                        return false;
                    }
                }
                Err(_) => return false,
            }
        }
    } else if let Some(rt) = st.d2d_target.as_ref() {
        // SAFETY: Verifying cached render target pixel dimensions match current size.
        unsafe {
            let cur = rt.GetPixelSize();
            if cur.width != width.max(1) || cur.height != height.max(1) {
                let next = D2D_SIZE_U {
                    width: width.max(1),
                    height: height.max(1),
                };
                if rt.Resize(&next).is_err() {
                    st.d2d_target = None;
                    st.d2d_brush = None;
                    return false;
                }
            }
        }
    }

    st.d2d_target.is_some() && st.d2d_brush.is_some()
}

fn paint_toolbar(hwnd: HWND, rc: &Rc<RefCell<ToolbarState>>) {
    // SAFETY: Standard BeginPaint/EndPaint envelope; `RefCell` is borrowed only after `BeginPaint` and dropped before `EndPaint`.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);

        let (need_timer_sync, need_inval) = {
            if let Ok(mut st) = rc.try_borrow_mut() {
                let st_ref: &mut ToolbarState = &mut st;
                let (excluded_from_capture, snap) = {
                    let eng = st_ref.engine.lock();
                    let excluded = eng.toolbar_excluded_from_capture;
                    let s = ToolbarPaintSnapshot {
                        active_tool: eng.active_tool,
                        active_color: eng.active_color,
                        board_mode: eng.doc.mode,
                        click_through: eng.click_through,
                        frozen: eng.frozen_frame.is_some() || eng.zoom_scale > 1.05,
                        excluded,
                        compact: st_ref.config.compact,
                    };
                    (excluded, s)
                };
                st_ref.visibility = if excluded_from_capture {
                    CaptureVisibility::ExcludedFromCapture
                } else {
                    CaptureVisibility::VisibleInCapture
                };
                st_ref.config.excluded_from_capture = excluded_from_capture;

                // Sync active tool pill smoothly even if changed via hotkey/OSC/tray, including re-entry from Line/Ellipse/Spotlight.
                let expected_idx = tool_slot_index(&st_ref.slots, snap.active_tool);
                let timer_sync = if expected_idx != st_ref.anim.active_pill_idx {
                    st_ref.anim.set_active_tool(
                        &st_ref.slots,
                        snap.active_tool,
                        st_ref.dpi,
                        st_ref.config.scale,
                    );
                    true
                } else {
                    false
                };

                let (_, _, btn_h, total_w) =
                    toolbar_dimensions_for_scale(st.slots.len(), st.dpi, st.config.scale);

                let (d2d_ok, recreate_inval) =
                    if ensure_d2d_resources(hwnd, &mut st, total_w as u32, btn_h as u32) {
                        paint_toolbar_d2d(&mut st, snap)
                    } else {
                        (false, false)
                    };

                if !d2d_ok {
                    paint_toolbar_gdi_double_buffered(hdc, &st, snap);
                }
                (timer_sync, recreate_inval)
            } else {
                (false, false)
            }
        };

        let _ = EndPaint(hwnd, &ps);

        if need_timer_sync && is_toolbar_alive(hwnd) {
            sync_toolbar_timer(hwnd, rc);
        }
        if need_inval && is_toolbar_alive(hwnd) {
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
    }
}

fn paint_toolbar_d2d(st: &mut ToolbarState, snap: ToolbarPaintSnapshot) -> (bool, bool) {
    let Some(rt) = st.d2d_target.as_ref().cloned() else {
        return (false, false);
    };
    let Some(brush) = st.d2d_brush.as_ref().cloned() else {
        return (false, false);
    };
    let Some(icons) = st.cached_icons.as_ref() else {
        return (false, false);
    };
    let stroke_style = st.round_stroke.as_ref();

    let (grip_w, btn_w, btn_h, total_w) =
        toolbar_dimensions_for_scale(st.slots.len(), st.dpi, st.config.scale);
    let s = effective_scale(st.dpi, st.config.scale);
    let w_f = total_w as f32;
    let h_f = btn_h as f32;

    // SAFETY: Executing Direct2D 1.1 draw commands within BeginDraw/EndDraw on live HwndRenderTarget.
    unsafe {
        rt.BeginDraw();
        rt.SetTransform(&Matrix3x2::identity());
        rt.Clear(Some(&d2d_color(COL_OBSIDIAN_BG, 1.0)));

        // Subtle outer rounded pill border
        let border_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 0.5 * s,
                top: 0.5 * s,
                right: w_f - 0.5 * s,
                bottom: h_f - 0.5 * s,
            },
            radiusX: 8.0 * s,
            radiusY: 8.0 * s,
        };
        brush.SetColor(&d2d_color(COL_BORDER_SLATE, 0.95));
        rt.DrawRoundedRectangle(&border_rr, &brush, 1.0 * s, None);

        // Group dividers separating grip, tools, board/color, utilities, and collapse/expand
        brush.SetColor(&d2d_color(COL_DIVIDER, 0.9));
        for div_slot in 1..st.slots.len() {
            if is_divider_before(&st.slots, div_slot) {
                let (left, _) = slot_bounds_px(div_slot, grip_w, btn_w);
                rt.DrawLine(
                    Vector2 {
                        X: left,
                        Y: 7.0 * s,
                    },
                    Vector2 {
                        X: left,
                        Y: h_f - 7.0 * s,
                    },
                    &brush,
                    1.0 * s,
                    None,
                );
            }
        }

        let inset = 3.0 * s;
        let pill_r = 6.0 * s;

        // Per-slot hover glass pills and status badges
        for (i, &slot) in st.slots.iter().enumerate() {
            let ht = st.anim.hover_t.get(i).copied().unwrap_or(0.0);
            let (left, right) = slot_bounds_px(i, grip_w, btn_w);
            let cell = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: left + inset,
                    top: inset,
                    right: right - inset,
                    bottom: h_f - inset,
                },
                radiusX: pill_r,
                radiusY: pill_r,
            };

            if matches!(slot, ToolbarSlot::Item(ToolbarItem::HideOrQuit)) {
                let tint_alpha = 0.14 + 0.72 * ht;
                brush.SetColor(&d2d_color(COL_CLOSE_ROSE, tint_alpha));
                rt.FillRoundedRectangle(&cell, &brush);
            } else if ht > 0.002 {
                brush.SetColor(&d2d_color(COL_HOVER_GLASS, 0.95 * ht));
                rt.FillRoundedRectangle(&cell, &brush);
            }

            match slot {
                ToolbarSlot::Item(ToolbarItem::FreezeZoom) if snap.frozen => {
                    brush.SetColor(&d2d_color(COL_FREEZE_AMBER, 0.18));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(COL_FREEZE_AMBER, 0.92));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.3 * s, None);
                }
                ToolbarSlot::Item(ToolbarItem::StealthCapture) if snap.excluded => {
                    brush.SetColor(&d2d_color(COL_STEALTH_EMERALD, 0.22));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(COL_STEALTH_EMERALD, 0.85));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.2 * s, None);
                }
                ToolbarSlot::Item(ToolbarItem::ClickThrough) if snap.click_through => {
                    brush.SetColor(&d2d_color(COL_CLICK_SKY, 0.22));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(COL_CLICK_SKY, 0.85));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.2 * s, None);
                }
                _ => {}
            }
        }

        // Sliding cobalt active tool pill
        if st.anim.active_pill_alpha > 0.002 {
            let px = st.anim.active_pill_x;
            let active_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: px + inset,
                    top: inset,
                    right: px + btn_w as f32 - inset,
                    bottom: h_f - inset,
                },
                radiusX: pill_r,
                radiusY: pill_r,
            };
            brush.SetColor(&d2d_color(COL_ACTIVE_COBALT, st.anim.active_pill_alpha));
            rt.FillRoundedRectangle(&active_rr, &brush);
            brush.SetColor(&d2d_color(COL_WHITE, 0.22 * st.anim.active_pill_alpha));
            rt.DrawRoundedRectangle(&active_rr, &brush, 1.0 * s, None);
        }

        // Render pre-cached geometric Direct2D vector icons centered at `(cx, cy)` via transform
        for (i, &slot) in st.slots.iter().enumerate() {
            let (left, right) = slot_bounds_px(i, grip_w, btn_w);
            let cx = 0.5 * (left + right);
            let cy = 0.5 * h_f;
            let ht = st.anim.hover_t.get(i).copied().unwrap_or(0.0);
            let pt_press = st.anim.press_t.get(i).copied().unwrap_or(0.0);
            let k = s * (1.0 - 0.08 * pt_press);
            rt.SetTransform(&Matrix3x2 {
                M11: k,
                M12: 0.0,
                M21: 0.0,
                M22: k,
                M31: cx,
                M32: cy,
            });

            let is_active_tool = matches!(slot, ToolbarSlot::Item(item) if item_matches_tool(item, snap.active_tool))
                && is_tool_slot(slot);
            let base_fg = if matches!(slot, ToolbarSlot::Grip) {
                lerp_color(COL_FG_MUTED, COL_FG_ICON, ht)
            } else if is_active_tool {
                COL_WHITE
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::HideOrQuit)) {
                lerp_color(ColorRgba::new(0xFD, 0xA4, 0xAF, 0xFF), COL_WHITE, ht)
            } else if matches!(slot, ToolbarSlot::ToggleCompact) {
                lerp_color(COL_FG_MUTED, COL_FG_BRIGHT, ht)
            } else {
                lerp_color(COL_FG_ICON, COL_FG_BRIGHT, ht)
            };

            draw_slot_icon_d2d(&rt, &brush, stroke_style, icons, slot, base_fg, ht, snap);
        }

        rt.SetTransform(&Matrix3x2::identity());
        match rt.EndDraw(None, None) {
            Ok(()) => (true, false),
            Err(err) => {
                let recreate = err.code() == D2DERR_RECREATE_TARGET;
                if recreate {
                    st.d2d_target = None;
                    st.d2d_brush = None;
                }
                (false, recreate)
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_slot_icon_d2d(
    rt: &ID2D1HwndRenderTarget,
    brush: &ID2D1SolidColorBrush,
    stroke_style: Option<&ID2D1StrokeStyle>,
    icons: &CachedIconGeometries,
    slot: ToolbarSlot,
    fg: ColorRgba,
    hover_t: f32,
    snap: ToolbarPaintSnapshot,
) {
    let pt = |dx: f32, dy: f32| Vector2 { X: dx, Y: dy };

    // SAFETY: Caller holds an active BeginDraw/EndDraw frame on `rt` with unit-DIP transform centered at slot center.
    unsafe {
        brush.SetColor(&d2d_color(fg, 1.0));
        match slot {
            ToolbarSlot::Grip => {
                for col in [-2.5f32, 2.5] {
                    for row in [-4.5f32, 0.0, 4.5] {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: pt(col, row),
                                radiusX: 1.35,
                                radiusY: 1.35,
                            },
                            brush,
                        );
                    }
                }
            }
            ToolbarSlot::ToggleCompact => {
                let geom = if snap.compact {
                    icons.chevron_expand.as_ref()
                } else {
                    icons.chevron_collapse.as_ref()
                };
                if let Some(g) = geom {
                    rt.DrawGeometry(g, brush, 1.7, stroke_style);
                }
            }
            ToolbarSlot::Item(item) => match item {
                ToolbarItem::Pen => {
                    if let Some(geom) = icons.pen_nib.as_ref() {
                        rt.DrawGeometry(geom, brush, 1.6, stroke_style);
                    }
                    rt.DrawLine(pt(1.5, -4.5), pt(4.5, -1.5), brush, 1.4, stroke_style);
                    rt.DrawLine(pt(-6.0, 6.0), pt(-3.0, 3.0), brush, 1.6, stroke_style);
                }
                ToolbarItem::Highlighter => {
                    if let Some(geom) = icons.highlighter_body.as_ref() {
                        rt.DrawGeometry(geom, brush, 1.6, stroke_style);
                    }
                    rt.DrawLine(pt(-5.5, 4.5), pt(-1.5, 4.5), brush, 2.0, stroke_style);
                    brush.SetColor(&d2d_color(
                        lerp_color(snap.active_color, COL_WHITE, 0.25),
                        0.95,
                    ));
                    rt.DrawLine(pt(-5.0, 7.0), pt(5.5, 7.0), brush, 2.0, stroke_style);
                }
                ToolbarItem::Eraser => {
                    if let Some(geom) = icons.eraser_block.as_ref() {
                        rt.DrawGeometry(geom, brush, 1.6, stroke_style);
                    }
                    rt.DrawLine(pt(-2.5, -2.2), pt(3.6, 0.9), brush, 1.4, stroke_style);
                    rt.DrawLine(pt(-5.0, 6.8), pt(6.0, 6.8), brush, 1.5, stroke_style);
                }
                ToolbarItem::Arrow => {
                    rt.DrawLine(pt(-5.8, 5.8), pt(5.5, -5.5), brush, 1.8, stroke_style);
                    if let Some(head) = icons.arrow_head.as_ref() {
                        rt.DrawGeometry(head, brush, 1.8, stroke_style);
                    }
                }
                ToolbarItem::Rect => {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: -6.5,
                            top: -5.0,
                            right: 6.5,
                            bottom: 5.0,
                        },
                        radiusX: 2.2,
                        radiusY: 2.2,
                    };
                    rt.DrawRoundedRectangle(&rr, brush, 1.7, stroke_style);
                }
                ToolbarItem::Ellipse => {
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 6.5,
                            radiusY: 4.8,
                        },
                        brush,
                        1.7,
                        stroke_style,
                    );
                }
                ToolbarItem::Line => {
                    rt.DrawLine(pt(-5.8, 5.8), pt(5.8, -5.8), brush, 1.8, stroke_style);
                }
                ToolbarItem::Text => {
                    rt.DrawLine(pt(-5.8, -5.5), pt(4.2, -5.5), brush, 1.8, stroke_style);
                    rt.DrawLine(pt(-5.8, -5.5), pt(-5.8, -3.8), brush, 1.6, stroke_style);
                    rt.DrawLine(pt(4.2, -5.5), pt(4.2, -3.8), brush, 1.6, stroke_style);
                    rt.DrawLine(pt(-0.8, -5.5), pt(-0.8, 5.5), brush, 1.8, stroke_style);
                    rt.DrawLine(pt(-2.8, 5.5), pt(1.2, 5.5), brush, 1.6, stroke_style);
                    brush.SetColor(&d2d_color(fg, 0.7));
                    rt.DrawLine(pt(6.4, -4.0), pt(6.4, 5.5), brush, 1.2, stroke_style);
                }
                ToolbarItem::StepBadge => {
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 7.0,
                            radiusY: 7.0,
                        },
                        brush,
                        1.6,
                        stroke_style,
                    );
                    rt.DrawLine(pt(-1.8, -2.0), pt(0.3, -3.6), brush, 1.5, stroke_style);
                    rt.DrawLine(pt(0.3, -3.6), pt(0.3, 3.6), brush, 1.6, stroke_style);
                    rt.DrawLine(pt(-1.8, 3.6), pt(2.4, 3.6), brush, 1.5, stroke_style);
                }
                ToolbarItem::Laser => {
                    brush.SetColor(&d2d_color(fg, 0.28));
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 5.0,
                            radiusY: 5.0,
                        },
                        brush,
                    );
                    brush.SetColor(&d2d_color(fg, 1.0));
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 2.5,
                            radiusY: 2.5,
                        },
                        brush,
                    );
                    for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                        rt.DrawLine(
                            pt(sx * 4.3, sy * 4.3),
                            pt(sx * 6.8, sy * 6.8),
                            brush,
                            1.5,
                            stroke_style,
                        );
                    }
                }
                ToolbarItem::Spotlight => {
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 6.5,
                            radiusY: 6.5,
                        },
                        brush,
                        1.6,
                        stroke_style,
                    );
                    brush.SetColor(&d2d_color(fg, 0.35));
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 4.0,
                            radiusY: 4.0,
                        },
                        brush,
                    );
                }
                ToolbarItem::BoardMode => {
                    let back_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: -3.5,
                            top: -6.2,
                            right: 7.2,
                            bottom: 2.6,
                        },
                        radiusX: 1.8,
                        radiusY: 1.8,
                    };
                    brush.SetColor(&d2d_color(fg, 0.45));
                    rt.DrawRoundedRectangle(&back_rr, brush, 1.3, stroke_style);

                    let front_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: -7.0,
                            top: -2.8,
                            right: 4.5,
                            bottom: 6.2,
                        },
                        radiusX: 1.8,
                        radiusY: 1.8,
                    };
                    match snap.board_mode {
                        BoardMode::Whiteboard => {
                            brush.SetColor(&d2d_color(COL_WHITEBOARD_BG, 1.0));
                            rt.FillRoundedRectangle(&front_rr, brush);
                            brush.SetColor(&d2d_color(COL_WHITE, 0.95));
                            rt.DrawRoundedRectangle(&front_rr, brush, 1.3, stroke_style);
                            brush.SetColor(&d2d_color(COL_OBSIDIAN_BG, 0.9));
                            rt.DrawLine(pt(-4.5, 1.7), pt(2.0, 1.7), brush, 1.4, stroke_style);
                        }
                        BoardMode::Blackboard => {
                            brush.SetColor(&d2d_color(COL_BLACKBOARD_BG, 1.0));
                            rt.FillRoundedRectangle(&front_rr, brush);
                            brush.SetColor(&d2d_color(COL_CLICK_SKY, 0.95));
                            rt.DrawRoundedRectangle(&front_rr, brush, 1.4, stroke_style);
                            brush.SetColor(&d2d_color(COL_FG_BRIGHT, 0.9));
                            rt.DrawLine(pt(-4.5, 1.7), pt(2.0, 1.7), brush, 1.4, stroke_style);
                        }
                        BoardMode::Transparent | BoardMode::FrozenScreen => {
                            brush.SetColor(&d2d_color(COL_OBSIDIAN_BG, 0.9));
                            rt.FillRoundedRectangle(&front_rr, brush);
                            brush.SetColor(&d2d_color(fg, 1.0));
                            rt.DrawRoundedRectangle(&front_rr, brush, 1.5, stroke_style);
                            rt.DrawLine(pt(-4.5, 4.0), pt(2.0, -0.5), brush, 1.2, stroke_style);
                        }
                    }
                }
                ToolbarItem::GridStyle => {
                    for x in [-4.5f32, 0.0, 4.5] {
                        for y in [-4.5f32, 0.0, 4.5] {
                            rt.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: pt(x, y),
                                    radiusX: 1.1,
                                    radiusY: 1.1,
                                },
                                brush,
                            );
                        }
                    }
                }
                ToolbarItem::FreezeZoom => {
                    let lens_col = if snap.frozen { COL_FREEZE_AMBER } else { fg };
                    brush.SetColor(&d2d_color(lens_col, 1.0));
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(-1.6, -1.6),
                            radiusX: 5.1,
                            radiusY: 5.1,
                        },
                        brush,
                        1.7,
                        stroke_style,
                    );
                    rt.DrawLine(pt(2.2, 2.2), pt(6.5, 6.5), brush, 2.1, stroke_style);
                    rt.DrawLine(pt(-4.0, -1.6), pt(0.8, -1.6), brush, 1.1, stroke_style);
                    rt.DrawLine(pt(-2.8, -3.7), pt(-0.4, 0.5), brush, 1.1, stroke_style);
                    rt.DrawLine(pt(-0.4, -3.7), pt(-2.8, 0.5), brush, 1.1, stroke_style);
                }
                ToolbarItem::ColorCycle => {
                    let swatch = D2D1_ELLIPSE {
                        point: pt(0.0, 0.0),
                        radiusX: 6.4,
                        radiusY: 6.4,
                    };
                    brush.SetColor(&d2d_color(snap.active_color, 1.0));
                    rt.FillEllipse(&swatch, brush);
                    let ring_alpha = 0.40 + 0.60 * hover_t;
                    brush.SetColor(&d2d_color(COL_WHITE, ring_alpha));
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 7.2,
                            radiusY: 7.2,
                        },
                        brush,
                        1.4 + 0.5 * hover_t,
                        stroke_style,
                    );
                }
                ToolbarItem::Undo => {
                    if let Some(geom) = icons.undo_arc.as_ref() {
                        rt.DrawGeometry(geom, brush, 1.7, stroke_style);
                    }
                    if let Some(head) = icons.undo_head.as_ref() {
                        rt.DrawGeometry(head, brush, 1.7, stroke_style);
                    }
                }
                ToolbarItem::Redo => {
                    if let Some(geom) = icons.redo_arc.as_ref() {
                        rt.DrawGeometry(geom, brush, 1.7, stroke_style);
                    }
                    if let Some(head) = icons.redo_head.as_ref() {
                        rt.DrawGeometry(head, brush, 1.7, stroke_style);
                    }
                }
                ToolbarItem::ClearBoard => {
                    rt.DrawLine(pt(-5.6, -4.0), pt(5.6, -4.0), brush, 1.7, stroke_style);
                    if let Some(handle) = icons.trash_handle.as_ref() {
                        rt.DrawGeometry(handle, brush, 1.5, stroke_style);
                    }
                    if let Some(body) = icons.trash_body.as_ref() {
                        rt.DrawGeometry(body, brush, 1.6, stroke_style);
                    }
                    rt.DrawLine(pt(-1.4, -1.2), pt(-1.1, 3.6), brush, 1.3, stroke_style);
                    rt.DrawLine(pt(1.4, -1.2), pt(1.1, 3.6), brush, 1.3, stroke_style);
                }
                ToolbarItem::PrevPage => {
                    rt.DrawLine(pt(2.5, -5.0), pt(-3.0, 0.0), brush, 1.8, stroke_style);
                    rt.DrawLine(pt(-3.0, 0.0), pt(2.5, 5.0), brush, 1.8, stroke_style);
                }
                ToolbarItem::NextPage => {
                    rt.DrawLine(pt(-2.5, -5.0), pt(3.0, 0.0), brush, 1.8, stroke_style);
                    rt.DrawLine(pt(3.0, 0.0), pt(-2.5, 5.0), brush, 1.8, stroke_style);
                }
                ToolbarItem::StealthCapture => {
                    let eye_col = if snap.excluded {
                        COL_STEALTH_EMERALD
                    } else {
                        fg
                    };
                    brush.SetColor(&d2d_color(eye_col, 1.0));
                    if let Some(eye_geom) = icons.eye_almond.as_ref() {
                        rt.DrawGeometry(eye_geom, brush, 1.6, stroke_style);
                    }
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 2.2,
                            radiusY: 2.2,
                        },
                        brush,
                    );
                    if snap.excluded {
                        rt.DrawLine(pt(-6.0, 5.5), pt(6.0, -5.5), brush, 1.8, stroke_style);
                    }
                }
                ToolbarItem::ClickThrough => {
                    let cur_col = if snap.click_through {
                        COL_CLICK_SKY
                    } else {
                        fg
                    };
                    brush.SetColor(&d2d_color(cur_col, 1.0));
                    if let Some(cursor) = icons.cursor_arrow.as_ref() {
                        rt.DrawGeometry(cursor, brush, 1.5, stroke_style);
                    }
                }
                ToolbarItem::HideOrQuit => {
                    rt.DrawLine(pt(-4.6, -4.6), pt(4.6, 4.6), brush, 1.8, stroke_style);
                    rt.DrawLine(pt(-4.6, 4.6), pt(4.6, -4.6), brush, 1.8, stroke_style);
                }
            },
        }
    }
}

unsafe fn build_polygon_geometry(
    factory: &ID2D1Factory,
    pts: &[Vector2],
    closed: bool,
) -> Option<ID2D1PathGeometry> {
    if pts.is_empty() {
        return None;
    }
    // SAFETY: Caller supplies a valid D2D1Factory; PathGeometry and GeometrySink are opened and closed cleanly.
    unsafe {
        let geom = factory.CreatePathGeometry().ok()?;
        let sink = geom.Open().ok()?;
        sink.BeginFigure(
            pts[0],
            if closed {
                D2D1_FIGURE_BEGIN_FILLED
            } else {
                D2D1_FIGURE_BEGIN_HOLLOW
            },
        );
        if pts.len() > 1 {
            sink.AddLines(&pts[1..]);
        }
        sink.EndFigure(if closed {
            D2D1_FIGURE_END_CLOSED
        } else {
            D2D1_FIGURE_END_OPEN
        });
        sink.Close().ok()?;
        Some(geom)
    }
}

unsafe fn build_undo_arc_geometry(
    factory: &ID2D1Factory,
    mirror_x: bool,
) -> Option<ID2D1PathGeometry> {
    let sx = if mirror_x { -1.0 } else { 1.0 };
    let pt = |dx: f32, dy: f32| Vector2 { X: dx * sx, Y: dy };
    // SAFETY: Caller supplies a valid D2D1Factory; PathGeometry is populated with quadratic curves and closed.
    unsafe {
        let geom = factory.CreatePathGeometry().ok()?;
        let sink = geom.Open().ok()?;
        sink.BeginFigure(pt(-5.8, -1.4), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
            point1: pt(0.5, -6.2),
            point2: pt(5.5, -1.5),
        });
        sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
            point1: pt(6.5, 4.2),
            point2: pt(0.8, 5.2),
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close().ok()?;
        Some(geom)
    }
}

unsafe fn build_eye_geometry(factory: &ID2D1Factory) -> Option<ID2D1PathGeometry> {
    let pt = |dx: f32, dy: f32| Vector2 { X: dx, Y: dy };
    // SAFETY: Caller supplies a valid D2D1Factory; PathGeometry builds an almond eye silhouette cleanly.
    unsafe {
        let geom = factory.CreatePathGeometry().ok()?;
        let sink = geom.Open().ok()?;
        sink.BeginFigure(pt(-7.2, 0.0), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
            point1: pt(0.0, -6.2),
            point2: pt(7.2, 0.0),
        });
        sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
            point1: pt(0.0, 6.2),
            point2: pt(-7.2, 0.0),
        });
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close().ok()?;
        Some(geom)
    }
}

unsafe fn build_double_chevron_geometry(
    factory: &ID2D1Factory,
    left_pointing: bool,
) -> Option<ID2D1PathGeometry> {
    let sx = if left_pointing { -1.0 } else { 1.0 };
    let pt = |dx: f32, dy: f32| Vector2 { X: dx * sx, Y: dy };
    // SAFETY: Caller supplies a valid D2D1Factory; PathGeometry builds crisp double chevron (`»` / `«`).
    unsafe {
        let geom = factory.CreatePathGeometry().ok()?;
        let sink = geom.Open().ok()?;
        sink.BeginFigure(pt(-4.5, -4.5), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLines(&[pt(-0.5, 0.0), pt(-4.5, 4.5)]);
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.BeginFigure(pt(0.5, -4.5), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLines(&[pt(4.5, 0.0), pt(0.5, 4.5)]);
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close().ok()?;
        Some(geom)
    }
}

fn slot_gdi_label(slot: ToolbarSlot, snap: ToolbarPaintSnapshot) -> &'static str {
    match slot {
        ToolbarSlot::Grip => "::",
        ToolbarSlot::ToggleCompact => {
            if snap.compact {
                ">>"
            } else {
                "<<"
            }
        }
        ToolbarSlot::Item(item) => match item {
            ToolbarItem::Pen => "Pen",
            ToolbarItem::Highlighter => "Hi",
            ToolbarItem::Eraser => "Ers",
            ToolbarItem::Arrow => "Arr",
            ToolbarItem::Rect => "Rect",
            ToolbarItem::Ellipse => "Elp",
            ToolbarItem::Line => "Lin",
            ToolbarItem::Text => "Txt",
            ToolbarItem::StepBadge => "123",
            ToolbarItem::Laser => "Las",
            ToolbarItem::Spotlight => "Spt",
            ToolbarItem::BoardMode => match snap.board_mode {
                BoardMode::Transparent | BoardMode::FrozenScreen => "Brd",
                BoardMode::Whiteboard => "Wht",
                BoardMode::Blackboard => "Blk",
            },
            ToolbarItem::GridStyle => "Grd",
            ToolbarItem::FreezeZoom => "Frz",
            ToolbarItem::ColorCycle => "Col",
            ToolbarItem::Undo => "Undo",
            ToolbarItem::Redo => "Redo",
            ToolbarItem::ClearBoard => "Clr",
            ToolbarItem::PrevPage => "<Pg",
            ToolbarItem::NextPage => "Pg>",
            ToolbarItem::StealthCapture => "Eye",
            ToolbarItem::ClickThrough => "Clk",
            ToolbarItem::HideOrQuit => "X",
        },
    }
}

fn paint_toolbar_gdi_double_buffered(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    st: &ToolbarState,
    snap: ToolbarPaintSnapshot,
) {
    let (grip_w, btn_w, btn_h, total_w) =
        toolbar_dimensions_for_scale(st.slots.len(), st.dpi, st.config.scale);

    // SAFETY: Double-buffered GDI fallback rendering into an off-screen compatible DC before blitting to `hdc`.
    unsafe {
        let mem_dc = CreateCompatibleDC(Some(hdc));
        let mem_bmp = CreateCompatibleBitmap(hdc, total_w, btn_h);
        let prev_bmp = SelectObject(mem_dc, mem_bmp.into());

        let bg_brush = CreateSolidBrush(color_to_colorref(COL_OBSIDIAN_BG));
        let active_brush = CreateSolidBrush(color_to_colorref(COL_ACTIVE_COBALT));
        let hover_brush = CreateSolidBrush(color_to_colorref(COL_HOVER_GLASS));
        let stealth_brush = CreateSolidBrush(color_to_colorref(COL_STEALTH_EMERALD));
        let freeze_brush = CreateSolidBrush(color_to_colorref(COL_FREEZE_AMBER));
        let white_board_brush = CreateSolidBrush(color_to_colorref(COL_WHITEBOARD_BG));
        let black_board_brush = CreateSolidBrush(color_to_colorref(COL_BLACKBOARD_BG));
        let border_brush = CreateSolidBrush(color_to_colorref(COL_BORDER_SLATE));
        let danger_brush = CreateSolidBrush(color_to_colorref(COL_CLOSE_ROSE));

        let full = RECT {
            left: 0,
            top: 0,
            right: total_w,
            bottom: btn_h,
        };
        FillRect(mem_dc, &full, bg_brush);

        let font = GetStockObject(DEFAULT_GUI_FONT);
        let prev_font = SelectObject(mem_dc, font);
        let _ = SetBkMode(mem_dc, TRANSPARENT);

        for (i, &slot) in st.slots.iter().enumerate() {
            let (left_f, right_f) = slot_bounds_px(i, grip_w, btn_w);
            let left = left_f as i32;
            let right = right_f as i32;

            let mut cell = RECT {
                left: left + 2,
                top: 2,
                right: right - 2,
                bottom: btn_h - 2,
            };

            let is_active_tool = matches!(slot, ToolbarSlot::Item(item) if item_matches_tool(item, snap.active_tool))
                && is_tool_slot(slot);
            let mut text_color = color_to_colorref(COL_FG_BRIGHT);
            let ht = st.anim.hover_t.get(i).copied().unwrap_or(0.0);

            if is_active_tool {
                FillRect(mem_dc, &cell, active_brush);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::BoardMode))
                && snap.board_mode == BoardMode::Whiteboard
            {
                FillRect(mem_dc, &cell, white_board_brush);
                text_color = color_to_colorref(COL_OBSIDIAN_BG);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::BoardMode))
                && snap.board_mode == BoardMode::Blackboard
            {
                FillRect(mem_dc, &cell, black_board_brush);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::FreezeZoom)) && snap.frozen {
                FillRect(mem_dc, &cell, freeze_brush);
                text_color = color_to_colorref(COL_OBSIDIAN_BG);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::StealthCapture))
                && snap.excluded
            {
                FillRect(mem_dc, &cell, stealth_brush);
                text_color = color_to_colorref(COL_OBSIDIAN_BG);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::ClickThrough))
                && snap.click_through
            {
                FillRect(mem_dc, &cell, active_brush);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::HideOrQuit)) {
                FillRect(mem_dc, &cell, danger_brush);
            } else if ht > 0.25 {
                FillRect(mem_dc, &cell, hover_brush);
            }

            if matches!(slot, ToolbarSlot::Item(ToolbarItem::ColorCycle)) {
                let swatch_h = scale_px_with(6, st.dpi, st.config.scale);
                let swatch_rect = RECT {
                    left: cell.left + 4,
                    top: cell.bottom - swatch_h - 2,
                    right: cell.right - 4,
                    bottom: cell.bottom - 2,
                };
                let swatch_brush = CreateSolidBrush(color_to_colorref(snap.active_color));
                FillRect(mem_dc, &swatch_rect, swatch_brush);
                let _ = DeleteObject(swatch_brush.into());
                FrameRect(mem_dc, &swatch_rect, border_brush);
                cell.bottom -= swatch_h + 2;
            }

            if i > 0 && is_divider_before(&st.slots, i) {
                let div = RECT {
                    left,
                    top: 5,
                    right: left + 1,
                    bottom: btn_h - 5,
                };
                FillRect(mem_dc, &div, border_brush);
            }

            let label = slot_gdi_label(slot, snap);
            let _ = SetTextColor(mem_dc, text_color);
            let mut wide: Vec<u16> = label.encode_utf16().collect();
            let _ = DrawTextW(
                mem_dc,
                &mut wide,
                &mut cell,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }

        FrameRect(mem_dc, &full, border_brush);
        let _ = BitBlt(hdc, 0, 0, total_w, btn_h, Some(mem_dc), 0, 0, SRCCOPY);

        let _ = SelectObject(mem_dc, prev_font);
        let _ = SelectObject(mem_dc, prev_bmp);
        let _ = DeleteObject(mem_bmp.into());
        let _ = DeleteDC(mem_dc);
        let _ = DeleteObject(bg_brush.into());
        let _ = DeleteObject(active_brush.into());
        let _ = DeleteObject(hover_brush.into());
        let _ = DeleteObject(stealth_brush.into());
        let _ = DeleteObject(freeze_brush.into());
        let _ = DeleteObject(white_board_brush.into());
        let _ = DeleteObject(black_board_brush.into());
        let _ = DeleteObject(border_brush.into());
        let _ = DeleteObject(danger_brush.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use capink_core::MonitorId;
    use std::collections::HashSet;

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
    fn compact_default_pill_is_328x36_dip_and_expands_cleanly() {
        let mut cfg = ToolbarConfig::default();
        assert!(cfg.compact);
        let compact_slots = build_slots(&cfg);
        assert_eq!(compact_slots.len(), 9);
        assert_eq!(compact_slots[0], ToolbarSlot::Grip);
        assert_eq!(compact_slots[8], ToolbarSlot::ToggleCompact);

        let (grip_w, btn_w, btn_h, total_w) = toolbar_dimensions_for(compact_slots.len(), 96);
        assert_eq!((grip_w, btn_w, btn_h, total_w), (24, 38, 36, 328));

        cfg.compact = false;
        let full_slots = build_slots(&cfg);
        assert_eq!(full_slots.len(), 18);
        let (_, _, full_h, full_w) = toolbar_dimensions_for(full_slots.len(), 96);
        assert_eq!((full_w, full_h), (24 + 17 * 38, 36));
    }

    #[test]
    fn toolbar_dpi_scaling_and_button_hit_testing_align() {
        let slots = build_slots(&ToolbarConfig::default());
        for dpi in [0u32, 72, 96, 120, 144, 192, 384] {
            let (grip_w, btn_w, btn_h, total_w) = toolbar_dimensions_for(slots.len(), dpi);
            assert!(grip_w > 0);
            assert!(btn_w > 0);
            assert!(btn_h > 0);
            assert_eq!(total_w, grip_w + (slots.len() - 1) as i32 * btn_w);

            for x in -5..=(total_w + 50) {
                let idx = hit_test_slot_index(x, slots.len(), dpi, 1.0);
                let expected = if x < grip_w {
                    0
                } else {
                    1 + ((x - grip_w) / btn_w).clamp(0, (slots.len() - 2) as i32) as usize
                };
                assert_eq!(idx, expected, "mismatch at x={x}, dpi={dpi}");
            }
        }
    }

    #[test]
    fn compute_toolbar_origin_for_dims_has_zero_right_alignment_drift_at_175_dpi() {
        let zenbook = MonitorRect::with_physical_bounds(
            MonitorId(1),
            0,
            0,
            1646,
            1029,
            0,
            0,
            2880,
            1800,
            1.75,
        )
        .unwrap();
        let dpi = (1.75_f32 * 96.0).round() as u32;
        let (_, _, tb_h, tb_w) = toolbar_dimensions_for(9, dpi);
        let margin = (24.0_f32 * 1.75_f32).round() as i32;

        let (rx, ry) =
            compute_toolbar_origin_for_dims(zenbook, ToolbarPosition::BottomRight, tb_w, tb_h);
        assert_eq!(rx + tb_w + margin, 2880);
        assert_eq!(ry + tb_h + margin, 1800);
    }

    #[test]
    fn toolbar_anim_state_hover_press_slide_and_alpha_reentry_work() {
        let cfg = ToolbarConfig {
            compact: false,
            ..Default::default()
        };
        let slots = build_slots(&cfg);
        let mut anim = ToolbarAnimState::new(&slots, ToolKind::Pen, 96, 1.0);
        assert!(!anim.is_animating());
        assert!(!anim.step(0.016));

        let pen_idx = tool_slot_index(&slots, ToolKind::Pen).unwrap();
        let laser_idx = tool_slot_index(&slots, ToolKind::Laser).unwrap();
        let slot_pen_x = slot_left_px(pen_idx, 96, 1.0);
        let slot_laser_x = slot_left_px(laser_idx, 96, 1.0);
        assert_eq!(anim.active_pill_idx, Some(pen_idx));
        assert!((anim.active_pill_x - slot_pen_x).abs() < 1e-5);
        assert!((anim.active_pill_alpha - 1.0).abs() < 1e-5);

        // Hover ramp up to 1.0 then decay back to 0.0
        anim.set_hover(Some(2));
        assert!(anim.is_animating());
        for _ in 0..120 {
            if !anim.step(0.016) {
                break;
            }
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.hover_t[2], 1.0);
        assert_eq!(anim.hover_t[0], 0.0);

        anim.set_hover(None);
        assert!(anim.is_animating());
        for _ in 0..120 {
            if !anim.step(0.016) {
                break;
            }
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.hover_t[2], 0.0);

        // Active pill slide from Pen to Laser without overshoot
        anim.set_active_tool(&slots, ToolKind::Laser, 96, 1.0);
        assert_eq!(anim.active_pill_idx, Some(laser_idx));
        assert_eq!(anim.target_pill_x, slot_laser_x);
        assert!(anim.is_animating());

        let mut prev_x = anim.active_pill_x;
        let mut steps = 0;
        while anim.step(0.016) {
            steps += 1;
            assert!(anim.active_pill_x >= prev_x - 1e-5);
            assert!(anim.active_pill_x <= slot_laser_x + 1e-5);
            prev_x = anim.active_pill_x;
            assert!(steps < 240);
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.active_pill_x, slot_laser_x);

        // Regression test: switching to Line/Ellipse/Spotlight fades pill alpha to 0,
        // and returning to Laser/Pen MUST restore active_pill_alpha back to 1.0!
        anim.set_active_tool(&slots, ToolKind::Spotlight, 96, 1.0);
        assert_eq!(anim.active_pill_idx, None);
        for _ in 0..120 {
            if !anim.step(0.016) {
                break;
            }
        }
        assert_eq!(anim.active_pill_alpha, 0.0);

        anim.set_active_tool(&slots, ToolKind::Laser, 96, 1.0);
        assert_eq!(anim.active_pill_idx, Some(laser_idx));
        assert_eq!(anim.active_pill_x, slot_laser_x);
        for _ in 0..120 {
            if !anim.step(0.016) {
                break;
            }
        }
        assert_eq!(anim.active_pill_alpha, 1.0);

        // Tactile press compression and release back to 0.0
        anim.set_pressed(Some(4));
        assert!(anim.is_animating());
        for _ in 0..120 {
            if !anim.step(0.016) {
                break;
            }
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.press_t[4], 1.0);

        anim.set_pressed(None);
        assert!(anim.is_animating());
        for _ in 0..120 {
            if !anim.step(0.016) {
                break;
            }
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.press_t[4], 0.0);
        assert!(!anim.step(0.016));
    }

    #[test]
    fn toolbar_color_interpolation_and_all_slot_tooltips_are_distinct_and_non_empty() {
        let a = ColorRgba::new(10, 20, 100, 0);
        let b = ColorRgba::new(110, 220, 200, 200);

        assert_eq!(lerp_color(a, b, 0.0), a);
        assert_eq!(lerp_color(a, b, 1.0), b);
        assert_eq!(lerp_color(a, b, 0.5), ColorRgba::new(60, 120, 150, 100));
        assert_eq!(lerp_color(a, b, -1.0), a);
        assert_eq!(lerp_color(a, b, 2.0), b);

        let all_items = [
            ToolbarItem::Pen,
            ToolbarItem::Highlighter,
            ToolbarItem::Eraser,
            ToolbarItem::Arrow,
            ToolbarItem::Rect,
            ToolbarItem::Ellipse,
            ToolbarItem::Line,
            ToolbarItem::Text,
            ToolbarItem::StepBadge,
            ToolbarItem::Laser,
            ToolbarItem::Spotlight,
            ToolbarItem::BoardMode,
            ToolbarItem::GridStyle,
            ToolbarItem::FreezeZoom,
            ToolbarItem::ColorCycle,
            ToolbarItem::Undo,
            ToolbarItem::Redo,
            ToolbarItem::ClearBoard,
            ToolbarItem::PrevPage,
            ToolbarItem::NextPage,
            ToolbarItem::StealthCapture,
            ToolbarItem::ClickThrough,
            ToolbarItem::HideOrQuit,
        ];

        let mut seen = HashSet::new();
        for tip in [
            button_tooltip_for_slot(ToolbarSlot::Grip, true, None),
            button_tooltip_for_slot(ToolbarSlot::ToggleCompact, true, None),
            button_tooltip_for_slot(ToolbarSlot::ToggleCompact, false, None),
        ] {
            assert!(!tip.is_empty());
            assert!(seen.insert(tip));
        }
        for item in all_items {
            let tip = button_tooltip_for_slot(ToolbarSlot::Item(item), true, None);
            assert!(!tip.is_empty(), "empty tooltip for {item:?}");
            assert!(seen.insert(tip.clone()), "duplicate tooltip {tip:?}");
        }
        assert_eq!(seen.len(), 26);
    }
}
