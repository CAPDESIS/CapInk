use super::capture::{capture_screen_region, copy_rgba_to_clipboard};
use super::monitors::{enable_per_monitor_dpi_v2, enumerate_monitors};
use super::pen_input::{
    DecodedPointer, POINTER_PEN_INFO, WT_PACKET, WT_PROXIMITY, WintabContext,
    decode_wm_pointer_into, is_wintab_proximity_entering, qpc_now_us,
};
use super::toolbar::{
    EXEC_ACTION_QUIT, EXEC_ACTION_TOGGLE_FREEZE_ZOOM, EXEC_ACTION_TOGGLE_OVERLAY, ToolbarWindow,
    WM_APP_EXEC_ACTION, WM_APP_SYNC_AND_RENDER, apply_capture_visibility,
    compute_toolbar_origin_for_dims, reposition_toolbar_to_monitor, toolbar_dimensions_for,
};
use super::tray::{TrayAction, TrayIcon, TrayMenuState, WM_APP_TRAY, create_embedded_app_icon};
use crate::{CaptureVisibility, PlatformError};
use capink_core::{
    Action, AppConfig, BoardMode, CapInkEngine, ColorRgba, FrozenFrame, HotkeyBinding,
    HotkeyProfile, KeyCode, MonitorRect, PenButton, PointSample, PointerPhase, PointerSource,
    TabletBackend, ToolKind, ToolbarPosition, export_deck_to_pdf,
};
use capink_render::WindowsD2dSurface;
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmFlush, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT, ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    RegisterHotKey, ReleaseCapture, SetCapture, SetFocus, UnregisterHotKey, VK_BACK, VK_CONTROL,
    VK_ESCAPE, VK_F8, VK_F9, VK_F10, VK_F11, VK_F12, VK_NEXT, VK_OEM_4, VK_OEM_6, VK_PRIOR,
    VK_RETURN, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::Input::Pointer::GetPointerType;
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyWindow, DispatchMessageW, GWL_EXSTYLE, GWLP_USERDATA, GetMessageExtraInfo, GetMessageW,
    GetWindowLongPtrW, HICON, HTCLIENT, HWND_TOPMOST, ICON_BIG, ICON_SMALL, IDC_CROSS, IDC_IBEAM,
    KillTimer, LoadCursorW, MSG, PT_PEN, PostMessageW, PostQuitMessage, RegisterClassW, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SendMessageW, SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TranslateMessage, WM_CAPTURECHANGED, WM_CHAR, WM_CONTEXTMENU, WM_CREATE,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_HOTKEY, WM_KEYDOWN, WM_KILLFOCUS,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCDESTROY,
    WM_PAINT, WM_POINTERCAPTURECHANGED, WM_POINTERDOWN, WM_POINTERLEAVE, WM_POINTERUP,
    WM_POINTERUPDATE, WM_RBUTTONUP, WM_SETCURSOR, WM_SETICON, WM_SIZE, WM_TIMER, WNDCLASSW,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;

/// Window message forwarded from OS to disallow touch flicks/hold-right-click during pen ink.
const WM_TABLET_QUERYSYSTEMGESTURESTATUS: u32 = 0x02CC;

/// Win32 pen-promoted mouse `GetMessageExtraInfo` signature (`0xFF515700`).
const MI_WP_SIGNATURE_MASK: usize = 0xFFFF_FF00;
const MI_WP_SIGNATURE: usize = 0xFF51_5700;

const ANIMATION_TIMER_ID: usize = 1;
const ANIMATION_TIMER_MS: u32 = 16;

/// Global active overlay HWND so background OSC/TCP threads can wake up the Win32 UI immediately.
static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);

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

const SHELL_HOTKEY_ID_BASE: i32 = 1;
const CANVAS_HOTKEY_ID_BASE: i32 = 100;

