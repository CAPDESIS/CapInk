use super::capture::read_clipboard_unicode_text;
use super::monitors::work_rect_for_monitor;
use super::toolbar::{ResolvedTheme, resolve_theme_from_config};
use super::tray::account_badge_label;
use crate::PlatformError;
use crate::account_badge::{activate_license, resolve_account_badge};
use crate::panic_log::catch_panic;
use crate::wide::to_wide_z;
use capink_core::config::{
    AppConfig, CameraFilter, CameraRingLight, CameraShape, CursorHighlightShape, KeyCastPosition,
    KeyCastStyle, ToolbarConfig, ToolbarTheme, format_keycast_token,
};
use capink_core::hardware::{PerformanceProfile, TARGET_FPS_AUTO, TARGET_FPS_UNCAPPED};
use capink_core::hotkeys::{
    Action, HotkeyBinding, HotkeyError, HotkeyProfile, KeyCode, KeyboardLayout, Modifiers,
};
use capink_core::i18n::{
    LanguageSetting, Locale, UiKey, action_label, board_color_preset_labels,
    camera_bubble_size_dip, camera_bubble_size_option_labels, camera_bubble_size_preset_index,
    keycast_style_label, tr,
};
use capink_core::model::GridStyle;
use capink_core::{
    AccountLicenseBadge, BOARD_COLOR_PRESETS, ColorRgba, HALO_COLOR_PRESETS, MonitorRect,
    StrokeStyleKind,
};
use capink_license::EMBEDDED_LICENSE_PUBKEY_HEX;
use capink_render::keycast_palette;
use parking_lot::Mutex;
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreatePen, CreateSolidBrush,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW,
    EndPaint, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, FillRect, FrameRect, GetMonitorInfoW, HBRUSH,
    HDC, HFONT, HGDIOBJ, InvalidateRect, LineTo, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromWindow, MoveToEx, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, RoundRect,
    SelectObject, SetBkColor, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{BST_CHECKED, BST_UNCHECKED, DRAWITEMSTRUCT, SetScrollInfo};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, VK_CONTROL, VK_ESCAPE, VK_F1, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7,
    VK_F8, VK_F9, VK_F10, VK_F11, VK_F12, VK_LWIN, VK_MENU, VK_NEXT, VK_OEM_4, VK_OEM_6, VK_PRIOR,
    VK_RMENU, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BN_CLICKED, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_GROUPBOX,
    BS_PUSHBUTTON, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBN_SELCHANGE, CBS_DROPDOWNLIST,
    CREATESTRUCTW, CreateWindowExW, DLGC_WANTALLKEYS, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
    GetClientRect, GetWindowLongPtrW, GetWindowTextW, HMENU, HWND_TOPMOST, IDC_ARROW, IsWindow,
    LB_ADDSTRING, LB_GETCURSEL, LB_RESETCONTENT, LB_SETCURSEL, LB_SETTABSTOPS, LBN_SELCHANGE,
    LBS_NOINTEGRALHEIGHT, LBS_NOTIFY, LBS_USETABSTOPS, LoadCursorW, LoadIconW, PostMessageW,
    RegisterClassW, SB_BOTTOM, SB_LINEDOWN, SB_LINEUP, SB_PAGEDOWN, SB_PAGEUP, SB_THUMBPOSITION,
    SB_THUMBTRACK, SB_TOP, SB_VERT, SCROLLBAR_COMMAND, SCROLLINFO, SIF_PAGE, SIF_POS, SIF_RANGE,
    SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    WHEEL_DELTA, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_COMMAND, WM_CREATE, WM_CTLCOLORBTN,
    WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_DRAWITEM,
    WM_ERASEBKGND, WM_GETDLGCODE, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_MOUSEWHEEL,
    WM_NCDESTROY, WM_PAINT, WM_SETFOCUS, WM_SETFONT, WM_SIZE, WM_SYSKEYDOWN, WM_VSCROLL, WNDCLASSW,
    WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_EX_TOPMOST, WS_OVERLAPPED, WS_SYSMENU,
    WS_TABSTOP, WS_THICKFRAME, WS_VISIBLE, WS_VSCROLL,
};
use windows::core::{PCWSTR, w};

/// Custom window messages posted from the Settings & Shortcuts window back to `overlay_hwnd`.
pub(crate) const WM_APP_SETTINGS_APPLIED: u32 = WM_APP + 20;
pub(crate) const WM_APP_SETTINGS_CLOSED: u32 = WM_APP + 21;

/// Internal message posted from `"CapInkHotkeyCapture"` child control when a valid or cancel key arrives.
const WM_APP_HOTKEY_CAPTURED: u32 = WM_APP + 22;
const WM_APP_CAPTURE_DISARMED: u32 = WM_APP + 23;

const ID_DIALOG_OK: u16 = 1;
const ID_DIALOG_CANCEL: u16 = 2;

const SETTINGS_CLIENT_W_DIP: i32 = 960;
const SETTINGS_CLIENT_H_DIP: i32 = 696;

static LIVE_SETTINGS_HWND: AtomicIsize = AtomicIsize::new(0);

/// Returns the active Settings window HWND (`HWND::default()` when closed) for `IsDialogMessageW`.
pub(crate) fn current_settings_hwnd() -> HWND {
    HWND(LIVE_SETTINGS_HWND.load(Ordering::Acquire) as *mut c_void)
}

#[inline]
fn scale_dpi(dip: i32, dpi: u32) -> i32 {
    ((i64::from(dip) * i64::from(dpi.max(96)) + 48) / 96) as i32
}

/// Computes Settings window outer bounds `(x, y, w, h)` clamped strictly within
/// the active monitor work area `(wx, wy, ww, wh)` and centered when smaller.
fn compute_settings_window_bounds(
    desired_w: i32,
    desired_h: i32,
    work_rect: (i32, i32, u32, u32),
) -> (i32, i32, i32, i32) {
    let (wx, wy, ww, wh) = work_rect;
    let max_w = (ww as i32).max(1);
    let max_h = (wh as i32).max(1);
    let w = desired_w.clamp(1, max_w);
    let h = desired_h.clamp(1, max_h);
    let x = wx + ((max_w - w) / 2).max(0);
    let y = wy + ((max_h - h) / 2).max(0);
    (x, y, w, h)
}

/// Returns `(needs_vscroll, max_scroll, clamped_pos)` for vertical scrolling.
fn compute_vertical_scroll_state(
    content_h: i32,
    viewport_h: i32,
    current_pos: i32,
) -> (bool, i32, i32) {
    let max_scroll = (content_h - viewport_h.max(0)).max(0);
    let needs_vscroll = max_scroll > 0;
    let clamped_pos = current_pos.clamp(0, max_scroll);
    (needs_vscroll, max_scroll, clamped_pos)
}

fn monitor_work_rect_for_hwnd(hwnd: HWND) -> Option<(i32, i32, u32, u32)> {
    // SAFETY: Querying monitor work rect for the live Settings HWND.
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut info).as_bool() {
            return None;
        }
        let r = info.rcWork;
        let w = (r.right - r.left).max(1) as u32;
        let h = (r.bottom - r.top).max(1) as u32;
        Some((r.left, r.top, w, h))
    }
}

fn sync_settings_scroll_and_layout(hwnd: HWND, st: &mut SettingsState) {
    let mut client = RECT::default();
    // SAFETY: Reading live client rect for the Settings window HWND.
    unsafe {
        let _ = GetClientRect(hwnd, &mut client);
    }
    let viewport_h = (client.bottom - client.top).max(1);
    let content_h = scale_dpi(SETTINGS_CLIENT_H_DIP, st.dpi);
    let (_needs_vscroll, max_scroll, clamped_pos) =
        compute_vertical_scroll_state(content_h, viewport_h, st.scroll_y);
    st.scroll_y = clamped_pos;

    let si = SCROLLINFO {
        cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
        fMask: SIF_RANGE | SIF_PAGE | SIF_POS,
        nMin: 0,
        nMax: content_h.max(1) - 1,
        nPage: viewport_h.min(content_h.max(1)) as u32,
        nPos: st.scroll_y,
        nTrackPos: st.scroll_y,
    };
    // SAFETY: Updating vertical scrollbar state and repositioning child controls on UI thread.
    unsafe {
        let _ = SetScrollInfo(hwnd, SB_VERT, &si, true);
        for &(child, dip_rect, _) in &st.child_layouts {
            if !IsWindow(Some(child)).as_bool() {
                continue;
            }
            let _ = SetWindowPos(
                child,
                None,
                scale_dpi(dip_rect[0], st.dpi),
                scale_dpi(dip_rect[1], st.dpi) - st.scroll_y,
                scale_dpi(dip_rect[2], st.dpi),
                scale_dpi(dip_rect[3], st.dpi),
                windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
    let _ = max_scroll;
}

const DWMWA_USE_IMMERSIVE_DARK_MODE: DWMWINDOWATTRIBUTE = DWMWINDOWATTRIBUTE(20);

const ID_CHK_SHAPE_FILL: u16 = 101;
const ID_CMB_STROKE_STYLE: u16 = 102;
const ID_CMB_THEME: u16 = 103;
const ID_CMB_LANG: u16 = 104;
const ID_CMB_FPS: u16 = 105;
const ID_CMB_PROFILE: u16 = 106;
const ID_CHK_HIDE_CAPTURE: u16 = 107;
const ID_CHK_AUTO_HIDE: u16 = 108;
const ID_CHK_CURSOR_RING: u16 = 109;
const ID_CHK_RIPPLES: u16 = 110;
const ID_CHK_HUD: u16 = 111;
const ID_CHK_AUTOSTART: u16 = 112;
const ID_BTN_RESET_TOOLBAR: u16 = 113;
const ID_CMB_TEXT_FONT: u16 = 114;
const ID_CMB_TEXT_SIZE: u16 = 115;
const ID_CHK_TEXT_BACKDROP: u16 = 116;
const ID_CHK_TEXT_BOLD: u16 = 117;
const ID_CHK_TEXT_ITALIC: u16 = 118;
const ID_CHK_CURSOR_HALO: u16 = 119;
const ID_CHK_KEYCAST: u16 = 120;
const ID_CHK_CAMERA_MIRROR: u16 = 121;
const ID_CMB_KEYCAST_STYLE: u16 = 122;
const ID_CMB_KEYCAST_POS: u16 = 123;
const ID_CMB_KEYCAST_SIZE: u16 = 124;
const ID_CMB_KEYCAST_DURATION: u16 = 125;
const ID_CHK_KEYCAST_MOUSE: u16 = 126;
const ID_CHK_KEYCAST_LABELS: u16 = 127;
const ID_CHK_KEYCAST_SYMBOLS: u16 = 128;
const ID_KEYCAST_PREVIEW: u16 = 129;

const ID_CHK_FADING_INK: u16 = 130;
const ID_CMB_FADING_DUR: u16 = 131;
const ID_CHK_RAINBOW_INK: u16 = 132;
const ID_CHK_AUTO_SAVE: u16 = 133;
const ID_CHK_SPOTLIGHT_FOLLOW: u16 = 134;
const ID_CMB_SPOTLIGHT_DIM: u16 = 135;
const ID_CMB_GRID_STYLE: u16 = 136;
const ID_CMB_BOARD_COLOR: u16 = 137;
const ID_CMB_HALO_SHAPE: u16 = 138;
const ID_CHK_HALO_DASHED: u16 = 139;
const ID_CMB_HALO_COLOR: u16 = 140;

const ID_CMB_CAM_SHAPE: u16 = 141;
const ID_CMB_CAM_FILTER: u16 = 142;
const ID_CMB_CAM_RING: u16 = 143;
const ID_CMB_CAM_ZOOM: u16 = 144;
const ID_CMB_CAM_OPACITY: u16 = 145;
const ID_CMB_CAM_SIZE: u16 = 146;
const ID_CHK_CAM_BORDER: u16 = 147;
const ID_CHK_CAM_SHADOW: u16 = 148;
const ID_CHK_CAM_LABEL: u16 = 149;
const ID_CHK_CAM_EXCLUDE: u16 = 150;
const ID_EDT_CAM_LABEL: u16 = 151;

const ID_CMB_KC_OPACITY: u16 = 152;
const ID_CMB_KC_MAX: u16 = 153;

const SETTINGS_FADING_MS: [u64; 5] = [1_500, 2_200, 3_000, 5_000, 8_000];
const SETTINGS_SPOTLIGHT_DIM: [f32; 5] = [0.35, 0.55, 0.65, 0.72, 0.85];
const SETTINGS_CAM_ZOOMS: [f32; 6] = [1.0, 1.25, 1.5, 2.0, 2.5, 3.0];
const SETTINGS_CAM_OPACITIES: [f32; 4] = [1.0, 0.85, 0.70, 0.50];
const SETTINGS_KC_OPACITIES: [u8; 4] = [100, 94, 85, 70];
const SETTINGS_KC_MAX_VISIBLE: [u8; 4] = [2, 3, 4, 5];

mod layout_rect {
    pub const GRP_GEN: [i32; 4] = [14, 10, 294, 634];
    pub const CHK_SHAPE_FILL: [i32; 4] = [26, 34, 270, 22];
    pub const LBL_BORDER: [i32; 4] = [26, 63, 120, 18];
    pub const CMB_STROKE_STYLE: [i32; 4] = [150, 60, 146, 24];
    pub const LBL_THEME: [i32; 4] = [26, 91, 120, 18];
    pub const CMB_THEME: [i32; 4] = [150, 88, 146, 24];
    pub const LBL_LANG: [i32; 4] = [26, 119, 120, 18];
    pub const CMB_LANG: [i32; 4] = [150, 116, 146, 24];
    pub const LBL_FPS: [i32; 4] = [26, 147, 120, 18];
    pub const CMB_FPS: [i32; 4] = [150, 144, 146, 24];
    pub const LBL_PROF: [i32; 4] = [26, 175, 120, 18];
    pub const CMB_PROFILE: [i32; 4] = [150, 172, 146, 24];
    pub const LBL_TEXT_FONT: [i32; 4] = [26, 203, 120, 18];
    pub const CMB_TEXT_FONT: [i32; 4] = [150, 200, 146, 24];
    pub const LBL_TEXT_SIZE: [i32; 4] = [26, 231, 120, 18];
    pub const CMB_TEXT_SIZE: [i32; 4] = [150, 228, 146, 24];
    pub const CHK_TEXT_BACKDROP: [i32; 4] = [26, 256, 270, 22];
    pub const CHK_TEXT_BOLD: [i32; 4] = [26, 282, 130, 22];
    pub const CHK_TEXT_ITALIC: [i32; 4] = [162, 282, 134, 22];
    pub const CHK_FADING_INK: [i32; 4] = [26, 308, 176, 22];
    pub const CMB_FADING_DUR: [i32; 4] = [206, 307, 90, 24];
    pub const CHK_RAINBOW_INK: [i32; 4] = [26, 335, 130, 22];
    pub const CHK_AUTO_SAVE: [i32; 4] = [162, 335, 134, 22];
    pub const CHK_SPOTLIGHT_FOLLOW: [i32; 4] = [26, 361, 176, 22];
    pub const CMB_SPOTLIGHT_DIM: [i32; 4] = [206, 360, 90, 24];
    pub const LBL_GRID: [i32; 4] = [26, 391, 64, 18];
    pub const CMB_GRID_STYLE: [i32; 4] = [92, 388, 98, 24];
    pub const CMB_BOARD_COLOR: [i32; 4] = [194, 388, 102, 24];
    pub const CHK_HIDE_CAPTURE: [i32; 4] = [26, 416, 270, 22];
    pub const CHK_AUTO_HIDE: [i32; 4] = [26, 442, 270, 22];
    pub const CHK_CURSOR_RING: [i32; 4] = [26, 468, 130, 22];
    pub const CHK_RIPPLES: [i32; 4] = [162, 468, 134, 22];
    pub const CHK_HUD: [i32; 4] = [26, 494, 270, 22];
    pub const CHK_CURSOR_HALO: [i32; 4] = [26, 520, 176, 22];
    pub const CMB_HALO_SHAPE: [i32; 4] = [206, 519, 90, 24];
    pub const CHK_HALO_DASHED: [i32; 4] = [26, 547, 130, 22];
    pub const CMB_HALO_COLOR: [i32; 4] = [162, 546, 134, 24];
    pub const CHK_AUTOSTART: [i32; 4] = [26, 574, 270, 22];
    pub const BTN_RESET_TOOLBAR: [i32; 4] = [26, 604, 270, 30];

    pub const GRP_CAMERA: [i32; 4] = [320, 10, 302, 290];
    pub const LBL_CAM_SHAPE: [i32; 4] = [332, 37, 94, 18];
    pub const CMB_CAM_SHAPE: [i32; 4] = [430, 34, 180, 24];
    pub const LBL_CAM_FILTER: [i32; 4] = [332, 67, 94, 18];
    pub const CMB_CAM_FILTER: [i32; 4] = [430, 64, 180, 24];
    pub const LBL_CAM_RING: [i32; 4] = [332, 97, 94, 18];
    pub const CMB_CAM_RING: [i32; 4] = [430, 94, 180, 24];
    pub const LBL_CAM_ZOOM: [i32; 4] = [332, 127, 64, 18];
    pub const CMB_CAM_ZOOM: [i32; 4] = [398, 124, 68, 24];
    pub const LBL_CAM_OP: [i32; 4] = [472, 127, 66, 18];
    pub const CMB_CAM_OPACITY: [i32; 4] = [542, 124, 68, 24];
    pub const LBL_CAM_SIZE: [i32; 4] = [332, 157, 94, 18];
    pub const CMB_CAM_SIZE: [i32; 4] = [430, 154, 180, 24];
    pub const CHK_CAM_MIRROR: [i32; 4] = [332, 184, 134, 22];
    pub const CHK_CAM_BORDER: [i32; 4] = [472, 184, 138, 22];
    pub const CHK_CAM_SHADOW: [i32; 4] = [332, 210, 134, 22];
    pub const CHK_CAM_LABEL: [i32; 4] = [472, 210, 138, 22];
    pub const CHK_CAM_EXCLUDE: [i32; 4] = [332, 236, 278, 22];
    pub const LBL_CAM_TAG: [i32; 4] = [332, 267, 94, 18];
    pub const EDT_CAM_TAG: [i32; 4] = [430, 264, 180, 24];

    pub const GRP_KEYCAST: [i32; 4] = [320, 308, 302, 336];
    pub const CHK_KC: [i32; 4] = [332, 332, 138, 22];
    pub const CHK_KC_MOUSE: [i32; 4] = [474, 332, 136, 22];
    pub const CHK_KC_LABELS: [i32; 4] = [332, 358, 138, 22];
    pub const CHK_KC_SYMBOLS: [i32; 4] = [474, 358, 136, 22];
    pub const LBL_KC_STYLE: [i32; 4] = [332, 389, 86, 18];
    pub const CMB_KC_STYLE: [i32; 4] = [422, 386, 188, 24];
    pub const LBL_KC_POS: [i32; 4] = [332, 419, 86, 18];
    pub const CMB_KC_POS: [i32; 4] = [422, 416, 188, 24];
    pub const LBL_KC_SIZE: [i32; 4] = [332, 449, 60, 18];
    pub const CMB_KC_SIZE: [i32; 4] = [394, 446, 72, 24];
    pub const LBL_KC_OP: [i32; 4] = [472, 449, 66, 18];
    pub const CMB_KC_OPACITY: [i32; 4] = [542, 446, 68, 24];
    pub const LBL_KC_DUR: [i32; 4] = [332, 479, 60, 18];
    pub const CMB_KC_DUR: [i32; 4] = [394, 476, 72, 24];
    pub const LBL_KC_ROWS: [i32; 4] = [472, 479, 66, 18];
    pub const CMB_KC_MAX: [i32; 4] = [542, 476, 68, 24];
    pub const KC_PREVIEW: [i32; 4] = [332, 508, 278, 52];
    pub const LBL_KC_SCOPE: [i32; 4] = [332, 566, 278, 68];

    pub const GRP_SC: [i32; 4] = [634, 10, 312, 634];
    pub const LBL_LAYOUT: [i32; 4] = [646, 37, 94, 18];
    pub const CMB_LAYOUT: [i32; 4] = [744, 34, 190, 24];
    pub const CHK_GLOBAL_HOTKEYS: [i32; 4] = [646, 64, 288, 22];
    pub const LIST_SHORTCUTS: [i32; 4] = [646, 92, 288, 424];
    pub const CAPTURE_BOX: [i32; 4] = [646, 524, 174, 30];
    pub const BTN_CAPTURE: [i32; 4] = [826, 524, 108, 30];
    pub const BTN_RESET_ACTION: [i32; 4] = [646, 562, 140, 30];
    pub const BTN_RESET_ALL: [i32; 4] = [794, 562, 140, 30];

    /// Two lines of the UI font: the longer error messages wrap, and end in the way out.
    pub const LBL_STATUS: [i32; 4] = [14, 648, 444, 42];
    pub const BTN_ACTIVATE: [i32; 4] = [466, 652, 208, 32];
    pub const BTN_APPLY_SAVE: [i32; 4] = [686, 652, 146, 32];
    pub const BTN_CLOSE: [i32; 4] = [840, 652, 106, 32];
}

#[allow(dead_code)]
pub(crate) fn settings_control_layout_rects() -> Vec<(&'static str, [i32; 4])> {
    use layout_rect as r;
    vec![
        ("chk_shape_fill", r::CHK_SHAPE_FILL),
        ("lbl_border", r::LBL_BORDER),
        ("cmb_stroke_style", r::CMB_STROKE_STYLE),
        ("lbl_theme", r::LBL_THEME),
        ("cmb_theme", r::CMB_THEME),
        ("lbl_lang", r::LBL_LANG),
        ("cmb_lang", r::CMB_LANG),
        ("lbl_fps", r::LBL_FPS),
        ("cmb_fps", r::CMB_FPS),
        ("lbl_prof", r::LBL_PROF),
        ("cmb_profile", r::CMB_PROFILE),
        ("lbl_text_font", r::LBL_TEXT_FONT),
        ("cmb_text_font", r::CMB_TEXT_FONT),
        ("lbl_text_size", r::LBL_TEXT_SIZE),
        ("cmb_text_size", r::CMB_TEXT_SIZE),
        ("chk_text_backdrop", r::CHK_TEXT_BACKDROP),
        ("chk_text_bold", r::CHK_TEXT_BOLD),
        ("chk_text_italic", r::CHK_TEXT_ITALIC),
        ("chk_fading_ink", r::CHK_FADING_INK),
        ("cmb_fading_dur", r::CMB_FADING_DUR),
        ("chk_rainbow_ink", r::CHK_RAINBOW_INK),
        ("chk_auto_save", r::CHK_AUTO_SAVE),
        ("chk_spotlight_follow", r::CHK_SPOTLIGHT_FOLLOW),
        ("cmb_spotlight_dim", r::CMB_SPOTLIGHT_DIM),
        ("lbl_grid", r::LBL_GRID),
        ("cmb_grid_style", r::CMB_GRID_STYLE),
        ("cmb_board_color", r::CMB_BOARD_COLOR),
        ("chk_hide_capture", r::CHK_HIDE_CAPTURE),
        ("chk_auto_hide", r::CHK_AUTO_HIDE),
        ("chk_cursor_ring", r::CHK_CURSOR_RING),
        ("chk_ripples", r::CHK_RIPPLES),
        ("chk_hud", r::CHK_HUD),
        ("chk_cursor_halo", r::CHK_CURSOR_HALO),
        ("cmb_halo_shape", r::CMB_HALO_SHAPE),
        ("chk_halo_dashed", r::CHK_HALO_DASHED),
        ("cmb_halo_color", r::CMB_HALO_COLOR),
        ("chk_autostart", r::CHK_AUTOSTART),
        ("btn_reset_toolbar", r::BTN_RESET_TOOLBAR),
        ("lbl_cam_shape", r::LBL_CAM_SHAPE),
        ("cmb_cam_shape", r::CMB_CAM_SHAPE),
        ("lbl_cam_filter", r::LBL_CAM_FILTER),
        ("cmb_cam_filter", r::CMB_CAM_FILTER),
        ("lbl_cam_ring", r::LBL_CAM_RING),
        ("cmb_cam_ring", r::CMB_CAM_RING),
        ("lbl_cam_zoom", r::LBL_CAM_ZOOM),
        ("cmb_cam_zoom", r::CMB_CAM_ZOOM),
        ("lbl_cam_op", r::LBL_CAM_OP),
        ("cmb_cam_opacity", r::CMB_CAM_OPACITY),
        ("lbl_cam_size", r::LBL_CAM_SIZE),
        ("cmb_cam_size", r::CMB_CAM_SIZE),
        ("chk_camera_mirror", r::CHK_CAM_MIRROR),
        ("chk_camera_border", r::CHK_CAM_BORDER),
        ("chk_camera_shadow", r::CHK_CAM_SHADOW),
        ("chk_camera_label", r::CHK_CAM_LABEL),
        ("chk_camera_exclude", r::CHK_CAM_EXCLUDE),
        ("lbl_cam_tag", r::LBL_CAM_TAG),
        ("edt_camera_label", r::EDT_CAM_TAG),
        ("chk_keycast", r::CHK_KC),
        ("chk_keycast_mouse", r::CHK_KC_MOUSE),
        ("chk_keycast_labels", r::CHK_KC_LABELS),
        ("chk_keycast_symbols", r::CHK_KC_SYMBOLS),
        ("lbl_kc_style", r::LBL_KC_STYLE),
        ("cmb_keycast_style", r::CMB_KC_STYLE),
        ("lbl_kc_pos", r::LBL_KC_POS),
        ("cmb_keycast_pos", r::CMB_KC_POS),
        ("lbl_kc_size", r::LBL_KC_SIZE),
        ("cmb_keycast_size", r::CMB_KC_SIZE),
        ("lbl_kc_op", r::LBL_KC_OP),
        ("cmb_keycast_opacity", r::CMB_KC_OPACITY),
        ("lbl_kc_dur", r::LBL_KC_DUR),
        ("cmb_keycast_duration", r::CMB_KC_DUR),
        ("lbl_kc_rows", r::LBL_KC_ROWS),
        ("cmb_keycast_max", r::CMB_KC_MAX),
        ("keycast_preview", r::KC_PREVIEW),
        ("lbl_kc_scope", r::LBL_KC_SCOPE),
        ("lbl_layout", r::LBL_LAYOUT),
        ("cmb_layout", r::CMB_LAYOUT),
        ("chk_global_hotkeys", r::CHK_GLOBAL_HOTKEYS),
        ("list_shortcuts", r::LIST_SHORTCUTS),
        ("capture_box", r::CAPTURE_BOX),
        ("btn_capture", r::BTN_CAPTURE),
        ("btn_reset_action", r::BTN_RESET_ACTION),
        ("btn_reset_all", r::BTN_RESET_ALL),
        ("lbl_status", r::LBL_STATUS),
        ("btn_activate", r::BTN_ACTIVATE),
        ("btn_apply_save", r::BTN_APPLY_SAVE),
        ("btn_close", r::BTN_CLOSE),
    ]
}

const ID_CMB_LAYOUT: u16 = 201;
const ID_CHK_GLOBAL_HOTKEYS: u16 = 202;
const ID_LIST_SHORTCUTS: u16 = 203;
const ID_CAPTURE_BOX: u16 = 204;
const ID_BTN_CAPTURE: u16 = 205;
const ID_BTN_RESET_ACTION: u16 = 206;
const ID_BTN_RESET_ALL_SHORTCUTS: u16 = 207;

const ID_BTN_APPLY_SAVE: u16 = 301;
const ID_BTN_CLOSE: u16 = 302;
const ID_BTN_ACTIVATE: u16 = 303;

#[derive(Debug, Clone)]
pub(crate) struct PendingSettingsUpdate {
    pub app_config: AppConfig,
    pub shape_filled: bool,
    pub stroke_style: StrokeStyleKind,
    pub reset_toolbar: bool,
}

#[derive(Clone)]
pub(crate) struct SettingsWindowHandle {
    pub hwnd: HWND,
}

impl SettingsWindowHandle {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open_or_focus(
        overlay_hwnd: HWND,
        monitor: MonitorRect,
        current_cfg: AppConfig,
        shape_filled: bool,
        stroke_style: StrokeStyleKind,
        locale: Locale,
        config_path: Option<PathBuf>,
        pending_apply: Arc<Mutex<Option<PendingSettingsUpdate>>>,
    ) -> Result<Self, PlatformError> {
        create_settings_window(
            overlay_hwnd,
            monitor,
            current_cfg,
            shape_filled,
            stroke_style,
            locale,
            config_path,
            pending_apply,
            true,
        )
    }

    pub(crate) fn focus_existing(&self) {
        // SAFETY: Focusing and showing the existing live topmost Settings window HWND.
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
                let _ = ShowWindow(self.hwnd, SW_SHOW);
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE,
                );
                let _ = SetForegroundWindow(self.hwnd);
            }
        }
    }
}

