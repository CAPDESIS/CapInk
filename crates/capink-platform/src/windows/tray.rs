use crate::PlatformError;
use crate::wide::to_wide_z;
use capink_core::config::{
    AccountLicenseBadge, CameraBubbleConfig, CameraFilter, CameraRingLight, CameraShape,
    CursorHighlightConfig, CursorHighlightShape, KeyCastConfig, KeyCastPosition, KeyCastStyle,
    MonitorTargetMode, ToolbarTheme,
};
use capink_core::hardware::{PerformanceProfile, TARGET_FPS_AUTO, TARGET_FPS_UNCAPPED};
use capink_core::i18n::{
    LanguageSetting, Locale, UiKey, camera_bubble_size_dip, camera_bubble_size_menu_labels,
    camera_bubble_size_preset_index, format_monitor_label, format_refresh_auto_label,
    keycast_style_label, tr,
};
use capink_core::model::GridStyle;
use capink_core::{
    BOARD_COLOR_FOREST, BOARD_COLOR_NAVY, BOARD_COLOR_PAPER, BOARD_COLOR_SLATE, BOARD_COLOR_WARM,
    BoardMode, ColorRgba, HALO_COLOR_AMBER, HALO_COLOR_BLUE, HALO_COLOR_GREEN, HALO_COLOR_PINK,
    PRESET_FONT_FAMILIES, StrokeStyleKind, ToolKind, sanitize_font_family,
};
use std::mem::size_of;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    GetSystemMetrics, HICON, HMENU, IDI_APPLICATION, LR_DEFAULTCOLOR, LoadIconW, MF_CHECKED,
    MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, PostMessageW,
    RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SetForegroundWindow, TPM_BOTTOMALIGN,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_NULL,
};
use windows::core::{PCWSTR, w};

/// Custom window message dispatched when the user interacts with the CapInk system tray icon.
pub const WM_APP_TRAY: u32 = WM_APP + 100;

const EMBEDDED_APP_ICON_PNG: &[u8] = include_bytes!("../../../../assets/icons/capink-32.png");
const EMBEDDED_APP_ICON_48_PNG: &[u8] = include_bytes!("../../../../assets/icons/capink-48.png");

/// Creates a 32x32 Win32 `HICON` from the embedded CapInk PNG asset.
pub(crate) fn create_embedded_app_icon() -> Option<HICON> {
    // SAFETY: Creating a 32x32 icon from embedded PNG bytes (supported on Windows Vista+).
    unsafe {
        CreateIconFromResourceEx(
            EMBEDDED_APP_ICON_PNG,
            true,
            0x0003_0000,
            32,
            32,
            LR_DEFAULTCOLOR,
        )
        .ok()
    }
}

/// Creates a DPI-scaled small system-tray `HICON` from the embedded 48x48 CapInk PNG asset.
pub(crate) fn create_tray_app_icon() -> Option<HICON> {
    // SAFETY: Querying system small icon dimensions and decoding embedded PNG bytes.
    unsafe {
        let cx = GetSystemMetrics(SM_CXSMICON).clamp(16, 64);
        let cy = GetSystemMetrics(SM_CYSMICON).clamp(16, 64);
        CreateIconFromResourceEx(
            EMBEDDED_APP_ICON_48_PNG,
            true,
            0x0003_0000,
            cx,
            cy,
            LR_DEFAULTCOLOR,
        )
        .ok()
        .or_else(create_embedded_app_icon)
    }
}

const TRAY_ICON_ID: u32 = 1;

const IDM_TOGGLE_OVERLAY: usize = 4001;
const IDM_TOGGLE_CLICK_THROUGH: usize = 4002;
const IDM_TOGGLE_TOOLBAR_CAPTURE: usize = 4003;
const IDM_FREEZE_ZOOM: usize = 4004;
const IDM_SCREENSHOT: usize = 4005;
const IDM_EXPORT_PDF: usize = 4006;
const IDM_CLEAR_BOARD: usize = 4007;
const IDM_QUIT: usize = 4008;
const IDM_BOARD_TRANSPARENT: usize = 4009;
const IDM_BOARD_WHITEBOARD: usize = 4010;
const IDM_BOARD_BLACKBOARD: usize = 4011;
const IDM_EXPORT_DIAG: usize = 4012;
const IDM_MONITOR_ALL: usize = 4020;
const IDM_MONITOR_ACTIVE: usize = 4021;
const IDM_THEME_SYSTEM: usize = 4030;
const IDM_THEME_DARK: usize = 4031;
const IDM_THEME_LIGHT: usize = 4032;
const IDM_THEME_HIGH_CONTRAST: usize = 4033;
const IDM_LANG_SYSTEM: usize = 4040;
const IDM_LANG_EN: usize = 4041;
const IDM_LANG_ES: usize = 4042;
const IDM_PROFILE_AUTO: usize = 4050;
const IDM_PROFILE_ECO: usize = 4051;
const IDM_PROFILE_BALANCED: usize = 4052;
const IDM_PROFILE_PERFORMANCE: usize = 4053;
const IDM_PROFILE_ULTRA: usize = 4054;
const IDM_TOGGLE_REDUCED_MOTION: usize = 4060;
const IDM_TOGGLE_AUTO_HIDE: usize = 4061;
const IDM_TOGGLE_CURSOR_RING: usize = 4062;
const IDM_TOGGLE_AUTOSTART: usize = 4063;
const IDM_SAVE_PNG: usize = 4064;
const IDM_TOGGLE_TIMER: usize = 4065;
const IDM_TIMER_PLUS_MIN: usize = 4066;
const IDM_TIMER_RESET: usize = 4067;
const IDM_TOGGLE_LOUPE: usize = 4068;
const IDM_TOGGLE_RAINBOW: usize = 4069;
const IDM_TOGGLE_RIPPLES: usize = 4070;
const IDM_TOGGLE_ACTION_HUD: usize = 4071;
const IDM_WIDTH_XS: usize = 4072;
const IDM_WIDTH_S: usize = 4073;
const IDM_WIDTH_M: usize = 4074;
const IDM_WIDTH_L: usize = 4075;
const IDM_WIDTH_XL: usize = 4076;
const IDM_ACCOUNT_STATUS: usize = 4077;
const IDM_FPS_AUTO: usize = 4080;
const IDM_FPS_60: usize = 4081;
const IDM_FPS_120: usize = 4082;
const IDM_FPS_144: usize = 4083;
const IDM_FPS_240: usize = 4084;
const IDM_FPS_360: usize = 4085;
const IDM_FPS_UNCAPPED: usize = 4086;
const IDM_TOGGLE_SHAPE_FILL: usize = 4087;
const IDM_STROKE_SOLID: usize = 4088;
const IDM_STROKE_DASHED: usize = 4089;
const IDM_STROKE_DOTTED: usize = 4090;
const IDM_OPEN_SETTINGS: usize = 4091;
const IDM_OPEN_USER_MANUAL: usize = 4092;
const IDM_TEXT_FONT_BASE: usize = 4200;
const IDM_TEXT_FONT_CUSTOM: usize = 4250;
const IDM_TOGGLE_TEXT_BACKDROP: usize = 4251;
const IDM_TOGGLE_TEXT_BOLD: usize = 4252;
const IDM_TOGGLE_TEXT_ITALIC: usize = 4253;
const IDM_HALO_TOGGLE: usize = 4300;
const IDM_HALO_COLOR_AMBER: usize = 4301;
const IDM_HALO_COLOR_BLUE: usize = 4302;
const IDM_HALO_COLOR_PINK: usize = 4303;
const IDM_HALO_COLOR_GREEN: usize = 4304;
const IDM_HALO_SIZE_SMALL: usize = 4305;
const IDM_HALO_SIZE_MEDIUM: usize = 4306;
const IDM_HALO_SIZE_LARGE: usize = 4307;
const IDM_KEYCAST_TOGGLE: usize = 4310;
const IDM_KEYCAST_MOUSE_CLICKS: usize = 4311;
const IDM_KEYCAST_POS_BOTTOM_CENTER: usize = 4312;
const IDM_KEYCAST_POS_BOTTOM_LEFT: usize = 4313;
const IDM_KEYCAST_POS_BOTTOM_RIGHT: usize = 4314;
const IDM_KEYCAST_POS_TOP_RIGHT: usize = 4315;
const IDM_KEYCAST_POS_TOP_CENTER: usize = 4316;
const IDM_KEYCAST_POS_TOP_LEFT: usize = 4317;
const IDM_KEYCAST_ACTION_LABELS: usize = 4318;
const IDM_KEYCAST_COMPACT_SYMBOLS: usize = 4319;
const IDM_KEYCAST_STYLE_KEYCAP3D: usize = 4350;
const IDM_KEYCAST_STYLE_GLASS: usize = 4351;
const IDM_KEYCAST_STYLE_LIGHT: usize = 4352;
const IDM_KEYCAST_STYLE_CHAT: usize = 4353;
const IDM_KEYCAST_STYLE_MINIMAL: usize = 4354;
const IDM_KEYCAST_STYLE_CONTRAST: usize = 4355;
const IDM_KEYCAST_SIZE_SMALL: usize = 4356;
const IDM_KEYCAST_SIZE_MEDIUM: usize = 4357;
const IDM_KEYCAST_SIZE_LARGE: usize = 4358;
const IDM_KEYCAST_SIZE_XL: usize = 4359;
const IDM_KEYCAST_DUR_1000: usize = 4360;
const IDM_KEYCAST_DUR_1600: usize = 4361;
const IDM_KEYCAST_DUR_2500: usize = 4362;
const IDM_KEYCAST_DUR_4000: usize = 4363;
const IDM_CAMERA_TOGGLE: usize = 4320;
const IDM_CAMERA_SHAPE_CIRCLE: usize = 4321;
const IDM_CAMERA_SHAPE_SQUARE: usize = 4322;
const IDM_CAMERA_SHAPE_WIDE: usize = 4323;
const IDM_CAMERA_MIRROR: usize = 4324;
const IDM_CAMERA_BORDER: usize = 4325;
const IDM_CAMERA_SIZE_SMALL: usize = 4326;
const IDM_CAMERA_SIZE_MEDIUM: usize = 4327;
const IDM_CAMERA_SIZE_LARGE: usize = 4328;
const IDM_CAMERA_CORNER: usize = 4329;
const IDM_CAMERA_SIZE_XL: usize = 4330;
const IDM_CAMERA_DEVICE_BASE: usize = 4340;
const IDM_CAMERA_NO_DEVICE: usize = 4349;
const MAX_TRAY_CAMERAS: usize = 8;
const IDM_SWITCH_MONITOR_BASE: usize = 4100;
const MAX_TRAY_MONITORS: usize = 16;

const IDM_BOARD_CUSTOM_COLOR: usize = 4370;
const IDM_BOARD_COLOR_SLATE: usize = 4371;
const IDM_BOARD_COLOR_NAVY: usize = 4372;
const IDM_BOARD_COLOR_FOREST: usize = 4373;
const IDM_BOARD_COLOR_WARM: usize = 4374;
const IDM_BOARD_COLOR_PAPER: usize = 4375;

const IDM_GRID_NONE: usize = 4376;
const IDM_GRID_DOTS: usize = 4377;
const IDM_GRID_LINED: usize = 4378;
const IDM_GRID_GRID: usize = 4379;

const IDM_FADING_TOGGLE: usize = 4380;
const IDM_FADING_DUR_1500: usize = 4381;
const IDM_FADING_DUR_3000: usize = 4382;
const IDM_FADING_DUR_5000: usize = 4383;
const IDM_FADING_DUR_8000: usize = 4384;
const IDM_AUTO_SAVE_SESSIONS: usize = 4385;

const IDM_SPOTLIGHT_FOLLOW: usize = 4386;
const IDM_SPOTLIGHT_DIM_LIGHT: usize = 4387;
const IDM_SPOTLIGHT_DIM_BALANCED: usize = 4388;
const IDM_SPOTLIGHT_DIM_DEEP: usize = 4389;
const IDM_SPOTLIGHT_DIM_CINEMA: usize = 4390;

const IDM_HALO_SHAPE_CIRCLE: usize = 4391;
const IDM_HALO_SHAPE_SQUIRCLE: usize = 4392;
const IDM_HALO_STYLE_SOLID: usize = 4393;
const IDM_HALO_STYLE_DASHED: usize = 4394;

const IDM_CAMERA_SHAPE_SQUIRCLE: usize = 4400;
const IDM_CAMERA_SHAPE_OVAL: usize = 4401;
const IDM_CAMERA_SHAPE_PORTRAIT: usize = 4402;
const IDM_CAMERA_ZOOM_100: usize = 4403;
const IDM_CAMERA_ZOOM_150: usize = 4404;
const IDM_CAMERA_ZOOM_200: usize = 4405;
const IDM_CAMERA_ZOOM_250: usize = 4406;
const IDM_CAMERA_FILTER_NONE: usize = 4407;
const IDM_CAMERA_FILTER_WARM: usize = 4408;
const IDM_CAMERA_FILTER_COOL: usize = 4409;
const IDM_CAMERA_FILTER_STUDIO: usize = 4410;
const IDM_CAMERA_FILTER_BW: usize = 4411;
const IDM_CAMERA_RING_OFF: usize = 4412;
const IDM_CAMERA_RING_DAYLIGHT: usize = 4413;
const IDM_CAMERA_RING_WARM: usize = 4414;
const IDM_CAMERA_RING_SOFT: usize = 4415;
const IDM_CAMERA_SHADOW: usize = 4416;
const IDM_CAMERA_LABEL: usize = 4417;
const IDM_CAMERA_EXCLUDE_CAPTURE: usize = 4418;
const IDM_CAMERA_OPACITY_100: usize = 4419;
const IDM_CAMERA_OPACITY_85: usize = 4420;
const IDM_CAMERA_OPACITY_70: usize = 4421;
const IDM_CAMERA_OPACITY_50: usize = 4422;