struct OverlayState {
    engine: Arc<Mutex<CapInkEngine>>,
    monitors: Vec<MonitorRect>,
    active_monitor_idx: usize,
    monitor: MonitorRect,
    surface: Option<WindowsD2dSurface>,
    surface_dims: (u32, u32),
    mouse_down: bool,
    last_mouse_norm: (f32, f32),
    active_pen_contact: Option<(PointerSource, PenButton, PointSample)>,
    decoded_scratch: Vec<DecodedPointer>,
    hist_scratch: Vec<POINTER_PEN_INFO>,
    pending_high_surrogate: Option<u16>,
    toolbar: Option<ToolbarWindow>,
    tray: Option<TrayIcon>,
    wintab: Option<WintabContext>,
    tablet_backend: TabletBackend,
    last_wintab_packet_us: u64,
    palette: Vec<ColorRgba>,
    hotkey_profile: Option<HotkeyProfile>,
    hotkey_actions: BTreeMap<i32, Action>,
    canvas_hotkeys_registered: bool,
    timer_active: bool,
    text_focus_active: bool,
    last_effective_click_through: bool,
    last_overlay_visible: bool,
    last_toolbar_excluded: bool,
    app_icon: Option<HICON>,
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
    // SAFETY: Toggles WS_EX_TRANSPARENT on live overlay HWND and commits style via SWP_FRAMECHANGED.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let next = if click_through {
            ex | (WS_EX_TRANSPARENT.0 as isize)
        } else {
            ex & !(WS_EX_TRANSPARENT.0 as isize)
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

fn enter_text_focus_mode(hwnd: HWND, active: &mut bool) {
    if *active {
        return;
    }
    // SAFETY: Temporarily removes WS_EX_NOACTIVATE so keyboard typing routes to the active text session.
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
    *active = true;
}

fn exit_text_focus_mode(hwnd: HWND, active: &mut bool, pending_high_surrogate: &mut Option<u16>) {
    *pending_high_surrogate = None;
    if !*active {
        return;
    }
    // SAFETY: Restores WS_EX_NOACTIVATE so subsequent annotation never steals focus from target apps.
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
    *active = false;
}

fn render_surface_and_record(surface: &mut WindowsD2dSurface, eng: &mut CapInkEngine) {
    let t0 = Instant::now();
    if matches!(surface.render_if_dirty(eng), Ok(true)) {
        let frame_us = t0.elapsed().as_micros() as u64;
        eng.record_frame_time_us(frame_us);
    }
}

fn sync_animation_timer(hwnd: HWND, timer_active: &mut bool, has_animations: bool) {
    if has_animations && !*timer_active {
        // SAFETY: Arming 16ms animation timer only while fading ink / laser strokes are active.
        unsafe {
            let _ = SetTimer(Some(hwnd), ANIMATION_TIMER_ID, ANIMATION_TIMER_MS, None);
        }
        *timer_active = true;
    } else if !has_animations && *timer_active {
        // SAFETY: Killing animation timer as soon as animations complete for 0% idle CPU.
        unsafe {
            let _ = KillTimer(Some(hwnd), ANIMATION_TIMER_ID);
        }
        *timer_active = false;
    }
}

fn sync_overlay_and_toolbar(hwnd: HWND, st: &mut OverlayState) {
    let (click_through, overlay_visible, excluded, has_animations, need_exit_text) = {
        let mut eng = st.engine.lock();
        let should_exit_text =
            (!eng.overlay_visible || eng.click_through || eng.active_tool != ToolKind::TextBlock)
                && (st.text_focus_active || eng.active_text_session().is_some());
        if should_exit_text && eng.active_text_session().is_some() {
            let _ = eng.commit_text_edit();
        }
        if let Some(surface) = st.surface.as_mut() {
            render_surface_and_record(surface, &mut eng);
        }
        (
            eng.click_through,
            eng.overlay_visible,
            eng.toolbar_excluded_from_capture,
            eng.has_active_animations(),
            should_exit_text,
        )
    };

    if need_exit_text {
        exit_text_focus_mode(
            hwnd,
            &mut st.text_focus_active,
            &mut st.pending_high_surrogate,
        );
    }

    let effective_click_through = click_through || !overlay_visible;
    if effective_click_through != st.last_effective_click_through {
        apply_click_through(hwnd, effective_click_through);
        if let Some(wt) = st.wintab.as_ref() {
            wt.set_overlap(overlay_visible && !effective_click_through);
        }
        st.last_effective_click_through = effective_click_through;
    }
    if overlay_visible != st.last_overlay_visible {
        apply_cloaked(hwnd, !overlay_visible);
        if let Some(tb) = st.toolbar.as_ref() {
            // SAFETY: Show or hide the owned toolbar alongside overlay visibility changes.
            unsafe {
                let _ = ShowWindow(
                    tb.hwnd,
                    if overlay_visible {
                        SW_SHOWNOACTIVATE
                    } else {
                        SW_HIDE
                    },
                );
            }
        }
        if !overlay_visible && let Some(surface) = st.surface.as_ref() {
            surface.trim_gpu_memory();
        }
        if let Some(wt) = st.wintab.as_ref() {
            wt.set_overlap(overlay_visible && !effective_click_through);
        }
        st.last_overlay_visible = overlay_visible;
    }
    if excluded != st.last_toolbar_excluded {
        if let Some(tb) = st.toolbar.as_ref() {
            let vis = if excluded {
                CaptureVisibility::ExcludedFromCapture
            } else {
                CaptureVisibility::VisibleInCapture
            };
            apply_capture_visibility(tb.hwnd, vis);
        }
        st.last_toolbar_excluded = excluded;
    }

    let canvas_active = overlay_visible && !click_through;
    if canvas_active != st.canvas_hotkeys_registered {
        sync_canvas_hotkeys(hwnd, st, canvas_active);
    }

    sync_animation_timer(hwnd, &mut st.timer_active, has_animations);

    if let Some(tb) = st.toolbar.as_ref() {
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
        KeyCode::K => u32::from(b'K'),
        KeyCode::L => u32::from(b'L'),
        KeyCode::M => u32::from(b'M'),
        KeyCode::N => u32::from(b'N'),
        KeyCode::O => u32::from(b'O'),
        KeyCode::P => u32::from(b'P'),
        KeyCode::R => u32::from(b'R'),
        KeyCode::S => u32::from(b'S'),
        KeyCode::T => u32::from(b'T'),
        KeyCode::U => u32::from(b'U'),
        KeyCode::W => u32::from(b'W'),
        KeyCode::X => u32::from(b'X'),
        KeyCode::Y => u32::from(b'Y'),
        KeyCode::Z => u32::from(b'Z'),
        KeyCode::Digit1 => u32::from(b'1'),
        KeyCode::Digit2 => u32::from(b'2'),
        KeyCode::Digit3 => u32::from(b'3'),
        KeyCode::Digit4 => u32::from(b'4'),
        KeyCode::Digit5 => u32::from(b'5'),
        KeyCode::Digit6 => u32::from(b'6'),
        KeyCode::Digit7 => u32::from(b'7'),
        KeyCode::Digit8 => u32::from(b'8'),
        KeyCode::BracketLeft => u32::from(VK_OEM_4.0),
        KeyCode::BracketRight => u32::from(VK_OEM_6.0),
        KeyCode::PageUp => u32::from(VK_PRIOR.0),
        KeyCode::PageDown => u32::from(VK_NEXT.0),
        KeyCode::F8 => u32::from(VK_F8.0),
        KeyCode::F9 => u32::from(VK_F9.0),
        KeyCode::F10 => u32::from(VK_F10.0),
        KeyCode::F11 => u32::from(VK_F11.0),
        KeyCode::F12 => u32::from(VK_F12.0),
        KeyCode::Space => u32::from(VK_SPACE.0),
        KeyCode::Escape => u32::from(VK_ESCAPE.0),
    }
}

fn binding_to_win32_mods(binding: HotkeyBinding) -> HOT_KEY_MODIFIERS {
    let mut mods = MOD_NOREPEAT;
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

/// Shell-level toggles remain globally active even when the overlay is hidden or click-through
/// so users can always summon CapInk without hijacking VS Code / Chrome editing shortcuts.
pub(crate) fn is_shell_global_hotkey(action: Action) -> bool {
    matches!(
        action,
        Action::ToggleOverlay
            | Action::ToggleClickThrough
            | Action::ToggleToolbarCaptureVisibility
            | Action::ToggleFreezeZoom
            | Action::ScreenshotClipboard
            | Action::ExportPdf
    )
}

fn register_hotkeys_matching(
    hwnd: HWND,
    profile: &HotkeyProfile,
    want_shell: bool,
    start_id: i32,
    out: &mut BTreeMap<i32, Action>,
) {
    let mut id = start_id;
    for (&action, &binding) in &profile.bindings {
        if is_shell_global_hotkey(action) != want_shell {
            continue;
        }
        let mods = binding_to_win32_mods(binding);
        let vk = keycode_to_vk(binding.key);
        // SAFETY: Registering global hotkey associated with `hwnd`.
        if unsafe { RegisterHotKey(Some(hwnd), id, mods, vk) }.is_ok() {
            out.insert(id, action);
            id += 1;
        }
    }
}

fn sync_canvas_hotkeys(hwnd: HWND, st: &mut OverlayState, canvas_active: bool) {
    let Some(profile) = st.hotkey_profile.as_ref() else {
        st.canvas_hotkeys_registered = false;
        return;
    };
    let canvas_ids: Vec<i32> = st
        .hotkey_actions
        .iter()
        .filter_map(|(&id, &act)| (!is_shell_global_hotkey(act)).then_some(id))
        .collect();
    for id in canvas_ids {
        // SAFETY: Unregistering canvas-editing global hotkey when overlay hides or enters click-through.
        unsafe {
            let _ = UnregisterHotKey(Some(hwnd), id);
        }
        st.hotkey_actions.remove(&id);
    }

    if canvas_active {
        register_hotkeys_matching(
            hwnd,
            profile,
            false,
            CANVAS_HOTKEY_ID_BASE,
            &mut st.hotkey_actions,
        );
    }
    st.canvas_hotkeys_registered = canvas_active;
}

fn unregister_all_hotkeys(hwnd: HWND, map: &mut BTreeMap<i32, Action>) {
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

pub(crate) fn format_export_pdf_filename(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let rem = unix_secs % 86_400;
    let hour = rem / 3_600;
    let min = (rem % 3_600) / 60;
    let sec = rem % 60;

    // Howard Hinnant's civil-from-days algorithm (UTC calendar date)
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);

    format!("capink-{year:04}{month:02}{day:02}-{hour:02}{min:02}{sec:02}.pdf")
}

fn default_export_pdf_path() -> PathBuf {
    let unix_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let filename = format_export_pdf_filename(unix_secs);

    let base_dir = std::env::var_os("USERPROFILE")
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
        .unwrap_or_else(std::env::temp_dir);

    base_dir.join(filename)
}

fn switch_to_monitor(hwnd: HWND, st: &mut OverlayState, idx: usize) {
    let mons = enumerate_monitors();
    if !mons.is_empty() {
        st.monitors = mons;
    }
    let Some(&updated) = st.monitors.get(idx) else {
        return;
    };
    st.active_monitor_idx = idx;
    st.monitor = updated;
    let phys_w = updated.physical_width();
    let phys_h = updated.physical_height();
    {
        let mut eng = st.engine.lock();
        eng.set_monitor(updated);
        eng.mark_all_dirty();
        if let Some(surface) = st.surface.as_mut() {
            let _ = surface.resize(phys_w, phys_h, updated.dpi_scale);
            st.surface_dims = (phys_w, phys_h);
            render_surface_and_record(surface, &mut eng);
        }
    }
    // SAFETY: Updating overlay window origin & physical dimensions to match selected monitor.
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
    if let Some(tb) = st.toolbar.as_ref() {
        reposition_toolbar_to_monitor(tb.hwnd, updated);
    }
    if let Some(wt) = st.wintab.as_mut() {
        wt.update_output_rect(updated);
    }
    sync_overlay_and_toolbar(hwnd, st);
}

fn dispatch_action(hwnd: HWND, st: &mut OverlayState, action: Action) {
    match action {
        Action::ToggleOverlay => {
            let mut eng = st.engine.lock();
            eng.overlay_visible = !eng.overlay_visible;
        }
        Action::ToggleClickThrough => {
            let mut eng = st.engine.lock();
            eng.click_through = !eng.click_through;
        }
        Action::ToggleToolbarCaptureVisibility => {
            let mut eng = st.engine.lock();
            eng.toolbar_excluded_from_capture = !eng.toolbar_excluded_from_capture;
        }
        Action::ClearBoard => {
            st.engine.lock().clear();
        }
        Action::Undo => {
            let _ = st.engine.lock().undo();
        }
        Action::Redo => {
            let _ = st.engine.lock().redo();
        }
        Action::SelectTool(tool) => {
            st.engine.lock().active_tool = tool;
        }
        Action::CycleColor => {
            let mut eng = st.engine.lock();
            if !st.palette.is_empty() {
                let pos = st
                    .palette
                    .iter()
                    .position(|&c| c == eng.active_color)
                    .unwrap_or(0);
                eng.active_color = st.palette[(pos + 1) % st.palette.len()];
            }
        }
        Action::ToggleWhiteboard => {
            let mut eng = st.engine.lock();
            let next = if eng.doc.mode == BoardMode::Whiteboard {
                BoardMode::Transparent
            } else {
                BoardMode::Whiteboard
            };
            eng.set_board_mode(next);
        }
        Action::ToggleBlackboard => {
            let mut eng = st.engine.lock();
            let next = if eng.doc.mode == BoardMode::Blackboard {
                BoardMode::Transparent
            } else {
                BoardMode::Blackboard
            };
            eng.set_board_mode(next);
        }
        Action::ToggleFreezeZoom => {
            let currently_frozen = {
                let eng = st.engine.lock();
                eng.frozen_frame.is_some()
                    || eng.zoom_scale > 1.05
                    || eng.doc.mode == BoardMode::FrozenScreen
            };
            if currently_frozen {
                let mut eng = st.engine.lock();
                eng.set_frozen_frame(None);
                eng.set_zoom(1.0, (0.5, 0.5));
                if eng.doc.mode == BoardMode::FrozenScreen {
                    eng.set_board_mode(BoardMode::Transparent);
                }
            } else {
                // Cloak overlay & hide toolbar briefly so BitBlt captures the clean underlying desktop.
                apply_cloaked(hwnd, true);
                if let Some(tb) = st.toolbar.as_ref() {
                    // SAFETY: Temporarily hiding toolbar during desktop Freeze+Zoom capture.
                    unsafe {
                        let _ = ShowWindow(tb.hwnd, SW_HIDE);
                    }
                }
                // SAFETY: Ensuring DWM commits the cloaked state before GDI BitBlt runs.
                unsafe {
                    let _ = DwmFlush();
                }

                let snap = capture_screen_region(
                    st.monitor.phys_x,
                    st.monitor.phys_y,
                    st.monitor.physical_width(),
                    st.monitor.physical_height(),
                );

                let overlay_visible = st.engine.lock().overlay_visible;
                apply_cloaked(hwnd, !overlay_visible);
                if overlay_visible && let Some(tb) = st.toolbar.as_ref() {
                    // SAFETY: Restoring toolbar without stealing focus.
                    unsafe {
                        let _ = ShowWindow(tb.hwnd, SW_SHOWNOACTIVATE);
                    }
                }

                if let Ok(snap) = snap {
                    let mut eng = st.engine.lock();
                    eng.set_frozen_frame(Some(FrozenFrame {
                        width: snap.width,
                        height: snap.height,
                        rgba: snap.rgba,
                    }));
                    eng.set_board_mode(BoardMode::FrozenScreen);
                    eng.set_zoom(2.0, (0.5, 0.5));
                }
            }
        }
        Action::ToggleFadingInk => {
            let mut eng = st.engine.lock();
            eng.fading_ink_enabled = !eng.fading_ink_enabled;
        }
        Action::ScreenshotClipboard => {
            if let Ok(snap) = capture_screen_region(
                st.monitor.phys_x,
                st.monitor.phys_y,
                st.monitor.physical_width(),
                st.monitor.physical_height(),
            ) {
                let _ = copy_rgba_to_clipboard(snap.width, snap.height, &snap.rgba);
            }
        }
        Action::ExportPdf => {
            let (pages, w, h) = {
                let eng = st.engine.lock();
                (
                    eng.export_deck_pages(),
                    eng.doc.monitor.width as f32,
                    eng.doc.monitor.height as f32,
                )
            };
            let pdf = export_deck_to_pdf(&pages, w, h);
            let out_path = default_export_pdf_path();
            let _ = std::fs::write(out_path, pdf);
        }
        Action::NextPage => {
            let _ = st.engine.lock().next_page();
        }
        Action::PrevPage => {
            let _ = st.engine.lock().prev_page();
        }
        Action::NewPage => {
            let _ = st.engine.lock().add_page();
        }
        Action::IncreaseWidth => {
            let mut eng = st.engine.lock();
            eng.config.base_pen_width_dip = (eng.config.base_pen_width_dip + 1.0).clamp(0.5, 64.0);
        }
        Action::DecreaseWidth => {
            let mut eng = st.engine.lock();
            eng.config.base_pen_width_dip = (eng.config.base_pen_width_dip - 1.0).clamp(0.5, 64.0);
        }
    }

    sync_overlay_and_toolbar(hwnd, st);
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
    let mut clean_cfg = config.clone();
    clean_cfg.sanitize();

    let mons = enumerate_monitors();
    let primary = mons[0];
    {
        let mut eng = engine.lock();
        eng.set_monitor(primary);
        eng.apply_app_config(&clean_cfg);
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
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinstance.into(),
            hCursor: LoadCursorW(None, IDC_CROSS).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let hotkey_profile = if clean_cfg.hotkeys.global_enabled {
            Some(
                clean_cfg
                    .hotkeys
                    .resolve_profile()
                    .unwrap_or_else(|_| HotkeyProfile::default_for(clean_cfg.hotkeys.layout)),
            )
        } else {
            None
        };

        let mut init_state = Some(Box::new(OverlayState {
            engine: Arc::clone(&engine),
            monitors: mons,
            active_monitor_idx: 0,
            monitor: primary,
            surface: None,
            surface_dims: (primary.physical_width(), primary.physical_height()),
            mouse_down: false,
            last_mouse_norm: (0.5, 0.5),
            active_pen_contact: None,
            decoded_scratch: Vec::with_capacity(16),
            hist_scratch: Vec::with_capacity(16),
            pending_high_surrogate: None,
            toolbar: None,
            tray: None,
            wintab: None,
            tablet_backend: clean_cfg.input.tablet_backend,
            last_wintab_packet_us: 0,
            palette: clean_cfg.palette.colors.clone(),
            hotkey_profile,
            hotkey_actions: BTreeMap::new(),
            canvas_hotkeys_registered: false,
            timer_active: false,
            text_focus_active: false,
            last_effective_click_through: init_effective_ct,
            last_overlay_visible: init_visible,
            last_toolbar_excluded: init_excluded,
            app_icon: create_embedded_app_icon(),
        }));

        let mut ex_style =
            WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        if init_effective_ct {
            ex_style |= WS_EX_TRANSPARENT;
        }

        let hwnd = CreateWindowExW(
            ex_style,
            class_name,
            w!("CapInk Overlay"),
            WS_POPUP,
            primary.phys_x,
            primary.phys_y,
            primary.physical_width() as i32,
            primary.physical_height() as i32,
            None,
            None,
            Some(hinstance.into()),
            Some((&mut init_state as *mut Option<Box<OverlayState>>).cast()),
        )
        .map_err(|e| PlatformError::Os(e.to_string()))?;

        if !init_visible {
            apply_cloaked(hwnd, true);
        }

        let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
        if !state_ptr.is_null() {
            let st = &mut *state_ptr;
            st.toolbar = ToolbarWindow::create_with_config(
                hinstance.into(),
                Arc::clone(&engine),
                hwnd,
                primary,
                clean_cfg.toolbar.clone(),
                clean_cfg.palette.colors.clone(),
                config_path,
            )
            .ok();
            if !init_visible && let Some(tb) = st.toolbar.as_ref() {
                let _ = ShowWindow(tb.hwnd, SW_HIDE);
            }

            st.tray = TrayIcon::create(hwnd).ok();

            if clean_cfg.input.tablet_backend != TabletBackend::WindowsInk {
                st.wintab = WintabContext::open_for_monitor(hwnd, primary);
                if let Some(wt) = st.wintab.as_ref() {
                    wt.set_overlap(init_visible && !init_effective_ct);
                }
            }

            if let Some(profile) = st.hotkey_profile.clone() {
                register_hotkeys_matching(
                    hwnd,
                    &profile,
                    true,
                    SHELL_HOTKEY_ID_BASE,
                    &mut st.hotkey_actions,
                );
                if init_canvas_hotkeys {
                    register_hotkeys_matching(
                        hwnd,
                        &profile,
                        false,
                        CANVAS_HOTKEY_ID_BASE,
                        &mut st.hotkey_actions,
                    );
                    st.canvas_hotkeys_registered = true;
                }
            }
        }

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
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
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

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        // SAFETY: Moving boxed `OverlayState` from `CREATESTRUCTW.lpCreateParams` into `GWLP_USERDATA`.
        unsafe {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            let init_ptr = cs.lpCreateParams as *mut Option<Box<OverlayState>>;
            if !init_ptr.is_null()
                && let Some(mut boxed) = (*init_ptr).take()
            {
                let pw = boxed.monitor.physical_width();
                let ph = boxed.monitor.physical_height();
                boxed.surface = WindowsD2dSurface::new(hwnd, pw, ph, boxed.monitor.dpi_scale).ok();
                boxed.surface_dims = (pw, ph);
                if let Some(surface) = boxed.surface.as_mut() {
                    let mut eng = boxed.engine.lock();
                    render_surface_and_record(surface, &mut eng);
                }
                if let Some(hicon) = boxed.app_icon {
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
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(boxed) as isize);
                OVERLAY_HWND.store(hwnd.0 as isize, Ordering::Release);
            }
        }
        return LRESULT(0);
    }

    if msg == WM_NCDESTROY {
        OVERLAY_HWND.store(0, Ordering::Release);
        // SAFETY: Reclaiming and dropping `OverlayState` stored in `GWLP_USERDATA`.
        unsafe {
            let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
            if !state_ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let mut boxed = Box::from_raw(state_ptr);
                if let Some(hicon) = boxed.app_icon.take() {
                    let _ = DestroyIcon(hicon);
                }
                drop(boxed);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }

    // SAFETY: Reading state pointer stored in GWLP_USERDATA during WM_CREATE.
    let state_ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState };
    if state_ptr.is_null() {
        // SAFETY: Forwarding messages before WM_CREATE / after WM_NCDESTROY to default Win32 proc.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `state_ptr` is uniquely owned by `hwnd` on the UI thread until `WM_NCDESTROY`.
    let st = unsafe { &mut *state_ptr };

    match msg {
        WM_TABLET_QUERYSYSTEMGESTURESTATUS => {
            // Suppress Windows press-and-hold / flicks so pen strokes have zero artificial delay.
            LRESULT(0x0000_0001 | 0x0000_0100 | 0x0001_0000)
        }
        WM_SETCURSOR => {
            let hit = (lparam.0 & 0xFFFF) as u32;
            if hit == HTCLIENT {
                let is_text = st.engine.lock().active_tool == ToolKind::TextBlock;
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
                if let Some(surface) = st.surface.as_mut() {
                    let mut eng = st.engine.lock();
                    render_surface_and_record(surface, &mut eng);
                }
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_APP_SYNC_AND_RENDER => {
            sync_overlay_and_toolbar(hwnd, st);
            LRESULT(0)
        }
        WM_APP_EXEC_ACTION => {
            match wparam.0 {
                EXEC_ACTION_TOGGLE_FREEZE_ZOOM => {
                    dispatch_action(hwnd, st, Action::ToggleFreezeZoom);
                }
                EXEC_ACTION_TOGGLE_OVERLAY => {
                    dispatch_action(hwnd, st, Action::ToggleOverlay);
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
        WM_HOTKEY => {
            if let Some(&action) = st.hotkey_actions.get(&(wparam.0 as i32)) {
                dispatch_action(hwnd, st, action);
            }
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let tray_event = (lparam.0 as u32) & 0xFFFF;
            if tray_event == WM_LBUTTONDBLCLK {
                dispatch_action(hwnd, st, Action::ToggleOverlay);
            } else if tray_event == WM_RBUTTONUP || tray_event == WM_CONTEXTMENU {
                let live_mons = enumerate_monitors();
                if !live_mons.is_empty() {
                    st.monitors = live_mons;
                    st.active_monitor_idx = st
                        .active_monitor_idx
                        .min(st.monitors.len().saturating_sub(1));
                }
                let menu_state = {
                    let eng = st.engine.lock();
                    TrayMenuState {
                        overlay_visible: eng.overlay_visible,
                        click_through: eng.click_through,
                        toolbar_excluded_from_capture: eng.toolbar_excluded_from_capture,
                        frozen: eng.frozen_frame.is_some() || eng.zoom_scale > 1.05,
                        monitor_count: st.monitors.len(),
                        active_monitor_idx: st.active_monitor_idx,
                    }
                };
                if let Some(action) = TrayIcon::show_context_menu(hwnd, menu_state) {
                    match action {
                        TrayAction::ToggleOverlay => {
                            dispatch_action(hwnd, st, Action::ToggleOverlay);
                        }
                        TrayAction::ToggleClickThrough => {
                            dispatch_action(hwnd, st, Action::ToggleClickThrough);
                        }
                        TrayAction::ToggleToolbarCaptureVisibility => {
                            dispatch_action(hwnd, st, Action::ToggleToolbarCaptureVisibility);
                        }
                        TrayAction::ToggleFreezeZoom => {
                            dispatch_action(hwnd, st, Action::ToggleFreezeZoom);
                        }
                        TrayAction::ScreenshotClipboard => {
                            dispatch_action(hwnd, st, Action::ScreenshotClipboard);
                        }
                        TrayAction::ExportPdf => {
                            dispatch_action(hwnd, st, Action::ExportPdf);
                        }
                        TrayAction::ClearBoard => {
                            dispatch_action(hwnd, st, Action::ClearBoard);
                        }
                        TrayAction::SwitchMonitor(idx) => {
                            switch_to_monitor(hwnd, st, idx);
                        }
                        TrayAction::Quit => {
                            // SAFETY: Closing CapInk via tray Quit menu item.
                            unsafe {
                                let _ = DestroyWindow(hwnd);
                            }
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == ANIMATION_TIMER_ID {
                let ts = qpc_now_us();
                let has_animations = {
                    let mut eng = st.engine.lock();
                    if eng.tick(ts)
                        && let Some(surface) = st.surface.as_mut()
                    {
                        render_surface_and_record(surface, &mut eng);
                    }
                    eng.has_active_animations()
                };
                sync_animation_timer(hwnd, &mut st.timer_active, has_animations);
            }
            LRESULT(0)
        }
        WT_PROXIMITY => {
            if !is_wintab_proximity_entering(lparam) {
                st.engine.lock().set_pen_proximity(false, qpc_now_us());
            }
            LRESULT(0)
        }
        WT_PACKET => {
            let ts = qpc_now_us();
            let decoded_opt = st
                .wintab
                .as_mut()
                .and_then(|wt| wt.decode_packet(hwnd, st.monitor, wparam, lparam, ts));
            if let Some(decoded) = decoded_opt {
                st.last_wintab_packet_us = decoded.sample.timestamp_us;
                let (shift_held, ctrl_held) = modifier_keys_held();
                let mut enter_text = false;
                let has_animations = {
                    let mut eng = st.engine.lock();
                    if decoded.is_hover {
                        eng.set_pen_proximity(true, decoded.sample.timestamp_us);
                    } else {
                        if matches!(decoded.phase, PointerPhase::Up) {
                            st.active_pen_contact = None;
                        } else {
                            st.active_pen_contact =
                                Some((decoded.source, decoded.button, decoded.sample));
                        }
                        eng.handle_pointer_with_mods(
                            decoded.source,
                            decoded.button,
                            decoded.phase,
                            decoded.sample,
                            shift_held,
                            ctrl_held,
                        );
                        enter_text = eng.active_text_session().is_some();
                    }
                    if let Some(surface) = st.surface.as_mut() {
                        render_surface_and_record(surface, &mut eng);
                    }
                    eng.has_active_animations()
                };
                if enter_text {
                    enter_text_focus_mode(hwnd, &mut st.text_focus_active);
                }
                sync_animation_timer(hwnd, &mut st.timer_active, has_animations);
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
            let mut decoded_list = std::mem::take(&mut st.decoded_scratch);
            let mut hist_scratch = std::mem::take(&mut st.hist_scratch);
            decode_wm_pointer_into(
                hwnd,
                st.monitor,
                wparam,
                lparam,
                ts,
                fallback_phase,
                &mut decoded_list,
                &mut hist_scratch,
            );
            st.hist_scratch = hist_scratch;

            if !decoded_list.is_empty() {
                let (shift_held, ctrl_held) = modifier_keys_held();
                let suppress_wm_pointer_pen = match st.tablet_backend {
                    TabletBackend::Wintab => st.wintab.is_some(),
                    TabletBackend::Auto => {
                        st.wintab.is_some() && ts.saturating_sub(st.last_wintab_packet_us) < 250_000
                    }
                    TabletBackend::WindowsInk | TabletBackend::PointerEvents => false,
                };

                let mut enter_text = false;
                let has_animations = {
                    let mut eng = st.engine.lock();
                    for decoded in &decoded_list {
                        if suppress_wm_pointer_pen && decoded.source == PointerSource::Pen {
                            continue;
                        }
                        if decoded.is_hover {
                            if decoded.source == PointerSource::Pen {
                                eng.set_pen_proximity(true, decoded.sample.timestamp_us);
                            }
                        } else {
                            if matches!(decoded.phase, PointerPhase::Up) {
                                st.active_pen_contact = None;
                            } else {
                                st.active_pen_contact =
                                    Some((decoded.source, decoded.button, decoded.sample));
                            }
                            eng.handle_pointer_with_mods(
                                decoded.source,
                                decoded.button,
                                decoded.phase,
                                decoded.sample,
                                shift_held,
                                ctrl_held,
                            );
                            if eng.active_text_session().is_some() {
                                enter_text = true;
                            }
                        }
                    }
                    if let Some(surface) = st.surface.as_mut() {
                        render_surface_and_record(surface, &mut eng);
                    }
                    eng.has_active_animations()
                };
                if enter_text {
                    enter_text_focus_mode(hwnd, &mut st.text_focus_active);
                }
                sync_animation_timer(hwnd, &mut st.timer_active, has_animations);
            }
            st.decoded_scratch = decoded_list;
            LRESULT(0)
        }
        WM_POINTERLEAVE => {
            let pointer_id = (wparam.0 & 0xFFFF) as u32;
            let mut ptr_type = windows::Win32::UI::WindowsAndMessaging::POINTER_INPUT_TYPE(0);
            // SAFETY: Checking pointer type on leave so pen proximity clears when stylus leaves digitizer range.
            if unsafe { GetPointerType(pointer_id, &mut ptr_type) }.is_ok() && ptr_type == PT_PEN {
                st.engine.lock().set_pen_proximity(false, qpc_now_us());
            }
            LRESULT(0)
        }
        WM_POINTERCAPTURECHANGED | WM_CAPTURECHANGED => {
            let ts = qpc_now_us();
            let (shift_held, ctrl_held) = modifier_keys_held();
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
                let has_animations = {
                    let mut eng = st.engine.lock();
                    if let Some((src, btn, mut last_sample)) = pending_pen {
                        last_sample.timestamp_us = ts;
                        eng.handle_pointer_with_mods(
                            src,
                            btn,
                            PointerPhase::Up,
                            last_sample,
                            shift_held,
                            ctrl_held,
                        );
                    }
                    if let Some((nx, ny)) = pending_mouse {
                        eng.handle_pointer_with_mods(
                            PointerSource::Mouse,
                            PenButton::Primary,
                            PointerPhase::Up,
                            PointSample::new(nx, ny, 0.5, ts),
                            shift_held,
                            ctrl_held,
                        );
                    }
                    if let Some(surface) = st.surface.as_mut() {
                        render_surface_and_record(surface, &mut eng);
                    }
                    eng.has_active_animations()
                };
                sync_animation_timer(hwnd, &mut st.timer_active, has_animations);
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

            let phase = match msg {
                WM_LBUTTONDOWN => {
                    if !st.mouse_down {
                        // SAFETY: Capturing mouse until WM_LBUTTONUP/WM_CAPTURECHANGED so drags outside don't hang.
                        unsafe {
                            let _ = SetCapture(hwnd);
                        }
                        st.mouse_down = true;
                    }
                    PointerPhase::Down
                }
                WM_LBUTTONUP => {
                    if !st.mouse_down {
                        return LRESULT(0);
                    }
                    st.mouse_down = false;
                    // SAFETY: Releasing mouse capture on button up.
                    unsafe {
                        let _ = ReleaseCapture();
                    }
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
            st.last_mouse_norm = (nx, ny);
            let ts = qpc_now_us();
            let (shift_held, ctrl_held) = modifier_keys_held();

            let mut enter_text = false;
            let has_animations = {
                let mut eng = st.engine.lock();
                eng.handle_pointer_with_mods(
                    PointerSource::Mouse,
                    PenButton::Primary,
                    phase,
                    PointSample::new(nx, ny, 0.5, ts),
                    shift_held,
                    ctrl_held,
                );
                if eng.active_text_session().is_some() {
                    enter_text = true;
                }
                if let Some(surface) = st.surface.as_mut() {
                    render_surface_and_record(surface, &mut eng);
                }
                eng.has_active_animations()
            };
            if enter_text {
                enter_text_focus_mode(hwnd, &mut st.text_focus_active);
            }
            sync_animation_timer(hwnd, &mut st.timer_active, has_animations);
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
            let nx = (pt.x as f32 / st.monitor.physical_width() as f32).clamp(0.0, 1.0);
            let ny = (pt.y as f32 / st.monitor.physical_height() as f32).clamp(0.0, 1.0);

            let changed = {
                let mut eng = st.engine.lock();
                if eng.frozen_frame.is_some() || eng.zoom_scale > 1.05 || ctrl_held {
                    let factor = if delta > 0 { 1.15 } else { 1.0 / 1.15 };
                    let next = (eng.zoom_scale * factor).clamp(1.0, 8.0);
                    eng.set_zoom(next, (nx, ny));
                    if let Some(surface) = st.surface.as_mut() {
                        render_surface_and_record(surface, &mut eng);
                    }
                    true
                } else {
                    false
                }
            };
            if changed && let Some(tb) = st.toolbar.as_ref() {
                // SAFETY: Updating toolbar Freeze+Zoom button highlight after zoom scale change.
                unsafe {
                    let _ = InvalidateRect(Some(tb.hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_CHAR => {
            let code_unit = (wparam.0 & 0xFFFF) as u16;
            if let Some(ch) = decode_utf16_wm_char(code_unit, &mut st.pending_high_surrogate)
                && !ch.is_control()
            {
                let mut eng = st.engine.lock();
                if eng.active_text_session().is_some() {
                    eng.text_insert_char(ch);
                    if let Some(surface) = st.surface.as_mut() {
                        render_surface_and_record(surface, &mut eng);
                    }
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = (wparam.0 & 0xFFFF) as u16;
            let mut should_exit_text = false;
            {
                let mut eng = st.engine.lock();
                if eng.active_text_session().is_some() {
                    if vk == VK_BACK.0 {
                        eng.text_backspace();
                    } else if vk == VK_RETURN.0 {
                        let (shift_held, ctrl_held) = modifier_keys_held();
                        if shift_held || ctrl_held {
                            eng.text_newline();
                        } else {
                            let _ = eng.commit_text_edit();
                            should_exit_text = true;
                        }
                    } else if vk == VK_ESCAPE.0 {
                        eng.cancel_text_edit();
                        should_exit_text = true;
                    }
                    if let Some(surface) = st.surface.as_mut() {
                        render_surface_and_record(surface, &mut eng);
                    }
                }
            }
            if should_exit_text {
                exit_text_focus_mode(
                    hwnd,
                    &mut st.text_focus_active,
                    &mut st.pending_high_surrogate,
                );
            }
            LRESULT(0)
        }
        WM_KILLFOCUS => {
            if st.text_focus_active {
                {
                    let mut eng = st.engine.lock();
                    if eng.active_text_session().is_some() {
                        let _ = eng.commit_text_edit();
                    }
                    if let Some(surface) = st.surface.as_mut() {
                        render_surface_and_record(surface, &mut eng);
                    }
                }
                exit_text_focus_mode(
                    hwnd,
                    &mut st.text_focus_active,
                    &mut st.pending_high_surrogate,
                );
            }
            LRESULT(0)
        }
        WM_SIZE => {
            let w = (lparam.0 & 0xFFFF) as u32;
            let h = ((lparam.0 >> 16) & 0xFFFF) as u32;
            if w > 0 && h > 0 && st.surface_dims != (w, h) {
                let mut eng = st.engine.lock();
                eng.mark_all_dirty();
                if let Some(surface) = st.surface.as_mut() {
                    let _ = surface.resize(w, h, st.monitor.dpi_scale);
                    st.surface_dims = (w, h);
                    render_surface_and_record(surface, &mut eng);
                }
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam.0 & 0xFFFF) as u32).max(96) as f32 / 96.0;
            // SAFETY: `lparam` points to Windows-suggested RECT for the new DPI.
            let suggested = unsafe { &*(lparam.0 as *const RECT) };
            let phys_w = (suggested.right - suggested.left).max(1) as u32;
            let phys_h = (suggested.bottom - suggested.top).max(1) as u32;
            let dip_x = ((suggested.left as f32) / new_dpi).round() as i32;
            let dip_y = ((suggested.top as f32) / new_dpi).round() as i32;
            let dip_w = ((phys_w as f32) / new_dpi).round().max(1.0) as u32;
            let dip_h = ((phys_h as f32) / new_dpi).round().max(1.0) as u32;

            if let Ok(updated) = MonitorRect::with_physical_bounds(
                st.monitor.id,
                dip_x,
                dip_y,
                dip_w,
                dip_h,
                suggested.left,
                suggested.top,
                phys_w,
                phys_h,
                new_dpi,
            ) {
                st.monitor = updated;
                let mut eng = st.engine.lock();
                eng.set_monitor(updated);
                if let Some(surface) = st.surface.as_mut() {
                    let _ = surface.resize(phys_w, phys_h, new_dpi);
                    st.surface_dims = (phys_w, phys_h);
                    render_surface_and_record(surface, &mut eng);
                }
                if let Some(wt) = st.wintab.as_mut() {
                    wt.update_output_rect(updated);
                }
            }
            // SAFETY: Repositions overlay window without activation.
            unsafe {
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
        WM_DISPLAYCHANGE => {
            let mons = enumerate_monitors();
            if !mons.is_empty() {
                st.monitors = mons;
            }
            st.active_monitor_idx = st
                .active_monitor_idx
                .min(st.monitors.len().saturating_sub(1));
            let updated = st.monitors[st.active_monitor_idx];
            st.monitor = updated;
            let phys_w = updated.physical_width();
            let phys_h = updated.physical_height();
            {
                let mut eng = st.engine.lock();
                eng.set_monitor(updated);
                if let Some(surface) = st.surface.as_mut() {
                    let _ = surface.resize(phys_w, phys_h, updated.dpi_scale);
                    st.surface_dims = (phys_w, phys_h);
                    render_surface_and_record(surface, &mut eng);
                }
            }
            if let Some(wt) = st.wintab.as_mut() {
                wt.update_output_rect(updated);
            }
            if let Some(tb) = st.toolbar.as_ref() {
                reposition_toolbar_to_monitor(tb.hwnd, updated);
            }
            // SAFETY: Updating overlay bounds to match new display geometry.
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
            LRESULT(0)
        }
        WM_DESTROY => {
            OVERLAY_HWND.store(0, Ordering::Release);
            unregister_all_hotkeys(hwnd, &mut st.hotkey_actions);
            st.canvas_hotkeys_registered = false;
            if st.timer_active {
                // SAFETY: Killing active animation timer prior to window destruction.
                unsafe {
                    let _ = KillTimer(Some(hwnd), ANIMATION_TIMER_ID);
                }
                st.timer_active = false;
            }
            // SAFETY: Terminating overlay message loop cleanly.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: Forwarding unhandled window messages to default Win32 proc.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use capink_core::{KeyboardLayout, Modifiers, MonitorId};
    use std::collections::HashSet;

    #[test]
    fn keycode_to_vk_maps_all_42_variants_to_distinct_win32_vks() {
        let all_keys: [(KeyCode, u32); 42] = [
            (KeyCode::A, u32::from(b'A')),
            (KeyCode::B, u32::from(b'B')),
            (KeyCode::C, u32::from(b'C')),
            (KeyCode::D, u32::from(b'D')),
            (KeyCode::E, u32::from(b'E')),
            (KeyCode::F, u32::from(b'F')),
            (KeyCode::G, u32::from(b'G')),
            (KeyCode::H, u32::from(b'H')),
            (KeyCode::I, u32::from(b'I')),
            (KeyCode::K, u32::from(b'K')),
            (KeyCode::L, u32::from(b'L')),
            (KeyCode::M, u32::from(b'M')),
            (KeyCode::N, u32::from(b'N')),
            (KeyCode::O, u32::from(b'O')),
            (KeyCode::P, u32::from(b'P')),
            (KeyCode::R, u32::from(b'R')),
            (KeyCode::S, u32::from(b'S')),
            (KeyCode::T, u32::from(b'T')),
            (KeyCode::U, u32::from(b'U')),
            (KeyCode::W, u32::from(b'W')),
            (KeyCode::X, u32::from(b'X')),
            (KeyCode::Y, u32::from(b'Y')),
            (KeyCode::Z, u32::from(b'Z')),
            (KeyCode::Digit1, u32::from(b'1')),
            (KeyCode::Digit2, u32::from(b'2')),
            (KeyCode::Digit3, u32::from(b'3')),
            (KeyCode::Digit4, u32::from(b'4')),
            (KeyCode::Digit5, u32::from(b'5')),
            (KeyCode::Digit6, u32::from(b'6')),
            (KeyCode::Digit7, u32::from(b'7')),
            (KeyCode::Digit8, u32::from(b'8')),
            (KeyCode::BracketLeft, u32::from(VK_OEM_4.0)),
            (KeyCode::BracketRight, u32::from(VK_OEM_6.0)),
            (KeyCode::PageUp, u32::from(VK_PRIOR.0)),
            (KeyCode::PageDown, u32::from(VK_NEXT.0)),
            (KeyCode::F8, u32::from(VK_F8.0)),
            (KeyCode::F9, u32::from(VK_F9.0)),
            (KeyCode::F10, u32::from(VK_F10.0)),
            (KeyCode::F11, u32::from(VK_F11.0)),
            (KeyCode::F12, u32::from(VK_F12.0)),
            (KeyCode::Space, u32::from(VK_SPACE.0)),
            (KeyCode::Escape, u32::from(VK_ESCAPE.0)),
        ];

        let mut seen_vks = HashSet::new();
        for (key, expected_vk) in all_keys {
            let vk = keycode_to_vk(key);
            assert_eq!(vk, expected_vk, "unexpected VK for {key:?}");
            assert_ne!(vk, 0);
            assert!(seen_vks.insert(vk), "duplicate VK {vk:#x} for {key:?}");
        }
        assert_eq!(seen_vks.len(), 42);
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
                let mods = binding_to_win32_mods(*binding);
                assert!((mods.0 & MOD_NOREPEAT.0) != 0);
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
    fn overlay_hwnd_global_starts_zero_and_notify_wakeup_is_safe_noop_when_inactive() {
        assert_eq!(OVERLAY_HWND.load(Ordering::Acquire), 0);
        notify_overlay_wakeup();
        assert_eq!(OVERLAY_HWND.load(Ordering::Acquire), 0);
    }

    #[test]
    fn shell_global_hotkeys_and_canvas_hotkeys_are_partitioned_cleanly() {
        assert!(is_shell_global_hotkey(Action::ToggleOverlay));
        assert!(is_shell_global_hotkey(Action::ToggleClickThrough));
        assert!(is_shell_global_hotkey(
            Action::ToggleToolbarCaptureVisibility
        ));
        assert!(is_shell_global_hotkey(Action::ToggleFreezeZoom));
        assert!(is_shell_global_hotkey(Action::ScreenshotClipboard));
        assert!(is_shell_global_hotkey(Action::ExportPdf));

        // Canvas-editing hotkeys must only be registered when overlay is visible & interactive
        assert!(!is_shell_global_hotkey(Action::Undo));
        assert!(!is_shell_global_hotkey(Action::Redo));
        assert!(!is_shell_global_hotkey(Action::ClearBoard));
        assert!(!is_shell_global_hotkey(Action::SelectTool(ToolKind::Pen)));
        assert!(!is_shell_global_hotkey(Action::CycleColor));
        assert!(!is_shell_global_hotkey(Action::NextPage));
        assert!(!is_shell_global_hotkey(Action::PrevPage));
        assert!(!is_shell_global_hotkey(Action::IncreaseWidth));
        assert!(!is_shell_global_hotkey(Action::DecreaseWidth));
    }

    #[test]
    fn utf16_surrogate_pairs_and_pdf_export_filename_decode_cleanly() {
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

        // 2026-12-06 04:15:15 UTC = 1796530515? Let's verify known epoch 1700000000 = 2023-11-14 22:13:20 UTC
        assert_eq!(
            format_export_pdf_filename(1_700_000_000),
            "capink-20231114-221320.pdf"
        );
        assert_eq!(format_export_pdf_filename(0), "capink-19700101-000000.pdf");
    }
}