struct SettingsColors {
    bg: COLORREF,
    input_bg: COLORREF,
    text: COLORREF,
    accent: COLORREF,
    error_fg: COLORREF,
    theme: ResolvedTheme,
    bg_brush: HBRUSH,
    input_brush: HBRUSH,
    divider_brush: HBRUSH,
}

/// Returns `(bg, input_bg, text, accent, divider, error_fg)` for a resolved Settings theme.
/// All values come exclusively from `ToolbarPalette::for_theme` so Settings stays aligned with
/// the shared theme palette and keeps >= 4.5:1 error text contrast against `bg`.
const fn settings_theme_colors(
    resolved: ResolvedTheme,
) -> (COLORREF, COLORREF, COLORREF, COLORREF, COLORREF, COLORREF) {
    let p = capink_core::ToolbarPalette::for_theme(resolved);
    (
        to_colorref(p.settings_bg),
        to_colorref(p.settings_input_bg),
        to_colorref(p.settings_text),
        to_colorref(p.settings_accent),
        to_colorref(p.settings_divider),
        to_colorref(p.settings_error_fg),
    )
}

/// Returns `(bg, border, fg)` for the `CapInkHotkeyCapture` control.
/// All values come exclusively from `ToolbarPalette::for_theme`.
const fn capture_box_colors(armed: bool, theme: ResolvedTheme) -> (COLORREF, COLORREF, COLORREF) {
    let p = capink_core::ToolbarPalette::for_theme(theme);
    if armed {
        (
            to_colorref(p.capture_armed_bg),
            to_colorref(p.capture_armed_border),
            to_colorref(p.capture_armed_fg),
        )
    } else {
        (
            to_colorref(p.capture_unarmed_bg),
            to_colorref(p.capture_unarmed_border),
            to_colorref(p.capture_unarmed_fg),
        )
    }
}

impl SettingsColors {
    fn for_theme(resolved: ResolvedTheme) -> Self {
        let (bg, input_bg, text, accent, divider, error_fg) = settings_theme_colors(resolved);
        // SAFETY: Creating solid GDI brushes owned by `SettingsState` and freed on `Drop`.
        let (bg_brush, input_brush, divider_brush) = unsafe {
            (
                CreateSolidBrush(bg),
                CreateSolidBrush(input_bg),
                CreateSolidBrush(divider),
            )
        };
        Self {
            bg,
            input_bg,
            text,
            accent,
            error_fg,
            theme: resolved,
            bg_brush,
            input_brush,
            divider_brush,
        }
    }
}

impl Drop for SettingsColors {
    fn drop(&mut self) {
        // SAFETY: Releasing GDI brushes created in `SettingsColors::for_theme`.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.bg_brush.0));
            let _ = DeleteObject(HGDIOBJ(self.input_brush.0));
            let _ = DeleteObject(HGDIOBJ(self.divider_brush.0));
        }
    }
}

struct SettingsControls {
    chk_shape_fill: HWND,
    cmb_stroke_style: HWND,
    cmb_theme: HWND,
    cmb_lang: HWND,
    cmb_fps: HWND,
    cmb_profile: HWND,
    cmb_text_font: HWND,
    cmb_text_size: HWND,
    chk_text_backdrop: HWND,
    chk_text_bold: HWND,
    chk_text_italic: HWND,
    chk_fading_ink: HWND,
    cmb_fading_dur: HWND,
    chk_rainbow_ink: HWND,
    chk_auto_save: HWND,
    chk_spotlight_follow: HWND,
    cmb_spotlight_dim: HWND,
    cmb_grid_style: HWND,
    cmb_board_color: HWND,
    chk_hide_capture: HWND,
    chk_auto_hide: HWND,
    chk_cursor_ring: HWND,
    chk_ripples: HWND,
    chk_hud: HWND,
    chk_cursor_halo: HWND,
    cmb_halo_shape: HWND,
    chk_halo_dashed: HWND,
    cmb_halo_color: HWND,
    chk_keycast: HWND,
    cmb_keycast_style: HWND,
    cmb_keycast_pos: HWND,
    cmb_keycast_size: HWND,
    cmb_keycast_opacity: HWND,
    cmb_keycast_duration: HWND,
    cmb_keycast_max: HWND,
    chk_keycast_mouse: HWND,
    chk_keycast_labels: HWND,
    chk_keycast_symbols: HWND,
    keycast_preview: HWND,
    cmb_cam_shape: HWND,
    cmb_cam_filter: HWND,
    cmb_cam_ring: HWND,
    cmb_cam_zoom: HWND,
    cmb_cam_opacity: HWND,
    cmb_cam_size: HWND,
    chk_camera_mirror: HWND,
    chk_camera_border: HWND,
    chk_camera_shadow: HWND,
    chk_camera_label: HWND,
    chk_camera_exclude: HWND,
    edt_camera_label: HWND,
    chk_autostart: HWND,
    cmb_layout: HWND,
    chk_global_hotkeys: HWND,
    list_shortcuts: HWND,
    capture_box: HWND,
    lbl_status: HWND,
}

struct SettingsState {
    overlay_hwnd: HWND,
    config_path: Option<PathBuf>,
    pending_apply: Arc<Mutex<Option<PendingSettingsUpdate>>>,
    draft_cfg: AppConfig,
    draft_shape_filled: bool,
    draft_stroke_style: StrokeStyleKind,
    reset_toolbar_pending: bool,
    locale: Locale,
    text_font_families: Vec<String>,
    text_size_options: Vec<f32>,
    selected_action_idx: usize,
    capture_armed: bool,
    status_text: String,
    status_is_error: bool,
    font_regular: Option<HFONT>,
    font_bold: Option<HFONT>,
    dpi: u32,
    scroll_y: i32,
    colors: SettingsColors,
    controls: Option<SettingsControls>,
    child_layouts: Vec<(HWND, [i32; 4], bool)>,
}

impl Drop for SettingsState {
    fn drop(&mut self) {
        // SAFETY: Deleting owned GDI fonts on Settings window destruction.
        unsafe {
            if let Some(f) = self.font_regular.take() {
                let _ = DeleteObject(HGDIOBJ(f.0));
            }
            if let Some(f) = self.font_bold.take() {
                let _ = DeleteObject(HGDIOBJ(f.0));
            }
        }
    }
}

#[derive(Default)]
struct CaptureBoxState {
    armed: bool,
    text: String,
    theme: ResolvedTheme,
    font: Option<HFONT>,
}

#[inline]
const fn to_colorref(c: ColorRgba) -> COLORREF {
    COLORREF((c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16))
}

/// Converts a Win32 virtual key (`VK_*`) into a platform-neutral CapInk `KeyCode`.
pub(crate) fn vk_to_keycode(vk: u32) -> Option<KeyCode> {
    match vk {
        x if x == u32::from(b'A') => Some(KeyCode::A),
        x if x == u32::from(b'B') => Some(KeyCode::B),
        x if x == u32::from(b'C') => Some(KeyCode::C),
        x if x == u32::from(b'D') => Some(KeyCode::D),
        x if x == u32::from(b'E') => Some(KeyCode::E),
        x if x == u32::from(b'F') => Some(KeyCode::F),
        x if x == u32::from(b'G') => Some(KeyCode::G),
        x if x == u32::from(b'H') => Some(KeyCode::H),
        x if x == u32::from(b'I') => Some(KeyCode::I),
        x if x == u32::from(b'J') => Some(KeyCode::J),
        x if x == u32::from(b'K') => Some(KeyCode::K),
        x if x == u32::from(b'L') => Some(KeyCode::L),
        x if x == u32::from(b'M') => Some(KeyCode::M),
        x if x == u32::from(b'N') => Some(KeyCode::N),
        x if x == u32::from(b'O') => Some(KeyCode::O),
        x if x == u32::from(b'P') => Some(KeyCode::P),
        x if x == u32::from(b'Q') => Some(KeyCode::Q),
        x if x == u32::from(b'R') => Some(KeyCode::R),
        x if x == u32::from(b'S') => Some(KeyCode::S),
        x if x == u32::from(b'T') => Some(KeyCode::T),
        x if x == u32::from(b'U') => Some(KeyCode::U),
        x if x == u32::from(b'V') => Some(KeyCode::V),
        x if x == u32::from(b'W') => Some(KeyCode::W),
        x if x == u32::from(b'X') => Some(KeyCode::X),
        x if x == u32::from(b'Y') => Some(KeyCode::Y),
        x if x == u32::from(b'Z') => Some(KeyCode::Z),
        x if x == u32::from(b'0') => Some(KeyCode::Digit0),
        x if x == u32::from(b'1') => Some(KeyCode::Digit1),
        x if x == u32::from(b'2') => Some(KeyCode::Digit2),
        x if x == u32::from(b'3') => Some(KeyCode::Digit3),
        x if x == u32::from(b'4') => Some(KeyCode::Digit4),
        x if x == u32::from(b'5') => Some(KeyCode::Digit5),
        x if x == u32::from(b'6') => Some(KeyCode::Digit6),
        x if x == u32::from(b'7') => Some(KeyCode::Digit7),
        x if x == u32::from(b'8') => Some(KeyCode::Digit8),
        x if x == u32::from(b'9') => Some(KeyCode::Digit9),
        x if x == u32::from(VK_OEM_4.0) => Some(KeyCode::BracketLeft),
        x if x == u32::from(VK_OEM_6.0) => Some(KeyCode::BracketRight),
        x if x == u32::from(VK_PRIOR.0) => Some(KeyCode::PageUp),
        x if x == u32::from(VK_NEXT.0) => Some(KeyCode::PageDown),
        x if x == u32::from(VK_F1.0) => Some(KeyCode::F1),
        x if x == u32::from(VK_F2.0) => Some(KeyCode::F2),
        x if x == u32::from(VK_F3.0) => Some(KeyCode::F3),
        x if x == u32::from(VK_F4.0) => Some(KeyCode::F4),
        x if x == u32::from(VK_F5.0) => Some(KeyCode::F5),
        x if x == u32::from(VK_F6.0) => Some(KeyCode::F6),
        x if x == u32::from(VK_F7.0) => Some(KeyCode::F7),
        x if x == u32::from(VK_F8.0) => Some(KeyCode::F8),
        x if x == u32::from(VK_F9.0) => Some(KeyCode::F9),
        x if x == u32::from(VK_F10.0) => Some(KeyCode::F10),
        x if x == u32::from(VK_F11.0) => Some(KeyCode::F11),
        x if x == u32::from(VK_F12.0) => Some(KeyCode::F12),
        x if x == u32::from(VK_SPACE.0) => Some(KeyCode::Space),
        x if x == u32::from(VK_ESCAPE.0) => Some(KeyCode::Escape),
        _ => None,
    }
}

