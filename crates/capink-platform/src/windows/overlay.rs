use super::camera::{
    CameraWindow, WM_APP_CAMERA_EVENT, enumerate_video_devices_cached, warm_video_devices_async,
};
use super::capture::{
    BgraScreenSnapshot, ScreenSnapshot, capture_screen_region_bgra, read_clipboard_unicode_text,
    save_snapshot_png,
};
use super::monitors::{
    active_monitor_index_for_cursor, enable_per_monitor_dpi_v2, enumerate_monitors,
    virtual_desktop_rect,
};
use super::pen_input::{
    DecodedPointer, POINTER_PEN_INFO, WT_PACKET, WT_PROXIMITY, WintabContext,
    decode_wm_pointer_into, is_wintab_proximity_entering, qpc_now_us,
};
use super::settings::{
    PendingSettingsUpdate, SettingsWindowHandle, WM_APP_SETTINGS_APPLIED, WM_APP_SETTINGS_CLOSED,
    current_settings_hwnd,
};
pub use super::toolbar::{
    EXEC_ACTION_CAPTURE_LOUPE, EXEC_ACTION_CLEAR_BOARD, EXEC_ACTION_EXPORT_PDF,
    EXEC_ACTION_OPEN_SETTINGS, EXEC_ACTION_QUIT, EXEC_ACTION_SAVE_PNG, EXEC_ACTION_SCREENSHOT,
    EXEC_ACTION_TOGGLE_CAMERA, EXEC_ACTION_TOGGLE_FREEZE_ZOOM, EXEC_ACTION_TOGGLE_LOUPE,
    EXEC_ACTION_TOGGLE_OVERLAY,
};
use super::toolbar::{ToolbarWindow, resolve_locale_from_setting, resolve_reduced_motion};
use super::toolbar::{WM_APP_EXEC_ACTION, WM_APP_SYNC_AND_RENDER, toolbar_dimensions_for};
use super::tray::{TrayAction, TrayIcon, TrayMenuState, WM_APP_TRAY, create_embedded_app_icon};
use crate::panic_log::catch_panic;
use crate::wide::to_wide_z;
use crate::{CaptureVisibility, PlatformError, probe_hardware_spec};
use capink_core::i18n::action_label;
use capink_core::session::{HostEffect, apply_action};
use capink_core::{
    Aabb2D, Action, ActionDebouncer, AppConfig, BoardMode, CameraCorner, CapInkEngine, ColorRgba,
    DebounceKey, FrozenFrame, HotkeyBinding, HotkeyProfile, HotkeyScope, KeyCode, LanguageSetting,
    Locale, MonitorRect, MonitorTargetMode, MotionPreference, PRESET_FONT_FAMILIES, PenButton,
    PerformanceProfile, PointSample, PointerPhase, PointerSource, RendererBackend, ShapeKind,
    StrokeStyleKind, TARGET_FPS_UNCAPPED, TabletBackend, ToolKind, ToolbarPosition, ToolbarTheme,
    UiKey, animation_timer_ms_for_fps, compute_toolbar_origin_for_dims, export_deck_to_pdf,
    format_export_pdf_filename, frame_budget_us_for_fps, recommend_profile,
    resolve_effective_target_fps, sanitize_target_fps, tr,
};
use capink_diag::{DiagSystemInfo, TelemetryRing, export_diag_zip};
use capink_render::WindowsD2dSurface;
use parking_lot::Mutex;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmFlush, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT, ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyNameTextW, GetKeyState, GetKeyboardLayout, HOT_KEY_MODIFIERS, MAPVK_VK_TO_VSC, MOD_ALT,
    MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, MapVirtualKeyExW, RegisterHotKey,
    ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    UnregisterHotKey, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_F2,
    VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9, VK_F10, VK_F11, VK_F12, VK_HOME, VK_LEFT,
    VK_LWIN, VK_MENU, VK_NEXT, VK_OEM_4, VK_OEM_6, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_RWIN,
    VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::Input::Pointer::GetPointerType;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyWindow, DispatchMessageW, GWL_EXSTYLE, GWLP_USERDATA, GetCursorPos,
    GetMessageExtraInfo, GetMessageW, GetWindowLongPtrW, HICON, HTCLIENT, HTTRANSPARENT,
    HWND_TOPMOST, ICON_BIG, ICON_SMALL, IDC_CROSS, IDC_IBEAM, IsDialogMessageW, IsWindow,
    KillTimer, LoadCursorW, LoadIconW, MSG, PM_NOREMOVE, PT_PEN, PeekMessageW, PostMessageW,
    PostQuitMessage, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetCursor,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    TranslateMessage, WM_CAPTURECHANGED, WM_CHAR, WM_CONTEXTMENU, WM_CREATE, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HOTKEY, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_POINTERCAPTURECHANGED, WM_POINTERDOWN,
    WM_POINTERLEAVE, WM_POINTERUP, WM_POINTERUPDATE, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SETCURSOR,
    WM_SETICON, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCOLORCHANGE, WM_THEMECHANGED, WM_TIMER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, w};

/// Window message forwarded from OS to disallow touch flicks/hold-right-click during pen ink.
const WM_TABLET_QUERYSYSTEMGESTURESTATUS: u32 = 0x02CC;
/// Win32 power broadcast notification (`WinUser.h`).
const WM_POWERBROADCAST: u32 = 0x0218;
/// System power status changed (`AC` <-> `Battery`).
const PBT_APMPOWERSTATUSCHANGE: usize = 0x000A;

/// Win32 pen-promoted mouse `GetMessageExtraInfo` signature (`0xFF515700`).
const MI_WP_SIGNATURE_MASK: usize = 0xFFFF_FF00;
const MI_WP_SIGNATURE: usize = 0xFF51_5700;

const ANIMATION_TIMER_ID: usize = 1;
const CONFIG_PERSIST_TIMER_ID: usize = 2;
const PACING_FLUSH_TIMER_ID: usize = 3;
const CURSOR_HALO_TIMER_ID: usize = 4;
const CONFIG_PERSIST_DEBOUNCE_MS: u32 = 600;

/// Global active overlay HWND so background OSC/TCP threads can wake up the Win32 UI immediately.
static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);

/// Test-only readiness signal: set right before the overlay message loop starts pumping, so a
/// test can tell "the loop has not started yet" (slow startup) from "the loop is running but a
/// request could not be delivered".
#[cfg(test)]
static OVERLAY_LOOP_STARTED: AtomicBool = AtomicBool::new(false);

/// Wakes up the active Win32 overlay UI thread from background OSC/TCP/control threads.
pub fn notify_overlay_wakeup() {
    let raw = OVERLAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        let hwnd = HWND(raw as *mut c_void);
        // SAFETY: Posting a lightweight app message to a live overlay HWND tracked by `OVERLAY_HWND`.
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_APP_SYNC_AND_RENDER, WPARAM(0), LPARAM(0));
        }
    }
}

/// Wakes up the active Win32 overlay UI thread and schedules persistent settings save.
pub fn notify_overlay_wakeup_persist() {
    let raw = OVERLAY_HWND.load(Ordering::Acquire);
    if raw != 0 {
        let hwnd = HWND(raw as *mut c_void);
        // SAFETY: Posting a lightweight app message with persist flag to a live overlay HWND.
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_APP_SYNC_AND_RENDER, WPARAM(1), LPARAM(0));
        }
    }
}

/// Clears `OVERLAY_HWND` only while it still names `hwnd`. A destroyed window must not erase the
/// handle of a newer overlay that already registered itself (the destroy of an old window can
/// run after the new one was created).
fn clear_overlay_hwnd_if_current(hwnd: HWND) {
    let _ = OVERLAY_HWND.compare_exchange(hwnd.0 as isize, 0, Ordering::AcqRel, Ordering::Acquire);
}

/// Dispatches an execution action (`EXEC_ACTION_*`) to the active Win32 overlay UI thread.
pub fn notify_overlay_exec_action(exec_code: usize) -> bool {
    let raw = OVERLAY_HWND.load(Ordering::Acquire);
    if raw == 0 {
        return false;
    }
    let hwnd = HWND(raw as *mut c_void);
    // SAFETY: Posting an app execution action to a live overlay HWND tracked by `OVERLAY_HWND`.
    unsafe { PostMessageW(Some(hwnd), WM_APP_EXEC_ACTION, WPARAM(exec_code), LPARAM(0)).is_ok() }
}

const ALWAYS_HOTKEY_ID_BASE: i32 = 1;
const VISIBLE_HOTKEY_ID_BASE: i32 = 50;
const CANVAS_HOTKEY_ID_BASE: i32 = 100;
const ESCAPE_EXIT_DRAW_HOTKEY_ID: i32 = 9000;

struct OverlayState {
    engine: Arc<Mutex<CapInkEngine>>,
    monitors: Vec<MonitorRect>,
    active_monitor_idx: usize,
    monitor: MonitorRect,
    surface: Option<WindowsD2dSurface>,
    surface_dims: (u32, u32),
    renderer_backend: RendererBackend,
    mouse_down: bool,
    panning: bool,
    last_mouse_norm: (f32, f32),
    last_pan_norm: (f32, f32),
    tracking_mouse_leave: bool,
    active_pen_contact: Option<(PointerSource, PenButton, PointSample)>,
    decoded_scratch: Vec<DecodedPointer>,
    hist_scratch: Vec<POINTER_PEN_INFO>,
    pending_high_surrogate: Option<u16>,
    toolbar: Option<ToolbarWindow>,
    toolbar_visible: bool,
    auto_hide_while_drawing: bool,
    toolbar_hidden_for_draw: bool,
    cursor_ring_enabled: bool,
    click_ripples_enabled: bool,
    presenter_hud_enabled: bool,
    autostart: bool,
    inflight_export: Arc<AtomicBool>,
    tray: Option<TrayIcon>,
    wintab: Option<WintabContext>,
    tablet_backend: TabletBackend,
    last_wintab_packet_us: u64,
    palette: Vec<ColorRgba>,
    hotkey_profile: Option<HotkeyProfile>,
    hotkey_actions: BTreeMap<i32, Action>,
    visible_hotkeys_registered: bool,
    canvas_hotkeys_registered: bool,
    escape_hotkey_registered: bool,
    hotkey_conflicts: Vec<HotkeyConflict>,
    timer_active: bool,
    timer_interval_ms: u32,
    last_present_qpc_us: u64,
    pacing_flush_pending: bool,
    coalesced_moves: u8,
    last_cursor_ring_norm: Option<(f32, f32, f32)>,
    text_focus_active: bool,
    last_effective_click_through: bool,
    last_overlay_visible: bool,
    last_toolbar_excluded: bool,
    app_icon: Option<HICON>,
    config_path: Option<PathBuf>,
    #[cfg(test)]
    export_dir_override: Option<PathBuf>,
    telemetry: TelemetryRing,
    monitor_target: MonitorTargetMode,
    theme: ToolbarTheme,
    language: LanguageSetting,
    locale: Locale,
    motion_pref: MotionPreference,
    high_contrast: bool,
    perf_profile: PerformanceProfile,
    recommended_profile: PerformanceProfile,
    target_fps: u16,
    prefer_high_perf_gpu: bool,
    debouncer: ActionDebouncer,
    action_debounce_ms: u64,
    account_badge: capink_core::AccountLicenseBadge,
    config_persist_pending: bool,
    settings_window: Option<SettingsWindowHandle>,
    settings_pending_apply: Arc<Mutex<Option<PendingSettingsUpdate>>>,
    settings_open: bool,
    suppress_dpi_reentry: bool,
    camera_window: Option<CameraWindow>,
    cursor_halo_timer_active: bool,
}

#[inline]
fn is_overlay_alive(hwnd: HWND) -> bool {
    // SAFETY: Non-zero `GWLP_USERDATA` indicates `OverlayState` has not yet been reclaimed in `WM_NCDESTROY`.
    unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) != 0 }
}

/// Clones the `Rc<RefCell<OverlayState>>` stored in `GWLP_USERDATA` without consuming ownership.
///
/// # Safety
/// Caller must invoke on the UI thread with a valid overlay `hwnd`.
unsafe fn clone_overlay_rc(hwnd: HWND) -> Option<Rc<RefCell<OverlayState>>> {
    // SAFETY: `GWLP_USERDATA` holds `Rc::into_raw` until `WM_NCDESTROY` reclaims and zeroes it.
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<OverlayState>;
        if ptr.is_null() {
            return None;
        }
        Rc::increment_strong_count(ptr);
        Some(Rc::from_raw(ptr))
    }
}

fn query_on_battery() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: Querying system AC/battery power status into stack-allocated `SYSTEM_POWER_STATUS`.
    if unsafe { GetSystemPowerStatus(&mut status) }.is_ok() {
        status.ACLineStatus == 0
    } else {
        false
    }
}

impl Drop for OverlayState {
    fn drop(&mut self) {
        if let Some(hicon) = self.app_icon.take() {
            // SAFETY: Destroying owned overlay window HICON created via `create_embedded_app_icon`.
            unsafe {
                let _ = DestroyIcon(hicon);
            }
        }
    }
}

pub struct OverlayHandle {
    pub hwnd: HWND,
}

impl OverlayHandle {
    pub fn set_click_through(&self, click_through: bool) {
        apply_click_through(self.hwnd, click_through);
    }

    pub fn set_cloaked(&self, hidden: bool) {
        apply_cloaked(self.hwnd, hidden);
    }
}

fn apply_click_through(hwnd: HWND, click_through: bool) {
    // SAFETY: Toggles `WS_EX_LAYERED | WS_EX_TRANSPARENT` on the `WS_EX_NOREDIRECTIONBITMAP` overlay HWND
    // (without calling SetLayeredWindowAttributes / UpdateLayeredWindow) so cross-process clicks pass through
    // cleanly while DirectComposition keeps all ink 100% visible.
    unsafe {
        let ct_mask = (WS_EX_LAYERED.0 as isize) | (WS_EX_TRANSPARENT.0 as isize);
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = if click_through {
            ex | ct_mask
        } else {
            ex & !ct_mask
        };
        if next != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }
}

fn apply_cloaked(hwnd: HWND, hidden: bool) {
    let val: i32 = i32::from(hidden);
    // SAFETY: DWMWA_CLOAK hides/reveals the overlay instantly without white flash.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK,
            (&val as *const i32).cast(),
            std::mem::size_of::<i32>() as u32,
        );
    }
}

fn enter_text_focus_mode_rc(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>) {
    let already = {
        let Ok(st) = rc.try_borrow() else {
            return;
        };
        st.text_focus_active
    };
    if already {
        return;
    }
    if is_overlay_alive(hwnd)
        && let Ok(mut st) = rc.try_borrow_mut()
    {
        sync_escape_hotkey(hwnd, &mut st, false);
    }
    // SAFETY: Temporarily removes WS_EX_NOACTIVATE with zero `RefCell` borrows held so keyboard typing routes to the active text session.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = ex & !(WS_EX_NOACTIVATE.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_FRAMECHANGED,
        );
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
    }
    if is_overlay_alive(hwnd)
        && let Ok(mut st) = rc.try_borrow_mut()
    {
        st.text_focus_active = true;
    }
}

fn exit_text_focus_mode_rc(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>) {
    let was_active = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        st.pending_high_surrogate = None;
        if !st.text_focus_active {
            return;
        }
        true
    };
    if !was_active {
        return;
    }
    // SAFETY: Restores WS_EX_NOACTIVATE with zero `RefCell` borrows held so subsequent annotation never steals focus.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = ex | (WS_EX_NOACTIVATE.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
    if is_overlay_alive(hwnd)
        && let Ok(mut st) = rc.try_borrow_mut()
    {
        st.text_focus_active = false;
        let canvas_active = !st.settings_open && {
            let eng = st.engine.lock();
            eng.overlay_visible && !eng.click_through
        };
        sync_escape_hotkey(hwnd, &mut st, canvas_active);
    }
}

/// Returns `true` when an intermediate pointer move should wait for the display refresh or explicit FPS cap.
/// `Uncapped` (`1000`) never paces; `Auto` (`0`) paces to 85% of the resolved display budget so high-Hz
/// mice/styluses don't flood the 2-buffer swapchain, while explicit caps enforce their exact cadence.
#[inline]
fn should_pace_intermediate_present(target_fps: u16, effective_fps: u16, elapsed_us: u64) -> bool {
    if target_fps >= TARGET_FPS_UNCAPPED {
        return false;
    }
    let budget_us = if target_fps == 0 {
        (frame_budget_us_for_fps(effective_fps) * 85) / 100
    } else {
        frame_budget_us_for_fps(effective_fps)
    };
    elapsed_us < budget_us
}

#[allow(clippy::too_many_arguments)]
fn render_surface_paced(
    hwnd: HWND,
    surface: &mut WindowsD2dSurface,
    eng: &mut CapInkEngine,
    telemetry: &mut TelemetryRing,
    last_present_qpc_us: &mut u64,
    pacing_flush_pending: &mut bool,
    coalesced_moves: &mut u8,
    target_fps: u16,
    monitor_hz: u16,
    effective_profile: PerformanceProfile,
    can_throttle: bool,
) {
    let now_us = qpc_now_us();
    if can_throttle {
        let effective_fps = resolve_effective_target_fps(monitor_hz, target_fps, effective_profile);
        let elapsed = now_us.saturating_sub(*last_present_qpc_us);
        if should_pace_intermediate_present(target_fps, effective_fps, elapsed) {
            let pacing_budget_us = if target_fps == 0 {
                (frame_budget_us_for_fps(effective_fps) * 85) / 100
            } else {
                frame_budget_us_for_fps(effective_fps)
            };
            let rem_ms = pacing_budget_us
                .saturating_sub(elapsed)
                .div_ceil(1_000)
                .clamp(1, 100) as u32;
            if !*pacing_flush_pending {
                *pacing_flush_pending = true;
                if is_overlay_alive(hwnd) {
                    // SAFETY: Scheduling one-shot pacing tail flush so skipped intermediate strokes present on cadence.
                    unsafe {
                        let _ = SetTimer(Some(hwnd), PACING_FLUSH_TIMER_ID, rem_ms, None);
                    }
                }
            }
            return;
        }
    }
    *coalesced_moves = 0;
    if *pacing_flush_pending {
        *pacing_flush_pending = false;
        if is_overlay_alive(hwnd) {
            // SAFETY: Clearing pending pacing tail flush timer because a present is running now.
            unsafe {
                let _ = KillTimer(Some(hwnd), PACING_FLUSH_TIMER_ID);
            }
        }
    }
    let t0 = Instant::now();
    if matches!(surface.render_if_dirty(eng), Ok(true)) {
        *last_present_qpc_us = now_us;
        let frame_us = t0.elapsed().as_micros() as u64;
        eng.record_frame_time_us(frame_us);
        telemetry.record_frame_us(frame_us);
        telemetry.quality_tier = eng.quality_tier();
    }
}

fn render_surface_and_record(
    surface: &mut WindowsD2dSurface,
    eng: &mut CapInkEngine,
    telemetry: &mut TelemetryRing,
) {
    let t0 = Instant::now();
    if matches!(surface.render_if_dirty(eng), Ok(true)) {
        let frame_us = t0.elapsed().as_micros() as u64;
        eng.record_frame_time_us(frame_us);
        telemetry.record_frame_us(frame_us);
        telemetry.quality_tier = eng.quality_tier();
    }
}

fn apply_overlay_resize(
    surf: &mut WindowsD2dSurface,
    surface_dims: &mut (u32, u32),
    width: u32,
    height: u32,
    dpi_scale: f32,
) {
    let _ = crate::resize_guard::apply_surface_resize(
        surface_dims,
        (width, height),
        surf.resize(width, height, dpi_scale),
        |requested, kept, err| {
            eprintln!(
                "capink: overlay surface resize to {}x{} failed; keeping {}x{} for retry: {err}",
                requested.0, requested.1, kept.0, kept.1
            );
        },
    );
}

fn sync_animation_timer(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>, has_animations: bool) {
    let action = {
        let Ok(st) = rc.try_borrow() else {
            return;
        };
        let eff_profile = match st.perf_profile {
            PerformanceProfile::Auto => st.recommended_profile,
            explicit => explicit,
        };
        let eff_fps =
            resolve_effective_target_fps(st.monitor.refresh_rate_hz, st.target_fps, eff_profile);
        let desired_ms = animation_timer_ms_for_fps(eff_fps);
        if has_animations && (!st.timer_active || st.timer_interval_ms != desired_ms) {
            Some(Some(desired_ms))
        } else if !has_animations && st.timer_active {
            Some(None)
        } else {
            None
        }
    };
    let Some(interval_opt) = action else {
        return;
    };
    let active = interval_opt.is_some();
    if let Some(ms) = interval_opt {
        // SAFETY: Arming adaptive display-matched animation timer while fading ink / laser strokes are active.
        unsafe {
            let _ = SetTimer(Some(hwnd), ANIMATION_TIMER_ID, ms, None);
        }
    } else {
        // SAFETY: Killing animation timer as soon as animations complete for 0% idle CPU.
        unsafe {
            let _ = KillTimer(Some(hwnd), ANIMATION_TIMER_ID);
        }
    }
    if is_overlay_alive(hwnd)
        && let Ok(mut st) = rc.try_borrow_mut()
    {
        st.timer_active = active;
        if let Some(ms) = interval_opt {
            st.timer_interval_ms = ms;
        }
    }
}

fn sync_cursor_halo_timer(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>) {
    let action = {
        let Ok(st) = rc.try_borrow() else {
            return;
        };
        let eng = st.engine.lock();
        let want = eng.overlay_visible
            && eng.click_through
            && eng.cursor_highlight.enabled
            && eng.cursor_highlight.follow_in_click_through;
        let ms = if st.perf_profile == PerformanceProfile::Eco {
            33
        } else {
            16
        };
        if want && !st.cursor_halo_timer_active {
            Some(Some(ms))
        } else if !want && st.cursor_halo_timer_active {
            Some(None)
        } else {
            None
        }
    };
    let Some(ms_opt) = action else {
        return;
    };
    if let Some(ms) = ms_opt {
        // SAFETY: Arming lightweight GetCursorPos timer solely when click-through cursor halo is enabled.
        unsafe {
            let _ = SetTimer(Some(hwnd), CURSOR_HALO_TIMER_ID, ms, None);
        }
    } else {
        // SAFETY: Killing cursor halo timer immediately for 0% idle CPU.
        unsafe {
            let _ = KillTimer(Some(hwnd), CURSOR_HALO_TIMER_ID);
        }
    }
    if is_overlay_alive(hwnd)
        && let Ok(mut st) = rc.try_borrow_mut()
    {
        st.cursor_halo_timer_active = ms_opt.is_some();
    }
}

fn sync_camera_window(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>) {
    let plan = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        let eng = st.engine.lock();
        let active = eng.camera_bubble_active;
        let cfg = eng.camera_config.clone();
        drop(eng);
        let mon = st.monitor;
        let locale = st.locale;
        if active {
            if let Some(cam) = st.camera_window.as_mut() {
                cam.update_config(cfg, locale, true);
                None
            } else {
                Some((true, cfg, mon, locale))
            }
        } else {
            let old = st.camera_window.take();
            drop(st);
            drop(old);
            return;
        }
    };
    if let Some((true, cfg, mon, locale)) = plan {
        // SAFETY: Querying current module HINSTANCE outside RefCell borrows.
        let created = unsafe {
            GetModuleHandleW(None)
                .map_err(|e| PlatformError::Os(e.to_string()))
                .and_then(|h| CameraWindow::create(h.into(), hwnd, mon, cfg, locale, true))
        };
        if !is_overlay_alive(hwnd) {
            return;
        }
        if let Ok(mut st) = rc.try_borrow_mut() {
            match created {
                Ok(cam) => st.camera_window = Some(cam),
                Err(_) => {
                    st.engine.lock().camera_bubble_active = false;
                }
            }
        }
    }
}

fn sync_overlay_and_toolbar(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>) {
    let (
        click_through,
        overlay_visible,
        excluded,
        has_animations,
        need_exit_text,
        last_ct,
        last_vis,
        last_excl,
        tb_opt,
        tb_visible_cfg,
        vis_hotkeys_reg,
        canvas_hotkeys_reg,
        new_title_locale,
        settings_open,
    ) = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        let mut new_title_locale: Option<Locale> = None;
        if let Some(tb) = st.toolbar.as_ref() {
            let (tb_theme, tb_lang, tb_motion, tb_hc) = tb.appearance_snapshot();
            let tb_auto_hide = tb.auto_hide_while_drawing();
            let new_loc = resolve_locale_from_setting(tb_lang);
            let locale_changed = new_loc != st.locale;
            st.theme = tb_theme;
            st.language = tb_lang;
            st.locale = new_loc;
            st.motion_pref = tb_motion;
            st.high_contrast = tb_hc;
            st.auto_hide_while_drawing = tb_auto_hide;
            if let Some(surf) = st.surface.as_mut() {
                surf.set_locale(new_loc.bcp47_tag());
            }
            if locale_changed {
                new_title_locale = Some(new_loc);
                if let Some(tray) = st.tray.as_mut() {
                    tray.update_tooltip(new_loc);
                }
            }
        }
        let cursor_ring_enabled = st.cursor_ring_enabled;
        let OverlayState {
            engine,
            surface,
            telemetry,
            text_focus_active,
            last_cursor_ring_norm,
            ..
        } = &mut *st;
        let (ct, ov, ex, anim, exit_text) = {
            let mut eng = engine.lock();
            let tool_or_mode_invalid =
                !eng.overlay_visible || eng.click_through || eng.active_tool != ToolKind::TextBlock;
            if tool_or_mode_invalid && eng.active_text_session().is_some() {
                let _ = eng.commit_text_edit();
            }
            let should_exit_text = (tool_or_mode_invalid && *text_focus_active)
                || (*text_focus_active && eng.active_text_session().is_none());
            if !eng.overlay_visible || !eng.cursor_highlight.enabled {
                let _ = eng.set_cursor_highlight_pos(None);
            }
            if let Some(surf) = surface.as_mut() {
                if eng.click_through || !cursor_ring_enabled || !eng.overlay_visible {
                    update_cursor_ring_overlay(surf, &mut eng, last_cursor_ring_norm, false, None);
                } else if let Some(pos) = surf.cursor_ring_pos() {
                    update_cursor_ring_overlay(
                        surf,
                        &mut eng,
                        last_cursor_ring_norm,
                        true,
                        Some(pos),
                    );
                }
                render_surface_and_record(surf, &mut eng, telemetry);
            }
            (
                eng.click_through,
                eng.overlay_visible,
                eng.toolbar_excluded_from_capture,
                eng.has_active_animations(),
                should_exit_text,
            )
        };
        (
            ct,
            ov,
            ex,
            anim,
            exit_text,
            st.last_effective_click_through,
            st.last_overlay_visible,
            st.last_toolbar_excluded,
            st.toolbar.clone(),
            st.toolbar_visible,
            st.visible_hotkeys_registered,
            st.canvas_hotkeys_registered,
            new_title_locale,
            st.settings_open,
        )
    };
    if let Some(loc) = new_title_locale {
        let title_w = to_wide_z(tr(loc, UiKey::WindowOverlayTitle));
        // SAFETY: Updating overlay window title after releasing all RefCell borrows.
        unsafe {
            let _ = SetWindowTextW(hwnd, PCWSTR(title_w.as_ptr()));
        }
    }

    if need_exit_text {
        exit_text_focus_mode_rc(hwnd, rc);
        if !is_overlay_alive(hwnd) {
            return;
        }
    }

    let effective_click_through = click_through || !overlay_visible || settings_open;
    if effective_click_through != last_ct {
        if effective_click_through {
            let restore_tb = if let Ok(mut st) = rc.try_borrow_mut() {
                st.mouse_down = false;
                st.panning = false;
                st.active_pen_contact = None;
                st.pacing_flush_pending = false;
                st.coalesced_moves = 0;
                st.toolbar_hidden_for_draw
            } else {
                false
            };
            // SAFETY: Releasing any lingering pointer/mouse capture and pending pacing timer before entering click-through.
            unsafe {
                let _ = ReleaseCapture();
                let _ = KillTimer(Some(hwnd), PACING_FLUSH_TIMER_ID);
            }
            if restore_tb && is_overlay_alive(hwnd) {
                set_toolbar_hidden_for_draw(hwnd, rc, false);
            }
        }
        apply_click_through(hwnd, effective_click_through);
        if !is_overlay_alive(hwnd) {
            return;
        }
        let wt_opt = if let Ok(mut st) = rc.try_borrow_mut() {
            st.last_effective_click_through = effective_click_through;
            st.wintab.take()
        } else {
            None
        };
        if let Some(wt) = wt_opt {
            wt.set_overlap(overlay_visible && !effective_click_through);
            if is_overlay_alive(hwnd)
                && let Ok(mut st) = rc.try_borrow_mut()
                && st.wintab.is_none()
            {
                st.wintab = Some(wt);
            }
        }
    }

    if overlay_visible != last_vis {
        apply_cloaked(hwnd, !overlay_visible);
        if !is_overlay_alive(hwnd) {
            return;
        }
        if let Some(tb) = tb_opt.as_ref() {
            // SAFETY: Show or hide the owned toolbar alongside overlay visibility changes (honoring `toolbar.visible`).
            unsafe {
                let _ = ShowWindow(
                    tb.hwnd,
                    if overlay_visible && tb_visible_cfg {
                        SW_SHOWNOACTIVATE
                    } else {
                        SW_HIDE
                    },
                );
            }
            if !is_overlay_alive(hwnd) {
                return;
            }
        }
        if !overlay_visible
            && let Ok(st) = rc.try_borrow()
            && let Some(surface) = st.surface.as_ref()
        {
            surface.trim_gpu_memory();
        }
        let wt_opt = if let Ok(mut st) = rc.try_borrow_mut() {
            st.last_overlay_visible = overlay_visible;
            st.wintab.take()
        } else {
            None
        };
        if let Some(wt) = wt_opt {
            wt.set_overlap(overlay_visible && !effective_click_through);
            if is_overlay_alive(hwnd)
                && let Ok(mut st) = rc.try_borrow_mut()
                && st.wintab.is_none()
            {
                st.wintab = Some(wt);
            }
        }
    }

    if excluded != last_excl {
        if let Some(tb) = tb_opt.as_ref() {
            let vis = if excluded {
                CaptureVisibility::ExcludedFromCapture
            } else {
                CaptureVisibility::VisibleInCapture
            };
            tb.set_capture_visibility(vis);
        }
        if is_overlay_alive(hwnd)
            && let Ok(mut st) = rc.try_borrow_mut()
        {
            st.last_toolbar_excluded = excluded;
        }
    }

    let canvas_active = overlay_visible && !click_through;
    if is_overlay_alive(hwnd)
        && let Ok(mut st) = rc.try_borrow_mut()
    {
        if st.settings_open {
            sync_escape_hotkey(hwnd, &mut st, false);
        } else {
            let want_escape = canvas_active && !st.text_focus_active;
            sync_escape_hotkey(hwnd, &mut st, want_escape);
            if overlay_visible != vis_hotkeys_reg || canvas_active != canvas_hotkeys_reg {
                sync_scoped_hotkeys(hwnd, &mut st, overlay_visible, canvas_active);
            }
        }
    }

    sync_animation_timer(hwnd, rc, has_animations);
    if is_overlay_alive(hwnd) {
        sync_cursor_halo_timer(hwnd, rc);
    }
    if is_overlay_alive(hwnd) {
        sync_camera_window(hwnd, rc);
    }

    if is_overlay_alive(hwnd)
        && let Some(tb) = tb_opt.as_ref()
    {
        // SAFETY: Repaint toolbar to reflect any state changes from hotkeys/OSC/TCP.
        unsafe {
            let _ = InvalidateRect(Some(tb.hwnd), None, false);
        }
    }
}

pub(crate) fn keycode_to_vk(key: KeyCode) -> u32 {
    match key {
        KeyCode::A => u32::from(b'A'),
        KeyCode::B => u32::from(b'B'),
        KeyCode::C => u32::from(b'C'),
        KeyCode::D => u32::from(b'D'),
        KeyCode::E => u32::from(b'E'),
        KeyCode::F => u32::from(b'F'),
        KeyCode::G => u32::from(b'G'),
        KeyCode::H => u32::from(b'H'),
        KeyCode::I => u32::from(b'I'),
        KeyCode::J => u32::from(b'J'),
        KeyCode::K => u32::from(b'K'),
        KeyCode::L => u32::from(b'L'),
        KeyCode::M => u32::from(b'M'),
        KeyCode::N => u32::from(b'N'),
        KeyCode::O => u32::from(b'O'),
        KeyCode::P => u32::from(b'P'),
        KeyCode::Q => u32::from(b'Q'),
        KeyCode::R => u32::from(b'R'),
        KeyCode::S => u32::from(b'S'),
        KeyCode::T => u32::from(b'T'),
        KeyCode::U => u32::from(b'U'),
        KeyCode::V => u32::from(b'V'),
        KeyCode::W => u32::from(b'W'),
        KeyCode::X => u32::from(b'X'),
        KeyCode::Y => u32::from(b'Y'),
        KeyCode::Z => u32::from(b'Z'),
        KeyCode::Digit0 => u32::from(b'0'),
        KeyCode::Digit1 => u32::from(b'1'),
        KeyCode::Digit2 => u32::from(b'2'),
        KeyCode::Digit3 => u32::from(b'3'),
        KeyCode::Digit4 => u32::from(b'4'),
        KeyCode::Digit5 => u32::from(b'5'),
        KeyCode::Digit6 => u32::from(b'6'),
        KeyCode::Digit7 => u32::from(b'7'),
        KeyCode::Digit8 => u32::from(b'8'),
        KeyCode::Digit9 => u32::from(b'9'),
        KeyCode::BracketLeft => u32::from(VK_OEM_4.0),
        KeyCode::BracketRight => u32::from(VK_OEM_6.0),
        KeyCode::PageUp => u32::from(VK_PRIOR.0),
        KeyCode::PageDown => u32::from(VK_NEXT.0),
        KeyCode::F1 => u32::from(VK_F1.0),
        KeyCode::F2 => u32::from(VK_F2.0),
        KeyCode::F3 => u32::from(VK_F3.0),
        KeyCode::F4 => u32::from(VK_F4.0),
        KeyCode::F5 => u32::from(VK_F5.0),
        KeyCode::F6 => u32::from(VK_F6.0),
        KeyCode::F7 => u32::from(VK_F7.0),
        KeyCode::F8 => u32::from(VK_F8.0),
        KeyCode::F9 => u32::from(VK_F9.0),
        KeyCode::F10 => u32::from(VK_F10.0),
        KeyCode::F11 => u32::from(VK_F11.0),
        KeyCode::F12 => u32::from(VK_F12.0),
        KeyCode::Space => u32::from(VK_SPACE.0),
        KeyCode::Escape => u32::from(VK_ESCAPE.0),
    }
}

#[cfg(test)]
fn binding_to_win32_mods(binding: HotkeyBinding) -> HOT_KEY_MODIFIERS {
    binding_to_win32_mods_for_action(Action::ToggleOverlay, binding)
}

fn binding_to_win32_mods_for_action(action: Action, binding: HotkeyBinding) -> HOT_KEY_MODIFIERS {
    let mut mods = if matches!(action, Action::IncreaseWidth | Action::DecreaseWidth) {
        HOT_KEY_MODIFIERS(0)
    } else {
        MOD_NOREPEAT
    };
    if binding.modifiers.ctrl {
        mods |= MOD_CONTROL;
    }
    if binding.modifiers.shift {
        mods |= MOD_SHIFT;
    }
    if binding.modifiers.alt || binding.modifiers.right_alt_gr {
        mods |= MOD_ALT;
    }
    if binding.modifiers.meta {
        mods |= MOD_WIN;
    }
    mods
}

/// Returns `true` if `action` belongs to the always-global hotkey tier (`HotkeyScope::AlwaysGlobal`).
#[cfg(test)]
pub(crate) fn is_shell_global_hotkey(action: Action) -> bool {
    matches!(action.hotkey_scope(), HotkeyScope::AlwaysGlobal)
}

/// One failed `RegisterHotKey` call (#203). `action` is `None` only for
/// the temporary Escape quick-exit hotkey, which belongs to no profile
/// binding. `win32_error` is the raw `GetLastError` code (e.g. 1409 =
/// ERROR_HOTKEY_ALREADY_REGISTERED).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HotkeyConflict {
    pub action: Option<Action>,
    pub scope: HotkeyScope,
    pub mods: u32,
    pub vk: u32,
    pub win32_error: u32,
}

impl HotkeyConflict {
    /// Always-global bindings and the Escape quick-exit are critical: if
    /// they lose registration the app cannot be summoned or dismissed
    /// from the keyboard, so the user gets a HUD notice.
    pub(crate) fn is_critical(&self) -> bool {
        self.action.is_none() || self.scope == HotkeyScope::AlwaysGlobal
    }
}

/// Structured outcome of one registration pass. Failures are never
/// swallowed: each conflict is logged and kept in `OverlayState` so the
/// degraded scopes stay visible instead of silently pretending success.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct HotkeyRegistrationReport {
    pub registered: usize,
    pub conflicts: Vec<HotkeyConflict>,
}

impl HotkeyRegistrationReport {
    pub(crate) fn has_critical(&self) -> bool {
        self.conflicts.iter().any(HotkeyConflict::is_critical)
    }
}