const IDM_KEYCAST_OPACITY_100: usize = 4430;
const IDM_KEYCAST_OPACITY_85: usize = 4431;
const IDM_KEYCAST_OPACITY_70: usize = 4432;
const IDM_KEYCAST_ROWS_2: usize = 4433;
const IDM_KEYCAST_ROWS_3: usize = 4434;
const IDM_KEYCAST_ROWS_4: usize = 4435;
const IDM_KEYCAST_ROWS_5: usize = 4436;
const IDM_TOOL_ERASER_STROKE: usize = 4440;
const IDM_TOOL_ERASER_AREA: usize = 4441;

/// User action triggered from the system tray context menu.
#[derive(Debug, Clone, PartialEq)]
pub enum TrayAction {
    /// Toggle overlay visibility.
    ToggleOverlay,
    /// Toggle kernel click-through mode.
    ToggleClickThrough,
    /// Toggle toolbar exclusion from screen capture.
    ToggleToolbarCaptureVisibility,
    /// Toggle freeze/zoom screen mode.
    ToggleFreezeZoom,
    /// Select active board background mode.
    SetBoardMode(BoardMode),
    /// Set custom board background color.
    SetCustomBoardColor(ColorRgba),
    /// Select board grid overlay style.
    SetGridStyle(GridStyle),
    /// Select monitor targeting mode.
    SetMonitorTarget(MonitorTargetMode),
    /// Switch active monitor by index.
    SwitchMonitor(usize),
    /// Select toolbar color theme.
    SetTheme(ToolbarTheme),
    /// Select UI language setting.
    SetLanguage(LanguageSetting),
    /// Select performance profile.
    SetProfile(PerformanceProfile),
    /// Select target frame rate in Hz.
    SetTargetFps(u16),
    /// Select stroke width preset index.
    SetStrokeWidthPreset(u8),
    /// Toggle filled shapes mode.
    ToggleShapeFilled,
    /// Select active stroke style.
    SetStrokeStyle(StrokeStyleKind),
    /// Select active drawing tool.
    SelectTool(ToolKind),
    /// Set text tool font family.
    SetTextFont(String),
    /// Toggle bold text formatting.
    ToggleTextBold,
    /// Toggle italic text formatting.
    ToggleTextItalic,
    /// Toggle pill backdrop behind text annotations.
    ToggleTextBackdrop,
    /// Open the settings dialog.
    OpenSettings,
    /// Open the user manual.
    OpenUserManual,
    /// Toggle reduced motion preference.
    ToggleReducedMotion,
    /// Toggle auto-hide toolbar while drawing.
    ToggleAutoHide,
    /// Toggle cursor ring indicator.
    ToggleCursorRing,
    /// Toggle click ripple feedback.
    ToggleClickRipples,
    /// Toggle presenter HUD overlay.
    TogglePresenterHud,
    /// Toggle presenter timer visibility.
    ToggleTimer,
    /// Add one minute to the presenter timer.
    TimerPlusMinute,
    /// Reset the presenter timer.
    TimerReset,
    /// Toggle magnifier loupe.
    ToggleLoupe,
    /// Toggle rainbow ink mode.
    ToggleRainbowInk,
    /// Toggle fading ink mode.
    ToggleFadingInk,
    /// Set fading ink lifetime in milliseconds.
    SetFadingLifetimeMs(u64),
    /// Toggle automatic session saving.
    ToggleAutoSaveSessions,
    /// Toggle spotlight cursor tracking.
    ToggleSpotlightFollowCursor,
    /// Set spotlight dim overlay opacity.
    SetSpotlightDimOpacity(f32),
    /// Toggle cursor highlight halo.
    ToggleCursorHighlight,
    /// Set cursor highlight halo shape.
    SetCursorHaloShape(CursorHighlightShape),
    /// Toggle dashed cursor highlight halo.
    SetCursorHaloDashed(bool),
    /// Set cursor highlight halo color.
    SetCursorHaloColor(ColorRgba),
    /// Set cursor highlight halo radius.
    SetCursorHaloRadius(f32),
    /// Toggle floating camera bubble.
    ToggleCameraBubble,
    /// Set camera bubble shape.
    SetCameraShape(CameraShape),
    /// Set camera zoom multiplier.
    SetCameraZoom(f32),
    /// Set camera color filter.
    SetCameraFilter(CameraFilter),
    /// Set camera ring light style.
    SetCameraRingLight(CameraRingLight),
    /// Toggle horizontal mirror on camera feed.
    ToggleCameraMirror,
    /// Toggle camera bubble border.
    ToggleCameraBorder,
    /// Toggle camera bubble drop shadow.
    ToggleCameraShadow,
    /// Toggle presenter label on camera bubble.
    ToggleCameraLabel,
    /// Toggle excluding camera bubble from capture.
    ToggleCameraExcludeCapture,
    /// Set camera bubble opacity.
    SetCameraOpacity(f32),
    /// Set camera bubble size.
    SetCameraSize(f32),
    /// Cycle camera bubble corner anchor.
    CycleCameraCorner,
    /// Select active camera device index.
    SetCameraDevice(u32),
    /// Toggle KeyCast input HUD.
    ToggleKeyCastHud,
    /// Toggle mouse click display in KeyCast HUD.
    ToggleKeyCastMouseClicks,
    /// Toggle KeyCast action labels.
    ToggleKeyCastActionLabel,
    /// Toggle compact keycap symbols in KeyCast HUD.
    ToggleKeyCastCompactSymbols,
    /// Set KeyCast HUD visual style.
    SetKeyCastStyle(KeyCastStyle),
    /// Set KeyCast HUD scale percentage.
    SetKeyCastScalePct(u16),
    /// Set KeyCast HUD opacity percentage.
    SetKeyCastOpacityPct(u8),
    /// Set maximum visible KeyCast rows.
    SetKeyCastMaxVisible(u8),
    /// Set KeyCast item display duration in milliseconds.
    SetKeyCastDurationMs(u64),
    /// Set KeyCast screen position.
    SetKeyCastPosition(KeyCastPosition),
    /// Toggle launch at OS startup.
    ToggleAutostart,
    /// Copy screenshot to clipboard.
    ScreenshotClipboard,
    /// Save snapshot as PNG file.
    SaveSnapshotPng,
    /// Export current session to PDF.
    ExportPdf,
    /// Export diagnostics bundle.
    ExportDiagnostics,
    /// Clear drawing board.
    ClearBoard,
    /// Quit application.
    Quit,
}

/// Snapshot of runtime state rendered into the system tray context menu.
#[derive(Debug, Clone)]
pub struct TrayMenuState {
    /// Whether the overlay is currently visible.
    pub overlay_visible: bool,
    /// Whether click-through mode is enabled.
    pub click_through: bool,
    /// Whether the toolbar is excluded from screen capture.
    pub toolbar_excluded_from_capture: bool,
    /// Whether freeze/zoom mode is active.
    pub frozen: bool,
    /// Active board background mode.
    pub board_mode: BoardMode,
    /// Custom board background color.
    pub custom_board_color: ColorRgba,
    /// Active grid overlay style.
    pub grid_style: GridStyle,
    /// Total number of detected monitors.
    pub monitor_count: usize,
    /// Index of the currently active monitor.
    pub active_monitor_idx: usize,
    /// Active monitor targeting mode.
    pub monitor_target: MonitorTargetMode,
    /// Active toolbar theme.
    pub theme: ToolbarTheme,
    /// Configured UI language setting.
    pub language: LanguageSetting,
    /// Selected performance profile.
    pub profile: PerformanceProfile,
    /// Hardware-recommended performance profile.
    pub recommended_profile: PerformanceProfile,
    /// Target frame rate in Hz.
    pub target_fps: u16,
    /// Refresh rate of the active monitor in Hz.
    pub active_monitor_hz: u16,
    /// Whether reduced motion is active.
    pub reduced_motion: bool,
    /// Whether the toolbar auto-hides while drawing.
    pub auto_hide_while_drawing: bool,
    /// Whether the cursor ring indicator is enabled.
    pub cursor_ring: bool,
    /// Whether click ripple effects are enabled.
    pub click_ripples: bool,
    /// Whether the presenter HUD is visible.
    pub presenter_hud: bool,
    /// Whether the presenter timer is visible.
    pub timer_visible: bool,
    /// Whether the magnifier loupe is enabled.
    pub loupe_enabled: bool,
    /// Whether rainbow ink mode is enabled.
    pub rainbow_ink: bool,
    /// Whether fading ink mode is enabled.
    pub fading_ink: bool,
    /// Fading ink lifetime in milliseconds.
    pub fading_lifetime_ms: u64,
    /// Whether automatic session saving is enabled.
    pub auto_save_sessions: bool,
    /// Whether spotlight follows the cursor.
    pub spotlight_follow_cursor: bool,
    /// Spotlight dim overlay opacity.
    pub spotlight_dim_opacity: f32,
    /// Active pen stroke width in DIPs.
    pub active_pen_width_dip: f32,
    /// Currently selected drawing tool.
    pub active_tool: ToolKind,
    /// Whether shapes are drawn filled.
    pub shape_filled: bool,
    /// Active stroke style.
    pub stroke_style: StrokeStyleKind,
    /// Active text tool font family.
    pub text_font_family: String,
    /// Whether text annotations are bold.
    pub text_bold: bool,
    /// Whether text annotations are italic.
    pub text_italic: bool,
    /// Whether text annotations have a pill backdrop.
    pub text_background_pill: bool,
    /// Account license badge displayed in the tray menu.
    pub account_badge: AccountLicenseBadge,
    /// Cursor highlight halo configuration.
    pub cursor_highlight: CursorHighlightConfig,
    /// KeyCast HUD configuration.
    pub keycast: KeyCastConfig,
    /// Whether the camera bubble is currently active.
    pub camera_active: bool,
    /// Camera bubble configuration.
    pub camera: CameraBubbleConfig,
    /// Names of available video capture devices.
    pub camera_devices: Vec<String>,
    /// Whether launch at startup is enabled.
    pub autostart: bool,
    /// Resolved UI locale.
    pub locale: Locale,
}

/// Windows notification-area (system tray) icon handle and lifetime guard.
pub struct TrayIcon {
    nid: NOTIFYICONDATAW,
    added: bool,
    taskbar_created_msg: u32,
    custom_hicon: Option<HICON>,
}

pub(super) fn account_badge_label(loc: Locale, badge: AccountLicenseBadge) -> &'static str {
    match badge {
        AccountLicenseBadge::OssManual => tr(loc, UiKey::AccountBadgeOssManual),
        AccountLicenseBadge::ProAutoUpdate => tr(loc, UiKey::AccountBadgeProAuto),
        AccountLicenseBadge::ProGrace => tr(loc, UiKey::AccountBadgeProGrace),
        AccountLicenseBadge::Invalid => tr(loc, UiKey::AccountBadgeInvalid),
    }
}

/// Helper invoking `AppendMenuW` with localized disabled text.
fn append_disabled_item(hmenu: HMENU, cmd_id: usize, label: &str) {
    let wide = to_wide_z(label);
    // SAFETY: Valid `HMENU` and NUL-terminated UTF-16 buffer live for duration of `AppendMenuW`.
    let _ = unsafe { AppendMenuW(hmenu, MF_STRING | MF_GRAYED, cmd_id, PCWSTR(wide.as_ptr())) };
}

/// Helper invoking `AppendMenuW` with localized text.
///
/// # Safety
/// Caller passes a valid Win32 `HMENU`.
unsafe fn append_str_item(hmenu: HMENU, checked: bool, cmd_id: usize, text: &str) {
    let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
    let wide = to_wide_z(text);
    // SAFETY: Valid `HMENU` and NUL-terminated UTF-16 string buffer kept alive for call duration.
    let _ = unsafe { AppendMenuW(hmenu, flags, cmd_id, PCWSTR(wide.as_ptr())) };
}

fn format_profile_menu_label(
    locale: Locale,
    profile: PerformanceProfile,
    recommended: PerformanceProfile,
) -> String {
    let key = match profile {
        PerformanceProfile::Auto => UiKey::ProfileAuto,
        PerformanceProfile::Eco => UiKey::ProfileEco,
        PerformanceProfile::Balanced => UiKey::ProfileBalanced,
        PerformanceProfile::Performance => UiKey::ProfilePerformance,
        PerformanceProfile::Ultra => UiKey::ProfileUltra,
    };
    let base = tr(locale, key);
    if profile == recommended {
        format!("{base} {}", tr(locale, UiKey::ProfileRecommendedTag))
    } else {
        base.to_owned()
    }
}

