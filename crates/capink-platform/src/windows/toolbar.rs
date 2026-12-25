use crate::panic_log::catch_panic;
use crate::wide::to_wide_z;
use crate::{CaptureVisibility, PlatformError};
use capink_core::config::{MotionPreference, ToolbarTheme};
use capink_core::debounce::{ActionDebouncer, DebounceKey};
use capink_core::i18n::{LanguageSetting, Locale, UiKey, tr};
use capink_core::toolbar::{COL_BLACKBOARD_BG, COL_WHITE, COL_WHITEBOARD_BG};
pub use capink_core::toolbar::{
    ResolvedTheme, ResponsiveToolbarLayout, ToolbarAnimState, ToolbarPalette, ToolbarSlot,
    build_slots, button_tooltip_for_slot, button_tooltip_for_slot_localized,
    compute_responsive_toolbar_layout, compute_responsive_toolbar_layout_oriented,
    compute_toolbar_origin_for_dims, compute_toolbar_origin_in_rect,
    compute_toolbar_origin_responsive, effective_scale, highlighter_swatch_color,
    hit_test_slot_index, hit_test_slot_index_layout, hit_test_slot_index_oriented,
    is_divider_before, is_tool_slot, item_matches_tool, lerp_color, scale_px_with, slot_bounds_px,
    slot_bounds_px_layout, slot_left_px, slot_left_px_layout, slot_rect_px_oriented,
    tool_slot_index, toolbar_dimensions_for, toolbar_dimensions_for_scale,
};
use capink_core::{
    AppConfig, BoardMode, CapInkEngine, ColorRgba, HostEffect, HotkeyProfile, KeyboardLayout,
    MonitorRect, StrokeStyleKind, ToolKind, ToolbarConfig, ToolbarItem, ToolbarOrientation,
    ToolbarPosition, apply_toolbar_item,
};
use parking_lot::Mutex;
use std::cell::RefCell;
use std::mem::size_of;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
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
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_GUI_FONT,
    DEFAULT_PITCH, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW,
    EndPaint, FF_DONTCARE, FW_NORMAL, FillRect, FrameRect, GetDC, GetStockObject,
    GetTextExtentPoint32W, HBRUSH, HFONT, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    ReleaseDC, SRCCOPY, ScreenToClient, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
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
    HMENU, HTCAPTION, HWND_TOPMOST, IDC_HAND, IDC_SIZEALL, KillTimer, LWA_ALPHA, LoadCursorW,
    LoadIconW, MA_NOACTIVATE, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED,
    PostMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SetCursor, SetForegroundWindow, SetLayeredWindowAttributes, SetTimer,
    SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    WM_APP, WM_CAPTURECHANGED, WM_CREATE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCDESTROY, WM_NCHITTEST, WM_NCMOUSEMOVE, WM_NULL, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
    WM_SETTINGCHANGE, WM_SHOWWINDOW, WM_SYSCOLORCHANGE, WM_THEMECHANGED, WM_TIMER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, w};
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
pub(crate) const WM_APP_REFRESH_APPEARANCE: u32 = WM_APP + 6;
pub(crate) const WM_APP_RELOAD_TOOLBAR: u32 = WM_APP + 7;

/// Overlay command ID: toggle freeze/zoom mode.
pub const EXEC_ACTION_TOGGLE_FREEZE_ZOOM: usize = 1;
/// Overlay command ID: toggle overlay visibility.
pub const EXEC_ACTION_TOGGLE_OVERLAY: usize = 2;
/// Overlay command ID: quit application.
pub const EXEC_ACTION_QUIT: usize = 3;
/// Overlay command ID: copy screenshot to clipboard.
pub const EXEC_ACTION_SCREENSHOT: usize = 4;
/// Overlay command ID: save snapshot as PNG.
pub const EXEC_ACTION_SAVE_PNG: usize = 5;
/// Overlay command ID: export session as PDF.
pub const EXEC_ACTION_EXPORT_PDF: usize = 6;
/// Overlay command ID: capture loupe region.
pub const EXEC_ACTION_CAPTURE_LOUPE: usize = 7;
/// Overlay command ID: toggle magnifier loupe.
pub const EXEC_ACTION_TOGGLE_LOUPE: usize = 8;
/// Overlay command ID: open settings dialog.
pub const EXEC_ACTION_OPEN_SETTINGS: usize = 9;
/// Overlay command ID: toggle camera bubble.
pub const EXEC_ACTION_TOGGLE_CAMERA: usize = 10;
/// Overlay command ID: clear drawing board.
pub const EXEC_ACTION_CLEAR_BOARD: usize = 11;

const TIMER_TOOLBAR_ANIM: usize = 1;
const ANIM_TIMER_MS: u32 = 16;
const TIMER_TOOLBAR_SAVE_CFG: usize = 2;
const SAVE_CFG_DEBOUNCE_MS: u32 = 600;

// Right-click menu command IDs
const IDM_TB_COMPACT: usize = 5001;
const IDM_TB_STEALTH: usize = 5002;
const IDM_TB_AUTO_HIDE: usize = 5003;
const IDM_TB_SHAPE_FILL: usize = 5004;
const IDM_TB_OPEN_SETTINGS: usize = 5005;
const IDM_TB_SCALE_80: usize = 5010;
const IDM_TB_SCALE_100: usize = 5011;
const IDM_TB_SCALE_125: usize = 5012;
const IDM_TB_SCALE_150: usize = 5013;
const IDM_TB_POS_BOTTOM_CENTER: usize = 5020;
const IDM_TB_POS_TOP_CENTER: usize = 5021;
const IDM_TB_POS_TOP_RIGHT: usize = 5022;
const IDM_TB_POS_BOTTOM_RIGHT: usize = 5023;
const IDM_TB_POS_TOP_LEFT: usize = 5024;
const IDM_TB_POS_BOTTOM_LEFT: usize = 5025;
const IDM_TB_ORIENT_HORIZ: usize = 5026;
const IDM_TB_ORIENT_VERT: usize = 5027;
const IDM_TB_THEME_SYSTEM: usize = 5040;
const IDM_TB_THEME_DARK: usize = 5041;
const IDM_TB_THEME_LIGHT: usize = 5042;
const IDM_TB_THEME_HC: usize = 5043;
const IDM_TB_LANG_SYSTEM: usize = 5050;
const IDM_TB_LANG_EN: usize = 5051;
const IDM_TB_LANG_ES: usize = 5052;
const IDM_TB_RESET: usize = 5030;
const IDM_TB_QUIT: usize = 5031;

static MONOTONIC_EPOCH: OnceLock<Instant> = OnceLock::new();

#[inline]
fn monotonic_now_ms() -> u64 {
    MONOTONIC_EPOCH
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
}

#[inline]
pub(crate) fn resolve_theme_from_config(theme: ToolbarTheme, force_hc: bool) -> ResolvedTheme {
    if force_hc {
        return ResolvedTheme::HighContrast;
    }
    match theme {
        ToolbarTheme::System => super::detect_system_theme(),
        ToolbarTheme::Dark => ResolvedTheme::Dark,
        ToolbarTheme::Light => ResolvedTheme::Light,
        ToolbarTheme::HighContrast => ResolvedTheme::HighContrast,
    }
}

#[inline]
pub(crate) fn resolve_locale_from_setting(setting: LanguageSetting) -> Locale {
    setting.resolve(super::detect_system_locale())
}

#[inline]
pub(crate) fn resolve_reduced_motion(pref: MotionPreference) -> bool {
    match pref {
        MotionPreference::System => super::detect_system_reduced_motion(),
        MotionPreference::Reduced => true,
        MotionPreference::Full => false,
    }
}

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
        let v = |x: f32, y: f32| Vector2 { x, y };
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
    palette: ToolbarPalette,
    bg_brush: Option<HBRUSH>,
    border_brush: Option<HBRUSH>,
    cached_bg: ColorRgba,
    cached_border: ColorRgba,
}

impl TooltipState {
    fn ensure_brushes(&mut self) -> (HBRUSH, HBRUSH) {
        if self.bg_brush.is_none() || self.cached_bg != self.palette.tooltip_bg {
            if let Some(old) = self.bg_brush.take() {
                // SAFETY: Deleting previously cached tooltip background GDI brush.
                unsafe {
                    let _ = DeleteObject(old.into());
                }
            }
            // SAFETY: Creating cached GDI brush for tooltip background.
            self.bg_brush =
                Some(unsafe { CreateSolidBrush(color_to_colorref(self.palette.tooltip_bg)) });
            self.cached_bg = self.palette.tooltip_bg;
        }
        if self.border_brush.is_none() || self.cached_border != self.palette.tooltip_border {
            if let Some(old) = self.border_brush.take() {
                // SAFETY: Deleting previously cached tooltip border GDI brush.
                unsafe {
                    let _ = DeleteObject(old.into());
                }
            }
            // SAFETY: Creating cached GDI brush for tooltip border.
            self.border_brush =
                Some(unsafe { CreateSolidBrush(color_to_colorref(self.palette.tooltip_border)) });
            self.cached_border = self.palette.tooltip_border;
        }
        (
            self.bg_brush.unwrap_or_default(),
            self.border_brush.unwrap_or_default(),
        )
    }
}

