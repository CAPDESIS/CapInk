use super::toolbar::{ResolvedTheme, resolve_theme_from_config};
use crate::PlatformError;
use capink_core::StrokeStyleKind;
use capink_core::config::{AppConfig, ToolbarConfig, ToolbarTheme};
use capink_core::hardware::{PerformanceProfile, TARGET_FPS_AUTO, TARGET_FPS_UNCAPPED};
use capink_core::hotkeys::{
    Action, HotkeyBinding, HotkeyError, HotkeyProfile, KeyCode, KeyboardLayout, Modifiers,
};
use capink_core::i18n::{LanguageSetting, Locale, UiKey, action_label, tr};
use parking_lot::Mutex;
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWINDOWATTRIBUTE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW,
    EndPaint, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, FillRect, FrameRect, HBRUSH, HDC, HFONT,
    HGDIOBJ, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SelectObject, SetBkColor, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{BST_CHECKED, BST_UNCHECKED};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, VK_CONTROL, VK_ESCAPE, VK_F1, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7,
    VK_F8, VK_F9, VK_F10, VK_F11, VK_F12, VK_LWIN, VK_MENU, VK_NEXT, VK_OEM_4, VK_OEM_6, VK_PRIOR,
    VK_RMENU, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BN_CLICKED, BS_AUTOCHECKBOX, BS_GROUPBOX, BS_PUSHBUTTON,
    CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBN_SELCHANGE, CBS_DROPDOWNLIST, CREATESTRUCTW,
    CreateWindowExW, DLGC_WANTALLKEYS, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetClientRect,
    GetWindowLongPtrW, HMENU, HWND_TOP, IDC_ARROW, IsWindow, LB_ADDSTRING, LB_GETCURSEL,
    LB_RESETCONTENT, LB_SETCURSEL, LBN_SELCHANGE, LBS_NOINTEGRALHEIGHT, LBS_NOTIFY, LoadCursorW,
    LoadIconW, PostMessageW, RegisterClassW, SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_COMMAND, WM_CREATE,
    WM_CTLCOLORBTN, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY, WM_ERASEBKGND,
    WM_GETDLGCODE, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_NCDESTROY, WM_PAINT, WM_SETFOCUS,
    WM_SETFONT, WM_SYSKEYDOWN, WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN,
    WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};
use windows::core::{PCWSTR, w};

/// Custom window messages posted from the Settings & Shortcuts window back to `overlay_hwnd`.
pub(crate) const WM_APP_SETTINGS_APPLIED: u32 = WM_APP + 20;
pub(crate) const WM_APP_SETTINGS_CLOSED: u32 = WM_APP + 21;

/// Internal message posted from `"CapInkHotkeyCapture"` child control when a valid or cancel key arrives.
const WM_APP_HOTKEY_CAPTURED: u32 = WM_APP + 22;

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

const ID_CMB_LAYOUT: u16 = 201;
const ID_CHK_GLOBAL_HOTKEYS: u16 = 202;
const ID_LIST_SHORTCUTS: u16 = 203;
const ID_CAPTURE_BOX: u16 = 204;
const ID_BTN_CAPTURE: u16 = 205;
const ID_BTN_RESET_ACTION: u16 = 206;
const ID_BTN_RESET_ALL_SHORTCUTS: u16 = 207;