fn build_context_menu(state: &TrayMenuState) -> Option<HMENU> {
    let loc = state.locale;
    // SAFETY: Creating and populating localized Win32 popup menus with nested submenus.
    unsafe {
        let hmenu = CreatePopupMenu().ok()?;

        unsafe fn append_popup_menu(parent: HMENU, sub: HMENU, title: &str) {
            let w_title = to_wide_z(title);
            // SAFETY: Appending `sub` popup handle into `parent` menu and freeing `sub` on error.
            if unsafe {
                AppendMenuW(parent, MF_POPUP, sub.0 as usize, PCWSTR(w_title.as_ptr())).is_err()
            } {
                // SAFETY: Reclaiming unattached popup menu handle.
                unsafe {
                    let _ = DestroyMenu(sub);
                }
            }
        }

        // Group 1: Live Overlay Controls
        for (cmd, checked, key) in [
            (
                IDM_TOGGLE_OVERLAY,
                state.overlay_visible,
                UiKey::MenuToggleOverlay,
            ),
            (
                IDM_TOGGLE_CLICK_THROUGH,
                state.click_through,
                UiKey::MenuToggleClickThrough,
            ),
            (IDM_FREEZE_ZOOM, state.frozen, UiKey::MenuFreezeZoom),
            (
                IDM_TOGGLE_TOOLBAR_CAPTURE,
                state.toolbar_excluded_from_capture,
                UiKey::MenuHideFromCaptureObs,
            ),
        ] {
            append_str_item(hmenu, checked, cmd, tr(loc, key));
        }
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);

        // Group 2A: Drawing & Canvas submenu
        if let Ok(hdrawing_menu) = CreatePopupMenu() {
            if let Ok(hboard_menu) = CreatePopupMenu() {
                for (cmd, mode, key) in [
                    (
                        IDM_BOARD_TRANSPARENT,
                        BoardMode::Transparent,
                        UiKey::BoardTransparentOverlay,
                    ),
                    (
                        IDM_BOARD_WHITEBOARD,
                        BoardMode::Whiteboard,
                        UiKey::BoardWhiteboard,
                    ),
                    (
                        IDM_BOARD_BLACKBOARD,
                        BoardMode::Blackboard,
                        UiKey::BoardBlackboard,
                    ),
                    (
                        IDM_BOARD_CUSTOM_COLOR,
                        BoardMode::CustomColor,
                        UiKey::BoardCustomColor,
                    ),
                ] {
                    append_str_item(hboard_menu, state.board_mode == mode, cmd, tr(loc, key));
                }
                let _ = AppendMenuW(hboard_menu, MF_SEPARATOR, 0, None);
                let cbc = state.custom_board_color;
                for (id, col, hex, key) in [
                    (
                        IDM_BOARD_COLOR_SLATE,
                        BOARD_COLOR_SLATE,
                        "#1E293B",
                        UiKey::BoardColorSlate,
                    ),
                    (
                        IDM_BOARD_COLOR_NAVY,
                        BOARD_COLOR_NAVY,
                        "#0F172A",
                        UiKey::BoardColorNavy,
                    ),
                    (
                        IDM_BOARD_COLOR_FOREST,
                        BOARD_COLOR_FOREST,
                        "#0B2E24",
                        UiKey::BoardColorForest,
                    ),
                    (
                        IDM_BOARD_COLOR_WARM,
                        BOARD_COLOR_WARM,
                        "#1F1714",
                        UiKey::BoardColorStudio,
                    ),
                    (
                        IDM_BOARD_COLOR_PAPER,
                        BOARD_COLOR_PAPER,
                        "#FAF7F2",
                        UiKey::BoardColorPaper,
                    ),
                ] {
                    append_str_item(
                        hboard_menu,
                        (cbc.r, cbc.g, cbc.b) == (col.r, col.g, col.b),
                        id,
                        &format!("{hex} {}", tr(loc, key)),
                    );
                }
                if let Ok(hgrid_menu) = CreatePopupMenu() {
                    for (id, grid, key) in [
                        (IDM_GRID_NONE, GridStyle::Blank, UiKey::GridBlank),
                        (IDM_GRID_DOTS, GridStyle::Dots, UiKey::GridDots),
                        (IDM_GRID_LINED, GridStyle::Ruled, UiKey::GridRuled),
                        (IDM_GRID_GRID, GridStyle::Grid, UiKey::GridSquare),
                    ] {
                        append_str_item(hgrid_menu, state.grid_style == grid, id, tr(loc, key));
                    }
                    append_popup_menu(hboard_menu, hgrid_menu, tr(loc, UiKey::MenuGridStyle));
                }
                append_popup_menu(hdrawing_menu, hboard_menu, tr(loc, UiKey::MenuBoardMode));
            }

            if let Ok(hwidth_menu) = CreatePopupMenu() {
                const PRESET_DEFS: [(usize, f32, UiKey); 5] = [
                    (IDM_WIDTH_XS, 2.0, UiKey::MenuStrokeWidthXs),
                    (IDM_WIDTH_S, 4.0, UiKey::MenuStrokeWidthS),
                    (IDM_WIDTH_M, 8.0, UiKey::MenuStrokeWidthM),
                    (IDM_WIDTH_L, 14.0, UiKey::MenuStrokeWidthL),
                    (IDM_WIDTH_XL, 24.0, UiKey::MenuStrokeWidthXl),
                ];
                for (cmd, w_val, key) in PRESET_DEFS {
                    append_str_item(
                        hwidth_menu,
                        (state.active_pen_width_dip - w_val).abs() < 0.5,
                        cmd,
                        tr(loc, key),
                    );
                }
                append_popup_menu(hdrawing_menu, hwidth_menu, tr(loc, UiKey::MenuStrokeWidth));
            }

            append_str_item(
                hdrawing_menu,
                state.shape_filled,
                IDM_TOGGLE_SHAPE_FILL,
                tr(loc, UiKey::MenuShapeFill),
            );

            if let Ok(hstroke_menu) = CreatePopupMenu() {
                for (cmd, style, key) in [
                    (
                        IDM_STROKE_SOLID,
                        StrokeStyleKind::Solid,
                        UiKey::StrokeStyleSolid,
                    ),
                    (
                        IDM_STROKE_DASHED,
                        StrokeStyleKind::Dashed,
                        UiKey::StrokeStyleDashed,
                    ),
                    (
                        IDM_STROKE_DOTTED,
                        StrokeStyleKind::Dotted,
                        UiKey::StrokeStyleDotted,
                    ),
                ] {
                    append_str_item(hstroke_menu, state.stroke_style == style, cmd, tr(loc, key));
                }
                append_popup_menu(hdrawing_menu, hstroke_menu, tr(loc, UiKey::MenuStrokeStyle));
            }

            if let Ok(htext_menu) = CreatePopupMenu() {
                let active_font = sanitize_font_family(&state.text_font_family);
                if !PRESET_FONT_FAMILIES
                    .iter()
                    .any(|f| f.eq_ignore_ascii_case(&active_font))
                {
                    append_str_item(htext_menu, true, IDM_TEXT_FONT_CUSTOM, &active_font);
                }
                for (idx, &preset) in PRESET_FONT_FAMILIES.iter().enumerate() {
                    append_str_item(
                        htext_menu,
                        active_font.eq_ignore_ascii_case(preset),
                        IDM_TEXT_FONT_BASE + idx,
                        preset,
                    );
                }
                let _ = AppendMenuW(htext_menu, MF_SEPARATOR, 0, None);
                append_str_item(
                    htext_menu,
                    state.text_background_pill,
                    IDM_TOGGLE_TEXT_BACKDROP,
                    tr(loc, UiKey::MenuTextBackdrop),
                );
                append_str_item(
                    htext_menu,
                    state.text_bold,
                    IDM_TOGGLE_TEXT_BOLD,
                    tr(loc, UiKey::MenuTextBold),
                );
                append_str_item(
                    htext_menu,
                    state.text_italic,
                    IDM_TOGGLE_TEXT_ITALIC,
                    tr(loc, UiKey::MenuTextItalic),
                );
                append_popup_menu(hdrawing_menu, htext_menu, tr(loc, UiKey::MenuTextStyle));
            }

            append_str_item(
                hdrawing_menu,
                state.rainbow_ink,
                IDM_TOGGLE_RAINBOW,
                tr(loc, UiKey::MenuRainbowInk),
            );

            if let Ok(hfading_menu) = CreatePopupMenu() {
                append_str_item(
                    hfading_menu,
                    state.fading_ink,
                    IDM_FADING_TOGGLE,
                    tr(loc, UiKey::MenuFadingToggle),
                );
                if let Ok(hdur) = CreatePopupMenu() {
                    let fms = state.fading_lifetime_ms;
                    for (checked, id, lbl) in [
                        (fms <= 2_000, IDM_FADING_DUR_1500, "1.5 s"),
                        ((2_001..=4_000).contains(&fms), IDM_FADING_DUR_3000, "3.0 s"),
                        ((4_001..=6_500).contains(&fms), IDM_FADING_DUR_5000, "5.0 s"),
                        (fms > 6_500, IDM_FADING_DUR_8000, "8.0 s"),
                    ] {
                        append_str_item(hdur, checked, id, lbl);
                    }
                    append_popup_menu(hfading_menu, hdur, tr(loc, UiKey::MenuFadingDuration));
                }
                let _ = AppendMenuW(hfading_menu, MF_SEPARATOR, 0, None);
                append_str_item(
                    hfading_menu,
                    state.auto_save_sessions,
                    IDM_AUTO_SAVE_SESSIONS,
                    tr(loc, UiKey::MenuAutoSaveSessions),
                );
                append_popup_menu(hdrawing_menu, hfading_menu, tr(loc, UiKey::MenuFadingInk));
            }

            if let Ok(heraser_menu) = CreatePopupMenu() {
                for (cmd, tool, key) in [
                    (
                        IDM_TOOL_ERASER_STROKE,
                        ToolKind::EraserStroke,
                        UiKey::ToolEraser,
                    ),
                    (
                        IDM_TOOL_ERASER_AREA,
                        ToolKind::EraserArea,
                        UiKey::ToolEraserArea,
                    ),
                ] {
                    append_str_item(heraser_menu, state.active_tool == tool, cmd, tr(loc, key));
                }
                append_popup_menu(hdrawing_menu, heraser_menu, tr(loc, UiKey::ToolEraser));
            }

            append_popup_menu(hmenu, hdrawing_menu, tr(loc, UiKey::MenuGroupDrawingCanvas));
        }

        // Group 2B: Presenter Studio submenu
        if let Ok(hpresenter_menu) = CreatePopupMenu() {
            if let Ok(hhalo_menu) = CreatePopupMenu() {
                append_str_item(
                    hhalo_menu,
                    state.cursor_highlight.enabled,
                    IDM_HALO_TOGGLE,
                    tr(loc, UiKey::MenuCursorHaloToggle),
                );
                let _ = AppendMenuW(hhalo_menu, MF_SEPARATOR, 0, None);
                for (cmd, checked, key) in [
                    (
                        IDM_HALO_SHAPE_CIRCLE,
                        state.cursor_highlight.shape == CursorHighlightShape::Circle,
                        UiKey::MenuHaloShapeCircle,
                    ),
                    (
                        IDM_HALO_SHAPE_SQUIRCLE,
                        state.cursor_highlight.shape == CursorHighlightShape::Squircle,
                        UiKey::MenuHaloShapeSquircle,
                    ),
                    (
                        IDM_HALO_STYLE_SOLID,
                        !state.cursor_highlight.dashed,
                        UiKey::MenuHaloStyleSolid,
                    ),
                    (
                        IDM_HALO_STYLE_DASHED,
                        state.cursor_highlight.dashed,
                        UiKey::MenuHaloStyleDashed,
                    ),
                ] {
                    append_str_item(hhalo_menu, checked, cmd, tr(loc, key));
                }
                let _ = AppendMenuW(hhalo_menu, MF_SEPARATOR, 0, None);
                append_str_item(
                    hhalo_menu,
                    state.spotlight_follow_cursor,
                    IDM_SPOTLIGHT_FOLLOW,
                    tr(loc, UiKey::MenuSpotlightFollow),
                );
                if let Ok(hdim_menu) = CreatePopupMenu() {
                    let dim = state.spotlight_dim_opacity;
                    for (checked, id, lbl) in [
                        (dim < 0.45, IDM_SPOTLIGHT_DIM_LIGHT, "35%"),
                        (
                            (0.45..0.63).contains(&dim),
                            IDM_SPOTLIGHT_DIM_BALANCED,
                            "55%",
                        ),
                        ((0.63..0.78).contains(&dim), IDM_SPOTLIGHT_DIM_DEEP, "72%"),
                        (dim >= 0.78, IDM_SPOTLIGHT_DIM_CINEMA, "85%"),
                    ] {
                        append_str_item(hdim_menu, checked, id, lbl);
                    }
                    append_popup_menu(hhalo_menu, hdim_menu, tr(loc, UiKey::MenuSpotlightDim));
                }
                let _ = AppendMenuW(hhalo_menu, MF_SEPARATOR, 0, None);
                let hc = state.cursor_highlight.color;
                for (cmd, col, key) in [
                    (
                        IDM_HALO_COLOR_AMBER,
                        HALO_COLOR_AMBER,
                        UiKey::MenuHaloColorAmber,
                    ),
                    (
                        IDM_HALO_COLOR_BLUE,
                        HALO_COLOR_BLUE,
                        UiKey::MenuHaloColorBlue,
                    ),
                    (
                        IDM_HALO_COLOR_PINK,
                        HALO_COLOR_PINK,
                        UiKey::MenuHaloColorPink,
                    ),
                    (
                        IDM_HALO_COLOR_GREEN,
                        HALO_COLOR_GREEN,
                        UiKey::MenuHaloColorGreen,
                    ),
                ] {
                    append_str_item(
                        hhalo_menu,
                        (hc.r, hc.g, hc.b) == (col.r, col.g, col.b),
                        cmd,
                        tr(loc, key),
                    );
                }
                let _ = AppendMenuW(hhalo_menu, MF_SEPARATOR, 0, None);
                let hr = state.cursor_highlight.radius_dip;
                for (cmd, checked, key) in [
                    (IDM_HALO_SIZE_SMALL, hr < 24.0, UiKey::MenuHaloSizeSmall),
                    (
                        IDM_HALO_SIZE_MEDIUM,
                        (24.0..=34.0).contains(&hr),
                        UiKey::MenuHaloSizeMedium,
                    ),
                    (IDM_HALO_SIZE_LARGE, hr > 34.0, UiKey::MenuHaloSizeLarge),
                ] {
                    append_str_item(hhalo_menu, checked, cmd, tr(loc, key));
                }
                append_popup_menu(hpresenter_menu, hhalo_menu, tr(loc, UiKey::MenuCursorHalo));
            }

            if let Ok(hcamera_menu) = CreatePopupMenu() {
                append_str_item(
                    hcamera_menu,
                    state.camera_active,
                    IDM_CAMERA_TOGGLE,
                    tr(loc, UiKey::MenuCameraToggle),
                );
                let _ = AppendMenuW(hcamera_menu, MF_SEPARATOR, 0, None);
                for (cmd, shape, key) in [
                    (
                        IDM_CAMERA_SHAPE_CIRCLE,
                        CameraShape::Circle,
                        UiKey::MenuCameraShapeCircle,
                    ),
                    (
                        IDM_CAMERA_SHAPE_SQUARE,
                        CameraShape::RoundedSquare,
                        UiKey::MenuCameraShapeSquare,
                    ),
                    (
                        IDM_CAMERA_SHAPE_SQUIRCLE,
                        CameraShape::Squircle,
                        UiKey::MenuCameraShapeSquircle,
                    ),
                    (
                        IDM_CAMERA_SHAPE_OVAL,
                        CameraShape::Oval,
                        UiKey::MenuCameraShapeOval,
                    ),
                    (
                        IDM_CAMERA_SHAPE_PORTRAIT,
                        CameraShape::Portrait,
                        UiKey::MenuCameraShapePortrait,
                    ),
                    (
                        IDM_CAMERA_SHAPE_WIDE,
                        CameraShape::Wide16x9,
                        UiKey::MenuCameraShapeWide,
                    ),
                ] {
                    append_str_item(hcamera_menu, state.camera.shape == shape, cmd, tr(loc, key));
                }
                let _ = AppendMenuW(hcamera_menu, MF_SEPARATOR, 0, None);
                if let Ok(hzoom_menu) = CreatePopupMenu() {
                    let z = state.camera.zoom;
                    for (checked, id, lbl) in [
                        (z < 1.25, IDM_CAMERA_ZOOM_100, "1.0x"),
                        ((1.25..1.75).contains(&z), IDM_CAMERA_ZOOM_150, "1.5x"),
                        ((1.75..2.25).contains(&z), IDM_CAMERA_ZOOM_200, "2.0x"),
                        (z >= 2.25, IDM_CAMERA_ZOOM_250, "2.5x"),
                    ] {
                        append_str_item(hzoom_menu, checked, id, lbl);
                    }
                    append_popup_menu(hcamera_menu, hzoom_menu, tr(loc, UiKey::MenuCameraZoom));
                }
                if let Ok(hflt_menu) = CreatePopupMenu() {
                    for (id, flt, key) in [
                        (
                            IDM_CAMERA_FILTER_NONE,
                            CameraFilter::None,
                            UiKey::CameraFilterNone,
                        ),
                        (
                            IDM_CAMERA_FILTER_WARM,
                            CameraFilter::Warm,
                            UiKey::CameraFilterWarm,
                        ),
                        (
                            IDM_CAMERA_FILTER_COOL,
                            CameraFilter::Cool,
                            UiKey::CameraFilterCool,
                        ),
                        (
                            IDM_CAMERA_FILTER_STUDIO,
                            CameraFilter::StudioContrast,
                            UiKey::CameraFilterStudio,
                        ),
                        (
                            IDM_CAMERA_FILTER_BW,
                            CameraFilter::BlackAndWhite,
                            UiKey::CameraFilterBw,
                        ),
                    ] {
                        append_str_item(hflt_menu, state.camera.filter == flt, id, tr(loc, key));
                    }
                    append_popup_menu(hcamera_menu, hflt_menu, tr(loc, UiKey::MenuCameraFilter));
                }
                if let Ok(hring_menu) = CreatePopupMenu() {
                    for (id, rl, key) in [
                        (
                            IDM_CAMERA_RING_OFF,
                            CameraRingLight::Off,
                            UiKey::CameraRingOff,
                        ),
                        (
                            IDM_CAMERA_RING_DAYLIGHT,
                            CameraRingLight::Daylight,
                            UiKey::CameraRingDaylight,
                        ),
                        (
                            IDM_CAMERA_RING_WARM,
                            CameraRingLight::Warm,
                            UiKey::CameraRingWarm,
                        ),
                        (
                            IDM_CAMERA_RING_SOFT,
                            CameraRingLight::SoftGlow,
                            UiKey::CameraRingSoft,
                        ),
                    ] {
                        append_str_item(
                            hring_menu,
                            state.camera.ring_light == rl,
                            id,
                            tr(loc, key),
                        );
                    }
                    append_popup_menu(
                        hcamera_menu,
                        hring_menu,
                        tr(loc, UiKey::MenuCameraRingLight),
                    );
                }
                if let Ok(hop_menu) = CreatePopupMenu() {
                    let op = state.camera.opacity;
                    for (checked, id, lbl) in [
                        (op >= 0.92, IDM_CAMERA_OPACITY_100, "100%"),
                        ((0.77..0.92).contains(&op), IDM_CAMERA_OPACITY_85, "85%"),
                        ((0.60..0.77).contains(&op), IDM_CAMERA_OPACITY_70, "70%"),
                        (op < 0.60, IDM_CAMERA_OPACITY_50, "50%"),
                    ] {
                        append_str_item(hop_menu, checked, id, lbl);
                    }
                    append_popup_menu(hcamera_menu, hop_menu, tr(loc, UiKey::MenuCameraOpacity));
                }
                let _ = AppendMenuW(hcamera_menu, MF_SEPARATOR, 0, None);
                for (cmd, checked, key) in [
                    (
                        IDM_CAMERA_MIRROR,
                        state.camera.mirror,
                        UiKey::MenuCameraMirror,
                    ),
                    (
                        IDM_CAMERA_BORDER,
                        state.camera.border_enabled,
                        UiKey::MenuCameraBorder,
                    ),
                    (
                        IDM_CAMERA_SHADOW,
                        state.camera.shadow_enabled,
                        UiKey::MenuCameraShadow,
                    ),
                    (
                        IDM_CAMERA_LABEL,
                        state.camera.label_enabled,
                        UiKey::MenuCameraLabel,
                    ),
                    (
                        IDM_CAMERA_EXCLUDE_CAPTURE,
                        state.camera.excluded_from_capture,
                        UiKey::MenuCameraExcludeCapture,
                    ),
                ] {
                    append_str_item(hcamera_menu, checked, cmd, tr(loc, key));
                }
                let _ = AppendMenuW(hcamera_menu, MF_SEPARATOR, 0, None);
                let cs = state.camera.size_dip;
                let cam_size_idx = camera_bubble_size_preset_index(cs);
                let cam_size_labels = camera_bubble_size_menu_labels(loc);
                for (idx, cmd) in [
                    IDM_CAMERA_SIZE_SMALL,
                    IDM_CAMERA_SIZE_MEDIUM,
                    IDM_CAMERA_SIZE_LARGE,
                    IDM_CAMERA_SIZE_XL,
                ]
                .into_iter()
                .enumerate()
                {
                    append_str_item(hcamera_menu, cam_size_idx == idx, cmd, cam_size_labels[idx]);
                }
                append_str_item(
                    hcamera_menu,
                    false,
                    IDM_CAMERA_CORNER,
                    tr(loc, UiKey::MenuCameraCycleCorner),
                );
                let _ = AppendMenuW(hcamera_menu, MF_SEPARATOR, 0, None);
                if state.camera_devices.is_empty() {
                    append_disabled_item(
                        hcamera_menu,
                        IDM_CAMERA_NO_DEVICE,
                        tr(loc, UiKey::MenuCameraNoDevice),
                    );
                } else {
                    for (idx, dev_name) in state
                        .camera_devices
                        .iter()
                        .take(MAX_TRAY_CAMERAS)
                        .enumerate()
                    {
                        append_str_item(
                            hcamera_menu,
                            state.camera.device_index as usize == idx,
                            IDM_CAMERA_DEVICE_BASE + idx,
                            dev_name,
                        );
                    }
                }
                append_popup_menu(
                    hpresenter_menu,
                    hcamera_menu,
                    tr(loc, UiKey::MenuCameraBubble),
                );
            }

            if let Ok(hkeycast_menu) = CreatePopupMenu() {
                append_str_item(
                    hkeycast_menu,
                    state.keycast.enabled,
                    IDM_KEYCAST_TOGGLE,
                    tr(loc, UiKey::MenuKeyCastToggle),
                );
                if let Ok(hfmt_menu) = CreatePopupMenu() {
                    for (idx, &style) in KeyCastStyle::ALL.iter().enumerate() {
                        append_str_item(
                            hfmt_menu,
                            state.keycast.style == style,
                            IDM_KEYCAST_STYLE_KEYCAP3D + idx,
                            keycast_style_label(loc, style),
                        );
                    }
                    append_popup_menu(hkeycast_menu, hfmt_menu, tr(loc, UiKey::MenuKeyCastFormat));
                }
                if let Ok(hpos_menu) = CreatePopupMenu() {
                    for (id, pos, key) in [
                        (
                            IDM_KEYCAST_POS_BOTTOM_CENTER,
                            KeyCastPosition::BottomCenter,
                            UiKey::KeyCastPosBottomCenter,
                        ),
                        (
                            IDM_KEYCAST_POS_BOTTOM_LEFT,
                            KeyCastPosition::BottomLeft,
                            UiKey::KeyCastPosBottomLeft,
                        ),
                        (
                            IDM_KEYCAST_POS_BOTTOM_RIGHT,
                            KeyCastPosition::BottomRight,
                            UiKey::KeyCastPosBottomRight,
                        ),
                        (
                            IDM_KEYCAST_POS_TOP_CENTER,
                            KeyCastPosition::TopCenter,
                            UiKey::KeyCastPosTopCenter,
                        ),
                        (
                            IDM_KEYCAST_POS_TOP_LEFT,
                            KeyCastPosition::TopLeft,
                            UiKey::KeyCastPosTopLeft,
                        ),
                        (
                            IDM_KEYCAST_POS_TOP_RIGHT,
                            KeyCastPosition::TopRight,
                            UiKey::KeyCastPosTopRight,
                        ),
                    ] {
                        append_str_item(hpos_menu, state.keycast.position == pos, id, tr(loc, key));
                    }
                    append_popup_menu(
                        hkeycast_menu,
                        hpos_menu,
                        tr(loc, UiKey::MenuKeyCastPosition),
                    );
                }
                if let Ok(hsz_menu) = CreatePopupMenu() {
                    let sc = state.keycast.scale_pct;
                    for (checked, id, key) in [
                        (sc <= 92, IDM_KEYCAST_SIZE_SMALL, UiKey::KeyCastSizeSmall),
                        (
                            (93..=112).contains(&sc),
                            IDM_KEYCAST_SIZE_MEDIUM,
                            UiKey::KeyCastSizeMedium,
                        ),
                        (
                            (113..=135).contains(&sc),
                            IDM_KEYCAST_SIZE_LARGE,
                            UiKey::KeyCastSizeLarge,
                        ),
                        (sc > 135, IDM_KEYCAST_SIZE_XL, UiKey::KeyCastSizeXl),
                    ] {
                        append_str_item(hsz_menu, checked, id, tr(loc, key));
                    }
                    append_popup_menu(hkeycast_menu, hsz_menu, tr(loc, UiKey::MenuKeyCastSize));
                }
                if let Ok(hdur_menu) = CreatePopupMenu() {
                    let d = state.keycast.duration_ms;
                    for (checked, id, label) in [
                        (d <= 1_200, IDM_KEYCAST_DUR_1000, "1.0 s"),
                        ((1_201..=2_000).contains(&d), IDM_KEYCAST_DUR_1600, "1.6 s"),
                        ((2_001..=3_200).contains(&d), IDM_KEYCAST_DUR_2500, "2.5 s"),
                        (d > 3_200, IDM_KEYCAST_DUR_4000, "4.0 s"),
                    ] {
                        append_str_item(hdur_menu, checked, id, label);
                    }
                    append_popup_menu(
                        hkeycast_menu,
                        hdur_menu,
                        tr(loc, UiKey::MenuKeyCastDuration),
                    );
                }
                if let Ok(hkop_menu) = CreatePopupMenu() {
                    let op = state.keycast.opacity_pct;
                    for (checked, id, label) in [
                        (op >= 92, IDM_KEYCAST_OPACITY_100, "100%"),
                        ((78..92).contains(&op), IDM_KEYCAST_OPACITY_85, "85%"),
                        (op < 78, IDM_KEYCAST_OPACITY_70, "70%"),
                    ] {
                        append_str_item(hkop_menu, checked, id, label);
                    }
                    append_popup_menu(hkeycast_menu, hkop_menu, tr(loc, UiKey::MenuKeyCastOpacity));
                }
                if let Ok(hrows_menu) = CreatePopupMenu() {
                    let mv = state.keycast.max_visible;
                    for (checked, id, label) in [
                        (mv <= 2, IDM_KEYCAST_ROWS_2, "2"),
                        (mv == 3, IDM_KEYCAST_ROWS_3, "3"),
                        (mv == 4, IDM_KEYCAST_ROWS_4, "4"),
                        (mv >= 5, IDM_KEYCAST_ROWS_5, "5"),
                    ] {
                        append_str_item(hrows_menu, checked, id, label);
                    }
                    append_popup_menu(
                        hkeycast_menu,
                        hrows_menu,
                        tr(loc, UiKey::MenuKeyCastMaxVisible),
                    );
                }
                let _ = AppendMenuW(hkeycast_menu, MF_SEPARATOR, 0, None);
                append_str_item(
                    hkeycast_menu,
                    state.keycast.show_action_label,
                    IDM_KEYCAST_ACTION_LABELS,
                    tr(loc, UiKey::MenuKeyCastActionLabel),
                );
                append_str_item(
                    hkeycast_menu,
                    state.keycast.compact_symbols,
                    IDM_KEYCAST_COMPACT_SYMBOLS,
                    tr(loc, UiKey::MenuKeyCastCompactSymbols),
                );
                append_str_item(
                    hkeycast_menu,
                    state.keycast.show_mouse_clicks,
                    IDM_KEYCAST_MOUSE_CLICKS,
                    tr(loc, UiKey::MenuKeyCastMouseClicks),
                );
                append_popup_menu(
                    hpresenter_menu,
                    hkeycast_menu,
                    tr(loc, UiKey::MenuKeyCastHud),
                );
            }

            let _ = AppendMenuW(hpresenter_menu, MF_SEPARATOR, 0, None);
            append_str_item(
                hpresenter_menu,
                state.timer_visible,
                IDM_TOGGLE_TIMER,
                tr(loc, UiKey::MenuTimer),
            );
            append_str_item(
                hpresenter_menu,
                false,
                IDM_TIMER_PLUS_MIN,
                tr(loc, UiKey::MenuTimerPlusMinute),
            );
            append_str_item(
                hpresenter_menu,
                false,
                IDM_TIMER_RESET,
                tr(loc, UiKey::MenuTimerReset),
            );
            let _ = AppendMenuW(hpresenter_menu, MF_SEPARATOR, 0, None);
            for (cmd, checked, key) in [
                (IDM_TOGGLE_LOUPE, state.loupe_enabled, UiKey::MenuLoupe),
                (
                    IDM_TOGGLE_RIPPLES,
                    state.click_ripples,
                    UiKey::MenuClickRipples,
                ),
                (
                    IDM_TOGGLE_CURSOR_RING,
                    state.cursor_ring,
                    UiKey::MenuCursorRing,
                ),
                (
                    IDM_TOGGLE_ACTION_HUD,
                    state.presenter_hud,
                    UiKey::MenuPresenterHud,
                ),
            ] {
                append_str_item(hpresenter_menu, checked, cmd, tr(loc, key));
            }

            append_popup_menu(
                hmenu,
                hpresenter_menu,
                tr(loc, UiKey::MenuGroupPresenterStudio),
            );
        }

        // Group 2C: Export & Save submenu
        if let Ok(hexport_menu) = CreatePopupMenu() {
            append_str_item(
                hexport_menu,
                false,
                IDM_SCREENSHOT,
                tr(loc, UiKey::MenuScreenshotClipboard),
            );
            append_str_item(
                hexport_menu,
                false,
                IDM_SAVE_PNG,
                tr(loc, UiKey::ToolSavePng),
            );
            append_str_item(
                hexport_menu,
                false,
                IDM_EXPORT_PDF,
                tr(loc, UiKey::MenuExportPdf),
            );
            let _ = AppendMenuW(hexport_menu, MF_SEPARATOR, 0, None);
            append_str_item(
                hexport_menu,
                false,
                IDM_CLEAR_BOARD,
                tr(loc, UiKey::MenuClearBoard),
            );
            append_popup_menu(hmenu, hexport_menu, tr(loc, UiKey::MenuGroupExportSave));
        }
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);

        // Group 3: Configuration, Appearance & Documentation
        append_str_item(
            hmenu,
            false,
            IDM_OPEN_SETTINGS,
            tr(loc, UiKey::MenuSettingsShortcuts),
        );

        if let Ok(hsys_menu) = CreatePopupMenu() {
            if let Ok(hmon_menu) = CreatePopupMenu() {
                append_str_item(
                    hmon_menu,
                    matches!(state.monitor_target, MonitorTargetMode::ActiveMonitor),
                    IDM_MONITOR_ACTIVE,
                    tr(loc, UiKey::MonitorActive),
                );
                append_str_item(
                    hmon_menu,
                    matches!(state.monitor_target, MonitorTargetMode::AllMonitors),
                    IDM_MONITOR_ALL,
                    tr(loc, UiKey::MonitorAll),
                );
                let count = state.monitor_count.clamp(1, MAX_TRAY_MONITORS);
                for idx in 0..count {
                    let checked = matches!(state.monitor_target, MonitorTargetMode::SpecificMonitor { index } if index == idx)
                        || (matches!(state.monitor_target, MonitorTargetMode::ActiveMonitor)
                            && count == 1
                            && idx == state.active_monitor_idx);
                    let label = format_monitor_label(loc, idx + 1, idx == 0);
                    append_str_item(hmon_menu, checked, IDM_SWITCH_MONITOR_BASE + idx, &label);
                }
                append_popup_menu(hsys_menu, hmon_menu, tr(loc, UiKey::MenuMonitorTarget));
            }

            if let Ok(htheme_menu) = CreatePopupMenu() {
                for (cmd, theme, key) in [
                    (IDM_THEME_SYSTEM, ToolbarTheme::System, UiKey::ThemeSystem),
                    (IDM_THEME_DARK, ToolbarTheme::Dark, UiKey::ThemeDark),
                    (IDM_THEME_LIGHT, ToolbarTheme::Light, UiKey::ThemeLight),
                    (
                        IDM_THEME_HIGH_CONTRAST,
                        ToolbarTheme::HighContrast,
                        UiKey::ThemeHighContrast,
                    ),
                ] {
                    append_str_item(htheme_menu, state.theme == theme, cmd, tr(loc, key));
                }
                append_popup_menu(hsys_menu, htheme_menu, tr(loc, UiKey::MenuTheme));
            }

            if let Ok(hlang_menu) = CreatePopupMenu() {
                for (cmd, lang, key) in [
                    (IDM_LANG_SYSTEM, LanguageSetting::System, UiKey::LangSystem),
                    (IDM_LANG_EN, LanguageSetting::En, UiKey::LangEnglish),
                    (IDM_LANG_ES, LanguageSetting::Es, UiKey::LangSpanish),
                ] {
                    append_str_item(hlang_menu, state.language == lang, cmd, tr(loc, key));
                }
                append_popup_menu(hsys_menu, hlang_menu, tr(loc, UiKey::MenuLanguage));
            }

            if let Ok(hprof_menu) = CreatePopupMenu() {
                for (cmd, prof) in [
                    (IDM_PROFILE_AUTO, PerformanceProfile::Auto),
                    (IDM_PROFILE_ECO, PerformanceProfile::Eco),
                    (IDM_PROFILE_BALANCED, PerformanceProfile::Balanced),
                    (IDM_PROFILE_PERFORMANCE, PerformanceProfile::Performance),
                    (IDM_PROFILE_ULTRA, PerformanceProfile::Ultra),
                ] {
                    let label = format_profile_menu_label(loc, prof, state.recommended_profile);
                    append_str_item(hprof_menu, state.profile == prof, cmd, &label);
                }
                append_popup_menu(
                    hsys_menu,
                    hprof_menu,
                    tr(loc, UiKey::MenuPerformanceProfile),
                );
            }

            if let Ok(hfps_menu) = CreatePopupMenu() {
                append_str_item(
                    hfps_menu,
                    state.target_fps == TARGET_FPS_AUTO,
                    IDM_FPS_AUTO,
                    &format_refresh_auto_label(loc, state.active_monitor_hz),
                );
                for (cmd, fps, key) in [
                    (IDM_FPS_60, 60u16, UiKey::Refresh60),
                    (IDM_FPS_120, 120u16, UiKey::Refresh120),
                    (IDM_FPS_144, 144u16, UiKey::Refresh144),
                    (IDM_FPS_240, 240u16, UiKey::Refresh240),
                    (IDM_FPS_360, 360u16, UiKey::Refresh360),
                    (
                        IDM_FPS_UNCAPPED,
                        TARGET_FPS_UNCAPPED,
                        UiKey::RefreshUncapped,
                    ),
                ] {
                    append_str_item(hfps_menu, state.target_fps == fps, cmd, tr(loc, key));
                }
                append_popup_menu(hsys_menu, hfps_menu, tr(loc, UiKey::MenuRefreshRate));
            }

            let _ = AppendMenuW(hsys_menu, MF_SEPARATOR, 0, None);
            for (cmd, checked, key) in [
                (
                    IDM_TOGGLE_AUTO_HIDE,
                    state.auto_hide_while_drawing,
                    UiKey::MenuAutoHideDrawing,
                ),
                (
                    IDM_TOGGLE_REDUCED_MOTION,
                    state.reduced_motion,
                    UiKey::MenuReducedMotion,
                ),
                (IDM_TOGGLE_AUTOSTART, state.autostart, UiKey::MenuAutostart),
            ] {
                append_str_item(hsys_menu, checked, cmd, tr(loc, key));
            }

            append_popup_menu(hmenu, hsys_menu, tr(loc, UiKey::MenuGroupAppearanceSystem));
        }

        append_str_item(
            hmenu,
            false,
            IDM_OPEN_USER_MANUAL,
            tr(loc, UiKey::MenuOpenUserManual),
        );
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);

        // Group 4: Diagnostics, License & Exit
        append_str_item(
            hmenu,
            false,
            IDM_EXPORT_DIAG,
            tr(loc, UiKey::MenuExportDiagnostics),
        );
        // Opens Settings, where a license can be activated.
        append_str_item(
            hmenu,
            false,
            IDM_ACCOUNT_STATUS,
            account_badge_label(loc, state.account_badge),
        );
        append_str_item(hmenu, false, IDM_QUIT, tr(loc, UiKey::MenuQuitCapInk));

        Some(hmenu)
    }
}

