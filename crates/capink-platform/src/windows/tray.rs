use crate::PlatformError;
use capink_core::BoardMode;
use std::mem::size_of;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos,
    HICON, HMENU, IDI_APPLICATION, LR_DEFAULTCOLOR, LoadIconW, MF_CHECKED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, PostMessageW, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, WM_APP, WM_NULL,
};
use windows::core::{PCWSTR, w};

/// Custom window message dispatched when the user interacts with the CapInk system tray icon.
pub const WM_APP_TRAY: u32 = WM_APP + 100;

const EMBEDDED_APP_ICON_PNG: &[u8] = include_bytes!("../../../../assets/icons/capink-32.png");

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
const IDM_SWITCH_MONITOR_BASE: usize = 4100;
const MAX_TRAY_MONITORS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ToggleOverlay,
    ToggleClickThrough,
    ToggleToolbarCaptureVisibility,
    ToggleFreezeZoom,
    SetBoardMode(BoardMode),
    ScreenshotClipboard,
    ExportPdf,
    ExportDiagnostics,
    ClearBoard,
    SwitchMonitor(usize),
    Quit,
}

#[derive(Debug, Clone, Copy)]
pub struct TrayMenuState {
    pub overlay_visible: bool,
    pub click_through: bool,
    pub toolbar_excluded_from_capture: bool,
    pub frozen: bool,
    pub board_mode: BoardMode,
    pub monitor_count: usize,
    pub active_monitor_idx: usize,
}

pub struct TrayIcon {
    nid: NOTIFYICONDATAW,
    added: bool,
    custom_hicon: Option<HICON>,
}

fn build_context_menu(state: TrayMenuState) -> Option<HMENU> {
    // SAFETY: Creating and populating a Win32 popup menu with optional Board Mode and Switch Monitor submenus.
    unsafe {
        let hmenu = CreatePopupMenu().ok()?;
        let check_flag =
            |checked: bool| MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };

        let _ = AppendMenuW(
            hmenu,
            check_flag(state.overlay_visible),
            IDM_TOGGLE_OVERLAY,
            w!("Toggle Overlay"),
        );
        let _ = AppendMenuW(
            hmenu,
            check_flag(state.click_through),
            IDM_TOGGLE_CLICK_THROUGH,
            w!("Toggle Click-Through"),
        );
        let _ = AppendMenuW(
            hmenu,
            check_flag(state.toolbar_excluded_from_capture),
            IDM_TOGGLE_TOOLBAR_CAPTURE,
            w!("Hide Toolbar from Capture"),
        );
        let _ = AppendMenuW(
            hmenu,
            check_flag(state.frozen),
            IDM_FREEZE_ZOOM,
            w!("Freeze + Zoom"),
        );
        if let Ok(hboard_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                hboard_menu,
                check_flag(state.board_mode == BoardMode::Transparent),
                IDM_BOARD_TRANSPARENT,
                w!("Transparent Overlay"),
            );
            let _ = AppendMenuW(
                hboard_menu,
                check_flag(state.board_mode == BoardMode::Whiteboard),
                IDM_BOARD_WHITEBOARD,
                w!("Whiteboard"),
            );
            let _ = AppendMenuW(
                hboard_menu,
                check_flag(state.board_mode == BoardMode::Blackboard),
                IDM_BOARD_BLACKBOARD,
                w!("Blackboard"),
            );
            if AppendMenuW(hmenu, MF_POPUP, hboard_menu.0 as usize, w!("Board Mode")).is_err() {
                let _ = DestroyMenu(hboard_menu);
            }
        }
        if state.monitor_count > 1
            && let Ok(hmon_menu) = CreatePopupMenu()
        {
            let count = state.monitor_count.min(MAX_TRAY_MONITORS);
            for idx in 0..count {
                let label = if idx == 0 {
                    "Monitor 1 (Primary)\0".to_owned()
                } else {
                    format!("Monitor {}\0", idx + 1)
                };
                let wide: Vec<u16> = label.encode_utf16().collect();
                let _ = AppendMenuW(
                    hmon_menu,
                    check_flag(idx == state.active_monitor_idx),
                    IDM_SWITCH_MONITOR_BASE + idx,
                    PCWSTR(wide.as_ptr()),
                );
            }
            if AppendMenuW(hmenu, MF_POPUP, hmon_menu.0 as usize, w!("Switch Monitor")).is_err() {
                let _ = DestroyMenu(hmon_menu);
            }
        }
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(
            hmenu,
            MF_STRING,
            IDM_SCREENSHOT,
            w!("Screenshot to Clipboard"),
        );
        let _ = AppendMenuW(hmenu, MF_STRING, IDM_EXPORT_PDF, w!("Export PDF"));
        let _ = AppendMenuW(hmenu, MF_STRING, IDM_CLEAR_BOARD, w!("Clear Board"));
        let _ = AppendMenuW(
            hmenu,
            MF_STRING,
            IDM_EXPORT_DIAG,
            w!("Export Diagnostics (diag.zip)..."),
        );
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(hmenu, MF_STRING, IDM_QUIT, w!("Quit CapInk"));

        Some(hmenu)
    }
}