fn is_modifier_vk(vk: u32) -> bool {
    matches!(
        vk,
        0x10 | 0x11 | 0x12 | 0xA0 | 0xA1 | 0xA2 | 0xA3 | 0xA4 | 0xA5 | 0x5B | 0x5C
    )
}

fn ui_font(px_height: i32, bold: bool) -> Option<HFONT> {
    // SAFETY: Creating standard Segoe UI font handle; caller frees it on teardown.
    let f = unsafe {
        CreateFontW(
            -px_height,
            0,
            0,
            0,
            if bold { FW_SEMIBOLD.0 } else { FW_NORMAL.0 } as i32,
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
    if f.is_invalid() { None } else { Some(f) }
}

fn try_assign_shortcut(
    state: &mut SettingsState,
    action: Action,
    binding: HotkeyBinding,
) -> Result<(), String> {
    let has_modifier = binding.modifiers.ctrl
        || binding.modifiers.alt
        || binding.modifiers.meta
        || binding.modifiers.right_alt_gr;
    if !has_modifier {
        return Err(tr(state.locale, UiKey::SettingsErrInvalidKey).to_owned());
    }

    let mut test_cfg = state.draft_cfg.hotkeys.clone();
    test_cfg.overrides.insert(action, binding);
    match test_cfg.resolve_profile() {
        Ok(_) => {
            let defaults = HotkeyProfile::default_for(state.draft_cfg.hotkeys.layout);
            if defaults.bindings.get(&action) == Some(&binding) {
                state.draft_cfg.hotkeys.overrides.remove(&action);
            } else {
                state.draft_cfg.hotkeys.overrides.insert(action, binding);
            }
            Ok(())
        }
        Err(HotkeyError::MissingModifier { .. }) => {
            Err(tr(state.locale, UiKey::SettingsErrInvalidKey).to_owned())
        }
        Err(HotkeyError::AltGrCollision { .. }) => {
            Err(tr(state.locale, UiKey::SettingsErrAltGr).to_owned())
        }
        Err(HotkeyError::DuplicateBinding { first, second }) => {
            let other = if first == action { second } else { first };
            Err(format!(
                "{} {}",
                tr(state.locale, UiKey::SettingsErrDuplicate),
                action_label(state.locale, other)
            ))
        }
        Err(HotkeyError::InvalidJson(msg)) => Err(msg),
    }
}

fn current_resolved_profile(state: &SettingsState) -> HotkeyProfile {
    state
        .draft_cfg
        .hotkeys
        .resolve_profile()
        .unwrap_or_else(|_| HotkeyProfile::default_for(state.draft_cfg.hotkeys.layout))
}

fn format_shortcut_row(locale: Locale, profile: &HotkeyProfile, action: Action) -> String {
    let label = action_label(locale, action);
    let key = profile
        .binding_label(action)
        .unwrap_or_else(|| "-".to_owned());
    format!("{label}\t{key}")
}

fn refresh_shortcuts_list_and_capture(state: &mut SettingsState) {
    let profile = current_resolved_profile(state);
    let sel_action = Action::ALL_CONFIGURABLE
        .get(state.selected_action_idx)
        .copied()
        .unwrap_or(Action::ToggleOverlay);
    let selected_binding_text = if state.capture_armed {
        tr(state.locale, UiKey::SettingsCapturePrompt).to_owned()
    } else {
        profile
            .binding_label(sel_action)
            .unwrap_or_else(|| "-".to_owned())
    };
    let theme = state.colors.theme;
    let status_text = state.status_text.clone();

    let Some(ctrl) = state.controls.as_ref() else {
        return;
    };

    // SAFETY: Updating Win32 listbox, capture box, and status label on the UI thread.
    unsafe {
        let _ = SendMessageW(ctrl.list_shortcuts, LB_RESETCONTENT, None, None);
        for &action in Action::ALL_CONFIGURABLE {
            let row = format_shortcut_row(state.locale, &profile, action);
            let w_row = to_wide_z(&row);
            let _ = SendMessageW(
                ctrl.list_shortcuts,
                LB_ADDSTRING,
                None,
                Some(LPARAM(w_row.as_ptr() as isize)),
            );
        }
        let _ = SendMessageW(
            ctrl.list_shortcuts,
            LB_SETCURSEL,
            Some(WPARAM(state.selected_action_idx)),
            None,
        );

        set_capture_box_state(
            ctrl.capture_box,
            state.capture_armed,
            selected_binding_text,
            theme,
        );

        let w_status = to_wide_z(&status_text);
        let _ = SetWindowTextW(ctrl.lbl_status, PCWSTR(w_status.as_ptr()));
        let _ = InvalidateRect(Some(ctrl.lbl_status), None, true);
    }
}

fn set_capture_box_state(hwnd: HWND, armed: bool, text: String, theme: ResolvedTheme) {
    // SAFETY: Reading custom control `GWLP_USERDATA` Box pointer created in `capture_wnd_proc`.
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CaptureBoxState;
        if !ptr.is_null() {
            let st = &mut *ptr;
            st.armed = armed;
            st.text = text;
            st.theme = theme;
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn populate_controls_from_draft(state: &mut SettingsState) {
    let Some(ctrl) = state.controls.as_ref() else {
        return;
    };

    let fill_checked = if state.draft_shape_filled {
        BST_CHECKED.0 as usize
    } else {
        BST_UNCHECKED.0 as usize
    };
    let style_idx = match state.draft_stroke_style {
        StrokeStyleKind::Solid => 0,
        StrokeStyleKind::Dashed => 1,
        StrokeStyleKind::Dotted => 2,
    };
    let theme_idx = match state.draft_cfg.toolbar.theme {
        ToolbarTheme::System => 0,
        ToolbarTheme::Dark => 1,
        ToolbarTheme::Light => 2,
        ToolbarTheme::HighContrast => 3,
    };
    let lang_idx = match LanguageSetting::from_str_lossy(&state.draft_cfg.system.language) {
        LanguageSetting::System => 0,
        LanguageSetting::En => 1,
        LanguageSetting::Es => 2,
    };
    let fps_idx = match state.draft_cfg.performance.target_fps {
        TARGET_FPS_AUTO => 0,
        60 => 1,
        120 => 2,
        144 => 3,
        240 => 4,
        360 => 5,
        TARGET_FPS_UNCAPPED => 6,
        _ => 0,
    };
    let prof_idx = match state.draft_cfg.performance.profile {
        PerformanceProfile::Auto => 0,
        PerformanceProfile::Eco => 1,
        PerformanceProfile::Balanced => 2,
        PerformanceProfile::Performance => 3,
        PerformanceProfile::Ultra => 4,
    };
    let layout_idx = match state.draft_cfg.hotkeys.layout {
        KeyboardLayout::UsAnsi => 0,
        KeyboardLayout::LatamEs => 1,
    };
    let font_idx = state
        .text_font_families
        .iter()
        .position(|f| f.eq_ignore_ascii_case(&state.draft_cfg.tools.text_font_family))
        .unwrap_or(0);
    let size_idx = state
        .text_size_options
        .iter()
        .position(|&s| (s - state.draft_cfg.tools.text_font_size_dip).abs() < 0.25)
        .unwrap_or(0);

    let chk = |b: bool| -> usize {
        if b {
            BST_CHECKED.0 as usize
        } else {
            BST_UNCHECKED.0 as usize
        }
    };

    let kc_style_idx = KeyCastStyle::ALL
        .iter()
        .position(|&s| s == state.draft_cfg.canvas.keycast.style)
        .unwrap_or(0);
    let kc_pos_idx = match state.draft_cfg.canvas.keycast.position {
        KeyCastPosition::BottomCenter => 0,
        KeyCastPosition::BottomLeft => 1,
        KeyCastPosition::BottomRight => 2,
        KeyCastPosition::TopCenter => 3,
        KeyCastPosition::TopLeft => 4,
        KeyCastPosition::TopRight => 5,
    };
    let kc_scale_idx = if state.draft_cfg.canvas.keycast.scale_pct <= 92 {
        0
    } else if state.draft_cfg.canvas.keycast.scale_pct <= 112 {
        1
    } else if state.draft_cfg.canvas.keycast.scale_pct <= 135 {
        2
    } else {
        3
    };
    let kc_dur_idx = if state.draft_cfg.canvas.keycast.duration_ms <= 1_200 {
        0
    } else if state.draft_cfg.canvas.keycast.duration_ms <= 2_000 {
        1
    } else if state.draft_cfg.canvas.keycast.duration_ms <= 3_200 {
        2
    } else {
        3
    };
    let kc_op_idx = SETTINGS_KC_OPACITIES
        .iter()
        .enumerate()
        .min_by_key(|(_, op)| op.abs_diff(state.draft_cfg.canvas.keycast.opacity_pct))
        .map_or(1, |(i, _)| i);
    let kc_max_idx = SETTINGS_KC_MAX_VISIBLE
        .iter()
        .position(|&m| m == state.draft_cfg.canvas.keycast.max_visible)
        .unwrap_or(2);
    let fading_dur_idx = SETTINGS_FADING_MS
        .iter()
        .enumerate()
        .min_by_key(|(_, ms)| ms.abs_diff(state.draft_cfg.canvas.fading_ink.lifetime_ms))
        .map_or(1, |(i, _)| i);
    let spot_dim_idx = SETTINGS_SPOTLIGHT_DIM
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (*a - state.draft_cfg.canvas.spotlight.dim_opacity)
                .abs()
                .total_cmp(&(*b - state.draft_cfg.canvas.spotlight.dim_opacity).abs())
        })
        .map_or(2, |(i, _)| i);
    let grid_idx = match state.draft_cfg.canvas.grid_style {
        GridStyle::Blank => 0,
        GridStyle::Dots => 1,
        GridStyle::Ruled => 2,
        GridStyle::Grid => 3,
    };
    let board_col_idx = BOARD_COLOR_PRESETS
        .iter()
        .position(|c| {
            (c.r, c.g, c.b)
                == (
                    state.draft_cfg.canvas.custom_board_color.r,
                    state.draft_cfg.canvas.custom_board_color.g,
                    state.draft_cfg.canvas.custom_board_color.b,
                )
        })
        .unwrap_or(0);
    let halo_shape_idx = match state.draft_cfg.canvas.cursor_highlight.shape {
        CursorHighlightShape::Circle => 0,
        CursorHighlightShape::Squircle => 1,
    };
    let halo_col_idx = HALO_COLOR_PRESETS
        .iter()
        .position(|c| {
            (c.r, c.g, c.b)
                == (
                    state.draft_cfg.canvas.cursor_highlight.color.r,
                    state.draft_cfg.canvas.cursor_highlight.color.g,
                    state.draft_cfg.canvas.cursor_highlight.color.b,
                )
        })
        .unwrap_or(0);
    let cam_shape_idx = match state.draft_cfg.camera.shape {
        CameraShape::Circle => 0,
        CameraShape::RoundedSquare => 1,
        CameraShape::Squircle => 2,
        CameraShape::Oval => 3,
        CameraShape::Portrait => 4,
        CameraShape::Wide16x9 => 5,
    };
    let cam_filter_idx = match state.draft_cfg.camera.filter {
        CameraFilter::None => 0,
        CameraFilter::Warm => 1,
        CameraFilter::Cool => 2,
        CameraFilter::StudioContrast => 3,
        CameraFilter::BlackAndWhite => 4,
    };
    let cam_ring_idx = match state.draft_cfg.camera.ring_light {
        CameraRingLight::Off => 0,
        CameraRingLight::Daylight => 1,
        CameraRingLight::Warm => 2,
        CameraRingLight::SoftGlow => 3,
    };
    let cam_zoom_idx = SETTINGS_CAM_ZOOMS
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (*a - state.draft_cfg.camera.zoom)
                .abs()
                .total_cmp(&(*b - state.draft_cfg.camera.zoom).abs())
        })
        .map_or(0, |(i, _)| i);
    let cam_op_idx = SETTINGS_CAM_OPACITIES
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            (*a - state.draft_cfg.camera.opacity)
                .abs()
                .total_cmp(&(*b - state.draft_cfg.camera.opacity).abs())
        })
        .map_or(0, |(i, _)| i);
    let cam_size_idx = camera_bubble_size_preset_index(state.draft_cfg.camera.size_dip);

    // SAFETY: Setting control selections on owned child Win32 controls created during WM_CREATE.
    unsafe {
        let _ = SendMessageW(
            ctrl.chk_shape_fill,
            BM_SETCHECK,
            Some(WPARAM(fill_checked)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_stroke_style,
            CB_SETCURSEL,
            Some(WPARAM(style_idx)),
            None,
        );
        let _ = SendMessageW(ctrl.cmb_theme, CB_SETCURSEL, Some(WPARAM(theme_idx)), None);
        let _ = SendMessageW(ctrl.cmb_lang, CB_SETCURSEL, Some(WPARAM(lang_idx)), None);
        let _ = SendMessageW(ctrl.cmb_fps, CB_SETCURSEL, Some(WPARAM(fps_idx)), None);
        let _ = SendMessageW(ctrl.cmb_profile, CB_SETCURSEL, Some(WPARAM(prof_idx)), None);
        let _ = SendMessageW(
            ctrl.cmb_text_font,
            CB_SETCURSEL,
            Some(WPARAM(font_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_text_size,
            CB_SETCURSEL,
            Some(WPARAM(size_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_text_backdrop,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.tools.text_background_pill))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_text_bold,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.tools.text_bold))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_text_italic,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.tools.text_italic))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_fading_ink,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.canvas.fading_ink.enabled))),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_fading_dur,
            CB_SETCURSEL,
            Some(WPARAM(fading_dur_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_rainbow_ink,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.tools.rainbow_ink))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_auto_save,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.canvas.auto_save_sessions))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_spotlight_follow,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.canvas.spotlight.follow_cursor))),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_spotlight_dim,
            CB_SETCURSEL,
            Some(WPARAM(spot_dim_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_grid_style,
            CB_SETCURSEL,
            Some(WPARAM(grid_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_board_color,
            CB_SETCURSEL,
            Some(WPARAM(board_col_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_halo_shape,
            CB_SETCURSEL,
            Some(WPARAM(halo_shape_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_halo_dashed,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.canvas.cursor_highlight.dashed))),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_halo_color,
            CB_SETCURSEL,
            Some(WPARAM(halo_col_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_hide_capture,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.toolbar.excluded_from_capture))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_auto_hide,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.toolbar.auto_hide_while_drawing))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_cursor_ring,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.canvas.cursor_ring))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_ripples,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.canvas.click_ripples))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_hud,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.canvas.presenter_hud))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_cursor_halo,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.canvas.cursor_highlight.enabled))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_keycast,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.canvas.keycast.enabled))),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_keycast_style,
            CB_SETCURSEL,
            Some(WPARAM(kc_style_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_keycast_pos,
            CB_SETCURSEL,
            Some(WPARAM(kc_pos_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_keycast_size,
            CB_SETCURSEL,
            Some(WPARAM(kc_scale_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_keycast_duration,
            CB_SETCURSEL,
            Some(WPARAM(kc_dur_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_keycast_opacity,
            CB_SETCURSEL,
            Some(WPARAM(kc_op_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_keycast_max,
            CB_SETCURSEL,
            Some(WPARAM(kc_max_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_cam_shape,
            CB_SETCURSEL,
            Some(WPARAM(cam_shape_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_cam_filter,
            CB_SETCURSEL,
            Some(WPARAM(cam_filter_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_cam_ring,
            CB_SETCURSEL,
            Some(WPARAM(cam_ring_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_cam_zoom,
            CB_SETCURSEL,
            Some(WPARAM(cam_zoom_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_cam_opacity,
            CB_SETCURSEL,
            Some(WPARAM(cam_op_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_cam_size,
            CB_SETCURSEL,
            Some(WPARAM(cam_size_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_keycast_mouse,
            BM_SETCHECK,
            Some(WPARAM(chk(state
                .draft_cfg
                .canvas
                .keycast
                .show_mouse_clicks))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_keycast_labels,
            BM_SETCHECK,
            Some(WPARAM(chk(state
                .draft_cfg
                .canvas
                .keycast
                .show_action_label))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_keycast_symbols,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.canvas.keycast.compact_symbols))),
            None,
        );
        let _ = InvalidateRect(Some(ctrl.keycast_preview), None, false);
        let _ = SendMessageW(
            ctrl.chk_camera_mirror,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.camera.mirror))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_camera_border,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.camera.border_enabled))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_camera_shadow,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.camera.shadow_enabled))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_camera_label,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.camera.label_enabled))),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_camera_exclude,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.camera.excluded_from_capture))),
            None,
        );
        let w_cam_lbl = to_wide_z(&state.draft_cfg.camera.label_text);
        let _ = SetWindowTextW(ctrl.edt_camera_label, PCWSTR(w_cam_lbl.as_ptr()));
        let _ = SendMessageW(
            ctrl.chk_autostart,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.system.autostart))),
            None,
        );
        let _ = SendMessageW(
            ctrl.cmb_layout,
            CB_SETCURSEL,
            Some(WPARAM(layout_idx)),
            None,
        );
        let _ = SendMessageW(
            ctrl.chk_global_hotkeys,
            BM_SETCHECK,
            Some(WPARAM(chk(state.draft_cfg.hotkeys.global_enabled))),
            None,
        );
    }

    refresh_shortcuts_list_and_capture(state);
}

fn sync_draft_from_controls(state: &mut SettingsState) {
    let Some(ctrl) = state.controls.as_ref() else {
        return;
    };
    // SAFETY: Querying checkboxes and combobox selections from owned Win32 child controls.
    unsafe {
        let is_checked = |h: HWND| -> bool {
            SendMessageW(h, BM_GETCHECK, None, None).0 as u32 == BST_CHECKED.0
        };
        let cur_sel = |h: HWND| -> isize { SendMessageW(h, CB_GETCURSEL, None, None).0 };

        state.draft_shape_filled = is_checked(ctrl.chk_shape_fill);
        state.draft_cfg.tools.shape_filled_default = state.draft_shape_filled;
        state.draft_stroke_style = match cur_sel(ctrl.cmb_stroke_style) {
            1 => StrokeStyleKind::Dashed,
            2 => StrokeStyleKind::Dotted,
            _ => StrokeStyleKind::Solid,
        };
        state.draft_cfg.tools.default_stroke_style = state.draft_stroke_style;

        state.draft_cfg.toolbar.theme = match cur_sel(ctrl.cmb_theme) {
            1 => ToolbarTheme::Dark,
            2 => ToolbarTheme::Light,
            3 => ToolbarTheme::HighContrast,
            _ => ToolbarTheme::System,
        };
        state.draft_cfg.accessibility.high_contrast =
            state.draft_cfg.toolbar.theme == ToolbarTheme::HighContrast;

        state.draft_cfg.system.language = match cur_sel(ctrl.cmb_lang) {
            1 => LanguageSetting::En.canonical_tag().to_owned(),
            2 => LanguageSetting::Es.canonical_tag().to_owned(),
            _ => LanguageSetting::System.canonical_tag().to_owned(),
        };

        state.draft_cfg.performance.target_fps = match cur_sel(ctrl.cmb_fps) {
            1 => 60,
            2 => 120,
            3 => 144,
            4 => 240,
            5 => 360,
            6 => TARGET_FPS_UNCAPPED,
            _ => TARGET_FPS_AUTO,
        };
        state.draft_cfg.performance.profile = match cur_sel(ctrl.cmb_profile) {
            1 => PerformanceProfile::Eco,
            2 => PerformanceProfile::Balanced,
            3 => PerformanceProfile::Performance,
            4 => PerformanceProfile::Ultra,
            _ => PerformanceProfile::Auto,
        };

        let font_sel = cur_sel(ctrl.cmb_text_font);
        if font_sel >= 0
            && let Some(family) = state.text_font_families.get(font_sel as usize)
        {
            state.draft_cfg.tools.text_font_family = family.clone();
        }
        let size_sel = cur_sel(ctrl.cmb_text_size);
        if size_sel >= 0
            && let Some(&sz) = state.text_size_options.get(size_sel as usize)
        {
            state.draft_cfg.tools.text_font_size_dip = sz;
        }
        state.draft_cfg.tools.text_background_pill = is_checked(ctrl.chk_text_backdrop);
        state.draft_cfg.tools.text_bold = is_checked(ctrl.chk_text_bold);
        state.draft_cfg.tools.text_italic = is_checked(ctrl.chk_text_italic);

        state.draft_cfg.canvas.fading_ink.enabled = is_checked(ctrl.chk_fading_ink);
        let fd_sel = cur_sel(ctrl.cmb_fading_dur);
        if fd_sel >= 0
            && let Some(&ms) = SETTINGS_FADING_MS.get(fd_sel as usize)
        {
            state.draft_cfg.canvas.fading_ink.lifetime_ms = ms;
        }
        state.draft_cfg.tools.rainbow_ink = is_checked(ctrl.chk_rainbow_ink);
        state.draft_cfg.canvas.auto_save_sessions = is_checked(ctrl.chk_auto_save);
        state.draft_cfg.canvas.spotlight.follow_cursor = is_checked(ctrl.chk_spotlight_follow);
        let sd_sel = cur_sel(ctrl.cmb_spotlight_dim);
        if sd_sel >= 0
            && let Some(&dim) = SETTINGS_SPOTLIGHT_DIM.get(sd_sel as usize)
        {
            state.draft_cfg.canvas.spotlight.dim_opacity = dim;
        }
        state.draft_cfg.canvas.grid_style = match cur_sel(ctrl.cmb_grid_style) {
            1 => GridStyle::Dots,
            2 => GridStyle::Ruled,
            3 => GridStyle::Grid,
            _ => GridStyle::Blank,
        };
        let bc_sel = cur_sel(ctrl.cmb_board_color);
        if bc_sel >= 0
            && let Some(&col) = BOARD_COLOR_PRESETS.get(bc_sel as usize)
        {
            let matched_existing = BOARD_COLOR_PRESETS.iter().any(|p| {
                (p.r, p.g, p.b)
                    == (
                        state.draft_cfg.canvas.custom_board_color.r,
                        state.draft_cfg.canvas.custom_board_color.g,
                        state.draft_cfg.canvas.custom_board_color.b,
                    )
            });
            if matched_existing || bc_sel != 0 {
                state.draft_cfg.canvas.custom_board_color = col;
            }
        }

        state.draft_cfg.toolbar.excluded_from_capture = is_checked(ctrl.chk_hide_capture);
        state.draft_cfg.toolbar.auto_hide_while_drawing = is_checked(ctrl.chk_auto_hide);
        state.draft_cfg.canvas.cursor_ring = is_checked(ctrl.chk_cursor_ring);
        state.draft_cfg.canvas.click_ripples = is_checked(ctrl.chk_ripples);
        state.draft_cfg.canvas.presenter_hud = is_checked(ctrl.chk_hud);
        state.draft_cfg.canvas.cursor_highlight.enabled = is_checked(ctrl.chk_cursor_halo);
        state.draft_cfg.canvas.cursor_highlight.shape = match cur_sel(ctrl.cmb_halo_shape) {
            1 => CursorHighlightShape::Squircle,
            _ => CursorHighlightShape::Circle,
        };
        state.draft_cfg.canvas.cursor_highlight.dashed = is_checked(ctrl.chk_halo_dashed);
        let hc_sel = cur_sel(ctrl.cmb_halo_color);
        if hc_sel >= 0
            && let Some(&col) = HALO_COLOR_PRESETS.get(hc_sel as usize)
        {
            let matched_existing = HALO_COLOR_PRESETS.iter().any(|p| {
                (p.r, p.g, p.b)
                    == (
                        state.draft_cfg.canvas.cursor_highlight.color.r,
                        state.draft_cfg.canvas.cursor_highlight.color.g,
                        state.draft_cfg.canvas.cursor_highlight.color.b,
                    )
            });
            if matched_existing || hc_sel != 0 {
                state.draft_cfg.canvas.cursor_highlight.color = col;
            }
        }
        state.draft_cfg.canvas.keycast.enabled = is_checked(ctrl.chk_keycast);
        let kc_style_sel = cur_sel(ctrl.cmb_keycast_style);
        if kc_style_sel >= 0
            && let Some(&style) = KeyCastStyle::ALL.get(kc_style_sel as usize)
        {
            state.draft_cfg.canvas.keycast.style = style;
        }
        state.draft_cfg.canvas.keycast.position = match cur_sel(ctrl.cmb_keycast_pos) {
            1 => KeyCastPosition::BottomLeft,
            2 => KeyCastPosition::BottomRight,
            3 => KeyCastPosition::TopCenter,
            4 => KeyCastPosition::TopLeft,
            5 => KeyCastPosition::TopRight,
            _ => KeyCastPosition::BottomCenter,
        };
        state.draft_cfg.canvas.keycast.scale_pct = match cur_sel(ctrl.cmb_keycast_size) {
            0 => 85,
            2 => 125,
            3 => 145,
            _ => 100,
        };
        let kc_op_sel = cur_sel(ctrl.cmb_keycast_opacity);
        if kc_op_sel >= 0
            && let Some(&op) = SETTINGS_KC_OPACITIES.get(kc_op_sel as usize)
        {
            state.draft_cfg.canvas.keycast.opacity_pct = op;
        }
        state.draft_cfg.canvas.keycast.duration_ms = match cur_sel(ctrl.cmb_keycast_duration) {
            0 => 1_000,
            2 => 2_500,
            3 => 4_000,
            _ => 1_600,
        };
        let kc_max_sel = cur_sel(ctrl.cmb_keycast_max);
        if kc_max_sel >= 0
            && let Some(&mv) = SETTINGS_KC_MAX_VISIBLE.get(kc_max_sel as usize)
        {
            state.draft_cfg.canvas.keycast.max_visible = mv;
        }
        state.draft_cfg.canvas.keycast.show_mouse_clicks = is_checked(ctrl.chk_keycast_mouse);
        state.draft_cfg.canvas.keycast.show_action_label = is_checked(ctrl.chk_keycast_labels);
        state.draft_cfg.canvas.keycast.compact_symbols = is_checked(ctrl.chk_keycast_symbols);

        state.draft_cfg.camera.shape = match cur_sel(ctrl.cmb_cam_shape) {
            1 => CameraShape::RoundedSquare,
            2 => CameraShape::Squircle,
            3 => CameraShape::Oval,
            4 => CameraShape::Portrait,
            5 => CameraShape::Wide16x9,
            _ => CameraShape::Circle,
        };
        state.draft_cfg.camera.filter = match cur_sel(ctrl.cmb_cam_filter) {
            1 => CameraFilter::Warm,
            2 => CameraFilter::Cool,
            3 => CameraFilter::StudioContrast,
            4 => CameraFilter::BlackAndWhite,
            _ => CameraFilter::None,
        };
        state.draft_cfg.camera.ring_light = match cur_sel(ctrl.cmb_cam_ring) {
            1 => CameraRingLight::Daylight,
            2 => CameraRingLight::Warm,
            3 => CameraRingLight::SoftGlow,
            _ => CameraRingLight::Off,
        };
        let cz_sel = cur_sel(ctrl.cmb_cam_zoom);
        if cz_sel >= 0
            && let Some(&z) = SETTINGS_CAM_ZOOMS.get(cz_sel as usize)
        {
            state.draft_cfg.camera.zoom = z;
        }
        let co_sel = cur_sel(ctrl.cmb_cam_opacity);
        if co_sel >= 0
            && let Some(&op) = SETTINGS_CAM_OPACITIES.get(co_sel as usize)
        {
            state.draft_cfg.camera.opacity = op;
        }
        let cs_sel = cur_sel(ctrl.cmb_cam_size);
        if cs_sel >= 0
            && let Some(sz) = camera_bubble_size_dip(cs_sel as usize)
        {
            state.draft_cfg.camera.size_dip = sz;
        }
        state.draft_cfg.camera.mirror = is_checked(ctrl.chk_camera_mirror);
        state.draft_cfg.camera.border_enabled = is_checked(ctrl.chk_camera_border);
        state.draft_cfg.camera.shadow_enabled = is_checked(ctrl.chk_camera_shadow);
        state.draft_cfg.camera.label_enabled = is_checked(ctrl.chk_camera_label);
        state.draft_cfg.camera.excluded_from_capture = is_checked(ctrl.chk_camera_exclude);
        let mut lbl_buf = [0u16; 64];
        let got_len = GetWindowTextW(ctrl.edt_camera_label, &mut lbl_buf);
        if got_len >= 0 {
            state.draft_cfg.camera.label_text =
                String::from_utf16_lossy(&lbl_buf[..got_len as usize]);
        }
        state.draft_cfg.system.autostart = is_checked(ctrl.chk_autostart);

        state.draft_cfg.hotkeys.layout = match cur_sel(ctrl.cmb_layout) {
            1 => KeyboardLayout::LatamEs,
            _ => KeyboardLayout::UsAnsi,
        };
        state.draft_cfg.hotkeys.global_enabled = is_checked(ctrl.chk_global_hotkeys);
    }
    state.draft_cfg.sanitize();
}

fn apply_and_save_settings(state: &mut SettingsState) {
    sync_draft_from_controls(state);
    if let Err(err) = state.draft_cfg.hotkeys.resolve_profile() {
        let msg = match err {
            HotkeyError::MissingModifier { .. } => {
                tr(state.locale, UiKey::SettingsErrInvalidKey).to_owned()
            }
            HotkeyError::AltGrCollision { .. } => {
                tr(state.locale, UiKey::SettingsErrAltGr).to_owned()
            }
            HotkeyError::DuplicateBinding { first, second } => format!(
                "{} {} / {}",
                tr(state.locale, UiKey::SettingsErrDuplicate),
                action_label(state.locale, first),
                action_label(state.locale, second)
            ),
            HotkeyError::InvalidJson(m) => m,
        };
        state.status_text = msg;
        state.status_is_error = true;
        refresh_shortcuts_list_and_capture(state);
        return;
    }

    if state.reset_toolbar_pending {
        state.draft_cfg.toolbar.compact_items = ToolbarConfig::default_compact_items();
        state.draft_cfg.toolbar.full_items = ToolbarConfig::default_full_items();
    }

    if let Some(ref path) = state.config_path {
        // Queue the write instead of blocking the UI thread on disk I/O
        // (#190); failures surface through the config save error hook.
        let draft = state.draft_cfg.clone();
        let path = path.clone();
        AppConfig::enqueue_update_locked(&path, move |cfg| {
            // The license belongs to the file: the draft may predate an activation.
            let account = std::mem::take(&mut cfg.account);
            *cfg = draft.clone();
            cfg.account = account;
        });
    }

    *state.pending_apply.lock() = Some(PendingSettingsUpdate {
        app_config: state.draft_cfg.clone(),
        shape_filled: state.draft_shape_filled,
        stroke_style: state.draft_stroke_style,
        reset_toolbar: state.reset_toolbar_pending,
    });

    let ov = state.overlay_hwnd;
    // SAFETY: Notifying overlay HWND that validated settings are queued in `pending_apply`.
    let notified = unsafe {
        IsWindow(Some(ov)).as_bool()
            && PostMessageW(Some(ov), WM_APP_SETTINGS_APPLIED, WPARAM(0), LPARAM(0)).is_ok()
    };
    if notified {
        state.reset_toolbar_pending = false;
        state.status_text = tr(state.locale, UiKey::SettingsSavedOk).to_owned();
        state.status_is_error = false;
    } else {
        // Disk save succeeded and the update stays queued in `pending_apply`
        // for the next Apply, but the overlay was not notified: reporting
        // "saved" here would strand the queued update silently (#121). The
        // reset-toolbar intent is kept so the retry re-queues it.
        eprintln!(
            "capink: settings saved but overlay apply notification failed; update remains pending"
        );
        state.status_text = tr(state.locale, UiKey::SettingsErrApplyNotifyFailed).to_owned();
        state.status_is_error = true;
    }
    refresh_shortcuts_list_and_capture(state);
}

fn wall_clock_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Activates the license token pasted into Settings and tells the overlay to verify it again.
fn activate_from_settings(state: &mut SettingsState, token: &str, pubkey_hex: Option<&str>) {
    let mut account = state.draft_cfg.account.clone();
    let now_unix = account.observe_time(wall_clock_unix());
    let activated = state
        .config_path
        .as_deref()
        .zip(pubkey_hex)
        .and_then(|(path, pk)| {
            activate_license(path, &mut account, token, None, pk, now_unix).ok()
        });
    if let Some(license) = activated {
        state.status_text = account_badge_label(
            state.locale,
            if license.in_grace_period {
                AccountLicenseBadge::ProGrace
            } else {
                AccountLicenseBadge::ProAutoUpdate
            },
        )
        .to_owned();
        state.status_is_error = false;
        state.draft_cfg.account = account;
        // SAFETY: Posting to the overlay; a stale handle only makes the call fail.
        unsafe {
            let _ = PostMessageW(
                Some(state.overlay_hwnd),
                WM_APP_SETTINGS_APPLIED,
                WPARAM(1),
                LPARAM(0),
            );
        }
    } else {
        state.status_text = tr(state.locale, UiKey::SettingsActivateFailed).to_owned();
        state.status_is_error = true;
    }
    refresh_shortcuts_list_and_capture(state);
}

fn handle_captured_key(state: &mut SettingsState, vk: u32, is_altgr_hint: bool) {
    if !state.capture_armed {
        return;
    }
    if is_modifier_vk(vk) {
        return;
    }
    if vk == u32::from(VK_ESCAPE.0) {
        state.capture_armed = false;
        state.status_text.clear();
        state.status_is_error = false;
        refresh_shortcuts_list_and_capture(state);
        return;
    }

    let Some(key) = vk_to_keycode(vk) else {
        state.status_text = tr(state.locale, UiKey::SettingsErrInvalidKey).to_owned();
        state.status_is_error = true;
        refresh_shortcuts_list_and_capture(state);
        return;
    };

    // SAFETY: Reading instantaneous keyboard modifiers inside our focused window's WM_KEYDOWN handler.
    let mods = unsafe {
        let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
        let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
        let alt = GetKeyState(VK_MENU.0 as i32) < 0;
        let rmenu = GetKeyState(VK_RMENU.0 as i32) < 0;
        let meta = GetKeyState(VK_LWIN.0 as i32) < 0 || GetKeyState(VK_RWIN.0 as i32) < 0;
        Modifiers {
            ctrl,
            shift,
            alt,
            meta,
            right_alt_gr: (is_altgr_hint || rmenu) && ctrl && !shift,
        }
    };

    let binding = HotkeyBinding::new(mods, key);
    let action = Action::ALL_CONFIGURABLE
        .get(state.selected_action_idx)
        .copied()
        .unwrap_or(Action::ToggleOverlay);

    match try_assign_shortcut(state, action, binding) {
        Ok(()) => {
            state.capture_armed = false;
            state.status_text = format!(
                "{} -> {}",
                action_label(state.locale, action),
                binding.format_display()
            );
            state.status_is_error = false;
        }
        Err(msg) => {
            state.status_text = msg;
            state.status_is_error = true;
        }
    }
    refresh_shortcuts_list_and_capture(state);
}

#[allow(clippy::too_many_arguments)]
fn create_child(
    hinstance: HINSTANCE,
    parent: HWND,
    class: PCWSTR,
    text: &str,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: u16,
    font: Option<HFONT>,
) -> HWND {
    let w_text = to_wide_z(text);
    // SAFETY: Creating standard Win32 child control with parent HWND and valid control ID.
    let child = unsafe {
        CreateWindowExW(
            ex_style,
            class,
            PCWSTR(w_text.as_ptr()),
            style | WS_CHILD | WS_VISIBLE,
            x,
            y,
            w,
            h,
            Some(parent),
            Some(HMENU(id as usize as *mut c_void)),
            Some(hinstance),
            None,
        )
        .unwrap_or_default()
    };
    if let Some(f) = font
        && !child.is_invalid()
    {
        // SAFETY: Assigning DPI-scaled Segoe UI HFONT to child control.
        unsafe {
            let _ = SendMessageW(
                child,
                WM_SETFONT,
                Some(WPARAM(f.0 as usize)),
                Some(LPARAM(1)),
            );
        }
    }
    child
}

fn add_combo_items(cmb: HWND, items: &[&str]) {
    // SAFETY: Appending NUL-terminated UTF-16 strings into standard Win32 ComboBox.
    unsafe {
        for item in items {
            let w_item = to_wide_z(item);
            let _ = SendMessageW(
                cmb,
                CB_ADDSTRING,
                None,
                Some(LPARAM(w_item.as_ptr() as isize)),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn create_child_dpi(
    st: &mut SettingsState,
    hinstance: HINSTANCE,
    parent: HWND,
    class: PCWSTR,
    text: &str,
    style: WINDOW_STYLE,
    ex_style: WINDOW_EX_STYLE,
    dip_rect: [i32; 4],
    id: u16,
    is_bold: bool,
) -> HWND {
    let dpi = st.dpi;
    let font = if is_bold {
        st.font_bold
    } else {
        st.font_regular
    };
    let child = create_child(
        hinstance,
        parent,
        class,
        text,
        style,
        ex_style,
        scale_dpi(dip_rect[0], dpi),
        scale_dpi(dip_rect[1], dpi),
        scale_dpi(dip_rect[2], dpi),
        scale_dpi(dip_rect[3], dpi),
        id,
        font,
    );
    if !child.is_invalid() {
        st.child_layouts.push((child, dip_rect, is_bold));
    }
    child
}

fn build_settings_controls(hwnd: HWND, hinstance: HINSTANCE, st: &mut SettingsState) {
    let loc = st.locale;
    let dpi = st.dpi;
    use layout_rect as r;
    let combo_rect = |base: [i32; 4], drop_h: i32| [base[0], base[1], base[2], drop_h];

    // Col 1: General, Canvas, Text & Annotation
    let _grp_gen = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsSectionGeneral),
        WINDOW_STYLE(BS_GROUPBOX as u32),
        Default::default(),
        r::GRP_GEN,
        0,
        true,
    );

    let chk_shape_fill = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsShapeFillLabel),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_SHAPE_FILL,
        ID_CHK_SHAPE_FILL,
        false,
    );

    let _lbl_border = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsStrokeStyleLabel),
        Default::default(),
        Default::default(),
        r::LBL_BORDER,
        0,
        false,
    );
    let cmb_stroke_style = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_STROKE_STYLE, 120),
        ID_CMB_STROKE_STYLE,
        false,
    );
    add_combo_items(
        cmb_stroke_style,
        &[
            tr(loc, UiKey::StrokeStyleSolid),
            tr(loc, UiKey::StrokeStyleDashed),
            tr(loc, UiKey::StrokeStyleDotted),
        ],
    );

    let _lbl_theme = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::MenuTheme),
        Default::default(),
        Default::default(),
        r::LBL_THEME,
        0,
        false,
    );
    let cmb_theme = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_THEME, 140),
        ID_CMB_THEME,
        false,
    );
    add_combo_items(
        cmb_theme,
        &[
            tr(loc, UiKey::ThemeSystem),
            tr(loc, UiKey::ThemeDark),
            tr(loc, UiKey::ThemeLight),
            tr(loc, UiKey::ThemeHighContrast),
        ],
    );

    let _lbl_lang = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::MenuLanguage),
        Default::default(),
        Default::default(),
        r::LBL_LANG,
        0,
        false,
    );
    let cmb_lang = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_LANG, 120),
        ID_CMB_LANG,
        false,
    );
    add_combo_items(
        cmb_lang,
        &[
            tr(loc, UiKey::LangSystem),
            tr(loc, UiKey::LangEnglish),
            tr(loc, UiKey::LangSpanish),
        ],
    );

    let _lbl_fps = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::MenuRefreshRate),
        Default::default(),
        Default::default(),
        r::LBL_FPS,
        0,
        false,
    );
    let cmb_fps = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_FPS, 180),
        ID_CMB_FPS,
        false,
    );
    add_combo_items(
        cmb_fps,
        &[
            tr(loc, UiKey::RefreshAuto),
            tr(loc, UiKey::Refresh60),
            tr(loc, UiKey::Refresh120),
            tr(loc, UiKey::Refresh144),
            tr(loc, UiKey::Refresh240),
            tr(loc, UiKey::Refresh360),
            tr(loc, UiKey::RefreshUncapped),
        ],
    );

    let _lbl_prof = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::MenuPerformanceProfile),
        Default::default(),
        Default::default(),
        r::LBL_PROF,
        0,
        false,
    );
    let cmb_profile = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_PROFILE, 160),
        ID_CMB_PROFILE,
        false,
    );
    add_combo_items(
        cmb_profile,
        &[
            tr(loc, UiKey::ProfileAuto),
            tr(loc, UiKey::ProfileEco),
            tr(loc, UiKey::ProfileBalanced),
            tr(loc, UiKey::ProfilePerformance),
            tr(loc, UiKey::ProfileUltra),
        ],
    );

    let _lbl_text_font = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsTextFontLabel),
        Default::default(),
        Default::default(),
        r::LBL_TEXT_FONT,
        0,
        false,
    );
    let cmb_text_font = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_TEXT_FONT, 220),
        ID_CMB_TEXT_FONT,
        false,
    );
    for family in &st.text_font_families {
        // SAFETY: Appending NUL-terminated UTF-16 font family names into owned ComboBox.
        unsafe {
            let w_item = to_wide_z(family);
            let _ = SendMessageW(
                cmb_text_font,
                CB_ADDSTRING,
                None,
                Some(LPARAM(w_item.as_ptr() as isize)),
            );
        }
    }

    let _lbl_text_size = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsTextSizeLabel),
        Default::default(),
        Default::default(),
        r::LBL_TEXT_SIZE,
        0,
        false,
    );
    let cmb_text_size = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_TEXT_SIZE, 180),
        ID_CMB_TEXT_SIZE,
        false,
    );
    for &sz in &st.text_size_options {
        let lbl = format!("{} pt", sz.round() as u32);
        // SAFETY: Appending NUL-terminated UTF-16 font size labels into owned ComboBox.
        unsafe {
            let w_item = to_wide_z(&lbl);
            let _ = SendMessageW(
                cmb_text_size,
                CB_ADDSTRING,
                None,
                Some(LPARAM(w_item.as_ptr() as isize)),
            );
        }
    }

    let chk_text_backdrop = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsTextBackdropLabel),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_TEXT_BACKDROP,
        ID_CHK_TEXT_BACKDROP,
        false,
    );
    let chk_text_bold = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsTextBoldLabel),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_TEXT_BOLD,
        ID_CHK_TEXT_BOLD,
        false,
    );
    let chk_text_italic = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsTextItalicLabel),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_TEXT_ITALIC,
        ID_CHK_TEXT_ITALIC,
        false,
    );

    let chk_fading_ink = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsAutoEraseChk),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_FADING_INK,
        ID_CHK_FADING_INK,
        false,
    );
    let cmb_fading_dur = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_FADING_DUR, 140),
        ID_CMB_FADING_DUR,
        false,
    );
    add_combo_items(
        cmb_fading_dur,
        &["1.5 s", "2.2 s", "3.0 s", "5.0 s", "8.0 s"],
    );

    let chk_rainbow_ink = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsRainbowChk),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_RAINBOW_INK,
        ID_CHK_RAINBOW_INK,
        false,
    );
    let chk_auto_save = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsAutoSaveChk),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_AUTO_SAVE,
        ID_CHK_AUTO_SAVE,
        false,
    );
    let chk_spotlight_follow = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuSpotlightFollow),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_SPOTLIGHT_FOLLOW,
        ID_CHK_SPOTLIGHT_FOLLOW,
        false,
    );
    let cmb_spotlight_dim = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_SPOTLIGHT_DIM, 140),
        ID_CMB_SPOTLIGHT_DIM,
        false,
    );
    add_combo_items(cmb_spotlight_dim, &["35%", "55%", "65%", "72%", "85%"]);

    let _lbl_grid = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsGridStyleLabel),
        Default::default(),
        Default::default(),
        r::LBL_GRID,
        0,
        false,
    );
    let cmb_grid_style = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_GRID_STYLE, 140),
        ID_CMB_GRID_STYLE,
        false,
    );
    add_combo_items(
        cmb_grid_style,
        &[
            tr(loc, UiKey::GridBlank),
            tr(loc, UiKey::GridDots),
            tr(loc, UiKey::GridRuled),
            tr(loc, UiKey::GridSquare),
        ],
    );
    let cmb_board_color = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_BOARD_COLOR, 160),
        ID_CMB_BOARD_COLOR,
        false,
    );
    let board_color_labels = board_color_preset_labels(loc);
    add_combo_items(cmb_board_color, &board_color_labels);

    let chk_hide_capture = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuHideFromCaptureObs),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_HIDE_CAPTURE,
        ID_CHK_HIDE_CAPTURE,
        false,
    );
    let chk_auto_hide = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuAutoHideDrawing),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_AUTO_HIDE,
        ID_CHK_AUTO_HIDE,
        false,
    );
    let chk_cursor_ring = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuCursorRing),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_CURSOR_RING,
        ID_CHK_CURSOR_RING,
        false,
    );
    let chk_ripples = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuClickRipples),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_RIPPLES,
        ID_CHK_RIPPLES,
        false,
    );
    let chk_hud = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuPresenterHud),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_HUD,
        ID_CHK_HUD,
        false,
    );
    let chk_cursor_halo = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsCursorHaloLabel),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_CURSOR_HALO,
        ID_CHK_CURSOR_HALO,
        false,
    );
    let cmb_halo_shape = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_HALO_SHAPE, 120),
        ID_CMB_HALO_SHAPE,
        false,
    );
    add_combo_items(
        cmb_halo_shape,
        &[
            tr(loc, UiKey::MenuHaloShapeCircle),
            tr(loc, UiKey::MenuHaloShapeSquircle),
        ],
    );
    let chk_halo_dashed = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsHaloDashedChk),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_HALO_DASHED,
        ID_CHK_HALO_DASHED,
        false,
    );
    let cmb_halo_color = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_HALO_COLOR, 140),
        ID_CMB_HALO_COLOR,
        false,
    );
    add_combo_items(
        cmb_halo_color,
        &[
            tr(loc, UiKey::MenuHaloColorAmber),
            tr(loc, UiKey::MenuHaloColorBlue),
            tr(loc, UiKey::MenuHaloColorPink),
            tr(loc, UiKey::MenuHaloColorGreen),
        ],
    );
    let chk_autostart = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuAutostart),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_AUTOSTART,
        ID_CHK_AUTOSTART,
        false,
    );
    let _btn_reset_tb = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsResetToolbarBtn),
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP,
        Default::default(),
        r::BTN_RESET_TOOLBAR,
        ID_BTN_RESET_TOOLBAR,
        false,
    );

    // Col 2 Top: Floating Camera Studio (FaceScreen)
    let _grp_cam = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsSectionCamera),
        WINDOW_STYLE(BS_GROUPBOX as u32),
        Default::default(),
        r::GRP_CAMERA,
        0,
        true,
    );
    let _lbl_cam_shape = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsCameraShapeLabel),
        Default::default(),
        Default::default(),
        r::LBL_CAM_SHAPE,
        0,
        false,
    );
    let cmb_cam_shape = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_CAM_SHAPE, 180),
        ID_CMB_CAM_SHAPE,
        false,
    );
    add_combo_items(
        cmb_cam_shape,
        &[
            tr(loc, UiKey::MenuCameraShapeCircle),
            tr(loc, UiKey::MenuCameraShapeSquare),
            tr(loc, UiKey::MenuCameraShapeSquircle),
            tr(loc, UiKey::MenuCameraShapeOval),
            tr(loc, UiKey::MenuCameraShapePortrait),
            tr(loc, UiKey::MenuCameraShapeWide),
        ],
    );
    let _lbl_cam_filter = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsCameraFilterLabel),
        Default::default(),
        Default::default(),
        r::LBL_CAM_FILTER,
        0,
        false,
    );
    let cmb_cam_filter = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_CAM_FILTER, 160),
        ID_CMB_CAM_FILTER,
        false,
    );
    add_combo_items(
        cmb_cam_filter,
        &[
            tr(loc, UiKey::CameraFilterNone),
            tr(loc, UiKey::CameraFilterWarm),
            tr(loc, UiKey::CameraFilterCool),
            tr(loc, UiKey::CameraFilterStudio),
            tr(loc, UiKey::CameraFilterBw),
        ],
    );
    let _lbl_cam_ring = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsCameraRingLabel),
        Default::default(),
        Default::default(),
        r::LBL_CAM_RING,
        0,
        false,
    );
    let cmb_cam_ring = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_CAM_RING, 140),
        ID_CMB_CAM_RING,
        false,
    );
    add_combo_items(
        cmb_cam_ring,
        &[
            tr(loc, UiKey::CameraRingOff),
            tr(loc, UiKey::CameraRingDaylight),
            tr(loc, UiKey::CameraRingWarm),
            tr(loc, UiKey::CameraRingSoft),
        ],
    );
    let _lbl_cam_zoom = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsCameraZoomLabel),
        Default::default(),
        Default::default(),
        r::LBL_CAM_ZOOM,
        0,
        false,
    );
    let cmb_cam_zoom = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_CAM_ZOOM, 160),
        ID_CMB_CAM_ZOOM,
        false,
    );
    add_combo_items(
        cmb_cam_zoom,
        &["1.0x", "1.25x", "1.5x", "2.0x", "2.5x", "3.0x"],
    );
    let _lbl_cam_op = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsCameraOpacityLabel),
        Default::default(),
        Default::default(),
        r::LBL_CAM_OP,
        0,
        false,
    );
    let cmb_cam_opacity = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_CAM_OPACITY, 140),
        ID_CMB_CAM_OPACITY,
        false,
    );
    add_combo_items(cmb_cam_opacity, &["100%", "85%", "70%", "50%"]);
    let _lbl_cam_size = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsCameraSizeLabel),
        Default::default(),
        Default::default(),
        r::LBL_CAM_SIZE,
        0,
        false,
    );
    let cmb_cam_size = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_CAM_SIZE, 140),
        ID_CMB_CAM_SIZE,
        false,
    );
    let cam_size_labels = camera_bubble_size_option_labels(loc);
    add_combo_items(cmb_cam_size, &cam_size_labels);
    let chk_camera_mirror = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsCameraMirrorLabel),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_CAM_MIRROR,
        ID_CHK_CAMERA_MIRROR,
        false,
    );
    let chk_camera_border = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsCameraBorderChk),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_CAM_BORDER,
        ID_CHK_CAM_BORDER,
        false,
    );
    let chk_camera_shadow = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsCameraShadowChk),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_CAM_SHADOW,
        ID_CHK_CAM_SHADOW,
        false,
    );
    let chk_camera_label = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuCameraLabel),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_CAM_LABEL,
        ID_CHK_CAM_LABEL,
        false,
    );
    let chk_camera_exclude = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuCameraExcludeCapture),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_CAM_EXCLUDE,
        ID_CHK_CAM_EXCLUDE,
        false,
    );
    let _lbl_cam_tag = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsCameraLabelChk),
        Default::default(),
        Default::default(),
        r::LBL_CAM_TAG,
        0,
        false,
    );
    let edt_camera_label = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("EDIT"),
        "",
        WINDOW_STYLE(0x0080) | WS_BORDER | WS_TABSTOP,
        Default::default(),
        r::EDT_CAM_TAG,
        ID_EDT_CAM_LABEL,
        false,
    );

    // Col 2 Bottom: KeyCast Studio / KeyScreen
    let _grp_keycast = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsSectionKeyCast),
        WINDOW_STYLE(BS_GROUPBOX as u32),
        Default::default(),
        r::GRP_KEYCAST,
        0,
        true,
    );
    let chk_keycast = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuKeyCastToggle),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_KC,
        ID_CHK_KEYCAST,
        false,
    );
    let chk_keycast_mouse = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsKeyCastMouseChk),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_KC_MOUSE,
        ID_CHK_KEYCAST_MOUSE,
        false,
    );
    let chk_keycast_labels = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsKeyCastLabelsChk),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_KC_LABELS,
        ID_CHK_KEYCAST_LABELS,
        false,
    );
    let chk_keycast_symbols = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsKeyCastSymbolsChk),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_KC_SYMBOLS,
        ID_CHK_KEYCAST_SYMBOLS,
        false,
    );
    let _lbl_kc_style = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsKeyCastStyleLabel),
        Default::default(),
        Default::default(),
        r::LBL_KC_STYLE,
        0,
        false,
    );
    let cmb_keycast_style = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_KC_STYLE, 180),
        ID_CMB_KEYCAST_STYLE,
        false,
    );
    add_combo_items(
        cmb_keycast_style,
        &[
            keycast_style_label(loc, KeyCastStyle::Keycap3D),
            keycast_style_label(loc, KeyCastStyle::GlassPill),
            keycast_style_label(loc, KeyCastStyle::LightCard),
            keycast_style_label(loc, KeyCastStyle::ChatBubble),
            keycast_style_label(loc, KeyCastStyle::MinimalTape),
            keycast_style_label(loc, KeyCastStyle::HighContrast),
        ],
    );
    let _lbl_kc_pos = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsKeyCastPosLabel),
        Default::default(),
        Default::default(),
        r::LBL_KC_POS,
        0,
        false,
    );
    let cmb_keycast_pos = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_KC_POS, 180),
        ID_CMB_KEYCAST_POS,
        false,
    );
    add_combo_items(
        cmb_keycast_pos,
        &[
            tr(loc, UiKey::KeyCastPosBottomCenter),
            tr(loc, UiKey::KeyCastPosBottomLeft),
            tr(loc, UiKey::KeyCastPosBottomRight),
            tr(loc, UiKey::KeyCastPosTopCenter),
            tr(loc, UiKey::KeyCastPosTopLeft),
            tr(loc, UiKey::KeyCastPosTopRight),
        ],
    );
    let _lbl_kc_size = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsKeyCastSizeLabel),
        Default::default(),
        Default::default(),
        r::LBL_KC_SIZE,
        0,
        false,
    );
    let cmb_keycast_size = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_KC_SIZE, 140),
        ID_CMB_KEYCAST_SIZE,
        false,
    );
    add_combo_items(
        cmb_keycast_size,
        &[
            tr(loc, UiKey::KeyCastSizeSmall),
            tr(loc, UiKey::KeyCastSizeMedium),
            tr(loc, UiKey::KeyCastSizeLarge),
            tr(loc, UiKey::KeyCastSizeXl),
        ],
    );
    let _lbl_kc_op = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsKeyCastOpacityLabel),
        Default::default(),
        Default::default(),
        r::LBL_KC_OP,
        0,
        false,
    );
    let cmb_keycast_opacity = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_KC_OPACITY, 140),
        ID_CMB_KC_OPACITY,
        false,
    );
    add_combo_items(cmb_keycast_opacity, &["100%", "94%", "85%", "70%"]);
    let _lbl_kc_dur = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsKeyCastDurationLabel),
        Default::default(),
        Default::default(),
        r::LBL_KC_DUR,
        0,
        false,
    );
    let cmb_keycast_duration = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_KC_DUR, 140),
        ID_CMB_KEYCAST_DURATION,
        false,
    );
    add_combo_items(cmb_keycast_duration, &["1.0 s", "1.6 s", "2.5 s", "4.0 s"]);
    let _lbl_kc_rows = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsKeyCastMaxLabel),
        Default::default(),
        Default::default(),
        r::LBL_KC_ROWS,
        0,
        false,
    );
    let cmb_keycast_max = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_KC_MAX, 140),
        ID_CMB_KC_MAX,
        false,
    );
    add_combo_items(cmb_keycast_max, &["2", "3", "4", "5"]);
    let keycast_preview = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        "",
        WINDOW_STYLE(0x000D) | WS_BORDER, // SS_OWNERDRAW
        Default::default(),
        r::KC_PREVIEW,
        ID_KEYCAST_PREVIEW,
        false,
    );
    let scope_note = tr(loc, UiKey::KeyCastScopeNote);
    let _lbl_kc_scope = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        scope_note,
        Default::default(),
        Default::default(),
        r::LBL_KC_SCOPE,
        0,
        false,
    );

    // Col 3: Shortcuts & Layout
    let _grp_sc = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsSectionShortcuts),
        WINDOW_STYLE(BS_GROUPBOX as u32),
        Default::default(),
        r::GRP_SC,
        0,
        true,
    );
    let _lbl_layout = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsLayoutLabel),
        Default::default(),
        Default::default(),
        r::LBL_LAYOUT,
        0,
        false,
    );
    let cmb_layout = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        combo_rect(r::CMB_LAYOUT, 100),
        ID_CMB_LAYOUT,
        false,
    );
    add_combo_items(
        cmb_layout,
        &[
            tr(loc, UiKey::SettingsLayoutUs),
            tr(loc, UiKey::SettingsLayoutLatam),
        ],
    );
    let chk_global_hotkeys = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsGlobalHotkeys),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        r::CHK_GLOBAL_HOTKEYS,
        ID_CHK_GLOBAL_HOTKEYS,
        false,
    );
    let list_shortcuts = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("LISTBOX"),
        "",
        WINDOW_STYLE(LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32 | LBS_USETABSTOPS as u32)
            | WS_BORDER
            | WS_VSCROLL
            | WS_TABSTOP,
        Default::default(),
        r::LIST_SHORTCUTS,
        ID_LIST_SHORTCUTS,
        false,
    );
    if !list_shortcuts.is_invalid() {
        let mut tab_stops = [108i32];
        // SAFETY: Setting dialog-unit column tab stop for shortcut rows inside live Win32 ListBox.
        unsafe {
            let _ = SendMessageW(
                list_shortcuts,
                LB_SETTABSTOPS,
                Some(WPARAM(tab_stops.len())),
                Some(LPARAM(tab_stops.as_mut_ptr() as isize)),
            );
        }
    }

    // SAFETY: Creating custom capture box child window registered in `capture_box_wnd_proc`.
    let capture_box = unsafe {
        let cap_cls = w!("CapInkHotkeyCapture");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(capture_box_wnd_proc),
            hInstance: hinstance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: cap_cls,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let mut box_st = Some(Box::new(CaptureBoxState {
            armed: false,
            text: String::new(),
            theme: st.colors.theme,
            font: st.font_regular,
        }));
        CreateWindowExW(
            Default::default(),
            cap_cls,
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP,
            scale_dpi(r::CAPTURE_BOX[0], dpi),
            scale_dpi(r::CAPTURE_BOX[1], dpi),
            scale_dpi(r::CAPTURE_BOX[2], dpi),
            scale_dpi(r::CAPTURE_BOX[3], dpi),
            Some(hwnd),
            Some(HMENU(ID_CAPTURE_BOX as usize as *mut c_void)),
            Some(hinstance),
            Some((&mut box_st as *mut Option<Box<CaptureBoxState>>).cast()),
        )
        .unwrap_or_default()
    };
    if !capture_box.is_invalid() {
        st.child_layouts.push((capture_box, r::CAPTURE_BOX, false));
    }

    let _btn_capture = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsCaptureBtn),
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP,
        Default::default(),
        r::BTN_CAPTURE,
        ID_BTN_CAPTURE,
        false,
    );
    let _btn_reset_action = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsResetActionBtn),
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP,
        Default::default(),
        r::BTN_RESET_ACTION,
        ID_BTN_RESET_ACTION,
        false,
    );
    let _btn_reset_all = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsResetAllShortcutsBtn),
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP,
        Default::default(),
        r::BTN_RESET_ALL,
        ID_BTN_RESET_ALL_SHORTCUTS,
        false,
    );

    // Bottom status & Apply/Close actions
    let lbl_status = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("STATIC"),
        "",
        Default::default(),
        Default::default(),
        r::LBL_STATUS,
        0,
        false,
    );
    let _btn_activate = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsActivateLicenseBtn),
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP,
        Default::default(),
        r::BTN_ACTIVATE,
        ID_BTN_ACTIVATE,
        false,
    );
    let _btn_apply = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsApplySaveBtn),
        WINDOW_STYLE(BS_DEFPUSHBUTTON as u32) | WS_TABSTOP,
        Default::default(),
        r::BTN_APPLY_SAVE,
        ID_BTN_APPLY_SAVE,
        true,
    );
    let _btn_close = create_child_dpi(
        st,
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsCloseBtn),
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP,
        Default::default(),
        r::BTN_CLOSE,
        ID_BTN_CLOSE,
        false,
    );

    st.controls = Some(SettingsControls {
        chk_shape_fill,
        cmb_stroke_style,
        cmb_theme,
        cmb_lang,
        cmb_fps,
        cmb_profile,
        cmb_text_font,
        cmb_text_size,
        chk_text_backdrop,
        chk_text_bold,
        chk_text_italic,
        chk_fading_ink,
        cmb_fading_dur,
        chk_rainbow_ink,
        chk_auto_save,
        chk_spotlight_follow,
        cmb_spotlight_dim,
        cmb_grid_style,
        cmb_board_color,
        chk_hide_capture,
        chk_auto_hide,
        chk_cursor_ring,
        chk_ripples,
        chk_hud,
        chk_cursor_halo,
        cmb_halo_shape,
        chk_halo_dashed,
        cmb_halo_color,
        chk_keycast,
        cmb_keycast_style,
        cmb_keycast_pos,
        cmb_keycast_size,
        cmb_keycast_opacity,
        cmb_keycast_duration,
        cmb_keycast_max,
        chk_keycast_mouse,
        chk_keycast_labels,
        chk_keycast_symbols,
        keycast_preview,
        cmb_cam_shape,
        cmb_cam_filter,
        cmb_cam_ring,
        cmb_cam_zoom,
        cmb_cam_opacity,
        cmb_cam_size,
        chk_camera_mirror,
        chk_camera_border,
        chk_camera_shadow,
        chk_camera_label,
        chk_camera_exclude,
        edt_camera_label,
        chk_autostart,
        cmb_layout,
        chk_global_hotkeys,
        list_shortcuts,
        capture_box,
        lbl_status,
    });
    populate_controls_from_draft(st);
}