fn fill_tray_tip(nid: &mut NOTIFYICONDATAW, locale: Locale) {
    nid.szTip.fill(0);
    let tip = to_wide_z(tr(locale, UiKey::TrayAppTooltip));
    let copy_len = tip.len().min(nid.szTip.len());
    nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
    if let Some(last) = nid.szTip.last_mut() {
        *last = 0;
    }
}

impl TrayIcon {
    /// Registers a localized Win32 system tray icon bound to `hwnd` (`WM_APP_TRAY`).
    pub fn create_localized(hwnd: HWND, locale: Locale) -> Result<Self, PlatformError> {
        // SAFETY: `w!` yields a static NUL-terminated UTF-16 `TaskbarCreated` string.
        let taskbar_created_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        let custom_hicon = create_tray_app_icon();
        let hicon = custom_hicon.unwrap_or_else(|| {
            // SAFETY: Falling back to standard Win32 application icon handle if embedded icon fails.
            unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default()
        });

        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ICON_ID,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: hicon,
            ..Default::default()
        };
        fill_tray_tip(&mut nid, locale);

        // SAFETY: `nid` is fully initialized with `cbSize`, valid `hWnd`, and null-terminated `szTip`.
        let added = unsafe { Shell_NotifyIconW(NIM_ADD, &nid) }.as_bool();
        if !added {
            if let Some(h) = custom_hicon {
                // SAFETY: Releasing owned HICON on Shell_NotifyIconW registration failure.
                unsafe {
                    let _ = DestroyIcon(h);
                }
            }
            return Err(PlatformError::Os(
                "Shell_NotifyIconW(NIM_ADD) failed".into(),
            ));
        }