const ID_BTN_APPLY_SAVE: u16 = 301;
const ID_BTN_CLOSE: u16 = 302;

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
    pub(crate) fn open_or_focus(
        overlay_hwnd: HWND,
        current_cfg: AppConfig,
        shape_filled: bool,
        stroke_style: StrokeStyleKind,
        locale: Locale,
        config_path: Option<PathBuf>,
        pending_apply: Arc<Mutex<Option<PendingSettingsUpdate>>>,
    ) -> Result<Self, PlatformError> {
        create_settings_window(
            overlay_hwnd,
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
        // SAFETY: Focusing and showing the existing live Settings window HWND.
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
                let _ = ShowWindow(self.hwnd, SW_SHOW);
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
    bg_brush: HBRUSH,
    input_brush: HBRUSH,
    dark_mode: bool,
}

impl SettingsColors {
    fn for_theme(resolved: ResolvedTheme) -> Self {
        let (bg, input_bg, text, accent, dark_mode) = match resolved {
            ResolvedTheme::Light => (
                COLORREF(0x00F9F5F1),
                COLORREF(0x00FFFFFF),
                COLORREF(0x002A170F),
                COLORREF(0x00EB6325),
                false,
            ),
            ResolvedTheme::HighContrast => (
                COLORREF(0x00000000),
                COLORREF(0x00000000),
                COLORREF(0x00FFFFFF),
                COLORREF(0x0000FFFF),
                true,
            ),
            ResolvedTheme::Dark => (
                COLORREF(0x001D1410),
                COLORREF(0x002B1E18),
                COLORREF(0x00FCF8F5),
                COLORREF(0x00FF7C4F),
                true,
            ),
        };
        // SAFETY: Creating solid GDI brushes owned by `SettingsState` and freed on `Drop`.
        let (bg_brush, input_brush) = unsafe { (CreateSolidBrush(bg), CreateSolidBrush(input_bg)) };
        Self {
            bg,
            input_bg,
            text,
            accent,
            bg_brush,
            input_brush,
            dark_mode,
        }
    }
}

impl Drop for SettingsColors {
    fn drop(&mut self) {
        // SAFETY: Releasing GDI brushes created in `SettingsColors::for_theme`.
        unsafe {
            let _ = DeleteObject(HGDIOBJ(self.bg_brush.0));
            let _ = DeleteObject(HGDIOBJ(self.input_brush.0));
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
    chk_hide_capture: HWND,
    chk_auto_hide: HWND,
    chk_cursor_ring: HWND,
    chk_ripples: HWND,
    chk_hud: HWND,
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
    selected_action_idx: usize,
    capture_armed: bool,
    status_text: String,
    status_is_error: bool,
    font_regular: Option<HFONT>,
    font_bold: Option<HFONT>,
    colors: SettingsColors,
    controls: Option<SettingsControls>,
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
    dark_mode: bool,
    font: Option<HFONT>,
}

#[inline]
fn to_wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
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
    format!("{label:<32}  {key}")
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
    let dark_mode = state.colors.dark_mode;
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
            dark_mode,
        );

        let w_status = to_wide_z(&status_text);
        let _ = SetWindowTextW(ctrl.lbl_status, PCWSTR(w_status.as_ptr()));
        let _ = InvalidateRect(Some(ctrl.lbl_status), None, true);
    }
}