fn record_hotkey_conflict(list: &mut Vec<HotkeyConflict>, conflict: HotkeyConflict) {
    eprintln!(
        "capink: RegisterHotKey conflict action={:?} scope={:?} mods={} vk={} win32_error={}",
        conflict.action, conflict.scope, conflict.mods, conflict.vk, conflict.win32_error
    );
    list.retain(|existing| existing.action != conflict.action || existing.scope != conflict.scope);
    list.push(conflict);
}

/// Real Win32 registrar: captures the `GetLastError` code on failure so
/// conflicts carry a diagnostic instead of a bare `Err`.
fn register_hotkey_win32(hwnd: HWND, id: i32, mods: HOT_KEY_MODIFIERS, vk: u32) -> Result<(), u32> {
    // SAFETY: Registering global hotkey associated with `hwnd`.
    unsafe { RegisterHotKey(Some(hwnd), id, mods, vk) }.map_err(|_| unsafe { GetLastError() }.0)
}

fn register_hotkeys_for_scope(
    hwnd: HWND,
    profile: &HotkeyProfile,
    scope: HotkeyScope,
    start_id: i32,
    out: &mut BTreeMap<i32, Action>,
    register: &dyn Fn(HWND, i32, HOT_KEY_MODIFIERS, u32) -> Result<(), u32>,
    report: &mut HotkeyRegistrationReport,
) {
    let mut id = start_id;
    for (&action, &binding) in &profile.bindings {
        if action.hotkey_scope() != scope {
            continue;
        }
        let mods = binding_to_win32_mods_for_action(action, binding);
        let vk = keycode_to_vk(binding.key);
        match register(hwnd, id, mods, vk) {
            Ok(()) => {
                out.insert(id, action);
                report.registered += 1;
                id += 1;
            }
            Err(win32_error) => record_hotkey_conflict(
                &mut report.conflicts,
                HotkeyConflict {
                    action: Some(action),
                    scope,
                    mods: mods.0,
                    vk,
                    win32_error,
                },
            ),
        }
    }
}

fn unregister_hotkeys_for_scope(hwnd: HWND, scope: HotkeyScope, map: &mut BTreeMap<i32, Action>) {
    let ids: Vec<i32> = map
        .iter()
        .filter_map(|(&id, &act)| (act.hotkey_scope() == scope).then_some(id))
        .collect();
    for id in ids {
        // SAFETY: Unregistering global hotkey for inactive scope on `hwnd`.
        unsafe {
            let _ = UnregisterHotKey(Some(hwnd), id);
        }
        map.remove(&id);
    }
}

fn sync_escape_hotkey(hwnd: HWND, st: &mut OverlayState, want: bool) {
    sync_escape_hotkey_with(hwnd, st, want, &register_hotkey_win32);
}

fn sync_escape_hotkey_with(
    hwnd: HWND,
    st: &mut OverlayState,
    want: bool,
    register: &dyn Fn(HWND, i32, HOT_KEY_MODIFIERS, u32) -> Result<(), u32>,
) {
    if want == st.escape_hotkey_registered {
        return;
    }
    if want {
        // Registers VK_ESCAPE only while interactive drawing is active and text editing is inactive.
        match register(
            hwnd,
            ESCAPE_EXIT_DRAW_HOTKEY_ID,
            MOD_NOREPEAT,
            u32::from(VK_ESCAPE.0),
        ) {
            Ok(()) => {
                st.escape_hotkey_registered = true;
                st.hotkey_conflicts.retain(|c| c.action.is_some());
            }
            Err(win32_error) => {
                // Never swallow this (#203): Escape is the quick exit, so a lost
                // registration must surface in state, in the log and as a HUD. Every sync
                // retries while the key stays lost, so only the first failure speaks.
                if !st.hotkey_conflicts.iter().any(|c| c.action.is_none()) {
                    record_hotkey_conflict(
                        &mut st.hotkey_conflicts,
                        HotkeyConflict {
                            action: None,
                            scope: HotkeyScope::WhenCanvasInteractive,
                            mods: MOD_NOREPEAT.0,
                            vk: u32::from(VK_ESCAPE.0),
                            win32_error,
                        },
                    );
                    st.engine.lock().push_action_hud_always(
                        tr(st.locale, UiKey::HudHotkeyConflict),
                        qpc_now_us(),
                    );
                }
            }
        }
    } else {
        // SAFETY: Unregisters temporary Escape quick-exit hotkey whenever returning to mouse or text focus mode.
        unsafe {
            let _ = UnregisterHotKey(Some(hwnd), ESCAPE_EXIT_DRAW_HOTKEY_ID);
        }
        st.escape_hotkey_registered = false;
    }
}

fn sync_scoped_hotkeys(
    hwnd: HWND,
    st: &mut OverlayState,
    overlay_visible: bool,
    canvas_active: bool,
) {
    if st.settings_open {
        sync_escape_hotkey(hwnd, st, false);
        unregister_all_hotkeys(hwnd, &mut st.hotkey_actions);
        st.visible_hotkeys_registered = false;
        st.canvas_hotkeys_registered = false;
        return;
    }
    sync_escape_hotkey(hwnd, st, canvas_active && !st.text_focus_active);
    let Some(profile) = st.hotkey_profile.as_ref() else {
        st.visible_hotkeys_registered = false;
        st.canvas_hotkeys_registered = false;
        return;
    };

    if overlay_visible != st.visible_hotkeys_registered {
        unregister_hotkeys_for_scope(
            hwnd,
            HotkeyScope::WhenOverlayVisible,
            &mut st.hotkey_actions,
        );
        st.hotkey_conflicts
            .retain(|c| c.scope != HotkeyScope::WhenOverlayVisible);
        if overlay_visible {
            let mut report = HotkeyRegistrationReport::default();
            register_hotkeys_for_scope(
                hwnd,
                profile,
                HotkeyScope::WhenOverlayVisible,
                VISIBLE_HOTKEY_ID_BASE,
                &mut st.hotkey_actions,
                &register_hotkey_win32,
                &mut report,
            );
            st.hotkey_conflicts.extend(report.conflicts);
        }
        st.visible_hotkeys_registered = overlay_visible;
    }

    if canvas_active != st.canvas_hotkeys_registered {
        unregister_hotkeys_for_scope(
            hwnd,
            HotkeyScope::WhenCanvasInteractive,
            &mut st.hotkey_actions,
        );
        st.hotkey_conflicts
            .retain(|c| !(c.scope == HotkeyScope::WhenCanvasInteractive && c.action.is_some()));
        if canvas_active {
            let mut report = HotkeyRegistrationReport::default();
            register_hotkeys_for_scope(
                hwnd,
                profile,
                HotkeyScope::WhenCanvasInteractive,
                CANVAS_HOTKEY_ID_BASE,
                &mut st.hotkey_actions,
                &register_hotkey_win32,
                &mut report,
            );
            st.hotkey_conflicts.extend(report.conflicts);
        }
        st.canvas_hotkeys_registered = canvas_active;
    }
}

fn unregister_all_hotkeys_state(st: &mut OverlayState, hwnd: HWND) {
    st.hotkey_conflicts.clear();
    unregister_all_hotkeys(hwnd, &mut st.hotkey_actions);
    st.escape_hotkey_registered = false;
    st.visible_hotkeys_registered = false;
    st.canvas_hotkeys_registered = false;
}

fn unregister_all_hotkeys(hwnd: HWND, map: &mut BTreeMap<i32, Action>) {
    // SAFETY: Unregistering Escape quick-exit hotkey alongside all profile hotkeys on `hwnd`.
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), ESCAPE_EXIT_DRAW_HOTKEY_ID);
    }
    for &id in map.keys() {
        // SAFETY: Unregistering previously registered global hotkey on `hwnd`.
        unsafe {
            let _ = UnregisterHotKey(Some(hwnd), id);
        }
    }
    map.clear();
}

pub fn compute_toolbar_origin(primary: MonitorRect, pos: ToolbarPosition) -> (i32, i32) {
    let dpi = (primary.dpi_scale * 96.0).round().max(96.0) as u32;
    let (_, _, tb_h, tb_w) = toolbar_dimensions_for(9, dpi);
    compute_toolbar_origin_for_dims(primary, pos, tb_w, tb_h)
}

fn default_export_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .and_then(|home| {
            let desktop = home.join("Desktop");
            if desktop.is_dir() {
                return Some(desktop);
            }
            let docs = home.join("Documents");
            if docs.is_dir() {
                return Some(docs);
            }
            None
        })
        .unwrap_or_else(std::env::temp_dir)
}

fn default_export_pdf_path() -> PathBuf {
    let unix_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    default_export_dir().join(format_export_pdf_filename(unix_secs))
}

fn unique_export_candidate(base: PathBuf) -> Option<PathBuf> {
    crate::export_io::unique_export_candidate(base)
}

fn resolve_export_pdf_path(dir_override: Option<&std::path::Path>) -> Option<PathBuf> {
    let base = match dir_override {
        Some(dir) => {
            let unix_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            dir.join(format_export_pdf_filename(unix_secs))
        }
        None => default_export_pdf_path(),
    };
    unique_export_candidate(base)
}

pub(crate) fn format_export_diag_zip_filename(unix_secs: u64) -> String {
    format_export_pdf_filename(unix_secs)
        .replacen("capink-", "capink-diag-", 1)
        .replacen(".pdf", ".zip", 1)
}

fn default_export_diag_zip_path() -> PathBuf {
    let unix_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    default_export_dir().join(format_export_diag_zip_filename(unix_secs))
}

fn resolve_export_diag_zip_path(dir_override: Option<&std::path::Path>) -> Option<PathBuf> {
    let base = match dir_override {
        Some(dir) => {
            let unix_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            dir.join(format_export_diag_zip_filename(unix_secs))
        }
        None => default_export_diag_zip_path(),
    };
    unique_export_candidate(base)
}

fn format_export_snapshot_png_filename(unix_secs: u64) -> String {
    format_export_pdf_filename(unix_secs)
        .replacen("capink-", "capink-snapshot-", 1)
        .replacen(".pdf", ".png", 1)
}

fn resolve_export_snapshot_png_path(dir_override: Option<&std::path::Path>) -> Option<PathBuf> {
    let unix_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let file = format_export_snapshot_png_filename(unix_secs);
    let base = match dir_override {
        Some(dir) => dir.join(file),
        None => {
            let pictures = std::env::var_os("USERPROFILE")
                .or_else(|| std::env::var_os("HOME"))
                .map(PathBuf::from)
                .map(|h| h.join("Pictures").join("CapInk"))
                .filter(|p| p.is_dir() || std::fs::create_dir_all(p).is_ok());
            pictures.unwrap_or_else(default_export_dir).join(file)
        }
    };
    unique_export_candidate(base)
}

#[inline]
fn try_begin_inflight(flag: &AtomicBool) -> bool {
    flag.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

struct ResetBoolOnDrop(Arc<AtomicBool>);

impl Drop for ResetBoolOnDrop {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Set by export worker threads when a write failed; the UI thread shows a HUD on next wakeup.
static EXPORT_FAILURE_PENDING: AtomicBool = AtomicBool::new(false);

/// Set by the diagnostics export worker after a successful write; the UI
/// thread shows a HUD confirming the export on next wakeup (#124). The full
/// written path is recorded in the `report_export_success` log line: core
/// HUD labels are `&'static str` (see `push_action_hud`), so the path
/// itself cannot be embedded in the HUD label.
static EXPORT_SUCCESS_PENDING: AtomicBool = AtomicBool::new(false);

/// Set when a settings write failed on any thread; the UI thread shows a HUD on next wakeup.
static CONFIG_SAVE_FAILURE_PENDING: AtomicBool = AtomicBool::new(false);

/// Records a settings save failure (stderr) and asks the UI thread to tell the user.
pub(crate) fn report_config_save_failure(detail: &str) {
    eprintln!("capink: settings save failed: {detail}");
    CONFIG_SAVE_FAILURE_PENDING.store(true, Ordering::Release);
    notify_overlay_wakeup();
}

/// Records an export failure (stderr) and asks the UI thread to tell the user.
fn report_export_failure(detail: &str) {
    eprintln!("capink: export failed: {detail}");
    EXPORT_FAILURE_PENDING.store(true, Ordering::Release);
    notify_overlay_wakeup();
}

/// Records a successful diagnostics export (stderr) and asks the UI thread
/// to confirm the written path with a HUD (#124).
fn report_export_success(path: &Path) {
    eprintln!("capink: diagnostics exported: {}", path.display());
    EXPORT_SUCCESS_PENDING.store(true, Ordering::Release);
    notify_overlay_wakeup();
}

/// Reports the outcome of copying a screenshot to the clipboard (#122):
/// failure goes through the export-failure HUD path (stderr + pending HUD),
/// success confirms with a dedicated HUD. Runs on the UI thread, so the
/// success HUD can be pushed directly whenever the state is reachable.
/// Both notices use the always-visible path: a copy outcome must reach the
/// user even with Presenter HUD disabled.
fn report_clipboard_result(rc: &RefCell<OverlayState>, result: &Result<(), PlatformError>) {
    match result {
        Ok(()) => {
            if let Ok(st) = rc.try_borrow() {
                let locale = st.locale;
                st.engine
                    .lock()
                    .push_action_hud_always(tr(locale, UiKey::HudClipboardCopied), qpc_now_us());
            }
        }
        Err(e) => report_export_failure(&format!("clipboard: {e}")),
    }
}

fn dispatch_export_task(flag: &Arc<AtomicBool>, task: impl FnOnce() + Send + 'static) {
    if !try_begin_inflight(flag) {
        return;
    }
    let guard_flag = Arc::clone(flag);
    #[cfg(test)]
    {
        let _reset = ResetBoolOnDrop(guard_flag);
        task();
    }
    #[cfg(not(test))]
    {
        std::thread::spawn(move || {
            let _reset = ResetBoolOnDrop(guard_flag);
            task();
        });
    }
}

/// Applies the per-user Run key. Returns `Err` with the Win32 failure so the caller can revert the
/// persisted flag and tell the user instead of claiming autostart is on.
fn sync_windows_autostart(enabled: bool) -> Result<(), String> {
    #[cfg(test)]
    {
        let _ = enabled;
        Ok(())
    }
    #[cfg(not(test))]
    {
        use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
        use windows::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW,
            RegOpenKeyExW, RegSetValueExW,
        };
        let subkey = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let val_name = w!("CapInk");
        let mut hkey = HKEY::default();
        // SAFETY: Opening per-user HKCU Run key with KEY_SET_VALUE access.
        let opened =
            unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_SET_VALUE, &mut hkey) };
        if opened.is_err() {
            return Err(format!("open HKCU Run key failed: {opened:?}"));
        }
        let result = if enabled {
            match std::env::current_exe() {
                Ok(exe) => {
                    let quoted = format!("\"{}\"", exe.display());
                    let wide = to_wide_z(&quoted);
                    // SAFETY: Passing UTF-16 byte slice of NUL-terminated command line to `RegSetValueExW`.
                    let bytes = unsafe {
                        std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2)
                    };
                    // SAFETY: Writing NUL-terminated UTF-16 executable path into opened `HKEY_CURRENT_USER` Run key.
                    let set =
                        unsafe { RegSetValueExW(hkey, val_name, Some(0), REG_SZ, Some(bytes)) };
                    if set.is_err() {
                        Err(format!("write HKCU Run value failed: {set:?}"))
                    } else {
                        Ok(())
                    }
                }
                Err(e) => Err(format!("current_exe failed: {e}")),
            }
        } else {
            // SAFETY: Deleting per-user Run value when autostart is disabled.
            let del = unsafe { RegDeleteValueW(hkey, val_name) };
            if del.is_err() && del != ERROR_FILE_NOT_FOUND {
                Err(format!("delete HKCU Run value failed: {del:?}"))
            } else {
                Ok(())
            }
        };
        // SAFETY: Closing opened HKCU registry handle.
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        result
    }
}

/// Shows a localized failure HUD on the UI thread (no-op if the overlay state is borrowed).
fn show_failure_hud(rc: &Rc<RefCell<OverlayState>>, key: UiKey) {
    if let Ok(st) = rc.try_borrow() {
        st.engine
            .lock()
            .push_action_hud(tr(st.locale, key), qpc_now_us());
    }
}

#[inline]
fn mark_cursor_ring_aabb(eng: &mut CapInkEngine, nx: f32, ny: f32, radius_dip: f32) {
    let mon_w = (eng.doc.monitor.width as f32).max(1.0);
    let mon_h = (eng.doc.monitor.height as f32).max(1.0);
    let pad_dip = radius_dip + 6.0;
    let rx = (pad_dip / mon_w).clamp(0.0, 1.0);
    let ry = (pad_dip / mon_h).clamp(0.0, 1.0);
    eng.mark_norm_aabb_dirty(
        Aabb2D::new(
            (nx - rx).clamp(0.0, 1.0),
            (ny - ry).clamp(0.0, 1.0),
            (nx + rx).clamp(0.0, 1.0),
            (ny + ry).clamp(0.0, 1.0),
        ),
        0.0,
    );
}

#[inline]
fn update_cursor_ring_overlay(
    surf: &mut WindowsD2dSurface,
    eng: &mut CapInkEngine,
    last_ring: &mut Option<(f32, f32, f32)>,
    enabled: bool,
    pos_norm: Option<(f32, f32)>,
) {
    if let Some((ox, oy, or)) = last_ring.take() {
        mark_cursor_ring_aabb(eng, ox, oy, or);
    }
    if !enabled || eng.click_through || !eng.overlay_visible {
        surf.set_cursor_ring(None, 0.0, eng.active_color);
        return;
    }
    let radius_dip = if let Some(ov) = eng.get_tool_width_dip(eng.active_tool) {
        match eng.active_tool {
            ToolKind::Spotlight => {
                (eng.spotlight_radius_norm() * eng.doc.monitor.height as f32).max(72.0)
            }
            ToolKind::EraserStroke | ToolKind::EraserArea => {
                (eng.eraser_radius_norm() * eng.doc.monitor.width as f32).max(4.0)
            }
            ToolKind::Redact => ov.clamp(6.0, 48.0) * 0.5,
            _ => ov * 0.5,
        }
    } else {
        match eng.active_tool {
            ToolKind::Highlighter => eng.config.highlighter_width_dip * 0.5,
            ToolKind::Laser => eng.laser_width_dip() * 0.5,
            ToolKind::Line | ToolKind::Arrow | ToolKind::Rect | ToolKind::Ellipse => {
                eng.shape_width_dip() * 0.5
            }
            ToolKind::Redact => 6.0,
            ToolKind::EraserStroke | ToolKind::EraserArea => {
                (eng.eraser_radius_norm() * eng.doc.monitor.width as f32).max(4.0)
            }
            ToolKind::Spotlight => {
                (eng.spotlight_radius_norm() * eng.doc.monitor.height as f32).max(72.0)
            }
            _ => eng.config.base_pen_width_dip * 0.5,
        }
    };
    let clamped_r = radius_dip.max(2.5);
    surf.set_cursor_ring(pos_norm, clamped_r, eng.active_color);
    if let Some((nx, ny)) = pos_norm {
        mark_cursor_ring_aabb(eng, nx, ny, clamped_r);
        *last_ring = Some((nx, ny, clamped_r));
    }
}

fn set_toolbar_hidden_for_draw(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>, hide: bool) {
    let tb_to_toggle = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        if hide {
            if st.auto_hide_while_drawing && !st.toolbar_hidden_for_draw && st.toolbar_visible {
                st.toolbar_hidden_for_draw = true;
                st.toolbar.as_ref().map(|tb| (tb.hwnd, true))
            } else {
                None
            }
        } else if st.toolbar_hidden_for_draw {
            st.toolbar_hidden_for_draw = false;
            let show = st.toolbar_visible && st.engine.lock().overlay_visible;
            st.toolbar.as_ref().map(|tb| (tb.hwnd, !show))
        } else {
            None
        }
    };
    if let Some((tb_hwnd, should_hide)) = tb_to_toggle
        && is_overlay_alive(hwnd)
    {
        // SAFETY: Hiding or restoring owned toolbar during active drawing without stealing focus.
        unsafe {
            let _ = ShowWindow(
                tb_hwnd,
                if should_hide {
                    SW_HIDE
                } else {
                    SW_SHOWNOACTIVATE
                },
            );
        }
    }
}

fn capture_desktop_with_stealth_toolbar(
    hwnd: HWND,
    rc: &Rc<RefCell<OverlayState>>,
    monitor: MonitorRect,
    cloak_overlay: bool,
) -> Option<BgraScreenSnapshot> {
    let (tb_opt, tb_vis_cfg, prev_visible, hide_toolbar) = {
        let Ok(st) = rc.try_borrow() else {
            return None;
        };
        let eng = st.engine.lock();
        (
            st.toolbar.clone(),
            st.toolbar_visible,
            eng.overlay_visible,
            cloak_overlay || eng.toolbar_excluded_from_capture,
        )
    };

    if cloak_overlay {
        apply_cloaked(hwnd, true);
    }
    if hide_toolbar && let Some(tb) = tb_opt.as_ref() {
        // SAFETY: Hiding toolbar briefly during desktop capture.
        unsafe {
            let _ = ShowWindow(tb.hwnd, SW_HIDE);
        }
    }
    if !is_overlay_alive(hwnd) {
        return None;
    }
    if cloak_overlay || hide_toolbar {
        // SAFETY: Flushing DWM frame so hidden toolbar/overlay is omitted from GDI BitBlt.
        unsafe {
            let _ = DwmFlush();
        }
    }

    let snap = capture_screen_region_bgra(
        monitor.phys_x,
        monitor.phys_y,
        monitor.physical_width(),
        monitor.physical_height(),
    )
    .ok();
    if !is_overlay_alive(hwnd) {
        return None;
    }

    let reveal = if cloak_overlay {
        prev_visible || snap.is_some()
    } else {
        prev_visible
    };
    if cloak_overlay {
        apply_cloaked(hwnd, !reveal);
    }
    if reveal
        && hide_toolbar
        && tb_vis_cfg
        && let Some(tb) = tb_opt.as_ref()
    {
        // SAFETY: Restoring toolbar visibility without stealing focus.
        unsafe {
            let _ = ShowWindow(tb.hwnd, SW_SHOWNOACTIVATE);
        }
    }
    snap
}

/// Structurally redacts any `"auth_token"` JSON string value even when key, colon,
/// and value span multiple lines or arbitrary whitespace.
pub(crate) fn redact_json_auth_token_multiline(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(raw.len());
    let mut i = 0usize;
    let mut last_copied = 0usize;

    while i < bytes.len() {
        if bytes[i] != b'"' {
            i += 1;
            continue;
        }
        let str_start = i;
        i += 1;
        let mut escaped = false;
        while i < bytes.len() {
            if escaped {
                escaped = false;
                i += 1;
            } else if bytes[i] == b'\\' {
                escaped = true;
                i += 1;
            } else if bytes[i] == b'"' {
                i += 1;
                break;
            } else {
                i += 1;
            }
        }
        let str_end = i;
        if str_end <= str_start + 1 || bytes[str_end - 1] != b'"' {
            continue;
        }
        let inner = &raw[str_start + 1..str_end - 1];
        if !inner.eq_ignore_ascii_case("auth_token")
            && !inner.eq_ignore_ascii_case("license_token")
            && !inner.eq_ignore_ascii_case("email")
        {
            continue;
        }

        let mut j = str_end;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b':' {
            continue;
        }
        j += 1;
        while j < bytes.len() && bytes[j].is_ascii_whitespace() {
            j += 1;
        }
        if j >= bytes.len() || bytes[j] != b'"' {
            continue;
        }
        let val_start = j;
        j += 1;
        let mut val_escaped = false;
        while j < bytes.len() {
            if val_escaped {
                val_escaped = false;
                j += 1;
            } else if bytes[j] == b'\\' {
                val_escaped = true;
                j += 1;
            } else if bytes[j] == b'"' {
                j += 1;
                break;
            } else {
                j += 1;
            }
        }
        let val_end = j;
        let is_empty_val =
            val_end >= val_start + 2 && bytes[val_end - 1] == b'"' && val_end == val_start + 2;

        out.push_str(&raw[last_copied..str_end]);
        if is_empty_val {
            out.push_str(": \"\"");
        } else {
            out.push_str(": \"<REDACTED>\"");
        }
        last_copied = val_end;
        i = val_end;
    }

    out.push_str(&raw[last_copied..]);
    out
}

fn collect_rolling_logs_for_diag(config_path: Option<&PathBuf>) -> String {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(p) = config_path.and_then(|cp| cp.parent()) {
        candidates.push(p.join("logs"));
    }
    if let Some(p) = AppConfig::default_path().parent() {
        let d = p.join("logs");
        if !candidates.contains(&d) {
            candidates.push(d);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        let d = PathBuf::from(local).join("CapInk").join("logs");
        if !candidates.contains(&d) {
            candidates.push(d);
        }
    }

    const MAX_LOG_BYTES: usize = 1024 * 1024;
    let mut out = String::new();
    for dir in candidates {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                let name = p.file_name()?.to_str()?;
                if name.starts_with("capink-")
                    && name.ends_with(".log")
                    && std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_file())
                {
                    Some(p)
                } else {
                    None
                }
            })
            .collect();
        files.sort();
        for file in files {
            if let Ok(content) = std::fs::read_to_string(&file) {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                let remaining = MAX_LOG_BYTES.saturating_sub(out.len());
                if remaining == 0 {
                    break;
                }
                if content.len() <= remaining {
                    out.push_str(&content);
                } else {
                    let mut start = content.len() - remaining;
                    while start < content.len() && !content.is_char_boundary(start) {
                        start += 1;
                    }
                    out.push_str(&content[start..]);
                }
            }
        }
        if !out.is_empty() {
            break;
        }
    }
    if out.is_empty() {
        "No rolling log files present; live diagnostics snapshot exported cleanly.\n".to_owned()
    } else {
        out
    }
}

fn export_diagnostics_from_tray(rc: &Rc<RefCell<OverlayState>>) {
    let (
        inflight,
        monitors_count,
        config_path,
        dir_override,
        mut perf,
        renderer_backend,
        quality_tier,
    ) = {
        let Ok(st) = rc.try_borrow() else {
            return;
        };
        #[cfg(test)]
        let dir_override = st.export_dir_override.clone();
        #[cfg(not(test))]
        let dir_override: Option<PathBuf> = None;
        let tier = st.engine.lock().quality_tier();
        (
            Arc::clone(&st.inflight_export),
            st.monitors.len().max(1),
            st.config_path.clone(),
            dir_override,
            st.telemetry.summary(),
            st.renderer_backend,
            tier,
        )
    };
    perf.quality_tier = quality_tier;

    dispatch_export_task(&inflight, move || {
        let caps = crate::windows::probe_capabilities();
        let sys = DiagSystemInfo {
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            os: caps.os,
            arch: std::env::consts::ARCH.to_owned(),
            monitors_count,
            backend: format!("{} (configured={renderer_backend:?})", caps.gpu_backend),
        };

        let cfg_file = config_path.clone().unwrap_or_else(AppConfig::default_path);
        let raw_cfg = std::fs::read_to_string(&cfg_file).unwrap_or_else(|_| "{}".to_owned());
        let settings_json =
            capink_diag::scrub_sensitive(&redact_json_auth_token_multiline(&raw_cfg));
        let logs_raw = collect_rolling_logs_for_diag(config_path.as_ref());
        let Some(out_path) = resolve_export_diag_zip_path(dir_override.as_deref()) else {
            report_export_failure("diagnostics zip: no free file name");
            return;
        };
        match export_diag_zip(&out_path, &sys, &perf, &settings_json, &logs_raw) {
            Ok(()) => report_export_success(&out_path),
            Err(e) => report_export_failure(&format!("diagnostics zip: {e}")),
        }
    });
}

#[inline]
fn action_to_debounce_key(action: Action) -> DebounceKey {
    match action {
        Action::ToggleOverlay => DebounceKey::ToggleOverlay,
        Action::ToggleClickThrough => DebounceKey::ToggleClickThrough,
        Action::ToggleToolbarCaptureVisibility => DebounceKey::ToggleStealthCapture,
        Action::ToggleWhiteboard => DebounceKey::CycleBoardMode,
        Action::ToggleBlackboard => DebounceKey::CycleBoardMode,
        Action::ToggleFreezeZoom => DebounceKey::ToggleFreezeZoom,
        Action::ClearBoard => DebounceKey::ClearBoard,
        Action::ScreenshotClipboard => DebounceKey::ScreenshotClipboard,
        Action::SaveSnapshotPng => DebounceKey::SaveSnapshotPng,
        Action::ExportPdf => DebounceKey::ExportPdf,
        Action::ToggleShapeFilled => DebounceKey::ToggleShapeFilled,
        Action::CycleStrokeStyle => DebounceKey::CycleStrokeStyle,
        Action::CycleTextFont => DebounceKey::CycleTextFont,
        Action::ToggleTextBackdrop => DebounceKey::ToggleTextBackdrop,
        Action::ToggleTimer => DebounceKey::ToggleTimer,
        Action::ToggleLoupe => DebounceKey::ToggleLoupe,
        Action::ToggleRainbowInk => DebounceKey::ToggleRainbowInk,
        Action::ToggleCursorHighlight => DebounceKey::ToggleCursorHighlight,
        Action::ToggleCameraBubble => DebounceKey::ToggleCameraBubble,
        Action::ToggleKeyCastHud => DebounceKey::ToggleKeyCastHud,
        Action::SelectTool(_)
        | Action::CycleColor
        | Action::Undo
        | Action::Redo
        | Action::NextPage
        | Action::PrevPage
        | Action::NewPage
        | Action::AdjustTimerSecs(_)
        | Action::ResetTimer
        | Action::IncreaseWidth
        | Action::DecreaseWidth
        | Action::ToggleFadingInk => DebounceKey::Repeatable,
    }
}

fn hud_label_for_action(
    action: Action,
    eng: &CapInkEngine,
    locale: Locale,
) -> Option<&'static str> {
    let key = match action {
        Action::SelectTool(ToolKind::Pen) => UiKey::ToolPen,
        Action::SelectTool(ToolKind::Highlighter) => UiKey::ToolHighlighter,
        Action::SelectTool(ToolKind::EraserStroke) => UiKey::ToolEraser,
        Action::SelectTool(ToolKind::EraserArea) => UiKey::ToolEraserArea,
        Action::SelectTool(ToolKind::Arrow) => UiKey::ToolArrow,
        Action::SelectTool(ToolKind::Rect) => UiKey::ToolRectangle,
        Action::SelectTool(ToolKind::Ellipse) => UiKey::ToolEllipse,
        Action::SelectTool(ToolKind::Line) => UiKey::ToolLine,
        Action::SelectTool(ToolKind::TextBlock) => UiKey::ToolTextBlock,
        Action::SelectTool(ToolKind::StepBadge) => UiKey::ToolStepBadge,
        Action::SelectTool(ToolKind::Laser) => UiKey::ToolLaserPointer,
        Action::SelectTool(ToolKind::Spotlight) => UiKey::ToolSpotlight,
        Action::SelectTool(ToolKind::Redact) => UiKey::ToolRedact,
        Action::ToggleTimer => UiKey::ToolTimer,
        Action::ToggleLoupe => UiKey::ToolLoupe,
        Action::ToggleRainbowInk => UiKey::ToolRainbowInk,
        Action::ToggleFadingInk => {
            if eng.fading_ink_enabled {
                UiKey::HudFadingInkOn
            } else {
                UiKey::HudFadingInkOff
            }
        }
        Action::ToggleCursorHighlight => {
            if eng.cursor_highlight.enabled {
                UiKey::HudCursorHaloOn
            } else {
                UiKey::HudCursorHaloOff
            }
        }
        Action::ToggleCameraBubble => {
            if eng.camera_bubble_active {
                UiKey::HudCameraOn
            } else {
                UiKey::HudCameraOff
            }
        }
        Action::ToggleKeyCastHud => {
            if eng.keycast_config.enabled {
                UiKey::HudKeyCastOn
            } else {
                UiKey::HudKeyCastOff
            }
        }
        Action::ToggleWhiteboard => UiKey::BoardWhiteboard,
        Action::ToggleBlackboard => UiKey::BoardBlackboard,
        Action::ToggleFreezeZoom => UiKey::ToolFreezeZoom,
        Action::ToggleClickThrough => UiKey::ToolClickThrough,
        Action::ToggleShapeFilled => UiKey::ToolToggleFill,
        Action::CycleStrokeStyle => UiKey::ToolStrokeStyle,
        Action::CycleTextFont => {
            if let Some(p) = PRESET_FONT_FAMILIES
                .iter()
                .copied()
                .find(|&f| f.eq_ignore_ascii_case(eng.text_font_family()))
            {
                return Some(p);
            }
            UiKey::HudTextFontUpdated
        }
        Action::ToggleTextBackdrop => {
            if eng.text_background_pill() {
                UiKey::HudTextBackdropOn
            } else {
                UiKey::HudTextBackdropOff
            }
        }
        Action::IncreaseWidth => UiKey::HudWidthIncreased,
        Action::DecreaseWidth => UiKey::HudWidthDecreased,
        Action::Undo if eng.doc.strokes.len() < usize::MAX => UiKey::ToolUndo,
        Action::Redo => UiKey::ToolRedo,
        Action::ClearBoard => UiKey::ToolClearBoard,
        _ => return None,
    };
    Some(tr(locale, key))
}

fn resolve_target_monitor(
    monitors: &[MonitorRect],
    mode: MonitorTargetMode,
) -> (usize, MonitorRect) {
    if monitors.is_empty() {
        return (
            0,
            MonitorRect::new(capink_core::MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap(),
        );
    }
    match mode {
        MonitorTargetMode::AllMonitors => (0, virtual_desktop_rect(monitors)),
        MonitorTargetMode::ActiveMonitor => {
            let idx = active_monitor_index_for_cursor(monitors);
            (idx, monitors[idx])
        }
        MonitorTargetMode::SpecificMonitor { index } => {
            let clamped = index.min(monitors.len().saturating_sub(1));
            (clamped, monitors[clamped])
        }
    }
}

fn apply_resolved_monitor(
    hwnd: HWND,
    rc: &Rc<RefCell<OverlayState>>,
    idx: usize,
    updated: MonitorRect,
) {
    let (tb_opt, wt_opt) = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        st.active_monitor_idx = idx;
        // Monitor retarget mid-gesture: drop pointer state before the
        // geometry jump; capture is released below, outside the borrow,
        // and the engine cancels its own interaction in set_monitor (#201).
        st.mouse_down = false;
        st.panning = false;
        st.active_pen_contact = None;
        st.pacing_flush_pending = false;
        st.coalesced_moves = 0;
        st.monitor = updated;
        let phys_w = updated.physical_width();
        let phys_h = updated.physical_height();
        let monitor_hz = updated.refresh_rate_hz;
        let eff_profile = match st.perf_profile {
            PerformanceProfile::Auto => st.recommended_profile,
            explicit => explicit,
        };
        let eff_fps = resolve_effective_target_fps(monitor_hz, st.target_fps, eff_profile);
        let budget_us = frame_budget_us_for_fps(eff_fps);
        let OverlayState {
            engine,
            surface,
            surface_dims,
            telemetry,
            ..
        } = &mut *st;
        telemetry.set_drop_budget_us(budget_us);
        {
            let mut eng = engine.lock();
            eng.set_monitor(updated);
            eng.set_target_frame_budget_us(budget_us);
            eng.mark_all_dirty();
            if let Some(surf) = surface.as_mut() {
                apply_overlay_resize(surf, surface_dims, phys_w, phys_h, updated.dpi_scale);
                render_surface_and_record(surf, &mut eng, telemetry);
            }
        }
        (st.toolbar.clone(), st.wintab.take())
    };

    let phys_w = updated.physical_width();
    let phys_h = updated.physical_height();
    if let Ok(mut st) = rc.try_borrow_mut() {
        st.suppress_dpi_reentry = true;
    }
    // SAFETY: Releasing any pointer capture held across the monitor jump
    // so the gesture cannot continue against stale geometry (#201).
    // Windows does not guarantee WM_CAPTURECHANGED for topology changes.
    unsafe {
        let _ = ReleaseCapture();
    }
    // SAFETY: Updating overlay window origin & physical dimensions with zero `RefCell` borrows held.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            updated.phys_x,
            updated.phys_y,
            phys_w as i32,
            phys_h as i32,
            SWP_NOACTIVATE,
        );
    }
    if is_overlay_alive(hwnd)
        && let Ok(mut st) = rc.try_borrow_mut()
    {
        st.suppress_dpi_reentry = false;
    }
    if !is_overlay_alive(hwnd) {
        return;
    }
    if let Some(tb) = tb_opt.as_ref() {
        tb.reposition_to_monitor(updated);
    }
    if is_overlay_alive(hwnd)
        && let Ok(mut st) = rc.try_borrow_mut()
        && let Some(cam) = st.camera_window.as_mut()
    {
        cam.reposition_to_monitor(updated);
    }
    if let Some(mut wt) = wt_opt {
        wt.update_output_rect(updated);
        if is_overlay_alive(hwnd)
            && let Ok(mut st) = rc.try_borrow_mut()
            && st.wintab.is_none()
        {
            st.wintab = Some(wt);
        }
    }
    if is_overlay_alive(hwnd) {
        sync_overlay_and_toolbar(hwnd, rc);
    }
}