impl TrayIcon {
    /// Registers a Win32 system tray icon bound to `hwnd` (`WM_APP_TRAY`).
    pub fn create(hwnd: HWND) -> Result<Self, PlatformError> {
        let custom_hicon = create_embedded_app_icon();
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

        let tip: Vec<u16> = "CapInk — Screen Annotation\0".encode_utf16().collect();
        let copy_len = tip.len().min(nid.szTip.len());
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
        if let Some(last) = nid.szTip.last_mut() {
            *last = 0;
        }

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
            custom_hicon,
        })
    }

    /// Displays the Win32 context menu at the cursor position and returns the chosen `TrayAction`.
    pub fn show_context_menu(hwnd: HWND, state: TrayMenuState) -> Option<TrayAction> {
        let hmenu = build_context_menu(state)?;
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

            map_menu_id_to_action(cmd.0 as usize)
        }
    }
}

pub(crate) fn map_menu_id_to_action(cmd_id: usize) -> Option<TrayAction> {
    match cmd_id {
        IDM_TOGGLE_OVERLAY => Some(TrayAction::ToggleOverlay),
        IDM_TOGGLE_CLICK_THROUGH => Some(TrayAction::ToggleClickThrough),
        IDM_TOGGLE_TOOLBAR_CAPTURE => Some(TrayAction::ToggleToolbarCaptureVisibility),
        IDM_FREEZE_ZOOM => Some(TrayAction::ToggleFreezeZoom),
        IDM_BOARD_TRANSPARENT => Some(TrayAction::SetBoardMode(BoardMode::Transparent)),
        IDM_BOARD_WHITEBOARD => Some(TrayAction::SetBoardMode(BoardMode::Whiteboard)),
        IDM_BOARD_BLACKBOARD => Some(TrayAction::SetBoardMode(BoardMode::Blackboard)),
        IDM_SCREENSHOT => Some(TrayAction::ScreenshotClipboard),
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
            map_menu_id_to_action(IDM_SCREENSHOT),
            Some(TrayAction::ScreenshotClipboard)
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
        assert_eq!(&EMBEDDED_APP_ICON_PNG[12..16], b"IHDR");
        let width = u32::from_be_bytes(EMBEDDED_APP_ICON_PNG[16..20].try_into().unwrap());
        let height = u32::from_be_bytes(EMBEDDED_APP_ICON_PNG[20..24].try_into().unwrap());
        let bit_depth = EMBEDDED_APP_ICON_PNG[24];
        let color_type = EMBEDDED_APP_ICON_PNG[25];
        assert_eq!(width, 32);
        assert_eq!(height, 32);
        assert_eq!(bit_depth, 8);
        assert_eq!(color_type, 6); // RGBA

        let hicon = create_embedded_app_icon().expect("embedded 32x32 PNG should create HICON");
        assert!(!hicon.is_invalid());
        // SAFETY: Destroying test HICON created via `create_embedded_app_icon`.
        unsafe {
            DestroyIcon(hicon).expect("DestroyIcon should succeed");
        }

        let ico: &[u8] = include_bytes!("../../../../assets/icons/capink.ico");
        assert!(ico.len() >= 6);
        assert_eq!(u16::from_le_bytes([ico[0], ico[1]]), 0);
        assert_eq!(u16::from_le_bytes([ico[2], ico[3]]), 1);
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]), 6);

        let icns: &[u8] = include_bytes!("../../../../assets/icons/capink.icns");
        assert!(icns.starts_with(b"icns"));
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
                unsafe extern "system" fn test_tray_owner_wnd_proc(
                    h: HWND,
                    m: u32,
                    w: WPARAM,
                    l: LPARAM,
                ) -> windows::Win32::Foundation::LRESULT {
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
    fn tray_context_menu_verifies_submenus_and_checked_states() {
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
            monitor_count: 3,
            active_monitor_idx: 1,
        };
        let hmenu1 = build_context_menu(state1).expect("build_context_menu should succeed");
        // SAFETY: Inspecting item counts, submenus, and check states, then destroying `hmenu1`.
        unsafe {
            assert_eq!(GetMenuItemCount(Some(hmenu1)), 13);
            assert!(is_checked(hmenu1, IDM_TOGGLE_OVERLAY));
            assert!(!is_checked(hmenu1, IDM_TOGGLE_CLICK_THROUGH));
            assert!(is_checked(hmenu1, IDM_TOGGLE_TOOLBAR_CAPTURE));
            assert!(!is_checked(hmenu1, IDM_FREEZE_ZOOM));

            let board_sub = GetSubMenu(hmenu1, 4);
            assert!(!board_sub.is_invalid());
            assert_eq!(GetMenuItemCount(Some(board_sub)), 3);
            assert!(!is_checked(board_sub, IDM_BOARD_TRANSPARENT));
            assert!(is_checked(board_sub, IDM_BOARD_WHITEBOARD));
            assert!(!is_checked(board_sub, IDM_BOARD_BLACKBOARD));

            let mon_sub = GetSubMenu(hmenu1, 5);
            assert!(!mon_sub.is_invalid());
            assert_eq!(GetMenuItemCount(Some(mon_sub)), 3);
            assert!(!is_checked(mon_sub, IDM_SWITCH_MONITOR_BASE));
            assert!(is_checked(mon_sub, IDM_SWITCH_MONITOR_BASE + 1));
            assert!(!is_checked(mon_sub, IDM_SWITCH_MONITOR_BASE + 2));

            DestroyMenu(hmenu1).expect("DestroyMenu(hmenu1) should succeed");
        }

        // Toggled flags + single monitor (Switch Monitor submenu omitted)
        let state2 = TrayMenuState {
            overlay_visible: false,
            click_through: true,
            toolbar_excluded_from_capture: false,
            frozen: true,
            board_mode: BoardMode::Blackboard,
            monitor_count: 1,
            active_monitor_idx: 0,
        };
        let hmenu2 = build_context_menu(state2).expect("build_context_menu(state2) should succeed");
        // SAFETY: Inspecting toggled menu states and destroying `hmenu2`.
        unsafe {
            assert_eq!(GetMenuItemCount(Some(hmenu2)), 12);
            assert!(!is_checked(hmenu2, IDM_TOGGLE_OVERLAY));
            assert!(is_checked(hmenu2, IDM_TOGGLE_CLICK_THROUGH));
            assert!(!is_checked(hmenu2, IDM_TOGGLE_TOOLBAR_CAPTURE));
            assert!(is_checked(hmenu2, IDM_FREEZE_ZOOM));

            let board_sub = GetSubMenu(hmenu2, 4);
            assert!(!board_sub.is_invalid());
            assert_eq!(GetMenuItemCount(Some(board_sub)), 3);
            assert!(!is_checked(board_sub, IDM_BOARD_TRANSPARENT));
            assert!(!is_checked(board_sub, IDM_BOARD_WHITEBOARD));
            assert!(is_checked(board_sub, IDM_BOARD_BLACKBOARD));
            assert!(GetSubMenu(hmenu2, 5).is_invalid());

            DestroyMenu(hmenu2).expect("DestroyMenu(hmenu2) should succeed");
        }

        // Monitor count above MAX_TRAY_MONITORS is clamped cleanly
        let state3 = TrayMenuState {
            overlay_visible: true,
            click_through: false,
            toolbar_excluded_from_capture: false,
            frozen: false,
            board_mode: BoardMode::Transparent,
            monitor_count: MAX_TRAY_MONITORS + 4,
            active_monitor_idx: MAX_TRAY_MONITORS - 1,
        };
        let hmenu3 = build_context_menu(state3).expect("build_context_menu(state3) should succeed");
        // SAFETY: Verifying clamped monitor submenu count and destroying `hmenu3`.
        unsafe {
            assert_eq!(GetMenuItemCount(Some(hmenu3)), 13);
            let mon_sub = GetSubMenu(hmenu3, 5);
            assert!(!mon_sub.is_invalid());
            assert_eq!(GetMenuItemCount(Some(mon_sub)), MAX_TRAY_MONITORS as i32);
            assert!(is_checked(
                mon_sub,
                IDM_SWITCH_MONITOR_BASE + MAX_TRAY_MONITORS - 1
            ));
            DestroyMenu(hmenu3).expect("DestroyMenu(hmenu3) should succeed");
        }
    }

    #[test]
    fn tray_icon_create_and_drop_on_hidden_hwnd_handles_headless_cleanly() {
        let owner = HiddenTrayOwnerHwnd::new();
        match TrayIcon::create(owner.0) {
            Ok(tray) => {
                assert!(tray.added);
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