        Ok(Self {
            nid,
            added,
            taskbar_created_msg,
            custom_hicon,
        })
    }

    /// Creates a tray icon attached to `hwnd` using the default English locale.
    pub fn create(hwnd: HWND) -> Result<Self, PlatformError> {
        Self::create_localized(hwnd, Locale::En)
    }

    /// Re-adds the tray icon when `msg` is the registered `TaskbarCreated` broadcast.
    pub fn handle_taskbar_created(&mut self, msg: u32) -> bool {
        if self.taskbar_created_msg == 0 || msg != self.taskbar_created_msg {
            return false;
        }
        self.nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        // SAFETY: Re-registering the initialized `NOTIFYICONDATAW` after Explorer restarted.
        self.added = unsafe { Shell_NotifyIconW(NIM_ADD, &self.nid) }.as_bool();
        true
    }

    /// Updates the system tray tooltip text when UI language changes at runtime.
    pub fn update_tooltip(&mut self, locale: Locale) {
        if !self.added {
            return;
        }
        fill_tray_tip(&mut self.nid, locale);
        self.nid.uFlags = NIF_TIP;
        // SAFETY: Updating tooltip text on live `NOTIFYICONDATAW` via `NIM_MODIFY`.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &self.nid);
        }
        self.nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    }

    /// Displays the Win32 context menu at the cursor position and returns the chosen `TrayAction`.
    pub fn show_context_menu(hwnd: HWND, state: TrayMenuState) -> Option<TrayAction> {
        let hmenu = build_context_menu(&state)?;
        // SAFETY: Tracking and destroying a transient Win32 popup menu created by `build_context_menu`.
        unsafe {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(
                hmenu,
                TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
                pt.x,
                pt.y,
                None,
                hwnd,
                None,
            );
            let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(hmenu);

            map_menu_id_to_action_with_font(cmd.0 as usize, &state.text_font_family)
        }
    }
}

pub(crate) fn map_menu_id_to_action_with_font(
    cmd_id: usize,
    current_custom_font: &str,
) -> Option<TrayAction> {
    if cmd_id == IDM_TEXT_FONT_CUSTOM {
        return Some(TrayAction::SetTextFont(sanitize_font_family(
            current_custom_font,
        )));
    }
    if (IDM_TEXT_FONT_BASE..IDM_TEXT_FONT_BASE + PRESET_FONT_FAMILIES.len()).contains(&cmd_id) {
        let idx = cmd_id - IDM_TEXT_FONT_BASE;
        return Some(TrayAction::SetTextFont(
            PRESET_FONT_FAMILIES[idx].to_owned(),
        ));
    }
    match cmd_id {
        IDM_TOGGLE_TEXT_BACKDROP => Some(TrayAction::ToggleTextBackdrop),
        IDM_TOGGLE_TEXT_BOLD => Some(TrayAction::ToggleTextBold),
        IDM_TOGGLE_TEXT_ITALIC => Some(TrayAction::ToggleTextItalic),
        _ => map_menu_id_to_action(cmd_id),
    }
}