fn set_capture_box_state(hwnd: HWND, armed: bool, text: String, dark_mode: bool) {
    // SAFETY: Reading custom control `GWLP_USERDATA` Box pointer created in `capture_wnd_proc`.
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut CaptureBoxState;
        if !ptr.is_null() {
            let st = &mut *ptr;
            st.armed = armed;
            st.text = text;
            st.dark_mode = dark_mode;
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

    let chk = |b: bool| -> usize {
        if b {
            BST_CHECKED.0 as usize
        } else {
            BST_UNCHECKED.0 as usize
        }
    };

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

        state.draft_cfg.toolbar.excluded_from_capture = is_checked(ctrl.chk_hide_capture);
        state.draft_cfg.toolbar.auto_hide_while_drawing = is_checked(ctrl.chk_auto_hide);
        state.draft_cfg.canvas.cursor_ring = is_checked(ctrl.chk_cursor_ring);
        state.draft_cfg.canvas.click_ripples = is_checked(ctrl.chk_ripples);
        state.draft_cfg.canvas.presenter_hud = is_checked(ctrl.chk_hud);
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
        let _ = state.draft_cfg.save_atomic(path);
    }

    *state.pending_apply.lock() = Some(PendingSettingsUpdate {
        app_config: state.draft_cfg.clone(),
        shape_filled: state.draft_shape_filled,
        stroke_style: state.draft_stroke_style,
        reset_toolbar: state.reset_toolbar_pending,
    });
    state.reset_toolbar_pending = false;
    state.status_text = tr(state.locale, UiKey::SettingsSavedOk).to_owned();
    state.status_is_error = false;
    refresh_shortcuts_list_and_capture(state);

    let ov = state.overlay_hwnd;
    // SAFETY: Notifying overlay HWND that validated settings are queued in `pending_apply`.
    unsafe {
        if IsWindow(Some(ov)).as_bool() {
            let _ = PostMessageW(Some(ov), WM_APP_SETTINGS_APPLIED, WPARAM(0), LPARAM(0));
        }
    }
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

fn build_settings_controls(hwnd: HWND, hinstance: HINSTANCE, st: &mut SettingsState) {
    let loc = st.locale;
    let reg = st.font_regular;
    let bold = st.font_bold;

    // Left panel (General, Canvas & Shapes)
    let _grp_gen = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsSectionGeneral),
        WINDOW_STYLE(BS_GROUPBOX as u32),
        Default::default(),
        14,
        12,
        290,
        462,
        0,
        bold,
    );

    let chk_shape_fill = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsShapeFillLabel),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        28,
        40,
        262,
        24,
        ID_CHK_SHAPE_FILL,
        reg,
    );

    let _lbl_border = create_child(
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsStrokeStyleLabel),
        Default::default(),
        Default::default(),
        28,
        74,
        118,
        20,
        0,
        reg,
    );
    let cmb_stroke_style = create_child(
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        150,
        70,
        140,
        120,
        ID_CMB_STROKE_STYLE,
        reg,
    );
    add_combo_items(
        cmb_stroke_style,
        &[
            tr(loc, UiKey::StrokeStyleSolid),
            tr(loc, UiKey::StrokeStyleDashed),
            tr(loc, UiKey::StrokeStyleDotted),
        ],
    );

    let _lbl_theme = create_child(
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::MenuTheme),
        Default::default(),
        Default::default(),
        28,
        108,
        118,
        20,
        0,
        reg,
    );
    let cmb_theme = create_child(
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        150,
        104,
        140,
        140,
        ID_CMB_THEME,
        reg,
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

    let _lbl_lang = create_child(
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::MenuLanguage),
        Default::default(),
        Default::default(),
        28,
        142,
        118,
        20,
        0,
        reg,
    );
    let cmb_lang = create_child(
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        150,
        138,
        140,
        120,
        ID_CMB_LANG,
        reg,
    );
    add_combo_items(
        cmb_lang,
        &[
            tr(loc, UiKey::LangSystem),
            tr(loc, UiKey::LangEnglish),
            tr(loc, UiKey::LangSpanish),
        ],
    );

    let _lbl_fps = create_child(
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::MenuRefreshRate),
        Default::default(),
        Default::default(),
        28,
        176,
        118,
        20,
        0,
        reg,
    );
    let cmb_fps = create_child(
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        150,
        172,
        140,
        180,
        ID_CMB_FPS,
        reg,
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

    let _lbl_prof = create_child(
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::MenuPerformanceProfile),
        Default::default(),
        Default::default(),
        28,
        210,
        118,
        20,
        0,
        reg,
    );
    let cmb_profile = create_child(
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        150,
        206,
        140,
        160,
        ID_CMB_PROFILE,
        reg,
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

    let chk_hide_capture = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuHideFromCaptureObs),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        28,
        244,
        262,
        24,
        ID_CHK_HIDE_CAPTURE,
        reg,
    );
    let chk_auto_hide = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuAutoHideDrawing),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        28,
        272,
        262,
        24,
        ID_CHK_AUTO_HIDE,
        reg,
    );
    let chk_cursor_ring = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuCursorRing),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        28,
        300,
        262,
        24,
        ID_CHK_CURSOR_RING,
        reg,
    );
    let chk_ripples = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuClickRipples),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        28,
        328,
        262,
        24,
        ID_CHK_RIPPLES,
        reg,
    );
    let chk_hud = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuPresenterHud),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        28,
        356,
        262,
        24,
        ID_CHK_HUD,
        reg,
    );
    let chk_autostart = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::MenuAutostart),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        28,
        384,
        262,
        24,
        ID_CHK_AUTOSTART,
        reg,
    );
    let _btn_reset_tb = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsResetToolbarBtn),
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP,
        Default::default(),
        28,
        424,
        262,
        30,
        ID_BTN_RESET_TOOLBAR,
        reg,
    );

    // Right panel (Shortcuts & Layout)
    let _grp_sc = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsSectionShortcuts),
        WINDOW_STYLE(BS_GROUPBOX as u32),
        Default::default(),
        316,
        12,
        410,
        462,
        0,
        bold,
    );

    let _lbl_layout = create_child(
        hinstance,
        hwnd,
        w!("STATIC"),
        tr(loc, UiKey::SettingsLayoutLabel),
        Default::default(),
        Default::default(),
        330,
        40,
        104,
        20,
        0,
        reg,
    );
    let cmb_layout = create_child(
        hinstance,
        hwnd,
        w!("COMBOBOX"),
        "",
        WINDOW_STYLE(CBS_DROPDOWNLIST as u32) | WS_VSCROLL | WS_TABSTOP,
        Default::default(),
        438,
        36,
        274,
        100,
        ID_CMB_LAYOUT,
        reg,
    );
    add_combo_items(
        cmb_layout,
        &[
            tr(loc, UiKey::SettingsLayoutUs),
            tr(loc, UiKey::SettingsLayoutLatam),
        ],
    );

    let chk_global_hotkeys = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsGlobalHotkeys),
        WINDOW_STYLE(BS_AUTOCHECKBOX as u32) | WS_TABSTOP,
        Default::default(),
        330,
        68,
        380,
        24,
        ID_CHK_GLOBAL_HOTKEYS,
        reg,
    );

    let list_shortcuts = create_child(
        hinstance,
        hwnd,
        w!("LISTBOX"),
        "",
        WINDOW_STYLE(LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32)
            | WS_BORDER
            | WS_VSCROLL
            | WS_TABSTOP,
        Default::default(),
        330,
        98,
        382,
        276,
        ID_LIST_SHORTCUTS,
        reg,
    );

    // SAFETY: Creating custom capture box child window registered in `ensure_capture_class_registered`.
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
            dark_mode: st.colors.dark_mode,
            font: reg,
        }));
        CreateWindowExW(
            Default::default(),
            cap_cls,
            w!(""),
            WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP,
            330,
            384,
            246,
            30,
            Some(hwnd),
            Some(HMENU(ID_CAPTURE_BOX as usize as *mut c_void)),
            Some(hinstance),
            Some((&mut box_st as *mut Option<Box<CaptureBoxState>>).cast()),
        )
        .unwrap_or_default()
    };

    let _btn_capture = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsCaptureBtn),
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP,
        Default::default(),
        584,
        384,
        128,
        30,
        ID_BTN_CAPTURE,
        reg,
    );
    let _btn_reset_action = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsResetActionBtn),
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP,
        Default::default(),
        330,
        424,
        186,
        30,
        ID_BTN_RESET_ACTION,
        reg,
    );
    let _btn_reset_all = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsResetAllShortcutsBtn),
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP,
        Default::default(),
        526,
        424,
        186,
        30,
        ID_BTN_RESET_ALL_SHORTCUTS,
        reg,
    );

    // Bottom status & Apply/Close actions
    let lbl_status = create_child(
        hinstance,
        hwnd,
        w!("STATIC"),
        "",
        Default::default(),
        Default::default(),
        16,
        490,
        452,
        24,
        0,
        reg,
    );
    let _btn_apply = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsApplySaveBtn),
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP,
        Default::default(),
        478,
        484,
        134,
        32,
        ID_BTN_APPLY_SAVE,
        bold,
    );
    let _btn_close = create_child(
        hinstance,
        hwnd,
        w!("BUTTON"),
        tr(loc, UiKey::SettingsCloseBtn),
        WINDOW_STYLE(BS_PUSHBUTTON as u32) | WS_TABSTOP,
        Default::default(),
        620,
        484,
        106,
        32,
        ID_BTN_CLOSE,
        reg,
    );

    st.controls = Some(SettingsControls {
        chk_shape_fill,
        cmb_stroke_style,
        cmb_theme,
        cmb_lang,
        cmb_fps,
        cmb_profile,
        chk_hide_capture,
        chk_auto_hide,
        chk_cursor_ring,
        chk_ripples,
        chk_hud,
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
    current_cfg: AppConfig,
    shape_filled: bool,
    stroke_style: StrokeStyleKind,
    locale: Locale,
    config_path: Option<PathBuf>,
    pending_apply: Arc<Mutex<Option<PendingSettingsUpdate>>>,
    show_visible: bool,
) -> Result<SettingsWindowHandle, PlatformError> {
    let resolved_theme = resolve_theme_from_config(
        current_cfg.toolbar.theme,
        current_cfg.accessibility.high_contrast,
    );
    let colors = SettingsColors::for_theme(resolved_theme);
    let mut init_state = Some(Rc::new(RefCell::new(SettingsState {
        overlay_hwnd,
        config_path,
        pending_apply,
        draft_cfg: current_cfg,
        draft_shape_filled: shape_filled,
        draft_stroke_style: stroke_style,
        reset_toolbar_pending: false,
        locale,
        selected_action_idx: 0,
        capture_armed: false,
        status_text: String::new(),
        status_is_error: false,
        font_regular: ui_font(15, false),
        font_bold: ui_font(15, true),
        colors,
        controls: None,
    })));

    // SAFETY: Creating native Win32 Settings window with `WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU`.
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
            | WS_CLIPCHILDREN
            | if show_visible {
                WS_VISIBLE
            } else {
                WINDOW_STYLE(0)
            };

        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            PCWSTR(title.as_ptr()),
            style,
            120,
            90,
            756,
            568,
            None,
            None,
            Some(hinstance.into()),
            Some((&mut init_state as *mut Option<Rc<RefCell<SettingsState>>>).cast()),
        )
        .map_err(|e| PlatformError::Os(e.to_string()))?;

        let dark_val: i32 = i32::from(resolved_theme != ResolvedTheme::Light);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark_val as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );

        if show_visible {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(hwnd, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
            let _ = SetForegroundWindow(hwnd);
        } else {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }

        Ok(SettingsWindowHandle { hwnd })
    }
}