fn persist_overlay_settings(rc: &Rc<RefCell<OverlayState>>) {
    let snapshot = {
        let Ok(st) = rc.try_borrow() else {
            return;
        };
        let Some(path) = st.config_path.clone() else {
            return;
        };
        let eng = st.engine.lock();
        (
            path,
            st.monitor_target,
            st.theme,
            st.language,
            st.motion_pref,
            st.high_contrast,
            st.perf_profile,
            st.target_fps,
            st.auto_hide_while_drawing,
            st.cursor_ring_enabled,
            st.click_ripples_enabled,
            st.presenter_hud_enabled,
            st.autostart,
            eng.config.base_pen_width_dip,
            eng.config.highlighter_width_dip,
            eng.laser_width_dip(),
            eng.shape_width_dip(),
            eng.eraser_radius_norm(),
            eng.text_font_size_dip(),
            eng.text_font_family().to_owned(),
            eng.text_bold(),
            eng.text_italic(),
            eng.text_background_pill(),
            eng.step_badge_radius_dip(),
            eng.per_tool_widths().clone(),
            eng.spotlight_radius_norm(),
            eng.loupe_scale,
            eng.shape_filled,
            eng.stroke_style,
            eng.rainbow_ink,
            eng.fading_ink_enabled,
            eng.config.fading_lifetime_ms,
            eng.spotlight_follow_cursor,
            eng.spotlight_dim_opacity(),
            eng.auto_save_sessions,
            eng.custom_board_color,
            eng.doc.grid,
            eng.cursor_highlight,
            eng.keycast_config,
            eng.camera_config.clone(),
        )
    };
    let (
        path,
        monitor_target,
        theme,
        language,
        motion_pref,
        high_contrast,
        perf_profile,
        target_fps,
        auto_hide_while_drawing,
        cursor_ring,
        click_ripples,
        presenter_hud,
        autostart,
        base_pen_w,
        hl_w,
        laser_w,
        shape_w,
        eraser_r,
        text_fs,
        text_font,
        text_bold,
        text_italic,
        text_backdrop,
        badge_r,
        per_tool_w,
        spot_r,
        loupe_s,
        shape_filled,
        stroke_style,
        rainbow_ink,
        fading_enabled,
        fading_ms,
        spot_follow,
        spot_dim,
        auto_save_sessions,
        custom_board_color,
        grid_style,
        cursor_highlight,
        keycast_cfg,
        camera_cfg,
    ) = snapshot;
    AppConfig::enqueue_update_locked(&path, move |cfg| {
        cfg.display.monitor_target = monitor_target;
        cfg.toolbar.theme = theme;
        cfg.toolbar.auto_hide_while_drawing = auto_hide_while_drawing;
        cfg.canvas.cursor_ring = cursor_ring;
        cfg.canvas.click_ripples = click_ripples;
        cfg.canvas.presenter_hud = presenter_hud;
        cfg.canvas.grid_style = grid_style;
        cfg.canvas.spotlight.radius_norm = spot_r;
        cfg.canvas.spotlight.follow_cursor = spot_follow;
        cfg.canvas.spotlight.dim_opacity = spot_dim;
        cfg.canvas.fading_ink.enabled = fading_enabled;
        cfg.canvas.fading_ink.lifetime_ms = fading_ms;
        cfg.canvas.auto_save_sessions = auto_save_sessions;
        cfg.canvas.custom_board_color = custom_board_color;
        cfg.canvas.loupe_scale = loupe_s;
        cfg.canvas.cursor_highlight = cursor_highlight;
        cfg.canvas.keycast = keycast_cfg;
        cfg.camera = camera_cfg.clone();
        cfg.tools.base_pen_width_dip = base_pen_w;
        cfg.tools.highlighter_width_dip = hl_w;
        cfg.tools.laser_width_dip = laser_w;
        cfg.tools.shape_width_dip = shape_w;
        cfg.tools.shape_filled_default = shape_filled;
        cfg.tools.default_stroke_style = stroke_style;
        cfg.tools.rainbow_ink = rainbow_ink;
        cfg.tools.eraser_radius_norm = eraser_r;
        cfg.tools.text_font_size_dip = text_fs;
        cfg.tools.text_font_family = text_font.clone();
        cfg.tools.text_bold = text_bold;
        cfg.tools.text_italic = text_italic;
        cfg.tools.text_background_pill = text_backdrop;
        cfg.tools.step_badge_radius_dip = badge_r;
        cfg.tools.per_tool_widths = per_tool_w.clone();
        cfg.system.language = language.canonical_tag().to_owned();
        cfg.system.autostart = autostart;
        cfg.accessibility.reduced_motion = motion_pref;
        cfg.accessibility.high_contrast = high_contrast;
        cfg.performance.profile = perf_profile;
        cfg.performance.target_fps = target_fps;
    });
}

fn schedule_persist_overlay_settings(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>) {
    let should_arm = if let Ok(mut st) = rc.try_borrow_mut() {
        if st.config_path.is_none() {
            return;
        }
        st.config_persist_pending = true;
        true
    } else {
        false
    };
    if should_arm && is_overlay_alive(hwnd) {
        // SAFETY: Coalescing rapid wheel/hotkey config writes onto a single UI timer.
        unsafe {
            let _ = SetTimer(
                Some(hwnd),
                CONFIG_PERSIST_TIMER_ID,
                CONFIG_PERSIST_DEBOUNCE_MS,
                None,
            );
        }
    }
}

fn switch_to_monitor(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>, idx: usize) {
    let mons = enumerate_monitors();
    let target_opt = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        if !mons.is_empty() {
            st.monitors = mons;
        }
        st.monitors.get(idx).copied().map(|m| {
            st.monitor_target = MonitorTargetMode::SpecificMonitor { index: idx };
            (idx, m)
        })
    };
    let Some((resolved_idx, updated)) = target_opt else {
        return;
    };
    persist_overlay_settings(rc);
    apply_resolved_monitor(hwnd, rc, resolved_idx, updated);
}

fn build_live_app_config_snapshot(st: &OverlayState) -> (AppConfig, bool, StrokeStyleKind) {
    // Queued saves are applied on top of the file: a draft built from stale disk data would
    // overwrite the pending changes when the user presses Save (#190).
    let mut cfg = match st.config_path.as_ref() {
        Some(path) => AppConfig::load_with_pending(path),
        None => AppConfig::default(),
    };
    let eng = st.engine.lock();
    let shape_filled = eng.shape_filled;
    let stroke_style = eng.stroke_style;
    cfg.tools.shape_filled_default = shape_filled;
    cfg.tools.default_stroke_style = stroke_style;
    cfg.tools.rainbow_ink = eng.rainbow_ink;
    cfg.tools.base_pen_width_dip = eng.config.base_pen_width_dip;
    cfg.tools.highlighter_width_dip = eng.config.highlighter_width_dip;
    cfg.tools.laser_width_dip = eng.laser_width_dip();
    cfg.tools.shape_width_dip = eng.shape_width_dip();
    cfg.tools.eraser_radius_norm = eng.eraser_radius_norm();
    cfg.tools.text_font_size_dip = eng.text_font_size_dip();
    cfg.tools.text_font_family = eng.text_font_family().to_owned();
    cfg.tools.text_bold = eng.text_bold();
    cfg.tools.text_italic = eng.text_italic();
    cfg.tools.text_background_pill = eng.text_background_pill();
    cfg.tools.step_badge_radius_dip = eng.step_badge_radius_dip();
    cfg.tools.per_tool_widths = eng.per_tool_widths().clone();
    cfg.toolbar.theme = st.theme;
    cfg.toolbar.excluded_from_capture = eng.toolbar_excluded_from_capture;
    cfg.toolbar.auto_hide_while_drawing = st.auto_hide_while_drawing;
    cfg.canvas.cursor_ring = st.cursor_ring_enabled;
    cfg.canvas.click_ripples = st.click_ripples_enabled;
    cfg.canvas.presenter_hud = st.presenter_hud_enabled;
    cfg.canvas.grid_style = eng.doc.grid;
    cfg.canvas.spotlight.radius_norm = eng.spotlight_radius_norm();
    cfg.canvas.spotlight.follow_cursor = eng.spotlight_follow_cursor;
    cfg.canvas.spotlight.dim_opacity = eng.spotlight_dim_opacity();
    cfg.canvas.fading_ink.enabled = eng.fading_ink_enabled;
    cfg.canvas.fading_ink.lifetime_ms = eng.config.fading_lifetime_ms;
    cfg.canvas.loupe_scale = eng.loupe_scale;
    cfg.canvas.auto_save_sessions = eng.auto_save_sessions;
    cfg.canvas.custom_board_color = eng.custom_board_color;
    cfg.canvas.cursor_highlight = eng.cursor_highlight;
    cfg.canvas.keycast = eng.keycast_config;
    cfg.camera = eng.camera_config.clone();
    cfg.system.language = st.language.canonical_tag().to_owned();
    cfg.system.autostart = st.autostart;
    cfg.accessibility.reduced_motion = st.motion_pref;
    cfg.accessibility.high_contrast = st.high_contrast;
    cfg.performance.profile = st.perf_profile;
    cfg.performance.target_fps = st.target_fps;
    cfg.display.monitor_target = st.monitor_target;
    cfg.hotkeys.global_enabled = st.hotkey_profile.is_some();
    if let Some(ref hp) = st.hotkey_profile {
        cfg.hotkeys.layout = hp.layout;
        let defaults = HotkeyProfile::default_for(hp.layout);
        cfg.hotkeys.overrides = hp
            .bindings
            .iter()
            .filter_map(|(&action, &binding)| {
                (defaults.bindings.get(&action) != Some(&binding)).then_some((action, binding))
            })
            .collect();
    }
    cfg.sanitize();
    (cfg, shape_filled, stroke_style)
}

fn open_settings_window(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>) {
    let existing = rc
        .try_borrow()
        .ok()
        .and_then(|st| st.settings_window.clone());
    if let Some(sw) = existing {
        // SAFETY: Querying if previous Settings HWND is still alive on UI thread.
        if unsafe { IsWindow(Some(sw.hwnd)).as_bool() } {
            sw.focus_existing();
            return;
        }
    }

    let open_args = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        st.settings_open = true;
        unregister_all_hotkeys_state(&mut st, hwnd);
        let (cfg, shape_filled, stroke_style) = build_live_app_config_snapshot(&st);
        (
            st.monitor,
            cfg,
            shape_filled,
            stroke_style,
            st.locale,
            st.config_path.clone(),
            Arc::clone(&st.settings_pending_apply),
        )
    };
    if is_overlay_alive(hwnd) {
        sync_overlay_and_toolbar(hwnd, rc);
    }

    match SettingsWindowHandle::open_or_focus(
        hwnd,
        open_args.0,
        open_args.1,
        open_args.2,
        open_args.3,
        open_args.4,
        open_args.5,
        open_args.6,
    ) {
        Ok(handle) => {
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.settings_window = Some(handle);
            }
        }
        Err(_) => {
            rearm_hotkeys_after_settings_close(hwnd, rc, None);
        }
    }
}

fn apply_settings_update(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>) {
    let update_opt = rc
        .try_borrow()
        .ok()
        .and_then(|st| st.settings_pending_apply.lock().take());
    let Some(update) = update_opt else {
        return;
    };

    let hw = probe_hardware_spec();
    let new_cfg = update.app_config;
    let new_hk = new_cfg
        .hotkeys
        .resolve_profile()
        .unwrap_or_else(|_| HotkeyProfile::default_for(new_cfg.hotkeys.layout));
    let new_lang = LanguageSetting::from_str_lossy(&new_cfg.system.language);
    let new_locale = resolve_locale_from_setting(new_lang);
    let rec = recommend_profile(&hw, new_cfg.performance.profile);

    let (tb_opt, new_autostart, title_locale_opt) = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        let prev_loc = st.locale;
        st.theme = new_cfg.toolbar.theme;
        st.high_contrast = match st.theme {
            ToolbarTheme::HighContrast => true,
            ToolbarTheme::Dark | ToolbarTheme::Light => false,
            ToolbarTheme::System => {
                crate::windows::detect_system_theme()
                    == capink_core::toolbar::ResolvedTheme::HighContrast
            }
        };
        st.language = new_lang;
        st.locale = new_locale;
        st.auto_hide_while_drawing = new_cfg.toolbar.auto_hide_while_drawing;
        st.cursor_ring_enabled = new_cfg.canvas.cursor_ring;
        st.click_ripples_enabled = new_cfg.canvas.click_ripples;
        st.presenter_hud_enabled = new_cfg.canvas.presenter_hud;
        st.autostart = new_cfg.system.autostart;
        st.perf_profile = new_cfg.performance.profile;
        st.recommended_profile = rec.recommended;
        st.prefer_high_perf_gpu = rec.prefer_high_perf_gpu;
        st.target_fps = new_cfg.performance.target_fps;
        st.hotkey_profile = if new_cfg.hotkeys.global_enabled {
            Some(new_hk.clone())
        } else {
            None
        };

        let eff_fps =
            resolve_effective_target_fps(st.monitor.refresh_rate_hz, st.target_fps, rec.effective);
        let budget_us = frame_budget_us_for_fps(eff_fps);
        st.telemetry.set_drop_budget_us(budget_us);

        {
            let OverlayState {
                engine,
                surface,
                telemetry,
                ..
            } = &mut *st;
            let mut eng = engine.lock();
            eng.shape_filled = update.shape_filled;
            eng.stroke_style = update.stroke_style;
            eng.rainbow_ink = new_cfg.tools.rainbow_ink;
            eng.fading_ink_enabled = new_cfg.canvas.fading_ink.enabled;
            eng.set_fading_lifetime_ms(new_cfg.canvas.fading_ink.lifetime_ms);
            eng.set_spotlight_follow_cursor(new_cfg.canvas.spotlight.follow_cursor);
            eng.set_spotlight_dim_opacity(new_cfg.canvas.spotlight.dim_opacity);
            eng.auto_save_sessions = new_cfg.canvas.auto_save_sessions;
            eng.set_custom_board_color(new_cfg.canvas.custom_board_color);
            eng.set_grid_style(new_cfg.canvas.grid_style);
            eng.set_text_font_size_dip(new_cfg.tools.text_font_size_dip);
            eng.set_text_font_family(&new_cfg.tools.text_font_family);
            eng.set_text_bold(new_cfg.tools.text_bold);
            eng.set_text_italic(new_cfg.tools.text_italic);
            eng.set_text_background_pill(new_cfg.tools.text_background_pill);
            eng.toolbar_excluded_from_capture = new_cfg.toolbar.excluded_from_capture;
            eng.click_ripples_enabled = new_cfg.canvas.click_ripples;
            eng.presenter_hud_enabled = new_cfg.canvas.presenter_hud;
            eng.cursor_highlight = new_cfg.canvas.cursor_highlight;
            eng.keycast_config = new_cfg.canvas.keycast;
            eng.camera_config = new_cfg.camera;
            eng.apply_hardware_recommendation(&rec);
            eng.set_target_frame_budget_us(budget_us);
            eng.mark_all_dirty();
            if let Some(surf) = surface.as_mut() {
                surf.set_locale(new_locale.bcp47_tag());
                render_surface_and_record(surf, &mut eng, telemetry);
            }
        }
        if let Some(tray) = st.tray.as_mut() {
            tray.update_tooltip(new_locale);
        }
        (
            st.toolbar.clone(),
            st.autostart,
            (prev_loc != new_locale).then_some(new_locale),
        )
    };

    if let Err(e) = sync_windows_autostart(new_autostart) {
        eprintln!("capink: autostart update failed: {e}");
        if let Ok(mut st) = rc.try_borrow_mut() {
            st.autostart = !new_autostart;
        }
        persist_overlay_settings(rc);
        show_failure_hud(rc, UiKey::HudAutostartFailed);
    }
    if let Some(loc) = title_locale_opt {
        let title_w = to_wide_z(tr(loc, UiKey::WindowOverlayTitle));
        // SAFETY: Updating overlay window title after releasing borrows.
        unsafe {
            let _ = SetWindowTextW(hwnd, PCWSTR(title_w.as_ptr()));
        }
    }
    if let Some(tb) = tb_opt {
        tb.set_auto_hide_while_drawing(new_cfg.toolbar.auto_hide_while_drawing);
        if let Ok(st) = rc.try_borrow() {
            tb.refresh_appearance(
                st.theme,
                st.language,
                st.motion_pref,
                st.high_contrast,
                st.action_debounce_ms,
            );
        }
        tb.reload_config_and_hotkeys(&new_cfg.toolbar, &new_hk, update.reset_toolbar);
    }
    if is_overlay_alive(hwnd) {
        sync_overlay_and_toolbar(hwnd, rc);
    }
}

fn rearm_hotkeys_after_settings_close(
    hwnd: HWND,
    rc: &Rc<RefCell<OverlayState>>,
    closed_hwnd: Option<HWND>,
) {
    let (ov, ct, escape_ok) = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        if let (Some(closed), Some(live)) = (closed_hwnd, st.settings_window.as_ref()) {
            // SAFETY: Checking if a newer Settings window replaced the closed one before re-arming.
            let live_valid = unsafe { IsWindow(Some(live.hwnd)).as_bool() };
            if live_valid && live.hwnd != closed {
                return;
            }
        }
        st.settings_open = false;
        st.settings_window = None;
        unregister_all_hotkeys_state(&mut st, hwnd);
        let (ov, ct) = {
            let eng = st.engine.lock();
            (eng.overlay_visible, eng.click_through)
        };
        if let Some(profile) = st.hotkey_profile.clone() {
            let mut rearm_report = HotkeyRegistrationReport::default();
            register_hotkeys_for_scope(
                hwnd,
                &profile,
                HotkeyScope::AlwaysGlobal,
                ALWAYS_HOTKEY_ID_BASE,
                &mut st.hotkey_actions,
                &register_hotkey_win32,
                &mut rearm_report,
            );
            let critical = rearm_report.has_critical();
            st.hotkey_conflicts.extend(rearm_report.conflicts);
            if critical {
                let mut eng = st.engine.lock();
                eng.push_action_hud_always(tr(st.locale, UiKey::HudHotkeyConflict), qpc_now_us());
            }
        }
        let canvas_active = ov && !ct;
        let escape_ok = canvas_active && !st.text_focus_active;
        sync_scoped_hotkeys(hwnd, &mut st, ov, canvas_active);
        (ov, ct, escape_ok)
    };
    let _ = (ov, ct, escape_ok);
    if is_overlay_alive(hwnd) {
        sync_overlay_and_toolbar(hwnd, rc);
    }
}

fn dispatch_action(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>, action: Action) {
    if let Ok(mut st) = rc.try_borrow_mut() {
        let now_ms = qpc_now_us() / 1_000;
        let dkey = action_to_debounce_key(action);
        if !st.debouncer.try_trigger(dkey, now_ms) {
            return;
        }
    } else {
        return;
    }

    let effect = match action {
        Action::ToggleOverlay => {
            let need_auto_save = rc.try_borrow().is_ok_and(|st| {
                let eng = st.engine.lock();
                eng.overlay_visible && eng.auto_save_sessions && eng.has_any_annotations()
            });
            if need_auto_save {
                maybe_auto_save_session_png(hwnd, rc);
            }
            let reveal_active_rect = if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.overlay_visible = !eng.overlay_visible;
                let now_visible = eng.overlay_visible;
                let has_annotations = eng.has_any_annotations();
                drop(eng);
                if now_visible
                    && !has_annotations
                    && st.monitor_target == MonitorTargetMode::ActiveMonitor
                {
                    let mons = enumerate_monitors();
                    let list = if mons.is_empty() { &st.monitors } else { &mons };
                    let (idx, target) =
                        resolve_target_monitor(list, MonitorTargetMode::ActiveMonitor);
                    if target != st.monitor {
                        Some((mons, idx, target))
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            if let Some((mons, idx, target)) = reveal_active_rect {
                if !mons.is_empty()
                    && let Ok(mut st) = rc.try_borrow_mut()
                {
                    st.monitors = mons;
                }
                apply_resolved_monitor(hwnd, rc, idx, target);
                return;
            }
            HostEffect::SyncOverlay
        }
        Action::ToggleFreezeZoom => {
            let currently_frozen = {
                let Ok(st) = rc.try_borrow() else {
                    return;
                };
                let eng = st.engine.lock();
                eng.doc.mode == BoardMode::FrozenScreen || eng.zoom_scale > 1.05
            };
            if currently_frozen {
                if let Ok(st) = rc.try_borrow() {
                    let mut eng = st.engine.lock();
                    let keep_backdrop = eng.loupe_enabled()
                        || eng.doc.shapes.iter().any(|s| s.kind == ShapeKind::Redact);
                    if !keep_backdrop {
                        eng.set_frozen_frame(None);
                    }
                    eng.set_zoom(1.0, (0.5, 0.5));
                    if eng.doc.mode == BoardMode::FrozenScreen {
                        eng.set_board_mode(BoardMode::Transparent);
                    }
                }
                HostEffect::SyncOverlay
            } else {
                let active_switch = if let Ok(st) = rc.try_borrow()
                    && st.monitor_target == MonitorTargetMode::ActiveMonitor
                {
                    let mons = enumerate_monitors();
                    let list = if mons.is_empty() { &st.monitors } else { &mons };
                    let (idx, target) =
                        resolve_target_monitor(list, MonitorTargetMode::ActiveMonitor);
                    if target != st.monitor {
                        Some((mons, idx, target))
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some((mons, idx, target)) = active_switch {
                    if !mons.is_empty()
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.monitors = mons;
                    }
                    apply_resolved_monitor(hwnd, rc, idx, target);
                }
                HostEffect::CaptureFreezeZoom
            }
        }
        Action::ToggleTimer => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.toggle_timer(qpc_now_us());
            }
            HostEffect::SyncOverlay
        }
        Action::ToggleLoupe => {
            let need_capture = if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.toggle_loupe();
                eng.loupe_enabled() && eng.frozen_frame.is_none()
            } else {
                return;
            };
            if need_capture {
                HostEffect::CaptureFreezeZoom
            } else {
                HostEffect::SyncOverlay
            }
        }
        other => {
            if matches!(other, Action::ClearBoard) {
                let need_auto_save = rc.try_borrow().is_ok_and(|st| {
                    let eng = st.engine.lock();
                    eng.auto_save_sessions && eng.has_any_annotations()
                });
                if need_auto_save {
                    maybe_auto_save_session_png(hwnd, rc);
                }
            }
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                apply_action(&mut eng, &st.palette, other)
            } else {
                return;
            }
        }
    };

    if let Ok(st) = rc.try_borrow() {
        let now_us = qpc_now_us();
        let mut eng = st.engine.lock();
        if let Some(label) = hud_label_for_action(action, &eng, st.locale) {
            eng.push_action_hud(label, now_us);
        }
    }
    if matches!(
        action,
        Action::ToggleCursorHighlight
            | Action::ToggleKeyCastHud
            | Action::ToggleCameraBubble
            | Action::ToggleRainbowInk
            | Action::ToggleFadingInk
    ) && is_overlay_alive(hwnd)
    {
        schedule_persist_overlay_settings(hwnd, rc);
    }

    let is_loupe_capture = matches!(action, Action::ToggleLoupe);

    match effect {
        HostEffect::CaptureFreezeZoom => {
            capture_freeze_frame_for_overlay(hwnd, rc, is_loupe_capture);
        }
        HostEffect::ScreenshotClipboard => {
            #[cfg(test)]
            let test_dir_set = rc
                .try_borrow()
                .ok()
                .is_some_and(|st| st.export_dir_override.is_some());
            #[cfg(not(test))]
            let test_dir_set = false;
            let mon = match rc.try_borrow() {
                Ok(st) => st.monitor,
                Err(_) => return,
            };
            if let Some(mut bgra_snap) = capture_desktop_with_stealth_toolbar(hwnd, rc, mon, false)
            {
                for px in bgra_snap.bgra.as_chunks_mut::<4>().0 {
                    px.swap(0, 2);
                }
                if test_dir_set {
                    #[cfg(test)]
                    if let Ok(hglobal) = super::capture::build_cf_dib_hglobal(
                        bgra_snap.width,
                        bgra_snap.height,
                        &bgra_snap.bgra,
                    ) {
                        // SAFETY: Freeing test DIB buffer without touching the shared OS clipboard.
                        unsafe {
                            let _ = windows::Win32::Foundation::GlobalFree(Some(hglobal));
                        }
                    }
                } else {
                    let result = super::capture::copy_rgba_to_clipboard_with_owner(
                        bgra_snap.width,
                        bgra_snap.height,
                        &bgra_snap.bgra,
                        hwnd,
                    );
                    report_clipboard_result(rc, &result);
                }
            }
        }
        HostEffect::SaveSnapshotPng => {
            let (mon, dir_override, inflight) = match rc.try_borrow() {
                Ok(st) => {
                    #[cfg(test)]
                    let dir_override = st.export_dir_override.clone();
                    #[cfg(not(test))]
                    let dir_override: Option<PathBuf> = None;
                    (st.monitor, dir_override, Arc::clone(&st.inflight_export))
                }
                Err(_) => return,
            };
            if let Some(mut bgra_snap) = capture_desktop_with_stealth_toolbar(hwnd, rc, mon, false)
            {
                dispatch_export_task(&inflight, move || {
                    for px in bgra_snap.bgra.as_chunks_mut::<4>().0 {
                        px.swap(0, 2);
                    }
                    let snap = ScreenSnapshot {
                        width: bgra_snap.width,
                        height: bgra_snap.height,
                        rgba: bgra_snap.bgra,
                    };
                    match resolve_export_snapshot_png_path(dir_override.as_deref()) {
                        Some(out_path) => {
                            if let Err(e) = save_snapshot_png(&snap, &out_path) {
                                report_export_failure(&format!("snapshot png: {e}"));
                            }
                        }
                        None => report_export_failure("snapshot png: no free file name"),
                    }
                });
            }
        }
        HostEffect::ExportPdf => {
            let (pdf_data, dir_override, inflight) = {
                let Ok(st) = rc.try_borrow() else {
                    return;
                };
                #[cfg(test)]
                let dir_override = st.export_dir_override.clone();
                #[cfg(not(test))]
                let dir_override: Option<PathBuf> = None;
                let eng = st.engine.lock();
                (
                    (
                        eng.export_deck_pages(),
                        eng.doc.monitor.width as f32,
                        eng.doc.monitor.height as f32,
                    ),
                    dir_override,
                    Arc::clone(&st.inflight_export),
                )
            };
            dispatch_export_task(&inflight, move || {
                let pdf = export_deck_to_pdf(&pdf_data.0, pdf_data.1, pdf_data.2);
                let Some(out_path) = resolve_export_pdf_path(dir_override.as_deref()) else {
                    report_export_failure("pdf: no free file name");
                    return;
                };
                if let Err(e) = crate::export_io::write_file_atomic(&out_path, &pdf, "pdf") {
                    report_export_failure(&format!("pdf: {e}"));
                }
            });
        }
        HostEffect::OpenSettings => {
            open_settings_window(hwnd, rc);
            return;
        }
        HostEffect::Quit => {
            // SAFETY: Closing CapInk window cleanly.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return;
        }
        HostEffect::None | HostEffect::SyncOverlay | HostEffect::SwitchMonitor(_) => {}
    }

    if matches!(
        action,
        Action::IncreaseWidth
            | Action::DecreaseWidth
            | Action::ToggleShapeFilled
            | Action::CycleStrokeStyle
            | Action::CycleTextFont
            | Action::ToggleTextBackdrop
    ) {
        schedule_persist_overlay_settings(hwnd, rc);
    }

    if is_overlay_alive(hwnd) {
        sync_overlay_and_toolbar(hwnd, rc);
    }
}

#[inline]
fn modifier_keys_held() -> (bool, bool) {
    // SAFETY: Querying instantaneous Shift and Ctrl key states for shape constraint & zoom shortcuts.
    unsafe {
        let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
        let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
        (shift, ctrl)
    }
}

#[inline]
fn modifier_keys_with_alt() -> (bool, bool, bool) {
    // SAFETY: Querying instantaneous Shift, Ctrl, and Alt key states for pointer gestures & KeyCast.
    unsafe {
        let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
        let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
        let alt = GetKeyState(VK_MENU.0 as i32) < 0;
        (shift, ctrl, alt)
    }
}

#[inline]
fn is_modifier_vk_u16(vk: u16) -> bool {
    matches!(
        vk,
        x if x == VK_SHIFT.0
            || x == VK_CONTROL.0
            || x == VK_MENU.0
            || x == VK_LWIN.0
            || x == VK_RWIN.0
    )
}

fn format_wm_keydown_keycast(vk: u16, lparam: LPARAM) -> Option<String> {
    if is_modifier_vk_u16(vk) {
        return None;
    }
    let (shift, ctrl, alt) = modifier_keys_with_alt();
    let named = if vk == VK_RETURN.0 {
        Some("Enter".to_owned())
    } else if vk == VK_ESCAPE.0 {
        Some("Esc".to_owned())
    } else if vk == VK_BACK.0 {
        Some("Backspace".to_owned())
    } else if vk == VK_DELETE.0 {
        Some("Del".to_owned())
    } else if vk == VK_TAB.0 {
        Some("Tab".to_owned())
    } else if vk == VK_SPACE.0 {
        Some("Space".to_owned())
    } else if vk == VK_LEFT.0 {
        Some("Left".to_owned())
    } else if vk == VK_RIGHT.0 {
        Some("Right".to_owned())
    } else if vk == VK_UP.0 {
        Some("Up".to_owned())
    } else if vk == VK_DOWN.0 {
        Some("Down".to_owned())
    } else if vk == VK_HOME.0 {
        Some("Home".to_owned())
    } else if vk == VK_END.0 {
        Some("End".to_owned())
    } else if (VK_F1.0..=VK_F12.0).contains(&vk) {
        Some(format!("F{}", vk - VK_F1.0 + 1))
    } else if (u16::from(b'A')..=u16::from(b'Z')).contains(&vk) {
        if ctrl || alt {
            Some(char::from(vk as u8).to_string())
        } else {
            None
        }
    } else {
        // SAFETY: Querying Win32 key name for active keyboard layout inside WM_KEYDOWN handler.
        unsafe {
            let hkl = GetKeyboardLayout(0);
            let scancode = MapVirtualKeyExW(u32::from(vk), MAPVK_VK_TO_VSC, Some(hkl));
            let ext = if ((lparam.0 >> 24) & 1) != 0 {
                1u32 << 24
            } else {
                0
            };
            let mut buf = [0u16; 32];
            let len = GetKeyNameTextW(((scancode & 0xFF) << 16 | ext) as i32, &mut buf);
            if len > 0 {
                let s = String::from_utf16_lossy(&buf[..len as usize])
                    .trim()
                    .to_owned();
                if s.is_empty() || !(ctrl || alt) && s.chars().count() == 1 {
                    None
                } else {
                    Some(s)
                }
            } else {
                None
            }
        }
    }?;

    let mut out = String::new();
    if ctrl {
        out.push_str("Ctrl+");
    }
    if alt {
        out.push_str("Alt+");
    }
    if shift {
        out.push_str("Shift+");
    }
    out.push_str(&named);
    Some(out)
}

/// Launches the native Win32 GPU overlay + independent stealth Mini-Toolbar using default `AppConfig`.
pub fn run_overlay_event_loop(engine: Arc<Mutex<CapInkEngine>>) -> Result<(), PlatformError> {
    let cfg = AppConfig::default();
    run_overlay_event_loop_with_config_path(engine, &cfg, None)
}

/// Launches the native Win32 GPU overlay, owned stealth Mini-Toolbar, System Tray icon,
/// Global Hotkeys, and optional Wintab32 context configured from `AppConfig`.
pub fn run_overlay_event_loop_with_config(
    engine: Arc<Mutex<CapInkEngine>>,
    config: &AppConfig,
) -> Result<(), PlatformError> {
    run_overlay_event_loop_with_config_path(engine, config, None)
}

/// Launches the native Win32 GPU overlay with an optional persistent `AppConfig` path for saving toolbar changes.
pub fn run_overlay_event_loop_with_config_path(
    engine: Arc<Mutex<CapInkEngine>>,
    config: &AppConfig,
    config_path: Option<PathBuf>,
) -> Result<(), PlatformError> {
    let _ = enable_per_monitor_dpi_v2();
    // Queued config writes (#190) report failures through the same UI path
    // the old synchronous saves used.
    AppConfig::set_config_save_error_hook(report_config_save_failure);
    warm_video_devices_async();
    let mut clean_cfg = config.clone();
    clean_cfg.sanitize();
    let wall_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let account_badge = crate::account_badge::refresh_account_badge(
        &mut clean_cfg.account,
        capink_license::EMBEDDED_LICENSE_PUBKEY_HEX,
        wall_unix,
        config_path.as_deref(),
    );

    let mons = enumerate_monitors();
    if mons.is_empty() {
        return Err(PlatformError::Os("no display monitors available".into()));
    }
    let (active_idx, primary) = resolve_target_monitor(&mons, clean_cfg.display.monitor_target);
    let lang_setting = LanguageSetting::from_str_lossy(&clean_cfg.system.language);
    let resolved_locale = resolve_locale_from_setting(lang_setting);
    let hw_spec = probe_hardware_spec();
    let hw_rec = recommend_profile(&hw_spec, clean_cfg.performance.profile);
    let init_eff_fps = resolve_effective_target_fps(
        primary.refresh_rate_hz,
        clean_cfg.performance.target_fps,
        hw_rec.effective,
    );
    let init_budget_us = frame_budget_us_for_fps(init_eff_fps);
    {
        let mut eng = engine.lock();
        eng.set_monitor(primary);
        eng.apply_app_config_with_hardware(&clean_cfg, &hw_rec);
        eng.set_target_frame_budget_us(init_budget_us);
        eng.set_on_battery(query_on_battery());
    }

    let (init_click_through, init_visible, init_excluded) = {
        let eng = engine.lock();
        (
            eng.click_through,
            eng.overlay_visible,
            eng.toolbar_excluded_from_capture,
        )
    };
    let init_effective_ct = init_click_through || !init_visible;
    let init_canvas_hotkeys = init_visible && !init_click_through;

    // SAFETY: Creating native Win32 window class and DirectComposition-backed overlay window.
    unsafe {
        let hinstance = GetModuleHandleW(None).map_err(|e| PlatformError::Os(e.to_string()))?;
        let class_name = w!("CapInkOverlayWindow");

        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinstance.into(),
            hIcon: LoadIconW(
                Some(hinstance.into()),
                PCWSTR(std::ptr::without_provenance(1)),
            )
            .unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let resolved_hotkeys = clean_cfg
            .hotkeys
            .resolve_profile()
            .unwrap_or_else(|_| HotkeyProfile::default_for(clean_cfg.hotkeys.layout));
        let resolved_reduced_motion =
            resolve_reduced_motion(clean_cfg.accessibility.reduced_motion);
        engine.lock().reduced_motion = resolved_reduced_motion;

        let hotkey_profile = if clean_cfg.hotkeys.global_enabled {
            Some(resolved_hotkeys.clone())
        } else {
            None
        };

        let mut init_state = Some(Rc::new(RefCell::new(OverlayState {
            engine: Arc::clone(&engine),
            monitors: mons,
            active_monitor_idx: active_idx,
            monitor: primary,
            surface: None,
            surface_dims: (primary.physical_width(), primary.physical_height()),
            renderer_backend: clean_cfg.performance.renderer,
            mouse_down: false,
            panning: false,
            last_mouse_norm: (0.5, 0.5),
            last_pan_norm: (0.5, 0.5),
            tracking_mouse_leave: false,
            active_pen_contact: None,
            decoded_scratch: Vec::with_capacity(16),
            hist_scratch: Vec::with_capacity(16),
            pending_high_surrogate: None,
            toolbar: None,
            toolbar_visible: clean_cfg.toolbar.visible,
            auto_hide_while_drawing: clean_cfg.toolbar.auto_hide_while_drawing,
            toolbar_hidden_for_draw: false,
            cursor_ring_enabled: clean_cfg.canvas.cursor_ring,
            click_ripples_enabled: clean_cfg.canvas.click_ripples,
            presenter_hud_enabled: clean_cfg.canvas.presenter_hud,
            autostart: clean_cfg.system.autostart,
            inflight_export: Arc::new(AtomicBool::new(false)),
            tray: None,
            wintab: None,
            tablet_backend: clean_cfg.input.tablet_backend,
            last_wintab_packet_us: 0,
            palette: clean_cfg.palette.colors.clone(),
            hotkey_profile,
            hotkey_actions: BTreeMap::new(),
            visible_hotkeys_registered: false,
            canvas_hotkeys_registered: false,
            escape_hotkey_registered: false,
            hotkey_conflicts: Vec::new(),
            timer_active: false,
            timer_interval_ms: 0,
            last_present_qpc_us: 0,
            pacing_flush_pending: false,
            coalesced_moves: 0,
            last_cursor_ring_norm: None,
            text_focus_active: false,
            last_effective_click_through: init_effective_ct,
            last_overlay_visible: init_visible,
            last_toolbar_excluded: init_excluded,
            app_icon: create_embedded_app_icon(),
            config_path: config_path.clone(),
            #[cfg(test)]
            export_dir_override: None,
            telemetry: TelemetryRing::new(240, init_budget_us),
            monitor_target: clean_cfg.display.monitor_target,
            theme: clean_cfg.toolbar.theme,
            language: lang_setting,
            locale: resolved_locale,
            motion_pref: clean_cfg.accessibility.reduced_motion,
            high_contrast: clean_cfg.accessibility.high_contrast,
            perf_profile: clean_cfg.performance.profile,
            recommended_profile: hw_rec.recommended,
            target_fps: clean_cfg.performance.target_fps,
            prefer_high_perf_gpu: hw_rec.prefer_high_perf_gpu,
            debouncer: ActionDebouncer::new(clean_cfg.accessibility.debounce_ms),
            action_debounce_ms: clean_cfg.accessibility.debounce_ms,
            account_badge,
            config_persist_pending: false,
            settings_window: None,
            settings_pending_apply: Arc::new(Mutex::new(None)),
            settings_open: false,
            suppress_dpi_reentry: false,
            camera_window: None,
            cursor_halo_timer_active: false,
        })));

        let mut ex_style =
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        if init_effective_ct {
            ex_style |= WS_EX_LAYERED | WS_EX_TRANSPARENT;
        }
        let overlay_title = to_wide_z(tr(resolved_locale, UiKey::WindowOverlayTitle));

        let hwnd = CreateWindowExW(
            ex_style,
            class_name,
            PCWSTR(overlay_title.as_ptr()),
            WS_POPUP,
            primary.phys_x,
            primary.phys_y,
            primary.physical_width() as i32,
            primary.physical_height() as i32,
            None,
            None,
            Some(hinstance.into()),
            Some((&mut init_state as *mut Option<Rc<RefCell<OverlayState>>>).cast()),
        )
        .map_err(|e| PlatformError::Os(e.to_string()))?;

        if !init_visible {
            apply_cloaked(hwnd, true);
        }

        let toolbar_opt = ToolbarWindow::create_with_app_config(
            hinstance.into(),
            Arc::clone(&engine),
            hwnd,
            primary,
            &clean_cfg,
            config_path,
            Some(&resolved_hotkeys),
        )
        .ok();
        if (!init_visible || !clean_cfg.toolbar.visible)
            && let Some(tb) = toolbar_opt.as_ref()
        {
            let _ = ShowWindow(tb.hwnd, SW_HIDE);
        }

        let tray_opt = TrayIcon::create_localized(hwnd, resolved_locale).ok();

        let wintab_opt = if matches!(
            clean_cfg.input.tablet_backend,
            TabletBackend::Auto | TabletBackend::Wintab
        ) {
            let wt = WintabContext::open_for_monitor(hwnd, primary);
            if let Some(ref w) = wt {
                w.set_overlap(init_visible && !init_effective_ct);
            }
            wt
        } else {
            None
        };

        if let Some(rc) = clone_overlay_rc(hwnd)
            && let Ok(mut st) = rc.try_borrow_mut()
        {
            st.toolbar = toolbar_opt;
            st.tray = tray_opt;
            st.wintab = wintab_opt;

            let mut startup_conflict = false;
            if let Some(profile) = st.hotkey_profile.clone() {
                let mut startup_report = HotkeyRegistrationReport::default();
                register_hotkeys_for_scope(
                    hwnd,
                    &profile,
                    HotkeyScope::AlwaysGlobal,
                    ALWAYS_HOTKEY_ID_BASE,
                    &mut st.hotkey_actions,
                    &register_hotkey_win32,
                    &mut startup_report,
                );
                if init_visible {
                    register_hotkeys_for_scope(
                        hwnd,
                        &profile,
                        HotkeyScope::WhenOverlayVisible,
                        VISIBLE_HOTKEY_ID_BASE,
                        &mut st.hotkey_actions,
                        &register_hotkey_win32,
                        &mut startup_report,
                    );
                    st.visible_hotkeys_registered = true;
                }
                if init_canvas_hotkeys {
                    register_hotkeys_for_scope(
                        hwnd,
                        &profile,
                        HotkeyScope::WhenCanvasInteractive,
                        CANVAS_HOTKEY_ID_BASE,
                        &mut st.hotkey_actions,
                        &register_hotkey_win32,
                        &mut startup_report,
                    );
                    st.canvas_hotkeys_registered = true;
                }
                st.hotkey_conflicts
                    .extend(startup_report.conflicts.iter().cloned());
                startup_conflict = startup_report.has_critical();
            }
            if init_canvas_hotkeys {
                sync_escape_hotkey(hwnd, &mut st, true);
            }
            if startup_conflict {
                // A lost always-global binding means another app owns the shortcut. The
                // notice goes last (after the Escape sync) and the "ready" HUD is skipped,
                // so nothing overwrites it before the user can read it (#203).
                let mut eng = st.engine.lock();
                eng.push_action_hud_always(
                    tr(resolved_locale, UiKey::HudHotkeyConflict),
                    qpc_now_us(),
                );
            } else if init_visible && clean_cfg.canvas.presenter_hud {
                let mut eng = st.engine.lock();
                eng.push_action_hud(tr(resolved_locale, UiKey::HudReadyStartup), qpc_now_us());
            }
        }

        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = PostMessageW(Some(hwnd), WM_APP_SYNC_AND_RENDER, WPARAM(0), LPARAM(0));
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
        #[cfg(test)]
        OVERLAY_LOOP_STARTED.store(true, Ordering::Release);
        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 > 0 {
                let settings_hwnd = current_settings_hwnd();
                if !settings_hwnd.is_invalid()
                    && IsWindow(Some(settings_hwnd)).as_bool()
                    && IsDialogMessageW(settings_hwnd, &msg).as_bool()
                {
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            } else if ret.0 == 0 {
                break;
            } else {
                let _ = DestroyWindow(hwnd);
                return Err(PlatformError::Os("GetMessageW failed".into()));
            }
        }
    }

    Ok(())
}