pub(crate) fn map_menu_id_to_action(cmd_id: usize) -> Option<TrayAction> {
    if (IDM_TEXT_FONT_BASE..IDM_TEXT_FONT_BASE + PRESET_FONT_FAMILIES.len()).contains(&cmd_id) {
        let idx = cmd_id - IDM_TEXT_FONT_BASE;
        return Some(TrayAction::SetTextFont(
            PRESET_FONT_FAMILIES[idx].to_owned(),
        ));
    }
    match cmd_id {
        IDM_TOGGLE_OVERLAY => Some(TrayAction::ToggleOverlay),
        IDM_TOGGLE_CLICK_THROUGH => Some(TrayAction::ToggleClickThrough),
        IDM_TOGGLE_TOOLBAR_CAPTURE => Some(TrayAction::ToggleToolbarCaptureVisibility),
        IDM_FREEZE_ZOOM => Some(TrayAction::ToggleFreezeZoom),
        IDM_BOARD_TRANSPARENT => Some(TrayAction::SetBoardMode(BoardMode::Transparent)),
        IDM_BOARD_WHITEBOARD => Some(TrayAction::SetBoardMode(BoardMode::Whiteboard)),
        IDM_BOARD_BLACKBOARD => Some(TrayAction::SetBoardMode(BoardMode::Blackboard)),
        IDM_BOARD_CUSTOM_COLOR => Some(TrayAction::SetBoardMode(BoardMode::CustomColor)),
        IDM_BOARD_COLOR_SLATE => Some(TrayAction::SetCustomBoardColor(BOARD_COLOR_SLATE)),
        IDM_BOARD_COLOR_NAVY => Some(TrayAction::SetCustomBoardColor(BOARD_COLOR_NAVY)),
        IDM_BOARD_COLOR_FOREST => Some(TrayAction::SetCustomBoardColor(BOARD_COLOR_FOREST)),
        IDM_BOARD_COLOR_WARM => Some(TrayAction::SetCustomBoardColor(BOARD_COLOR_WARM)),
        IDM_BOARD_COLOR_PAPER => Some(TrayAction::SetCustomBoardColor(BOARD_COLOR_PAPER)),
        IDM_GRID_NONE => Some(TrayAction::SetGridStyle(GridStyle::Blank)),
        IDM_GRID_DOTS => Some(TrayAction::SetGridStyle(GridStyle::Dots)),
        IDM_GRID_LINED => Some(TrayAction::SetGridStyle(GridStyle::Ruled)),
        IDM_GRID_GRID => Some(TrayAction::SetGridStyle(GridStyle::Grid)),
        IDM_FADING_TOGGLE => Some(TrayAction::ToggleFadingInk),
        IDM_FADING_DUR_1500 => Some(TrayAction::SetFadingLifetimeMs(1_500)),
        IDM_FADING_DUR_3000 => Some(TrayAction::SetFadingLifetimeMs(3_000)),
        IDM_FADING_DUR_5000 => Some(TrayAction::SetFadingLifetimeMs(5_000)),
        IDM_FADING_DUR_8000 => Some(TrayAction::SetFadingLifetimeMs(8_000)),
        IDM_AUTO_SAVE_SESSIONS => Some(TrayAction::ToggleAutoSaveSessions),
        IDM_SPOTLIGHT_FOLLOW => Some(TrayAction::ToggleSpotlightFollowCursor),
        IDM_SPOTLIGHT_DIM_LIGHT => Some(TrayAction::SetSpotlightDimOpacity(0.35)),
        IDM_SPOTLIGHT_DIM_BALANCED => Some(TrayAction::SetSpotlightDimOpacity(0.55)),
        IDM_SPOTLIGHT_DIM_DEEP => Some(TrayAction::SetSpotlightDimOpacity(0.72)),
        IDM_SPOTLIGHT_DIM_CINEMA => Some(TrayAction::SetSpotlightDimOpacity(0.85)),
        IDM_HALO_SHAPE_CIRCLE => Some(TrayAction::SetCursorHaloShape(CursorHighlightShape::Circle)),
        IDM_HALO_SHAPE_SQUIRCLE => Some(TrayAction::SetCursorHaloShape(
            CursorHighlightShape::Squircle,
        )),
        IDM_HALO_STYLE_SOLID => Some(TrayAction::SetCursorHaloDashed(false)),
        IDM_HALO_STYLE_DASHED => Some(TrayAction::SetCursorHaloDashed(true)),
        IDM_MONITOR_ALL => Some(TrayAction::SetMonitorTarget(MonitorTargetMode::AllMonitors)),
        IDM_MONITOR_ACTIVE => Some(TrayAction::SetMonitorTarget(
            MonitorTargetMode::ActiveMonitor,
        )),
        IDM_THEME_SYSTEM => Some(TrayAction::SetTheme(ToolbarTheme::System)),
        IDM_THEME_DARK => Some(TrayAction::SetTheme(ToolbarTheme::Dark)),
        IDM_THEME_LIGHT => Some(TrayAction::SetTheme(ToolbarTheme::Light)),
        IDM_THEME_HIGH_CONTRAST => Some(TrayAction::SetTheme(ToolbarTheme::HighContrast)),
        IDM_LANG_SYSTEM => Some(TrayAction::SetLanguage(LanguageSetting::System)),
        IDM_LANG_EN => Some(TrayAction::SetLanguage(LanguageSetting::En)),
        IDM_LANG_ES => Some(TrayAction::SetLanguage(LanguageSetting::Es)),
        IDM_PROFILE_AUTO => Some(TrayAction::SetProfile(PerformanceProfile::Auto)),
        IDM_PROFILE_ECO => Some(TrayAction::SetProfile(PerformanceProfile::Eco)),
        IDM_PROFILE_BALANCED => Some(TrayAction::SetProfile(PerformanceProfile::Balanced)),
        IDM_PROFILE_PERFORMANCE => Some(TrayAction::SetProfile(PerformanceProfile::Performance)),
        IDM_PROFILE_ULTRA => Some(TrayAction::SetProfile(PerformanceProfile::Ultra)),
        IDM_FPS_AUTO => Some(TrayAction::SetTargetFps(TARGET_FPS_AUTO)),
        IDM_FPS_60 => Some(TrayAction::SetTargetFps(60)),
        IDM_FPS_120 => Some(TrayAction::SetTargetFps(120)),
        IDM_FPS_144 => Some(TrayAction::SetTargetFps(144)),
        IDM_FPS_240 => Some(TrayAction::SetTargetFps(240)),
        IDM_FPS_360 => Some(TrayAction::SetTargetFps(360)),
        IDM_FPS_UNCAPPED => Some(TrayAction::SetTargetFps(TARGET_FPS_UNCAPPED)),
        IDM_WIDTH_XS => Some(TrayAction::SetStrokeWidthPreset(0)),
        IDM_WIDTH_S => Some(TrayAction::SetStrokeWidthPreset(1)),
        IDM_WIDTH_M => Some(TrayAction::SetStrokeWidthPreset(2)),
        IDM_WIDTH_L => Some(TrayAction::SetStrokeWidthPreset(3)),
        IDM_WIDTH_XL => Some(TrayAction::SetStrokeWidthPreset(4)),
        IDM_TOGGLE_SHAPE_FILL => Some(TrayAction::ToggleShapeFilled),
        IDM_STROKE_SOLID => Some(TrayAction::SetStrokeStyle(StrokeStyleKind::Solid)),
        IDM_STROKE_DASHED => Some(TrayAction::SetStrokeStyle(StrokeStyleKind::Dashed)),
        IDM_STROKE_DOTTED => Some(TrayAction::SetStrokeStyle(StrokeStyleKind::Dotted)),
        IDM_TOOL_ERASER_STROKE => Some(TrayAction::SelectTool(ToolKind::EraserStroke)),
        IDM_TOOL_ERASER_AREA => Some(TrayAction::SelectTool(ToolKind::EraserArea)),
        IDM_OPEN_SETTINGS | IDM_ACCOUNT_STATUS => Some(TrayAction::OpenSettings),
        IDM_OPEN_USER_MANUAL => Some(TrayAction::OpenUserManual),
        IDM_TOGGLE_REDUCED_MOTION => Some(TrayAction::ToggleReducedMotion),
        IDM_TOGGLE_AUTO_HIDE => Some(TrayAction::ToggleAutoHide),
        IDM_TOGGLE_CURSOR_RING => Some(TrayAction::ToggleCursorRing),
        IDM_TOGGLE_RIPPLES => Some(TrayAction::ToggleClickRipples),
        IDM_TOGGLE_ACTION_HUD => Some(TrayAction::TogglePresenterHud),
        IDM_TOGGLE_TIMER => Some(TrayAction::ToggleTimer),
        IDM_TIMER_PLUS_MIN => Some(TrayAction::TimerPlusMinute),
        IDM_TIMER_RESET => Some(TrayAction::TimerReset),
        IDM_TOGGLE_LOUPE => Some(TrayAction::ToggleLoupe),
        IDM_TOGGLE_RAINBOW => Some(TrayAction::ToggleRainbowInk),
        IDM_HALO_TOGGLE => Some(TrayAction::ToggleCursorHighlight),
        IDM_HALO_COLOR_AMBER => Some(TrayAction::SetCursorHaloColor(HALO_COLOR_AMBER)),
        IDM_HALO_COLOR_BLUE => Some(TrayAction::SetCursorHaloColor(HALO_COLOR_BLUE)),
        IDM_HALO_COLOR_PINK => Some(TrayAction::SetCursorHaloColor(HALO_COLOR_PINK)),
        IDM_HALO_COLOR_GREEN => Some(TrayAction::SetCursorHaloColor(HALO_COLOR_GREEN)),
        IDM_HALO_SIZE_SMALL => Some(TrayAction::SetCursorHaloRadius(20.0)),
        IDM_HALO_SIZE_MEDIUM => Some(TrayAction::SetCursorHaloRadius(28.0)),
        IDM_HALO_SIZE_LARGE => Some(TrayAction::SetCursorHaloRadius(40.0)),
        IDM_KEYCAST_TOGGLE => Some(TrayAction::ToggleKeyCastHud),
        IDM_KEYCAST_MOUSE_CLICKS => Some(TrayAction::ToggleKeyCastMouseClicks),
        IDM_KEYCAST_ACTION_LABELS => Some(TrayAction::ToggleKeyCastActionLabel),
        IDM_KEYCAST_COMPACT_SYMBOLS => Some(TrayAction::ToggleKeyCastCompactSymbols),
        IDM_KEYCAST_STYLE_KEYCAP3D => Some(TrayAction::SetKeyCastStyle(KeyCastStyle::Keycap3D)),
        IDM_KEYCAST_STYLE_GLASS => Some(TrayAction::SetKeyCastStyle(KeyCastStyle::GlassPill)),
        IDM_KEYCAST_STYLE_LIGHT => Some(TrayAction::SetKeyCastStyle(KeyCastStyle::LightCard)),
        IDM_KEYCAST_STYLE_CHAT => Some(TrayAction::SetKeyCastStyle(KeyCastStyle::ChatBubble)),
        IDM_KEYCAST_STYLE_MINIMAL => Some(TrayAction::SetKeyCastStyle(KeyCastStyle::MinimalTape)),
        IDM_KEYCAST_STYLE_CONTRAST => Some(TrayAction::SetKeyCastStyle(KeyCastStyle::HighContrast)),
        IDM_KEYCAST_SIZE_SMALL => Some(TrayAction::SetKeyCastScalePct(85)),
        IDM_KEYCAST_SIZE_MEDIUM => Some(TrayAction::SetKeyCastScalePct(100)),
        IDM_KEYCAST_SIZE_LARGE => Some(TrayAction::SetKeyCastScalePct(125)),
        IDM_KEYCAST_SIZE_XL => Some(TrayAction::SetKeyCastScalePct(145)),
        IDM_KEYCAST_DUR_1000 => Some(TrayAction::SetKeyCastDurationMs(1_000)),
        IDM_KEYCAST_DUR_1600 => Some(TrayAction::SetKeyCastDurationMs(1_600)),
        IDM_KEYCAST_DUR_2500 => Some(TrayAction::SetKeyCastDurationMs(2_500)),
        IDM_KEYCAST_DUR_4000 => Some(TrayAction::SetKeyCastDurationMs(4_000)),
        IDM_KEYCAST_POS_BOTTOM_CENTER => Some(TrayAction::SetKeyCastPosition(
            KeyCastPosition::BottomCenter,
        )),
        IDM_KEYCAST_POS_BOTTOM_LEFT => {
            Some(TrayAction::SetKeyCastPosition(KeyCastPosition::BottomLeft))
        }
        IDM_KEYCAST_POS_BOTTOM_RIGHT => {
            Some(TrayAction::SetKeyCastPosition(KeyCastPosition::BottomRight))
        }
        IDM_KEYCAST_POS_TOP_CENTER => {
            Some(TrayAction::SetKeyCastPosition(KeyCastPosition::TopCenter))
        }
        IDM_KEYCAST_POS_TOP_LEFT => Some(TrayAction::SetKeyCastPosition(KeyCastPosition::TopLeft)),
        IDM_KEYCAST_POS_TOP_RIGHT => {
            Some(TrayAction::SetKeyCastPosition(KeyCastPosition::TopRight))
        }
        IDM_CAMERA_TOGGLE => Some(TrayAction::ToggleCameraBubble),
        IDM_CAMERA_SHAPE_CIRCLE => Some(TrayAction::SetCameraShape(CameraShape::Circle)),
        IDM_CAMERA_SHAPE_SQUARE => Some(TrayAction::SetCameraShape(CameraShape::RoundedSquare)),
        IDM_CAMERA_SHAPE_SQUIRCLE => Some(TrayAction::SetCameraShape(CameraShape::Squircle)),
        IDM_CAMERA_SHAPE_OVAL => Some(TrayAction::SetCameraShape(CameraShape::Oval)),
        IDM_CAMERA_SHAPE_PORTRAIT => Some(TrayAction::SetCameraShape(CameraShape::Portrait)),
        IDM_CAMERA_SHAPE_WIDE => Some(TrayAction::SetCameraShape(CameraShape::Wide16x9)),
        IDM_CAMERA_ZOOM_100 => Some(TrayAction::SetCameraZoom(1.0)),
        IDM_CAMERA_ZOOM_150 => Some(TrayAction::SetCameraZoom(1.5)),
        IDM_CAMERA_ZOOM_200 => Some(TrayAction::SetCameraZoom(2.0)),
        IDM_CAMERA_ZOOM_250 => Some(TrayAction::SetCameraZoom(2.5)),
        IDM_CAMERA_FILTER_NONE => Some(TrayAction::SetCameraFilter(CameraFilter::None)),
        IDM_CAMERA_FILTER_WARM => Some(TrayAction::SetCameraFilter(CameraFilter::Warm)),
        IDM_CAMERA_FILTER_COOL => Some(TrayAction::SetCameraFilter(CameraFilter::Cool)),
        IDM_CAMERA_FILTER_STUDIO => Some(TrayAction::SetCameraFilter(CameraFilter::StudioContrast)),
        IDM_CAMERA_FILTER_BW => Some(TrayAction::SetCameraFilter(CameraFilter::BlackAndWhite)),
        IDM_CAMERA_RING_OFF => Some(TrayAction::SetCameraRingLight(CameraRingLight::Off)),
        IDM_CAMERA_RING_DAYLIGHT => Some(TrayAction::SetCameraRingLight(CameraRingLight::Daylight)),
        IDM_CAMERA_RING_WARM => Some(TrayAction::SetCameraRingLight(CameraRingLight::Warm)),
        IDM_CAMERA_RING_SOFT => Some(TrayAction::SetCameraRingLight(CameraRingLight::SoftGlow)),
        IDM_CAMERA_MIRROR => Some(TrayAction::ToggleCameraMirror),
        IDM_CAMERA_BORDER => Some(TrayAction::ToggleCameraBorder),
        IDM_CAMERA_SHADOW => Some(TrayAction::ToggleCameraShadow),
        IDM_CAMERA_LABEL => Some(TrayAction::ToggleCameraLabel),
        IDM_CAMERA_EXCLUDE_CAPTURE => Some(TrayAction::ToggleCameraExcludeCapture),
        IDM_CAMERA_OPACITY_100 => Some(TrayAction::SetCameraOpacity(1.0)),
        IDM_CAMERA_OPACITY_85 => Some(TrayAction::SetCameraOpacity(0.85)),
        IDM_CAMERA_OPACITY_70 => Some(TrayAction::SetCameraOpacity(0.70)),
        IDM_CAMERA_OPACITY_50 => Some(TrayAction::SetCameraOpacity(0.50)),
        IDM_KEYCAST_OPACITY_100 => Some(TrayAction::SetKeyCastOpacityPct(100)),
        IDM_KEYCAST_OPACITY_85 => Some(TrayAction::SetKeyCastOpacityPct(85)),
        IDM_KEYCAST_OPACITY_70 => Some(TrayAction::SetKeyCastOpacityPct(70)),
        IDM_KEYCAST_ROWS_2 => Some(TrayAction::SetKeyCastMaxVisible(2)),
        IDM_KEYCAST_ROWS_3 => Some(TrayAction::SetKeyCastMaxVisible(3)),
        IDM_KEYCAST_ROWS_4 => Some(TrayAction::SetKeyCastMaxVisible(4)),
        IDM_KEYCAST_ROWS_5 => Some(TrayAction::SetKeyCastMaxVisible(5)),
        IDM_CAMERA_SIZE_SMALL => camera_bubble_size_dip(0).map(TrayAction::SetCameraSize),
        IDM_CAMERA_SIZE_MEDIUM => camera_bubble_size_dip(1).map(TrayAction::SetCameraSize),
        IDM_CAMERA_SIZE_LARGE => camera_bubble_size_dip(2).map(TrayAction::SetCameraSize),
        IDM_CAMERA_SIZE_XL => camera_bubble_size_dip(3).map(TrayAction::SetCameraSize),
        IDM_CAMERA_CORNER => Some(TrayAction::CycleCameraCorner),
        id if (IDM_CAMERA_DEVICE_BASE..IDM_CAMERA_DEVICE_BASE + MAX_TRAY_CAMERAS).contains(&id) => {
            Some(TrayAction::SetCameraDevice(
                (id - IDM_CAMERA_DEVICE_BASE) as u32,
            ))
        }
        IDM_TOGGLE_AUTOSTART => Some(TrayAction::ToggleAutostart),
        IDM_SCREENSHOT => Some(TrayAction::ScreenshotClipboard),
        IDM_SAVE_PNG => Some(TrayAction::SaveSnapshotPng),
        IDM_EXPORT_PDF => Some(TrayAction::ExportPdf),
        IDM_EXPORT_DIAG => Some(TrayAction::ExportDiagnostics),
        IDM_CLEAR_BOARD => Some(TrayAction::ClearBoard),
        IDM_QUIT => Some(TrayAction::Quit),
        id if (IDM_SWITCH_MONITOR_BASE..IDM_SWITCH_MONITOR_BASE + MAX_TRAY_MONITORS)
            .contains(&id) =>
        {
            Some(TrayAction::SwitchMonitor(id - IDM_SWITCH_MONITOR_BASE))
        }
        _ => None,
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if self.added {
            // SAFETY: Removing previously added system tray icon before HWND teardown.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &self.nid);
            }
            self.added = false;
        }
        if let Some(hicon) = self.custom_hicon.take() {
            // SAFETY: Destroying owned HICON created by `create_embedded_app_icon`.
            unsafe {
                let _ = DestroyIcon(hicon);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_menu_id_mapping_covers_all_actions_and_rejects_unknown() {
        assert_eq!(
            map_menu_id_to_action(IDM_TOGGLE_OVERLAY),
            Some(TrayAction::ToggleOverlay)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_TOGGLE_CLICK_THROUGH),
            Some(TrayAction::ToggleClickThrough)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_TOGGLE_TOOLBAR_CAPTURE),
            Some(TrayAction::ToggleToolbarCaptureVisibility)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_FREEZE_ZOOM),
            Some(TrayAction::ToggleFreezeZoom)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_BOARD_TRANSPARENT),
            Some(TrayAction::SetBoardMode(BoardMode::Transparent))
        );
        assert_eq!(
            map_menu_id_to_action(IDM_BOARD_WHITEBOARD),
            Some(TrayAction::SetBoardMode(BoardMode::Whiteboard))
        );
        assert_eq!(
            map_menu_id_to_action(IDM_BOARD_BLACKBOARD),
            Some(TrayAction::SetBoardMode(BoardMode::Blackboard))
        );
        assert_eq!(
            map_menu_id_to_action(IDM_MONITOR_ALL),
            Some(TrayAction::SetMonitorTarget(MonitorTargetMode::AllMonitors))
        );
        assert_eq!(
            map_menu_id_to_action(IDM_MONITOR_ACTIVE),
            Some(TrayAction::SetMonitorTarget(
                MonitorTargetMode::ActiveMonitor
            ))
        );
        assert_eq!(
            map_menu_id_to_action(IDM_THEME_LIGHT),
            Some(TrayAction::SetTheme(ToolbarTheme::Light))
        );
        assert_eq!(
            map_menu_id_to_action(IDM_THEME_HIGH_CONTRAST),
            Some(TrayAction::SetTheme(ToolbarTheme::HighContrast))
        );
        assert_eq!(
            map_menu_id_to_action(IDM_LANG_ES),
            Some(TrayAction::SetLanguage(LanguageSetting::Es))
        );
        assert_eq!(
            map_menu_id_to_action(IDM_PROFILE_ULTRA),
            Some(TrayAction::SetProfile(PerformanceProfile::Ultra))
        );
        assert_eq!(
            map_menu_id_to_action(IDM_FPS_AUTO),
            Some(TrayAction::SetTargetFps(TARGET_FPS_AUTO))
        );
        assert_eq!(
            map_menu_id_to_action(IDM_FPS_240),
            Some(TrayAction::SetTargetFps(240))
        );
        assert_eq!(
            map_menu_id_to_action(IDM_FPS_UNCAPPED),
            Some(TrayAction::SetTargetFps(TARGET_FPS_UNCAPPED))
        );
        assert_eq!(
            map_menu_id_to_action(IDM_TOGGLE_SHAPE_FILL),
            Some(TrayAction::ToggleShapeFilled)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_STROKE_DASHED),
            Some(TrayAction::SetStrokeStyle(StrokeStyleKind::Dashed))
        );
        assert_eq!(
            map_menu_id_to_action(IDM_OPEN_SETTINGS),
            Some(TrayAction::OpenSettings)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_OPEN_USER_MANUAL),
            Some(TrayAction::OpenUserManual)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_TOGGLE_REDUCED_MOTION),
            Some(TrayAction::ToggleReducedMotion)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_TOGGLE_AUTO_HIDE),
            Some(TrayAction::ToggleAutoHide)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_TOGGLE_CURSOR_RING),
            Some(TrayAction::ToggleCursorRing)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_TOGGLE_AUTOSTART),
            Some(TrayAction::ToggleAutostart)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_SCREENSHOT),
            Some(TrayAction::ScreenshotClipboard)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_SAVE_PNG),
            Some(TrayAction::SaveSnapshotPng)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_EXPORT_PDF),
            Some(TrayAction::ExportPdf)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_EXPORT_DIAG),
            Some(TrayAction::ExportDiagnostics)
        );
        assert_eq!(
            map_menu_id_to_action(IDM_CLEAR_BOARD),
            Some(TrayAction::ClearBoard)
        );
        assert_eq!(map_menu_id_to_action(IDM_QUIT), Some(TrayAction::Quit));
        for idx in 0..MAX_TRAY_MONITORS {
            assert_eq!(
                map_menu_id_to_action(IDM_SWITCH_MONITOR_BASE + idx),
                Some(TrayAction::SwitchMonitor(idx))
            );
        }
        assert_eq!(
            map_menu_id_to_action(IDM_SWITCH_MONITOR_BASE + MAX_TRAY_MONITORS),
            None
        );
        assert_eq!(map_menu_id_to_action(0), None);
        assert_eq!(map_menu_id_to_action(9999), None);
    }

    #[test]
    fn embedded_app_icon_png_and_hicon_creation_succeed() {
        assert!(EMBEDDED_APP_ICON_PNG.len() > 26);
        assert_eq!(
            &EMBEDDED_APP_ICON_PNG[0..8],
            &[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n']
        );
        let hicon = create_embedded_app_icon().expect("embedded 32x32 PNG should create HICON");
        assert!(!hicon.is_invalid());
        // SAFETY: Destroying test HICON created via `create_embedded_app_icon`.
        unsafe {
            DestroyIcon(hicon).expect("DestroyIcon should succeed");
        }
        let htray = create_tray_app_icon().expect("embedded 48x48 PNG should create tray HICON");
        assert!(!htray.is_invalid());
        // SAFETY: Destroying test HICON created via `create_tray_app_icon`.
        unsafe {
            DestroyIcon(htray).expect("DestroyIcon should succeed");
        }
    }

    struct HiddenTrayOwnerHwnd(HWND);

    impl HiddenTrayOwnerHwnd {
        fn new() -> Self {
            use windows::Win32::System::LibraryLoader::GetModuleHandleW;
            use windows::Win32::UI::WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, RegisterClassW, WNDCLASSW, WS_POPUP,
            };

            // SAFETY: Creating an unshown WS_POPUP owner HWND for TrayIcon registration tests.
            unsafe {
                let hinstance = GetModuleHandleW(None)
                    .expect("GetModuleHandleW should succeed")
                    .into();
                // SAFETY: Test owner window proc forwards default Win32 messages safely.
                unsafe extern "system" fn test_tray_owner_wnd_proc(
                    h: HWND,
                    m: u32,
                    w: WPARAM,
                    l: LPARAM,
                ) -> windows::Win32::Foundation::LRESULT {
                    // SAFETY: Delegating unhandled test window messages to `DefWindowProcW`.
                    unsafe { DefWindowProcW(h, m, w, l) }
                }
                let class_name = w!("CapInkTrayTestOwner");
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(test_tray_owner_wnd_proc),
                    hInstance: hinstance,
                    lpszClassName: class_name,
                    ..Default::default()
                };
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(
                    Default::default(),
                    class_name,
                    w!("CapInk Tray Test Owner"),
                    WS_POPUP,
                    0,
                    0,
                    64,
                    64,
                    None,
                    None,
                    Some(hinstance),
                    None,
                )
                .expect("hidden tray test owner CreateWindowExW should succeed");
                Self(hwnd)
            }
        }
    }

    impl Drop for HiddenTrayOwnerHwnd {
        fn drop(&mut self) {
            use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, IsWindow};
            // SAFETY: Destroying owned hidden test HWND if still alive.
            unsafe {
                if IsWindow(Some(self.0)).as_bool() {
                    let _ = DestroyWindow(self.0);
                }
            }
        }
    }

    #[test]
    fn tray_context_menu_verifies_submenus_localization_and_checked_states() {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetMenuItemCount, GetMenuState, GetSubMenu, MF_BYCOMMAND,
        };

        let is_checked = |hmenu: HMENU, cmd_id: usize| -> bool {
            // SAFETY: Querying Win32 menu item state on live HMENU built by `build_context_menu`.
            let state = unsafe { GetMenuState(hmenu, cmd_id as u32, MF_BYCOMMAND) };
            assert_ne!(state, u32::MAX, "menu item {cmd_id} missing from HMENU");
            (state & MF_CHECKED.0) != 0
        };

        let state1 = TrayMenuState {
            overlay_visible: true,
            click_through: false,
            toolbar_excluded_from_capture: true,
            frozen: false,
            board_mode: BoardMode::Whiteboard,
            custom_board_color: BOARD_COLOR_SLATE,
            grid_style: GridStyle::Blank,
            monitor_count: 3,
            active_monitor_idx: 1,
            monitor_target: MonitorTargetMode::SpecificMonitor { index: 1 },
            theme: ToolbarTheme::Light,
            language: LanguageSetting::Es,
            profile: PerformanceProfile::Ultra,
            recommended_profile: PerformanceProfile::Performance,
            target_fps: 240,
            active_monitor_hz: 144,
            reduced_motion: true,
            auto_hide_while_drawing: true,
            cursor_ring: false,
            click_ripples: true,
            presenter_hud: true,
            timer_visible: true,
            loupe_enabled: true,
            rainbow_ink: true,
            fading_ink: true,
            fading_lifetime_ms: 3_000,
            auto_save_sessions: true,
            spotlight_follow_cursor: true,
            spotlight_dim_opacity: 0.72,
            active_pen_width_dip: 8.0,
            active_tool: ToolKind::EraserArea,
            shape_filled: true,
            stroke_style: StrokeStyleKind::Dashed,
            text_font_family: "Consolas".to_owned(),
            text_bold: true,
            text_italic: false,
            text_background_pill: true,
            account_badge: AccountLicenseBadge::ProAutoUpdate,
            cursor_highlight: CursorHighlightConfig::default(),
            keycast: KeyCastConfig::default(),
            camera_active: false,
            camera: CameraBubbleConfig::default(),
            camera_devices: vec!["Integrated Camera".to_owned()],
            autostart: true,
            locale: Locale::Es,
        };
        let hmenu1 = build_context_menu(&state1).expect("build_context_menu should succeed");
        // SAFETY: Inspecting localized submenus, check states, and cleaning up HMENU.
        unsafe {
            assert_eq!(GetMenuItemCount(Some(hmenu1)), 16);
            assert_eq!(
                GetMenuState(hmenu1, IDM_ACCOUNT_STATUS as u32, MF_BYCOMMAND) & MF_GRAYED.0,
                0
            );
            assert_eq!(
                map_menu_id_to_action(IDM_ACCOUNT_STATUS),
                Some(TrayAction::OpenSettings)
            );
            assert!(is_checked(hmenu1, IDM_TOGGLE_OVERLAY));
            assert!(!is_checked(hmenu1, IDM_TOGGLE_CLICK_THROUGH));
            assert!(is_checked(hmenu1, IDM_TOGGLE_TOOLBAR_CAPTURE));
            assert!(!is_checked(hmenu1, IDM_FREEZE_ZOOM));
            assert!(is_checked(hmenu1, IDM_TOGGLE_REDUCED_MOTION));
            assert!(is_checked(hmenu1, IDM_TOGGLE_AUTO_HIDE));
            assert!(!is_checked(hmenu1, IDM_TOGGLE_CURSOR_RING));
            assert!(is_checked(hmenu1, IDM_TOGGLE_RIPPLES));
            assert!(is_checked(hmenu1, IDM_TOGGLE_ACTION_HUD));
            assert!(is_checked(hmenu1, IDM_TOGGLE_TIMER));
            assert!(is_checked(hmenu1, IDM_TOGGLE_LOUPE));
            assert!(is_checked(hmenu1, IDM_TOGGLE_RAINBOW));
            assert!(is_checked(hmenu1, IDM_TOGGLE_AUTOSTART));

            let drawing_sub = GetSubMenu(hmenu1, 5);
            assert!(!drawing_sub.is_invalid());
            assert_eq!(GetMenuItemCount(Some(drawing_sub)), 8);

            let width_sub = GetSubMenu(drawing_sub, 1);
            assert_eq!(GetMenuItemCount(Some(width_sub)), 5);
            assert!(is_checked(width_sub, IDM_WIDTH_M));
            assert!(!is_checked(width_sub, IDM_WIDTH_XL));
            assert_eq!(
                map_menu_id_to_action(IDM_WIDTH_XL),
                Some(TrayAction::SetStrokeWidthPreset(4))
            );
            assert!(is_checked(drawing_sub, IDM_TOGGLE_SHAPE_FILL));
            let stroke_sub = GetSubMenu(drawing_sub, 3);
            assert!(!stroke_sub.is_invalid());
            assert_eq!(GetMenuItemCount(Some(stroke_sub)), 3);
            assert!(is_checked(stroke_sub, IDM_STROKE_DASHED));
            assert!(!is_checked(stroke_sub, IDM_STROKE_SOLID));
            assert_eq!(
                map_menu_id_to_action(IDM_TOOL_ERASER_STROKE),
                Some(TrayAction::SelectTool(ToolKind::EraserStroke))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_TOOL_ERASER_AREA),
                Some(TrayAction::SelectTool(ToolKind::EraserArea))
            );
            assert!(is_checked(drawing_sub, IDM_TOOL_ERASER_AREA));
            assert!(!is_checked(drawing_sub, IDM_TOOL_ERASER_STROKE));

            let text_sub = GetSubMenu(drawing_sub, 4);
            assert!(!text_sub.is_invalid());
            assert_eq!(
                GetMenuItemCount(Some(text_sub)),
                (PRESET_FONT_FAMILIES.len() + 4) as i32
            );
            assert!(is_checked(text_sub, IDM_TEXT_FONT_BASE + 1)); // Consolas
            assert!(is_checked(text_sub, IDM_TOGGLE_TEXT_BACKDROP));
            assert!(is_checked(text_sub, IDM_TOGGLE_TEXT_BOLD));
            assert!(!is_checked(text_sub, IDM_TOGGLE_TEXT_ITALIC));

            let presenter_sub = GetSubMenu(hmenu1, 6);
            assert!(!presenter_sub.is_invalid());
            assert_eq!(GetMenuItemCount(Some(presenter_sub)), 12);

            let export_sub = GetSubMenu(hmenu1, 7);
            assert!(!export_sub.is_invalid());
            assert_eq!(GetMenuItemCount(Some(export_sub)), 5);

            let sys_sub = GetSubMenu(hmenu1, 10);
            assert!(!sys_sub.is_invalid());
            assert_eq!(GetMenuItemCount(Some(sys_sub)), 9);

            let mon_sub = GetSubMenu(sys_sub, 0);
            assert!(!mon_sub.is_invalid());
            assert_eq!(GetMenuItemCount(Some(mon_sub)), 5); // Active + All + 3 monitors
            assert!(is_checked(mon_sub, IDM_SWITCH_MONITOR_BASE + 1));

            let theme_sub = GetSubMenu(sys_sub, 1);
            assert_eq!(GetMenuItemCount(Some(theme_sub)), 4);
            assert!(is_checked(theme_sub, IDM_THEME_LIGHT));

            let lang_sub = GetSubMenu(sys_sub, 2);
            assert_eq!(GetMenuItemCount(Some(lang_sub)), 3);
            assert!(is_checked(lang_sub, IDM_LANG_ES));

            let prof_sub = GetSubMenu(sys_sub, 3);
            assert_eq!(GetMenuItemCount(Some(prof_sub)), 5);
            assert!(is_checked(prof_sub, IDM_PROFILE_ULTRA));

            let fps_sub = GetSubMenu(sys_sub, 4);
            assert_eq!(GetMenuItemCount(Some(fps_sub)), 7);
            assert!(is_checked(fps_sub, IDM_FPS_240));
            assert!(!is_checked(fps_sub, IDM_FPS_AUTO));
            assert_eq!(
                map_menu_id_to_action_with_font(IDM_TEXT_FONT_BASE + 3, "JetBrains Mono"),
                Some(TrayAction::SetTextFont("Georgia".to_owned()))
            );
            assert_eq!(
                map_menu_id_to_action_with_font(IDM_TEXT_FONT_CUSTOM, "JetBrains Mono"),
                Some(TrayAction::SetTextFont("JetBrains Mono".to_owned()))
            );
            assert_eq!(
                map_menu_id_to_action_with_font(IDM_TOGGLE_TEXT_ITALIC, "Consolas"),
                Some(TrayAction::ToggleTextItalic)
            );
            assert_eq!(
                map_menu_id_to_action(IDM_HALO_TOGGLE),
                Some(TrayAction::ToggleCursorHighlight)
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_SHAPE_WIDE),
                Some(TrayAction::SetCameraShape(CameraShape::Wide16x9))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_KEYCAST_POS_TOP_RIGHT),
                Some(TrayAction::SetKeyCastPosition(KeyCastPosition::TopRight))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_KEYCAST_STYLE_CHAT),
                Some(TrayAction::SetKeyCastStyle(KeyCastStyle::ChatBubble))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_KEYCAST_SIZE_LARGE),
                Some(TrayAction::SetKeyCastScalePct(125))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_KEYCAST_DUR_2500),
                Some(TrayAction::SetKeyCastDurationMs(2_500))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_KEYCAST_COMPACT_SYMBOLS),
                Some(TrayAction::ToggleKeyCastCompactSymbols)
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_DEVICE_BASE),
                Some(TrayAction::SetCameraDevice(0))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_SIZE_SMALL),
                Some(TrayAction::SetCameraSize(160.0))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_SIZE_MEDIUM),
                Some(TrayAction::SetCameraSize(220.0))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_SIZE_LARGE),
                Some(TrayAction::SetCameraSize(300.0))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_SIZE_XL),
                Some(TrayAction::SetCameraSize(380.0))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_BOARD_CUSTOM_COLOR),
                Some(TrayAction::SetBoardMode(BoardMode::CustomColor))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_GRID_DOTS),
                Some(TrayAction::SetGridStyle(GridStyle::Dots))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_FADING_TOGGLE),
                Some(TrayAction::ToggleFadingInk)
            );
            assert_eq!(
                map_menu_id_to_action(IDM_FADING_DUR_5000),
                Some(TrayAction::SetFadingLifetimeMs(5_000))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_AUTO_SAVE_SESSIONS),
                Some(TrayAction::ToggleAutoSaveSessions)
            );
            assert_eq!(
                map_menu_id_to_action(IDM_SPOTLIGHT_FOLLOW),
                Some(TrayAction::ToggleSpotlightFollowCursor)
            );
            assert_eq!(
                map_menu_id_to_action(IDM_SPOTLIGHT_DIM_DEEP),
                Some(TrayAction::SetSpotlightDimOpacity(0.72))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_HALO_SHAPE_CIRCLE),
                Some(TrayAction::SetCursorHaloShape(CursorHighlightShape::Circle))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_HALO_SHAPE_SQUIRCLE),
                Some(TrayAction::SetCursorHaloShape(
                    CursorHighlightShape::Squircle
                ))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_HALO_STYLE_SOLID),
                Some(TrayAction::SetCursorHaloDashed(false))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_HALO_STYLE_DASHED),
                Some(TrayAction::SetCursorHaloDashed(true))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_SHAPE_SQUIRCLE),
                Some(TrayAction::SetCameraShape(CameraShape::Squircle))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_SHAPE_OVAL),
                Some(TrayAction::SetCameraShape(CameraShape::Oval))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_SHAPE_PORTRAIT),
                Some(TrayAction::SetCameraShape(CameraShape::Portrait))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_ZOOM_200),
                Some(TrayAction::SetCameraZoom(2.0))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_FILTER_STUDIO),
                Some(TrayAction::SetCameraFilter(CameraFilter::StudioContrast))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_RING_WARM),
                Some(TrayAction::SetCameraRingLight(CameraRingLight::Warm))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_SHADOW),
                Some(TrayAction::ToggleCameraShadow)
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_LABEL),
                Some(TrayAction::ToggleCameraLabel)
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_EXCLUDE_CAPTURE),
                Some(TrayAction::ToggleCameraExcludeCapture)
            );
            assert_eq!(
                map_menu_id_to_action(IDM_CAMERA_OPACITY_70),
                Some(TrayAction::SetCameraOpacity(0.70))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_KEYCAST_OPACITY_85),
                Some(TrayAction::SetKeyCastOpacityPct(85))
            );
            assert_eq!(
                map_menu_id_to_action(IDM_KEYCAST_ROWS_4),
                Some(TrayAction::SetKeyCastMaxVisible(4))
            );

            DestroyMenu(hmenu1).expect("DestroyMenu(hmenu1) should succeed");
        }
    }

    #[test]
    fn tray_icon_create_update_tooltip_and_drop_on_hidden_hwnd() {
        let owner = HiddenTrayOwnerHwnd::new();
        match TrayIcon::create_localized(owner.0, Locale::Es) {
            Ok(mut tray) => {
                assert!(tray.added);
                assert_ne!(tray.taskbar_created_msg, 0);
                tray.update_tooltip(Locale::En);
                drop(tray);
            }
            Err(PlatformError::Os(msg)) => {
                assert!(
                    msg.contains("Shell_NotifyIconW"),
                    "unexpected OS error message: {msg}"
                );
            }
            Err(other) => panic!("unexpected TrayIcon::create error: {other:?}"),
        }
    }

    #[test]
    fn tray_taskbar_created_readds_icon_and_matches_registered_message() {
        use windows::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW;

        // SAFETY: Querying the registered `TaskbarCreated` message ID with a static UTF-16 literal.
        let expected_msg = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        assert_ne!(expected_msg, 0);

        let owner = HiddenTrayOwnerHwnd::new();
        match TrayIcon::create_localized(owner.0, Locale::Es) {
            Ok(mut tray) => {
                let msg = tray.taskbar_created_msg;
                assert_ne!(msg, 0);
                assert_eq!(msg, expected_msg);
                assert!(tray.added);

                // Unrelated messages (including WM_NULL) never re-add or change state.
                assert!(!tray.handle_taskbar_created(0));
                assert!(!tray.handle_taskbar_created(msg.wrapping_add(1)));
                assert!(tray.added);

                // Simulate Explorer restart losing the icon while `added` is still true.
                // SAFETY: Removing the test-created icon from the shell before broadcasting TaskbarCreated.
                unsafe {
                    let _ = Shell_NotifyIconW(NIM_DELETE, &tray.nid);
                }
                assert!(tray.handle_taskbar_created(msg));
                assert!(tray.added);
                tray.update_tooltip(Locale::En);
                drop(tray);
            }
            Err(PlatformError::Os(msg)) => {
                assert!(
                    msg.contains("Shell_NotifyIconW"),
                    "unexpected OS error message: {msg}"
                );
            }
            Err(other) => panic!("unexpected TrayIcon::create error: {other:?}"),
        }
    }
}