#[allow(clippy::too_many_arguments)]
fn create_settings_window(
    overlay_hwnd: HWND,
    monitor: MonitorRect,
    current_cfg: AppConfig,
    shape_filled: bool,
    stroke_style: StrokeStyleKind,
    locale: Locale,
    config_path: Option<PathBuf>,
    pending_apply: Arc<Mutex<Option<PendingSettingsUpdate>>>,
    show_visible: bool,
) -> Result<SettingsWindowHandle, PlatformError> {
    let initial_dpi = (monitor.dpi_scale * 96.0).round().clamp(96.0, 384.0) as u32;
    let resolved_theme = resolve_theme_from_config(
        current_cfg.toolbar.theme,
        current_cfg.accessibility.high_contrast,
    );
    let colors = SettingsColors::for_theme(resolved_theme);
    let mut text_font_families =
        capink_render::windows_d2d::enumerate_system_font_families(locale.bcp47_tag());
    let active_font = capink_core::sanitize_font_family(&current_cfg.tools.text_font_family);
    if !text_font_families
        .iter()
        .any(|f| f.eq_ignore_ascii_case(&active_font))
    {
        text_font_families.insert(0, active_font);
    }
    let mut text_size_options = vec![12.0f32, 14.0, 16.0, 18.0, 22.0, 28.0, 36.0, 48.0];
    let cur_sz = current_cfg.tools.text_font_size_dip.clamp(8.0, 128.0);
    if !text_size_options.iter().any(|&s| (s - cur_sz).abs() < 0.25) {
        text_size_options.push(cur_sz);
        text_size_options.sort_by(|a, b| a.total_cmp(b));
    }

    // Until something else is reported, the status line tells which license is active.
    let license_line = account_badge_label(
        locale,
        resolve_account_badge(
            &current_cfg.account,
            EMBEDDED_LICENSE_PUBKEY_HEX,
            current_cfg.account.last_seen_unix.max(wall_clock_unix()),
        ),
    )
    .to_owned();
    let mut init_state = Some(Rc::new(RefCell::new(SettingsState {
        overlay_hwnd,
        config_path,
        pending_apply,
        draft_cfg: current_cfg,
        draft_shape_filled: shape_filled,
        draft_stroke_style: stroke_style,
        reset_toolbar_pending: false,
        locale,
        text_font_families,
        text_size_options,
        selected_action_idx: 0,
        capture_armed: false,
        status_text: license_line,
        status_is_error: false,
        font_regular: ui_font(scale_dpi(15, initial_dpi), false),
        font_bold: ui_font(scale_dpi(15, initial_dpi), true),
        dpi: initial_dpi,
        scroll_y: 0,
        colors,
        controls: None,
        child_layouts: Vec::with_capacity(88),
    })));

    // SAFETY: Creating native topmost DPI-aware Win32 Settings window centered on active monitor work area.
    unsafe {
        let hinstance = GetModuleHandleW(None).map_err(|e| PlatformError::Os(e.to_string()))?;
        let class_name = w!("CapInkSettingsWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinstance.into(),
            hIcon: LoadIconW(
                Some(hinstance.into()),
                PCWSTR(std::ptr::without_provenance(1)),
            )
            .unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let title = to_wide_z(tr(locale, UiKey::SettingsTitle));
        let style = WS_OVERLAPPED
            | WS_CAPTION
            | WS_SYSMENU
            | WS_THICKFRAME
            | WS_VSCROLL
            | WS_CLIPCHILDREN
            | if show_visible {
                WS_VISIBLE
            } else {
                WINDOW_STYLE(0)
            };
        let ex_style = WS_EX_TOPMOST;

        let mut win_rc = RECT {
            left: 0,
            top: 0,
            right: scale_dpi(SETTINGS_CLIENT_W_DIP, initial_dpi),
            bottom: scale_dpi(SETTINGS_CLIENT_H_DIP, initial_dpi),
        };
        let _ = AdjustWindowRectExForDpi(&mut win_rc, style, false, ex_style, initial_dpi);
        let desired_w = (win_rc.right - win_rc.left).max(400);
        let desired_h = (win_rc.bottom - win_rc.top).max(320);

        let work_rect = work_rect_for_monitor(&monitor);
        let (x, y, win_w, win_h) = compute_settings_window_bounds(desired_w, desired_h, work_rect);

        let hwnd = CreateWindowExW(
            ex_style,
            class_name,
            PCWSTR(title.as_ptr()),
            style,
            x,
            y,
            win_w,
            win_h,
            None,
            None,
            Some(hinstance.into()),
            Some((&mut init_state as *mut Option<Rc<RefCell<SettingsState>>>).cast()),
        )
        .map_err(|e| PlatformError::Os(e.to_string()))?;

        // Reconcile if Windows reports a slightly different live DPI for the target window.
        let live_dpi = GetDpiForWindow(hwnd).max(96);
        if live_dpi != initial_dpi {
            let mut adj = RECT {
                left: 0,
                top: 0,
                right: scale_dpi(SETTINGS_CLIENT_W_DIP, live_dpi),
                bottom: scale_dpi(SETTINGS_CLIENT_H_DIP, live_dpi),
            };
            let _ = AdjustWindowRectExForDpi(&mut adj, style, false, ex_style, live_dpi);
            let rw = (adj.right - adj.left).max(400);
            let rh = (adj.bottom - adj.top).max(320);
            let (rx, ry, cw, ch) = compute_settings_window_bounds(rw, rh, work_rect);
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), rx, ry, cw, ch, SWP_NOACTIVATE);
            apply_dpi_rescale(hwnd, live_dpi);
        }

        let dark_val: i32 = i32::from(resolved_theme != ResolvedTheme::Light);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_val as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );

        if show_visible {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE,
            );
            let _ = SetForegroundWindow(hwnd);
        } else {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }

        Ok(SettingsWindowHandle { hwnd })
    }
}