pub(crate) fn decode_utf16_wm_char(
    code_unit: u16,
    pending_high_surrogate: &mut Option<u16>,
) -> Option<char> {
    if (0xD800..=0xDBFF).contains(&code_unit) {
        *pending_high_surrogate = Some(code_unit);
        None
    } else if (0xDC00..=0xDFFF).contains(&code_unit) {
        if let Some(hi) = pending_high_surrogate.take() {
            let cp = 0x10000 + (((u32::from(hi) - 0xD800) << 10) | (u32::from(code_unit) - 0xDC00));
            char::from_u32(cp)
        } else {
            None
        }
    } else {
        *pending_high_surrogate = None;
        char::from_u32(u32::from(code_unit))
    }
}

fn handle_pen_leave(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>) {
    let ts = qpc_now_us();
    let (shift_held, ctrl_held, alt_held) = modifier_keys_with_alt();
    let has_animations = {
        let Ok(mut st) = rc.try_borrow_mut() else {
            return;
        };
        if let Some(wt) = st.wintab.as_mut() {
            wt.reset_tip_state();
        }
        let pending_pen = st.active_pen_contact.take();
        let OverlayState {
            engine,
            surface,
            telemetry,
            ..
        } = &mut *st;
        let mut eng = engine.lock();
        if let Some((src, btn, mut sample)) = pending_pen {
            sample.timestamp_us = ts;
            eng.handle_pointer_with_all_mods(
                src,
                btn,
                PointerPhase::Up,
                sample,
                shift_held,
                ctrl_held,
                alt_held,
            );
        }
        eng.set_pen_proximity(false, ts);
        if let Some(surf) = surface.as_mut() {
            render_surface_and_record(surf, &mut eng, telemetry);
        }
        eng.has_active_animations()
    };
    if is_overlay_alive(hwnd) {
        sync_animation_timer(hwnd, rc, has_animations);
        if is_overlay_alive(hwnd) {
            sync_cursor_halo_timer(hwnd, rc);
        }
        if is_overlay_alive(hwnd) {
            sync_camera_window(hwnd, rc);
        }
    }
}

fn maybe_auto_save_session_png(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>) {
    let (mon, dir_override, inflight) = match rc.try_borrow() {
        Ok(st) => {
            #[cfg(test)]
            let dir_override = st.export_dir_override.clone();
            #[cfg(not(test))]
            let dir_override: Option<PathBuf> = None;
            (st.monitor, dir_override, Arc::clone(&st.inflight_export))
        }
        Err(_) => return,
    };
    if let Some(mut bgra_snap) = capture_desktop_with_stealth_toolbar(hwnd, rc, mon, false) {
        dispatch_export_task(&inflight, move || {
            for px in bgra_snap.bgra.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            let snap = ScreenSnapshot {
                width: bgra_snap.width,
                height: bgra_snap.height,
                rgba: bgra_snap.bgra,
            };
            match resolve_export_snapshot_png_path(dir_override.as_deref()) {
                Some(out_path) => {
                    if let Err(e) = save_snapshot_png(&snap, &out_path) {
                        report_export_failure(&format!("snapshot png: {e}"));
                    }
                }
                None => report_export_failure("snapshot png: no free file name"),
            }
        });
    }
}

fn capture_frozen_background_only(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>) {
    let monitor = match rc.try_borrow() {
        Ok(st) => st.monitor,
        Err(_) => return,
    };
    if let Some(bgra_snap) = capture_desktop_with_stealth_toolbar(hwnd, rc, monitor, true)
        && let Ok(mut st) = rc.try_borrow_mut()
    {
        let mut rgba = bgra_snap.bgra.clone();
        for px in rgba.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        let OverlayState {
            engine, surface, ..
        } = &mut *st;
        let mut eng = engine.lock();
        eng.set_frozen_frame(Some(FrozenFrame {
            width: bgra_snap.width,
            height: bgra_snap.height,
            rgba,
        }));
        let frozen_gen = eng.frozen_frame_generation();
        if let Some(surf) = surface.as_mut() {
            let _ = surf.sync_frozen_premul_bgra(
                bgra_snap.width,
                bgra_snap.height,
                &bgra_snap.bgra,
                frozen_gen,
            );
        }
    }
}

fn capture_freeze_frame_for_overlay(
    hwnd: HWND,
    rc: &Rc<RefCell<OverlayState>>,
    is_loupe_capture: bool,
) {
    let monitor = match rc.try_borrow() {
        Ok(st) => st.monitor,
        Err(_) => return,
    };
    if let Some(bgra_snap) =
        capture_desktop_with_stealth_toolbar(hwnd, rc, monitor, !is_loupe_capture)
        && let Ok(mut st) = rc.try_borrow_mut()
    {
        let mut rgba = bgra_snap.bgra.clone();
        for px in rgba.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
        }
        let OverlayState {
            engine,
            surface,
            telemetry,
            ..
        } = &mut *st;
        let mut eng = engine.lock();
        eng.set_frozen_frame(Some(FrozenFrame {
            width: bgra_snap.width,
            height: bgra_snap.height,
            rgba,
        }));
        let frozen_gen = eng.frozen_frame_generation();
        if let Some(surf) = surface.as_mut() {
            let _ = surf.sync_frozen_premul_bgra(
                bgra_snap.width,
                bgra_snap.height,
                &bgra_snap.bgra,
                frozen_gen,
            );
        }
        if !is_loupe_capture {
            eng.set_board_mode(BoardMode::FrozenScreen);
            eng.set_zoom(2.0, (0.5, 0.5));
        }
        eng.overlay_visible = true;
        eng.click_through = false;
        if let Some(surf) = surface.as_mut() {
            render_surface_and_record(surf, &mut eng, telemetry);
        }
    }
}