unsafe extern "system" fn capture_box_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        // SAFETY: Initializing Box<CaptureBoxState> passed through `CREATESTRUCTW::lpCreateParams`.
        unsafe {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            let boxed = cs.lpCreateParams as *mut Option<Box<CaptureBoxState>>;
            if !boxed.is_null()
                && let Some(st) = (*boxed).take()
            {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(st) as isize);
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
        match msg {
            WM_GETDLGCODE => LRESULT(DLGC_WANTALLKEYS as isize),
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
            WM_SETFOCUS | WM_KILLFOCUS => {
                let _ = InvalidateRect(Some(hwnd), None, false);
                LRESULT(0)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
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
                    let (bg, border, fg) = if st.armed {
                        (
                            COLORREF(0x00442D1E),
                            COLORREF(0x00FF9466),
                            COLORREF(0x00FFFFFF),
                        )
                    } else if st.dark_mode {
                        (
                            COLORREF(0x0033241D),
                            COLORREF(0x006E594F),
                            COLORREF(0x00F8FAFC),
                        )
                    } else {
                        (
                            COLORREF(0x00FFFFFF),
                            COLORREF(0x00B8A89A),
                            COLORREF(0x001E293B),
                        )
                    };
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

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        // SAFETY: Initializing `Rc<RefCell<SettingsState>>` into `GWLP_USERDATA` and creating controls.
        unsafe {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            let init_ptr = cs.lpCreateParams as *mut Option<Rc<RefCell<SettingsState>>>;
            if !init_ptr.is_null()
                && let Some(rc) = (*init_ptr).take()
            {
                {
                    let mut st = rc.borrow_mut();
                    build_settings_controls(hwnd, cs.hInstance, &mut st);
                }
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(rc) as isize);
            }
        }
        return LRESULT(0);
    }

    if msg == WM_NCDESTROY {
        // SAFETY: Reclaiming `Rc<RefCell<SettingsState>>` on teardown.
        unsafe {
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
                // SAFETY: Filling Settings window background with theme brush.
                unsafe {
                    let _ = GetClientRect(hwnd, &mut client);
                    FillRect(hdc, &client, st.colors.bg_brush);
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
                        COLORREF(0x006B6BFF)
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
        WM_CTLCOLORLISTBOX => {
            if let Ok(st) = rc.try_borrow() {
                let hdc = HDC(wparam.0 as *mut c_void);
                // SAFETY: Coloring shortcut listbox items against themed input brush.
                unsafe {
                    let _ = SetTextColor(hdc, st.colors.text);
                    let _ = SetBkColor(hdc, st.colors.input_bg);
                }
                return LRESULT(st.colors.input_brush.0 as isize);
            }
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
                        && let Some(capture_box) = st.controls.as_ref().map(|c| c.capture_box)
                    {
                        // SAFETY: Querying currently selected shortcut index from Win32 ListBox.
                        let sel = unsafe {
                            SendMessageW(
                                st.controls.as_ref().expect("controls").list_shortcuts,
                                LB_GETCURSEL,
                                None,
                                None,
                            )
                            .0
                        };
                        if sel >= 0 && (sel as usize) < Action::ALL_CONFIGURABLE.len() {
                            st.selected_action_idx = sel as usize;
                            st.capture_armed = false;
                            let action = Action::ALL_CONFIGURABLE[st.selected_action_idx];
                            let prof = current_resolved_profile(&st);
                            let txt = prof.binding_label(action).unwrap_or_else(|| "-".to_owned());
                            let dark = st.colors.dark_mode;
                            set_capture_box_state(capture_box, false, txt, dark);
                        }
                    }
                }
                ID_CMB_LAYOUT if code == CBN_SELCHANGE => {
                    if let Ok(mut st) = rc.try_borrow_mut() {
                        sync_draft_from_controls(&mut st);
                        st.capture_armed = false;
                        if let Err(HotkeyError::AltGrCollision { action }) =
                            st.draft_cfg.hotkeys.resolve_profile()
                        {
                            st.draft_cfg.hotkeys.overrides.remove(&action);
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
                ID_BTN_APPLY_SAVE if code == BN_CLICKED => {
                    if let Ok(mut st) = rc.try_borrow_mut() {
                        apply_and_save_settings(&mut st);
                    }
                }
                ID_BTN_CLOSE if code == BN_CLICKED => {
                    // SAFETY: Closing Settings window cleanly when Close button clicked.
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                }
                _ => {}
            }
            return LRESULT(0);
        }
        WM_DESTROY => {
            let ov = rc.try_borrow().ok().map(|st| st.overlay_hwnd);
            if let Some(ov_hwnd) = ov {
                // SAFETY: Notifying overlay HWND that Settings window was closed so hotkeys re-arm.
                unsafe {
                    if IsWindow(Some(ov_hwnd)).as_bool() {
                        let _ = PostMessageW(
                            Some(ov_hwnd),
                            WM_APP_SETTINGS_CLOSED,
                            WPARAM(0),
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
    fn hidden_settings_window_edits_shape_fill_shortcuts_and_persists_safely() {
        let _lock = super::super::WIN32_HWND_TEST_LOCK.lock();
        let tmp = TempCfgDir::new();
        let cfg_path = tmp.0.join("config.json");
        let cfg = AppConfig::default();
        let pending = Arc::new(Mutex::new(None));

        let handle = create_settings_window(
            HWND::default(),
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

                // Toggle Shape Fill ON and stroke style Dashed in UI controls
                let _ = SendMessageW(
                    ctrl.chk_shape_fill,
                    BM_SETCHECK,
                    Some(WPARAM(BST_CHECKED.0 as usize)),
                    None,
                );
                let _ = SendMessageW(ctrl.cmb_stroke_style, CB_SETCURSEL, Some(WPARAM(1)), None);
                let _ = SendMessageW(ctrl.cmb_layout, CB_SETCURSEL, Some(WPARAM(1)), None); // LatamEs

                // Reject duplicate shortcut cleanly
                let existing_rect = HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::R);
                let dup_err =
                    try_assign_shortcut(&mut st, Action::SelectTool(ToolKind::Pen), existing_rect)
                        .unwrap_err();
                assert!(dup_err.contains(tr(Locale::Es, UiKey::SettingsErrDuplicate)));

                // Sync LatamEs layout & reject Ctrl+Alt (AltGr collision)
                sync_draft_from_controls(&mut st);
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

                // Reset Toolbar + Apply & Save
                st.reset_toolbar_pending = true;
                apply_and_save_settings(&mut st);
                assert!(!st.status_is_error);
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

            let reloaded = AppConfig::load_or_default(&cfg_path);
            assert!(reloaded.tools.shape_filled_default);
            assert_eq!(reloaded.tools.default_stroke_style, StrokeStyleKind::Dashed);
            assert_eq!(reloaded.hotkeys.layout, KeyboardLayout::LatamEs);

            let _ = DestroyWindow(handle.hwnd);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = DispatchMessageW(&msg);
            }
            assert!(!IsWindow(Some(handle.hwnd)).as_bool());
        }
    }
}