fn apply_dpi_rescale(hwnd: HWND, new_dpi: u32) {
    let clean_dpi = new_dpi.clamp(96, 384);
    // SAFETY: Updating fonts and scaled child rects on the Settings window UI thread.
    let rc_opt = unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
        if ptr.is_null() {
            None
        } else {
            Rc::increment_strong_count(ptr);
            Some(Rc::from_raw(ptr))
        }
    };
    let Some(rc) = rc_opt else {
        return;
    };
    let Ok(mut st) = rc.try_borrow_mut() else {
        return;
    };
    st.dpi = clean_dpi;
    let new_reg = ui_font(scale_dpi(15, clean_dpi), false);
    let new_bold = ui_font(scale_dpi(15, clean_dpi), true);
    let old_reg = std::mem::replace(&mut st.font_regular, new_reg);
    let old_bold = std::mem::replace(&mut st.font_bold, new_bold);

    // SAFETY: Assigning newly created DPI-scaled HFONTs and resizing child controls on UI thread.
    unsafe {
        let cap_hwnd = st.controls.as_ref().map(|c| c.capture_box);
        for &(child, dip_rect, is_bold) in &st.child_layouts {
            if !IsWindow(Some(child)).as_bool() {
                continue;
            }
            let f_opt = if is_bold { new_bold } else { new_reg };
            if Some(child) == cap_hwnd {
                let cptr = GetWindowLongPtrW(child, GWLP_USERDATA) as *mut CaptureBoxState;
                if !cptr.is_null() {
                    (*cptr).font = f_opt;
                }
            } else if let Some(f) = f_opt {
                let _ = SendMessageW(
                    child,
                    WM_SETFONT,
                    Some(WPARAM(f.0 as usize)),
                    Some(LPARAM(0)),
                );
            }
            let _ = SetWindowPos(
                child,
                None,
                scale_dpi(dip_rect[0], clean_dpi),
                scale_dpi(dip_rect[1], clean_dpi) - st.scroll_y,
                scale_dpi(dip_rect[2], clean_dpi),
                scale_dpi(dip_rect[3], clean_dpi),
                windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        if let Some(f) = old_reg {
            let _ = DeleteObject(HGDIOBJ(f.0));
        }
        if let Some(f) = old_bold {
            let _ = DeleteObject(HGDIOBJ(f.0));
        }
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
    sync_settings_scroll_and_layout(hwnd, &mut st);
}

unsafe extern "system" fn capture_box_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    catch_panic(
        "capture_box",
        || {
            // SAFETY: Dispatching `"CapInkHotkeyCapture"` child messages inside panic-guarded boundary.
            unsafe { capture_box_wnd_proc_inner(hwnd, msg, wparam, lparam) }
        },
        || {
            // SAFETY: Fallback Win32 processing if a child control panic occurred.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        },
    )
}

unsafe fn capture_box_wnd_proc_inner(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        // SAFETY: Initializing Box<CaptureBoxState> passed through `CREATESTRUCTW::lpCreateParams`.
        unsafe {
            if lparam.0 != 0 && GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 0 {
                let cs = &*(lparam.0 as *const CREATESTRUCTW);
                let boxed = cs.lpCreateParams as *mut Option<Box<CaptureBoxState>>;
                if !boxed.is_null()
                    && let Some(st) = (*boxed).take()
                {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
                }
            }
        }
        return LRESULT(0);
    }

    if msg == WM_NCDESTROY {
        // SAFETY: Reclaiming owned `Box<CaptureBoxState>` on child control teardown.
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CaptureBoxState;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }

    // SAFETY: Handling capture child control painting, focus, click arming, and keyboard capture.
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CaptureBoxState;
        let is_armed = !ptr.is_null() && (*ptr).armed;
        match msg {
            WM_GETDLGCODE => {
                if is_armed {
                    LRESULT(DLGC_WANTALLKEYS as isize)
                } else {
                    DefWindowProcW(hwnd, msg, wparam, lparam)
                }
            }
            WM_LBUTTONDOWN => {
                let _ = SetFocus(Some(hwnd));
                if let Ok(parent) = windows::Win32::UI::WindowsAndMessaging::GetParent(hwnd) {
                    let _ = PostMessageW(
                        Some(parent),
                        WM_COMMAND,
                        WPARAM(((BN_CLICKED as usize) << 16) | (ID_BTN_CAPTURE as usize)),
                        LPARAM(hwnd.0 as isize),
                    );
                }
                LRESULT(0)
            }
            WM_SETFOCUS => {
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_KILLFOCUS => {
                if !ptr.is_null() && (*ptr).armed {
                    (*ptr).armed = false;
                    if let Ok(parent) = windows::Win32::UI::WindowsAndMessaging::GetParent(hwnd) {
                        let _ = PostMessageW(
                            Some(parent),
                            WM_APP_CAPTURE_DISARMED,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if !is_armed {
                    return DefWindowProcW(hwnd, msg, wparam, lparam);
                }
                let is_ext = ((lparam.0 >> 24) & 1) != 0;
                if let Ok(parent) = windows::Win32::UI::WindowsAndMessaging::GetParent(hwnd) {
                    let _ = PostMessageW(
                        Some(parent),
                        WM_APP_HOTKEY_CAPTURED,
                        wparam,
                        LPARAM(isize::from(is_ext)),
                    );
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                if !ptr.is_null() {
                    let st = &*ptr;
                    let (bg, border, fg) = capture_box_colors(st.armed, st.theme);
                    let bg_br = CreateSolidBrush(bg);
                    let bd_br = CreateSolidBrush(border);
                    FillRect(hdc, &rc, bg_br);
                    FrameRect(hdc, &rc, bd_br);
                    let _ = DeleteObject(HGDIOBJ(bg_br.0));
                    let _ = DeleteObject(HGDIOBJ(bd_br.0));

                    let prev_f = st.font.map(|f| SelectObject(hdc, HGDIOBJ(f.0)));
                    let _ = SetBkMode(hdc, TRANSPARENT);
                    let _ = SetTextColor(hdc, fg);
                    let mut w_txt = to_wide_z(&st.text);
                    let _ = DrawTextW(
                        hdc,
                        &mut w_txt,
                        &mut rc,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                    if let Some(prev) = prev_f {
                        let _ = SelectObject(hdc, prev);
                    }
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Paints the owner-drawn miniature KeyCast format preview control inside Settings.
unsafe fn draw_keycast_preview_item(st: &SettingsState, hdc: HDC, rc: RECT) {
    let kc = &st.draft_cfg.canvas.keycast;
    let pal = keycast_palette(kc.style);
    // SAFETY: Painting owner-drawn STATIC item onto valid Win32 `WM_DRAWITEM` `HDC` and cleaning GDI objects.
    unsafe {
        let host_br = CreateSolidBrush(st.colors.bg);
        FillRect(hdc, &rc, host_br);
        let _ = DeleteObject(HGDIOBJ(host_br.0));

        let card_bot = if pal.bubble_tail {
            (rc.bottom - 7).max(rc.top + 28)
        } else {
            rc.bottom - 1
        };
        let outer_br = CreateSolidBrush(to_colorref(pal.outer_bg));
        let outer_pen = CreatePen(PS_SOLID, 1, to_colorref(pal.outer_border));
        let prev_br = SelectObject(hdc, HGDIOBJ(outer_br.0));
        let prev_pen = SelectObject(hdc, HGDIOBJ(outer_pen.0));
        let radius = if kc.style == KeyCastStyle::MinimalTape {
            4
        } else {
            12
        };
        let _ = RoundRect(hdc, rc.left, rc.top, rc.right, card_bot, radius, radius);
        if pal.bubble_tail && rc.left + 28 < rc.right {
            let tail_x = rc.left + 18;
            let _ = MoveToEx(hdc, tail_x, card_bot - 1, None);
            let _ = LineTo(hdc, tail_x + 5, rc.bottom - 1);
            let _ = LineTo(hdc, tail_x + 11, card_bot - 1);
        }
        let _ = SelectObject(hdc, prev_br);
        let _ = SelectObject(hdc, prev_pen);
        let _ = DeleteObject(HGDIOBJ(outer_br.0));
        let _ = DeleteObject(HGDIOBJ(outer_pen.0));

        let mut cur_x = rc.left + 8;
        if let Some(ac) = pal.accent_bar {
            let ac_rc = RECT {
                left: cur_x,
                top: rc.top + 8,
                right: cur_x + 3,
                bottom: (card_bot - 8).max(rc.top + 10),
            };
            let ac_br = CreateSolidBrush(to_colorref(ac));
            FillRect(hdc, &ac_rc, ac_br);
            let _ = DeleteObject(HGDIOBJ(ac_br.0));
            cur_x += 7;
        }

        let prev_f = st.font_regular.map(|f| SelectObject(hdc, HGDIOBJ(f.0)));
        let _ = SetBkMode(hdc, TRANSPARENT);
        let chip_br = CreateSolidBrush(to_colorref(pal.chip_bg));
        let chip_pen = CreatePen(PS_SOLID, 1, to_colorref(pal.chip_border));
        let lip_br = pal.chip_lip.map(|lip| CreateSolidBrush(to_colorref(lip)));
        let tokens = ["Ctrl", "Shift", "K"];
        let dpi = st.dpi;
        let pad_x = scale_dpi(2, dpi);
        let min_chip_h = scale_dpi(16, dpi);
        let lip_dy = scale_dpi(2, dpi);
        let c_top_off = scale_dpi(9, dpi);
        let c_bot_off = scale_dpi(10, dpi);
        let corner_r = scale_dpi(6, dpi);
        let plus_w = scale_dpi(8, dpi);
        let plus_step = scale_dpi(9, dpi);
        let min_rem_gap = scale_dpi(6, dpi);
        let end_pad = scale_dpi(4, dpi);
        let label_guard = scale_dpi(32, dpi);
        for (idx, raw_tok) in tokens.iter().enumerate() {
            let tok = format_keycast_token(raw_tok, kc.compact_symbols);
            let chip_w = if tok.chars().count() >= 4 {
                scale_dpi(38, dpi)
            } else if tok.chars().count() >= 2 {
                scale_dpi(28, dpi)
            } else {
                scale_dpi(20, dpi)
            };
            if cur_x + chip_w + min_rem_gap > rc.right {
                break;
            }
            let c_top = rc.top + c_top_off;
            let c_bot = (card_bot - c_bot_off).max(c_top + min_chip_h);
            if let Some(lb) = lip_br {
                let lip_rc = RECT {
                    left: cur_x,
                    top: c_top + lip_dy,
                    right: cur_x + chip_w,
                    bottom: c_bot + lip_dy,
                };
                FillRect(hdc, &lip_rc, lb);
            }
            let p_br = SelectObject(hdc, HGDIOBJ(chip_br.0));
            let p_pen = SelectObject(hdc, HGDIOBJ(chip_pen.0));
            let _ = RoundRect(hdc, cur_x, c_top, cur_x + chip_w, c_bot, corner_r, corner_r);
            let _ = SelectObject(hdc, p_br);
            let _ = SelectObject(hdc, p_pen);
            let bevel_rc = RECT {
                left: cur_x + pad_x,
                top: c_top + 1,
                right: cur_x + chip_w - pad_x,
                bottom: c_top + lip_dy,
            };
            let bevel_br = CreateSolidBrush(to_colorref(pal.outer_border));
            FillRect(hdc, &bevel_rc, bevel_br);
            let _ = DeleteObject(HGDIOBJ(bevel_br.0));

            let mut c_rc = RECT {
                left: cur_x,
                top: c_top,
                right: cur_x + chip_w,
                bottom: c_bot,
            };
            let _ = SetTextColor(hdc, to_colorref(pal.chip_text));
            let mut w_tok = to_wide_z(tok);
            let _ = DrawTextW(
                hdc,
                &mut w_tok,
                &mut c_rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            cur_x += chip_w + pad_x;
            if idx + 1 < tokens.len() && cur_x + plus_step + 1 < rc.right {
                let _ = SetTextColor(hdc, to_colorref(pal.label_text));
                let mut plus_rc = RECT {
                    left: cur_x,
                    top: c_top,
                    right: cur_x + plus_w,
                    bottom: c_bot,
                };
                let mut w_plus = to_wide_z("+");
                let _ = DrawTextW(
                    hdc,
                    &mut w_plus,
                    &mut plus_rc,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                cur_x += plus_step;
            } else {
                cur_x += end_pad;
            }
        }
        let _ = DeleteObject(HGDIOBJ(chip_br.0));
        let _ = DeleteObject(HGDIOBJ(chip_pen.0));
        if let Some(lb) = lip_br {
            let _ = DeleteObject(HGDIOBJ(lb.0));
        }
        if kc.show_action_label && cur_x + label_guard < rc.right {
            let _ = SetTextColor(hdc, to_colorref(pal.label_text));
            let mut lbl_rc = RECT {
                left: cur_x + 2,
                top: rc.top + 4,
                right: rc.right - 6,
                bottom: card_bot - 4,
            };
            let mut w_lbl = to_wide_z(keycast_style_label(st.locale, kc.style));
            let _ = DrawTextW(hdc, &mut w_lbl, &mut lbl_rc, DT_VCENTER | DT_SINGLELINE);
        }
        if let Some(prev) = prev_f {
            let _ = SelectObject(hdc, prev);
        }
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    catch_panic(
        "settings",
        || {
            // SAFETY: Dispatching Settings window messages inside panic-guarded FFI boundary.
            unsafe { settings_wnd_proc_inner(hwnd, msg, wparam, lparam) }
        },
        || {
            // SAFETY: Fallback Win32 processing if a Settings WndProc panic occurred.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        },
    )
}

unsafe fn settings_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_CREATE {
        // SAFETY: Initializing `Rc<RefCell<SettingsState>>` into `GWLP_USERDATA` and creating controls.
        unsafe {
            if lparam.0 != 0 && GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 0 {
                let cs = &*(lparam.0 as *const CREATESTRUCTW);
                let init_ptr = cs.lpCreateParams as *mut Option<Rc<RefCell<SettingsState>>>;
                if !init_ptr.is_null()
                    && let Some(rc) = (*init_ptr).take()
                {
                    if let Ok(mut st) = rc.try_borrow_mut() {
                        build_settings_controls(hwnd, cs.hInstance, &mut st);
                    }
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(rc) as isize);
                    LIVE_SETTINGS_HWND.store(hwnd.0 as isize, Ordering::Release);
                }
            }
        }
        return LRESULT(0);
    }

    if msg == WM_NCDESTROY {
        // SAFETY: Reclaiming `Rc<RefCell<SettingsState>>` on teardown.
        unsafe {
            let _ = LIVE_SETTINGS_HWND.compare_exchange(
                hwnd.0 as isize,
                0,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Rc::from_raw(ptr));
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }

    // SAFETY: Cloning strong `Rc` for the duration of this WndProc invocation.
    let rc_opt = unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
        if ptr.is_null() {
            None
        } else {
            Rc::increment_strong_count(ptr);
            Some(Rc::from_raw(ptr))
        }
    };
    let Some(rc) = rc_opt else {
        // SAFETY: Forwarding messages before WM_CREATE or after WM_NCDESTROY.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };

    match msg {
        WM_ERASEBKGND => {
            if let Ok(st) = rc.try_borrow() {
                let hdc = HDC(wparam.0 as *mut c_void);
                let mut client = RECT::default();
                let rule_top = scale_dpi(647, st.dpi);
                let rule_rect = RECT {
                    left: scale_dpi(14, st.dpi),
                    top: rule_top,
                    right: scale_dpi(946, st.dpi),
                    bottom: rule_top + 1,
                };
                // SAFETY: Filling Settings window background and footer divider rule cleanly.
                unsafe {
                    let _ = GetClientRect(hwnd, &mut client);
                    FillRect(hdc, &client, st.colors.bg_brush);
                    FillRect(hdc, &rule_rect, st.colors.divider_brush);
                }
                return LRESULT(1);
            }
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            if let Ok(st) = rc.try_borrow() {
                let hdc = HDC(wparam.0 as *mut c_void);
                let ctrl_hwnd = HWND(lparam.0 as *mut c_void);
                let is_status = st
                    .controls
                    .as_ref()
                    .is_some_and(|c| c.lbl_status == ctrl_hwnd);
                let fg = if is_status && !st.status_text.is_empty() {
                    if st.status_is_error {
                        st.colors.error_fg
                    } else {
                        st.colors.accent
                    }
                } else {
                    st.colors.text
                };
                // SAFETY: Configuring label/checkbox colors against themed background brush.
                unsafe {
                    let _ = SetTextColor(hdc, fg);
                    let _ = SetBkColor(hdc, st.colors.bg);
                    let _ = SetBkMode(hdc, TRANSPARENT);
                }
                return LRESULT(st.colors.bg_brush.0 as isize);
            }
        }
        WM_CTLCOLORLISTBOX | WM_CTLCOLOREDIT => {
            if let Ok(st) = rc.try_borrow() {
                let hdc = HDC(wparam.0 as *mut c_void);
                // SAFETY: Coloring shortcut listbox and camera tag edit items against themed input brush.
                unsafe {
                    let _ = SetTextColor(hdc, st.colors.text);
                    let _ = SetBkColor(hdc, st.colors.input_bg);
                }
                return LRESULT(st.colors.input_brush.0 as isize);
            }
        }
        WM_DRAWITEM => {
            if lparam.0 != 0
                && let Ok(st) = rc.try_borrow()
            {
                // SAFETY: Reading `DRAWITEMSTRUCT` pointer provided by Win32 `WM_DRAWITEM`.
                let dis = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
                if dis.CtlID == u32::from(ID_KEYCAST_PREVIEW) {
                    // SAFETY: `dis.hDC` and `dis.rcItem` belong to the active owner-drawn STATIC item.
                    unsafe {
                        draw_keycast_preview_item(&st, dis.hDC, dis.rcItem);
                    }
                    return LRESULT(1);
                }
            }
        }
        WM_SIZE => {
            if let Ok(mut st) = rc.try_borrow_mut() {
                sync_settings_scroll_and_layout(hwnd, &mut st);
            }
            return LRESULT(0);
        }
        WM_VSCROLL => {
            if let Ok(mut st) = rc.try_borrow_mut() {
                let mut client = RECT::default();
                // SAFETY: Reading Settings window client rect for scroll step computation.
                unsafe {
                    let _ = GetClientRect(hwnd, &mut client);
                }
                let viewport_h = (client.bottom - client.top).max(1);
                let content_h = scale_dpi(SETTINGS_CLIENT_H_DIP, st.dpi);
                let (_, max_scroll, _) =
                    compute_vertical_scroll_state(content_h, viewport_h, st.scroll_y);
                let line_step = scale_dpi(28, st.dpi).max(16);
                let page_step = (viewport_h - line_step).max(line_step);
                let cmd = SCROLLBAR_COMMAND((wparam.0 & 0xFFFF) as i32);
                let thumb = ((wparam.0 >> 16) & 0xFFFF) as i32;
                st.scroll_y = match cmd {
                    SB_LINEUP => st.scroll_y - line_step,
                    SB_LINEDOWN => st.scroll_y + line_step,
                    SB_PAGEUP => st.scroll_y - page_step,
                    SB_PAGEDOWN => st.scroll_y + page_step,
                    SB_TOP => 0,
                    SB_BOTTOM => max_scroll,
                    SB_THUMBTRACK | SB_THUMBPOSITION => thumb,
                    _ => st.scroll_y,
                };
                sync_settings_scroll_and_layout(hwnd, &mut st);
            }
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            if let Ok(mut st) = rc.try_borrow_mut() {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
                let line_step = scale_dpi(28, st.dpi).max(16);
                let wheel = WHEEL_DELTA as i32;
                st.scroll_y -= (delta * line_step * 3) / wheel;
                sync_settings_scroll_and_layout(hwnd, &mut st);
            }
            return LRESULT(0);
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam.0 & 0xFFFF) as u32;
            if lparam.0 != 0 {
                // SAFETY: Repositioning Settings window to OS-suggested DPI rect clamped to monitor work area.
                unsafe {
                    let rect = &*(lparam.0 as *const RECT);
                    let raw_w = (rect.right - rect.left).max(400);
                    let raw_h = (rect.bottom - rect.top).max(320);
                    let (rx, ry, cw, ch) = if let Some(work_rect) = monitor_work_rect_for_hwnd(hwnd)
                    {
                        compute_settings_window_bounds(raw_w, raw_h, work_rect)
                    } else {
                        (rect.left, rect.top, raw_w, raw_h)
                    };
                    let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), rx, ry, cw, ch, SWP_NOACTIVATE);
                }
            }
            apply_dpi_rescale(hwnd, new_dpi);
            return LRESULT(0);
        }
        WM_APP_CAPTURE_DISARMED => {
            if let Ok(mut st) = rc.try_borrow_mut()
                && st.capture_armed
            {
                st.capture_armed = false;
                refresh_shortcuts_list_and_capture(&mut st);
            }
            return LRESULT(0);
        }
        WM_APP_HOTKEY_CAPTURED => {
            if let Ok(mut st) = rc.try_borrow_mut() {
                handle_captured_key(&mut st, wparam.0 as u32, lparam.0 != 0);
            }
            return LRESULT(0);
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as u16;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            match id {
                ID_LIST_SHORTCUTS if code == LBN_SELCHANGE => {
                    if let Ok(mut st) = rc.try_borrow_mut()
                        && let Some((list_hwnd, capture_box)) = st
                            .controls
                            .as_ref()
                            .map(|c| (c.list_shortcuts, c.capture_box))
                    {
                        // SAFETY: Querying currently selected shortcut index from Win32 ListBox.
                        let sel = unsafe { SendMessageW(list_hwnd, LB_GETCURSEL, None, None).0 };
                        if sel >= 0 && (sel as usize) < Action::ALL_CONFIGURABLE.len() {
                            st.selected_action_idx = sel as usize;
                            st.capture_armed = false;
                            let action = Action::ALL_CONFIGURABLE[st.selected_action_idx];
                            let prof = current_resolved_profile(&st);
                            let txt = prof.binding_label(action).unwrap_or_else(|| "-".to_owned());
                            let theme = st.colors.theme;
                            set_capture_box_state(capture_box, false, txt, theme);
                        }
                    }
                }
                ID_CMB_KEYCAST_STYLE
                | ID_CMB_KEYCAST_POS
                | ID_CMB_KEYCAST_SIZE
                | ID_CMB_KEYCAST_DURATION
                | ID_CMB_KC_OPACITY
                | ID_CMB_KC_MAX
                    if code == CBN_SELCHANGE =>
                {
                    if let Ok(mut st) = rc.try_borrow_mut() {
                        sync_draft_from_controls(&mut st);
                        if let Some(pv) = st.controls.as_ref().map(|c| c.keycast_preview) {
                            // SAFETY: Invalidating owner-drawn preview child control.
                            unsafe {
                                let _ = InvalidateRect(Some(pv), None, false);
                            }
                        }
                    }
                }
                ID_CHK_KEYCAST_SYMBOLS
                | ID_CHK_KEYCAST_LABELS
                | ID_CHK_KEYCAST_MOUSE
                | ID_CHK_KEYCAST
                    if code == BN_CLICKED =>
                {
                    if let Ok(mut st) = rc.try_borrow_mut() {
                        sync_draft_from_controls(&mut st);
                        if let Some(pv) = st.controls.as_ref().map(|c| c.keycast_preview) {
                            // SAFETY: Invalidating owner-drawn preview child control.
                            unsafe {
                                let _ = InvalidateRect(Some(pv), None, false);
                            }
                        }
                    }
                }
                ID_CMB_LAYOUT if code == CBN_SELCHANGE => {
                    if let Ok(mut st) = rc.try_borrow_mut() {
                        sync_draft_from_controls(&mut st);
                        st.capture_armed = false;
                        let mut removed_any = false;
                        for _ in 0..Action::ALL_CONFIGURABLE.len() {
                            if let Err(HotkeyError::AltGrCollision { action }) =
                                st.draft_cfg.hotkeys.resolve_profile()
                            {
                                st.draft_cfg.hotkeys.overrides.remove(&action);
                                removed_any = true;
                            } else {
                                break;
                            }
                        }
                        if removed_any {
                            st.status_text = tr(st.locale, UiKey::SettingsErrAltGr).to_owned();
                            st.status_is_error = true;
                        } else {
                            st.status_text.clear();
                            st.status_is_error = false;
                        }
                        refresh_shortcuts_list_and_capture(&mut st);
                    }
                }
                ID_BTN_CAPTURE if code == BN_CLICKED => {
                    let cap_hwnd = if let Ok(mut st) = rc.try_borrow_mut() {
                        st.capture_armed = true;
                        st.status_text.clear();
                        st.status_is_error = false;
                        refresh_shortcuts_list_and_capture(&mut st);
                        st.controls.as_ref().map(|c| c.capture_box)
                    } else {
                        None
                    };
                    if let Some(ch) = cap_hwnd {
                        // SAFETY: Focusing custom hotkey capture box outside `RefCell` borrow.
                        unsafe {
                            let _ = SetFocus(Some(ch));
                        }
                    }
                }
                ID_BTN_RESET_ACTION if code == BN_CLICKED => {
                    if let Ok(mut st) = rc.try_borrow_mut() {
                        let action = Action::ALL_CONFIGURABLE
                            .get(st.selected_action_idx)
                            .copied()
                            .unwrap_or(Action::ToggleOverlay);
                        st.draft_cfg.hotkeys.overrides.remove(&action);
                        st.capture_armed = false;
                        let def_label = HotkeyProfile::default_for(st.draft_cfg.hotkeys.layout)
                            .binding_label(action)
                            .unwrap_or_else(|| "-".to_owned());
                        st.status_text =
                            format!("{} -> {}", action_label(st.locale, action), def_label);
                        st.status_is_error = false;
                        refresh_shortcuts_list_and_capture(&mut st);
                    }
                }
                ID_BTN_RESET_ALL_SHORTCUTS if code == BN_CLICKED => {
                    if let Ok(mut st) = rc.try_borrow_mut() {
                        st.draft_cfg.hotkeys.overrides.clear();
                        st.capture_armed = false;
                        st.status_text =
                            tr(st.locale, UiKey::SettingsResetAllShortcutsBtn).to_owned();
                        st.status_is_error = false;
                        refresh_shortcuts_list_and_capture(&mut st);
                    }
                }
                ID_BTN_RESET_TOOLBAR if code == BN_CLICKED => {
                    if let Ok(mut st) = rc.try_borrow_mut() {
                        st.reset_toolbar_pending = true;
                        st.status_text = tr(st.locale, UiKey::SettingsResetToolbarBtn).to_owned();
                        st.status_is_error = false;
                        refresh_shortcuts_list_and_capture(&mut st);
                    }
                }
                ID_BTN_ACTIVATE if code == BN_CLICKED => {
                    let token = read_clipboard_unicode_text().unwrap_or_default();
                    if let Ok(mut st) = rc.try_borrow_mut() {
                        activate_from_settings(&mut st, &token, EMBEDDED_LICENSE_PUBKEY_HEX);
                    }
                }
                ID_BTN_APPLY_SAVE if code == BN_CLICKED => {
                    if let Ok(mut st) = rc.try_borrow_mut() {
                        apply_and_save_settings(&mut st);
                    }
                }
                ID_DIALOG_OK => {
                    if let Ok(mut st) = rc.try_borrow_mut()
                        && !st.capture_armed
                    {
                        apply_and_save_settings(&mut st);
                    }
                }
                ID_BTN_CLOSE if code == BN_CLICKED => {
                    // SAFETY: Closing Settings window cleanly when Close button clicked.
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                }
                ID_DIALOG_CANCEL => {
                    let close = rc.try_borrow().is_ok_and(|st| !st.capture_armed);
                    if close {
                        // SAFETY: Closing Settings window cleanly when Escape pressed outside hotkey capture.
                        unsafe {
                            let _ = DestroyWindow(hwnd);
                        }
                    }
                }
                _ => {}
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            let _ = LIVE_SETTINGS_HWND.compare_exchange(
                hwnd.0 as isize,
                0,
                Ordering::AcqRel,
                Ordering::Acquire,
            );
            let ov = rc.try_borrow().ok().map(|st| st.overlay_hwnd);
            if let Some(ov_hwnd) = ov {
                // SAFETY: Notifying overlay HWND that Settings window was closed (with closed HWND ID).
                unsafe {
                    if IsWindow(Some(ov_hwnd)).as_bool() {
                        let _ = PostMessageW(
                            Some(ov_hwnd),
                            WM_APP_SETTINGS_CLOSED,
                            WPARAM(hwnd.0 as usize),
                            LPARAM(0),
                        );
                    }
                }
            }
            return LRESULT(0);
        }
        _ => {}
    }

    // SAFETY: Default window processing for unhandled Win32 messages.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::super::overlay::keycode_to_vk;
    use super::*;
    use capink_core::ToolKind;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MSG, PM_REMOVE, PeekMessageW};

    struct TempCfgDir(PathBuf);

    impl TempCfgDir {
        fn new() -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "capink_settings_test_{ts}_{}",
                SEQ.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempCfgDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn settings_window_clamps_to_work_area_and_scrolls_bottom_actions_into_view() {
        // (label, dpi, work_rect (wx, wy, ww, wh), chrome_w, chrome_h)
        let cases = [
            ("1366x768@96DPI", 96u32, (0, 0, 1366u32, 720u32), 16, 39),
            ("1920x1080@144DPI", 144u32, (0, 0, 1920u32, 1008u32), 24, 58),
            ("1920x1080@168DPI", 168u32, (0, 0, 1920u32, 1008u32), 28, 68),
        ];

        for (label, dpi, work_rect, chrome_w, chrome_h) in cases {
            let (_wx, wy, ww, wh) = work_rect;
            let content_w = scale_dpi(SETTINGS_CLIENT_W_DIP, dpi);
            let content_h = scale_dpi(SETTINGS_CLIENT_H_DIP, dpi);
            let desired_w = content_w + chrome_w;
            let desired_h = content_h + chrome_h;

            let (x, y, win_w, win_h) =
                compute_settings_window_bounds(desired_w, desired_h, work_rect);
            assert!(x >= work_rect.0, "{label}: x={x} < wx");
            assert!(y >= wy, "{label}: y={y} < wy");
            assert!(
                x + win_w <= work_rect.0 + ww as i32,
                "{label}: right edge exceeds work area"
            );
            assert!(
                y + win_h <= wy + wh as i32,
                "{label}: bottom edge {bottom} exceeds work area {limit}",
                bottom = y + win_h,
                limit = wy + wh as i32
            );

            let viewport_h = (win_h - chrome_h).max(1);
            let (_needs_scroll, max_scroll, pos) =
                compute_vertical_scroll_state(content_h, viewport_h, i32::MAX);
            assert_eq!(pos, max_scroll, "{label}: clamp to max_scroll");

            for (name, rect) in [
                ("lbl_status", layout_rect::LBL_STATUS),
                ("btn_apply_save", layout_rect::BTN_APPLY_SAVE),
                ("btn_close", layout_rect::BTN_CLOSE),
            ] {
                let top = scale_dpi(rect[1], dpi) - max_scroll;
                let bottom = top + scale_dpi(rect[3], dpi);
                assert!(
                    top >= 0 && bottom <= viewport_h,
                    "{label}: {name} [{top}..{bottom}] unreachable in viewport 0..{viewport_h} (max_scroll={max_scroll})"
                );
            }
        }
    }

    #[test]
    fn settings_error_text_and_hotkey_capture_meet_wcag_aa_contrast() {
        use capink_render::wcag_contrast_ratio;

        fn colorref_rgb(color: COLORREF) -> ColorRgba {
            ColorRgba::new(
                (color.0 & 0xFF) as u8,
                ((color.0 >> 8) & 0xFF) as u8,
                ((color.0 >> 16) & 0xFF) as u8,
                255,
            )
        }

        for theme in [
            ResolvedTheme::Light,
            ResolvedTheme::Dark,
            ResolvedTheme::HighContrast,
        ] {
            let (bg, _input_bg, _text, _accent, _divider, error_fg) = settings_theme_colors(theme);
            let error_ratio = wcag_contrast_ratio(colorref_rgb(error_fg), colorref_rgb(bg));
            assert!(
                error_ratio >= 4.5,
                "{theme:?} Settings error text contrast {error_ratio:.2} < 4.5"
            );

            for armed in [false, true] {
                let (box_bg, border, fg) = capture_box_colors(armed, theme);
                let border_on_fill =
                    wcag_contrast_ratio(colorref_rgb(border), colorref_rgb(box_bg));
                assert!(
                    border_on_fill >= 3.0,
                    "{theme:?} armed={armed} capture border on fill contrast {border_on_fill:.2} < 3.0"
                );
                let border_on_dialog = wcag_contrast_ratio(colorref_rgb(border), colorref_rgb(bg));
                assert!(
                    border_on_dialog >= 3.0,
                    "{theme:?} armed={armed} capture border on dialog contrast {border_on_dialog:.2} < 3.0"
                );
                let text_ratio = wcag_contrast_ratio(colorref_rgb(fg), colorref_rgb(box_bg));
                assert!(
                    text_ratio >= 4.5,
                    "{theme:?} armed={armed} capture text contrast {text_ratio:.2} < 4.5"
                );
            }
        }

        // HighContrast must use the Windows high-contrast white-on-black scheme, not dark palette.
        let (hc_bg, _, _, _, _, hc_error) = settings_theme_colors(ResolvedTheme::HighContrast);
        assert_eq!(hc_bg.0, 0x00000000);
        assert_eq!(hc_error.0, 0x00FFFFFF);
        let (hc_box_bg, hc_border, _) = capture_box_colors(false, ResolvedTheme::HighContrast);
        assert_eq!(hc_box_bg.0, 0x00000000);
        assert_eq!(hc_border.0, 0x00FFFFFF);
    }

    #[test]
    fn settings_colors_match_toolbar_palette_without_colorref_literals() {
        for theme in [
            ResolvedTheme::Light,
            ResolvedTheme::Dark,
            ResolvedTheme::HighContrast,
        ] {
            let p = capink_core::ToolbarPalette::for_theme(theme);
            let (bg, input_bg, text, accent, divider, error_fg) = settings_theme_colors(theme);
            assert_eq!(bg, to_colorref(p.settings_bg));
            assert_eq!(input_bg, to_colorref(p.settings_input_bg));
            assert_eq!(text, to_colorref(p.settings_text));
            assert_eq!(accent, to_colorref(p.settings_accent));
            assert_eq!(divider, to_colorref(p.settings_divider));
            assert_eq!(error_fg, to_colorref(p.settings_error_fg));

            assert_eq!(
                capture_box_colors(true, theme),
                (
                    to_colorref(p.capture_armed_bg),
                    to_colorref(p.capture_armed_border),
                    to_colorref(p.capture_armed_fg),
                )
            );
            assert_eq!(
                capture_box_colors(false, theme),
                (
                    to_colorref(p.capture_unarmed_bg),
                    to_colorref(p.capture_unarmed_border),
                    to_colorref(p.capture_unarmed_fg),
                )
            );
        }

        let src = include_str!("settings.rs");
        let pre_tests = src
            .split("#[cfg(test)]")
            .next()
            .expect("settings.rs test module marker");
        assert!(
            !pre_tests.contains("COLORREF(0x"),
            "settings.rs must not contain raw COLORREF(0x...) literals outside tests"
        );
    }

    #[test]
    fn settings_layout_rects_have_zero_overlap() {
        let rects = settings_control_layout_rects();
        assert!(rects.len() >= 80);
        for dpi in [96u32, 120, 144] {
            let max_w = scale_dpi(SETTINGS_CLIENT_W_DIP, dpi);
            let max_h = scale_dpi(SETTINGS_CLIENT_H_DIP, dpi);
            let scaled: Vec<(&'static str, i32, i32, i32, i32)> = rects
                .iter()
                .map(|&(name, r)| {
                    let x0 = scale_dpi(r[0], dpi);
                    let y0 = scale_dpi(r[1], dpi);
                    let x1 = scale_dpi(r[0] + r[2], dpi);
                    let y1 = scale_dpi(r[1] + r[3], dpi);
                    assert!(
                        x0 >= 0 && y0 >= 0,
                        "{name} has negative origin at {dpi} DPI"
                    );
                    assert!(
                        x1 <= max_w && y1 <= max_h,
                        "{name} ({x1},{y1}) exceeds {max_w}x{max_h} at {dpi} DPI"
                    );
                    (name, x0, y0, x1, y1)
                })
                .collect();
            for i in 0..scaled.len() {
                let (n_a, ax0, ay0, ax1, ay1) = scaled[i];
                for &(n_b, bx0, by0, bx1, by1) in &scaled[i + 1..] {
                    let overlap_x = ax0 < bx1 && ax1 > bx0;
                    let overlap_y = ay0 < by1 && ay1 > by0;
                    assert!(
                        !(overlap_x && overlap_y),
                        "Overlap at {dpi} DPI between {n_a} [{ax0},{ay0},{ax1},{ay1}] and {n_b} [{bx0},{by0},{bx1},{by1}]"
                    );
                }
            }
        }
    }

    /// Every text the status line can show, with the two longest action names at once.
    fn status_messages(loc: Locale) -> Vec<String> {
        let mut out: Vec<String> = [
            UiKey::SettingsSavedOk,
            UiKey::SettingsErrApplyNotifyFailed,
            UiKey::SettingsActivateFailed,
            UiKey::SettingsErrInvalidKey,
            UiKey::SettingsErrAltGr,
            UiKey::SettingsResetAllShortcutsBtn,
            UiKey::SettingsResetToolbarBtn,
        ]
        .into_iter()
        .map(|key| tr(loc, key).to_owned())
        .collect();
        for badge in [
            AccountLicenseBadge::OssManual,
            AccountLicenseBadge::ProAutoUpdate,
            AccountLicenseBadge::ProGrace,
            AccountLicenseBadge::Invalid,
        ] {
            out.push(account_badge_label(loc, badge).to_owned());
        }
        for &first in Action::ALL_CONFIGURABLE {
            let name = action_label(loc, first);
            out.push(format!("{name} -> Ctrl+Alt+Shift+Win+PageDown"));
            for &second in Action::ALL_CONFIGURABLE {
                if first != second {
                    out.push(format!(
                        "{} {name} / {}",
                        tr(loc, UiKey::SettingsErrDuplicate),
                        action_label(loc, second)
                    ));
                }
            }
        }
        out
    }

    #[test]
    fn every_status_message_fits_the_status_line() {
        use windows::Win32::Graphics::Gdi::{
            CreateCompatibleDC, DT_CALCRECT, DT_EXPANDTABS, DT_WORDBREAK, DeleteDC,
        };
        let [_, _, width, height] = layout_rect::LBL_STATUS;
        for dpi in [96u32, 120, 144, 192] {
            let font = ui_font(scale_dpi(15, dpi), false).unwrap();
            // SAFETY: A memory DC used only to measure text with the dialog font.
            let hdc = unsafe { CreateCompatibleDC(None) };
            // SAFETY: Both handles are live until the deletes below.
            let previous = unsafe { SelectObject(hdc, HGDIOBJ(font.0)) };
            for loc in [Locale::En, Locale::Es] {
                for text in status_messages(loc) {
                    let mut wide: Vec<u16> = text.encode_utf16().collect();
                    let mut rect = RECT {
                        right: scale_dpi(width, dpi),
                        ..Default::default()
                    };
                    // SAFETY: DT_CALCRECT only writes the needed size into `rect`.
                    unsafe {
                        DrawTextW(
                            hdc,
                            &mut wide,
                            &mut rect,
                            DT_CALCRECT | DT_WORDBREAK | DT_EXPANDTABS,
                        );
                    }
                    assert!(
                        rect.right <= scale_dpi(width, dpi)
                            && rect.bottom <= scale_dpi(height, dpi),
                        "{dpi} DPI: {text:?} needs {}x{}",
                        rect.right,
                        rect.bottom
                    );
                }
            }
            // SAFETY: Restoring the DC and releasing what this loop created.
            unsafe {
                let _ = SelectObject(hdc, previous);
                let _ = DeleteDC(hdc);
                let _ = DeleteObject(HGDIOBJ(font.0));
            }
        }
    }

    #[test]
    fn vk_to_keycode_roundtrips_all_54_keycode_variants() {
        for &key in KeyCode::ALL {
            let vk = keycode_to_vk(key);
            assert_eq!(
                vk_to_keycode(vk),
                Some(key),
                "roundtrip failed for {key:?} (vk={vk:#x})"
            );
        }
        assert_eq!(vk_to_keycode(0), None);
    }

    #[test]
    fn a_license_activated_in_settings_survives_apply() {
        let _lock = super::super::WIN32_HWND_TEST_LOCK.lock();
        let tmp = TempCfgDir::new();
        let cfg_path = tmp.0.join("config.json");
        let seed = [53u8; 32];
        let pk_hex: String = capink_license::public_key_from_seed(&seed)
            .unwrap()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let payload = capink_license::LicensePayload {
            license_id: "lic_settings".to_owned(),
            holder_hash: "sha256:test".to_owned(),
            product: "capink".to_owned(),
            tier: capink_license::LicenseTier::Personal,
            channels: vec![capink_license::LicenseChannel::StripeWeb],
            issued_at_unix: 1_750_000_000,
            expires_at_unix: None,
            offline_grace_days: 14,
        };
        let token = capink_license::sign_token(&payload, &seed).unwrap();
        let handle = create_settings_window(
            HWND::default(),
            MonitorRect::new(capink_core::MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap(),
            AppConfig::default(),
            false,
            StrokeStyleKind::Solid,
            Locale::En,
            Some(cfg_path.clone()),
            Arc::new(Mutex::new(None)),
            false,
        )
        .expect("create_settings_window hidden must succeed");

        // SAFETY: Querying test window GWLP_USERDATA on the creating thread before destroying HWND.
        unsafe {
            let ptr =
                GetWindowLongPtrW(handle.hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
            {
                let mut st = (*ptr).borrow_mut();
                activate_from_settings(&mut st, "not a token", Some(&pk_hex));
                assert!(st.status_is_error);
                assert!(!cfg_path.exists());

                activate_from_settings(&mut st, &token, Some(&pk_hex));
                assert!(!st.status_is_error, "{}", st.status_text);
                // A draft that never saw the license must not erase it.
                st.draft_cfg.account = Default::default();
                apply_and_save_settings(&mut st);
            }
            let _ = DestroyWindow(handle.hwnd);
        }
        let saved = AppConfig::load_with_pending(&cfg_path);
        assert!(!saved.account.license_token.is_empty());
        assert!(!std::fs::read_to_string(&cfg_path).unwrap().contains(&token));
    }

    #[test]
    fn hidden_settings_window_edits_shape_fill_shortcuts_and_persists_safely() {
        let _lock = super::super::WIN32_HWND_TEST_LOCK.lock();
        let tmp = TempCfgDir::new();
        let cfg_path = tmp.0.join("config.json");
        let cfg = AppConfig::default();
        let pending = Arc::new(Mutex::new(None));

        let handle = create_settings_window(
            HWND::default(),
            MonitorRect::new(capink_core::MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap(),
            cfg,
            false,
            StrokeStyleKind::Solid,
            Locale::Es,
            Some(cfg_path.clone()),
            Arc::clone(&pending),
            false,
        )
        .expect("create_settings_window hidden must succeed");

        // Verify state stored cleanly and initial listbox/shape fill values
        // SAFETY: Querying test window GWLP_USERDATA on the creating thread before destroying HWND.
        unsafe {
            assert!(IsWindow(Some(handle.hwnd)).as_bool());
            let ptr =
                GetWindowLongPtrW(handle.hwnd, GWLP_USERDATA) as *const RefCell<SettingsState>;
            assert!(!ptr.is_null());
            {
                let mut st = (*ptr).borrow_mut();
                let ctrl = st.controls.as_ref().unwrap();
                assert_eq!(
                    SendMessageW(ctrl.chk_shape_fill, BM_GETCHECK, None, None).0 as u32,
                    BST_UNCHECKED.0
                );
                assert_eq!(
                    SendMessageW(ctrl.cmb_cam_size, CB_GETCURSEL, None, None).0,
                    1,
                    "default 220px camera bubble must select Medium"
                );

                // Toggle Shape Fill ON and stroke style Dashed in UI controls
                let _ = SendMessageW(
                    ctrl.chk_shape_fill,
                    BM_SETCHECK,
                    Some(WPARAM(BST_CHECKED.0 as usize)),
                    None,
                );
                let _ = SendMessageW(
                    ctrl.chk_cursor_halo,
                    BM_SETCHECK,
                    Some(WPARAM(BST_CHECKED.0 as usize)),
                    None,
                );
                let _ = SendMessageW(
                    ctrl.chk_keycast,
                    BM_SETCHECK,
                    Some(WPARAM(BST_UNCHECKED.0 as usize)),
                    None,
                );
                let _ = SendMessageW(
                    ctrl.chk_camera_mirror,
                    BM_SETCHECK,
                    Some(WPARAM(BST_UNCHECKED.0 as usize)),
                    None,
                );
                let _ = SendMessageW(ctrl.cmb_stroke_style, CB_SETCURSEL, Some(WPARAM(1)), None);
                let _ = SendMessageW(ctrl.cmb_keycast_style, CB_SETCURSEL, Some(WPARAM(2)), None); // LightCard
                let _ = SendMessageW(ctrl.cmb_keycast_pos, CB_SETCURSEL, Some(WPARAM(4)), None); // TopLeft
                let _ = SendMessageW(ctrl.cmb_keycast_size, CB_SETCURSEL, Some(WPARAM(2)), None); // 125%
                let _ = SendMessageW(
                    ctrl.cmb_keycast_duration,
                    CB_SETCURSEL,
                    Some(WPARAM(2)),
                    None,
                ); // 2500ms
                let _ = SendMessageW(
                    ctrl.chk_keycast_symbols,
                    BM_SETCHECK,
                    Some(WPARAM(BST_CHECKED.0 as usize)),
                    None,
                );
                let _ = SendMessageW(
                    ctrl.chk_keycast_labels,
                    BM_SETCHECK,
                    Some(WPARAM(BST_UNCHECKED.0 as usize)),
                    None,
                );
                let _ = SendMessageW(ctrl.cmb_layout, CB_SETCURSEL, Some(WPARAM(1)), None); // LatamEs
                let _ = SendMessageW(ctrl.cmb_board_color, CB_SETCURSEL, Some(WPARAM(1)), None); // Navy
                let _ = SendMessageW(ctrl.cmb_cam_size, CB_SETCURSEL, Some(WPARAM(3)), None); // XL 380 px

                // Reject duplicate shortcut cleanly
                let existing_rect = HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::R);
                let dup_err =
                    try_assign_shortcut(&mut st, Action::SelectTool(ToolKind::Pen), existing_rect)
                        .unwrap_err();
                assert!(dup_err.contains(tr(Locale::Es, UiKey::SettingsErrDuplicate)));

                // Sync LatamEs layout & reject Ctrl+Alt (AltGr collision)
                sync_draft_from_controls(&mut st);
                assert_eq!(st.draft_cfg.camera.size_dip, 380.0);
                assert_eq!(
                    st.draft_cfg.canvas.custom_board_color,
                    BOARD_COLOR_PRESETS[1]
                );
                let altgr_err = try_assign_shortcut(
                    &mut st,
                    Action::SelectTool(ToolKind::Pen),
                    HotkeyBinding::new(
                        Modifiers {
                            ctrl: true,
                            alt: true,
                            ..Modifiers::default()
                        },
                        KeyCode::Q,
                    ),
                )
                .unwrap_err();
                assert_eq!(altgr_err, tr(Locale::Es, UiKey::SettingsErrAltGr));

                // Assign valid custom shortcut & arm/cancel Escape capture
                assert!(
                    try_assign_shortcut(
                        &mut st,
                        Action::SelectTool(ToolKind::Pen),
                        HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::Q),
                    )
                    .is_ok()
                );
                st.capture_armed = true;
                handle_captured_key(&mut st, u32::from(VK_ESCAPE.0), false);
                assert!(!st.capture_armed);

                // Reset Toolbar + Apply & Save. The harness overlay HWND is
                // null, so the apply notification cannot land: the save must
                // report the notify failure (not "saved") while the update
                // stays queued in pending_apply for the next Apply (#121).
                st.reset_toolbar_pending = true;
                apply_and_save_settings(&mut st);
                assert!(st.status_is_error);
                assert_eq!(
                    st.status_text,
                    tr(Locale::Es, UiKey::SettingsErrApplyNotifyFailed)
                );
                assert!(st.reset_toolbar_pending);

                // Retry with still-null overlay HWND: must keep reporting
                // the failure and keep reset_toolbar queued for the overlay.
                apply_and_save_settings(&mut st);
                assert!(st.status_is_error);
                assert!(st.reset_toolbar_pending);
            }

            let queued = pending
                .lock()
                .take()
                .expect("pending_apply must contain saved PendingSettingsUpdate");
            assert!(queued.shape_filled);
            assert_eq!(queued.stroke_style, StrokeStyleKind::Dashed);
            assert!(queued.reset_toolbar);
            assert_eq!(
                queued
                    .app_config
                    .hotkeys
                    .overrides
                    .get(&Action::SelectTool(ToolKind::Pen)),
                Some(&HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::Q))
            );

            AppConfig::flush_pending_config_updates();
            let reloaded = AppConfig::load_or_default(&cfg_path);
            assert!(reloaded.tools.shape_filled_default);
            assert_eq!(reloaded.tools.default_stroke_style, StrokeStyleKind::Dashed);
            assert_eq!(reloaded.hotkeys.layout, KeyboardLayout::LatamEs);
            assert!(reloaded.canvas.cursor_highlight.enabled);
            assert!(!reloaded.canvas.keycast.enabled);
            assert_eq!(reloaded.canvas.keycast.style, KeyCastStyle::LightCard);
            assert_eq!(reloaded.canvas.keycast.position, KeyCastPosition::TopLeft);
            assert_eq!(reloaded.canvas.keycast.scale_pct, 125);
            assert_eq!(reloaded.canvas.keycast.duration_ms, 2_500);
            assert!(reloaded.canvas.keycast.compact_symbols);
            assert!(!reloaded.canvas.keycast.show_action_label);
            assert!(!reloaded.camera.mirror);

            let _ = DestroyWindow(handle.hwnd);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = DispatchMessageW(&msg);
            }
            assert!(!IsWindow(Some(handle.hwnd)).as_bool());
        }
    }
}
