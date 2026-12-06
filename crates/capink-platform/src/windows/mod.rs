pub mod capture;
pub mod monitors;
pub mod overlay;
pub mod pen_input;
pub mod toolbar;
pub mod tray;

#[cfg(test)]
pub(crate) static WIN32_HWND_TEST_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

pub use overlay::{
    EXEC_ACTION_QUIT, EXEC_ACTION_TOGGLE_FREEZE_ZOOM, EXEC_ACTION_TOGGLE_OVERLAY,
    notify_overlay_exec_action, notify_overlay_wakeup, run_overlay_event_loop,
    run_overlay_event_loop_with_config, run_overlay_event_loop_with_config_path,
};

use crate::PlatformCapabilities;
use capink_render::WindowsD2dSurface;
use windows::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};

/// Restricts default dynamic DLL search directories to `System32` (`LOAD_LIBRARY_SEARCH_SYSTEM32`)
/// to mitigate CWD/application-directory DLL hijacking.
pub fn harden_dll_search_path() -> bool {
    // SAFETY: Process-wide Win32 DLL search hardening restricting dynamic loads to System32.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32).is_ok() }
}

pub fn probe_capabilities() -> PlatformCapabilities {
    let _ = monitors::enable_per_monitor_dpi_v2();
    let mons = monitors::enumerate_monitors();
    let gpu_ok = WindowsD2dSurface::probe_available();
    let wintab = pen_input::WintabLoader::is_present();

    let mut notes = vec![
        "Overlay uses WS_EX_NOREDIRECTIONBITMAP + DirectComposition + DWMWA_CLOAK (no WS_EX_LAYERED)."
            .to_owned(),
        "Toolbar uses owned WS_EX_NOACTIVATE HWND with SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)."
            .to_owned(),
        "Dual stylus capture: WM_POINTER (coalesced history + QPC) + dynamic Wintab32 + strict PT_PEN palm rejection."
            .to_owned(),
    ];
    if !wintab {
        notes.push(
            "Wintab32.dll not present in system path (normal when using native MPP / Windows Ink)."
                .to_owned(),
        );
    }

    PlatformCapabilities {
        os: "windows".to_owned(),
        session_type: "Win32 + DWM".to_owned(),
        monitors: mons,
        gpu_backend: if gpu_ok {
            "Direct2D 1.1 + DirectComposition (DXGI Premultiplied)".to_owned()
        } else {
            "SoftwareTiledRenderer Fallback".to_owned()
        },
        gpu_available: gpu_ok,
        wintab_dll_present: wintab,
        capture_exclusion_supported: true,
        notes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harden_dll_search_path_succeeds_on_windows() {
        assert!(harden_dll_search_path());
    }
}