impl Drop for TooltipState {
    fn drop(&mut self) {
        if let Some(hfont) = self.font.take() {
            // SAFETY: Destroying owned GDI HFONT created via `CreateFontW`.
            unsafe {
                let _ = DeleteObject(hfont.into());
            }
        }
        if let Some(b) = self.bg_brush.take() {
            // SAFETY: Destroying cached tooltip background brush.
            unsafe {
                let _ = DeleteObject(b.into());
            }
        }
        if let Some(b) = self.border_brush.take() {
            // SAFETY: Destroying cached tooltip border brush.
            unsafe {
                let _ = DeleteObject(b.into());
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

#[derive(Clone, Copy)]
struct PendingAppearance {
    theme: ToolbarTheme,
    language: LanguageSetting,
    motion_pref: MotionPreference,
    high_contrast: bool,
    debounce_ms: u64,
    auto_hide_while_drawing: bool,
}

struct ToolbarState {
    engine: Arc<Mutex<CapInkEngine>>,
    overlay_hwnd: HWND,
    monitor: MonitorRect,
    work_rect: (i32, i32, u32, u32),
    responsive: ResponsiveToolbarLayout,
    pending_monitor: Arc<Mutex<Option<MonitorRect>>>,
    pending_appearance: Arc<Mutex<Option<PendingAppearance>>>,
    pending_reload: Arc<Mutex<Option<(ToolbarConfig, HotkeyProfile, bool)>>>,
    live_appearance: Arc<Mutex<PendingAppearance>>,
    config: ToolbarConfig,
    config_path: Option<PathBuf>,
    hotkeys: HotkeyProfile,
    slots: Vec<ToolbarSlot>,
    visibility: CaptureVisibility,
    palette: Vec<ColorRgba>,
    theme_palette: ToolbarPalette,
    language_setting: LanguageSetting,
    locale: Locale,
    motion_pref: MotionPreference,
    high_contrast: bool,
    debouncer: ActionDebouncer,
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
    d2d_recreate_backoff_until: Option<Instant>,
    round_stroke: Option<ID2D1StrokeStyle>,
    cached_icons: Option<CachedIconGeometries>,
}

/// Handle to the floating non-activating Win32 toolbar window.
#[derive(Clone)]
pub struct ToolbarWindow {
    /// Underlying Win32 window handle.
    pub hwnd: HWND,
    pending_monitor: Arc<Mutex<Option<MonitorRect>>>,
    pending_appearance: Arc<Mutex<Option<PendingAppearance>>>,
    pending_reload: Arc<Mutex<Option<(ToolbarConfig, HotkeyProfile, bool)>>>,
    live_appearance: Arc<Mutex<PendingAppearance>>,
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
    locale: Locale,
    palette: ToolbarPalette,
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
            palette,
            bg_brush: None,
            border_brush: None,
            cached_bg: palette.tooltip_bg,
            cached_border: palette.tooltip_border,
        }));
        let tip_title = to_wide_z(tr(locale, UiKey::WindowTooltipTitle));

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            class_name,
            PCWSTR(tip_title.as_ptr()),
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
    catch_panic(
        "tooltip",
        || {
            // SAFETY: Dispatching tooltip window message inside a panic-safe FFI boundary.
            unsafe { tooltip_wnd_proc_inner(hwnd, msg, wparam, lparam) }
        },
        || {
            // SAFETY: Falling back to default Win32 proc if tooltip WndProc panics.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        },
    )
}

unsafe fn tooltip_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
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

    // Messages that never touch `TooltipState` are answered without ever
    // materializing a reference to it: both `BeginPaint` (in the WM_PAINT
    // arm below) and the default window procedure can dispatch messages
    // synchronously back into this procedure on the same thread, so a
    // `&mut TooltipState` held across either call would overlap with the
    // `&mut` created by the reentrant invocation (#184).
    match msg {
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => {}
    }

    // SAFETY: Reading live `TooltipState` pointer stored in `GWLP_USERDATA`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TooltipState };
    if ptr.is_null() {
        // SAFETY: Forwarding messages before WM_CREATE / after WM_NCDESTROY to default Win32 proc.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    match msg {
        WM_PAINT => {
            // SAFETY: Double-buffered GDI paint for crisp tooltip pill.
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                if GetWindowRect(hwnd, &mut rc).is_ok() {
                    // SAFETY: `ptr` is uniquely owned by `hwnd` on the UI thread
                    // until `WM_NCDESTROY`. The reference is created only after
                    // `BeginPaint` returns, and none of the GDI calls below
                    // dispatch messages back into this procedure, so no second
                    // overlapping `&mut` can exist while it is alive.
                    let st = &mut *ptr;
                    let w = (rc.right - rc.left).max(1);
                    let h = (rc.bottom - rc.top).max(1);
                    let mem_dc = CreateCompatibleDC(Some(hdc));
                    let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
                    let prev_bmp = SelectObject(mem_dc, mem_bmp.into());

                    let (bg_brush, border_brush) = st.ensure_brushes();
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
                    let _ = SetTextColor(mem_dc, color_to_colorref(st.palette.tooltip_fg));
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
    let (tip_hwnd, label, layout, orientation, work_rect, theme_palette) = {
        let Ok(st) = rc.try_borrow() else {
            return;
        };
        let Some(tip_hwnd) = st.tooltip_hwnd else {
            return;
        };
        let Some(&slot) = st.slots.get(idx) else {
            return;
        };
        let label = button_tooltip_for_slot_localized(
            slot,
            st.config.compact,
            Some(&st.hotkeys),
            st.locale,
        );
        (
            tip_hwnd,
            label,
            st.responsive,
            st.config.orientation,
            st.work_rect,
            st.theme_palette,
        )
    };

    if label.is_empty() {
        hide_tooltip(rc);
        return;
    }

    let (left_f, top_f, right_f, bottom_f) = slot_rect_px_oriented(idx, layout, orientation);
    let s = layout.effective_scale;
    let desired_font_height = -((12.0 * s).round().max(10.0) as i32);

    // SAFETY: Querying text metrics, positioning tooltip above/below hovered slot within work rect bounds.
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
            tip.palette = theme_palette;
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

        let (wx, wy, ww, wh) = work_rect;
        let max_tip_w = (ww as i32).saturating_sub(8).max(40);
        let pad_x = (12.0 * s).round() as i32;
        let pad_y = (8.0 * s).round() as i32;
        let tip_w = (text_sz.cx + pad_x * 2).clamp(40, max_tip_w);
        let tip_h = (text_sz.cy + pad_y).max(20);
        let gap = (6.0 * s).round() as i32;

        let mon_left = wx + 4;
        let mon_right = wx + (ww as i32) - tip_w - 4;
        let mon_top = wy + 4;
        let mon_bottom = wy + (wh as i32) - tip_h - 4;

        let (tip_x, tip_y) = match orientation {
            ToolbarOrientation::Horizontal => {
                let slot_cx = tb_rc.left + ((left_f + right_f) * 0.5).round() as i32;
                let tx = (slot_cx - tip_w / 2).clamp(mon_left, mon_right.max(mon_left));
                let above_y = tb_rc.top - tip_h - gap;
                let ty = if above_y >= mon_top {
                    above_y
                } else {
                    (tb_rc.bottom + gap).min(mon_bottom.max(mon_top))
                };
                (tx, ty)
            }
            ToolbarOrientation::Vertical => {
                let slot_cy = tb_rc.top + ((top_f + bottom_f) * 0.5).round() as i32;
                let ty = (slot_cy - tip_h / 2).clamp(mon_top, mon_bottom.max(mon_top));
                let left_x = tb_rc.left - tip_w - gap;
                let tx = if left_x >= mon_left {
                    left_x
                } else {
                    (tb_rc.right + gap).min(mon_right.max(mon_left))
                };
                (tx, ty)
            }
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
    /// Creates the floating toolbar window using default configuration.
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

    /// Creates the floating toolbar window with explicit palette and origin.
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

    /// Creates the floating toolbar window initialized from `app_config`.
    #[allow(clippy::too_many_arguments)]
    pub fn create_with_app_config(
        hinstance: HINSTANCE,
        engine: Arc<Mutex<CapInkEngine>>,
        overlay_hwnd: HWND,
        monitor: MonitorRect,
        app_config: &AppConfig,
        config_path: Option<PathBuf>,
        hotkeys: Option<&HotkeyProfile>,
    ) -> Result<Self, PlatformError> {
        let mut clean = app_config.clone();
        clean.sanitize();
        Self::create_internal(
            hinstance,
            engine,
            overlay_hwnd,
            monitor,
            clean.toolbar,
            clean.palette.colors,
            config_path,
            hotkeys,
            LanguageSetting::from_str_lossy(&clean.system.language),
            clean.accessibility.reduced_motion,
            clean.accessibility.high_contrast,
            clean.accessibility.debounce_ms,
        )
    }

    /// Creates the floating toolbar window with explicit `toolbar_config` and persistence path.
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
        Self::create_internal(
            hinstance,
            engine,
            overlay_hwnd,
            monitor,
            toolbar_config,
            palette,
            config_path,
            hotkeys,
            LanguageSetting::System,
            MotionPreference::System,
            false,
            220,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn create_internal(
        hinstance: HINSTANCE,
        engine: Arc<Mutex<CapInkEngine>>,
        overlay_hwnd: HWND,
        monitor: MonitorRect,
        mut toolbar_config: ToolbarConfig,
        palette: Vec<ColorRgba>,
        config_path: Option<PathBuf>,
        hotkeys: Option<&HotkeyProfile>,
        language_setting: LanguageSetting,
        motion_pref: MotionPreference,
        high_contrast: bool,
        debounce_ms: u64,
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
        let pending_appearance = Arc::new(Mutex::new(None));
        let pending_reload = Arc::new(Mutex::new(None));
        let live_appearance = Arc::new(Mutex::new(PendingAppearance {
            theme: toolbar_config.theme,
            language: language_setting,
            motion_pref,
            high_contrast,
            debounce_ms,
            auto_hide_while_drawing: toolbar_config.auto_hide_while_drawing,
        }));
        let resolved_theme = resolve_theme_from_config(toolbar_config.theme, high_contrast);
        let theme_palette = ToolbarPalette::for_theme(resolved_theme);
        let locale = resolve_locale_from_setting(language_setting);
        let reduced_motion = resolve_reduced_motion(motion_pref);

        // SAFETY: Creating independent floating owned toolbar window (`WS_EX_NOACTIVATE`) with capture exclusion.
        unsafe {
            let class_name = w!("CapInkStealthToolbar");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(toolbar_wnd_proc),
                hInstance: hinstance,
                hIcon: LoadIconW(Some(hinstance), PCWSTR(std::ptr::without_provenance(1)))
                    .unwrap_or_default(),
                hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let initial_dpi = GetDpiForWindow(overlay_hwnd).max(96);
            let work_rect = super::monitors::work_rect_for_monitor(&monitor);
            let (wx, wy, ww, wh) = work_rect;
            let orientation = toolbar_config.orientation;
            let responsive = compute_responsive_toolbar_layout_oriented(
                slots.len(),
                initial_dpi,
                toolbar_config.scale,
                ww,
                wh,
                orientation,
            );
            let (origin_x, origin_y) = compute_toolbar_origin_responsive(
                wx,
                wy,
                ww,
                wh,
                toolbar_config.position,
                responsive,
            );
            let (d2d_factory, round_stroke) = create_d2d_factory_and_stroke();
            let cached_icons = d2d_factory.as_ref().map(CachedIconGeometries::build);
            let mut anim =
                ToolbarAnimState::new(&slots, initial_tool, initial_dpi, toolbar_config.scale);
            anim.set_reduced_motion(reduced_motion);
            anim.sync_layout_oriented(&slots, responsive, orientation);

            // Ownership (`Option<Rc<RefCell<ToolbarState>>>`) guarantees zero leaks even if `CreateWindowExW` fails.
            let mut init_state = Some(Rc::new(RefCell::new(ToolbarState {
                engine,
                overlay_hwnd,
                monitor,
                work_rect,
                responsive,
                pending_monitor: Arc::clone(&pending_monitor),
                pending_appearance: Arc::clone(&pending_appearance),
                pending_reload: Arc::clone(&pending_reload),
                live_appearance: Arc::clone(&live_appearance),
                config: toolbar_config,
                config_path,
                hotkeys: resolved_hotkeys,
                slots,
                visibility,
                palette,
                theme_palette,
                language_setting,
                locale,
                motion_pref,
                high_contrast,
                debouncer: ActionDebouncer::new(debounce_ms),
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
                d2d_recreate_backoff_until: None,
                round_stroke,
                cached_icons,
            })));

            let mut ex_style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            if toolbar_opacity < 0.999 {
                ex_style |= WS_EX_LAYERED;
            }
            let tb_title = to_wide_z(tr(locale, UiKey::WindowToolbarTitle));

            let hwnd = CreateWindowExW(
                ex_style,
                class_name,
                PCWSTR(tb_title.as_ptr()),
                WS_POPUP,
                origin_x,
                origin_y,
                responsive.total_w,
                responsive.total_h,
                Some(overlay_hwnd), // Owner HWND ensures toolbar always stays above overlay in Z-order
                None,
                Some(hinstance),
                Some((&mut init_state as *mut Option<Rc<RefCell<ToolbarState>>>).cast()),
            )
            .map_err(|e| PlatformError::Os(e.to_string()))?;

            apply_rounded_corners(hwnd);
            apply_capture_visibility(hwnd, visibility);
            apply_toolbar_opacity(hwnd, toolbar_opacity);

            let tip_hwnd =
                create_tooltip_window(hinstance, hwnd, visibility, locale, theme_palette);
            if let Some(rc) = clone_toolbar_rc(hwnd) {
                let live_dpi = GetDpiForWindow(hwnd).max(96);
                let reposition = {
                    let Ok(mut st) = rc.try_borrow_mut() else {
                        return Ok(Self {
                            hwnd,
                            pending_monitor,
                            pending_appearance,
                            live_appearance,
                            pending_reload,
                        });
                    };
                    st.tooltip_hwnd = tip_hwnd;
                    if live_dpi != initial_dpi {
                        st.dpi = live_dpi;
                        let st_ref: &mut ToolbarState = &mut st;
                        let work2 = super::monitors::work_rect_for_monitor(&st_ref.monitor);
                        st_ref.work_rect = work2;
                        let (wx2, wy2, ww2, wh2) = work2;
                        let orient2 = st_ref.config.orientation;
                        let resp2 = compute_responsive_toolbar_layout_oriented(
                            st_ref.slots.len(),
                            live_dpi,
                            st_ref.config.scale,
                            ww2,
                            wh2,
                            orient2,
                        );
                        st_ref.responsive = resp2;
                        let (nx, ny) = compute_toolbar_origin_responsive(
                            wx2,
                            wy2,
                            ww2,
                            wh2,
                            st_ref.config.position,
                            resp2,
                        );
                        st_ref
                            .anim
                            .sync_layout_oriented(&st_ref.slots, resp2, orient2);
                        Some((nx, ny, resp2.total_w, resp2.total_h))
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
                pending_appearance,
                pending_reload,
                live_appearance,
            })
        }
    }

    pub(crate) fn appearance_snapshot(
        &self,
    ) -> (ToolbarTheme, LanguageSetting, MotionPreference, bool) {
        let guard = self.live_appearance.lock();
        (
            guard.theme,
            guard.language,
            guard.motion_pref,
            guard.high_contrast,
        )
    }

    pub(crate) fn auto_hide_while_drawing(&self) -> bool {
        self.live_appearance.lock().auto_hide_while_drawing
    }

    pub(crate) fn set_auto_hide_while_drawing(&self, auto_hide: bool) {
        self.live_appearance.lock().auto_hide_while_drawing = auto_hide;
    }

    /// Updates theme, locale, reduced-motion, and debounce settings cleanly on the toolbar thread.
    pub fn refresh_appearance(
        &self,
        theme: ToolbarTheme,
        language: LanguageSetting,
        motion_pref: MotionPreference,
        high_contrast: bool,
        debounce_ms: u64,
    ) {
        let auto_hide = self.live_appearance.lock().auto_hide_while_drawing;
        let app = PendingAppearance {
            theme,
            language,
            motion_pref,
            high_contrast,
            debounce_ms,
            auto_hide_while_drawing: auto_hide,
        };
        *self.live_appearance.lock() = app;
        *self.pending_appearance.lock() = Some(app);
        // SAFETY: Posting appearance refresh message to toolbar HWND.
        unsafe {
            let _ = PostMessageW(
                Some(self.hwnd),
                WM_APP_REFRESH_APPEARANCE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }

    /// Reloads updated toolbar items/options and mnemonic hotkey profile tooltips cleanly on the UI thread.
    pub fn reload_config_and_hotkeys(
        &self,
        cfg: &ToolbarConfig,
        hotkeys: &HotkeyProfile,
        reset_items: bool,
    ) {
        *self.pending_reload.lock() = Some((cfg.clone(), hotkeys.clone(), reset_items));
        // SAFETY: Posting toolbar config + hotkey reload message to the live toolbar HWND.
        unsafe {
            let _ = PostMessageW(Some(self.hwnd), WM_APP_RELOAD_TOOLBAR, WPARAM(0), LPARAM(0));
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

/// Applies capture visibility affinity (`WDA_EXCLUDEFROMCAPTURE` or `WDA_NONE`) to `hwnd`.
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
    // Queue the write: disk I/O (OS lock + sync_all + rename retries) must
    // not block the UI thread or run under engine/state locks (#190).
    let tb_cfg = tb_cfg.clone();
    AppConfig::enqueue_update_locked(path, move |cfg| cfg.toolbar = tb_cfg.clone());
}

/// Owned copy of the engine tool-width values persisted by
/// [`save_toolbar_engine_widths`]. Built under the engine lock (cheap field
/// reads) so the disk write can run on the writer thread after every lock
/// has been dropped (#190).
struct EngineWidthsSnapshot {
    base_pen_width_dip: f32,
    highlighter_width_dip: f32,
    laser_width_dip: f32,
    shape_width_dip: f32,
    eraser_radius_norm: f32,
    text_font_size_dip: f32,
    step_badge_radius_dip: f32,
    per_tool_widths: std::collections::BTreeMap<ToolKind, f32>,
    spotlight_radius_norm: f32,
    loupe_scale: f32,
}

fn engine_widths_snapshot(eng: &CapInkEngine) -> EngineWidthsSnapshot {
    EngineWidthsSnapshot {
        base_pen_width_dip: eng.config.base_pen_width_dip,
        highlighter_width_dip: eng.config.highlighter_width_dip,
        laser_width_dip: eng.laser_width_dip(),
        shape_width_dip: eng.shape_width_dip(),
        eraser_radius_norm: eng.eraser_radius_norm(),
        text_font_size_dip: eng.text_font_size_dip(),
        step_badge_radius_dip: eng.step_badge_radius_dip(),
        per_tool_widths: eng.per_tool_widths().clone(),
        spotlight_radius_norm: eng.spotlight_radius_norm(),
        loupe_scale: eng.loupe_scale,
    }
}

fn save_toolbar_engine_widths(path: Option<&PathBuf>, snap: EngineWidthsSnapshot) {
    let Some(path) = path else {
        return;
    };
    AppConfig::enqueue_update_locked(path, move |cfg| {
        cfg.tools.base_pen_width_dip = snap.base_pen_width_dip;
        cfg.tools.highlighter_width_dip = snap.highlighter_width_dip;
        cfg.tools.laser_width_dip = snap.laser_width_dip;
        cfg.tools.shape_width_dip = snap.shape_width_dip;
        cfg.tools.eraser_radius_norm = snap.eraser_radius_norm;
        cfg.tools.text_font_size_dip = snap.text_font_size_dip;
        cfg.tools.step_badge_radius_dip = snap.step_badge_radius_dip;
        cfg.tools.per_tool_widths = snap.per_tool_widths.clone();
        cfg.canvas.spotlight.radius_norm = snap.spotlight_radius_norm;
        cfg.canvas.loupe_scale = snap.loupe_scale;
    });
}

fn apply_toolbar_layout_change(hwnd: HWND, rc: &Rc<RefCell<ToolbarState>>) {
    let (visibility, tip_hwnd, work_rect, pos, layout, opacity) = {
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
        let resolved_theme = resolve_theme_from_config(st.config.theme, st.high_contrast);
        st.theme_palette = ToolbarPalette::for_theme(resolved_theme);
        st.locale = resolve_locale_from_setting(st.language_setting);
        let reduced_motion = resolve_reduced_motion(st.motion_pref);
        st.work_rect = super::monitors::work_rect_for_monitor(&st.monitor);
        let (_, _, ww, wh) = st.work_rect;
        let orientation = st.config.orientation;
        st.responsive = compute_responsive_toolbar_layout_oriented(
            st.slots.len(),
            st.dpi,
            st.config.scale,
            ww,
            wh,
            orientation,
        );
        let active_tool = {
            let mut eng = st.engine.lock();
            eng.toolbar_excluded_from_capture = st.config.excluded_from_capture;
            eng.active_tool
        };
        let st_ref: &mut ToolbarState = &mut st;
        st_ref.anim.set_reduced_motion(reduced_motion);
        st_ref.anim.reset_for_slots_oriented(
            &st_ref.slots,
            active_tool,
            st_ref.responsive,
            orientation,
        );
        st_ref
            .anim
            .sync_layout_oriented(&st_ref.slots, st_ref.responsive, orientation);
        (
            st.visibility,
            st.tooltip_hwnd,
            st.work_rect,
            st.config.position,
            st.responsive,
            st.config.opacity,
        )
    };

    apply_capture_visibility(hwnd, visibility);
    if let Some(tip) = tip_hwnd {
        apply_capture_visibility(tip, visibility);
    }
    apply_toolbar_opacity(hwnd, opacity);

    let (wx, wy, ww, wh) = work_rect;
    let (nx, ny) = compute_toolbar_origin_responsive(wx, wy, ww, wh, pos, layout);

    // SAFETY: Resizing and repositioning toolbar HWND without holding a `RefCell` borrow.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            nx,
            ny,
            layout.total_w,
            layout.total_h,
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
            width: layout.total_w.max(1) as u32,
            height: layout.total_h.max(1) as u32,
        };
        // SAFETY: Resizing Direct2D render target to match new toolbar bounds.
        if unsafe { rt.Resize(&sz) }.is_err() {
            st.d2d_target = None;
            st.d2d_brush = None;
        }
    }

    // SAFETY: Updating localized window titles and requesting repaint after layout update.
    let (tb_title_wide, tip_upd) = if let Ok(st) = rc.try_borrow() {
        (
            to_wide_z(tr(st.locale, UiKey::WindowToolbarTitle)),
            st.tooltip_hwnd
                .map(|t| (t, to_wide_z(tr(st.locale, UiKey::WindowTooltipTitle)))),
        )
    } else {
        (Vec::new(), None)
    };
    // SAFETY: Updating toolbar and tooltip window titles and invalidating toolbar client rect.
    unsafe {
        if !tb_title_wide.is_empty() {
            let _ = SetWindowTextW(hwnd, PCWSTR(tb_title_wide.as_ptr()));
        }
        if let Some((tip, tip_title)) = tip_upd {
            let _ = SetWindowTextW(tip, PCWSTR(tip_title.as_ptr()));
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    sync_toolbar_timer(hwnd, rc);
}

#[inline]
fn debounce_key_for_slot(slot: ToolbarSlot) -> DebounceKey {
    match slot {
        ToolbarSlot::ToggleCompact => DebounceKey::ToggleCompact,
        ToolbarSlot::Item(ToolbarItem::FreezeZoom) => DebounceKey::ToggleFreezeZoom,
        ToolbarSlot::Item(ToolbarItem::BoardMode) => DebounceKey::CycleBoardMode,
        ToolbarSlot::Item(ToolbarItem::GridStyle) => DebounceKey::CycleGridStyle,
        ToolbarSlot::Item(ToolbarItem::ClearBoard) => DebounceKey::ClearBoard,
        ToolbarSlot::Item(ToolbarItem::Rainbow) => DebounceKey::ToggleRainbowInk,
        ToolbarSlot::Item(ToolbarItem::CursorHalo) => DebounceKey::ToggleCursorHighlight,
        ToolbarSlot::Item(ToolbarItem::Camera) => DebounceKey::ToggleCameraBubble,
        ToolbarSlot::Item(ToolbarItem::StealthCapture) => DebounceKey::ToggleStealthCapture,
        ToolbarSlot::Item(ToolbarItem::ClickThrough) => DebounceKey::ToggleClickThrough,
        ToolbarSlot::Item(ToolbarItem::HideOrQuit) => DebounceKey::HideOrQuit,
        _ => DebounceKey::Repeatable,
    }
}

fn execute_slot_action(hwnd: HWND, rc: &Rc<RefCell<ToolbarState>>, idx: usize) {
    let slot_opt = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        let Some(&slot) = st.slots.get(idx) else {
            return;
        };
        if !st
            .debouncer
            .try_trigger(debounce_key_for_slot(slot), monotonic_now_ms())
        {
            return;
        }
        Some(slot)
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

    let (overlay_hwnd, effect, stealth_update, is_loupe_item, widths_save) = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        let (effect, active_tool_after, excluded_after, widths_snap) = {
            let mut eng = st.engine.lock();
            let eff = apply_toolbar_item(&mut eng, &st.palette, item, shift_held);
            // Snapshot under the locks; the disk write is queued after
            // both locks are dropped (#190).
            let widths_snap = if matches!(
                item,
                ToolbarItem::DecreaseWidth | ToolbarItem::IncreaseWidth | ToolbarItem::WidthCycle
            ) {
                Some(engine_widths_snapshot(&eng))
            } else {
                None
            };
            (
                eff,
                eng.active_tool,
                eng.toolbar_excluded_from_capture,
                widths_snap,
            )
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
        st_ref.anim.set_active_tool_oriented(
            &st_ref.slots,
            active_tool_after,
            st_ref.responsive,
            st_ref.config.orientation,
        );
        let widths_save = widths_snap.map(|snap| (st_ref.config_path.clone(), snap));
        (
            st_ref.overlay_hwnd,
            effect,
            stealth_update,
            matches!(item, ToolbarItem::Loupe),
            widths_save,
        )
    };

    if let Some((cfg_path, snap)) = widths_save {
        save_toolbar_engine_widths(cfg_path.as_ref(), snap);
    }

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
                let code = if is_loupe_item {
                    EXEC_ACTION_CAPTURE_LOUPE
                } else {
                    EXEC_ACTION_TOGGLE_FREEZE_ZOOM
                };
                let _ = PostMessageW(
                    Some(overlay_hwnd),
                    WM_APP_EXEC_ACTION,
                    WPARAM(code),
                    LPARAM(0),
                );
            }
            HostEffect::ScreenshotClipboard => {
                let _ = PostMessageW(
                    Some(overlay_hwnd),
                    WM_APP_EXEC_ACTION,
                    WPARAM(EXEC_ACTION_SCREENSHOT),
                    LPARAM(0),
                );
            }
            HostEffect::SaveSnapshotPng => {
                let _ = PostMessageW(
                    Some(overlay_hwnd),
                    WM_APP_EXEC_ACTION,
                    WPARAM(EXEC_ACTION_SAVE_PNG),
                    LPARAM(0),
                );
            }
            HostEffect::ExportPdf => {
                let _ = PostMessageW(
                    Some(overlay_hwnd),
                    WM_APP_EXEC_ACTION,
                    WPARAM(EXEC_ACTION_EXPORT_PDF),
                    LPARAM(0),
                );
            }
            HostEffect::OpenSettings => {
                let _ = PostMessageW(
                    Some(overlay_hwnd),
                    WM_APP_EXEC_ACTION,
                    WPARAM(EXEC_ACTION_OPEN_SETTINGS),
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
                let persist = matches!(
                    item,
                    ToolbarItem::Rainbow
                        | ToolbarItem::CursorHalo
                        | ToolbarItem::Camera
                        | ToolbarItem::BoardMode
                        | ToolbarItem::GridStyle
                        | ToolbarItem::ToggleFill
                        | ToolbarItem::StrokeStyle
                );
                let _ = PostMessageW(
                    Some(overlay_hwnd),
                    WM_APP_SYNC_AND_RENDER,
                    WPARAM(usize::from(persist)),
                    LPARAM(0),
                );
            }
            HostEffect::None | HostEffect::SwitchMonitor(_) => {}
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

unsafe fn append_tb_item(hmenu: HMENU, checked: bool, cmd_id: usize, text: &str) {
    let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
    let wide = to_wide_z(text);
    // SAFETY: Valid `HMENU` and NUL-terminated UTF-16 buffer live for duration of `AppendMenuW`.
    let _ = unsafe { AppendMenuW(hmenu, flags, cmd_id, PCWSTR(wide.as_ptr())) };
}

#[allow(clippy::too_many_arguments)]
fn build_toolbar_context_menu(
    compact: bool,
    excluded_from_capture: bool,
    auto_hide_while_drawing: bool,
    shape_filled: bool,
    scale: f32,
    position: ToolbarPosition,
    orientation: ToolbarOrientation,
    theme: ToolbarTheme,
    language: LanguageSetting,
    locale: Locale,
) -> Option<HMENU> {
    // SAFETY: Creating and populating a localized native Win32 toolbar customization popup menu.
    unsafe {
        let hmenu = CreatePopupMenu().ok()?;

        append_tb_item(
            hmenu,
            compact,
            IDM_TB_COMPACT,
            tr(locale, UiKey::MenuCompactMode),
        );
        append_tb_item(
            hmenu,
            excluded_from_capture,
            IDM_TB_STEALTH,
            tr(locale, UiKey::MenuHideFromCaptureObs),
        );
        append_tb_item(
            hmenu,
            auto_hide_while_drawing,
            IDM_TB_AUTO_HIDE,
            tr(locale, UiKey::MenuAutoHideDrawing),
        );

        if let Ok(scale_menu) = CreatePopupMenu() {
            append_tb_item(
                scale_menu,
                (scale - 0.8).abs() < 0.05,
                IDM_TB_SCALE_80,
                "80%",
            );
            append_tb_item(
                scale_menu,
                (scale - 1.0).abs() < 0.05,
                IDM_TB_SCALE_100,
                "100%",
            );
            append_tb_item(
                scale_menu,
                (scale - 1.25).abs() < 0.05,
                IDM_TB_SCALE_125,
                "125%",
            );
            append_tb_item(
                scale_menu,
                (scale - 1.5).abs() < 0.05,
                IDM_TB_SCALE_150,
                "150%",
            );
            let title = to_wide_z(tr(locale, UiKey::MenuScale));
            if AppendMenuW(
                hmenu,
                MF_POPUP,
                scale_menu.0 as usize,
                PCWSTR(title.as_ptr()),
            )
            .is_err()
            {
                let _ = DestroyMenu(scale_menu);
            }
        }

        if let Ok(pos_menu) = CreatePopupMenu() {
            append_tb_item(
                pos_menu,
                matches!(position, ToolbarPosition::BottomCenter),
                IDM_TB_POS_BOTTOM_CENTER,
                tr(locale, UiKey::PosBottomCenter),
            );
            append_tb_item(
                pos_menu,
                matches!(position, ToolbarPosition::TopCenter),
                IDM_TB_POS_TOP_CENTER,
                tr(locale, UiKey::PosTopCenter),
            );
            append_tb_item(
                pos_menu,
                matches!(position, ToolbarPosition::TopLeft),
                IDM_TB_POS_TOP_LEFT,
                tr(locale, UiKey::PosTopLeft),
            );
            append_tb_item(
                pos_menu,
                matches!(position, ToolbarPosition::TopRight),
                IDM_TB_POS_TOP_RIGHT,
                tr(locale, UiKey::PosTopRight),
            );
            append_tb_item(
                pos_menu,
                matches!(position, ToolbarPosition::BottomLeft),
                IDM_TB_POS_BOTTOM_LEFT,
                tr(locale, UiKey::PosBottomLeft),
            );
            append_tb_item(
                pos_menu,
                matches!(position, ToolbarPosition::BottomRight),
                IDM_TB_POS_BOTTOM_RIGHT,
                tr(locale, UiKey::PosBottomRight),
            );
            let title = to_wide_z(tr(locale, UiKey::MenuPosition));
            if AppendMenuW(hmenu, MF_POPUP, pos_menu.0 as usize, PCWSTR(title.as_ptr())).is_err() {
                let _ = DestroyMenu(pos_menu);
            }
        }

        if let Ok(orient_menu) = CreatePopupMenu() {
            append_tb_item(
                orient_menu,
                matches!(orientation, ToolbarOrientation::Horizontal),
                IDM_TB_ORIENT_HORIZ,
                tr(locale, UiKey::OrientationHorizontal),
            );
            append_tb_item(
                orient_menu,
                matches!(orientation, ToolbarOrientation::Vertical),
                IDM_TB_ORIENT_VERT,
                tr(locale, UiKey::OrientationVertical),
            );
            let title = to_wide_z(tr(locale, UiKey::MenuOrientation));
            if AppendMenuW(
                hmenu,
                MF_POPUP,
                orient_menu.0 as usize,
                PCWSTR(title.as_ptr()),
            )
            .is_err()
            {
                let _ = DestroyMenu(orient_menu);
            }
        }

        if let Ok(theme_menu) = CreatePopupMenu() {
            append_tb_item(
                theme_menu,
                theme == ToolbarTheme::System,
                IDM_TB_THEME_SYSTEM,
                tr(locale, UiKey::ThemeSystem),
            );
            append_tb_item(
                theme_menu,
                theme == ToolbarTheme::Dark,
                IDM_TB_THEME_DARK,
                tr(locale, UiKey::ThemeDark),
            );
            append_tb_item(
                theme_menu,
                theme == ToolbarTheme::Light,
                IDM_TB_THEME_LIGHT,
                tr(locale, UiKey::ThemeLight),
            );
            append_tb_item(
                theme_menu,
                theme == ToolbarTheme::HighContrast,
                IDM_TB_THEME_HC,
                tr(locale, UiKey::ThemeHighContrast),
            );
            let title = to_wide_z(tr(locale, UiKey::MenuTheme));
            if AppendMenuW(
                hmenu,
                MF_POPUP,
                theme_menu.0 as usize,
                PCWSTR(title.as_ptr()),
            )
            .is_err()
            {
                let _ = DestroyMenu(theme_menu);
            }
        }

        if let Ok(lang_menu) = CreatePopupMenu() {
            append_tb_item(
                lang_menu,
                language == LanguageSetting::System,
                IDM_TB_LANG_SYSTEM,
                tr(locale, UiKey::LangSystem),
            );
            append_tb_item(
                lang_menu,
                language == LanguageSetting::En,
                IDM_TB_LANG_EN,
                tr(locale, UiKey::LangEnglish),
            );
            append_tb_item(
                lang_menu,
                language == LanguageSetting::Es,
                IDM_TB_LANG_ES,
                tr(locale, UiKey::LangSpanish),
            );
            let title = to_wide_z(tr(locale, UiKey::MenuLanguage));
            if AppendMenuW(
                hmenu,
                MF_POPUP,
                lang_menu.0 as usize,
                PCWSTR(title.as_ptr()),
            )
            .is_err()
            {
                let _ = DestroyMenu(lang_menu);
            }
        }

        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        append_tb_item(
            hmenu,
            shape_filled,
            IDM_TB_SHAPE_FILL,
            tr(locale, UiKey::MenuShapeFill),
        );
        append_tb_item(
            hmenu,
            false,
            IDM_TB_OPEN_SETTINGS,
            tr(locale, UiKey::MenuSettingsShortcuts),
        );
        append_tb_item(
            hmenu,
            false,
            IDM_TB_RESET,
            tr(locale, UiKey::MenuResetToolbarDefaults),
        );
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        append_tb_item(hmenu, false, IDM_TB_QUIT, tr(locale, UiKey::MenuQuitCapInk));

        Some(hmenu)
    }
}

fn save_toolbar_app_updates(
    path: Option<&PathBuf>,
    tb_cfg: &ToolbarConfig,
    lang: LanguageSetting,
    high_contrast: bool,
    motion_pref: Option<MotionPreference>,
) {
    let Some(path) = path else {
        return;
    };
    let tb_cfg = tb_cfg.clone();
    AppConfig::enqueue_update_locked(path, move |cfg| {
        cfg.toolbar = tb_cfg.clone();
        cfg.system.language = lang.canonical_tag().to_owned();
        cfg.accessibility.high_contrast = high_contrast;
        if let Some(motion) = motion_pref {
            cfg.accessibility.reduced_motion = motion;
        }
    });
}

fn apply_toolbar_context_menu_selection(
    hwnd: HWND,
    rc: &Rc<RefCell<ToolbarState>>,
    selected: usize,
) {
    if !is_toolbar_alive(hwnd) {
        return;
    }

    if selected == IDM_TB_OPEN_SETTINGS {
        let overlay_hwnd = {
            let Ok(st) = rc.try_borrow() else {
                return;
            };
            st.overlay_hwnd
        };
        // SAFETY: Posting Settings & Shortcuts request to overlay HWND.
        unsafe {
            let _ = PostMessageW(
                Some(overlay_hwnd),
                WM_APP_EXEC_ACTION,
                WPARAM(EXEC_ACTION_OPEN_SETTINGS),
                LPARAM(0),
            );
        }
        return;
    }

    if selected == IDM_TB_SHAPE_FILL {
        // Copy what is needed, release every lock, then queue the write: disk I/O must not
        // run on the UI thread or under the engine lock (#190).
        let (ov_hwnd, next_filled, config_path) = {
            let Ok(st) = rc.try_borrow() else {
                return;
            };
            let mut eng = st.engine.lock();
            eng.shape_filled = !eng.shape_filled;
            (st.overlay_hwnd, eng.shape_filled, st.config_path.clone())
        };
        if let Some(path) = config_path {
            AppConfig::enqueue_update_locked(&path, move |cfg| {
                cfg.tools.shape_filled_default = next_filled;
            });
        }
        // SAFETY: Repainting toolbar pill and syncing overlay after shape fill toggle.
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
            let _ = PostMessageW(Some(ov_hwnd), WM_APP_SYNC_AND_RENDER, WPARAM(0), LPARAM(0));
        }
        return;
    }

    if selected == IDM_TB_QUIT {
        let overlay_hwnd = {
            let Ok(st) = rc.try_borrow() else {
                return;
            };
            st.overlay_hwnd
        };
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
            IDM_TB_AUTO_HIDE => {
                st.config.auto_hide_while_drawing = !st.config.auto_hide_while_drawing;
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
            IDM_TB_POS_TOP_LEFT => {
                st.config.position = ToolbarPosition::TopLeft;
                true
            }
            IDM_TB_POS_TOP_RIGHT => {
                st.config.position = ToolbarPosition::TopRight;
                true
            }
            IDM_TB_POS_BOTTOM_LEFT => {
                st.config.position = ToolbarPosition::BottomLeft;
                true
            }
            IDM_TB_POS_BOTTOM_RIGHT => {
                st.config.position = ToolbarPosition::BottomRight;
                true
            }
            IDM_TB_ORIENT_HORIZ => {
                st.config.orientation = ToolbarOrientation::Horizontal;
                true
            }
            IDM_TB_ORIENT_VERT => {
                st.config.orientation = ToolbarOrientation::Vertical;
                true
            }
            IDM_TB_THEME_SYSTEM => {
                st.config.theme = ToolbarTheme::System;
                st.high_contrast =
                    crate::windows::detect_system_theme() == ResolvedTheme::HighContrast;
                true
            }
            IDM_TB_THEME_DARK => {
                st.config.theme = ToolbarTheme::Dark;
                st.high_contrast = false;
                true
            }
            IDM_TB_THEME_LIGHT => {
                st.config.theme = ToolbarTheme::Light;
                st.high_contrast = false;
                true
            }
            IDM_TB_THEME_HC => {
                st.config.theme = ToolbarTheme::HighContrast;
                st.high_contrast = true;
                true
            }
            IDM_TB_LANG_SYSTEM => {
                st.language_setting = LanguageSetting::System;
                true
            }
            IDM_TB_LANG_EN => {
                st.language_setting = LanguageSetting::En;
                true
            }
            IDM_TB_LANG_ES => {
                st.language_setting = LanguageSetting::Es;
                true
            }
            IDM_TB_RESET => {
                st.config = ToolbarConfig::default();
                st.high_contrast =
                    crate::windows::detect_system_theme() == ResolvedTheme::HighContrast;
                st.motion_pref = MotionPreference::System;
                st.engine.lock().toolbar_excluded_from_capture = st.config.excluded_from_capture;
                true
            }
            _ => false,
        };
        if changed {
            let prev_debounce_ms = st.live_appearance.lock().debounce_ms;
            *st.live_appearance.lock() = PendingAppearance {
                theme: st.config.theme,
                language: st.language_setting,
                motion_pref: st.motion_pref,
                high_contrast: st.high_contrast,
                debounce_ms: prev_debounce_ms,
                auto_hide_while_drawing: st.config.auto_hide_while_drawing,
            };
            Some((
                st.config_path.clone(),
                st.config.clone(),
                st.language_setting,
                st.high_contrast,
                (selected == IDM_TB_RESET).then_some(st.motion_pref),
                st.overlay_hwnd,
            ))
        } else {
            None
        }
    };

    if let Some((cfg_path, cfg_snap, lang, hc, reset_motion, ov_hwnd)) = save_data {
        apply_toolbar_layout_change(hwnd, rc);
        save_toolbar_app_updates(cfg_path.as_ref(), &cfg_snap, lang, hc, reset_motion);
        // SAFETY: Notifying overlay HWND to sync toolbar capture visibility/state.
        unsafe {
            let _ = PostMessageW(Some(ov_hwnd), WM_APP_SYNC_AND_RENDER, WPARAM(0), LPARAM(0));
        }
    }
}

fn show_toolbar_context_menu(hwnd: HWND, rc: &Rc<RefCell<ToolbarState>>) {
    hide_tooltip(rc);
    if !is_toolbar_alive(hwnd) {
        return;
    }

    let (
        compact,
        excluded_from_capture,
        auto_hide,
        shape_filled,
        scale,
        position,
        orientation,
        theme,
        language,
        locale,
    ) = {
        let Ok(st) = rc.try_borrow() else {
            return;
        };
        let sf = st.engine.lock().shape_filled;
        (
            st.config.compact,
            st.config.excluded_from_capture,
            st.config.auto_hide_while_drawing,
            sf,
            st.config.scale,
            st.config.position,
            st.config.orientation,
            st.config.theme,
            st.language_setting,
            st.locale,
        )
    };

    let Some(hmenu) = build_toolbar_context_menu(
        compact,
        excluded_from_capture,
        auto_hide,
        shape_filled,
        scale,
        position,
        orientation,
        theme,
        language,
        locale,
    ) else {
        return;
    };

    // SAFETY: Tracking and destroying a native Win32 toolbar customization menu
    // with zero `RefCell` borrows active across `TrackPopupMenu`.
    let selected = unsafe {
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

    apply_toolbar_context_menu_selection(hwnd, rc, selected);
}

unsafe extern "system" fn toolbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    catch_panic(
        "toolbar",
        || {
            // SAFETY: Dispatching toolbar window message inside a panic-safe FFI boundary.
            unsafe { toolbar_wnd_proc_inner(hwnd, msg, wparam, lparam) }
        },
        || {
            // SAFETY: Falling back to default Win32 proc if toolbar WndProc panics.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        },
    )
}

unsafe fn toolbar_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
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
                        let st_ref: &mut ToolbarState = &mut st;
                        let (_, _, ww, wh) = st_ref.work_rect;
                        let orient = st_ref.config.orientation;
                        let resp = compute_responsive_toolbar_layout_oriented(
                            st_ref.slots.len(),
                            live_dpi,
                            st_ref.config.scale,
                            ww,
                            wh,
                            orient,
                        );
                        st_ref.responsive = resp;
                        st_ref
                            .anim
                            .sync_layout_oriented(&st_ref.slots, resp, orient);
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
        WM_APP_RELOAD_TOOLBAR => {
            let reloaded = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let pending = st.pending_reload.lock().take();
                if let Some((new_cfg, new_hk, reset_items)) = pending {
                    st.live_appearance.lock().auto_hide_while_drawing =
                        new_cfg.auto_hide_while_drawing;
                    if reset_items {
                        st.config = new_cfg;
                    } else {
                        st.config.theme = new_cfg.theme;
                        st.config.excluded_from_capture = new_cfg.excluded_from_capture;
                        st.config.auto_hide_while_drawing = new_cfg.auto_hide_while_drawing;
                        st.config.scale = new_cfg.scale;
                        st.config.opacity = new_cfg.opacity;
                        st.config.position = new_cfg.position;
                        st.config.orientation = new_cfg.orientation;
                        st.config.compact = new_cfg.compact;
                    }
                    st.hotkeys = new_hk;
                    st.tooltip_slot = None;
                    true
                } else {
                    false
                }
            };
            if reloaded {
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
        WM_APP_REFRESH_APPEARANCE => {
            let updated = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let pending = st.pending_appearance.lock().take();
                if let Some(app) = pending {
                    st.config.theme = app.theme;
                    st.language_setting = app.language;
                    st.motion_pref = app.motion_pref;
                    st.high_contrast = app.high_contrast;
                    st.debouncer.set_base_cooldown_ms(app.debounce_ms);
                    *st.live_appearance.lock() = app;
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
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
            if let Ok(mut st) = rc.try_borrow_mut() {
                let resolved_theme = resolve_theme_from_config(st.config.theme, st.high_contrast);
                st.theme_palette = ToolbarPalette::for_theme(resolved_theme);
                st.locale = resolve_locale_from_setting(st.language_setting);
                let rm = resolve_reduced_motion(st.motion_pref);
                st.anim.set_reduced_motion(rm);
            }
            sync_toolbar_timer(hwnd, &rc);
            if is_toolbar_alive(hwnd) {
                // SAFETY: Repainting toolbar for updated Windows theme / high contrast / motion settings.
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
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
            let (grip_w, total_w, total_h, orientation) = {
                let Ok(st) = rc.try_borrow() else {
                    // SAFETY: Forwarding `WM_NCHITTEST` when toolbar state is currently borrowed.
                    return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
                };
                (
                    st.responsive.grip_w,
                    st.responsive.total_w,
                    st.responsive.total_h,
                    st.config.orientation,
                )
            };
            let on_grip = match orientation {
                ToolbarOrientation::Horizontal => {
                    pt.x >= 0 && pt.x < grip_w && pt.y >= 0 && pt.y < total_h
                }
                ToolbarOrientation::Vertical => {
                    pt.x >= 0 && pt.x < total_w && pt.y >= 0 && pt.y < grip_w
                }
            };
            if on_grip {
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
                    // Refresh the monitor from the HWND first: after a drag
                    // to another monitor the stored monitor is stale and
                    // would clamp the saved Custom position into the old
                    // monitor's work rect (#196).
                    st.monitor = super::monitors::monitor_for_hwnd(hwnd, st.monitor);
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
            let (clamped_x, clamped_y, w, h) = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let st_ref: &mut ToolbarState = &mut st;
                st_ref.dpi = new_dpi;
                // Mid-drag across monitors this message arrives while the
                // window is already on the NEW monitor: refresh st.monitor
                // from the HWND before computing the work rect, or the
                // clamp below teleports the toolbar back to the old
                // monitor (#196).
                st_ref.monitor = super::monitors::monitor_for_hwnd(hwnd, st_ref.monitor);
                st_ref.work_rect = super::monitors::work_rect_for_monitor(&st_ref.monitor);
                let (wx, wy, ww, wh) = st_ref.work_rect;
                let orient = st_ref.config.orientation;
                let resp = compute_responsive_toolbar_layout_oriented(
                    st_ref.slots.len(),
                    new_dpi,
                    st_ref.config.scale,
                    ww,
                    wh,
                    orient,
                );
                st_ref.responsive = resp;
                st_ref
                    .anim
                    .sync_layout_oriented(&st_ref.slots, resp, orient);
                let w = resp.total_w;
                let h = resp.total_h;
                let max_x = wx + (ww as i32).saturating_sub(w).max(0);
                let max_y = wy + (wh as i32).saturating_sub(h).max(0);
                let cx = suggested.left.clamp(wx, max_x.max(wx));
                let cy = suggested.top.clamp(wy, max_y.max(wy));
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
                (cx, cy, w, h)
            };
            // SAFETY: Resizing & clamping toolbar to work area for new DPI without stealing focus.
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    clamped_x,
                    clamped_y,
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
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let changed_idx = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let idx = hit_test_slot_index_oriented(
                    x,
                    y,
                    st.slots.len(),
                    st.responsive,
                    st.config.orientation,
                );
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
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let pressed = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let idx = hit_test_slot_index_oriented(
                    x,
                    y,
                    st.slots.len(),
                    st.responsive,
                    st.config.orientation,
                );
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
            let (anchor, slots_len, layout, orientation) = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let anchor = st.press_anchor_idx.take();
                st.anim.set_pressed(None);
                (anchor, st.slots.len(), st.responsive, st.config.orientation)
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
            if let Some(anchor_idx) = anchor
                && x >= 0
                && x < layout.total_w
                && y >= 0
                && y < layout.total_h
            {
                let release_idx =
                    hit_test_slot_index_oriented(x, y, slots_len, layout, orientation);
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
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            if delta != 0 {
                let ov_hwnd = if let Ok(st) = rc.try_borrow() {
                    let step = if delta > 0 { 1.0 } else { -1.0 };
                    let mut eng = st.engine.lock();
                    capink_core::adjust_active_tool_width(&mut eng, step);
                    Some((st.overlay_hwnd, st.config_path.is_some()))
                } else {
                    None
                };
                if let Some((ov, has_cfg)) = ov_hwnd {
                    // SAFETY: Debouncing disk config flush and requesting overlay re-render.
                    unsafe {
                        if has_cfg {
                            let _ = SetTimer(
                                Some(hwnd),
                                TIMER_TOOLBAR_SAVE_CFG,
                                SAVE_CFG_DEBOUNCE_MS,
                                None,
                            );
                        }
                        let _ =
                            PostMessageW(Some(ov), WM_APP_SYNC_AND_RENDER, WPARAM(0), LPARAM(0));
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_TOOLBAR_SAVE_CFG {
                // SAFETY: One-shot wheel width debounce timer expired; flushing to disk once.
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_TOOLBAR_SAVE_CFG);
                }
                let widths_save = rc.try_borrow().ok().map(|st| {
                    let eng = st.engine.lock();
                    (st.config_path.clone(), engine_widths_snapshot(&eng))
                });
                if let Some((cfg_path, snap)) = widths_save {
                    save_toolbar_engine_widths(cfg_path.as_ref(), snap);
                }
            } else if wparam.0 == TIMER_TOOLBAR_ANIM {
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
            // SAFETY: Stopping any pending config debounce timer before flushing/teardown.
            unsafe {
                let _ = KillTimer(Some(hwnd), TIMER_TOOLBAR_SAVE_CFG);
            }
            let widths_save = rc.try_borrow().ok().map(|st| {
                let eng = st.engine.lock();
                (st.config_path.clone(), engine_widths_snapshot(&eng))
            });
            if let Some((cfg_path, snap)) = widths_save {
                save_toolbar_engine_widths(cfg_path.as_ref(), snap);
            }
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
    custom_board_color: ColorRgba,
    click_through: bool,
    frozen: bool,
    excluded: bool,
    compact: bool,
    shape_filled: bool,
    rainbow_ink: bool,
    cursor_halo: bool,
    camera_visible: bool,
    loupe_active: bool,
    timer_active: bool,
    stroke_style: StrokeStyleKind,
}

fn ensure_d2d_resources(hwnd: HWND, st: &mut ToolbarState, width: u32, height: u32) -> bool {
    let width = width.max(1);
    let height = height.max(1);
    let Some(factory) = st.d2d_factory.as_ref() else {
        return false;
    };
    if let Some(until) = st.d2d_recreate_backoff_until {
        if Instant::now() < until {
            return false;
        }
        st.d2d_recreate_backoff_until = None;
    }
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
                        .CreateSolidColorBrush(&d2d_color(st.theme_palette.fg_icon, 1.0), None)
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
                        custom_board_color: eng.doc.custom_board_color,
                        click_through: eng.click_through,
                        frozen: eng.doc.mode == BoardMode::FrozenScreen || eng.zoom_scale > 1.05,
                        excluded,
                        compact: st_ref.config.compact,
                        shape_filled: eng.shape_filled,
                        rainbow_ink: eng.rainbow_ink,
                        cursor_halo: eng.cursor_highlight.enabled,
                        camera_visible: eng.camera_bubble_active,
                        loupe_active: eng.loupe_enabled,
                        timer_active: eng.timer.visible,
                        stroke_style: eng.stroke_style,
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
                    st_ref.anim.set_active_tool_oriented(
                        &st_ref.slots,
                        snap.active_tool,
                        st_ref.responsive,
                        st_ref.config.orientation,
                    );
                    true
                } else {
                    false
                };

                let total_w = st.responsive.total_w;
                let btn_h = st.responsive.total_h;

                let (d2d_ok, recreate_inval) = if ensure_d2d_resources(
                    hwnd,
                    &mut st,
                    total_w.max(1) as u32,
                    btn_h.max(1) as u32,
                ) {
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

    let layout = st.responsive;
    let pal = st.theme_palette;
    let s = layout.effective_scale;
    let w_f = layout.total_w as f32;
    let h_f = layout.total_h as f32;

    // SAFETY: Executing Direct2D 1.1 draw commands within BeginDraw/EndDraw on live HwndRenderTarget.
    unsafe {
        rt.BeginDraw();
        rt.SetTransform(&Matrix3x2::identity());
        rt.Clear(Some(&d2d_color(pal.bg, 1.0)));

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
        brush.SetColor(&d2d_color(pal.border, 0.95));
        rt.DrawRoundedRectangle(&border_rr, &brush, 1.0 * s, None);

        let orientation = st.config.orientation;
        // Group dividers separating grip, tools, board/color, utilities, and collapse/expand
        brush.SetColor(&d2d_color(pal.divider, 0.9));
        for div_slot in 1..st.slots.len() {
            if is_divider_before(&st.slots, div_slot) {
                let (left, top, _, _) = slot_rect_px_oriented(div_slot, layout, orientation);
                match orientation {
                    ToolbarOrientation::Horizontal => {
                        rt.DrawLine(
                            Vector2 {
                                x: left,
                                y: 7.0 * s,
                            },
                            Vector2 {
                                x: left,
                                y: h_f - 7.0 * s,
                            },
                            &brush,
                            1.0 * s,
                            None,
                        );
                    }
                    ToolbarOrientation::Vertical => {
                        rt.DrawLine(
                            Vector2 { x: 7.0 * s, y: top },
                            Vector2 {
                                x: w_f - 7.0 * s,
                                y: top,
                            },
                            &brush,
                            1.0 * s,
                            None,
                        );
                    }
                }
            }
        }

        let inset = 3.0 * s;
        let pill_r = 6.0 * s;

        // Per-slot hover glass pills and status badges
        for (i, &slot) in st.slots.iter().enumerate() {
            let ht = st.anim.hover_t.get(i).copied().unwrap_or(0.0);
            let (left, top, right, bottom) = slot_rect_px_oriented(i, layout, orientation);
            let cell = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: left + inset,
                    top: top + inset,
                    right: right - inset,
                    bottom: bottom - inset,
                },
                radiusX: pill_r,
                radiusY: pill_r,
            };

            if matches!(slot, ToolbarSlot::Item(ToolbarItem::HideOrQuit)) {
                let tint_alpha = 0.14 + 0.72 * ht;
                brush.SetColor(&d2d_color(pal.close_rose, tint_alpha));
                rt.FillRoundedRectangle(&cell, &brush);
            } else if ht > 0.002 {
                brush.SetColor(&d2d_color(pal.hover_glass, 0.95 * ht));
                rt.FillRoundedRectangle(&cell, &brush);
            }

            match slot {
                ToolbarSlot::Item(ToolbarItem::FreezeZoom) if snap.frozen => {
                    brush.SetColor(&d2d_color(pal.freeze_amber, 0.18));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(pal.freeze_amber, 0.92));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.3 * s, None);
                }
                ToolbarSlot::Item(ToolbarItem::StealthCapture) if snap.excluded => {
                    brush.SetColor(&d2d_color(pal.stealth_emerald, 0.22));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(pal.stealth_emerald, 0.85));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.2 * s, None);
                }
                ToolbarSlot::Item(ToolbarItem::ClickThrough) if snap.click_through => {
                    brush.SetColor(&d2d_color(pal.click_sky, 1.0));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(pal.border, 0.45));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.0 * s, None);
                }
                ToolbarSlot::Item(ToolbarItem::ToggleFill) if snap.shape_filled => {
                    brush.SetColor(&d2d_color(pal.active_accent, 0.25));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(pal.active_accent, 0.90));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.2 * s, None);
                }
                ToolbarSlot::Item(ToolbarItem::Rainbow) if snap.rainbow_ink => {
                    brush.SetColor(&d2d_color(ColorRgba::AMBER, 0.22));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(ColorRgba::AMBER, 0.90));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.2 * s, None);
                }
                ToolbarSlot::Item(ToolbarItem::CursorHalo) if snap.cursor_halo => {
                    brush.SetColor(&d2d_color(pal.active_accent, 0.22));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(pal.active_accent, 0.90));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.2 * s, None);
                }
                ToolbarSlot::Item(ToolbarItem::Camera) if snap.camera_visible => {
                    brush.SetColor(&d2d_color(pal.stealth_emerald, 0.22));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(pal.stealth_emerald, 0.90));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.2 * s, None);
                }
                ToolbarSlot::Item(ToolbarItem::Loupe) if snap.loupe_active => {
                    brush.SetColor(&d2d_color(pal.active_accent, 0.22));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(pal.active_accent, 0.90));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.2 * s, None);
                }
                ToolbarSlot::Item(ToolbarItem::Timer) if snap.timer_active => {
                    brush.SetColor(&d2d_color(pal.freeze_amber, 0.22));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(pal.freeze_amber, 0.90));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.2 * s, None);
                }
                _ => {}
            }
        }

        // Sliding cobalt active tool pill (suppressed while in Click-Through mouse mode so Cursor pill stands out)
        if !snap.click_through && st.anim.active_pill_alpha > 0.002 {
            let p_axis = st.anim.active_pill_x;
            let active_rect = match orientation {
                ToolbarOrientation::Horizontal => D2D_RECT_F {
                    left: p_axis + inset,
                    top: inset,
                    right: p_axis + layout.btn_w as f32 - inset,
                    bottom: h_f - inset,
                },
                ToolbarOrientation::Vertical => D2D_RECT_F {
                    left: inset,
                    top: p_axis + inset,
                    right: w_f - inset,
                    bottom: p_axis + layout.btn_h as f32 - inset,
                },
            };
            let active_rr = D2D1_ROUNDED_RECT {
                rect: active_rect,
                radiusX: pill_r,
                radiusY: pill_r,
            };
            brush.SetColor(&d2d_color(pal.active_accent, st.anim.active_pill_alpha));
            rt.FillRoundedRectangle(&active_rr, &brush);
            brush.SetColor(&d2d_color(pal.border, 0.45 * st.anim.active_pill_alpha));
            rt.DrawRoundedRectangle(&active_rr, &brush, 1.0 * s, None);
        }

        // Render pre-cached geometric Direct2D vector icons centered at `(cx, cy)` via transform
        for (i, &slot) in st.slots.iter().enumerate() {
            let (left, top, right, bottom) = slot_rect_px_oriented(i, layout, orientation);
            let cx = 0.5 * (left + right);
            let cy = 0.5 * (top + bottom);
            let ht = st.anim.hover_t.get(i).copied().unwrap_or(0.0);
            let pt_press = st.anim.press_t.get(i).copied().unwrap_or(0.0);
            let k = s * (1.0 - 0.08 * pt_press);
            rt.SetTransform(&Matrix3x2 {
                m11: k,
                m12: 0.0,
                m21: 0.0,
                m22: k,
                m31: cx,
                m32: cy,
            });

            let is_active_tool = !snap.click_through
                && matches!(slot, ToolbarSlot::Item(item) if item_matches_tool(item, snap.active_tool))
                && is_tool_slot(slot);
            let base_fg = if matches!(slot, ToolbarSlot::Grip) {
                lerp_color(pal.fg_muted, pal.fg_icon, ht)
            } else if is_active_tool
                || (snap.click_through
                    && matches!(slot, ToolbarSlot::Item(ToolbarItem::ClickThrough)))
            {
                pal.fg_on_active
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::HideOrQuit)) {
                lerp_color(pal.close_rose, pal.fg_on_active, ht)
            } else if matches!(slot, ToolbarSlot::ToggleCompact) {
                lerp_color(pal.fg_muted, pal.fg_bright, ht)
            } else {
                lerp_color(pal.fg_icon, pal.fg_bright, ht)
            };

            draw_slot_icon_d2d(
                &rt,
                &brush,
                stroke_style,
                icons,
                slot,
                base_fg,
                ht,
                snap,
                &pal,
            );
        }

        rt.SetTransform(&Matrix3x2::identity());
        match rt.EndDraw(None, None) {
            Ok(()) => (true, false),
            Err(err) => {
                let code = err.code();
                let recreate = code == D2DERR_RECREATE_TARGET
                    || code == DXGI_ERROR_DEVICE_REMOVED
                    || code == DXGI_ERROR_DEVICE_RESET;
                if recreate {
                    st.d2d_target = None;
                    st.d2d_brush = None;
                    st.d2d_recreate_backoff_until =
                        Some(Instant::now() + Duration::from_millis(500));
                }
                (false, false)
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
    pal: &ToolbarPalette,
) {
    let pt = |dx: f32, dy: f32| Vector2 { x: dx, y: dy };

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
                    let hl_swatch =
                        highlighter_swatch_color(snap.active_color, pal.fg_bright, pal.theme);
                    brush.SetColor(&d2d_color(hl_swatch, 0.98));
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
                ToolbarItem::Redact => {
                    for (ix, iy, alpha) in [
                        (-5.5f32, -5.5f32, 0.9f32),
                        (0.5, -5.5, 0.45),
                        (-5.5, 0.5, 0.45),
                        (0.5, 0.5, 0.9),
                    ] {
                        brush.SetColor(&d2d_color(fg, alpha));
                        rt.FillRectangle(
                            &D2D_RECT_F {
                                left: ix,
                                top: iy,
                                right: ix + 5.0,
                                bottom: iy + 5.0,
                            },
                            brush,
                        );
                    }
                    brush.SetColor(&d2d_color(fg, 1.0));
                    rt.DrawRectangle(
                        &D2D_RECT_F {
                            left: -6.0,
                            top: -6.0,
                            right: 6.0,
                            bottom: 6.0,
                        },
                        brush,
                        1.2,
                        stroke_style,
                    );
                }
                ToolbarItem::Loupe => {
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(-1.8, -1.8),
                            radiusX: 4.8,
                            radiusY: 4.8,
                        },
                        brush,
                        1.7,
                        stroke_style,
                    );
                    rt.DrawLine(pt(1.6, 1.6), pt(6.8, 6.8), brush, 2.0, stroke_style);
                }
                ToolbarItem::Timer => {
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.5),
                            radiusX: 6.0,
                            radiusY: 6.0,
                        },
                        brush,
                        1.6,
                        stroke_style,
                    );
                    rt.DrawLine(pt(-2.0, -7.2), pt(2.0, -7.2), brush, 1.6, stroke_style);
                    rt.DrawLine(pt(0.0, 0.5), pt(0.0, -3.2), brush, 1.6, stroke_style);
                    rt.DrawLine(pt(0.0, 0.5), pt(3.2, 2.0), brush, 1.6, stroke_style);
                }
                ToolbarItem::Rainbow => {
                    for (dy, col) in [
                        (-3.6f32, ColorRgba::CORAL_RED),
                        (0.0, ColorRgba::AMBER),
                        (3.6, ColorRgba::new(56, 189, 248, 255)),
                    ] {
                        brush.SetColor(&d2d_color(col, if snap.rainbow_ink { 1.0 } else { 0.85 }));
                        rt.DrawLine(pt(-5.8, dy), pt(5.8, dy), brush, 2.1, stroke_style);
                    }
                }
                ToolbarItem::CursorHalo => {
                    let halo_col = if snap.cursor_halo {
                        ColorRgba::AMBER
                    } else {
                        fg
                    };
                    brush.SetColor(&d2d_color(halo_col, 0.95));
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 6.2,
                            radiusY: 6.2,
                        },
                        brush,
                        1.6,
                        stroke_style,
                    );
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 2.3,
                            radiusY: 2.3,
                        },
                        brush,
                    );
                }
                ToolbarItem::Camera => {
                    let cam_col = if snap.camera_visible {
                        pal.stealth_emerald
                    } else {
                        fg
                    };
                    brush.SetColor(&d2d_color(cam_col, 1.0));
                    let body = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: -6.5,
                            top: -4.5,
                            right: 6.5,
                            bottom: 4.5,
                        },
                        radiusX: 2.2,
                        radiusY: 2.2,
                    };
                    rt.DrawRoundedRectangle(&body, brush, 1.6, stroke_style);
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 2.5,
                            radiusY: 2.5,
                        },
                        brush,
                        1.5,
                        stroke_style,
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
                            brush.SetColor(&d2d_color(pal.border, 0.95));
                            rt.DrawRoundedRectangle(&front_rr, brush, 1.3, stroke_style);
                            brush.SetColor(&d2d_color(COL_BLACKBOARD_BG, 0.92));
                            rt.DrawLine(pt(-4.5, 1.7), pt(2.0, 1.7), brush, 1.4, stroke_style);
                        }
                        BoardMode::Blackboard => {
                            brush.SetColor(&d2d_color(COL_BLACKBOARD_BG, 1.0));
                            rt.FillRoundedRectangle(&front_rr, brush);
                            brush.SetColor(&d2d_color(pal.click_sky, 0.95));
                            rt.DrawRoundedRectangle(&front_rr, brush, 1.4, stroke_style);
                            brush.SetColor(&d2d_color(COL_WHITE, 0.95));
                            rt.DrawLine(pt(-4.5, 1.7), pt(2.0, 1.7), brush, 1.4, stroke_style);
                        }
                        BoardMode::CustomColor => {
                            brush.SetColor(&d2d_color(snap.custom_board_color, 1.0));
                            rt.FillRoundedRectangle(&front_rr, brush);
                            brush.SetColor(&d2d_color(pal.active_accent, 0.95));
                            rt.DrawRoundedRectangle(&front_rr, brush, 1.4, stroke_style);
                        }
                        BoardMode::Transparent | BoardMode::FrozenScreen => {
                            brush.SetColor(&d2d_color(pal.bg, 0.9));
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
                    let lens_col = if snap.frozen { pal.freeze_amber } else { fg };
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
                    brush.SetColor(&d2d_color(pal.fg_bright, ring_alpha));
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
                ToolbarItem::DecreaseWidth => {
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(-2.4, 0.0),
                            radiusX: 3.1,
                            radiusY: 3.1,
                        },
                        brush,
                        1.7,
                        stroke_style,
                    );
                    rt.DrawLine(pt(2.6, 0.0), pt(6.6, 0.0), brush, 1.8, stroke_style);
                }
                ToolbarItem::IncreaseWidth => {
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(-2.4, 0.0),
                            radiusX: 4.3,
                            radiusY: 4.3,
                        },
                        brush,
                    );
                    rt.DrawLine(pt(2.8, 0.0), pt(6.8, 0.0), brush, 1.8, stroke_style);
                    rt.DrawLine(pt(4.8, -2.0), pt(4.8, 2.0), brush, 1.8, stroke_style);
                }
                ToolbarItem::WidthCycle => {
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 6.4,
                            radiusY: 6.4,
                        },
                        brush,
                        1.4,
                        stroke_style,
                    );
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 3.2,
                            radiusY: 3.2,
                        },
                        brush,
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
                        pal.stealth_emerald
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
                        pal.fg_on_active
                    } else {
                        fg
                    };
                    brush.SetColor(&d2d_color(cur_col, 1.0));
                    if let Some(cursor) = icons.cursor_arrow.as_ref() {
                        rt.DrawGeometry(cursor, brush, 1.5, stroke_style);
                    }
                }
                ToolbarItem::ToggleFill => {
                    let sq = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: -5.2,
                            top: -5.2,
                            right: 5.2,
                            bottom: 5.2,
                        },
                        radiusX: 2.0,
                        radiusY: 2.0,
                    };
                    if snap.shape_filled {
                        brush.SetColor(&d2d_color(snap.active_color, 0.72));
                        rt.FillRoundedRectangle(&sq, brush);
                        brush.SetColor(&d2d_color(fg, 1.0));
                        rt.DrawRoundedRectangle(&sq, brush, 1.7, stroke_style);
                    } else {
                        brush.SetColor(&d2d_color(fg, 1.0));
                        rt.DrawRoundedRectangle(&sq, brush, 1.7, stroke_style);
                    }
                }
                ToolbarItem::StrokeStyle => match snap.stroke_style {
                    StrokeStyleKind::Solid => {
                        rt.DrawLine(pt(-6.2, -3.5), pt(6.2, -3.5), brush, 1.8, stroke_style);
                        rt.DrawLine(pt(-6.2, 0.5), pt(6.2, 0.5), brush, 1.8, stroke_style);
                        rt.DrawLine(pt(-6.2, 4.5), pt(6.2, 4.5), brush, 1.8, stroke_style);
                    }
                    StrokeStyleKind::Dashed => {
                        rt.DrawLine(pt(-6.2, -3.0), pt(-1.2, -3.0), brush, 1.9, stroke_style);
                        rt.DrawLine(pt(1.2, -3.0), pt(6.2, -3.0), brush, 1.9, stroke_style);
                        rt.DrawLine(pt(-6.2, 3.0), pt(-1.2, 3.0), brush, 1.9, stroke_style);
                        rt.DrawLine(pt(1.2, 3.0), pt(6.2, 3.0), brush, 1.9, stroke_style);
                    }
                    StrokeStyleKind::Dotted => {
                        for x in [-5.0f32, 0.0, 5.0] {
                            rt.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: pt(x, 0.0),
                                    radiusX: 1.5,
                                    radiusY: 1.5,
                                },
                                brush,
                            );
                        }
                    }
                },
                ToolbarItem::Settings => {
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 3.4,
                            radiusY: 3.4,
                        },
                        brush,
                        1.7,
                        stroke_style,
                    );
                    for k in 0..8 {
                        let a = (k as f32) * std::f32::consts::FRAC_PI_4;
                        let (s_a, c_a) = a.sin_cos();
                        rt.DrawLine(
                            pt(c_a * 4.4, s_a * 4.4),
                            pt(c_a * 6.5, s_a * 6.5),
                            brush,
                            1.8,
                            stroke_style,
                        );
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
    let pt = |dx: f32, dy: f32| Vector2 { x: dx * sx, y: dy };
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
    let pt = |dx: f32, dy: f32| Vector2 { x: dx, y: dy };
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
    let pt = |dx: f32, dy: f32| Vector2 { x: dx * sx, y: dy };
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

fn slot_gdi_label(slot: ToolbarSlot, snap: ToolbarPaintSnapshot, locale: Locale) -> &'static str {
    let key = match slot {
        ToolbarSlot::Grip => UiKey::GdiGrip,
        ToolbarSlot::ToggleCompact => {
            if snap.compact {
                UiKey::GdiExpand
            } else {
                UiKey::GdiCollapse
            }
        }
        ToolbarSlot::Item(item) => match item {
            ToolbarItem::Pen => UiKey::GdiPen,
            ToolbarItem::Highlighter => UiKey::GdiHighlighter,
            ToolbarItem::Eraser => UiKey::GdiEraser,
            ToolbarItem::Arrow => UiKey::GdiArrow,
            ToolbarItem::Rect => UiKey::GdiRect,
            ToolbarItem::Ellipse => UiKey::GdiEllipse,
            ToolbarItem::Line => UiKey::GdiLine,
            ToolbarItem::Text => UiKey::GdiText,
            ToolbarItem::StepBadge => UiKey::GdiStep,
            ToolbarItem::Laser => UiKey::GdiLaser,
            ToolbarItem::Spotlight => UiKey::GdiSpotlight,
            ToolbarItem::Redact => UiKey::GdiRedact,
            ToolbarItem::Loupe => UiKey::GdiLoupe,
            ToolbarItem::Timer => UiKey::GdiTimer,
            ToolbarItem::Rainbow => UiKey::GdiRainbow,
            ToolbarItem::CursorHalo => UiKey::GdiCursorHalo,
            ToolbarItem::Camera => UiKey::GdiCamera,
            ToolbarItem::BoardMode => match snap.board_mode {
                BoardMode::Transparent | BoardMode::FrozenScreen => UiKey::GdiBoardClear,
                BoardMode::Whiteboard => UiKey::GdiBoardWhite,
                BoardMode::Blackboard | BoardMode::CustomColor => UiKey::GdiBoardBlack,
            },
            ToolbarItem::GridStyle => UiKey::GdiGrid,
            ToolbarItem::FreezeZoom => UiKey::GdiFreeze,
            ToolbarItem::ColorCycle => UiKey::GdiColor,
            ToolbarItem::DecreaseWidth => UiKey::GdiDecreaseWidth,
            ToolbarItem::IncreaseWidth => UiKey::GdiIncreaseWidth,
            ToolbarItem::WidthCycle => UiKey::GdiWidthCycle,
            ToolbarItem::Undo => UiKey::GdiUndo,
            ToolbarItem::Redo => UiKey::GdiRedo,
            ToolbarItem::ClearBoard => UiKey::GdiClear,
            ToolbarItem::PrevPage => UiKey::GdiPrevPage,
            ToolbarItem::NextPage => UiKey::GdiNextPage,
            ToolbarItem::StealthCapture => UiKey::GdiCapture,
            ToolbarItem::ClickThrough => UiKey::GdiClickThrough,
            ToolbarItem::ToggleFill => UiKey::GdiFill,
            ToolbarItem::StrokeStyle => UiKey::GdiStrokeStyle,
            ToolbarItem::Settings => UiKey::GdiSettings,
            ToolbarItem::HideOrQuit => UiKey::GdiClose,
        },
    };
    tr(locale, key)
}