fn dispatch_tray_action(hwnd: HWND, rc: &Rc<RefCell<OverlayState>>, action: TrayAction) {
    match action {
        TrayAction::ToggleOverlay => {
            dispatch_action(hwnd, rc, Action::ToggleOverlay);
        }
        TrayAction::ToggleClickThrough => {
            dispatch_action(hwnd, rc, Action::ToggleClickThrough);
        }
        TrayAction::ToggleToolbarCaptureVisibility => {
            dispatch_action(hwnd, rc, Action::ToggleToolbarCaptureVisibility);
        }
        TrayAction::ToggleFreezeZoom => {
            dispatch_action(hwnd, rc, Action::ToggleFreezeZoom);
        }
        TrayAction::SetBoardMode(mode) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.set_board_mode(mode);
                eng.overlay_visible = true;
            }
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ScreenshotClipboard => {
            dispatch_action(hwnd, rc, Action::ScreenshotClipboard);
        }
        TrayAction::SaveSnapshotPng => {
            dispatch_action(hwnd, rc, Action::SaveSnapshotPng);
        }
        TrayAction::ExportPdf => {
            dispatch_action(hwnd, rc, Action::ExportPdf);
        }
        TrayAction::ExportDiagnostics => {
            export_diagnostics_from_tray(rc);
        }
        TrayAction::ClearBoard => {
            dispatch_action(hwnd, rc, Action::ClearBoard);
        }
        TrayAction::SetMonitorTarget(mode) => {
            let mons = enumerate_monitors();
            let resolved = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return;
                };
                if !mons.is_empty() {
                    st.monitors = mons;
                }
                st.monitor_target = mode;
                resolve_target_monitor(&st.monitors, mode)
            };
            persist_overlay_settings(rc);
            apply_resolved_monitor(hwnd, rc, resolved.0, resolved.1);
        }
        TrayAction::SwitchMonitor(idx) => {
            switch_to_monitor(hwnd, rc, idx);
        }
        TrayAction::SetTheme(theme) => {
            let refresh_args = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return;
                };
                st.theme = theme;
                match theme {
                    ToolbarTheme::HighContrast => st.high_contrast = true,
                    ToolbarTheme::Dark | ToolbarTheme::Light => st.high_contrast = false,
                    ToolbarTheme::System => {
                        st.high_contrast = crate::windows::detect_system_theme()
                            == capink_core::toolbar::ResolvedTheme::HighContrast;
                    }
                }
                st.toolbar.as_ref().map(|tb| {
                    (
                        tb.clone(),
                        st.theme,
                        st.language,
                        st.motion_pref,
                        st.high_contrast,
                        st.action_debounce_ms,
                    )
                })
            };
            persist_overlay_settings(rc);
            if let Some((tb, t, l, m, hc, db)) = refresh_args {
                tb.refresh_appearance(t, l, m, hc, db);
            }
            if is_overlay_alive(hwnd) {
                sync_camera_window(hwnd, rc);
            }
        }
        TrayAction::SetLanguage(lang) => {
            let new_locale = resolve_locale_from_setting(lang);
            let refresh_args = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return;
                };
                st.language = lang;
                st.locale = new_locale;
                let OverlayState {
                    engine,
                    surface,
                    telemetry,
                    ..
                } = &mut *st;
                if let Some(surf) = surface.as_mut() {
                    surf.set_locale(new_locale.bcp47_tag());
                    let mut eng = engine.lock();
                    eng.mark_all_dirty();
                    render_surface_and_record(surf, &mut eng, telemetry);
                }
                if let Some(tray) = st.tray.as_mut() {
                    tray.update_tooltip(new_locale);
                }
                st.toolbar.as_ref().map(|tb| {
                    (
                        tb.clone(),
                        st.theme,
                        st.language,
                        st.motion_pref,
                        st.high_contrast,
                        st.action_debounce_ms,
                    )
                })
            };
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                let title_w = to_wide_z(tr(new_locale, UiKey::WindowOverlayTitle));
                // SAFETY: Updating overlay window title after releasing all RefCell borrows.
                unsafe {
                    let _ = SetWindowTextW(hwnd, PCWSTR(title_w.as_ptr()));
                }
            }
            if let Some((tb, t, l, m, hc, db)) = refresh_args {
                tb.refresh_appearance(t, l, m, hc, db);
            }
            if is_overlay_alive(hwnd) {
                sync_camera_window(hwnd, rc);
            }
        }
        TrayAction::SetProfile(profile) => {
            let hw = probe_hardware_spec();
            let rec = recommend_profile(&hw, profile);
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.perf_profile = profile;
                st.recommended_profile = rec.recommended;
                st.prefer_high_perf_gpu = rec.prefer_high_perf_gpu;
                let eff_fps = resolve_effective_target_fps(
                    st.monitor.refresh_rate_hz,
                    st.target_fps,
                    rec.effective,
                );
                let budget_us = frame_budget_us_for_fps(eff_fps);
                st.telemetry.set_drop_budget_us(budget_us);
                let mut eng = st.engine.lock();
                eng.apply_hardware_recommendation(&rec);
                eng.set_target_frame_budget_us(budget_us);
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetTargetFps(fps) => {
            let clean_fps = sanitize_target_fps(fps);
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.target_fps = clean_fps;
                let eff_profile = match st.perf_profile {
                    PerformanceProfile::Auto => st.recommended_profile,
                    explicit => explicit,
                };
                let eff_fps = resolve_effective_target_fps(
                    st.monitor.refresh_rate_hz,
                    st.target_fps,
                    eff_profile,
                );
                let budget_us = frame_budget_us_for_fps(eff_fps);
                st.telemetry.set_drop_budget_us(budget_us);
                st.engine.lock().set_target_frame_budget_us(budget_us);
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetStrokeWidthPreset(idx) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                let _ = eng.set_pen_width_preset(idx);
                eng.push_action_hud(tr(st.locale, UiKey::HudWidthCycled), qpc_now_us());
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleAutoHide => {
            let tb_and_state = if let Ok(mut st) = rc.try_borrow_mut() {
                st.auto_hide_while_drawing = !st.auto_hide_while_drawing;
                (st.toolbar.clone(), st.auto_hide_while_drawing)
            } else {
                (None, false)
            };
            if let Some(tb) = tb_and_state.0 {
                tb.set_auto_hide_while_drawing(tb_and_state.1);
            }
            if !tb_and_state.1 && is_overlay_alive(hwnd) {
                set_toolbar_hidden_for_draw(hwnd, rc, false);
            }
            persist_overlay_settings(rc);
        }
        TrayAction::ToggleCursorRing => {
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.cursor_ring_enabled = !st.cursor_ring_enabled;
                let toggle_off = !st.cursor_ring_enabled;
                if toggle_off {
                    let OverlayState {
                        engine,
                        surface,
                        telemetry,
                        ..
                    } = &mut *st;
                    if let Some(surf) = surface.as_mut() {
                        let mut eng = engine.lock();
                        surf.set_cursor_ring(None, 0.0, eng.active_color);
                        eng.mark_all_dirty();
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                }
            }
            persist_overlay_settings(rc);
        }
        TrayAction::ToggleClickRipples => {
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.click_ripples_enabled = !st.click_ripples_enabled;
                st.engine.lock().click_ripples_enabled = st.click_ripples_enabled;
            }
            persist_overlay_settings(rc);
        }
        TrayAction::TogglePresenterHud => {
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.presenter_hud_enabled = !st.presenter_hud_enabled;
                st.engine.lock().presenter_hud_enabled = st.presenter_hud_enabled;
            }
            persist_overlay_settings(rc);
        }
        TrayAction::ToggleTimer => {
            dispatch_action(hwnd, rc, Action::ToggleTimer);
        }
        TrayAction::TimerPlusMinute => {
            dispatch_action(hwnd, rc, Action::AdjustTimerSecs(60));
        }
        TrayAction::TimerReset => {
            dispatch_action(hwnd, rc, Action::ResetTimer);
        }
        TrayAction::ToggleLoupe => {
            dispatch_action(hwnd, rc, Action::ToggleLoupe);
        }
        TrayAction::ToggleRainbowInk => {
            dispatch_action(hwnd, rc, Action::ToggleRainbowInk);
        }
        TrayAction::ToggleAutostart => {
            let next_autostart = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return;
                };
                st.autostart = !st.autostart;
                st.autostart
            };
            if let Err(e) = sync_windows_autostart(next_autostart) {
                eprintln!("capink: autostart update failed: {e}");
                if let Ok(mut st) = rc.try_borrow_mut() {
                    st.autostart = !next_autostart;
                }
                show_failure_hud(rc, UiKey::HudAutostartFailed);
            }
            persist_overlay_settings(rc);
        }
        TrayAction::ToggleReducedMotion => {
            let refresh_args = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return;
                };
                let currently_reduced = resolve_reduced_motion(st.motion_pref);
                st.motion_pref = if currently_reduced {
                    MotionPreference::Full
                } else {
                    MotionPreference::Reduced
                };
                st.engine.lock().reduced_motion = resolve_reduced_motion(st.motion_pref);
                st.toolbar.as_ref().map(|tb| {
                    (
                        tb.clone(),
                        st.theme,
                        st.language,
                        st.motion_pref,
                        st.high_contrast,
                        st.action_debounce_ms,
                    )
                })
            };
            persist_overlay_settings(rc);
            if let Some((tb, t, l, m, hc, db)) = refresh_args {
                tb.refresh_appearance(t, l, m, hc, db);
            }
            if is_overlay_alive(hwnd) {
                sync_camera_window(hwnd, rc);
            }
        }
        TrayAction::ToggleShapeFilled => {
            dispatch_action(hwnd, rc, Action::ToggleShapeFilled);
        }
        TrayAction::SetStrokeStyle(style) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.stroke_style = style;
                eng.mark_all_dirty();
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SelectTool(tool) => {
            dispatch_action(hwnd, rc, Action::SelectTool(tool));
        }
        TrayAction::SetTextFont(family) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.set_text_font_family(&family);
                let hud = PRESET_FONT_FAMILIES
                    .iter()
                    .copied()
                    .find(|&p| p.eq_ignore_ascii_case(eng.text_font_family()))
                    .unwrap_or_else(|| tr(st.locale, UiKey::HudTextFontUpdated));
                eng.push_action_hud(hud, qpc_now_us());
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleTextBold => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                let on = eng.toggle_text_bold();
                eng.push_action_hud(
                    tr(
                        st.locale,
                        if on {
                            UiKey::HudTextBoldOn
                        } else {
                            UiKey::HudTextBoldOff
                        },
                    ),
                    qpc_now_us(),
                );
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleTextItalic => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                let on = eng.toggle_text_italic();
                eng.push_action_hud(
                    tr(
                        st.locale,
                        if on {
                            UiKey::HudTextItalicOn
                        } else {
                            UiKey::HudTextItalicOff
                        },
                    ),
                    qpc_now_us(),
                );
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleTextBackdrop => {
            dispatch_action(hwnd, rc, Action::ToggleTextBackdrop);
        }
        TrayAction::ToggleCursorHighlight => {
            dispatch_action(hwnd, rc, Action::ToggleCursorHighlight);
        }
        TrayAction::SetCursorHaloColor(color) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.cursor_highlight.color = color;
                eng.cursor_highlight.enabled = true;
                eng.cursor_highlight.sanitize();
                eng.mark_all_dirty();
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetCursorHaloRadius(radius_dip) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.cursor_highlight.radius_dip = radius_dip;
                eng.cursor_highlight.enabled = true;
                eng.cursor_highlight.sanitize();
                eng.mark_all_dirty();
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleCameraBubble => {
            dispatch_action(hwnd, rc, Action::ToggleCameraBubble);
        }
        TrayAction::SetCameraShape(shape) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.camera_config.shape = shape;
                eng.camera_config.sanitize();
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleCameraMirror => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                let _ = eng.toggle_camera_mirror();
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleCameraBorder => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.camera_config.border_enabled = !eng.camera_config.border_enabled;
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetCameraSize(size_dip) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.camera_config.size_dip = size_dip;
                eng.camera_config.sanitize();
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::CycleCameraCorner => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.camera_config.corner = match eng.camera_config.corner {
                    CameraCorner::BottomRight => CameraCorner::BottomLeft,
                    CameraCorner::BottomLeft => CameraCorner::TopLeft,
                    CameraCorner::TopLeft => CameraCorner::TopRight,
                    CameraCorner::TopRight | CameraCorner::Custom { .. } => {
                        CameraCorner::BottomRight
                    }
                };
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetCameraDevice(dev_idx) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.camera_config.device_index = dev_idx;
                eng.camera_bubble_active = true;
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleKeyCastHud => {
            dispatch_action(hwnd, rc, Action::ToggleKeyCastHud);
        }
        TrayAction::ToggleKeyCastMouseClicks => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.keycast_config.show_mouse_clicks = !eng.keycast_config.show_mouse_clicks;
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleKeyCastActionLabel => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.keycast_config.show_action_label = !eng.keycast_config.show_action_label;
                if eng.keycast_config.enabled {
                    let style_lbl =
                        capink_core::keycast_style_label(st.locale, eng.keycast_config.style);
                    eng.push_keycap("Ctrl+Shift+Alt+K", style_lbl, qpc_now_us());
                }
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
                sync_animation_timer(hwnd, rc, true);
            }
        }
        TrayAction::ToggleKeyCastCompactSymbols => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.keycast_config.compact_symbols = !eng.keycast_config.compact_symbols;
                if eng.keycast_config.enabled {
                    let style_lbl =
                        capink_core::keycast_style_label(st.locale, eng.keycast_config.style);
                    eng.push_keycap("Ctrl+Shift+Alt+K", style_lbl, qpc_now_us());
                }
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
                sync_animation_timer(hwnd, rc, true);
            }
        }
        TrayAction::SetKeyCastStyle(style) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.set_keycast_style(style);
                if eng.keycast_config.enabled {
                    let style_lbl = capink_core::keycast_style_label(st.locale, style);
                    eng.push_keycap("Ctrl+Shift+Alt+K", style_lbl, qpc_now_us());
                }
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
                sync_animation_timer(hwnd, rc, true);
            }
        }
        TrayAction::SetKeyCastScalePct(pct) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.set_keycast_scale_pct(pct);
                if eng.keycast_config.enabled {
                    let style_lbl =
                        capink_core::keycast_style_label(st.locale, eng.keycast_config.style);
                    eng.push_keycap("Ctrl+Shift+Alt+K", style_lbl, qpc_now_us());
                }
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
                sync_animation_timer(hwnd, rc, true);
            }
        }
        TrayAction::SetKeyCastDurationMs(ms) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.set_keycast_duration_ms(ms);
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetKeyCastPosition(pos) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.keycast_config.position = pos;
                eng.mark_all_dirty();
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetCustomBoardColor(col) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.set_custom_board_color(col);
                eng.set_board_mode(BoardMode::CustomColor);
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetGridStyle(grid) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.set_grid_style(grid);
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleFadingInk => {
            dispatch_action(hwnd, rc, Action::ToggleFadingInk);
        }
        TrayAction::SetFadingLifetimeMs(ms) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.set_fading_lifetime_ms(ms);
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleAutoSaveSessions => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.auto_save_sessions = !eng.auto_save_sessions;
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleSpotlightFollowCursor => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                let next = !eng.spotlight_follow_cursor;
                eng.set_spotlight_follow_cursor(next);
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetSpotlightDimOpacity(dim) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.set_spotlight_dim_opacity(dim);
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetCursorHaloShape(shape) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.cursor_highlight.shape = shape;
                eng.mark_all_dirty();
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetCursorHaloDashed(dashed) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.cursor_highlight.dashed = dashed;
                eng.mark_all_dirty();
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetCameraZoom(zoom) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                let _ = eng.set_camera_zoom(zoom);
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetCameraFilter(filter) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.set_camera_filter(filter);
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetCameraRingLight(rl) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.camera_config.ring_light = rl;
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleCameraShadow => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.camera_config.shadow_enabled = !eng.camera_config.shadow_enabled;
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleCameraLabel => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.camera_config.label_enabled = !eng.camera_config.label_enabled;
                if eng.camera_config.label_enabled && eng.camera_config.label_text.trim().is_empty()
                {
                    eng.camera_config.label_text = if st.locale == Locale::Es {
                        "Presentador".to_owned()
                    } else {
                        "Presenter".to_owned()
                    };
                }
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::ToggleCameraExcludeCapture => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.camera_config.excluded_from_capture = !eng.camera_config.excluded_from_capture;
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetCameraOpacity(op) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.camera_config.opacity = op;
                eng.camera_config.sanitize();
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetKeyCastOpacityPct(pct) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.keycast_config.opacity_pct = pct;
                eng.keycast_config.sanitize();
                eng.mark_all_dirty();
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::SetKeyCastMaxVisible(mv) => {
            if let Ok(st) = rc.try_borrow() {
                let mut eng = st.engine.lock();
                eng.keycast_config.max_visible = mv;
                eng.keycast_config.sanitize();
                eng.mark_all_dirty();
            }
            persist_overlay_settings(rc);
            if is_overlay_alive(hwnd) {
                sync_overlay_and_toolbar(hwnd, rc);
            }
        }
        TrayAction::OpenSettings => {
            open_settings_window(hwnd, rc);
        }
        TrayAction::OpenUserManual => {
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(Path::to_path_buf));
            let target = resolve_user_manual_target(exe_dir.as_deref());
            open_user_manual_target(&target);
        }
        TrayAction::Quit => {
            // SAFETY: Closing CapInk via tray Quit menu item.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

fn process_decoded_pointers(
    hwnd: HWND,
    rc: &Rc<RefCell<OverlayState>>,
    decoded_list: &[DecodedPointer],
    ts: u64,
    shift: bool,
    ctrl: bool,
    alt: bool,
) {
    if decoded_list.is_empty() {
        return;
    }
    let mut enter_text = false;
    let mut has_animations = None;
    let (hide_tb_on_down, restore_tb_on_up) = if let Ok(mut st) = rc.try_borrow_mut() {
        let suppress_wm_pointer_pen = match st.tablet_backend {
            TabletBackend::Wintab => st.wintab.is_some(),
            TabletBackend::Auto => {
                st.wintab.is_some() && ts.saturating_sub(st.last_wintab_packet_us) < 250_000
            }
            TabletBackend::WindowsInk | TabletBackend::PointerEvents => false,
        };

        let can_throttle = !decoded_list
            .iter()
            .any(|d| !d.is_hover && matches!(d.phase, PointerPhase::Down | PointerPhase::Up));
        let eff_profile = match st.perf_profile {
            PerformanceProfile::Auto => st.recommended_profile,
            explicit => explicit,
        };
        let mon_hz = st.monitor.refresh_rate_hz;
        let tgt_fps = st.target_fps;
        let OverlayState {
            engine,
            surface,
            telemetry,
            active_pen_contact,
            last_present_qpc_us,
            pacing_flush_pending,
            coalesced_moves,
            ..
        } = &mut *st;
        let mut eng = engine.lock();
        let mut hide_tb = false;
        let mut show_tb = false;
        for decoded in decoded_list {
            if suppress_wm_pointer_pen && decoded.source == PointerSource::Pen {
                continue;
            }
            if decoded.is_hover {
                if eng.cursor_highlight.enabled {
                    let _ =
                        eng.set_cursor_highlight_pos(Some((decoded.sample.x, decoded.sample.y)));
                }
                if decoded.source == PointerSource::Pen {
                    eng.set_pen_proximity(true, decoded.sample.timestamp_us);
                }
            } else {
                if eng.cursor_highlight.enabled {
                    let _ =
                        eng.set_cursor_highlight_pos(Some((decoded.sample.x, decoded.sample.y)));
                }
                if decoded.source == PointerSource::Pen {
                    if matches!(decoded.phase, PointerPhase::Up) {
                        *active_pen_contact = None;
                        show_tb = true;
                    } else {
                        if matches!(decoded.phase, PointerPhase::Down) {
                            hide_tb = true;
                        }
                        *active_pen_contact =
                            Some((decoded.source, decoded.button, decoded.sample));
                    }
                } else if matches!(decoded.phase, PointerPhase::Down) {
                    hide_tb = true;
                } else if matches!(decoded.phase, PointerPhase::Up) {
                    show_tb = true;
                }
                eng.handle_pointer_with_all_mods(
                    decoded.source,
                    decoded.button,
                    decoded.phase,
                    decoded.sample,
                    shift,
                    ctrl,
                    alt,
                );
                if eng.active_text_session().is_some() {
                    enter_text = true;
                }
            }
        }
        let coalesce_pointer = if can_throttle && *coalesced_moves < 8 {
            let mut next_msg = MSG::default();
            // SAFETY: Coalescing queued WM_POINTERUPDATE repaints without dropping decoded pen samples.
            unsafe {
                PeekMessageW(
                    &mut next_msg,
                    Some(hwnd),
                    WM_POINTERUPDATE,
                    WM_POINTERUPDATE,
                    PM_NOREMOVE,
                )
                .as_bool()
            }
        } else {
            false
        };
        if coalesce_pointer {
            *coalesced_moves = coalesced_moves.saturating_add(1);
        } else if let Some(surf) = surface.as_mut() {
            render_surface_paced(
                hwnd,
                surf,
                &mut eng,
                telemetry,
                last_present_qpc_us,
                pacing_flush_pending,
                coalesced_moves,
                tgt_fps,
                mon_hz,
                eff_profile,
                can_throttle,
            );
        }
        has_animations = Some(eng.has_active_animations());
        (hide_tb, show_tb)
    } else {
        (false, false)
    };
    if hide_tb_on_down && is_overlay_alive(hwnd) {
        set_toolbar_hidden_for_draw(hwnd, rc, true);
    } else if restore_tb_on_up && is_overlay_alive(hwnd) {
        set_toolbar_hidden_for_draw(hwnd, rc, false);
    }

    if enter_text && is_overlay_alive(hwnd) {
        enter_text_focus_mode_rc(hwnd, rc);
    }
    if let Some(anim) = has_animations
        && is_overlay_alive(hwnd)
    {
        sync_animation_timer(hwnd, rc, anim);
    }
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    catch_panic(
        "overlay",
        || overlay_wnd_proc_inner(hwnd, msg, wparam, lparam),
        || {
            // SAFETY: Fallback to default Win32 window procedure if an unexpected panic occurred inside WndProc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        },
    )
}

fn overlay_wnd_proc_inner(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_CREATE {
        // SAFETY: Moving `Rc<RefCell<OverlayState>>` from `CREATESTRUCTW.lpCreateParams` into `GWLP_USERDATA`.
        unsafe {
            if lparam.0 != 0 && GetWindowLongPtrW(hwnd, GWLP_USERDATA) == 0 {
                let cs = &*(lparam.0 as *const CREATESTRUCTW);
                let init_ptr = cs.lpCreateParams as *mut Option<Rc<RefCell<OverlayState>>>;
                if !init_ptr.is_null()
                    && let Some(rc) = (*init_ptr).take()
                {
                    let app_icon = {
                        let Ok(mut st) = rc.try_borrow_mut() else {
                            return LRESULT(-1);
                        };
                        let pw = st.monitor.physical_width();
                        let ph = st.monitor.physical_height();
                        let dpi_scale = st.monitor.dpi_scale;
                        let backend = st.renderer_backend;
                        let prefer_hp_gpu = st.prefer_high_perf_gpu;
                        let locale_tag = st.locale.bcp47_tag().to_owned();
                        st.surface = WindowsD2dSurface::new_with_options(
                            hwnd.0 as isize,
                            pw,
                            ph,
                            dpi_scale,
                            backend,
                            prefer_hp_gpu,
                            &locale_tag,
                        )
                        .ok();
                        st.surface_dims = (pw, ph);
                        let OverlayState {
                            engine,
                            surface,
                            telemetry,
                            app_icon,
                            ..
                        } = &mut *st;
                        if let Some(surf) = surface.as_mut() {
                            let mut eng = engine.lock();
                            render_surface_and_record(surf, &mut eng, telemetry);
                        }
                        *app_icon
                    };
                    if let Some(hicon) = app_icon {
                        SendMessageW(
                            hwnd,
                            WM_SETICON,
                            Some(WPARAM(ICON_BIG as usize)),
                            Some(LPARAM(hicon.0 as isize)),
                        );
                        SendMessageW(
                            hwnd,
                            WM_SETICON,
                            Some(WPARAM(ICON_SMALL as usize)),
                            Some(LPARAM(hicon.0 as isize)),
                        );
                    }
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(rc) as isize);
                    OVERLAY_HWND.store(hwnd.0 as isize, Ordering::Release);
                }
            }
        }
        return LRESULT(0);
    }

    if msg == WM_NCDESTROY {
        clear_overlay_hwnd_if_current(hwnd);
        // SAFETY: Reclaiming owning `Rc<RefCell<OverlayState>>` from `GWLP_USERDATA` and zeroing slot.
        // Any outer stack frame holding a cloned `Rc` keeps `OverlayState` valid until it returns.
        unsafe {
            let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const RefCell<OverlayState>;
            if !state_ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Rc::from_raw(state_ptr));
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }

    // SAFETY: Cloning strong `Rc` handle so `OverlayState` remains valid across nested modal loops.
    let Some(rc) = (unsafe { clone_overlay_rc(hwnd) }) else {
        // SAFETY: Forwarding messages before WM_CREATE / after WM_NCDESTROY to default Win32 proc.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };

    // `RegisterWindowMessageW` IDs live in 0xC000..=0xFFFF; handle Explorer's TaskbarCreated broadcast.
    if (0xC000..=0xFFFF).contains(&msg)
        && let Ok(mut st) = rc.try_borrow_mut()
        && let Some(tray) = st.tray.as_mut()
        && tray.handle_taskbar_created(msg)
    {
        return LRESULT(0);
    }

    match msg {
        WM_TABLET_QUERYSYSTEMGESTURESTATUS => {
            // Suppress Windows press-and-hold / flicks so pen strokes have zero artificial delay.
            LRESULT(0x0000_0001 | 0x0000_0100 | 0x0001_0000)
        }
        WM_POWERBROADCAST => {
            if wparam.0 == PBT_APMPOWERSTATUSCHANGE {
                let on_battery = query_on_battery();
                let hw = probe_hardware_spec();
                if let Ok(mut st) = rc.try_borrow_mut() {
                    let rec = recommend_profile(&hw, st.perf_profile);
                    st.recommended_profile = rec.recommended;
                    st.prefer_high_perf_gpu = rec.prefer_high_perf_gpu;
                    let eff_fps = resolve_effective_target_fps(
                        st.monitor.refresh_rate_hz,
                        st.target_fps,
                        rec.effective,
                    );
                    let budget_us = frame_budget_us_for_fps(eff_fps);
                    st.telemetry.set_drop_budget_us(budget_us);
                    let mut eng = st.engine.lock();
                    eng.set_on_battery(on_battery);
                    eng.apply_hardware_recommendation(&rec);
                    eng.set_target_frame_budget_us(budget_us);
                }
                if is_overlay_alive(hwnd) {
                    sync_overlay_and_toolbar(hwnd, &rc);
                }
            }
            LRESULT(1)
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
            let sys_theme = crate::windows::detect_system_theme();
            let (new_locale_opt, refresh_args) = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let prev_loc = st.locale;
                st.locale = resolve_locale_from_setting(st.language);
                let loc = st.locale;
                if st.theme == ToolbarTheme::System {
                    st.high_contrast =
                        sys_theme == capink_core::toolbar::ResolvedTheme::HighContrast;
                }
                if let Some(surf) = st.surface.as_mut() {
                    surf.set_locale(loc.bcp47_tag());
                }
                if loc != prev_loc
                    && let Some(tray) = st.tray.as_mut()
                {
                    tray.update_tooltip(loc);
                }
                (
                    (loc != prev_loc).then_some(loc),
                    st.toolbar.as_ref().map(|tb| {
                        (
                            tb.clone(),
                            st.theme,
                            st.language,
                            st.motion_pref,
                            st.high_contrast,
                            st.action_debounce_ms,
                        )
                    }),
                )
            };
            if let Some(loc) = new_locale_opt {
                let title_w = to_wide_z(tr(loc, UiKey::WindowOverlayTitle));
                // SAFETY: Updating overlay window title after releasing all RefCell borrows.
                unsafe {
                    let _ = SetWindowTextW(hwnd, PCWSTR(title_w.as_ptr()));
                }
            }
            if let Some((tb, t, l, m, hc, db)) = refresh_args {
                tb.refresh_appearance(t, l, m, hc, db);
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            if rc
                .try_borrow()
                .is_ok_and(|st| st.last_effective_click_through)
            {
                return LRESULT(HTTRANSPARENT as isize);
            }
            // SAFETY: Forwarding interactive hit-test query to default Win32 proc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SETCURSOR => {
            let hit = (lparam.0 & 0xFFFF) as u32;
            if hit == HTCLIENT {
                let is_text = rc
                    .try_borrow()
                    .is_ok_and(|st| st.engine.lock().active_tool == ToolKind::TextBlock);
                let cursor_id = if is_text { IDC_IBEAM } else { IDC_CROSS };
                // SAFETY: Setting dynamic system cursor (`IDC_IBEAM` for TextBlock, `IDC_CROSS` for drawing).
                unsafe {
                    if let Ok(cur) = LoadCursorW(None, cursor_id) {
                        SetCursor(Some(cur));
                    }
                }
                return LRESULT(1);
            }
            // SAFETY: Forwarding non-client cursor queries to default Win32 proc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_PAINT => {
            // SAFETY: Validating dirty update region and flushing pending Direct2D dirty tiles.
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let _ = BeginPaint(hwnd, &mut ps);
                if is_overlay_alive(hwnd)
                    && let Ok(mut st) = rc.try_borrow_mut()
                {
                    let OverlayState {
                        engine,
                        surface,
                        telemetry,
                        ..
                    } = &mut *st;
                    if let Some(surf) = surface.as_mut() {
                        let mut eng = engine.lock();
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                }
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_APP_SYNC_AND_RENDER => {
            // One drain loop for every pending HUD flag keeps the code small (Windows size gate).
            for (flag, key) in [
                (&EXPORT_FAILURE_PENDING, UiKey::HudExportFailed),
                (&EXPORT_SUCCESS_PENDING, UiKey::HudDiagnosticsExported),
                (&CONFIG_SAVE_FAILURE_PENDING, UiKey::HudSettingsSaveFailed),
            ] {
                if flag.swap(false, Ordering::AcqRel)
                    && let Ok(st) = rc.try_borrow()
                {
                    st.engine
                        .lock()
                        .push_action_hud_always(tr(st.locale, key), qpc_now_us());
                }
            }
            sync_overlay_and_toolbar(hwnd, &rc);
            if wparam.0 != 0 && is_overlay_alive(hwnd) {
                schedule_persist_overlay_settings(hwnd, &rc);
            }
            LRESULT(0)
        }
        WM_APP_EXEC_ACTION => {
            match wparam.0 {
                EXEC_ACTION_TOGGLE_FREEZE_ZOOM => {
                    dispatch_action(hwnd, &rc, Action::ToggleFreezeZoom);
                }
                EXEC_ACTION_TOGGLE_OVERLAY => {
                    dispatch_action(hwnd, &rc, Action::ToggleOverlay);
                }
                EXEC_ACTION_SCREENSHOT => {
                    dispatch_action(hwnd, &rc, Action::ScreenshotClipboard);
                }
                EXEC_ACTION_SAVE_PNG => {
                    dispatch_action(hwnd, &rc, Action::SaveSnapshotPng);
                }
                EXEC_ACTION_EXPORT_PDF => {
                    dispatch_action(hwnd, &rc, Action::ExportPdf);
                }
                EXEC_ACTION_CAPTURE_LOUPE => {
                    capture_freeze_frame_for_overlay(hwnd, &rc, true);
                    if is_overlay_alive(hwnd) {
                        sync_overlay_and_toolbar(hwnd, &rc);
                    }
                }
                EXEC_ACTION_TOGGLE_LOUPE => {
                    dispatch_action(hwnd, &rc, Action::ToggleLoupe);
                }
                EXEC_ACTION_TOGGLE_CAMERA => {
                    dispatch_action(hwnd, &rc, Action::ToggleCameraBubble);
                }
                EXEC_ACTION_CLEAR_BOARD => {
                    dispatch_action(hwnd, &rc, Action::ClearBoard);
                }
                EXEC_ACTION_OPEN_SETTINGS => {
                    open_settings_window(hwnd, &rc);
                }
                EXEC_ACTION_QUIT => {
                    // SAFETY: Destroying overlay window to exit message loop cleanly.
                    unsafe {
                        let _ = DestroyWindow(hwnd);
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_APP_CAMERA_EVENT => {
            if wparam.0 == 1 {
                let old_cam = if let Ok(mut st) = rc.try_borrow_mut() {
                    let loc = st.locale;
                    let mut eng = st.engine.lock();
                    eng.camera_bubble_active = false;
                    eng.push_action_hud(tr(loc, UiKey::HudCameraOff), qpc_now_us());
                    drop(eng);
                    st.camera_window.take()
                } else {
                    None
                };
                drop(old_cam);
                if is_overlay_alive(hwnd) {
                    sync_overlay_and_toolbar(hwnd, &rc);
                }
            } else {
                if let Ok(mut st) = rc.try_borrow_mut()
                    && let Some(cam) = st.camera_window.as_mut()
                {
                    if wparam.0 == 2 {
                        cam.restart_capture();
                    }
                    let cfg = cam.config();
                    st.engine.lock().camera_config = cfg;
                }
                if is_overlay_alive(hwnd) {
                    schedule_persist_overlay_settings(hwnd, &rc);
                }
            }
            LRESULT(0)
        }
        WM_APP_SETTINGS_APPLIED => {
            apply_settings_update(hwnd, &rc);
            LRESULT(0)
        }
        WM_APP_SETTINGS_CLOSED => {
            let closed = (wparam.0 != 0).then_some(HWND(wparam.0 as *mut c_void));
            rearm_hotkeys_after_settings_close(hwnd, &rc, closed);
            LRESULT(0)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == ESCAPE_EXIT_DRAW_HOTKEY_ID {
                let is_frozen = rc.try_borrow().is_ok_and(|st| {
                    let eng = st.engine.lock();
                    eng.doc.mode == BoardMode::FrozenScreen || eng.zoom_scale > 1.05
                });
                if is_frozen {
                    dispatch_action(hwnd, &rc, Action::ToggleFreezeZoom);
                } else {
                    if let Ok(st) = rc.try_borrow() {
                        let mut eng = st.engine.lock();
                        eng.click_through = true;
                        let now_us = qpc_now_us();
                        eng.push_action_hud(tr(st.locale, UiKey::ToolClickThrough), now_us);
                        eng.push_keycap("Esc", tr(st.locale, UiKey::ToolClickThrough), now_us);
                    }
                    if is_overlay_alive(hwnd) {
                        sync_overlay_and_toolbar(hwnd, &rc);
                    }
                }
                return LRESULT(0);
            }
            let action_and_keys = rc.try_borrow().ok().and_then(|st| {
                st.hotkey_actions
                    .get(&(wparam.0 as i32))
                    .copied()
                    .map(|act| {
                        let keys = st
                            .hotkey_profile
                            .as_ref()
                            .and_then(|p| p.binding_label(act))
                            .unwrap_or_default();
                        let label = action_label(st.locale, act);
                        (act, keys, label)
                    })
            });
            if let Some((action, keys, label)) = action_and_keys {
                dispatch_action(hwnd, &rc, action);
                if !keys.is_empty()
                    && is_overlay_alive(hwnd)
                    && let Some(anims) = rc.try_borrow_mut().ok().map(|mut st| {
                        let OverlayState {
                            engine,
                            surface,
                            telemetry,
                            ..
                        } = &mut *st;
                        let mut eng = engine.lock();
                        let had_kc = eng.keycast_config.enabled;
                        eng.push_keycap(&keys, label, qpc_now_us());
                        if had_kc && let Some(surf) = surface.as_mut() {
                            render_surface_and_record(surf, &mut eng, telemetry);
                        }
                        eng.has_active_animations()
                    })
                {
                    sync_animation_timer(hwnd, &rc, anims);
                }
            }
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let tray_event = (lparam.0 as u32) & 0xFFFF;
            if tray_event == WM_LBUTTONDBLCLK {
                dispatch_action(hwnd, &rc, Action::ToggleOverlay);
            } else if tray_event == WM_RBUTTONUP || tray_event == WM_CONTEXTMENU {
                let live_mons = enumerate_monitors();
                let cam_devs = enumerate_video_devices_cached();
                let menu_state = {
                    let Ok(mut st) = rc.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    if !live_mons.is_empty() {
                        st.monitors = live_mons;
                        st.active_monitor_idx = st
                            .active_monitor_idx
                            .min(st.monitors.len().saturating_sub(1));
                    }
                    let eng = st.engine.lock();
                    TrayMenuState {
                        overlay_visible: eng.overlay_visible,
                        click_through: eng.click_through,
                        toolbar_excluded_from_capture: eng.toolbar_excluded_from_capture,
                        frozen: eng.doc.mode == BoardMode::FrozenScreen || eng.zoom_scale > 1.05,
                        board_mode: eng.doc.mode,
                        custom_board_color: eng.custom_board_color,
                        grid_style: eng.doc.grid,
                        monitor_count: st.monitors.len(),
                        active_monitor_idx: st.active_monitor_idx,
                        monitor_target: st.monitor_target,
                        theme: st.theme,
                        language: st.language,
                        profile: st.perf_profile,
                        recommended_profile: st.recommended_profile,
                        target_fps: st.target_fps,
                        active_monitor_hz: st.monitor.refresh_rate_hz,
                        reduced_motion: resolve_reduced_motion(st.motion_pref),
                        locale: st.locale,
                        auto_hide_while_drawing: st.auto_hide_while_drawing,
                        cursor_ring: st.cursor_ring_enabled,
                        click_ripples: st.click_ripples_enabled,
                        presenter_hud: st.presenter_hud_enabled,
                        timer_visible: eng.timer.visible,
                        loupe_enabled: eng.loupe_enabled(),
                        rainbow_ink: eng.rainbow_ink,
                        fading_ink: eng.fading_ink_enabled,
                        fading_lifetime_ms: eng.config.fading_lifetime_ms,
                        auto_save_sessions: eng.auto_save_sessions,
                        spotlight_follow_cursor: eng.spotlight_follow_cursor,
                        spotlight_dim_opacity: eng.spotlight_dim_opacity(),
                        active_pen_width_dip: eng.config.base_pen_width_dip,
                        active_tool: eng.active_tool,
                        shape_filled: eng.shape_filled,
                        stroke_style: eng.stroke_style,
                        text_font_family: eng.text_font_family().to_owned(),
                        text_bold: eng.text_bold(),
                        text_italic: eng.text_italic(),
                        text_background_pill: eng.text_background_pill(),
                        account_badge: st.account_badge,
                        cursor_highlight: eng.cursor_highlight,
                        keycast: eng.keycast_config,
                        camera_active: eng.camera_bubble_active,
                        camera: eng.camera_config.clone(),
                        camera_devices: cam_devs,
                        autostart: st.autostart,
                    }
                };
                // Run modal TrackPopupMenu with zero `RefCell` borrows held.
                let chosen = TrayIcon::show_context_menu(hwnd, menu_state);
                if !is_overlay_alive(hwnd) {
                    return LRESULT(0);
                }
                if let Some(action) = chosen {
                    dispatch_tray_action(hwnd, &rc, action);
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == ANIMATION_TIMER_ID {
                let ts = qpc_now_us();
                let has_animations = {
                    let Ok(mut st) = rc.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    let OverlayState {
                        engine,
                        surface,
                        telemetry,
                        ..
                    } = &mut *st;
                    let mut eng = engine.lock();
                    if eng.tick(ts)
                        && let Some(surf) = surface.as_mut()
                    {
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                    eng.has_active_animations()
                };
                if is_overlay_alive(hwnd) {
                    sync_animation_timer(hwnd, &rc, has_animations);
                }
            } else if wparam.0 == CONFIG_PERSIST_TIMER_ID {
                // SAFETY: One-shot debounce timer expired; stopping timer before disk flush.
                unsafe {
                    let _ = KillTimer(Some(hwnd), CONFIG_PERSIST_TIMER_ID);
                }
                let flush = if let Ok(mut st) = rc.try_borrow_mut() {
                    let p = st.config_persist_pending;
                    st.config_persist_pending = false;
                    p
                } else {
                    false
                };
                if flush {
                    persist_overlay_settings(&rc);
                }
            } else if wparam.0 == PACING_FLUSH_TIMER_ID {
                // SAFETY: One-shot pacing flush timer expired; killing timer before rendering tail stroke.
                unsafe {
                    let _ = KillTimer(Some(hwnd), PACING_FLUSH_TIMER_ID);
                }
                if let Ok(mut st) = rc.try_borrow_mut() {
                    st.pacing_flush_pending = false;
                    st.coalesced_moves = 0;
                    let OverlayState {
                        engine,
                        surface,
                        telemetry,
                        last_present_qpc_us,
                        ..
                    } = &mut *st;
                    if let Some(surf) = surface.as_mut() {
                        let mut eng = engine.lock();
                        *last_present_qpc_us = qpc_now_us();
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                }
            } else if wparam.0 == CURSOR_HALO_TIMER_ID {
                let mut pt = POINT::default();
                // SAFETY: Polling Win32 pointer coordinates for click-through cursor halo highlight.
                if unsafe { GetCursorPos(&mut pt) }.is_ok()
                    && let Ok(mut st) = rc.try_borrow_mut()
                {
                    let mon = st.monitor;
                    let mw = mon.physical_width() as i32;
                    let mh = mon.physical_height() as i32;
                    let inside = pt.x >= mon.phys_x
                        && pt.x < mon.phys_x + mw
                        && pt.y >= mon.phys_y
                        && pt.y < mon.phys_y + mh;
                    let pos_opt = if inside {
                        Some((
                            ((pt.x - mon.phys_x) as f32 / (mw.max(1) as f32)).clamp(0.0, 1.0),
                            ((pt.y - mon.phys_y) as f32 / (mh.max(1) as f32)).clamp(0.0, 1.0),
                        ))
                    } else {
                        None
                    };
                    let OverlayState {
                        engine,
                        surface,
                        telemetry,
                        ..
                    } = &mut *st;
                    let mut eng = engine.lock();
                    if eng.overlay_visible
                        && eng.cursor_highlight.enabled
                        && eng.set_cursor_highlight_pos(pos_opt)
                        && let Some(surf) = surface.as_mut()
                    {
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                }
            }
            LRESULT(0)
        }
        WT_PROXIMITY => {
            if !is_wintab_proximity_entering(lparam) {
                handle_pen_leave(hwnd, &rc);
            }
            LRESULT(0)
        }
        WT_PACKET => {
            let ts = qpc_now_us();
            let (mut wt_opt, monitor) = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                (st.wintab.take(), st.monitor)
            };
            let decoded_opt = wt_opt
                .as_mut()
                .and_then(|wt| wt.decode_packet(hwnd, monitor, wparam, lparam, ts));
            if is_overlay_alive(hwnd)
                && let Ok(mut st) = rc.try_borrow_mut()
                && st.wintab.is_none()
            {
                st.wintab = wt_opt;
            }
            if !is_overlay_alive(hwnd) {
                return LRESULT(0);
            }
            if let Some(decoded) = decoded_opt {
                let (shift_held, ctrl_held, alt_held) = modifier_keys_with_alt();
                if matches!(decoded.phase, PointerPhase::Down) {
                    let need_redact_bg = rc.try_borrow().is_ok_and(|st| {
                        let eng = st.engine.lock();
                        eng.active_tool == ToolKind::Redact && eng.frozen_frame.is_none()
                    });
                    if need_redact_bg {
                        capture_frozen_background_only(hwnd, &rc);
                    }
                }
                let (enter_text, has_animations) = {
                    let Ok(mut st) = rc.try_borrow_mut() else {
                        return LRESULT(0);
                    };
                    st.last_wintab_packet_us = decoded.sample.timestamp_us;
                    let eff_profile = match st.perf_profile {
                        PerformanceProfile::Auto => st.recommended_profile,
                        explicit => explicit,
                    };
                    let mon_hz = st.monitor.refresh_rate_hz;
                    let tgt_fps = st.target_fps;
                    let can_throttle =
                        !decoded.is_hover && matches!(decoded.phase, PointerPhase::Move);
                    let OverlayState {
                        engine,
                        surface,
                        telemetry,
                        active_pen_contact,
                        last_present_qpc_us,
                        pacing_flush_pending,
                        coalesced_moves,
                        ..
                    } = &mut *st;
                    let mut enter_text = false;
                    let mut eng = engine.lock();
                    if decoded.is_hover {
                        eng.set_pen_proximity(true, decoded.sample.timestamp_us);
                    } else {
                        if matches!(decoded.phase, PointerPhase::Up) {
                            *active_pen_contact = None;
                        } else {
                            *active_pen_contact =
                                Some((decoded.source, decoded.button, decoded.sample));
                        }
                        eng.handle_pointer_with_all_mods(
                            decoded.source,
                            decoded.button,
                            decoded.phase,
                            decoded.sample,
                            shift_held,
                            ctrl_held,
                            alt_held,
                        );
                        enter_text = eng.active_text_session().is_some();
                    }
                    let coalesce_wt = if can_throttle && *coalesced_moves < 8 {
                        let mut next_msg = MSG::default();
                        // SAFETY: Coalescing queued WT_PACKET repaints without dropping stylus samples.
                        unsafe {
                            PeekMessageW(
                                &mut next_msg,
                                Some(hwnd),
                                WT_PACKET,
                                WT_PACKET,
                                PM_NOREMOVE,
                            )
                            .as_bool()
                        }
                    } else {
                        false
                    };
                    if coalesce_wt {
                        *coalesced_moves = coalesced_moves.saturating_add(1);
                    } else if let Some(surf) = surface.as_mut() {
                        render_surface_paced(
                            hwnd,
                            surf,
                            &mut eng,
                            telemetry,
                            last_present_qpc_us,
                            pacing_flush_pending,
                            coalesced_moves,
                            tgt_fps,
                            mon_hz,
                            eff_profile,
                            can_throttle,
                        );
                    }
                    (enter_text, eng.has_active_animations())
                };
                if enter_text && is_overlay_alive(hwnd) {
                    enter_text_focus_mode_rc(hwnd, &rc);
                }
                if is_overlay_alive(hwnd) {
                    sync_animation_timer(hwnd, &rc, has_animations);
                }
            }
            LRESULT(0)
        }
        WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP => {
            let fallback_phase = match msg {
                WM_POINTERDOWN => PointerPhase::Down,
                WM_POINTERUP => PointerPhase::Up,
                _ => PointerPhase::Move,
            };
            let ts = qpc_now_us();
            let (monitor, mut decoded_list, mut hist_scratch) = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                (
                    st.monitor,
                    std::mem::take(&mut st.decoded_scratch),
                    std::mem::take(&mut st.hist_scratch),
                )
            };
            decode_wm_pointer_into(
                hwnd,
                monitor,
                wparam,
                lparam,
                ts,
                fallback_phase,
                &mut decoded_list,
                &mut hist_scratch,
            );
            if !is_overlay_alive(hwnd) {
                return LRESULT(0);
            }

            let (shift_held, ctrl_held, alt_held) = modifier_keys_with_alt();
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.hist_scratch = hist_scratch;
            }
            if !decoded_list.is_empty() {
                let need_redact_bg = decoded_list
                    .iter()
                    .any(|d| !d.is_hover && matches!(d.phase, PointerPhase::Down))
                    && rc.try_borrow().is_ok_and(|st| {
                        let eng = st.engine.lock();
                        eng.active_tool == ToolKind::Redact && eng.frozen_frame.is_none()
                    });
                if need_redact_bg {
                    capture_frozen_background_only(hwnd, &rc);
                }
                process_decoded_pointers(
                    hwnd,
                    &rc,
                    &decoded_list,
                    ts,
                    shift_held,
                    ctrl_held,
                    alt_held,
                );
            }
            if is_overlay_alive(hwnd)
                && let Ok(mut st) = rc.try_borrow_mut()
            {
                st.decoded_scratch = decoded_list;
            }
            LRESULT(0)
        }
        WM_POINTERLEAVE => {
            let pointer_id = (wparam.0 & 0xFFFF) as u32;
            let mut ptr_type = windows::Win32::UI::WindowsAndMessaging::POINTER_INPUT_TYPE(0);
            // SAFETY: Checking pointer type on leave so pen proximity and active pen stroke clear on leave.
            if unsafe { GetPointerType(pointer_id, &mut ptr_type) }.is_ok() && ptr_type == PT_PEN {
                handle_pen_leave(hwnd, &rc);
            }
            LRESULT(0)
        }
        WM_POINTERCAPTURECHANGED | WM_CAPTURECHANGED => {
            let ts = qpc_now_us();
            let (shift_held, ctrl_held, alt_held) = modifier_keys_with_alt();
            let has_animations = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let pending_pen = if msg == WM_POINTERCAPTURECHANGED {
                    st.active_pen_contact.take()
                } else {
                    None
                };
                let pending_mouse = if st.mouse_down {
                    st.mouse_down = false;
                    Some(st.last_mouse_norm)
                } else {
                    None
                };

                if pending_pen.is_some() || pending_mouse.is_some() {
                    let OverlayState {
                        engine,
                        surface,
                        telemetry,
                        panning,
                        ..
                    } = &mut *st;
                    let mut eng = engine.lock();
                    if let Some((src, btn, mut last_sample)) = pending_pen {
                        last_sample.timestamp_us = ts;
                        eng.handle_pointer_with_all_mods(
                            src,
                            btn,
                            PointerPhase::Up,
                            last_sample,
                            shift_held,
                            ctrl_held,
                            alt_held,
                        );
                    }
                    if let Some((nx, ny)) = pending_mouse {
                        eng.handle_pointer_with_all_mods(
                            PointerSource::Mouse,
                            PenButton::Primary,
                            PointerPhase::Up,
                            PointSample::new(nx, ny, 0.5, ts),
                            shift_held,
                            ctrl_held,
                            alt_held,
                        );
                    }
                    *panning = false;
                    if let Some(surf) = surface.as_mut() {
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                    Some(eng.has_active_animations())
                } else {
                    st.panning = false;
                    None
                }
            };
            if is_overlay_alive(hwnd) {
                set_toolbar_hidden_for_draw(hwnd, &rc, false);
            }
            if let Some(anim) = has_animations
                && is_overlay_alive(hwnd)
            {
                sync_animation_timer(hwnd, &rc, anim);
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let has_anim = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let nx = (x / st.monitor.physical_width() as f32).clamp(0.0, 1.0);
                let ny = (y / st.monitor.physical_height() as f32).clamp(0.0, 1.0);
                let locale = st.locale;
                let OverlayState {
                    engine,
                    surface,
                    telemetry,
                    ..
                } = &mut *st;
                let mut eng = engine.lock();
                if eng.overlay_visible && !eng.click_through {
                    let now_us = qpc_now_us();
                    let mut dirty = false;
                    if eng.click_ripples_enabled {
                        eng.emit_click_ripple(nx, ny, PenButton::Barrel, now_us);
                        dirty = true;
                    }
                    if eng.keycast_config.enabled && eng.keycast_config.show_mouse_clicks {
                        eng.push_keycap(tr(locale, UiKey::KeyCastRightClick), "", now_us);
                        dirty = true;
                    }
                    if dirty && let Some(surf) = surface.as_mut() {
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                    eng.has_active_animations()
                } else {
                    false
                }
            };
            if has_anim && is_overlay_alive(hwnd) {
                sync_animation_timer(hwnd, &rc, true);
            }
            LRESULT(0)
        }
        WM_MBUTTONDOWN | WM_MBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            enum PanCap {
                Set,
                Release,
                None,
            }
            let (cap_op, has_anim) = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let nx = (x / st.monitor.physical_width() as f32).clamp(0.0, 1.0);
                let ny = (y / st.monitor.physical_height() as f32).clamp(0.0, 1.0);
                if msg == WM_MBUTTONDOWN {
                    let show_click = {
                        let locale = st.locale;
                        let OverlayState {
                            engine,
                            surface,
                            telemetry,
                            ..
                        } = &mut *st;
                        let mut eng = engine.lock();
                        if eng.overlay_visible && !eng.click_through {
                            let now_us = qpc_now_us();
                            let mut dirty = false;
                            if eng.click_ripples_enabled {
                                eng.emit_click_ripple(nx, ny, PenButton::EraserTip, now_us);
                                dirty = true;
                            }
                            if eng.keycast_config.enabled && eng.keycast_config.show_mouse_clicks {
                                eng.push_keycap(tr(locale, UiKey::KeyCastMiddleClick), "", now_us);
                                dirty = true;
                            }
                            if dirty && let Some(surf) = surface.as_mut() {
                                render_surface_and_record(surf, &mut eng, telemetry);
                            }
                        }
                        (
                            eng.doc.mode == BoardMode::FrozenScreen || eng.zoom_scale > 1.05,
                            eng.has_active_animations(),
                        )
                    };
                    if show_click.0 && !st.panning {
                        st.panning = true;
                        st.last_pan_norm = (nx, ny);
                        (PanCap::Set, show_click.1)
                    } else {
                        (PanCap::None, show_click.1)
                    }
                } else if st.panning {
                    st.panning = false;
                    (PanCap::Release, false)
                } else {
                    (PanCap::None, false)
                }
            };
            match cap_op {
                // SAFETY: `hwnd` is the active overlay window currently processing `WM_MBUTTONDOWN` on the UI thread.
                PanCap::Set => unsafe {
                    let _ = SetCapture(hwnd);
                },
                // SAFETY: Releases mouse capture held by the current UI thread after middle-button pan ends.
                PanCap::Release => unsafe {
                    let _ = ReleaseCapture();
                },
                PanCap::None => {}
            }
            if has_anim && is_overlay_alive(hwnd) {
                sync_animation_timer(hwnd, &rc, true);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.tracking_mouse_leave = false;
                let OverlayState {
                    engine,
                    surface,
                    telemetry,
                    cursor_ring_enabled,
                    last_cursor_ring_norm,
                    ..
                } = &mut *st;
                if let Some(surf) = surface.as_mut() {
                    let mut eng = engine.lock();
                    let halo_changed = eng.set_cursor_highlight_pos(None);
                    if *cursor_ring_enabled {
                        update_cursor_ring_overlay(
                            surf,
                            &mut eng,
                            last_cursor_ring_norm,
                            false,
                            None,
                        );
                    }
                    if *cursor_ring_enabled || halo_changed {
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            // SAFETY: Querying Win32 thread extra info signature to ignore pen-promoted mouse double-clicks.
            let extra = unsafe { GetMessageExtraInfo().0 as usize };
            if (extra & MI_WP_SIGNATURE_MASK) == MI_WP_SIGNATURE {
                return LRESULT(0);
            }
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mut started_reedit = false;
            if let Ok(mut st) = rc.try_borrow_mut() {
                let sx = (x / st.monitor.physical_width() as f32).clamp(0.0, 1.0);
                let sy = (y / st.monitor.physical_height() as f32).clamp(0.0, 1.0);
                let OverlayState {
                    engine,
                    surface,
                    telemetry,
                    ..
                } = &mut *st;
                let mut eng = engine.lock();
                if eng.overlay_visible
                    && !eng.click_through
                    && eng.active_tool == ToolKind::TextBlock
                {
                    let (nx, ny) = if eng.zoom_scale > 1.001 {
                        let inv = 1.0 / eng.zoom_scale;
                        (
                            (eng.zoom_center.0 + (sx - eng.zoom_center.0) * inv).clamp(0.0, 1.0),
                            (eng.zoom_center.1 + (sy - eng.zoom_center.1) * inv).clamp(0.0, 1.0),
                        )
                    } else {
                        (sx, sy)
                    };
                    if eng.begin_reedit_text_at((nx, ny)) {
                        started_reedit = true;
                        if let Some(surf) = surface.as_mut() {
                            render_surface_and_record(surf, &mut eng, telemetry);
                        }
                    }
                }
            }
            if started_reedit && is_overlay_alive(hwnd) {
                enter_text_focus_mode_rc(hwnd, &rc);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => {
            // Reject pen-promoted mouse messages so stylus strokes never duplicate via legacy WM_MOUSE*.
            // SAFETY: Querying Win32 thread extra info signature for pen/touch-promoted mouse events.
            let extra = unsafe { GetMessageExtraInfo().0 as usize };
            if (extra & MI_WP_SIGNATURE_MASK) == MI_WP_SIGNATURE {
                return LRESULT(0);
            }

            if msg == WM_MOUSEMOVE {
                let need_track = rc.try_borrow().is_ok_and(|st| {
                    let eng = st.engine.lock();
                    (st.cursor_ring_enabled || eng.loupe_enabled() || eng.cursor_highlight.enabled)
                        && !st.tracking_mouse_leave
                });
                if need_track {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    // SAFETY: Registering one-shot WM_MOUSELEAVE for cursor ring cleanup.
                    if unsafe { TrackMouseEvent(&mut tme) }.is_ok()
                        && is_overlay_alive(hwnd)
                        && let Ok(mut st) = rc.try_borrow_mut()
                    {
                        st.tracking_mouse_leave = true;
                    }
                }
            }

            enum MouseCap {
                Set,
                Release,
                None,
            }

            let (phase, cap_op, monitor, panning_now) = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                match msg {
                    WM_LBUTTONDOWN => {
                        let op = if !st.mouse_down {
                            st.mouse_down = true;
                            MouseCap::Set
                        } else {
                            MouseCap::None
                        };
                        (PointerPhase::Down, op, st.monitor, false)
                    }
                    WM_LBUTTONUP => {
                        if !st.mouse_down {
                            return LRESULT(0);
                        }
                        st.mouse_down = false;
                        (PointerPhase::Up, MouseCap::Release, st.monitor, false)
                    }
                    _ => {
                        if st.panning {
                            (PointerPhase::Move, MouseCap::None, st.monitor, true)
                        } else if !st.mouse_down {
                            let (loupe_on, halo_on, spot_follow) = {
                                let eng = st.engine.lock();
                                (
                                    eng.loupe_enabled(),
                                    eng.cursor_highlight.enabled,
                                    eng.spotlight_follow_cursor
                                        && eng.active_tool == ToolKind::Spotlight,
                                )
                            };
                            if st.cursor_ring_enabled || loupe_on || halo_on || spot_follow {
                                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                                let nx = (x / st.monitor.physical_width() as f32).clamp(0.0, 1.0);
                                let ny = (y / st.monitor.physical_height() as f32).clamp(0.0, 1.0);
                                let mut more_moves = MSG::default();
                                // SAFETY: Checking queued WM_MOUSEMOVE without removing it to coalesce hover repaints.
                                let has_more = unsafe {
                                    PeekMessageW(
                                        &mut more_moves,
                                        Some(hwnd),
                                        WM_MOUSEMOVE,
                                        WM_MOUSEMOVE,
                                        PM_NOREMOVE,
                                    )
                                    .as_bool()
                                };
                                let OverlayState {
                                    engine,
                                    surface,
                                    telemetry,
                                    cursor_ring_enabled,
                                    last_cursor_ring_norm,
                                    ..
                                } = &mut *st;
                                if let Some(surf) = surface.as_mut() {
                                    let mut eng = engine.lock();
                                    if loupe_on {
                                        eng.set_loupe_pos(nx, ny);
                                    }
                                    if halo_on {
                                        let _ = eng.set_cursor_highlight_pos(Some((nx, ny)));
                                    }
                                    if spot_follow {
                                        let _ = eng.set_spotlight_pos(Some((nx, ny)));
                                    }
                                    if *cursor_ring_enabled {
                                        update_cursor_ring_overlay(
                                            surf,
                                            &mut eng,
                                            last_cursor_ring_norm,
                                            true,
                                            Some((nx, ny)),
                                        );
                                    }
                                    if !has_more {
                                        render_surface_and_record(surf, &mut eng, telemetry);
                                    }
                                }
                            }
                            return LRESULT(0);
                        } else {
                            (PointerPhase::Move, MouseCap::None, st.monitor, false)
                        }
                    }
                }
            };

            if panning_now {
                let x = (lparam.0 & 0xFFFF) as i16 as f32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
                let nx = (x / monitor.physical_width() as f32).clamp(0.0, 1.0);
                let ny = (y / monitor.physical_height() as f32).clamp(0.0, 1.0);
                if let Ok(mut st) = rc.try_borrow_mut() {
                    let dx = nx - st.last_pan_norm.0;
                    let dy = ny - st.last_pan_norm.1;
                    st.last_pan_norm = (nx, ny);
                    let OverlayState {
                        engine,
                        surface,
                        telemetry,
                        ..
                    } = &mut *st;
                    let mut eng = engine.lock();
                    let zoom = eng.zoom_scale;
                    let inv = 1.0 / (zoom - 1.0).max(0.01);
                    let next_cx = (eng.zoom_center.0 - dx * inv).clamp(0.0, 1.0);
                    let next_cy = (eng.zoom_center.1 - dy * inv).clamp(0.0, 1.0);
                    eng.set_zoom(zoom, (next_cx, next_cy));
                    if let Some(surf) = surface.as_mut() {
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                }
                return LRESULT(0);
            }

            match cap_op {
                MouseCap::Set => {
                    // SAFETY: Capturing mouse until WM_LBUTTONUP/WM_CAPTURECHANGED with zero borrows held.
                    unsafe {
                        let _ = SetCapture(hwnd);
                    }
                }
                MouseCap::Release => {
                    // SAFETY: Releasing mouse capture on button up with zero borrows held.
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                }
                MouseCap::None => {}
            }
            if !is_overlay_alive(hwnd) {
                return LRESULT(0);
            }

            if matches!(phase, PointerPhase::Down) {
                set_toolbar_hidden_for_draw(hwnd, &rc, true);
                let need_redact_bg = rc.try_borrow().is_ok_and(|st| {
                    let eng = st.engine.lock();
                    eng.active_tool == ToolKind::Redact && eng.frozen_frame.is_none()
                });
                if need_redact_bg {
                    capture_frozen_background_only(hwnd, &rc);
                }
            } else if matches!(phase, PointerPhase::Up) {
                set_toolbar_hidden_for_draw(hwnd, &rc, false);
            }

            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let nx = (x / monitor.physical_width() as f32).clamp(0.0, 1.0);
            let ny = (y / monitor.physical_height() as f32).clamp(0.0, 1.0);
            let ts = qpc_now_us();
            let (shift_held, ctrl_held, alt_held) = modifier_keys_with_alt();
            let coalesce_move = if matches!(phase, PointerPhase::Move) {
                let mut next_msg = MSG::default();
                // SAFETY: Coalescing queued WM_MOUSEMOVE repaints without dropping stroke points.
                unsafe {
                    PeekMessageW(
                        &mut next_msg,
                        Some(hwnd),
                        WM_MOUSEMOVE,
                        WM_MOUSEMOVE,
                        PM_NOREMOVE,
                    )
                    .as_bool()
                }
            } else {
                false
            };

            let (enter_text, has_animations) = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                st.last_mouse_norm = (nx, ny);
                let ring_enabled = st.cursor_ring_enabled;
                let eff_profile = match st.perf_profile {
                    PerformanceProfile::Auto => st.recommended_profile,
                    explicit => explicit,
                };
                let mon_hz = st.monitor.refresh_rate_hz;
                let tgt_fps = st.target_fps;
                let locale = st.locale;
                let OverlayState {
                    engine,
                    surface,
                    telemetry,
                    last_present_qpc_us,
                    pacing_flush_pending,
                    coalesced_moves,
                    last_cursor_ring_norm,
                    ..
                } = &mut *st;
                let mut eng = engine.lock();
                if eng.cursor_highlight.enabled {
                    let _ = eng.set_cursor_highlight_pos(Some((nx, ny)));
                }
                if matches!(phase, PointerPhase::Down) && eng.keycast_config.show_mouse_clicks {
                    eng.push_keycap(tr(locale, UiKey::KeyCastClick), "", ts);
                }
                eng.handle_pointer_with_all_mods(
                    PointerSource::Mouse,
                    PenButton::Primary,
                    phase,
                    PointSample::new(nx, ny, 0.5, ts),
                    shift_held,
                    ctrl_held,
                    alt_held,
                );
                if let Some(surf) = surface.as_mut() {
                    if ring_enabled {
                        update_cursor_ring_overlay(
                            surf,
                            &mut eng,
                            last_cursor_ring_norm,
                            true,
                            Some((nx, ny)),
                        );
                    }
                    if !coalesce_move {
                        render_surface_paced(
                            hwnd,
                            surf,
                            &mut eng,
                            telemetry,
                            last_present_qpc_us,
                            pacing_flush_pending,
                            coalesced_moves,
                            tgt_fps,
                            mon_hz,
                            eff_profile,
                            matches!(phase, PointerPhase::Move),
                        );
                    }
                }
                let enter = eng.active_text_session().is_some();
                (enter, eng.has_active_animations())
            };
            if enter_text && is_overlay_alive(hwnd) {
                enter_text_focus_mode_rc(hwnd, &rc);
            }
            if is_overlay_alive(hwnd) {
                sync_animation_timer(hwnd, &rc, has_animations);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let (_, ctrl_held) = modifier_keys_held();
            let screen_x = (lparam.0 & 0xFFFF) as i16 as i32;
            let screen_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT {
                x: screen_x,
                y: screen_y,
            };
            // SAFETY: Converting wheel screen coordinates to overlay client coordinates.
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            let (changed, has_animations, tb_opt) = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let nx = (pt.x as f32 / st.monitor.physical_width() as f32).clamp(0.0, 1.0);
                let ny = (pt.y as f32 / st.monitor.physical_height() as f32).clamp(0.0, 1.0);
                let tb = st.toolbar.clone();
                let cursor_ring_enabled = st.cursor_ring_enabled;
                let locale = st.locale;
                let OverlayState {
                    engine,
                    surface,
                    telemetry,
                    last_cursor_ring_norm,
                    ..
                } = &mut *st;
                let mut eng = engine.lock();
                let (changed, persist) = if eng.doc.mode == BoardMode::FrozenScreen
                    || eng.zoom_scale > 1.05
                    || ctrl_held
                {
                    let factor = if delta > 0 { 1.15 } else { 1.0 / 1.15 };
                    let next = (eng.zoom_scale * factor).clamp(1.0, 8.0);
                    capink_core::session::zoom_toward_cursor(&mut eng, next, (nx, ny));
                    if let Some(surf) = surface.as_mut() {
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                    (true, false)
                } else if delta != 0 && eng.overlay_visible && !eng.click_through {
                    if eng.keycast_config.show_mouse_clicks {
                        let label = tr(
                            locale,
                            if delta > 0 {
                                UiKey::KeyCastWheelUp
                            } else {
                                UiKey::KeyCastWheelDown
                            },
                        );
                        eng.push_keycap(label, "", qpc_now_us());
                    }
                    if eng.loupe_enabled() {
                        let step = if delta > 0 { 0.25 } else { -0.25 };
                        eng.adjust_loupe_scale(step);
                    } else {
                        let step = if delta > 0 { 1.0 } else { -1.0 };
                        capink_core::adjust_active_tool_width(&mut eng, step);
                        let hud_key = if delta > 0 {
                            UiKey::HudWidthIncreased
                        } else {
                            UiKey::HudWidthDecreased
                        };
                        eng.push_action_hud(tr(locale, hud_key), qpc_now_us());
                    }
                    if let Some(surf) = surface.as_mut() {
                        if cursor_ring_enabled {
                            update_cursor_ring_overlay(
                                surf,
                                &mut eng,
                                last_cursor_ring_norm,
                                true,
                                Some((nx, ny)),
                            );
                        }
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                    (true, true)
                } else {
                    (false, false)
                };
                let anims = eng.has_active_animations();
                drop(eng);
                (changed, (anims, persist), tb)
            };
            if changed {
                if has_animations.1 {
                    schedule_persist_overlay_settings(hwnd, &rc);
                }
                if is_overlay_alive(hwnd) {
                    sync_animation_timer(hwnd, &rc, has_animations.0);
                }
                if let Some(tb) = tb_opt.as_ref() {
                    // SAFETY: Updating toolbar state after wheel zoom or width change.
                    unsafe {
                        let _ = InvalidateRect(Some(tb.hwnd), None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let code_unit = (wparam.0 & 0xFFFF) as u16;
            if let Ok(mut st) = rc.try_borrow_mut()
                && let Some(ch) = decode_utf16_wm_char(code_unit, &mut st.pending_high_surrogate)
                && !ch.is_control()
            {
                let OverlayState {
                    engine,
                    surface,
                    telemetry,
                    ..
                } = &mut *st;
                let mut eng = engine.lock();
                if eng.active_text_session().is_some() {
                    eng.text_insert_char(ch);
                    if let Some(surf) = surface.as_mut() {
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = (wparam.0 & 0xFFFF) as u16;
            let (_shift_held, ctrl_held) = modifier_keys_held();
            if ctrl_held && vk == u16::from(b'V') {
                let anims = if let Some(clip) = read_clipboard_unicode_text()
                    && let Ok(mut st) = rc.try_borrow_mut()
                {
                    let OverlayState {
                        engine,
                        surface,
                        telemetry,
                        ..
                    } = &mut *st;
                    let mut eng = engine.lock();
                    if eng.active_text_session().is_some() {
                        eng.text_insert_str(&clip);
                        eng.push_keycap("Ctrl+V", "", qpc_now_us());
                        if let Some(surf) = surface.as_mut() {
                            render_surface_and_record(surf, &mut eng, telemetry);
                        }
                    }
                    eng.has_active_animations()
                } else {
                    false
                };
                if anims && is_overlay_alive(hwnd) {
                    sync_animation_timer(hwnd, &rc, true);
                }
                return LRESULT(0);
            }
            let (should_exit_text, should_persist, has_animations) = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                let locale = st.locale;
                let OverlayState {
                    engine,
                    surface,
                    telemetry,
                    ..
                } = &mut *st;
                let mut should_exit = false;
                let mut persist = false;
                let mut eng = engine.lock();
                if eng.active_text_session().is_some() {
                    let key_now_us = qpc_now_us();
                    if vk == VK_BACK.0 {
                        if ctrl_held {
                            eng.text_delete_word_backward();
                            eng.push_keycap("Ctrl+Backspace", "", key_now_us);
                        } else {
                            eng.text_backspace();
                            eng.push_keycap("Backspace", "", key_now_us);
                        }
                    } else if vk == VK_DELETE.0 {
                        eng.text_delete_forward();
                        eng.push_keycap("Del", "", key_now_us);
                    } else if vk == VK_LEFT.0 {
                        eng.text_move_left();
                        eng.push_keycap("Left", "", key_now_us);
                    } else if vk == VK_RIGHT.0 {
                        eng.text_move_right();
                        eng.push_keycap("Right", "", key_now_us);
                    } else if vk == VK_UP.0 {
                        if ctrl_held {
                            let next = (eng.text_font_size_dip() + 2.0).clamp(8.0, 128.0);
                            eng.set_text_font_size_dip(next);
                            eng.push_keycap("Ctrl+Up", "", key_now_us);
                            persist = true;
                        } else {
                            eng.text_move_up();
                            eng.push_keycap("Up", "", key_now_us);
                        }
                    } else if vk == VK_DOWN.0 {
                        if ctrl_held {
                            let next = (eng.text_font_size_dip() - 2.0).clamp(8.0, 128.0);
                            eng.set_text_font_size_dip(next);
                            eng.push_keycap("Ctrl+Down", "", key_now_us);
                            persist = true;
                        } else {
                            eng.text_move_down();
                            eng.push_keycap("Down", "", key_now_us);
                        }
                    } else if vk == VK_HOME.0 {
                        eng.text_move_home();
                        eng.push_keycap("Home", "", key_now_us);
                    } else if vk == VK_END.0 {
                        eng.text_move_end();
                        eng.push_keycap("End", "", key_now_us);
                    } else if ctrl_held && vk == u16::from(b'B') {
                        let on = eng.toggle_text_bold();
                        let label = tr(
                            locale,
                            if on {
                                UiKey::HudTextBoldOn
                            } else {
                                UiKey::HudTextBoldOff
                            },
                        );
                        let now_us = qpc_now_us();
                        eng.push_action_hud(label, now_us);
                        eng.push_keycap("Ctrl+B", label, now_us);
                        persist = true;
                    } else if ctrl_held && vk == u16::from(b'I') {
                        let on = eng.toggle_text_italic();
                        let label = tr(
                            locale,
                            if on {
                                UiKey::HudTextItalicOn
                            } else {
                                UiKey::HudTextItalicOff
                            },
                        );
                        let now_us = qpc_now_us();
                        eng.push_action_hud(label, now_us);
                        eng.push_keycap("Ctrl+I", label, now_us);
                        persist = true;
                    } else if ctrl_held && vk == u16::from(b'F') {
                        let font = eng.cycle_text_font();
                        let now_us = qpc_now_us();
                        eng.push_action_hud(font, now_us);
                        eng.push_keycap("Ctrl+F", font, now_us);
                        persist = true;
                    } else if ctrl_held && vk == u16::from(b'K') {
                        let on = eng.toggle_text_background_pill();
                        let label = tr(
                            locale,
                            if on {
                                UiKey::HudTextBackdropOn
                            } else {
                                UiKey::HudTextBackdropOff
                            },
                        );
                        let now_us = qpc_now_us();
                        eng.push_action_hud(label, now_us);
                        eng.push_keycap("Ctrl+K", label, now_us);
                        persist = true;
                    } else if vk == VK_RETURN.0 {
                        let (shift_held, ctrl_ret) = modifier_keys_held();
                        if shift_held || ctrl_ret {
                            eng.text_newline();
                            eng.push_keycap(
                                if ctrl_ret {
                                    "Ctrl+Enter"
                                } else {
                                    "Shift+Enter"
                                },
                                "",
                                key_now_us,
                            );
                        } else {
                            let _ = eng.commit_text_edit();
                            eng.push_keycap("Enter", "", key_now_us);
                            should_exit = true;
                        }
                    } else if vk == VK_ESCAPE.0 {
                        eng.cancel_text_edit();
                        eng.push_keycap("Esc", "", key_now_us);
                        should_exit = true;
                    }
                    if let Some(surf) = surface.as_mut() {
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                } else if eng.overlay_visible
                    && !eng.click_through
                    && eng.keycast_config.enabled
                    && let Some(keys) = format_wm_keydown_keycast(vk, lparam)
                {
                    eng.push_keycap(&keys, "", qpc_now_us());
                    if let Some(surf) = surface.as_mut() {
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                }
                (should_exit, persist, eng.has_active_animations())
            };
            if should_persist && is_overlay_alive(hwnd) {
                schedule_persist_overlay_settings(hwnd, &rc);
            }
            if should_exit_text && is_overlay_alive(hwnd) {
                exit_text_focus_mode_rc(hwnd, &rc);
            }
            if is_overlay_alive(hwnd) {
                sync_animation_timer(hwnd, &rc, has_animations);
            }
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            let active = rc.try_borrow().is_ok_and(|st| st.text_focus_active);
            if active {
                if let Ok(mut st) = rc.try_borrow_mut() {
                    let OverlayState {
                        engine,
                        surface,
                        telemetry,
                        ..
                    } = &mut *st;
                    let mut eng = engine.lock();
                    if eng.active_text_session().is_some() {
                        let _ = eng.commit_text_edit();
                    }
                    if let Some(surf) = surface.as_mut() {
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                }
                if is_overlay_alive(hwnd) {
                    exit_text_focus_mode_rc(hwnd, &rc);
                }
            }
            LRESULT(0)
        }
        WM_SIZE => {
            let w = (lparam.0 & 0xFFFF) as u32;
            let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
            if w > 0
                && h > 0
                && let Ok(mut st) = rc.try_borrow_mut()
                && st.surface_dims != (w, h)
            {
                let dpi_scale = st.monitor.dpi_scale;
                let OverlayState {
                    engine,
                    surface,
                    surface_dims,
                    telemetry,
                    ..
                } = &mut *st;
                let mut eng = engine.lock();
                eng.mark_all_dirty();
                if let Some(surf) = surface.as_mut() {
                    apply_overlay_resize(surf, surface_dims, w, h, dpi_scale);
                    render_surface_and_record(surf, &mut eng, telemetry);
                }
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            if lparam.0 == 0 || rc.try_borrow().is_ok_and(|st| st.suppress_dpi_reentry) {
                return LRESULT(0);
            }
            let new_dpi = ((wparam.0 & 0xFFFF) as u32).max(96) as f32 / 96.0;
            // SAFETY: `lparam` is non-null and points to Windows-suggested RECT for the new DPI.
            let suggested = unsafe { *(lparam.0 as *const RECT) };

            let (mon_id, prev_hz, prev_monitor) = rc
                .try_borrow()
                .map_or((capink_core::MonitorId(1), 60u16, None), |st| {
                    (st.monitor.id, st.monitor.refresh_rate_hz, Some(st.monitor))
                });
            let enumerated = enumerate_monitors();
            let probed_hz = enumerated
                .iter()
                .find(|m| m.id == mon_id)
                .map_or(prev_hz, |m| m.refresh_rate_hz);
            // Under Per-Monitor-V2 the suggested RECT is scaled by
            // new_dpi/old_dpi; it is not the monitor's physical geometry
            // (#195). Resolve real geometry from enumeration (falling back
            // to the previously resolved monitor, and only then to the
            // suggested RECT) and take only the new scale from this message.
            let real = enumerated
                .iter()
                .find(|m| m.id == mon_id)
                .copied()
                .or(prev_monitor);
            let (phys_x, phys_y, phys_w, phys_h) = match real {
                Some(m) => (m.phys_x, m.phys_y, m.physical_width(), m.physical_height()),
                None => (
                    suggested.left,
                    suggested.top,
                    suggested.right.saturating_sub(suggested.left).max(1) as u32,
                    suggested.bottom.saturating_sub(suggested.top).max(1) as u32,
                ),
            };
            let dip_x = ((phys_x as f32) / new_dpi).round() as i32;
            let dip_y = ((phys_y as f32) / new_dpi).round() as i32;
            let dip_w = ((phys_w as f32) / new_dpi).round().max(1.0) as u32;
            let dip_h = ((phys_h as f32) / new_dpi).round().max(1.0) as u32;

            let mut resolved_pos: Option<(i32, i32, u32, u32)> = None;
            if let Ok(mut updated) = MonitorRect::with_physical_bounds(
                mon_id, dip_x, dip_y, dip_w, dip_h, phys_x, phys_y, phys_w, phys_h, new_dpi,
            ) {
                updated = updated.with_refresh_rate_hz(probed_hz).unwrap_or(updated);
                resolved_pos = Some((
                    updated.phys_x,
                    updated.phys_y,
                    updated.physical_width(),
                    updated.physical_height(),
                ));
                let (tb_opt, wt_opt) = if let Ok(mut st) = rc.try_borrow_mut() {
                    if !enumerated.is_empty() {
                        st.monitors = enumerated;
                    }
                    st.monitor = updated;
                    let eff_profile = match st.perf_profile {
                        PerformanceProfile::Auto => st.recommended_profile,
                        explicit => explicit,
                    };
                    let eff_fps = resolve_effective_target_fps(
                        updated.refresh_rate_hz,
                        st.target_fps,
                        eff_profile,
                    );
                    let budget_us = frame_budget_us_for_fps(eff_fps);
                    let OverlayState {
                        engine,
                        surface,
                        surface_dims,
                        telemetry,
                        wintab,
                        toolbar,
                        ..
                    } = &mut *st;
                    telemetry.set_drop_budget_us(budget_us);
                    {
                        let mut eng = engine.lock();
                        eng.set_monitor(updated);
                        eng.set_target_frame_budget_us(budget_us);
                        eng.mark_all_dirty();
                        if let Some(surf) = surface.as_mut() {
                            apply_overlay_resize(surf, surface_dims, phys_w, phys_h, new_dpi);
                            render_surface_and_record(surf, &mut eng, telemetry);
                        }
                    }
                    (toolbar.clone(), wintab.take())
                } else {
                    (None, None)
                };
                if let Some(mut wt) = wt_opt {
                    wt.update_output_rect(updated);
                    if is_overlay_alive(hwnd)
                        && let Ok(mut st) = rc.try_borrow_mut()
                        && st.wintab.is_none()
                    {
                        st.wintab = Some(wt);
                    }
                }
                if is_overlay_alive(hwnd)
                    && let Some(tb) = tb_opt.as_ref()
                {
                    tb.reposition_to_monitor(updated);
                }
                if is_overlay_alive(hwnd)
                    && let Ok(mut st) = rc.try_borrow_mut()
                    && let Some(cam) = st.camera_window.as_mut()
                {
                    cam.reposition_to_monitor(updated);
                }
            }
            if is_overlay_alive(hwnd) {
                let (pos_x, pos_y, pos_w, pos_h) =
                    resolved_pos.unwrap_or((suggested.left, suggested.top, phys_w, phys_h));
                if let Ok(mut st) = rc.try_borrow_mut() {
                    st.suppress_dpi_reentry = true;
                }
                // SAFETY: Repositions overlay window without activation or holding any borrow.
                unsafe {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        pos_x,
                        pos_y,
                        pos_w as i32,
                        pos_h as i32,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                if is_overlay_alive(hwnd)
                    && let Ok(mut st) = rc.try_borrow_mut()
                {
                    st.suppress_dpi_reentry = false;
                }
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            let mons = enumerate_monitors();
            let (updated, tb_opt, wt_opt) = {
                let Ok(mut st) = rc.try_borrow_mut() else {
                    return LRESULT(0);
                };
                if !mons.is_empty() {
                    st.monitors = mons;
                }
                let (resolved_idx, updated) =
                    resolve_target_monitor(&st.monitors, st.monitor_target);
                st.active_monitor_idx = resolved_idx;
                // Topology change mid-gesture: drop pointer state before
                // the geometry jump; capture is released below, outside
                // the borrow, and the engine cancels its interaction in
                // set_monitor (#201).
                st.mouse_down = false;
                st.panning = false;
                st.active_pen_contact = None;
                st.pacing_flush_pending = false;
                st.coalesced_moves = 0;
                st.monitor = updated;
                let phys_w = updated.physical_width();
                let phys_h = updated.physical_height();
                let eff_profile = match st.perf_profile {
                    PerformanceProfile::Auto => st.recommended_profile,
                    explicit => explicit,
                };
                let eff_fps = resolve_effective_target_fps(
                    updated.refresh_rate_hz,
                    st.target_fps,
                    eff_profile,
                );
                let budget_us = frame_budget_us_for_fps(eff_fps);
                let OverlayState {
                    engine,
                    surface,
                    surface_dims,
                    telemetry,
                    ..
                } = &mut *st;
                telemetry.set_drop_budget_us(budget_us);
                {
                    let mut eng = engine.lock();
                    eng.set_monitor(updated);
                    eng.set_target_frame_budget_us(budget_us);
                    eng.mark_all_dirty();
                    if let Some(surf) = surface.as_mut() {
                        apply_overlay_resize(surf, surface_dims, phys_w, phys_h, updated.dpi_scale);
                        render_surface_and_record(surf, &mut eng, telemetry);
                    }
                }
                (updated, st.toolbar.clone(), st.wintab.take())
            };
            if let Some(mut wt) = wt_opt {
                wt.update_output_rect(updated);
                if is_overlay_alive(hwnd)
                    && let Ok(mut st) = rc.try_borrow_mut()
                    && st.wintab.is_none()
                {
                    st.wintab = Some(wt);
                }
            }
            if !is_overlay_alive(hwnd) {
                return LRESULT(0);
            }
            if let Some(tb) = tb_opt.as_ref() {
                tb.reposition_to_monitor(updated);
            }
            if is_overlay_alive(hwnd)
                && let Ok(mut st) = rc.try_borrow_mut()
                && let Some(cam) = st.camera_window.as_mut()
            {
                cam.reposition_to_monitor(updated);
            }
            let phys_w = updated.physical_width();
            let phys_h = updated.physical_height();
            if let Ok(mut st) = rc.try_borrow_mut() {
                st.suppress_dpi_reentry = true;
            }
            // SAFETY: Releasing any pointer capture held across the topology
            // change so the gesture cannot continue against stale geometry
            // (#201). Windows does not guarantee WM_CAPTURECHANGED here.
            unsafe {
                let _ = ReleaseCapture();
            }
            // SAFETY: Updating overlay bounds to match new display geometry with zero borrows held.
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    updated.phys_x,
                    updated.phys_y,
                    phys_w as i32,
                    phys_h as i32,
                    SWP_NOACTIVATE,
                );
            }
            if is_overlay_alive(hwnd)
                && let Ok(mut st) = rc.try_borrow_mut()
            {
                st.suppress_dpi_reentry = false;
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            clear_overlay_hwnd_if_current(hwnd);
            let (
                was_timer,
                was_halo_timer,
                flush_cfg,
                was_pacing,
                settings_hwnd_opt,
                cam_window_opt,
            ) = if let Ok(mut st) = rc.try_borrow_mut() {
                unregister_all_hotkeys(hwnd, &mut st.hotkey_actions);
                st.visible_hotkeys_registered = false;
                st.canvas_hotkeys_registered = false;
                st.escape_hotkey_registered = false;
                st.settings_open = false;
                let sw = st.settings_window.take().map(|h| h.hwnd);
                let timer = st.timer_active;
                st.timer_active = false;
                let halo_timer = st.cursor_halo_timer_active;
                st.cursor_halo_timer_active = false;
                let pending = st.config_persist_pending;
                st.config_persist_pending = false;
                let pacing = st.pacing_flush_pending;
                st.pacing_flush_pending = false;
                let cam = st.camera_window.take();
                (timer, halo_timer, pending, pacing, sw, cam)
            } else {
                (false, false, false, false, None, None)
            };
            drop(cam_window_opt);
            if let Some(sw) = settings_hwnd_opt {
                // SAFETY: Closing child/owned Settings window on overlay teardown.
                unsafe {
                    if IsWindow(Some(sw)).as_bool() {
                        let _ = DestroyWindow(sw);
                    }
                }
            }
            // SAFETY: Stopping config debounce and pacing timers on window teardown.
            unsafe {
                let _ = KillTimer(Some(hwnd), CONFIG_PERSIST_TIMER_ID);
                if was_pacing {
                    let _ = KillTimer(Some(hwnd), PACING_FLUSH_TIMER_ID);
                }
                if was_halo_timer {
                    let _ = KillTimer(Some(hwnd), CURSOR_HALO_TIMER_ID);
                }
            }
            if flush_cfg {
                persist_overlay_settings(&rc);
            }
            // Drain queued async config writes before quitting so the last
            // saves are not lost with the process (#190).
            AppConfig::flush_pending_config_updates();
            if was_timer {
                // SAFETY: Killing active animation timer prior to window destruction.
                unsafe {
                    let _ = KillTimer(Some(hwnd), ANIMATION_TIMER_ID);
                }
            }
            // SAFETY: Terminating overlay message loop cleanly.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: Forwarding unhandled window messages to default Win32 proc.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Resolves the User Manual PDF path next to the executable (bundled download/install),
/// refusing symlinks/reparse points, or falls back to the hosted copy on `https://capink.pro/`.
pub(crate) fn resolve_user_manual_target(exe_dir: Option<&Path>) -> String {
    if let Some(dir) = exe_dir {
        let sibling = dir.join("CapInk-User-Manual.pdf");
        if std::fs::symlink_metadata(&sibling).is_ok_and(|m| m.is_file()) {
            return sibling.to_string_lossy().into_owned();
        }
        let repo_rel = dir.join("docs").join("CapInk-User-Manual.pdf");
        if std::fs::symlink_metadata(&repo_rel).is_ok_and(|m| m.is_file()) {
            return repo_rel.to_string_lossy().into_owned();
        }
    }
    "https://capink.pro/CapInk-User-Manual.pdf".to_owned()
}

fn open_user_manual_target(target: &str) {
    if target.contains('\0') {
        return;
    }
    let is_trusted_https = target == "https://capink.pro/CapInk-User-Manual.pdf";
    let (clean_target, work_dir): (String, Option<String>) = if is_trusted_https {
        (target.to_owned(), None)
    } else {
        let p = Path::new(target);
        let is_pdf = p
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
        let not_unc = !target.starts_with(r"\\");
        if !p.is_absolute()
            || !not_unc
            || !is_pdf
            || !std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file())
        {
            return;
        }
        let wd = p
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .map(|d| d.to_string_lossy().into_owned());
        (target.to_owned(), wd)
    };

    let target_w: Vec<u16> = clean_target
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let work_w: Option<Vec<u16>> = work_dir
        .as_deref()
        .map(|d| d.encode_utf16().chain(std::iter::once(0)).collect());
    let work_pcw = work_w
        .as_deref()
        .map(|w| PCWSTR(w.as_ptr()))
        .unwrap_or(PCWSTR::null());
    // SAFETY: Opening validated local absolute `.pdf` manual or pinned `https://capink.pro/` URL via `ShellExecuteW`.
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target_w.as_ptr()),
            None,
            work_pcw,
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use capink_core::{
        EngineConfig, HotkeysConfig, InputConfig, KeyboardLayout, Modifiers, MonitorId,
        PerformanceConfig, ToolbarConfig,
    };
    use std::collections::HashSet;
    use std::sync::atomic::AtomicU64;
    use std::time::Duration;
    use windows::Win32::UI::WindowsAndMessaging::{PM_REMOVE, PeekMessageW};

    use super::super::WIN32_HWND_TEST_LOCK as OVERLAY_TEST_LOCK;
    static TEST_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

    unsafe fn drain_thread_messages() {
        let mut msg = MSG::default();
        // SAFETY: Draining queued Win32 messages (including WM_QUIT from WM_DESTROY) on the test thread.
        unsafe { while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {} }
    }

    struct TestOverlayGuard {
        hwnd: HWND,
        temp_dirs: Vec<PathBuf>,
    }

    impl Drop for TestOverlayGuard {
        fn drop(&mut self) {
            if !self.hwnd.0.is_null() {
                // SAFETY: Destroying hidden test overlay HWND and draining thread messages on every exit path.
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                    drain_thread_messages();
                }
            }
            clear_overlay_hwnd_if_current(self.hwnd);
            for dir in &self.temp_dirs {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
    }

    fn make_test_temp_dir(tag: &str) -> PathBuf {
        let seq = TEST_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "capink_ov_test_{tag}_{}_{nonce}_{seq}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[inline]
    fn make_xy_lparam(x: i16, y: i16) -> LPARAM {
        LPARAM((((y as u16 as usize) << 16) | (x as u16 as usize)) as isize)
    }

    // Every overlay window (re)writes the process-wide OVERLAY_HWND, so creating one without
    // holding OVERLAY_TEST_LOCK races the event-loop e2e test. Requiring the guard as a
    // parameter turns a missing lock into a compile error instead of an intermittent failure.
    fn create_hidden_test_overlay(
        _lock_proof: &parking_lot::MutexGuard<'_, ()>,
        export_dir: Option<PathBuf>,
    ) -> (
        HWND,
        Rc<RefCell<OverlayState>>,
        Arc<Mutex<CapInkEngine>>,
        TestOverlayGuard,
    ) {
        // SAFETY: Clearing any stale queued messages before creating a hidden overlay window.
        unsafe {
            drain_thread_messages();
        }
        let monitor =
            MonitorRect::with_physical_origin(MonitorId(1), 0, 0, 0, 0, 320, 180, 1.0).unwrap();
        let engine = Arc::new(Mutex::new(CapInkEngine::new(
            monitor,
            EngineConfig::default(),
        )));
        let palette = ColorRgba::default_palette().to_vec();

        let mut init_state = Some(Rc::new(RefCell::new(OverlayState {
            engine: Arc::clone(&engine),
            monitors: vec![monitor],
            active_monitor_idx: 0,
            monitor,
            surface: None,
            surface_dims: (monitor.physical_width(), monitor.physical_height()),
            renderer_backend: RendererBackend::Software,
            mouse_down: false,
            panning: false,
            last_mouse_norm: (0.5, 0.5),
            last_pan_norm: (0.5, 0.5),
            tracking_mouse_leave: false,
            active_pen_contact: None,
            decoded_scratch: Vec::with_capacity(16),
            hist_scratch: Vec::with_capacity(16),
            pending_high_surrogate: None,
            toolbar: None,
            toolbar_visible: false,
            auto_hide_while_drawing: false,
            toolbar_hidden_for_draw: false,
            cursor_ring_enabled: false,
            click_ripples_enabled: false,
            presenter_hud_enabled: false,
            autostart: false,
            inflight_export: Arc::new(AtomicBool::new(false)),
            tray: None,
            wintab: None,
            tablet_backend: TabletBackend::WindowsInk,
            last_wintab_packet_us: 0,
            palette,
            hotkey_profile: None,
            hotkey_actions: BTreeMap::new(),
            visible_hotkeys_registered: false,
            canvas_hotkeys_registered: false,
            escape_hotkey_registered: false,
            hotkey_conflicts: Vec::new(),
            timer_active: false,
            timer_interval_ms: 0,
            last_present_qpc_us: 0,
            pacing_flush_pending: false,
            coalesced_moves: 0,
            last_cursor_ring_norm: None,
            text_focus_active: false,
            last_effective_click_through: false,
            last_overlay_visible: true,
            last_toolbar_excluded: true,
            app_icon: None,
            config_path: None,
            export_dir_override: export_dir.clone(),
            telemetry: TelemetryRing::new(64, 16_000),
            monitor_target: MonitorTargetMode::SpecificMonitor { index: 0 },
            theme: ToolbarTheme::Dark,
            language: LanguageSetting::En,
            locale: Locale::En,
            motion_pref: MotionPreference::System,
            high_contrast: false,
            perf_profile: PerformanceProfile::Auto,
            recommended_profile: PerformanceProfile::Balanced,
            target_fps: 0,
            prefer_high_perf_gpu: false,
            debouncer: ActionDebouncer::new(0),
            action_debounce_ms: 0,
            account_badge: capink_core::AccountLicenseBadge::OssManual,
            config_persist_pending: false,
            settings_window: None,
            settings_pending_apply: Arc::new(Mutex::new(None)),
            settings_open: false,
            suppress_dpi_reentry: false,
            camera_window: None,
            cursor_halo_timer_active: false,
        })));

        // SAFETY: Creating hidden WS_EX_NOREDIRECTIONBITMAP overlay HWND without WS_VISIBLE.
        let hwnd = unsafe {
            let hinstance = GetModuleHandleW(None).unwrap();
            let class_name = w!("CapInkOverlayWindow");
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(overlay_wnd_proc),
                hInstance: hinstance.into(),
                hIcon: LoadIconW(
                    Some(hinstance.into()),
                    PCWSTR(std::ptr::without_provenance(1)),
                )
                .unwrap_or_default(),
                hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name,
                w!("CapInk Hidden Test Overlay"),
                WS_POPUP,
                0,
                0,
                320,
                180,
                None,
                None,
                Some(hinstance.into()),
                Some((&mut init_state as *mut Option<Rc<RefCell<OverlayState>>>).cast()),
            )
            .expect("CreateWindowExW should create hidden test overlay")
        };
        apply_cloaked(hwnd, true);
        let guard = TestOverlayGuard {
            hwnd,
            temp_dirs: export_dir.into_iter().collect(),
        };
        // SAFETY: Reading `GWLP_USERDATA` Rc created by `WM_CREATE` on the same UI thread.
        let rc = unsafe { clone_overlay_rc(hwnd) }.expect("WM_CREATE must initialize OverlayState");
        (hwnd, rc, engine, guard)
    }

    #[test]
    fn keycode_to_vk_maps_all_54_variants_to_distinct_win32_vks() {
        let mut seen_vks = HashSet::new();
        for &key in KeyCode::ALL {
            let vk = keycode_to_vk(key);
            assert_ne!(vk, 0, "unexpected zero VK for {key:?}");
            assert!(seen_vks.insert(vk), "duplicate VK {vk:#x} for {key:?}");
        }
        assert_eq!(seen_vks.len(), KeyCode::ALL.len());
        assert_eq!(keycode_to_vk(KeyCode::F8), u32::from(VK_F8.0));
        assert_eq!(keycode_to_vk(KeyCode::Escape), u32::from(VK_ESCAPE.0));
    }

    #[test]
    fn binding_to_win32_mods_produces_unique_combos_across_us_and_latam_profiles() {
        let m_all = binding_to_win32_mods(HotkeyBinding::new(
            Modifiers {
                ctrl: true,
                shift: true,
                alt: false,
                meta: true,
                right_alt_gr: true,
            },
            KeyCode::A,
        ));
        assert_eq!(
            m_all,
            MOD_NOREPEAT | MOD_CONTROL | MOD_SHIFT | MOD_ALT | MOD_WIN
        );

        for layout in [KeyboardLayout::UsAnsi, KeyboardLayout::LatamEs] {
            let profile = HotkeyProfile::default_for(layout);
            assert!(!profile.bindings.is_empty());
            let mut pairs = HashSet::new();
            for (action, binding) in &profile.bindings {
                let mods = binding_to_win32_mods_for_action(*action, *binding);
                if matches!(action, Action::IncreaseWidth | Action::DecreaseWidth) {
                    assert_eq!(mods.0 & MOD_NOREPEAT.0, 0);
                } else {
                    assert!((mods.0 & MOD_NOREPEAT.0) != 0);
                }
                let vk = keycode_to_vk(binding.key);
                assert!(
                    pairs.insert((mods.0, vk)),
                    "duplicate Win32 hotkey ({:?}, {vk:#x}) in {layout:?} for {action:?}",
                    mods
                );
            }
        }
    }

    #[test]
    fn toolbar_origin_covers_all_positions_narrow_monitor_negative_origin_and_dpi() {
        // Negative origin + 150% DPI (1920x1080 DIP -> 2880x1620 phys)
        let m150 = MonitorRect::with_physical_origin(
            MonitorId(2),
            -1280,
            -720,
            -1920,
            -1080,
            1920,
            1080,
            1.5,
        )
        .unwrap();
        let pw = m150.physical_width() as i32;
        let ph = m150.physical_height() as i32;
        for pos in [
            ToolbarPosition::TopLeft,
            ToolbarPosition::TopCenter,
            ToolbarPosition::TopRight,
            ToolbarPosition::BottomLeft,
            ToolbarPosition::BottomCenter,
            ToolbarPosition::BottomRight,
            ToolbarPosition::Custom {
                x_norm: 0.75,
                y_norm: 0.25,
            },
        ] {
            let (x, y) = compute_toolbar_origin(m150, pos);
            assert!(
                x >= m150.phys_x && x < m150.phys_x + pw,
                "x={x} out of monitor bounds for {pos:?}"
            );
            assert!(
                y >= m150.phys_y && y < m150.phys_y + ph,
                "y={y} out of monitor bounds for {pos:?}"
            );
        }

        // 200% DPI top-left margin scales to 48px
        let m200 =
            MonitorRect::with_physical_origin(MonitorId(1), 0, 0, 0, 0, 1920, 1080, 2.0).unwrap();
        assert_eq!(
            compute_toolbar_origin(m200, ToolbarPosition::TopLeft),
            (48, 48)
        );

        // Narrow monitor (400px wide at 100% DPI): TopRight / BottomRight / Custom stay non-negative
        let narrow =
            MonitorRect::with_physical_origin(MonitorId(3), 0, 0, 0, 0, 400, 300, 1.0).unwrap();
        for pos in [
            ToolbarPosition::TopRight,
            ToolbarPosition::BottomRight,
            ToolbarPosition::Custom {
                x_norm: 2.0,
                y_norm: 2.0,
            },
        ] {
            let (nx, ny) = compute_toolbar_origin(narrow, pos);
            assert!((0..400).contains(&nx));
            assert!((0..300).contains(&ny));
        }
    }

    #[test]
    fn overlay_hwnd_global_starts_zero_and_notify_helpers_are_safe_noops_when_inactive() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        assert_eq!(OVERLAY_HWND.load(Ordering::Acquire), 0);
        notify_overlay_wakeup();
        assert!(!notify_overlay_exec_action(EXEC_ACTION_TOGGLE_FREEZE_ZOOM));
        assert_eq!(OVERLAY_HWND.load(Ordering::Acquire), 0);
    }

    #[test]
    fn shell_global_hotkeys_and_canvas_hotkeys_are_partitioned_cleanly() {
        // Tier 1: AlwaysGlobal
        assert!(is_shell_global_hotkey(Action::ToggleOverlay));
        assert_eq!(
            Action::ToggleOverlay.hotkey_scope(),
            HotkeyScope::AlwaysGlobal
        );

        // Tier 2: WhenOverlayVisible
        for act in [
            Action::ToggleClickThrough,
            Action::ToggleToolbarCaptureVisibility,
            Action::ToggleFreezeZoom,
        ] {
            assert!(!is_shell_global_hotkey(act));
            assert_eq!(act.hotkey_scope(), HotkeyScope::WhenOverlayVisible);
        }

        // Tier 3: WhenCanvasInteractive
        for act in [
            Action::ScreenshotClipboard,
            Action::ExportPdf,
            Action::Undo,
            Action::Redo,
            Action::ClearBoard,
            Action::SelectTool(ToolKind::Pen),
            Action::CycleColor,
            Action::NextPage,
            Action::PrevPage,
            Action::IncreaseWidth,
            Action::DecreaseWidth,
        ] {
            assert!(!is_shell_global_hotkey(act));
            assert_eq!(act.hotkey_scope(), HotkeyScope::WhenCanvasInteractive);
        }
    }

    #[test]
    fn utf16_surrogate_pairs_and_export_filenames_decode_cleanly() {
        let mut hi: Option<u16> = None;
        assert_eq!(decode_utf16_wm_char(b'A' as u16, &mut hi), Some('A'));
        assert_eq!(hi, None);

        // Lone low surrogate ignored
        assert_eq!(decode_utf16_wm_char(0xDC00, &mut hi), None);
        assert_eq!(hi, None);

        // '🎨' U+1F3A8 = 0xD83C, 0xDFA8
        assert_eq!(decode_utf16_wm_char(0xD83C, &mut hi), None);
        assert_eq!(hi, Some(0xD83C));
        assert_eq!(decode_utf16_wm_char(0xDFA8, &mut hi), Some('🎨'));
        assert_eq!(hi, None);

        assert_eq!(
            format_export_pdf_filename(1_700_000_000),
            "capink-20231114-221320.pdf"
        );
        assert_eq!(format_export_pdf_filename(0), "capink-19700101-000000.pdf");
        assert_eq!(
            format_export_diag_zip_filename(1_700_000_000),
            "capink-diag-20231114-221320.zip"
        );
        assert_eq!(
            format_export_diag_zip_filename(0),
            "capink-diag-19700101-000000.zip"
        );
    }

    #[test]
    fn redact_json_auth_token_multiline_strips_single_and_multiline_tokens() {
        let multiline = "{\n  \"network\": {\n    \"require_auth\": true,\n    \"auth_token\"\n      :\r\n      \"multi-secret-xyz\\\"quoted\\\"\"\n  },\n  \"note\": \"auth_token is not a key here\"\n}";
        let redacted = redact_json_auth_token_multiline(multiline);
        assert!(!redacted.contains("multi-secret-xyz"));
        assert!(redacted.contains("\"auth_token\": \"<REDACTED>\""));
        assert!(redacted.contains("\"note\": \"auth_token is not a key here\""));

        // Case-insensitive key & multi-byte UTF-8 surrounding text
        let utf8_case = "{\"label\":\"🎨\",\"AUTH_TOKEN\":\n  \"top-secret-🎨\"}";
        let redacted_utf8 = redact_json_auth_token_multiline(utf8_case);
        assert!(!redacted_utf8.contains("top-secret"));
        assert!(redacted_utf8.contains("\"AUTH_TOKEN\": \"<REDACTED>\""));
        assert!(redacted_utf8.contains("\"label\":\"🎨\""));

        // Empty auth_token preserved as empty
        let empty = "{\"auth_token\":\n  \"\"}";
        let redacted_empty = redact_json_auth_token_multiline(empty);
        assert!(redacted_empty.contains("\"auth_token\": \"\""));

        // Unterminated token at EOF with UTF-8 never panics and redacts
        let unterminated = "{\"auth_token\": \"unterminated-🎨";
        let redacted_eof = redact_json_auth_token_multiline(unterminated);
        assert!(!redacted_eof.contains("unterminated"));
        assert!(redacted_eof.contains("\"<REDACTED>\""));
    }

    #[test]
    fn collect_rolling_logs_for_diag_reads_sorted_logs_and_ignores_unrelated_files() {
        let dir = make_test_temp_dir("logs");
        let logs_dir = dir.join("logs");
        std::fs::create_dir_all(&logs_dir).unwrap();
        std::fs::write(logs_dir.join("capink-2026-12-01.log"), "first-line\n").unwrap();
        std::fs::write(logs_dir.join("capink-2026-12-02.log"), "second-line\n").unwrap();
        std::fs::write(logs_dir.join("ignore-me.txt"), "should-not-appear\n").unwrap();

        let cfg_path = dir.join("config.json");
        let collected = collect_rolling_logs_for_diag(Some(&cfg_path));
        let idx1 = collected.find("first-line").expect("first log missing");
        let idx2 = collected.find("second-line").expect("second log missing");
        assert!(idx1 < idx2, "logs must be sorted chronologically");
        assert!(!collected.contains("should-not-appear"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hidden_overlay_wm_create_and_all_dispatch_action_variants() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        let export_dir = make_test_temp_dir("pdf");
        let (hwnd, rc, engine, _guard) =
            create_hidden_test_overlay(&_lock, Some(export_dir.clone()));

        assert!(is_overlay_alive(hwnd));
        assert_eq!(OVERLAY_HWND.load(Ordering::Acquire), hwnd.0 as isize);
        assert_eq!(rc.borrow().surface_dims, (320, 180));

        // OverlayHandle smoke
        let handle = OverlayHandle { hwnd };
        handle.set_click_through(true);
        handle.set_click_through(false);
        handle.set_cloaked(true);

        // ToggleOverlay false -> true
        dispatch_action(hwnd, &rc, Action::ToggleOverlay);
        assert!(!engine.lock().overlay_visible);
        dispatch_action(hwnd, &rc, Action::ToggleOverlay);
        assert!(engine.lock().overlay_visible);

        // ToggleClickThrough true -> false
        dispatch_action(hwnd, &rc, Action::ToggleClickThrough);
        assert!(engine.lock().click_through);
        assert!(rc.borrow().last_effective_click_through);
        dispatch_action(hwnd, &rc, Action::ToggleClickThrough);
        assert!(!engine.lock().click_through);
        assert!(!rc.borrow().last_effective_click_through);

        // ToggleToolbarCaptureVisibility
        let before_excl = engine.lock().toolbar_excluded_from_capture;
        dispatch_action(hwnd, &rc, Action::ToggleToolbarCaptureVisibility);
        assert_eq!(engine.lock().toolbar_excluded_from_capture, !before_excl);
        dispatch_action(hwnd, &rc, Action::ToggleToolbarCaptureVisibility);
        assert_eq!(engine.lock().toolbar_excluded_from_capture, before_excl);

        // SelectTool across tool kinds
        for tool in [
            ToolKind::Highlighter,
            ToolKind::EraserStroke,
            ToolKind::EraserArea,
            ToolKind::Line,
            ToolKind::Arrow,
            ToolKind::Rect,
            ToolKind::Ellipse,
            ToolKind::StepBadge,
            ToolKind::Laser,
            ToolKind::Spotlight,
            ToolKind::TextBlock,
            ToolKind::Pen,
        ] {
            dispatch_action(hwnd, &rc, Action::SelectTool(tool));
            assert_eq!(engine.lock().active_tool, tool);
        }

        // CycleColor wraps around palette
        let palette_len = rc.borrow().palette.len();
        let initial_color = engine.lock().active_color;
        for _ in 0..palette_len {
            dispatch_action(hwnd, &rc, Action::CycleColor);
        }
        assert_eq!(engine.lock().active_color, initial_color);

        // ToggleWhiteboard / ToggleBlackboard
        dispatch_action(hwnd, &rc, Action::ToggleWhiteboard);
        assert_eq!(engine.lock().doc.mode, BoardMode::Whiteboard);
        dispatch_action(hwnd, &rc, Action::ToggleWhiteboard);
        assert_eq!(engine.lock().doc.mode, BoardMode::Transparent);
        dispatch_action(hwnd, &rc, Action::ToggleBlackboard);
        assert_eq!(engine.lock().doc.mode, BoardMode::Blackboard);
        dispatch_action(hwnd, &rc, Action::ToggleBlackboard);
        assert_eq!(engine.lock().doc.mode, BoardMode::Transparent);

        // ToggleFadingInk
        dispatch_action(hwnd, &rc, Action::ToggleFadingInk);
        assert!(engine.lock().fading_ink_enabled);
        dispatch_action(hwnd, &rc, Action::ToggleFadingInk);
        assert!(!engine.lock().fading_ink_enabled);

        // IncreaseWidth / DecreaseWidth + clamping
        let w0 = engine.lock().config.base_pen_width_dip;
        dispatch_action(hwnd, &rc, Action::IncreaseWidth);
        assert!((engine.lock().config.base_pen_width_dip - (w0 + 1.0)).abs() < 1e-4);
        dispatch_action(hwnd, &rc, Action::DecreaseWidth);
        assert!((engine.lock().config.base_pen_width_dip - w0).abs() < 1e-4);

        // Draw a stroke so Undo / Redo / ClearBoard / ExportPdf have real content
        {
            let mut eng = engine.lock();
            eng.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.1, 0.2, 0.6, 1_000),
            );
            eng.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Move,
                PointSample::new(0.4, 0.5, 0.7, 2_000),
            );
            eng.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Up,
                PointSample::new(0.8, 0.7, 0.5, 3_000),
            );
            assert_eq!(eng.doc.strokes.len(), 1);
        }

        dispatch_action(hwnd, &rc, Action::Undo);
        assert_eq!(engine.lock().doc.strokes.len(), 0);
        dispatch_action(hwnd, &rc, Action::Redo);
        assert_eq!(engine.lock().doc.strokes.len(), 1);

        // ExportPdf writes %PDF-1.4 to export_dir_override
        dispatch_action(hwnd, &rc, Action::ExportPdf);
        let pdf_files: Vec<PathBuf> = std::fs::read_dir(&export_dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("pdf"))
            .collect();
        assert_eq!(pdf_files.len(), 1);
        let pdf_bytes = std::fs::read(&pdf_files[0]).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4"));

        // Page ops: NewPage / PrevPage / NextPage
        dispatch_action(hwnd, &rc, Action::NewPage);
        assert_eq!(engine.lock().page_count(), 2);
        assert_eq!(engine.lock().active_page_index(), 1);
        dispatch_action(hwnd, &rc, Action::PrevPage);
        assert_eq!(engine.lock().active_page_index(), 0);
        dispatch_action(hwnd, &rc, Action::NextPage);
        assert_eq!(engine.lock().active_page_index(), 1);
        dispatch_action(hwnd, &rc, Action::PrevPage);
        assert_eq!(engine.lock().active_page_index(), 0);

        // ClearBoard
        dispatch_action(hwnd, &rc, Action::ClearBoard);
        assert!(engine.lock().doc.strokes.is_empty());

        // ToggleFreezeZoom capture & unfreeze (with restricted Low-IL fallback if BitBlt is denied)
        dispatch_action(hwnd, &rc, Action::ToggleFreezeZoom);
        let captured = engine.lock().frozen_frame.is_some();
        if captured {
            let eng = engine.lock();
            assert_eq!(eng.doc.mode, BoardMode::FrozenScreen);
            assert!((eng.zoom_scale - 2.0).abs() < 1e-4);
        } else {
            let mut eng = engine.lock();
            eng.set_frozen_frame(Some(FrozenFrame {
                width: 16,
                height: 16,
                rgba: vec![255; 16 * 16 * 4],
            }));
            eng.set_board_mode(BoardMode::FrozenScreen);
            eng.set_zoom(2.0, (0.5, 0.5));
        }
        dispatch_action(hwnd, &rc, Action::ToggleFreezeZoom);
        {
            let eng = engine.lock();
            assert!(eng.frozen_frame.is_none());
            assert_eq!(eng.doc.mode, BoardMode::Transparent);
            assert!((eng.zoom_scale - 1.0).abs() < 1e-4);
        }

        // ScreenshotClipboard exercises live capture + DIB handoff path safely
        dispatch_action(hwnd, &rc, Action::ScreenshotClipboard);
    }

    #[test]
    fn hidden_overlay_all_dispatch_tray_action_variants_and_diag_redaction() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        let temp_dir = make_test_temp_dir("tray_diag");
        let cfg_path = temp_dir.join("config.json");
        let logs_dir = temp_dir.join("logs");
        std::fs::create_dir_all(&logs_dir).unwrap();
        std::fs::write(
            &cfg_path,
            "{\n  \"network\": {\n    \"require_auth\": true,\n    \"auth_token\"\n      :\n      \"multi-secret-tray-987\"\n  }\n}\n",
        )
        .unwrap();
        std::fs::write(
            logs_dir.join("capink-2026-12-06.log"),
            "2026-12-06T00:00:00Z INFO auth_token=\"log-secret-456\"\n",
        )
        .unwrap();

        let (hwnd, rc, engine, _guard) = create_hidden_test_overlay(&_lock, Some(temp_dir.clone()));
        rc.borrow_mut().config_path = Some(cfg_path);

        // ToggleOverlay & ToggleClickThrough & ToggleToolbarCaptureVisibility
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleOverlay);
        assert!(!engine.lock().overlay_visible);

        // SetBoardMode reveals overlay and switches board mode
        dispatch_tray_action(hwnd, &rc, TrayAction::SetBoardMode(BoardMode::Blackboard));
        assert!(engine.lock().overlay_visible);
        assert_eq!(engine.lock().doc.mode, BoardMode::Blackboard);
        dispatch_tray_action(hwnd, &rc, TrayAction::SetBoardMode(BoardMode::Whiteboard));
        assert_eq!(engine.lock().doc.mode, BoardMode::Whiteboard);
        dispatch_tray_action(hwnd, &rc, TrayAction::SetBoardMode(BoardMode::Transparent));
        assert_eq!(engine.lock().doc.mode, BoardMode::Transparent);

        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleClickThrough);
        assert!(engine.lock().click_through);
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleClickThrough);
        assert!(!engine.lock().click_through);

        let excl0 = engine.lock().toolbar_excluded_from_capture;
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleToolbarCaptureVisibility);
        assert_eq!(engine.lock().toolbar_excluded_from_capture, !excl0);

        // Freeze + Zoom via tray twice (handling restricted Low-IL BitBlt gracefully)
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleFreezeZoom);
        if engine.lock().frozen_frame.is_none() {
            let mut eng = engine.lock();
            eng.set_frozen_frame(Some(FrozenFrame {
                width: 16,
                height: 16,
                rgba: vec![255; 16 * 16 * 4],
            }));
            eng.set_board_mode(BoardMode::FrozenScreen);
            eng.set_zoom(2.0, (0.5, 0.5));
        } else {
            assert_eq!(engine.lock().doc.mode, BoardMode::FrozenScreen);
        }
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleFreezeZoom);
        assert!(engine.lock().frozen_frame.is_none());

        // Draw a stroke, ExportPdf, ClearBoard
        engine.lock().handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 100),
        );
        engine.lock().handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.7, 0.7, 0.5, 200),
        );
        assert_eq!(engine.lock().doc.strokes.len(), 1);
        dispatch_tray_action(hwnd, &rc, TrayAction::ExportPdf);
        dispatch_tray_action(hwnd, &rc, TrayAction::ClearBoard);
        assert!(engine.lock().doc.strokes.is_empty());

        // ExportDiagnostics -> PK\x03\x04 ZIP + multiline auth_token scrubbed
        dispatch_tray_action(hwnd, &rc, TrayAction::ExportDiagnostics);
        let zips: Vec<PathBuf> = std::fs::read_dir(&temp_dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("zip"))
            .collect();
        assert_eq!(zips.len(), 1);
        let zip_bytes = std::fs::read(&zips[0]).unwrap();
        assert!(zip_bytes.starts_with(b"PK\x03\x04"));
        let zip_lossy = String::from_utf8_lossy(&zip_bytes);
        assert!(zip_lossy.contains("system.json"));
        assert!(zip_lossy.contains("perf.json"));
        assert!(zip_lossy.contains("settings.json"));
        assert!(zip_lossy.contains("logs.txt"));
        assert!(!zip_lossy.contains("multi-secret-tray-987"));
        assert!(!zip_lossy.contains("log-secret-456"));

        // Verify the exact scrubbed settings text produced before zip compression
        let raw_cfg = std::fs::read_to_string(rc.borrow().config_path.as_ref().unwrap()).unwrap();
        let scrubbed_cfg =
            capink_diag::scrub_sensitive(&redact_json_auth_token_multiline(&raw_cfg));
        assert!(!scrubbed_cfg.contains("multi-secret-tray-987"));
        assert!(scrubbed_cfg.contains("<REDACTED>"));

        // ScreenshotClipboard & SwitchMonitor (valid 0 + out-of-bounds 999)
        dispatch_tray_action(hwnd, &rc, TrayAction::ScreenshotClipboard);
        dispatch_tray_action(hwnd, &rc, TrayAction::SwitchMonitor(0));
        dispatch_tray_action(hwnd, &rc, TrayAction::SwitchMonitor(999));

        // Quit destroys overlay HWND and clears OVERLAY_HWND
        dispatch_tray_action(hwnd, &rc, TrayAction::Quit);
        assert!(!is_overlay_alive(hwnd));
        assert_eq!(OVERLAY_HWND.load(Ordering::Acquire), 0);
    }

    #[test]
    fn export_diagnostics_success_confirms_path_and_failure_signals_only_failure() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        // Start from a clean feedback slate (statics are process-global).
        EXPORT_FAILURE_PENDING.store(false, Ordering::Release);
        let _ = EXPORT_SUCCESS_PENDING.swap(false, Ordering::AcqRel);

        // Success: zip written under the override dir and the success HUD
        // flag pends for the UI thread (#124).
        let temp_dir = make_test_temp_dir("diag_success");
        let (hwnd, rc, _engine, _guard) =
            create_hidden_test_overlay(&_lock, Some(temp_dir.clone()));
        dispatch_tray_action(hwnd, &rc, TrayAction::ExportDiagnostics);
        let zips: Vec<PathBuf> = std::fs::read_dir(&temp_dir)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("zip"))
            .collect();
        assert_eq!(zips.len(), 1);
        assert!(!EXPORT_FAILURE_PENDING.load(Ordering::Acquire));
        assert!(
            EXPORT_SUCCESS_PENDING.swap(false, Ordering::AcqRel),
            "success HUD pending"
        );
        assert!(!EXPORT_SUCCESS_PENDING.swap(false, Ordering::AcqRel));
        dispatch_tray_action(hwnd, &rc, TrayAction::Quit);

        // Failure: override points at a regular file, so joining the zip
        // name under it cannot be written; only the failure HUD pends.
        let blocker_dir = make_test_temp_dir("diag_failure");
        let blocker = blocker_dir.join("not-a-directory");
        std::fs::write(&blocker, b"x").unwrap();
        let (hwnd, rc, _engine, _guard) = create_hidden_test_overlay(&_lock, Some(blocker.clone()));
        dispatch_tray_action(hwnd, &rc, TrayAction::ExportDiagnostics);
        assert!(EXPORT_FAILURE_PENDING.swap(false, Ordering::AcqRel));
        assert!(!EXPORT_SUCCESS_PENDING.swap(false, Ordering::AcqRel));
        dispatch_tray_action(hwnd, &rc, TrayAction::Quit);
    }

    #[test]
    fn clipboard_result_reports_failure_hud_and_success_hud() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        EXPORT_FAILURE_PENDING.store(false, Ordering::Release);
        let (hwnd, rc, engine, _guard) =
            create_hidden_test_overlay(&_lock, Some(make_test_temp_dir("clipboard_feedback")));

        // Failure (e.g. clipboard occupied): the export-failure HUD pends.
        report_clipboard_result(&rc, &Err(PlatformError::Os("clipboard busy".to_string())));
        assert!(EXPORT_FAILURE_PENDING.swap(false, Ordering::AcqRel));

        // Success: the dedicated copied HUD becomes the active action HUD.
        report_clipboard_result(&rc, &Ok(()));
        let eng = engine.lock();
        assert_eq!(
            eng.active_action_hud(qpc_now_us()),
            Some(tr(Locale::En, UiKey::HudClipboardCopied))
        );
        drop(eng);

        // The notice stays visible with Presenter HUD disabled: a copy
        // outcome is not a presenter decoration.
        {
            let mut eng = engine.lock();
            eng.presenter_hud_enabled = false;
            eng.action_hud.label = None;
        }
        report_clipboard_result(&rc, &Ok(()));
        let eng = engine.lock();
        assert_eq!(
            eng.active_action_hud(qpc_now_us()),
            Some(tr(Locale::En, UiKey::HudClipboardCopied))
        );
        drop(eng);
        dispatch_tray_action(hwnd, &rc, TrayAction::Quit);
    }

    #[test]
    fn hidden_overlay_mouse_stroke_capture_changed_and_wheel_zoom() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        let (hwnd, rc, engine, _guard) = create_hidden_test_overlay(&_lock, None);

        // SAFETY: Sending mouse stroke sequence to hidden overlay HWND.
        unsafe {
            SendMessageW(
                hwnd,
                WM_LBUTTONDOWN,
                Some(WPARAM(1)),
                Some(make_xy_lparam(32, 18)),
            );
            assert!(rc.borrow().mouse_down);
            SendMessageW(
                hwnd,
                WM_MOUSEMOVE,
                Some(WPARAM(1)),
                Some(make_xy_lparam(160, 90)),
            );
            SendMessageW(
                hwnd,
                WM_LBUTTONUP,
                Some(WPARAM(0)),
                Some(make_xy_lparam(256, 144)),
            );
            assert!(!rc.borrow().mouse_down);
        }
        assert_eq!(engine.lock().doc.strokes.len(), 1);

        // Start stroke and lose capture via WM_CAPTURECHANGED -> must finish stroke cleanly
        // SAFETY: Sending WM_LBUTTONDOWN followed by WM_CAPTURECHANGED to hidden overlay HWND.
        unsafe {
            SendMessageW(
                hwnd,
                WM_LBUTTONDOWN,
                Some(WPARAM(1)),
                Some(make_xy_lparam(40, 40)),
            );
            assert!(rc.borrow().mouse_down);
            SendMessageW(hwnd, WM_CAPTURECHANGED, Some(WPARAM(0)), Some(LPARAM(0)));
            assert!(!rc.borrow().mouse_down);
        }
        assert_eq!(engine.lock().doc.strokes.len(), 2);

        // WM_MOUSEWHEEL with frozen frame zooms in and out toward cursor
        engine.lock().set_frozen_frame(Some(FrozenFrame {
            width: 4,
            height: 4,
            rgba: vec![255u8; 64],
        }));
        engine.lock().set_zoom(2.0, (0.5, 0.5));
        // SAFETY: Sending positive and negative WM_MOUSEWHEEL deltas to hidden overlay HWND.
        unsafe {
            let up_delta = ((120i16 as u16) as usize) << 16;
            SendMessageW(
                hwnd,
                WM_MOUSEWHEEL,
                Some(WPARAM(up_delta)),
                Some(make_xy_lparam(160, 90)),
            );
            let zoomed_in = engine.lock().zoom_scale;
            assert!(zoomed_in > 2.0);

            let down_delta = ((-120i16 as u16) as usize) << 16;
            SendMessageW(
                hwnd,
                WM_MOUSEWHEEL,
                Some(WPARAM(down_delta)),
                Some(make_xy_lparam(160, 90)),
            );
            assert!(engine.lock().zoom_scale < zoomed_in);
        }

        // Plain WM_MOUSEWHEEL on transparent interactive canvas adjusts tool width & spotlight radius
        engine.lock().set_frozen_frame(None);
        engine.lock().set_zoom(1.0, (0.5, 0.5));
        engine.lock().active_tool = ToolKind::Pen;
        let pw0 = engine.lock().config.base_pen_width_dip;
        // SAFETY: Sending plain WM_MOUSEWHEEL deltas to interactive hidden overlay HWND.
        unsafe {
            let up_delta = ((120i16 as u16) as usize) << 16;
            SendMessageW(
                hwnd,
                WM_MOUSEWHEEL,
                Some(WPARAM(up_delta)),
                Some(make_xy_lparam(160, 90)),
            );
            assert!((engine.lock().config.base_pen_width_dip - (pw0 + 1.0)).abs() < 1e-4);

            engine.lock().active_tool = ToolKind::Spotlight;
            let sr0 = engine.lock().spotlight_radius_norm();
            SendMessageW(
                hwnd,
                WM_MOUSEWHEEL,
                Some(WPARAM(up_delta)),
                Some(make_xy_lparam(160, 90)),
            );
            assert!(engine.lock().spotlight_radius_norm() > sr0);
        }
    }

    #[test]
    fn hidden_overlay_text_block_session_char_surrogate_keys_killfocus_and_tool_switch() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        let (hwnd, rc, engine, _guard) = create_hidden_test_overlay(&_lock, None);

        dispatch_action(hwnd, &rc, Action::SelectTool(ToolKind::TextBlock));

        // 1. Click to start TextBlock session, type ASCII + control char (ignored) + UTF-16 '🎨' + '!' + VK_BACK + VK_RETURN
        // SAFETY: Sending mouse click, WM_CHAR, and WM_KEYDOWN messages to hidden overlay HWND.
        unsafe {
            SendMessageW(
                hwnd,
                WM_LBUTTONDOWN,
                Some(WPARAM(1)),
                Some(make_xy_lparam(80, 50)),
            );
            SendMessageW(
                hwnd,
                WM_LBUTTONUP,
                Some(WPARAM(0)),
                Some(make_xy_lparam(80, 50)),
            );
            assert!(rc.borrow().text_focus_active);
            assert!(engine.lock().active_text_session().is_some());

            SendMessageW(hwnd, WM_CHAR, Some(WPARAM('H' as usize)), Some(LPARAM(0)));
            SendMessageW(hwnd, WM_CHAR, Some(WPARAM('i' as usize)), Some(LPARAM(0)));
            SendMessageW(hwnd, WM_CHAR, Some(WPARAM(0x07)), Some(LPARAM(0))); // control char ignored
            SendMessageW(hwnd, WM_CHAR, Some(WPARAM(0xD83C)), Some(LPARAM(0))); // '🎨' high surrogate
            SendMessageW(hwnd, WM_CHAR, Some(WPARAM(0xDFA8)), Some(LPARAM(0))); // '🎨' low surrogate
            SendMessageW(hwnd, WM_CHAR, Some(WPARAM('!' as usize)), Some(LPARAM(0)));
            SendMessageW(
                hwnd,
                WM_KEYDOWN,
                Some(WPARAM(VK_BACK.0 as usize)),
                Some(LPARAM(0)),
            );
            SendMessageW(
                hwnd,
                WM_KEYDOWN,
                Some(WPARAM(VK_RETURN.0 as usize)),
                Some(LPARAM(0)),
            );
        }
        assert!(!rc.borrow().text_focus_active);
        assert!(engine.lock().active_text_session().is_none());
        assert_eq!(engine.lock().doc.texts.len(), 1);
        assert_eq!(engine.lock().doc.texts[0].markdown, "Hi🎨");

        // 2. Second session cancelled via VK_ESCAPE
        // SAFETY: Sending second TextBlock session + VK_ESCAPE to hidden overlay HWND.
        unsafe {
            SendMessageW(
                hwnd,
                WM_LBUTTONDOWN,
                Some(WPARAM(1)),
                Some(make_xy_lparam(100, 60)),
            );
            SendMessageW(
                hwnd,
                WM_LBUTTONUP,
                Some(WPARAM(0)),
                Some(make_xy_lparam(100, 60)),
            );
            SendMessageW(hwnd, WM_CHAR, Some(WPARAM('X' as usize)), Some(LPARAM(0)));
            SendMessageW(
                hwnd,
                WM_KEYDOWN,
                Some(WPARAM(VK_ESCAPE.0 as usize)),
                Some(LPARAM(0)),
            );
        }
        assert!(!rc.borrow().text_focus_active);
        assert!(engine.lock().active_text_session().is_none());
        assert_eq!(engine.lock().doc.texts.len(), 1);

        // 3. Third session committed via WM_KILLFOCUS
        // SAFETY: Sending third TextBlock session + WM_KILLFOCUS to hidden overlay HWND.
        unsafe {
            SendMessageW(
                hwnd,
                WM_LBUTTONDOWN,
                Some(WPARAM(1)),
                Some(make_xy_lparam(120, 70)),
            );
            SendMessageW(
                hwnd,
                WM_LBUTTONUP,
                Some(WPARAM(0)),
                Some(make_xy_lparam(120, 70)),
            );
            SendMessageW(hwnd, WM_CHAR, Some(WPARAM('F' as usize)), Some(LPARAM(0)));
            SendMessageW(hwnd, WM_KILLFOCUS, Some(WPARAM(0)), Some(LPARAM(0)));
        }
        assert!(!rc.borrow().text_focus_active);
        assert_eq!(engine.lock().doc.texts.len(), 2);
        assert_eq!(engine.lock().doc.texts[1].markdown, "F");

        // 4. Fourth session auto-committed when switching away from TextBlock tool
        // SAFETY: Sending fourth TextBlock session before switching tool to Pen.
        unsafe {
            SendMessageW(
                hwnd,
                WM_LBUTTONDOWN,
                Some(WPARAM(1)),
                Some(make_xy_lparam(140, 80)),
            );
            SendMessageW(
                hwnd,
                WM_LBUTTONUP,
                Some(WPARAM(0)),
                Some(make_xy_lparam(140, 80)),
            );
            SendMessageW(hwnd, WM_CHAR, Some(WPARAM('T' as usize)), Some(LPARAM(0)));
        }
        dispatch_action(hwnd, &rc, Action::SelectTool(ToolKind::Pen));
        assert!(!rc.borrow().text_focus_active);
        assert_eq!(engine.lock().doc.texts.len(), 3);
        assert_eq!(engine.lock().doc.texts[2].markdown, "T");
    }

    #[test]
    fn hidden_overlay_fading_ink_timer_and_pointer_wintab_proximity_lifecycle() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        let (hwnd, rc, engine, _guard) = create_hidden_test_overlay(&_lock, None);

        // 1. Fading ink stroke arms WM_TIMER and expires cleanly
        engine.lock().fading_ink_enabled = true;
        let ptr_down = DecodedPointer {
            source: PointerSource::Pen,
            button: PenButton::Primary,
            phase: PointerPhase::Down,
            sample: PointSample::new(0.2, 0.2, 0.6, 1_000),
            is_hover: false,
        };
        let ptr_move = DecodedPointer {
            source: PointerSource::Pen,
            button: PenButton::Primary,
            phase: PointerPhase::Move,
            sample: PointSample::new(0.5, 0.5, 0.8, 2_000),
            is_hover: false,
        };
        let ptr_up = DecodedPointer {
            source: PointerSource::Pen,
            button: PenButton::Primary,
            phase: PointerPhase::Up,
            sample: PointSample::new(0.7, 0.7, 0.5, 3_000),
            is_hover: false,
        };
        let hover_pen = DecodedPointer {
            source: PointerSource::Pen,
            button: PenButton::Primary,
            phase: PointerPhase::Move,
            sample: PointSample::new(0.1, 0.1, 0.5, 500),
            is_hover: true,
        };

        process_decoded_pointers(
            hwnd,
            &rc,
            &[hover_pen, ptr_down.clone(), ptr_move, ptr_up],
            3_000,
            false,
            false,
            false,
        );
        assert!(engine.lock().has_active_animations());
        assert!(rc.borrow().timer_active);

        // Tick while still alive, then backdate stroke timestamp so WM_TIMER expires it and kills timer
        // SAFETY: Sending WM_TIMER(ANIMATION_TIMER_ID) to hidden overlay HWND.
        unsafe {
            SendMessageW(
                hwnd,
                WM_TIMER,
                Some(WPARAM(ANIMATION_TIMER_ID)),
                Some(LPARAM(0)),
            );
        }
        {
            let mut eng = engine.lock();
            if let Some(s) = eng.doc.strokes.first_mut() {
                s.created_at_us = 1;
            }
        }
        // SAFETY: Sending WM_TIMER(ANIMATION_TIMER_ID) after stroke lifetime elapsed.
        unsafe {
            SendMessageW(
                hwnd,
                WM_TIMER,
                Some(WPARAM(ANIMATION_TIMER_ID)),
                Some(LPARAM(0)),
            );
        }
        assert!(!engine.lock().has_active_animations());
        assert!(!rc.borrow().timer_active);
        assert!(engine.lock().doc.strokes.is_empty());

        // 2. Active pen contact finished via WM_POINTERCAPTURECHANGED
        engine.lock().fading_ink_enabled = false;
        process_decoded_pointers(
            hwnd,
            &rc,
            std::slice::from_ref(&ptr_down),
            10_000,
            false,
            false,
            false,
        );
        assert!(rc.borrow().active_pen_contact.is_some());
        // SAFETY: Sending WM_POINTERCAPTURECHANGED to hidden overlay HWND.
        unsafe {
            SendMessageW(
                hwnd,
                WM_POINTERCAPTURECHANGED,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            );
        }
        assert!(rc.borrow().active_pen_contact.is_none());
        assert_eq!(engine.lock().doc.strokes.len(), 1);

        // 3. Active pen contact finished via WT_PROXIMITY leave (LOWORD(lParam) == 0)
        process_decoded_pointers(hwnd, &rc, &[ptr_down], 20_000, false, false, false);
        assert!(rc.borrow().active_pen_contact.is_some());
        // SAFETY: Sending WT_PROXIMITY enter (ignored for leave) then WT_PROXIMITY leave (lParam=0).
        unsafe {
            SendMessageW(hwnd, WT_PROXIMITY, Some(WPARAM(0)), Some(LPARAM(1)));
            assert!(rc.borrow().active_pen_contact.is_some());
            SendMessageW(hwnd, WT_PROXIMITY, Some(WPARAM(0)), Some(LPARAM(0)));
        }
        assert!(rc.borrow().active_pen_contact.is_none());
        assert_eq!(engine.lock().doc.strokes.len(), 2);
    }

    #[test]
    fn hidden_overlay_window_messages_and_isolated_obscure_hotkeys() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        let (hwnd, rc, engine, _guard) = create_hidden_test_overlay(&_lock, None);

        // SAFETY: Exercising Win32 window message handlers on hidden overlay HWND.
        unsafe {
            let gesture = SendMessageW(
                hwnd,
                WM_TABLET_QUERYSYSTEMGESTURESTATUS,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            );
            assert_ne!(gesture.0, 0);

            let pwr = SendMessageW(
                hwnd,
                WM_POWERBROADCAST,
                Some(WPARAM(PBT_APMPOWERSTATUSCHANGE)),
                Some(LPARAM(0)),
            );
            assert_eq!(pwr.0, 1);

            let cur_cross = SendMessageW(
                hwnd,
                WM_SETCURSOR,
                Some(WPARAM(hwnd.0 as usize)),
                Some(LPARAM(HTCLIENT as isize)),
            );
            assert_eq!(cur_cross.0, 1);
            engine.lock().active_tool = ToolKind::TextBlock;
            let cur_ibeam = SendMessageW(
                hwnd,
                WM_SETCURSOR,
                Some(WPARAM(hwnd.0 as usize)),
                Some(LPARAM(HTCLIENT as isize)),
            );
            assert_eq!(cur_ibeam.0, 1);
            engine.lock().active_tool = ToolKind::Pen;

            let _ = InvalidateRect(Some(hwnd), None, false);
            SendMessageW(hwnd, WM_PAINT, Some(WPARAM(0)), Some(LPARAM(0)));
            SendMessageW(
                hwnd,
                WM_APP_SYNC_AND_RENDER,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            );

            // WM_APP_TRAY double-click toggles overlay visibility
            SendMessageW(
                hwnd,
                WM_APP_TRAY,
                Some(WPARAM(0)),
                Some(LPARAM(WM_LBUTTONDBLCLK as isize)),
            );
            assert!(!engine.lock().overlay_visible);
            SendMessageW(
                hwnd,
                WM_APP_TRAY,
                Some(WPARAM(0)),
                Some(LPARAM(WM_LBUTTONDBLCLK as isize)),
            );
            assert!(engine.lock().overlay_visible);

            // WM_SIZE resizes surface_dims
            SendMessageW(
                hwnd,
                WM_SIZE,
                Some(WPARAM(0)),
                Some(LPARAM(((270usize << 16) | 480usize) as isize)),
            );
            assert_eq!(rc.borrow().surface_dims, (480, 270));

            // WM_DPICHANGED null lparam safe + valid RECT updates dpi_scale and dims
            SendMessageW(hwnd, WM_DPICHANGED, Some(WPARAM(0)), Some(LPARAM(0)));
            let suggested = RECT {
                left: 0,
                top: 0,
                right: 360,
                bottom: 240,
            };
            SendMessageW(
                hwnd,
                WM_DPICHANGED,
                Some(WPARAM((144usize << 16) | 144usize)),
                Some(LPARAM((&suggested as *const RECT) as isize)),
            );
            assert!((rc.borrow().monitor.dpi_scale - 1.5).abs() < 1e-4);
            // #195: the suggested RECT is DPI-scaled, not physical geometry;
            // surface dims must follow the enumerated monitor, not 360x240.
            let enumerated_dims = enumerate_monitors()
                .into_iter()
                .find(|m| m.id == rc.borrow().monitor.id)
                .map(|m| (m.physical_width(), m.physical_height()));
            assert_eq!(Some(rc.borrow().surface_dims), enumerated_dims);

            // WM_DISPLAYCHANGE re-enumerates monitors safely
            SendMessageW(
                hwnd,
                WM_DISPLAYCHANGE,
                Some(WPARAM(32)),
                Some(LPARAM(((180usize << 16) | 320usize) as isize)),
            );
            assert!(rc.borrow().monitor.physical_width() > 0);

            // WM_POWERBROADCAST recomputes profile, GPU pref, and frame budget without panic
            SendMessageW(
                hwnd,
                WM_POWERBROADCAST,
                Some(WPARAM(PBT_APMPOWERSTATUSCHANGE)),
                Some(LPARAM(0)),
            );
            assert!(engine.lock().config.quality_policy.target_frame_budget_us > 0);
        }

        // Isolated obscure-chord hotkeys (Ctrl+Alt+Shift+F9 / F8)
        let mut obscure_bindings = BTreeMap::new();
        let obscure_mods = Modifiers {
            ctrl: true,
            shift: true,
            alt: true,
            meta: false,
            right_alt_gr: false,
        };
        obscure_bindings.insert(
            Action::ToggleClickThrough,
            HotkeyBinding::new(obscure_mods, KeyCode::F9),
        );
        obscure_bindings.insert(Action::Undo, HotkeyBinding::new(obscure_mods, KeyCode::F8));
        {
            let mut st = rc.borrow_mut();
            st.hotkey_profile = Some(HotkeyProfile {
                name: "obscure-test".to_owned(),
                layout: KeyboardLayout::UsAnsi,
                bindings: obscure_bindings,
            });
            sync_scoped_hotkeys(hwnd, &mut st, true, false);
            assert!(st.visible_hotkeys_registered);
            assert!(!st.canvas_hotkeys_registered);
        }
        let hk_id_opt = rc
            .borrow()
            .hotkey_actions
            .iter()
            .find_map(|(&id, &act)| (act == Action::ToggleClickThrough).then_some(id));
        if let Some(hk_id) = hk_id_opt {
            let prev_ct = engine.lock().click_through;
            // SAFETY: Dispatching WM_HOTKEY for our isolated test hotkey ID.
            unsafe {
                SendMessageW(
                    hwnd,
                    WM_HOTKEY,
                    Some(WPARAM(hk_id as usize)),
                    Some(LPARAM(0)),
                );
            }
            assert_eq!(engine.lock().click_through, !prev_ct);
        }
        {
            let mut st = rc.borrow_mut();
            sync_scoped_hotkeys(hwnd, &mut st, true, true);
            assert!(st.canvas_hotkeys_registered);
            sync_scoped_hotkeys(hwnd, &mut st, false, false);
            assert!(!st.visible_hotkeys_registered);
            assert!(!st.canvas_hotkeys_registered);
            assert!(st.hotkey_actions.is_empty());

            // Also verify unregister_all_hotkeys clears everything cleanly
            sync_scoped_hotkeys(hwnd, &mut st, true, true);
            unregister_all_hotkeys(hwnd, &mut st.hotkey_actions);
            assert!(st.hotkey_actions.is_empty());
        }

        // WM_APP_EXEC_ACTION toggle + quit
        // SAFETY: Dispatching EXEC_ACTION_TOGGLE_OVERLAY and EXEC_ACTION_QUIT on hidden overlay HWND.
        unsafe {
            SendMessageW(
                hwnd,
                WM_APP_EXEC_ACTION,
                Some(WPARAM(EXEC_ACTION_TOGGLE_OVERLAY)),
                Some(LPARAM(0)),
            );
            SendMessageW(
                hwnd,
                WM_APP_EXEC_ACTION,
                Some(WPARAM(9999)),
                Some(LPARAM(0)),
            );
            SendMessageW(
                hwnd,
                WM_APP_EXEC_ACTION,
                Some(WPARAM(EXEC_ACTION_QUIT)),
                Some(LPARAM(0)),
            );
        }
        assert!(!is_overlay_alive(hwnd));
        assert_eq!(OVERLAY_HWND.load(Ordering::Acquire), 0);
    }

    #[test]
    fn e2e_run_overlay_event_loop_with_config_path_cloaked_quits_cleanly() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        // SAFETY: Draining any leftover thread messages before launching event loop test.
        unsafe {
            drain_thread_messages();
        }
        let temp_dir = make_test_temp_dir("e2e_loop");
        let cfg_path = temp_dir.join("config.json");

        let mon = MonitorRect::new(MonitorId(1), 0, 0, 320, 180, 1.0).unwrap();
        let engine = Arc::new(Mutex::new(CapInkEngine::new(mon, EngineConfig::default())));
        engine.lock().overlay_visible = false;

        let cfg = AppConfig {
            toolbar: ToolbarConfig {
                visible: false,
                ..Default::default()
            },
            hotkeys: HotkeysConfig {
                global_enabled: false,
                ..Default::default()
            },
            performance: PerformanceConfig {
                renderer: RendererBackend::Software,
                ..Default::default()
            },
            input: InputConfig {
                tablet_backend: TabletBackend::WindowsInk,
                ..Default::default()
            },
            ..Default::default()
        };

        OVERLAY_LOOP_STARTED.store(false, Ordering::Release);
        let worker_engine = Arc::clone(&engine);
        let worker = std::thread::spawn(move || {
            run_overlay_event_loop_with_config_path(worker_engine, &cfg, Some(cfg_path))
        });

        // Phase 1: wait for the loop to start. Startup (window, D2D, hotkeys, tray) can be slow on
        // a loaded CI host, so this phase has a generous bound of its own and fails with its own
        // message, distinct from a quit that cannot be dispatched.
        let startup_deadline = Instant::now() + Duration::from_secs(90);
        while !OVERLAY_LOOP_STARTED.load(Ordering::Acquire) {
            assert!(
                !worker.is_finished(),
                "event loop returned before it started pumping messages: {:?}",
                worker.join()
            );
            assert!(
                Instant::now() < startup_deadline,
                "overlay event loop did not start within 90s (startup, not quit dispatch)"
            );
            std::thread::sleep(Duration::from_millis(20));
        }

        // Phase 2: the loop is running, so quitting must work promptly.
        let start = Instant::now();
        let deadline = start + Duration::from_secs(15);
        let mut quit_dispatched = false;
        let mut attempts = 0u32;
        let mut hwnd_seen_nonzero = false;
        while !worker.is_finished() && Instant::now() < deadline {
            if OVERLAY_HWND.load(Ordering::Acquire) != 0 {
                hwnd_seen_nonzero = true;
                attempts += 1;
                notify_overlay_wakeup();
                if notify_overlay_exec_action(EXEC_ACTION_QUIT) {
                    quit_dispatched = true;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }

        if !quit_dispatched {
            let hwnd_now = OVERLAY_HWND.load(Ordering::Acquire);
            let finished = worker.is_finished();
            let outcome = if finished {
                format!("{:?}", worker.join())
            } else {
                "still running".to_owned()
            };
            panic!(
                "the event loop was running but the quit request could not be dispatched \
                 (attempts={attempts}, hwnd_seen_nonzero={hwnd_seen_nonzero}, hwnd_now={hwnd_now}, \
                 worker_finished={finished}, worker_outcome={outcome}, elapsed={:?})",
                start.elapsed()
            );
        }
        let join_res = worker.join().expect("overlay worker thread panicked");
        let elapsed = start.elapsed();
        let _ = std::fs::remove_dir_all(&temp_dir);

        assert!(join_res.is_ok(), "event loop failed: {join_res:?}");
        assert!(
            elapsed < Duration::from_secs(15),
            "event loop took {elapsed:?} to quit after it started"
        );
        assert_eq!(OVERLAY_HWND.load(Ordering::Acquire), 0);
    }

    #[test]
    fn action_debouncer_and_multimonitor_and_tray_settings_persist() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        let (hwnd, rc, engine, _guard) = create_hidden_test_overlay(&_lock, None);
        let temp_dir = make_test_temp_dir("tray_persist");
        let cfg_path = temp_dir.join("config.json");
        let m1 =
            MonitorRect::with_physical_origin(MonitorId(1), 0, 0, 0, 0, 1920, 1080, 1.0).unwrap();
        let m2 = MonitorRect::with_physical_origin(MonitorId(2), 1920, 0, 1920, 0, 2560, 1440, 1.0)
            .unwrap();

        {
            let mut st = rc.borrow_mut();
            st.config_path = Some(cfg_path.clone());
            st.monitors = vec![m1, m2];
            st.debouncer.set_base_cooldown_ms(500);
            st.action_debounce_ms = 500;
        }

        // Rapid double ToggleOverlay is suppressed within 500ms window
        dispatch_action(hwnd, &rc, Action::ToggleOverlay);
        assert!(!engine.lock().overlay_visible);
        dispatch_action(hwnd, &rc, Action::ToggleOverlay);
        assert!(
            !engine.lock().overlay_visible,
            "second rapid toggle within debounce window must be suppressed"
        );

        // Repeatable actions (Undo / Tool switches) remain unthrottled
        dispatch_action(hwnd, &rc, Action::SelectTool(ToolKind::Highlighter));
        assert_eq!(engine.lock().active_tool, ToolKind::Highlighter);

        // Verify virtual desktop spanning math across dual mixed monitors
        let (span_idx, span_rect) =
            resolve_target_monitor(&[m1, m2], MonitorTargetMode::AllMonitors);
        assert_eq!(span_idx, 0);
        assert_eq!(span_rect.physical_width(), 1920 + 2560);
        assert_eq!(span_rect.physical_height(), 1440);
        let (spec_idx, spec_rect) =
            resolve_target_monitor(&[m1, m2], MonitorTargetMode::SpecificMonitor { index: 1 });
        assert_eq!(spec_idx, 1);
        assert_eq!(spec_rect.phys_x, 1920);

        // Tray SetMonitorTarget + Theme + Language + Profile + Reduced Motion persist atomically
        dispatch_tray_action(
            hwnd,
            &rc,
            TrayAction::SetMonitorTarget(MonitorTargetMode::AllMonitors),
        );
        assert_eq!(rc.borrow().monitor_target, MonitorTargetMode::AllMonitors);

        // Theme, Language, Profile & Reduced Motion tray updates persist to config_path
        rc.borrow_mut().motion_pref = MotionPreference::Full;
        dispatch_tray_action(hwnd, &rc, TrayAction::SetTheme(ToolbarTheme::Light));
        dispatch_tray_action(hwnd, &rc, TrayAction::SetLanguage(LanguageSetting::Es));
        dispatch_tray_action(hwnd, &rc, TrayAction::SetProfile(PerformanceProfile::Ultra));
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleReducedMotion);
        assert_eq!(rc.borrow().motion_pref, MotionPreference::Reduced);
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleReducedMotion);
        assert_eq!(rc.borrow().motion_pref, MotionPreference::Full);
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleReducedMotion);
        assert_eq!(rc.borrow().motion_pref, MotionPreference::Reduced);

        // Live WM_SETTINGCHANGE refreshes locale cleanly without panics
        // SAFETY: Dispatching test WM_SETTINGCHANGE synchronously on the overlay thread.
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SendMessageW(
                hwnd,
                WM_SETTINGCHANGE,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            );
        }

        AppConfig::flush_pending_config_updates();
        let persisted = AppConfig::load_or_default(&cfg_path);
        assert_eq!(
            persisted.display.monitor_target,
            MonitorTargetMode::AllMonitors
        );
        assert_eq!(persisted.toolbar.theme, ToolbarTheme::Light);
        assert_eq!(persisted.system.language, "es-ES");
        assert_eq!(persisted.performance.profile, PerformanceProfile::Ultra);
        assert_eq!(
            persisted.accessibility.reduced_motion,
            MotionPreference::Reduced
        );

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn hidden_overlay_wave4_profile_auto_select_tool_text_caret_pan_and_snapshot_png() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        let temp_dir = make_test_temp_dir("wave4_overlay");
        let cfg_path = temp_dir.join("config.json");
        let (hwnd, rc, engine, _guard) = create_hidden_test_overlay(&_lock, Some(temp_dir.clone()));
        rc.borrow_mut().config_path = Some(cfg_path.clone());

        // 1. SelectTool clears click_through immediately
        engine.lock().click_through = true;
        dispatch_action(hwnd, &rc, Action::SelectTool(ToolKind::Pen));
        assert!(!engine.lock().click_through);
        assert_eq!(engine.lock().active_tool, ToolKind::Pen);

        // 2. ToggleShapeFilled, CycleStrokeStyle, SaveSnapshotPng
        dispatch_action(hwnd, &rc, Action::ToggleShapeFilled);
        assert!(engine.lock().shape_filled);
        dispatch_action(hwnd, &rc, Action::CycleStrokeStyle);
        assert_eq!(
            engine.lock().stroke_style,
            capink_core::StrokeStyleKind::Dashed
        );
        dispatch_action(hwnd, &rc, Action::SaveSnapshotPng);

        // 3. Draw stroke then SetProfile(Auto) preserves PerformanceProfile::Auto AND keeps live ink
        engine.lock().handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 100),
        );
        engine.lock().handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.6, 0.6, 0.5, 200),
        );
        assert_eq!(engine.lock().doc.strokes.len(), 1);
        dispatch_tray_action(hwnd, &rc, TrayAction::SetProfile(PerformanceProfile::Auto));
        assert_eq!(rc.borrow().perf_profile, PerformanceProfile::Auto);
        assert_eq!(engine.lock().doc.strokes.len(), 1);

        // 4. AutoHide, CursorRing, ClickRipples, PresenterHud, Timer, RainbowInk, Loupe & Autostart tray toggles persist cleanly
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleAutoHide);
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleCursorRing);
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleClickRipples);
        dispatch_tray_action(hwnd, &rc, TrayAction::TogglePresenterHud);
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleTimer);
        dispatch_tray_action(hwnd, &rc, TrayAction::TimerPlusMinute);
        dispatch_tray_action(hwnd, &rc, TrayAction::TimerReset);
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleRainbowInk);
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleAutostart);
        AppConfig::flush_pending_config_updates();
        let persisted = AppConfig::load_or_default(&cfg_path);
        assert_eq!(persisted.performance.profile, PerformanceProfile::Auto);
        assert!(persisted.toolbar.auto_hide_while_drawing);
        assert!(persisted.canvas.cursor_ring);
        assert!(persisted.canvas.click_ripples);
        assert!(persisted.canvas.presenter_hud);
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleClickRipples);
        dispatch_tray_action(hwnd, &rc, TrayAction::TogglePresenterHud);
        AppConfig::flush_pending_config_updates();
        let persisted2 = AppConfig::load_or_default(&cfg_path);
        assert!(!persisted2.canvas.click_ripples);
        assert!(!persisted2.canvas.presenter_hud);
        assert!(persisted.system.autostart);
        assert!(engine.lock().timer.visible);
        assert!(engine.lock().rainbow_ink);

        // 5. Text editing VK_LEFT / VK_RIGHT / VK_HOME / VK_END / VK_DELETE
        dispatch_action(hwnd, &rc, Action::SelectTool(ToolKind::TextBlock));
        // SAFETY: Simulating test pointer/keyboard text editing sequence on hidden overlay HWND.
        unsafe {
            let _ = SendMessageW(
                hwnd,
                WM_LBUTTONDOWN,
                Some(WPARAM(0)),
                Some(make_xy_lparam(80, 90)),
            );
            let _ = SendMessageW(
                hwnd,
                WM_LBUTTONUP,
                Some(WPARAM(0)),
                Some(make_xy_lparam(80, 90)),
            );
            for ch in ['a', 'b', 'c'] {
                let _ = SendMessageW(hwnd, WM_CHAR, Some(WPARAM(ch as usize)), Some(LPARAM(0)));
            }
            let _ = SendMessageW(
                hwnd,
                WM_KEYDOWN,
                Some(WPARAM(VK_LEFT.0 as usize)),
                Some(LPARAM(0)),
            );
            let _ = SendMessageW(hwnd, WM_CHAR, Some(WPARAM('X' as usize)), Some(LPARAM(0)));
            let _ = SendMessageW(
                hwnd,
                WM_KEYDOWN,
                Some(WPARAM(VK_HOME.0 as usize)),
                Some(LPARAM(0)),
            );
            let _ = SendMessageW(
                hwnd,
                WM_KEYDOWN,
                Some(WPARAM(VK_DELETE.0 as usize)),
                Some(LPARAM(0)),
            );
            let _ = SendMessageW(
                hwnd,
                WM_KEYDOWN,
                Some(WPARAM(VK_END.0 as usize)),
                Some(LPARAM(0)),
            );
            let _ = SendMessageW(hwnd, WM_CHAR, Some(WPARAM('!' as usize)), Some(LPARAM(0)));
            let _ = SendMessageW(
                hwnd,
                WM_KEYDOWN,
                Some(WPARAM(VK_RETURN.0 as usize)),
                Some(LPARAM(0)),
            );
        }
        assert_eq!(engine.lock().doc.texts.last().unwrap().markdown, "bXc!");

        // 5b. Select custom text font & style via TrayAction/Action, plus double-click re-edit
        dispatch_tray_action(hwnd, &rc, TrayAction::SetTextFont("Georgia".to_owned()));
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleTextBold);
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleTextItalic);
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleTextBackdrop);
        assert_eq!(engine.lock().text_font_family(), "Georgia");
        assert!(engine.lock().text_bold());
        assert!(engine.lock().text_italic());
        assert!(engine.lock().text_background_pill());
        // SAFETY: Double-click over the committed text block at (80, 90) opens inline re-edit session.
        unsafe {
            let _ = SendMessageW(
                hwnd,
                WM_LBUTTONDBLCLK,
                Some(WPARAM(0)),
                Some(make_xy_lparam(80, 90)),
            );
            assert!(engine.lock().active_text_session().is_some());
            let _ = SendMessageW(hwnd, WM_CHAR, Some(WPARAM('2' as usize)), Some(LPARAM(0)));
            let _ = SendMessageW(
                hwnd,
                WM_KEYDOWN,
                Some(WPARAM(VK_RETURN.0 as usize)),
                Some(LPARAM(0)),
            );
        }
        assert_eq!(engine.lock().doc.texts.last().unwrap().markdown, "bXc!2");

        // 6. Freeze+Zoom middle-drag panning updates zoom_center
        engine.lock().set_zoom(2.0, (0.5, 0.5));
        // SAFETY: Simulating test middle-button drag panning messages on hidden overlay HWND.
        unsafe {
            let _ = SendMessageW(
                hwnd,
                WM_MBUTTONDOWN,
                Some(WPARAM(0)),
                Some(make_xy_lparam(100, 90)),
            );
            let _ = SendMessageW(
                hwnd,
                WM_MOUSEMOVE,
                Some(WPARAM(0)),
                Some(make_xy_lparam(132, 90)),
            );
            let _ = SendMessageW(
                hwnd,
                WM_MBUTTONUP,
                Some(WPARAM(0)),
                Some(make_xy_lparam(132, 90)),
            );
        }
        assert!(engine.lock().zoom_center.0 < 0.5);

        // 7. Adaptive frame pacing & SetTargetFps tray action
        // `Auto` (0) paces at 85% of the resolved display budget; explicit caps at 100%; Uncapped (1000) never paces.
        assert!(should_pace_intermediate_present(0, 120, 2_000));
        assert!(!should_pace_intermediate_present(0, 120, 7_500));
        assert!(!should_pace_intermediate_present(
            TARGET_FPS_UNCAPPED,
            1000,
            100
        ));
        assert!(should_pace_intermediate_present(60, 60, 2_000));
        assert!(!should_pace_intermediate_present(60, 60, 20_000));
        dispatch_tray_action(hwnd, &rc, TrayAction::SetTargetFps(240));
        assert_eq!(rc.borrow().target_fps, 240);
        assert_eq!(
            engine.lock().config.quality_policy.target_frame_budget_us,
            4_166
        );

        // 8. Export collision avoidance + cursor ring selective dirtying + loupe toggle cleanup
        let collision_base = temp_dir.join("capink-20261206-120000.pdf");
        std::fs::write(&collision_base, b"%PDF-1.4\n").unwrap();
        let next_candidate = unique_export_candidate(collision_base.clone()).unwrap();
        assert_ne!(next_candidate, collision_base);
        assert!(
            next_candidate
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|n| n == "capink-20261206-120000-2.pdf")
        );

        // Loupe toggle off clears auto-captured frozen frame when not in FrozenScreen mode
        {
            let mut eng = engine.lock();
            eng.set_zoom(1.0, (0.5, 0.5));
            eng.set_board_mode(BoardMode::Transparent);
            eng.toggle_loupe();
            eng.set_frozen_frame(Some(FrozenFrame {
                width: 2,
                height: 2,
                rgba: vec![255; 16],
            }));
            assert!(eng.loupe_enabled() && eng.frozen_frame.is_some());
            eng.toggle_loupe();
            assert!(!eng.loupe_enabled());
            assert!(eng.frozen_frame.is_none());
        }

        // PACING_FLUSH_TIMER_ID clears pending tail flush cleanly
        rc.borrow_mut().pacing_flush_pending = true;
        // SAFETY: Sending WM_TIMER to hidden test overlay on owning UI thread.
        unsafe {
            let _ = SendMessageW(
                hwnd,
                WM_TIMER,
                Some(WPARAM(PACING_FLUSH_TIMER_ID)),
                Some(LPARAM(0)),
            );
        }
        assert!(!rc.borrow().pacing_flush_pending);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn real_win32_click_through_kernel_hit_test_and_escape_hotkey() {
        use windows::Win32::UI::WindowsAndMessaging::WindowFromPoint;

        struct CleanupPair(HWND, HWND);
        impl Drop for CleanupPair {
            fn drop(&mut self) {
                // SAFETY: Cleaning up test HWNDs on the owning UI thread.
                unsafe {
                    if !self.1.is_invalid() {
                        let _ = DestroyWindow(self.1);
                    }
                    if !self.0.is_invalid() {
                        let _ = DestroyWindow(self.0);
                    }
                }
            }
        }

        let _lock = OVERLAY_TEST_LOCK.lock();
        let (hwnd, rc, engine, _guard) = create_hidden_test_overlay(&_lock, None);

        // Create a real backing target HWND behind our visible 120x120 test overlay at (40, 40)
        // SAFETY: Creating backing window and positioning/showing the test overlay at (40, 40) 120x120.
        let backing_hwnd = unsafe {
            let hinstance = GetModuleHandleW(None).unwrap();
            let b_hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("CapInk HitTest Backing"),
                WS_POPUP,
                40,
                40,
                120,
                120,
                None,
                None,
                Some(hinstance.into()),
                None,
            )
            .unwrap();
            let _ = ShowWindow(b_hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 40, 40, 120, 120, SWP_NOACTIVATE);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            apply_cloaked(hwnd, false);
            b_hwnd
        };
        let _pair_guard = CleanupPair(backing_hwnd, HWND::default());

        // Reuse the live Direct2D + DirectComposition surface created on `hwnd` and resize to 120x120
        {
            let mut st = rc.borrow_mut();
            let surface = st
                .surface
                .as_mut()
                .expect("create_hidden_test_overlay must attach a live WindowsD2dSurface");
            surface
                .resize(120, 120, 1.0)
                .expect("WindowsD2dSurface resize to 120x120 must succeed");
            st.surface_dims = (120, 120);
        }

        let hit_pt = POINT { x: 100, y: 100 };
        let hit_lparam = LPARAM(((hit_pt.y as isize) << 16) | (hit_pt.x as isize & 0xFFFF));

        // 1. Drawing mode (click_through = false): no WS_EX_LAYERED / WS_EX_TRANSPARENT, receives hit-test & renders ink
        apply_click_through(hwnd, false);
        // SAFETY: Querying extended styles and hit-test state on live test HWND.
        let desktop_hits_overlay = unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            assert_eq!(ex & (WS_EX_LAYERED.0 as isize), 0);
            assert_eq!(ex & (WS_EX_TRANSPARENT.0 as isize), 0);
            let nchit = SendMessageW(hwnd, WM_NCHITTEST, Some(WPARAM(0)), Some(hit_lparam));
            assert_eq!(nchit, LRESULT(HTCLIENT as isize));
            WindowFromPoint(hit_pt) == hwnd
        };
        {
            let mut st = rc.borrow_mut();
            let OverlayState {
                engine: eng_arc,
                surface,
                ..
            } = &mut *st;
            let mut eng = eng_arc.lock();
            eng.mark_all_dirty();
            assert!(surface.as_mut().unwrap().render_if_dirty(&mut eng).unwrap());
        }

        // 2. Click-through mode (click_through = true): WS_EX_LAYERED | WS_EX_TRANSPARENT, kernel routes clicks past overlay while DComp still renders
        dispatch_action(hwnd, &rc, Action::ToggleClickThrough);
        assert!(engine.lock().click_through);
        assert!(rc.borrow().last_effective_click_through);
        assert!(!rc.borrow().escape_hotkey_registered);
        // SAFETY: Checking WS_EX_LAYERED | WS_EX_TRANSPARENT, WM_NCHITTEST -> HTTRANSPARENT, and kernel WindowFromPoint bypass.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            assert_ne!(ex & (WS_EX_NOREDIRECTIONBITMAP.0 as isize), 0);
            assert_ne!(ex & (WS_EX_LAYERED.0 as isize), 0);
            assert_ne!(ex & (WS_EX_TRANSPARENT.0 as isize), 0);
            let nchit = SendMessageW(hwnd, WM_NCHITTEST, Some(WPARAM(0)), Some(hit_lparam));
            assert_eq!(nchit, LRESULT(HTTRANSPARENT as isize));
            assert_ne!(
                WindowFromPoint(hit_pt),
                hwnd,
                "click-through overlay must pass hits straight through to underlying windows"
            );
        }
        {
            let mut st = rc.borrow_mut();
            let OverlayState {
                engine: eng_arc,
                surface,
                ..
            } = &mut *st;
            let mut eng = eng_arc.lock();
            eng.mark_all_dirty();
            assert!(
                surface.as_mut().unwrap().render_if_dirty(&mut eng).unwrap(),
                "DirectComposition must still render visible ink while WS_EX_LAYERED | WS_EX_TRANSPARENT is set"
            );
        }

        // 3. Returning to drawing mode clears WS_EX_LAYERED | WS_EX_TRANSPARENT and re-captures cursor cleanly
        dispatch_action(hwnd, &rc, Action::SelectTool(ToolKind::Pen));
        assert!(!engine.lock().click_through);
        assert!(!rc.borrow().last_effective_click_through);
        // SAFETY: Verifying click-through style bits cleared and overlay intercepts cursor again.
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            assert_eq!(ex & (WS_EX_LAYERED.0 as isize), 0);
            assert_eq!(ex & (WS_EX_TRANSPARENT.0 as isize), 0);
            let nchit = SendMessageW(hwnd, WM_NCHITTEST, Some(WPARAM(0)), Some(hit_lparam));
            assert_eq!(nchit, LRESULT(HTCLIENT as isize));
            if desktop_hits_overlay {
                assert_eq!(
                    WindowFromPoint(hit_pt),
                    hwnd,
                    "resumed Pen overlay must intercept cursor"
                );
            }
        }

        // 4. Esc quick-exit hotkey returns to Mouse (click_through) mode and unregisters VK_ESCAPE
        // SAFETY: Posting Esc quick-exit WM_HOTKEY on owning UI thread.
        unsafe {
            let _ = SendMessageW(
                hwnd,
                WM_HOTKEY,
                Some(WPARAM(ESCAPE_EXIT_DRAW_HOTKEY_ID as usize)),
                Some(LPARAM(0)),
            );
        }
        assert!(engine.lock().click_through);
        assert!(rc.borrow().last_effective_click_through);
        assert!(!rc.borrow().escape_hotkey_registered);
    }

    #[test]
    fn resolve_user_manual_target_prefers_local_bundle_pdf_before_web_fallback() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("capink-manual-resolve-{nonce}"));
        std::fs::create_dir_all(&temp_dir).expect("create temp dir");

        let fallback = resolve_user_manual_target(Some(&temp_dir));
        assert!(
            fallback.ends_with("CapInk-User-Manual.pdf"),
            "unexpected fallback target: {fallback}"
        );

        let local_pdf = temp_dir.join("CapInk-User-Manual.pdf");
        std::fs::write(&local_pdf, b"%PDF-1.4\n").expect("write bundle pdf");
        let found = resolve_user_manual_target(Some(&temp_dir));
        assert_eq!(PathBuf::from(&found), local_pdf);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn destroying_a_stale_overlay_window_keeps_the_live_overlay_hwnd() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        let (stale, _rc_a, _engine_a, _guard_a) = create_hidden_test_overlay(&_lock, None);
        let (live, _rc_b, _engine_b, _guard_b) = create_hidden_test_overlay(&_lock, None);
        assert_eq!(OVERLAY_HWND.load(Ordering::Acquire), live.0 as isize);

        // SAFETY: Destroying the older hidden overlay window on its owning (test) thread.
        unsafe {
            let _ = DestroyWindow(stale);
        }
        assert_eq!(
            OVERLAY_HWND.load(Ordering::Acquire),
            live.0 as isize,
            "destroying an old overlay must not clear the HWND of the live one"
        );
        assert!(notify_overlay_exec_action(EXEC_ACTION_TOGGLE_OVERLAY));
    }

    #[test]
    fn cursor_halo_timer_keycast_and_camera_toggle_lifecycle() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        let (hwnd, rc, engine, _guard) = create_hidden_test_overlay(&_lock, None);

        // 1. Enabling Cursor Halo while click-through arms CURSOR_HALO_TIMER_ID
        dispatch_action(hwnd, &rc, Action::ToggleClickThrough);
        dispatch_action(hwnd, &rc, Action::ToggleCursorHighlight);
        assert!(engine.lock().cursor_highlight.enabled);
        assert!(rc.borrow().cursor_halo_timer_active);

        // Sending WM_TIMER ticks halo cleanly; disabling halo kills timer cleanly
        // SAFETY: Dispatching test timer tick to hidden overlay HWND on owning UI thread.
        unsafe {
            let _ = SendMessageW(hwnd, WM_TIMER, Some(WPARAM(CURSOR_HALO_TIMER_ID)), None);
        }
        dispatch_action(hwnd, &rc, Action::ToggleCursorHighlight);
        assert!(!engine.lock().cursor_highlight.enabled);
        assert!(!rc.borrow().cursor_halo_timer_active);

        // 2. Tray actions configure KeyCast & camera safely without stealing focus
        dispatch_tray_action(
            hwnd,
            &rc,
            TrayAction::SetKeyCastStyle(capink_core::KeyCastStyle::ChatBubble),
        );
        dispatch_tray_action(hwnd, &rc, TrayAction::SetKeyCastScalePct(125));
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleKeyCastCompactSymbols);
        dispatch_tray_action(
            hwnd,
            &rc,
            TrayAction::SetKeyCastPosition(capink_core::KeyCastPosition::TopLeft),
        );
        {
            let eng = engine.lock();
            assert_eq!(
                eng.keycast_config.style,
                capink_core::KeyCastStyle::ChatBubble
            );
            assert_eq!(eng.keycast_config.scale_pct, 125);
            assert!(eng.keycast_config.compact_symbols);
            assert_eq!(
                eng.keycast_config.position,
                capink_core::KeyCastPosition::TopLeft
            );
        }
        dispatch_tray_action(hwnd, &rc, TrayAction::ToggleCameraMirror);
        assert!(!engine.lock().camera_config.mirror);
        dispatch_tray_action(hwnd, &rc, TrayAction::CycleCameraCorner);
        assert_eq!(engine.lock().camera_config.corner, CameraCorner::BottomLeft);
    }
    #[test]
    fn register_hotkeys_for_scope_reports_conflicts_instead_of_swallowing() {
        // Another app already owns one binding: the failure must land in
        // the report (with the Win32 code), never in the actions map,
        // while the remaining bindings of the scope still register (#203).
        use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
        let profile = HotkeyProfile::default_for(KeyboardLayout::UsAnsi);
        let scope_total = profile
            .bindings
            .iter()
            .filter(|(action, _)| action.hotkey_scope() == HotkeyScope::AlwaysGlobal)
            .count();
        assert!(
            scope_total >= 2,
            "fixture needs at least two always-global bindings"
        );
        let calls = AtomicUsize::new(0);
        let fail_first = |_hwnd: HWND, _id: i32, _mods: HOT_KEY_MODIFIERS, _vk: u32| {
            if calls.fetch_add(1, AtomicOrdering::SeqCst) == 0 {
                Err(1409) // ERROR_HOTKEY_ALREADY_REGISTERED
            } else {
                Ok(())
            }
        };
        let mut out: BTreeMap<i32, Action> = BTreeMap::new();
        let mut report = HotkeyRegistrationReport::default();
        register_hotkeys_for_scope(
            HWND(std::ptr::null_mut()),
            &profile,
            HotkeyScope::AlwaysGlobal,
            100,
            &mut out,
            &fail_first,
            &mut report,
        );
        assert_eq!(report.registered, scope_total - 1);
        assert_eq!(out.len(), scope_total - 1);
        assert_eq!(report.conflicts.len(), 1);
        let conflict = &report.conflicts[0];
        assert_eq!(conflict.win32_error, 1409);
        assert_eq!(conflict.scope, HotkeyScope::AlwaysGlobal);
        assert!(
            conflict
                .action
                .is_some_and(|a| !out.values().any(|v| *v == a))
        );
        assert!(report.has_critical());
    }

    #[test]
    fn register_hotkeys_for_scope_clean_run_has_empty_report() {
        let profile = HotkeyProfile::default_for(KeyboardLayout::UsAnsi);
        let mut out: BTreeMap<i32, Action> = BTreeMap::new();
        let mut report = HotkeyRegistrationReport::default();
        register_hotkeys_for_scope(
            HWND(std::ptr::null_mut()),
            &profile,
            HotkeyScope::WhenCanvasInteractive,
            200,
            &mut out,
            &|_hwnd, _id, _mods, _vk| Ok(()),
            &mut report,
        );
        assert!(report.conflicts.is_empty());
        assert!(!report.has_critical());
        assert_eq!(report.registered, out.len());
    }

    #[test]
    fn display_change_with_new_geometry_clears_pointer_state_and_frozen_frame() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        let (hwnd, rc, engine, _guard) = create_hidden_test_overlay(&_lock, None);
        // A stale geometry the real monitor can never match, so the message is a real change.
        let stale = MonitorRect::new(MonitorId(9999), 123, 45, 640, 480, 1.0).unwrap();
        {
            let mut st = rc.borrow_mut();
            st.monitor = stale;
            st.mouse_down = true;
            st.panning = true;
            st.active_pen_contact = Some((
                PointerSource::Pen,
                PenButton::Primary,
                PointSample::new(0.4, 0.4, 0.5, 1_000),
            ));
        }
        {
            let mut eng = engine.lock();
            eng.set_monitor(stale);
            eng.set_frozen_frame(Some(FrozenFrame {
                width: 2,
                height: 2,
                rgba: vec![255; 16],
            }));
        }
        // SAFETY: Synchronous Win32 message to the live hidden overlay HWND.
        unsafe {
            SendMessageW(hwnd, WM_DISPLAYCHANGE, Some(WPARAM(32)), Some(LPARAM(0)));
        }
        let st = rc.borrow();
        assert!(!st.mouse_down, "mouse gesture must be dropped");
        assert!(!st.panning, "panning must be dropped");
        assert!(
            st.active_pen_contact.is_none(),
            "pen contact must be dropped"
        );
        assert!(
            !st.suppress_dpi_reentry,
            "the DPI reentry guard must be released after the message"
        );
        assert_ne!(
            st.monitor.id, stale.id,
            "monitor follows the enumerated geometry"
        );
        assert!(
            engine.lock().frozen_frame_generation().is_none(),
            "frozen frame from the old geometry must be gone"
        );
        drop(st);
        dispatch_tray_action(hwnd, &rc, TrayAction::Quit);
    }

    #[test]
    fn escape_hotkey_conflict_warns_once_and_does_not_repeat_on_resync() {
        let _lock = OVERLAY_TEST_LOCK.lock();
        let (hwnd, rc, engine, _guard) = create_hidden_test_overlay(&_lock, None);
        let attempts = std::cell::Cell::new(0u32);
        let busy = |_hwnd: HWND, _id: i32, _mods: HOT_KEY_MODIFIERS, _vk: u32| {
            attempts.set(attempts.get() + 1);
            Err(1409u32)
        };
        {
            let mut st = rc.borrow_mut();
            st.hotkey_conflicts.clear();
            st.escape_hotkey_registered = false;
            sync_escape_hotkey_with(hwnd, &mut st, true, &busy);
            assert_eq!(st.hotkey_conflicts.len(), 1);
            assert!(st.hotkey_conflicts[0].action.is_none());
            assert_eq!(st.hotkey_conflicts[0].win32_error, 1409);
            assert!(!st.escape_hotkey_registered);
        }
        // The first loss shows the always-visible conflict HUD.
        assert_eq!(
            engine.lock().active_action_hud(qpc_now_us()),
            Some(tr(Locale::En, UiKey::HudHotkeyConflict))
        );

        // A second sync retries the registration but stays silent: one conflict, no new HUD.
        engine.lock().action_hud.label = None;
        {
            let mut st = rc.borrow_mut();
            sync_escape_hotkey_with(hwnd, &mut st, true, &busy);
            assert_eq!(st.hotkey_conflicts.len(), 1, "no duplicate conflict entry");
        }
        assert_eq!(
            attempts.get(),
            2,
            "every sync still retries the registration"
        );
        assert_eq!(engine.lock().active_action_hud(qpc_now_us()), None);
        dispatch_tray_action(hwnd, &rc, TrayAction::Quit);
    }

    #[test]
    fn hotkey_conflict_recording_dedupes_and_classifies_criticality() {
        let escape = HotkeyConflict {
            action: None,
            scope: HotkeyScope::WhenCanvasInteractive,
            mods: 0,
            vk: 1,
            win32_error: 1409,
        };
        let canvas_action = HotkeyConflict {
            action: Some(Action::SelectTool(capink_core::ToolKind::Pen)),
            scope: HotkeyScope::WhenCanvasInteractive,
            mods: 0,
            vk: 2,
            win32_error: 1409,
        };
        // Escape quick-exit loss is critical; a canvas-scope tool binding
        // loss is degraded but not critical (#203).
        assert!(escape.is_critical());
        assert!(!canvas_action.is_critical());

        let mut list = Vec::new();
        record_hotkey_conflict(&mut list, escape.clone());
        record_hotkey_conflict(&mut list, escape.clone());
        assert_eq!(list.len(), 1, "same action+scope must not accumulate");
        record_hotkey_conflict(&mut list, canvas_action);
        assert_eq!(list.len(), 2);
    }
}