fn paint_toolbar_gdi_double_buffered(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    st: &ToolbarState,
    snap: ToolbarPaintSnapshot,
) {
    let layout = st.responsive;
    let total_w = layout.total_w;
    let btn_h = layout.total_h;
    let pal = st.theme_palette;

    // SAFETY: Double-buffered GDI fallback rendering into an off-screen compatible DC before blitting to `hdc`.
    unsafe {
        let mem_dc = CreateCompatibleDC(Some(hdc));
        let mem_bmp = CreateCompatibleBitmap(hdc, total_w, btn_h);
        let prev_bmp = SelectObject(mem_dc, mem_bmp.into());

        let bg_brush = CreateSolidBrush(color_to_colorref(pal.bg));
        let active_brush = CreateSolidBrush(color_to_colorref(pal.active_accent));
        let click_brush = CreateSolidBrush(color_to_colorref(pal.click_sky));
        let hover_brush = CreateSolidBrush(color_to_colorref(pal.hover_glass));
        let stealth_brush = CreateSolidBrush(color_to_colorref(pal.stealth_emerald));
        let freeze_brush = CreateSolidBrush(color_to_colorref(pal.freeze_amber));
        let white_board_brush = CreateSolidBrush(color_to_colorref(COL_WHITEBOARD_BG));
        let black_board_brush = CreateSolidBrush(color_to_colorref(COL_BLACKBOARD_BG));
        let border_brush = CreateSolidBrush(color_to_colorref(pal.border));
        let danger_brush = CreateSolidBrush(color_to_colorref(pal.close_rose));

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
        let orientation = st.config.orientation;

        for (i, &slot) in st.slots.iter().enumerate() {
            let (left_f, top_f, right_f, bottom_f) = slot_rect_px_oriented(i, layout, orientation);
            let left = left_f as i32;
            let top = top_f as i32;
            let right = right_f as i32;
            let bottom = bottom_f as i32;

            let mut cell = RECT {
                left: left + 2,
                top: top + 2,
                right: right - 2,
                bottom: bottom - 2,
            };

            let is_active_tool = !snap.click_through
                && matches!(slot, ToolbarSlot::Item(item) if item_matches_tool(item, snap.active_tool))
                && is_tool_slot(slot);
            let mut text_color = color_to_colorref(pal.fg_bright);
            let ht = st.anim.hover_t.get(i).copied().unwrap_or(0.0);

            if is_active_tool {
                FillRect(mem_dc, &cell, active_brush);
                text_color = color_to_colorref(pal.fg_on_active);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::BoardMode))
                && snap.board_mode == BoardMode::Whiteboard
            {
                FillRect(mem_dc, &cell, white_board_brush);
                text_color = color_to_colorref(COL_BLACKBOARD_BG);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::BoardMode))
                && snap.board_mode == BoardMode::Blackboard
            {
                FillRect(mem_dc, &cell, black_board_brush);
                text_color = color_to_colorref(COL_WHITEBOARD_BG);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::FreezeZoom)) && snap.frozen {
                FillRect(mem_dc, &cell, freeze_brush);
                text_color = color_to_colorref(pal.fg_on_active);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::StealthCapture))
                && snap.excluded
            {
                FillRect(mem_dc, &cell, stealth_brush);
                text_color = color_to_colorref(pal.fg_on_active);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::ClickThrough))
                && snap.click_through
            {
                FillRect(mem_dc, &cell, click_brush);
                text_color = color_to_colorref(pal.fg_on_active);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::ToggleFill))
                && snap.shape_filled
            {
                FillRect(mem_dc, &cell, active_brush);
                text_color = color_to_colorref(pal.fg_on_active);
            } else if (matches!(slot, ToolbarSlot::Item(ToolbarItem::Rainbow)) && snap.rainbow_ink)
                || (matches!(slot, ToolbarSlot::Item(ToolbarItem::CursorHalo)) && snap.cursor_halo)
                || (matches!(slot, ToolbarSlot::Item(ToolbarItem::Camera)) && snap.camera_visible)
                || (matches!(slot, ToolbarSlot::Item(ToolbarItem::Loupe)) && snap.loupe_active)
            {
                FillRect(mem_dc, &cell, stealth_brush);
                text_color = color_to_colorref(pal.fg_on_active);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::Timer)) && snap.timer_active {
                FillRect(mem_dc, &cell, freeze_brush);
                text_color = color_to_colorref(pal.fg_on_active);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::HideOrQuit)) {
                FillRect(mem_dc, &cell, danger_brush);
                text_color = color_to_colorref(pal.fg_on_active);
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
                let div = match orientation {
                    ToolbarOrientation::Horizontal => RECT {
                        left,
                        top: 5,
                        right: left + 1,
                        bottom: btn_h - 5,
                    },
                    ToolbarOrientation::Vertical => RECT {
                        left: 5,
                        top,
                        right: total_w - 5,
                        bottom: top + 1,
                    },
                };
                FillRect(mem_dc, &div, border_brush);
            }

            let label = slot_gdi_label(slot, snap, st.locale);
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
        let _ = DeleteObject(click_brush.into());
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
        assert_eq!(compact_slots.len(), 10);
        assert_eq!(compact_slots[0], ToolbarSlot::Grip);
        assert_eq!(compact_slots[9], ToolbarSlot::ToggleCompact);

        let (grip_w, btn_w, btn_h, total_w) = toolbar_dimensions_for(compact_slots.len(), 96);
        assert_eq!((grip_w, btn_w, btn_h, total_w), (24, 38, 36, 366));

        cfg.compact = false;
        let full_slots = build_slots(&cfg);
        assert_eq!(full_slots.len(), 36);
        let (_, _, full_h, full_w) = toolbar_dimensions_for(full_slots.len(), 96);
        assert_eq!((full_w, full_h), (24 + 35 * 38, 36));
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
        let mut cfg = ToolbarConfig {
            compact: false,
            ..Default::default()
        };
        cfg.full_items.retain(|&it| it != ToolbarItem::Spotlight);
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

        // Regression test: switching to a non-toolbar tool (Spotlight when absent) fades pill alpha to 0,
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
            ToolbarItem::DecreaseWidth,
            ToolbarItem::IncreaseWidth,
            ToolbarItem::WidthCycle,
            ToolbarItem::Undo,
            ToolbarItem::Redo,
            ToolbarItem::ClearBoard,
            ToolbarItem::PrevPage,
            ToolbarItem::NextPage,
            ToolbarItem::StealthCapture,
            ToolbarItem::ClickThrough,
            ToolbarItem::ToggleFill,
            ToolbarItem::StrokeStyle,
            ToolbarItem::Settings,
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
        assert_eq!(seen.len(), 32);
    }

    static TEST_CFG_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

    struct HiddenOwnerWindow(HWND);

    impl HiddenOwnerWindow {
        fn new() -> Self {
            use windows::Win32::System::LibraryLoader::GetModuleHandleW;

            // SAFETY: Creating an unshown WS_POPUP owner HWND for hidden toolbar Win32 tests.
            unsafe {
                let hinstance: HINSTANCE = GetModuleHandleW(None)
                    .expect("GetModuleHandleW should succeed")
                    .into();
                // SAFETY: Test owner window proc forwards default Win32 messages safely.
                unsafe extern "system" fn test_owner_wnd_proc(
                    h: HWND,
                    m: u32,
                    w: WPARAM,
                    l: LPARAM,
                ) -> LRESULT {
                    // SAFETY: Delegating unhandled test window messages to `DefWindowProcW`.
                    unsafe { DefWindowProcW(h, m, w, l) }
                }
                let class_name = w!("CapInkToolbarTestOwner");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(test_owner_wnd_proc),
                    hInstance: hinstance,
                    lpszClassName: class_name,
                    ..Default::default()
                };
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(
                    Default::default(),
                    class_name,
                    w!("CapInk Toolbar Test Owner"),
                    WS_POPUP,
                    0,
                    0,
                    120,
                    120,
                    None,
                    None,
                    Some(hinstance),
                    None,
                )
                .expect("hidden test owner CreateWindowExW should succeed");
                Self(hwnd)
            }
        }
    }

    impl Drop for HiddenOwnerWindow {
        fn drop(&mut self) {
            use windows::Win32::UI::WindowsAndMessaging::IsWindow;
            // SAFETY: Destroying owned hidden test HWND if still alive.
            unsafe {
                if IsWindow(Some(self.0)).as_bool() {
                    let _ = DestroyWindow(self.0);
                }
            }
        }
    }

    struct ToolbarWindowGuard(Option<HWND>);

    impl ToolbarWindowGuard {
        fn new(hwnd: HWND) -> Self {
            Self(Some(hwnd))
        }

        fn take(&mut self) -> HWND {
            self.0.take().expect("ToolbarWindowGuard already taken")
        }
    }

    impl Drop for ToolbarWindowGuard {
        fn drop(&mut self) {
            use windows::Win32::UI::WindowsAndMessaging::IsWindow;
            if let Some(hwnd) = self.0.take() {
                // SAFETY: Destroying toolbar HWND on test exit/panic.
                unsafe {
                    if IsWindow(Some(hwnd)).as_bool() {
                        let _ = DestroyWindow(hwnd);
                    }
                }
            }
        }
    }

    struct TempConfigGuard(PathBuf);

    impl TempConfigGuard {
        fn new(tag: &str) -> Self {
            let seq = TEST_CFG_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "capink_toolbar_test_{tag}_{}_{seq}.json",
                std::process::id()
            ));
            Self(path)
        }
    }

    impl Drop for TempConfigGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn all_23_toolbar_items() -> Vec<ToolbarItem> {
        vec![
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
        ]
    }

    fn full_hidden_toolbar_config() -> ToolbarConfig {
        ToolbarConfig {
            visible: false,
            compact: false,
            full_items: all_23_toolbar_items(),
            scale: 1.0,
            position: ToolbarPosition::BottomCenter,
            excluded_from_capture: false,
            opacity: 0.9,
            ..Default::default()
        }
    }

    fn test_monitor_1080p() -> MonitorRect {
        MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap()
    }

    struct TestToolbarFixture {
        engine: Arc<Mutex<CapInkEngine>>,
        tb: ToolbarWindow,
        guard: ToolbarWindowGuard,
        rc: Rc<RefCell<ToolbarState>>,
    }

    fn create_hidden_full_toolbar(
        owner: &HiddenOwnerWindow,
        cfg_path: Option<PathBuf>,
    ) -> TestToolbarFixture {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;

        // SAFETY: Obtaining current module HINSTANCE for test window creation.
        let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None) }
            .expect("GetModuleHandleW should succeed")
            .into();
        let mon = test_monitor_1080p();
        let mut engine = CapInkEngine::new(mon, capink_core::EngineConfig::default());
        engine.toolbar_excluded_from_capture = false;
        let engine = Arc::new(Mutex::new(engine));
        let tb = ToolbarWindow::create_with_config(
            hinstance,
            Arc::clone(&engine),
            owner.0,
            mon,
            full_hidden_toolbar_config(),
            ColorRgba::default_palette().to_vec(),
            cfg_path,
            None,
        )
        .expect("ToolbarWindow::create_with_config should succeed");
        let guard = ToolbarWindowGuard::new(tb.hwnd);
        // SAFETY: Cloning Rc<RefCell<ToolbarState>> on creating test UI thread.
        let rc = unsafe { clone_toolbar_rc(tb.hwnd) }.expect("ToolbarState Rc should exist");
        {
            let mut st = rc.borrow_mut();
            st.motion_pref = MotionPreference::Full;
            st.anim.set_reduced_motion(false);
        }
        TestToolbarFixture {
            engine,
            tb,
            guard,
            rc,
        }
    }

    fn force_paint_hwnd(hwnd: HWND) {
        use windows::Win32::UI::WindowsAndMessaging::SendMessageW;
        // SAFETY: Synchronously invalidating and triggering WM_PAINT without UpdateWindow on hidden HWNDs.
        unsafe {
            let _ = InvalidateRect(Some(hwnd), None, false);
            let _ = SendMessageW(hwnd, WM_PAINT, Some(WPARAM(0)), Some(LPARAM(0)));
        }
    }

    #[inline]
    fn pack_xy_lparam(x: i32, y: i32) -> LPARAM {
        LPARAM((((y as i16 as u16) as isize) << 16) | ((x as i16 as u16) as isize))
    }

    fn slot_center_client(
        slots: &[ToolbarSlot],
        target: ToolbarSlot,
        dpi: u32,
        scale: f32,
    ) -> (usize, i32, i32) {
        let idx = slots
            .iter()
            .position(|&s| s == target)
            .expect("target slot should exist");
        let (grip_w, btn_w, btn_h, _) = toolbar_dimensions_for_scale(slots.len(), dpi, scale);
        let (left, right) = slot_bounds_px(idx, grip_w, btn_w);
        (idx, ((left + right) * 0.5).round() as i32, btn_h / 2)
    }

    fn click_slot(
        hwnd: HWND,
        slots: &[ToolbarSlot],
        target: ToolbarSlot,
        dpi: u32,
        scale: f32,
    ) -> usize {
        use windows::Win32::UI::WindowsAndMessaging::SendMessageW;
        let (idx, cx, cy) = slot_center_client(slots, target, dpi, scale);
        let lp = pack_xy_lparam(cx, cy);
        // SAFETY: Sending synthetic WM_LBUTTONDOWN + WM_LBUTTONUP to hidden toolbar HWND.
        unsafe {
            let _ = SendMessageW(hwnd, WM_LBUTTONDOWN, Some(WPARAM(1)), Some(lp));
            let _ = SendMessageW(hwnd, WM_LBUTTONUP, Some(WPARAM(0)), Some(lp));
        }
        idx
    }

    fn drain_posted_messages(hwnd: HWND) -> Vec<(u32, usize, isize)> {
        use windows::Win32::UI::WindowsAndMessaging::{MSG, PM_REMOVE, PeekMessageW};
        let mut msgs = Vec::new();
        let mut msg = MSG::default();
        // SAFETY: Non-blocking queue drain for posted notifications targeting `hwnd`.
        unsafe {
            while PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE).as_bool() {
                msgs.push((msg.message, msg.wParam.0, msg.lParam.0));
            }
        }
        msgs
    }

    fn pump_hwnd_messages(hwnd: HWND) -> usize {
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, MSG, PM_REMOVE, PeekMessageW,
        };
        let mut count = 0;
        let mut msg = MSG::default();
        // SAFETY: Non-blocking message pump dispatching queued messages for `hwnd`.
        unsafe {
            while PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE).as_bool() {
                let _ = DispatchMessageW(&msg);
                count += 1;
            }
        }
        count
    }

    #[test]
    fn pillar2_full_23_item_d2d_and_gdi_fallback_paint_across_all_states() {
        let _hwnd_lock = super::super::WIN32_HWND_TEST_LOCK.lock();
        let owner = HiddenOwnerWindow::new();
        let tmp = TempConfigGuard::new("paint");
        let TestToolbarFixture {
            engine,
            tb,
            guard: _guard,
            rc,
        } = create_hidden_full_toolbar(&owner, Some(tmp.0.clone()));

        let (slots_len, dpi, scale) = {
            let st = rc.borrow();
            assert_eq!(st.slots.len(), 25);
            assert!(!st.config.compact);
            (st.slots.len(), st.dpi, st.config.scale)
        };
        let (_, _, btn_h, total_w) = toolbar_dimensions_for_scale(slots_len, dpi, scale);

        // Zero-size D2D target clamping guard
        {
            let mut st = rc.borrow_mut();
            if st.d2d_factory.is_some() {
                assert!(ensure_d2d_resources(tb.hwnd, &mut st, 0, 0));
                let rt = st.d2d_target.as_ref().expect("D2D target should exist");
                // SAFETY: Reading pixel size of newly created D2D target.
                let px = unsafe { rt.GetPixelSize() };
                assert_eq!(
                    px,
                    D2D_SIZE_U {
                        width: 1,
                        height: 1
                    }
                );
            }
        }

        let matrix = [
            (
                BoardMode::Transparent,
                false,
                false,
                false,
                Some(1usize),
                ToolKind::Pen,
            ),
            (
                BoardMode::Whiteboard,
                true,
                true,
                true,
                Some(12usize),
                ToolKind::Spotlight,
            ),
            (
                BoardMode::Blackboard,
                true,
                false,
                true,
                Some(24usize),
                ToolKind::Pen,
            ),
        ];

        // 1. Direct2D paint across all 23 items & visual states
        for (mode, frozen, excluded, click_through, hover, tool) in matrix {
            {
                let mut eng = engine.lock();
                eng.set_board_mode(mode);
                eng.zoom_scale = if frozen { 2.0 } else { 1.0 };
                eng.toolbar_excluded_from_capture = excluded;
                eng.click_through = click_through;
                eng.active_tool = tool;
                eng.loupe_enabled = frozen;
                eng.timer.visible = excluded;
            }
            {
                let mut st = rc.borrow_mut();
                st.anim.set_hover(hover);
                if let Some(idx) = hover {
                    st.anim.hover_t[idx] = 1.0;
                }
            }
            force_paint_hwnd(tb.hwnd);

            let st = rc.borrow();
            if st.d2d_factory.is_some() {
                let rt = st
                    .d2d_target
                    .as_ref()
                    .expect("D2D render target should remain valid");
                // SAFETY: Verifying render target resized cleanly to full toolbar pixel bounds.
                let px = unsafe { rt.GetPixelSize() };
                assert_eq!(
                    px,
                    D2D_SIZE_U {
                        width: total_w.max(1) as u32,
                        height: btn_h.max(1) as u32,
                    }
                );
                assert!(st.cached_icons.is_some());
            }
        }

        // 2. GDI double-buffered fallback paint across the same states
        {
            let mut st = rc.borrow_mut();
            st.d2d_factory = None;
            st.d2d_target = None;
            st.d2d_brush = None;
        }
        for (mode, frozen, excluded, click_through, hover, tool) in matrix {
            {
                let mut eng = engine.lock();
                eng.set_board_mode(mode);
                eng.zoom_scale = if frozen { 2.0 } else { 1.0 };
                eng.toolbar_excluded_from_capture = excluded;
                eng.click_through = click_through;
                eng.active_tool = tool;
                eng.loupe_enabled = frozen;
                eng.timer.visible = excluded;
            }
            {
                let mut st = rc.borrow_mut();
                st.anim.set_hover(hover);
                if let Some(idx) = hover {
                    st.anim.hover_t[idx] = 1.0;
                }
            }
            force_paint_hwnd(tb.hwnd);
            assert!(rc.borrow().d2d_target.is_none());
        }

        // Verify slot_gdi_label across all slots and compact/board variants
        let snap_white = ToolbarPaintSnapshot {
            active_tool: ToolKind::Pen,
            active_color: ColorRgba::BLUE_ACCENT,
            board_mode: BoardMode::Whiteboard,
            custom_board_color: ColorRgba::new(22, 48, 38, 255),
            shape_filled: false,
            rainbow_ink: false,
            cursor_halo: false,
            camera_visible: false,
            loupe_active: false,
            timer_active: false,
            stroke_style: capink_core::StrokeStyleKind::Solid,
            click_through: false,
            frozen: false,
            excluded: false,
            compact: true,
        };
        let snap_black = ToolbarPaintSnapshot {
            board_mode: BoardMode::Blackboard,
            compact: false,
            ..snap_white
        };
        for &slot in &rc.borrow().slots {
            assert!(!slot_gdi_label(slot, snap_white, Locale::En).is_empty());
            assert!(!slot_gdi_label(slot, snap_black, Locale::En).is_empty());
        }
        assert_eq!(
            slot_gdi_label(ToolbarSlot::ToggleCompact, snap_white, Locale::En),
            ">"
        );
        assert_eq!(
            slot_gdi_label(ToolbarSlot::ToggleCompact, snap_black, Locale::En),
            "<"
        );
    }

    // The stored monitor goes stale when the window is dragged to another monitor; both
    // WM_DPICHANGED and WM_EXITSIZEMOVE must refresh it from the HWND (#196).
    #[test]
    fn dpi_changed_and_exit_size_move_refresh_a_stale_monitor_from_the_hwnd() {
        use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

        let _hwnd_lock = super::super::WIN32_HWND_TEST_LOCK.lock();
        let owner = HiddenOwnerWindow::new();
        let tmp = TempConfigGuard::new("stale_monitor");
        let TestToolbarFixture {
            engine: _engine,
            tb,
            guard: _guard,
            rc,
        } = create_hidden_full_toolbar(&owner, Some(tmp.0.clone()));
        let stale = MonitorRect::new(MonitorId(9999), 7000, 7000, 640, 480, 1.0).unwrap();
        let real = super::super::monitors::monitor_for_hwnd(tb.hwnd, stale);
        // `monitor_for_hwnd` keeps the caller's id, so staleness shows in the physical geometry.
        let geometry = |m: &MonitorRect| (m.phys_x, m.phys_y, m.phys_width, m.phys_height);
        assert_ne!(
            geometry(&real),
            geometry(&stale),
            "the real monitor must differ from the stale one"
        );

        rc.borrow_mut().monitor = stale;
        let mut suggested = RECT {
            left: 120,
            top: 80,
            right: 1120,
            bottom: 180,
        };
        // SAFETY: Synchronous messages to the live hidden toolbar HWND; lparam outlives the call.
        unsafe {
            let _ = SendMessageW(
                tb.hwnd,
                WM_DPICHANGED,
                Some(WPARAM((144 << 16) | 144)),
                Some(LPARAM((&mut suggested as *mut RECT) as isize)),
            );
        }
        {
            let st = rc.borrow();
            assert_eq!(
                geometry(&st.monitor),
                geometry(&real),
                "DPI change must refresh the monitor"
            );
            assert_eq!(
                st.work_rect,
                super::super::monitors::work_rect_for_monitor(&st.monitor)
            );
        }

        rc.borrow_mut().monitor = stale;
        // SAFETY: Synchronous message to the live hidden toolbar HWND.
        unsafe {
            let _ = SendMessageW(tb.hwnd, WM_EXITSIZEMOVE, Some(WPARAM(0)), Some(LPARAM(0)));
        }
        assert_eq!(
            geometry(&rc.borrow().monitor),
            geometry(&real),
            "end of drag must refresh the monitor before saving the position"
        );
    }

    #[test]
    fn pillar2_wndproc_hittest_cursor_nc_tooltip_hover_and_timer_settle() {
        use windows::Win32::UI::WindowsAndMessaging::{HTCLIENT, IsWindowVisible, SendMessageW};

        let _hwnd_lock = super::super::WIN32_HWND_TEST_LOCK.lock();
        let owner = HiddenOwnerWindow::new();
        let TestToolbarFixture {
            engine: _engine,
            tb,
            guard: _guard,
            rc,
        } = create_hidden_full_toolbar(&owner, None);
        let (slots, dpi, scale) = {
            let st = rc.borrow();
            (st.slots.clone(), st.dpi, st.config.scale)
        };
        let (grip_w, btn_w, btn_h, _) = toolbar_dimensions_for_scale(slots.len(), dpi, scale);

        // SAFETY: Dispatching Win32 probe messages directly to hidden toolbar HWND.
        unsafe {
            assert_eq!(
                SendMessageW(
                    tb.hwnd,
                    WM_TABLET_QUERYSYSTEMGESTURESTATUS,
                    Some(WPARAM(0)),
                    Some(LPARAM(0)),
                ),
                LRESULT(0x0000_0001 | 0x0000_0100 | 0x0001_0000)
            );
            assert_eq!(
                SendMessageW(tb.hwnd, WM_ERASEBKGND, Some(WPARAM(0)), Some(LPARAM(0))),
                LRESULT(1)
            );
            assert_eq!(
                SendMessageW(tb.hwnd, WM_MOUSEACTIVATE, Some(WPARAM(0)), Some(LPARAM(0))),
                LRESULT(MA_NOACTIVATE as isize)
            );

            let mut wr = RECT::default();
            GetWindowRect(tb.hwnd, &mut wr).expect("GetWindowRect should succeed");
            assert_eq!(
                SendMessageW(
                    tb.hwnd,
                    WM_NCHITTEST,
                    Some(WPARAM(0)),
                    Some(pack_xy_lparam(wr.left + grip_w / 2, wr.top + btn_h / 2)),
                ),
                LRESULT(HTCAPTION as isize)
            );
            assert_eq!(
                SendMessageW(
                    tb.hwnd,
                    WM_NCHITTEST,
                    Some(WPARAM(0)),
                    Some(pack_xy_lparam(
                        wr.left + grip_w + btn_w / 2,
                        wr.top + btn_h / 2
                    )),
                ),
                LRESULT(HTCLIENT as isize)
            );

            assert_eq!(
                SendMessageW(
                    tb.hwnd,
                    WM_SETCURSOR,
                    Some(WPARAM(tb.hwnd.0 as usize)),
                    Some(LPARAM(HTCAPTION as isize)),
                ),
                LRESULT(1)
            );
            let _ = SendMessageW(
                tb.hwnd,
                WM_SETCURSOR,
                Some(WPARAM(tb.hwnd.0 as usize)),
                Some(LPARAM(HTCLIENT as isize)),
            );

            // Non-client grip hover -> tooltip + WM_NCMOUSELEAVE
            let _ = SendMessageW(
                tb.hwnd,
                WM_NCMOUSEMOVE,
                Some(WPARAM(HTCAPTION as usize)),
                Some(LPARAM(0)),
            );
            assert_eq!(rc.borrow().anim.hovered_btn, Some(0));
            assert_eq!(rc.borrow().tooltip_slot, Some(0));

            let _ = SendMessageW(tb.hwnd, WM_NCMOUSELEAVE, Some(WPARAM(0)), Some(LPARAM(0)));
            assert_eq!(rc.borrow().anim.hovered_btn, None);
            assert_eq!(rc.borrow().tooltip_slot, None);
            assert!(!rc.borrow().tracking_nc_mouse_leave);

            // Client tool slot hover -> tooltip HWND painted via WM_PAINT -> WM_SHOWWINDOW(0) & WM_MOUSELEAVE
            let (pen_idx, px, py) =
                slot_center_client(&slots, ToolbarSlot::Item(ToolbarItem::Pen), dpi, scale);
            let _ = SendMessageW(
                tb.hwnd,
                WM_MOUSEMOVE,
                Some(WPARAM(0)),
                Some(pack_xy_lparam(px, py)),
            );
            let tip_hwnd = {
                let st = rc.borrow();
                assert_eq!(st.anim.hovered_btn, Some(pen_idx));
                assert_eq!(st.tooltip_slot, Some(pen_idx));
                assert!(st.timer_active);
                st.tooltip_hwnd.expect("tooltip HWND should exist")
            };
            assert_eq!(
                SendMessageW(tip_hwnd, WM_ERASEBKGND, Some(WPARAM(0)), Some(LPARAM(0))),
                LRESULT(1)
            );
            assert_eq!(
                SendMessageW(tip_hwnd, WM_MOUSEACTIVATE, Some(WPARAM(0)), Some(LPARAM(0))),
                LRESULT(MA_NOACTIVATE as isize)
            );
            force_paint_hwnd(tip_hwnd);

            let _ = SendMessageW(tb.hwnd, WM_SHOWWINDOW, Some(WPARAM(0)), Some(LPARAM(0)));
            assert_eq!(rc.borrow().tooltip_slot, None);
            assert!(!IsWindowVisible(tip_hwnd).as_bool());

            let (hi_idx, hx, hy) = slot_center_client(
                &slots,
                ToolbarSlot::Item(ToolbarItem::Highlighter),
                dpi,
                scale,
            );
            let _ = SendMessageW(
                tb.hwnd,
                WM_MOUSEMOVE,
                Some(WPARAM(0)),
                Some(pack_xy_lparam(hx, hy)),
            );
            assert_eq!(rc.borrow().anim.hovered_btn, Some(hi_idx));
            assert_eq!(rc.borrow().tooltip_slot, Some(hi_idx));

            let _ = SendMessageW(tb.hwnd, WM_MOUSELEAVE, Some(WPARAM(0)), Some(LPARAM(0)));
            assert_eq!(rc.borrow().anim.hovered_btn, None);
            assert_eq!(rc.borrow().tooltip_slot, None);
            assert!(!rc.borrow().tracking_mouse_leave);
            assert!(!IsWindowVisible(tip_hwnd).as_bool());

            // Step WM_TIMER until idle animation stops cleanly
            for _ in 0..240 {
                if !rc.borrow().timer_active {
                    break;
                }
                let _ = SendMessageW(
                    tb.hwnd,
                    WM_TIMER,
                    Some(WPARAM(TIMER_TOOLBAR_ANIM)),
                    Some(LPARAM(0)),
                );
            }
            assert!(!rc.borrow().timer_active);
            assert!(!rc.borrow().anim.is_animating());

            // Reduced-motion mode snaps immediately without starting a frame timer
            {
                let mut st = rc.borrow_mut();
                st.motion_pref = MotionPreference::Reduced;
                st.anim.set_reduced_motion(true);
            }
            let _ = SendMessageW(
                tb.hwnd,
                WM_MOUSEMOVE,
                Some(WPARAM(0)),
                Some(pack_xy_lparam(px, py)),
            );
            assert!(!rc.borrow().timer_active);
            assert!(!rc.borrow().anim.is_animating());
        }
    }

    #[test]
    fn pillar2_slot_clicks_capture_cancel_and_out_of_bounds() {
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowDisplayAffinity, SendMessageW};

        let _hwnd_lock = super::super::WIN32_HWND_TEST_LOCK.lock();
        let owner = HiddenOwnerWindow::new();
        let tmp = TempConfigGuard::new("clicks");
        let TestToolbarFixture {
            engine,
            tb,
            guard: _guard,
            rc,
        } = create_hidden_full_toolbar(&owner, Some(tmp.0.clone()));
        force_paint_hwnd(tb.hwnd);

        let (slots, dpi, scale) = {
            let st = rc.borrow();
            (st.slots.clone(), st.dpi, st.config.scale)
        };

        // Seed board item for ClearBoard verification
        engine.lock().doc.steps.push(capink_core::StepBadgeItem {
            id: 1,
            number: 1,
            pos: (0.5, 0.5),
            color: ColorRgba::new(239, 68, 68, 255),
            radius_dip: 14.0,
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
        });

        click_slot(
            tb.hwnd,
            &slots,
            ToolbarSlot::Item(ToolbarItem::Eraser),
            dpi,
            scale,
        );
        assert_eq!(engine.lock().active_tool, ToolKind::EraserStroke);

        click_slot(
            tb.hwnd,
            &slots,
            ToolbarSlot::Item(ToolbarItem::Pen),
            dpi,
            scale,
        );
        assert_eq!(engine.lock().active_tool, ToolKind::Pen);
        assert!(!engine.lock().click_through);

        // Clicking active Pen toggles back to Click-Through, and clicking again resumes Pen
        click_slot(
            tb.hwnd,
            &slots,
            ToolbarSlot::Item(ToolbarItem::Pen),
            dpi,
            scale,
        );
        assert!(engine.lock().click_through);
        click_slot(
            tb.hwnd,
            &slots,
            ToolbarSlot::Item(ToolbarItem::Pen),
            dpi,
            scale,
        );
        assert!(!engine.lock().click_through);

        let _ = drain_posted_messages(owner.0);
        click_slot(
            tb.hwnd,
            &slots,
            ToolbarSlot::Item(ToolbarItem::ClearBoard),
            dpi,
            scale,
        );
        assert!(engine.lock().doc.steps.is_empty());
        assert!(
            drain_posted_messages(owner.0)
                .iter()
                .any(|&(m, _, _)| m == WM_APP_SYNC_AND_RENDER)
        );

        click_slot(
            tb.hwnd,
            &slots,
            ToolbarSlot::Item(ToolbarItem::BoardMode),
            dpi,
            scale,
        );
        assert_eq!(engine.lock().doc.mode, BoardMode::Whiteboard);
        assert!(
            drain_posted_messages(owner.0)
                .iter()
                .any(|&(m, _, _)| m == WM_APP_SYNC_AND_RENDER)
        );

        let prev_color = engine.lock().active_color;
        click_slot(
            tb.hwnd,
            &slots,
            ToolbarSlot::Item(ToolbarItem::ColorCycle),
            dpi,
            scale,
        );
        assert_ne!(engine.lock().active_color, prev_color);

        click_slot(
            tb.hwnd,
            &slots,
            ToolbarSlot::Item(ToolbarItem::StealthCapture),
            dpi,
            scale,
        );
        assert!(engine.lock().toolbar_excluded_from_capture);
        assert_eq!(
            rc.borrow().visibility,
            CaptureVisibility::ExcludedFromCapture
        );
        let mut aff = 0u32;
        // SAFETY: Querying Win32 display affinity on toolbar HWND.
        if unsafe { GetWindowDisplayAffinity(tb.hwnd, &mut aff) }.is_ok() {
            assert_eq!(aff, WDA_EXCLUDEFROMCAPTURE.0);
        }
        AppConfig::flush_pending_config_updates();
        let saved_cfg = AppConfig::load_or_default(&tmp.0);
        assert!(saved_cfg.toolbar.excluded_from_capture);

        let _ = drain_posted_messages(owner.0);
        click_slot(
            tb.hwnd,
            &slots,
            ToolbarSlot::Item(ToolbarItem::FreezeZoom),
            dpi,
            scale,
        );
        assert!(
            drain_posted_messages(owner.0).iter().any(|&(m, w, _)| {
                m == WM_APP_EXEC_ACTION && w == EXEC_ACTION_TOGGLE_FREEZE_ZOOM
            })
        );

        click_slot(
            tb.hwnd,
            &slots,
            ToolbarSlot::Item(ToolbarItem::ClickThrough),
            dpi,
            scale,
        );
        assert!(engine.lock().click_through);

        let _ = drain_posted_messages(owner.0);
        // SAFETY: Checking live Shift key state so HideOrQuit assertion matches current modifier state.
        let shift_held = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
        click_slot(
            tb.hwnd,
            &slots,
            ToolbarSlot::Item(ToolbarItem::HideOrQuit),
            dpi,
            scale,
        );
        let hide_msgs = drain_posted_messages(owner.0);
        if shift_held {
            assert!(
                hide_msgs
                    .iter()
                    .any(|&(m, w, _)| m == WM_APP_EXEC_ACTION && w == EXEC_ACTION_QUIT)
            );
        } else {
            assert!(!engine.lock().overlay_visible);
            assert!(
                hide_msgs
                    .iter()
                    .any(|&(m, _, _)| m == WM_APP_SYNC_AND_RENDER)
            );
        }

        // ToggleCompact flips compact, changes slot count, and resizes D2D render target
        rc.borrow_mut().debouncer.set_base_cooldown_ms(0);
        click_slot(tb.hwnd, &slots, ToolbarSlot::ToggleCompact, dpi, scale);
        {
            let st = rc.borrow();
            assert!(st.config.compact);
            assert_eq!(st.slots.len(), 10);
            let (_, _, compact_h, compact_w) =
                toolbar_dimensions_for_scale(st.slots.len(), st.dpi, st.config.scale);
            if let Some(rt) = st.d2d_target.as_ref() {
                // SAFETY: Verifying D2D render target resized cleanly to compact dimensions.
                let px = unsafe { rt.GetPixelSize() };
                assert_eq!(
                    px,
                    D2D_SIZE_U {
                        width: compact_w.max(1) as u32,
                        height: compact_h.max(1) as u32,
                    }
                );
            }
        }
        AppConfig::flush_pending_config_updates();
        assert!(AppConfig::load_or_default(&tmp.0).toolbar.compact);

        // Toggle back to full for capture-cancel & out-of-bounds checks
        let compact_slots = rc.borrow().slots.clone();
        click_slot(
            tb.hwnd,
            &compact_slots,
            ToolbarSlot::ToggleCompact,
            dpi,
            scale,
        );
        assert!(!rc.borrow().config.compact);

        // WM_LBUTTONDOWN + WM_CAPTURECHANGED cancels cleanly
        let (eraser_idx, ex, ey) =
            slot_center_client(&slots, ToolbarSlot::Item(ToolbarItem::Eraser), dpi, scale);
        // SAFETY: Sending WM_LBUTTONDOWN followed by WM_CAPTURECHANGED and out-of-bounds WM_LBUTTONUP.
        unsafe {
            let _ = SendMessageW(
                tb.hwnd,
                WM_LBUTTONDOWN,
                Some(WPARAM(1)),
                Some(pack_xy_lparam(ex, ey)),
            );
            assert_eq!(rc.borrow().press_anchor_idx, Some(eraser_idx));
            let _ = SendMessageW(tb.hwnd, WM_CAPTURECHANGED, Some(WPARAM(0)), Some(LPARAM(0)));
            let _ = ReleaseCapture();
            assert_eq!(rc.borrow().press_anchor_idx, None);
            assert_eq!(rc.borrow().anim.pressed_btn, None);

            // WM_LBUTTONDOWN + WM_LBUTTONUP out-of-bounds does NOT trigger Eraser
            let (cur_slots, cur_dpi, cur_scale) = {
                let st = rc.borrow();
                (st.slots.clone(), st.dpi, st.config.scale)
            };
            let (ex2, ey2) = (
                slot_center_client(
                    &cur_slots,
                    ToolbarSlot::Item(ToolbarItem::Eraser),
                    cur_dpi,
                    cur_scale,
                )
                .1,
                slot_center_client(
                    &cur_slots,
                    ToolbarSlot::Item(ToolbarItem::Eraser),
                    cur_dpi,
                    cur_scale,
                )
                .2,
            );
            let _ = SendMessageW(
                tb.hwnd,
                WM_LBUTTONDOWN,
                Some(WPARAM(1)),
                Some(pack_xy_lparam(ex2, ey2)),
            );
            assert_eq!(rc.borrow().press_anchor_idx, Some(eraser_idx));
            let _ = SendMessageW(
                tb.hwnd,
                WM_LBUTTONUP,
                Some(WPARAM(0)),
                Some(pack_xy_lparam(-25, -25)),
            );
            assert_eq!(rc.borrow().press_anchor_idx, None);
            assert_eq!(rc.borrow().anim.pressed_btn, None);
            assert_eq!(engine.lock().active_tool, ToolKind::Pen);
        }
    }

    #[test]
    fn pillar2_monitor_dpi_opacity_exitsizemove_and_default_create() {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowDisplayAffinity, IsWindow, SendMessageW,
        };

        let _hwnd_lock = super::super::WIN32_HWND_TEST_LOCK.lock();
        let owner = HiddenOwnerWindow::new();
        let tmp = TempConfigGuard::new("env");
        let TestToolbarFixture {
            engine,
            tb,
            guard: _guard,
            rc,
        } = create_hidden_full_toolbar(&owner, Some(tmp.0.clone()));
        force_paint_hwnd(tb.hwnd);

        // reposition_to_monitor via PostMessageW + queue pump
        let mon2 = MonitorRect::new(MonitorId(2), 1920, 0, 2560, 1440, 1.5).unwrap();
        tb.reposition_to_monitor(mon2);
        assert!(pump_hwnd_messages(tb.hwnd) > 0);
        assert_eq!(rc.borrow().monitor, mon2);
        assert_eq!(rc.borrow().dpi, 144);

        // set_capture_visibility both directions
        tb.set_capture_visibility(CaptureVisibility::ExcludedFromCapture);
        let _ = pump_hwnd_messages(tb.hwnd);
        assert_eq!(
            rc.borrow().visibility,
            CaptureVisibility::ExcludedFromCapture
        );
        let mut aff = 0u32;
        // SAFETY: Querying Win32 display affinity after ExcludedFromCapture message.
        if unsafe { GetWindowDisplayAffinity(tb.hwnd, &mut aff) }.is_ok() {
            assert_eq!(aff, WDA_EXCLUDEFROMCAPTURE.0);
        }

        tb.set_capture_visibility(CaptureVisibility::VisibleInCapture);
        let _ = pump_hwnd_messages(tb.hwnd);
        assert_eq!(rc.borrow().visibility, CaptureVisibility::VisibleInCapture);
        // SAFETY: Querying Win32 display affinity after VisibleInCapture message.
        if unsafe { GetWindowDisplayAffinity(tb.hwnd, &mut aff) }.is_ok() {
            assert_eq!(aff, WDA_NONE.0);
        }

        // WM_DPICHANGED with lparam == 0 (no-op) and valid 144-DPI RECT
        rc.borrow_mut().dpi = 96;
        // SAFETY: Sending WM_DPICHANGED with null and valid RECTs, WM_EXITSIZEMOVE, and opacity updates.
        unsafe {
            assert_eq!(
                SendMessageW(
                    tb.hwnd,
                    WM_DPICHANGED,
                    Some(WPARAM((192 << 16) | 192)),
                    Some(LPARAM(0)),
                ),
                LRESULT(0)
            );
            assert_eq!(rc.borrow().dpi, 96);

            let mut suggested = RECT {
                left: 120,
                top: 80,
                right: 1120,
                bottom: 180,
            };
            assert_eq!(
                SendMessageW(
                    tb.hwnd,
                    WM_DPICHANGED,
                    Some(WPARAM((144 << 16) | 144)),
                    Some(LPARAM((&mut suggested as *mut RECT) as isize)),
                ),
                LRESULT(0)
            );
            assert_eq!(rc.borrow().dpi, 144);
            let (wx, wy, ww, wh, exp_w, exp_h) = {
                let st = rc.borrow();
                (
                    st.work_rect.0,
                    st.work_rect.1,
                    st.work_rect.2,
                    st.work_rect.3,
                    st.responsive.total_w,
                    st.responsive.total_h,
                )
            };
            let max_x = wx + (ww as i32).saturating_sub(exp_w).max(0);
            let max_y = wy + (wh as i32).saturating_sub(exp_h).max(0);
            let mut wr = RECT::default();
            GetWindowRect(tb.hwnd, &mut wr).expect("GetWindowRect should succeed");
            assert_eq!(wr.left, suggested.left.clamp(wx, max_x.max(wx)));
            assert_eq!(wr.top, suggested.top.clamp(wy, max_y.max(wy)));
            assert_eq!(wr.right - wr.left, exp_w);
            assert_eq!(wr.bottom - wr.top, exp_h);

            // WM_EXITSIZEMOVE persists Custom position
            let _ = SendMessageW(tb.hwnd, WM_EXITSIZEMOVE, Some(WPARAM(0)), Some(LPARAM(0)));
            assert!(matches!(
                rc.borrow().config.position,
                ToolbarPosition::Custom { .. }
            ));
            AppConfig::flush_pending_config_updates();
            let saved = AppConfig::load_or_default(&tmp.0);
            assert!(matches!(
                saved.toolbar.position,
                ToolbarPosition::Custom { .. }
            ));

            // apply_toolbar_opacity(0.6, 1.0, f32::NAN)
            apply_toolbar_opacity(tb.hwnd, 0.6);
            assert_ne!(
                GetWindowLongPtrW(tb.hwnd, GWL_EXSTYLE) & (WS_EX_LAYERED.0 as isize),
                0
            );
            apply_toolbar_opacity(tb.hwnd, 1.0);
            assert_eq!(
                GetWindowLongPtrW(tb.hwnd, GWL_EXSTYLE) & (WS_EX_LAYERED.0 as isize),
                0
            );
            apply_toolbar_opacity(tb.hwnd, 0.5);
            apply_toolbar_opacity(tb.hwnd, f32::NAN);
            assert_eq!(
                GetWindowLongPtrW(tb.hwnd, GWL_EXSTYLE) & (WS_EX_LAYERED.0 as isize),
                0
            );

            // ToolbarWindow::create smoke test
            let hinstance: HINSTANCE = GetModuleHandleW(None)
                .expect("GetModuleHandleW should succeed")
                .into();
            let tb_def = ToolbarWindow::create(
                hinstance,
                Arc::clone(&engine),
                owner.0,
                CaptureVisibility::ExcludedFromCapture,
            )
            .expect("ToolbarWindow::create should succeed");
            let _ = ShowWindow(tb_def.hwnd, SW_HIDE);
            assert!(IsWindow(Some(tb_def.hwnd)).as_bool());
            assert!(is_toolbar_alive(tb_def.hwnd));
            DestroyWindow(tb_def.hwnd).expect("DestroyWindow(tb_def) should succeed");
            assert!(!IsWindow(Some(tb_def.hwnd)).as_bool());
        }
    }

    #[test]
    fn pillar2_context_menu_build_apply_and_destroy_window_cleanup() {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetMenuItemCount, GetMenuState, GetSubMenu, IsWindow, MF_BYCOMMAND, SendMessageW,
        };

        let _hwnd_lock = super::super::WIN32_HWND_TEST_LOCK.lock();
        let owner = HiddenOwnerWindow::new();
        let tmp = TempConfigGuard::new("menu");
        let TestToolbarFixture {
            engine: _engine,
            tb,
            mut guard,
            rc,
        } = create_hidden_full_toolbar(&owner, Some(tmp.0.clone()));

        // Verify build_toolbar_context_menu structure, submenus, checked flags, and DestroyMenu
        let hmenu = build_toolbar_context_menu(
            true,
            true,
            true,
            true,
            1.25,
            ToolbarPosition::TopRight,
            ToolbarOrientation::Horizontal,
            ToolbarTheme::Light,
            LanguageSetting::Es,
            Locale::Es,
        )
        .expect("build_toolbar_context_menu should succeed");
        // SAFETY: Inspecting built HMENU structure and destroying menu handle cleanly.
        unsafe {
            assert_eq!(GetMenuItemCount(Some(hmenu)), 14);
            assert_ne!(
                GetMenuState(hmenu, IDM_TB_SHAPE_FILL as u32, MF_BYCOMMAND) & MF_CHECKED.0,
                0
            );
            assert_ne!(
                GetMenuState(hmenu, IDM_TB_COMPACT as u32, MF_BYCOMMAND) & MF_CHECKED.0,
                0
            );
            assert_ne!(
                GetMenuState(hmenu, IDM_TB_STEALTH as u32, MF_BYCOMMAND) & MF_CHECKED.0,
                0
            );
            assert_ne!(
                GetMenuState(hmenu, IDM_TB_AUTO_HIDE as u32, MF_BYCOMMAND) & MF_CHECKED.0,
                0
            );

            let scale_sub = GetSubMenu(hmenu, 3);
            assert!(!scale_sub.is_invalid());
            assert_eq!(GetMenuItemCount(Some(scale_sub)), 4);
            assert_ne!(
                GetMenuState(scale_sub, IDM_TB_SCALE_125 as u32, MF_BYCOMMAND) & MF_CHECKED.0,
                0
            );
            assert_eq!(
                GetMenuState(scale_sub, IDM_TB_SCALE_100 as u32, MF_BYCOMMAND) & MF_CHECKED.0,
                0
            );

            let pos_sub = GetSubMenu(hmenu, 4);
            assert!(!pos_sub.is_invalid());
            assert_eq!(GetMenuItemCount(Some(pos_sub)), 6);
            assert_ne!(
                GetMenuState(pos_sub, IDM_TB_POS_TOP_RIGHT as u32, MF_BYCOMMAND) & MF_CHECKED.0,
                0
            );
            assert_eq!(
                GetMenuState(pos_sub, IDM_TB_POS_BOTTOM_CENTER as u32, MF_BYCOMMAND) & MF_CHECKED.0,
                0
            );

            let orient_sub = GetSubMenu(hmenu, 5);
            assert!(!orient_sub.is_invalid());
            assert_eq!(GetMenuItemCount(Some(orient_sub)), 2);
            assert_ne!(
                GetMenuState(orient_sub, IDM_TB_ORIENT_HORIZ as u32, MF_BYCOMMAND) & MF_CHECKED.0,
                0
            );

            DestroyMenu(hmenu).expect("DestroyMenu(hmenu) should succeed");
        }

        // Exercise apply_toolbar_context_menu_selection across all 12 IDM_TB_* IDs + unknown
        apply_toolbar_context_menu_selection(tb.hwnd, &rc, IDM_TB_COMPACT);
        assert!(rc.borrow().config.compact);

        apply_toolbar_context_menu_selection(tb.hwnd, &rc, IDM_TB_STEALTH);
        assert!(rc.borrow().config.excluded_from_capture);

        for (cmd, expected_scale) in [
            (IDM_TB_SCALE_80, 0.8),
            (IDM_TB_SCALE_100, 1.0),
            (IDM_TB_SCALE_125, 1.25),
            (IDM_TB_SCALE_150, 1.5),
        ] {
            apply_toolbar_context_menu_selection(tb.hwnd, &rc, cmd);
            assert!((rc.borrow().config.scale - expected_scale).abs() < 1e-4);
        }

        for (cmd, expected_pos) in [
            (IDM_TB_POS_BOTTOM_CENTER, ToolbarPosition::BottomCenter),
            (IDM_TB_POS_TOP_CENTER, ToolbarPosition::TopCenter),
            (IDM_TB_POS_TOP_RIGHT, ToolbarPosition::TopRight),
            (IDM_TB_POS_BOTTOM_RIGHT, ToolbarPosition::BottomRight),
        ] {
            apply_toolbar_context_menu_selection(tb.hwnd, &rc, cmd);
            assert_eq!(rc.borrow().config.position, expected_pos);
        }

        apply_toolbar_context_menu_selection(tb.hwnd, &rc, IDM_TB_THEME_LIGHT);
        assert_eq!(rc.borrow().config.theme, ToolbarTheme::Light);
        apply_toolbar_context_menu_selection(tb.hwnd, &rc, IDM_TB_LANG_ES);
        assert_eq!(rc.borrow().locale, Locale::Es);
        apply_toolbar_context_menu_selection(tb.hwnd, &rc, IDM_TB_RESET);
        assert_eq!(rc.borrow().config, ToolbarConfig::default());

        // Verify double-click debounce suppresses rapid accidental repeat toggles
        rc.borrow_mut().debouncer.set_base_cooldown_ms(500);
        let toggle_idx = rc
            .borrow()
            .slots
            .iter()
            .position(|&s| matches!(s, ToolbarSlot::ToggleCompact))
            .unwrap();
        let before_compact = rc.borrow().config.compact;
        execute_slot_action(tb.hwnd, &rc, toggle_idx);
        assert_ne!(rc.borrow().config.compact, before_compact);
        execute_slot_action(tb.hwnd, &rc, toggle_idx);
        assert_ne!(rc.borrow().config.compact, before_compact);

        let _ = drain_posted_messages(owner.0);
        apply_toolbar_context_menu_selection(tb.hwnd, &rc, 9999);
        assert!(drain_posted_messages(owner.0).is_empty());

        apply_toolbar_context_menu_selection(tb.hwnd, &rc, IDM_TB_QUIT);
        assert!(
            drain_posted_messages(owner.0)
                .iter()
                .any(|&(m, w, _)| m == WM_APP_EXEC_ACTION && w == EXEC_ACTION_QUIT)
        );

        // Trigger active hover + tooltip + timer before DestroyWindow to verify full teardown
        // (IDM_TB_RESET restored MotionPreference::System, so force Full on CI VMs with OS animations off.)
        {
            let mut st = rc.borrow_mut();
            st.motion_pref = MotionPreference::Full;
            st.anim.set_reduced_motion(false);
        }
        let (slots, dpi, scale) = {
            let st = rc.borrow();
            (st.slots.clone(), st.dpi, st.config.scale)
        };
        let (_, px, py) =
            slot_center_client(&slots, ToolbarSlot::Item(ToolbarItem::Pen), dpi, scale);
        // SAFETY: Activating tooltip + animation timer before DestroyWindow teardown.
        unsafe {
            let _ = SendMessageW(
                tb.hwnd,
                WM_MOUSEMOVE,
                Some(WPARAM(0)),
                Some(pack_xy_lparam(px, py)),
            );
        }
        let tip_hwnd = rc.borrow().tooltip_hwnd.expect("tooltip HWND should exist");
        assert!(rc.borrow().timer_active);

        let weak_rc = Rc::downgrade(&rc);
        drop(rc);
        let hwnd = guard.take();
        // SAFETY: Destroying live hidden toolbar HWND and verifying tooltip/state reclamation.
        unsafe {
            DestroyWindow(hwnd).expect("DestroyWindow should succeed");
            assert!(!IsWindow(Some(hwnd)).as_bool());
            assert!(!IsWindow(Some(tip_hwnd)).as_bool());
        }
        assert!(!is_toolbar_alive(hwnd));
        assert!(weak_rc.upgrade().is_none());
    }

    #[test]
    fn vertical_orientation_layout_and_hit_testing_work_on_hidden_hwnd() {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        let _hwnd_lock = super::super::WIN32_HWND_TEST_LOCK.lock();
        let owner = HiddenOwnerWindow::new();
        let monitor = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut cfg = AppConfig::default();
        cfg.toolbar.orientation = ToolbarOrientation::Vertical;
        cfg.toolbar.position = ToolbarPosition::TopLeft;
        cfg.toolbar.visible = false;
        let engine = Arc::new(Mutex::new(CapInkEngine::new(
            monitor,
            capink_core::EngineConfig::default(),
        )));

        // SAFETY: Querying process module instance handle for test toolbar creation.
        let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None).unwrap() }.into();
        let tb = ToolbarWindow::create_with_app_config(
            hinstance,
            Arc::clone(&engine),
            owner.0,
            monitor,
            &cfg,
            None,
            None,
        )
        .expect("vertical toolbar creation should succeed");
        let _guard = ToolbarWindowGuard::new(tb.hwnd);

        // SAFETY: Cloning test `ToolbarState` handle on owning UI thread.
        let rc = unsafe { clone_toolbar_rc(tb.hwnd) }.expect("ToolbarState must exist");
        {
            let st = rc.borrow();
            assert!(
                st.responsive.total_h > st.responsive.total_w,
                "vertical toolbar height ({}) must exceed width ({})",
                st.responsive.total_h,
                st.responsive.total_w
            );
            let slot_count = st.slots.len();
            let (l, t, r, b) =
                slot_rect_px_oriented(1, st.responsive, ToolbarOrientation::Vertical);
            let cx = ((l + r) * 0.5) as i32;
            let cy = ((t + b) * 0.5) as i32;
            assert_eq!(
                hit_test_slot_index_oriented(
                    cx,
                    cy,
                    slot_count,
                    st.responsive,
                    ToolbarOrientation::Vertical,
                ),
                1
            );
        }

        // Toggle auto-hide via context menu handler and verify atomic accessor
        apply_toolbar_context_menu_selection(tb.hwnd, &rc, IDM_TB_AUTO_HIDE);
        assert!(tb.auto_hide_while_drawing());
        apply_toolbar_context_menu_selection(tb.hwnd, &rc, IDM_TB_AUTO_HIDE);
        assert!(!tb.auto_hide_while_drawing());
    }
}
