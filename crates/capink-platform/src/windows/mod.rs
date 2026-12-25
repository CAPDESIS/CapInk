/// Floating webcam bubble window and capture adapter.
pub mod camera;
/// Screen snapshot capture and PNG export helpers.
pub mod capture;
/// Win32 monitor enumeration and DPI awareness helpers.
pub mod monitors;
/// Full-screen click-through DirectComposition overlay window.
pub mod overlay;
/// `WM_POINTER` and optional `Wintab32` stylus input decoding.
pub mod pen_input;
/// Native Win32 settings dialog window.
pub mod settings;
/// Floating non-activating toolbar window.
pub mod toolbar;
/// System tray icon and context menu controller.
pub mod tray;

#[cfg(test)]
pub(crate) static WIN32_HWND_TEST_LOCK: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

pub use overlay::{
    EXEC_ACTION_CAPTURE_LOUPE, EXEC_ACTION_CLEAR_BOARD, EXEC_ACTION_EXPORT_PDF,
    EXEC_ACTION_OPEN_SETTINGS, EXEC_ACTION_QUIT, EXEC_ACTION_SAVE_PNG, EXEC_ACTION_SCREENSHOT,
    EXEC_ACTION_TOGGLE_CAMERA, EXEC_ACTION_TOGGLE_FREEZE_ZOOM, EXEC_ACTION_TOGGLE_LOUPE,
    EXEC_ACTION_TOGGLE_OVERLAY, notify_overlay_exec_action, notify_overlay_wakeup,
    run_overlay_event_loop, run_overlay_event_loop_with_config,
    run_overlay_event_loop_with_config_path,
};
pub use pen_input::qpc_now_us;

use crate::{
    PlatformCapabilities, detect_simd_tier, logical_cores, max_display_refresh_hz,
    sum_display_megapixels,
};
use capink_core::hardware::{
    GpuVendor, HardwareProfileSpec, PerformanceProfile, PowerSource, recommend_profile,
};
use capink_core::i18n::{LanguageSetting, Locale};
use capink_core::toolbar::ResolvedTheme;
use capink_render::WindowsD2dSurface;
use std::mem::size_of;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    SetStdHandle,
};
use windows::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SystemParametersInfoW,
};
use windows::core::{BOOL, PCWSTR, w};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(
        lp_mutex_attributes: *const std::ffi::c_void,
        b_initial_owner: BOOL,
        lp_name: PCWSTR,
    ) -> HANDLE;
}

/// Restricts default dynamic DLL search directories to `System32` (`LOAD_LIBRARY_SEARCH_SYSTEM32`)
/// to mitigate CWD/application-directory DLL hijacking.
pub fn harden_dll_search_path() -> bool {
    // SAFETY: Process-wide Win32 DLL search hardening restricting dynamic loads to System32.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32).is_ok() }
}

/// Attaches to the parent console only for genuine CLI invocations, preserving any
/// individually redirected `stdout` or `stderr` handle while attaching the other stream.
pub fn attach_parent_console_if_cli(has_cli_args: bool) -> bool {
    if !has_cli_args {
        return false;
    }
    // SAFETY: Querying standard handles, attaching parent console when needed, and preserving redirected streams.
    unsafe {
        let out_h = GetStdHandle(STD_OUTPUT_HANDLE).ok();
        let err_h = GetStdHandle(STD_ERROR_HANDLE).ok();
        let has_stdout = out_h.is_some_and(|h| !h.is_invalid() && !h.0.is_null());
        let has_stderr = err_h.is_some_and(|h| !h.is_invalid() && !h.0.is_null());
        if has_stdout && has_stderr {
            return false;
        }
        if AttachConsole(ATTACH_PARENT_PROCESS).is_err() {
            return false;
        }
        if has_stdout && let Some(h) = out_h {
            let _ = SetStdHandle(STD_OUTPUT_HANDLE, h);
        }
        if has_stderr && let Some(h) = err_h {
            let _ = SetStdHandle(STD_ERROR_HANDLE, h);
        }
        true
    }
}

/// Owned named Win32 mutex guard ensuring only one interactive GUI CapInk instance runs per session.
pub struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Closing session mutex handle acquired in `acquire_single_instance_guard`.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Attempts to acquire the per-session named Win32 mutex. Returns `Ok(None)` if another instance owns it.
pub fn acquire_single_instance_guard() -> Result<Option<SingleInstanceGuard>, crate::PlatformError>
{
    // SAFETY: Creating per-session Win32 named mutex and inspecting `GetLastError() == ERROR_ALREADY_EXISTS`.
    unsafe {
        let h = CreateMutexW(
            std::ptr::null(),
            BOOL(0),
            w!("Local\\CapInkSingleInstanceMutex"),
        );
        if h.is_invalid() || h.0.is_null() {
            return Err(crate::PlatformError::Os(
                std::io::Error::last_os_error().to_string(),
            ));
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(h);
            return Ok(None);
        }
        Ok(Some(SingleInstanceGuard(h)))
    }
}

/// Detects the active Windows visual theme (`HighContrast` -> `Light` -> `Dark`).
pub fn detect_system_theme() -> ResolvedTheme {
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: Querying Windows high-contrast state into initialized `HIGHCONTRASTW`.
    if unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some((&mut hc as *mut HIGHCONTRASTW).cast()),
            Default::default(),
        )
    }
    .is_ok()
        && (hc.dwFlags.0 & HCF_HIGHCONTRASTON.0) != 0
    {
        return ResolvedTheme::HighContrast;
    }

    let mut light_val: u32 = 0;
    let mut val_size: u32 = size_of::<u32>() as u32;
    // SAFETY: Reading HKCU `AppsUseLightTheme` DWORD from Windows Personalize registry key.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut light_val as *mut u32).cast()),
            Some(&mut val_size),
        )
    };
    if status.is_ok() && light_val != 0 {
        ResolvedTheme::Light
    } else {
        ResolvedTheme::Dark
    }
}

/// Resolves active Windows UI language (`es*` -> `Locale::Es`, else `Locale::En`).
pub fn detect_system_locale() -> Locale {
    let mut buf = [0u16; 85];
    // SAFETY: Querying Windows user default BCP-47 locale name into fixed UTF-16 buffer.
    let len = unsafe { GetUserDefaultLocaleName(&mut buf) };
    if len > 1 {
        let tag = String::from_utf16_lossy(&buf[..(len as usize - 1)]);
        if LanguageSetting::from_str_lossy(&tag) == LanguageSetting::Es {
            return Locale::Es;
        }
    }
    Locale::En
}

/// Returns `true` when Windows system animations are disabled (`SPI_GETCLIENTAREAANIMATION == FALSE`).
pub fn detect_system_reduced_motion() -> bool {
    let mut anim_enabled = BOOL(1);
    // SAFETY: Querying Windows client-area animation accessibility flag.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut anim_enabled as *mut BOOL).cast()),
            Default::default(),
        )
    };
    ok.is_ok() && !anim_enabled.as_bool()
}

pub(crate) fn probe_windows_power_status() -> (PowerSource, bool) {
    let mut st = SYSTEM_POWER_STATUS::default();
    // SAFETY: `GetSystemPowerStatus` writes into stack-allocated `SYSTEM_POWER_STATUS`.
    if unsafe { GetSystemPowerStatus(&mut st) }.is_ok() {
        let src = match st.ACLineStatus {
            0 => PowerSource::Battery,
            1 => PowerSource::Ac,
            _ => PowerSource::Unknown,
        };
        let saver = (st.SystemStatusFlag & 1) != 0;
        (src, saver)
    } else {
        (PowerSource::Unknown, false)
    }
}

fn probe_windows_ram_mb() -> u64 {
    let mut mem = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: Querying system physical memory size via initialized `MEMORYSTATUSEX`.
    if unsafe { GlobalMemoryStatusEx(&mut mem) }.is_ok() && mem.ullTotalPhys > 0 {
        mem.ullTotalPhys / (1024 * 1024)
    } else {
        8192
    }
}

/// Probes Windows hardware specifications (CPU, RAM, D2D GPU adapters, power, and monitors).
pub fn probe_hardware_spec() -> HardwareProfileSpec {
    let mons = monitors::enumerate_monitors();
    let adapters = WindowsD2dSurface::enumerate_adapters(true);
    let hw_count = adapters.iter().filter(|a| !a.is_software).count();
    let primary_gpu = adapters
        .iter()
        .find(|a| !a.is_software)
        .cloned()
        .or_else(|| adapters.into_iter().next());
    let (power_source, battery_saver) = probe_windows_power_status();
    HardwareProfileSpec {
        logical_cores: logical_cores(),
        total_ram_mb: probe_windows_ram_mb(),
        simd_tier: detect_simd_tier(),
        primary_gpu,
        gpu_count: hw_count,
        power_source,
        battery_saver,
        total_display_megapixels: sum_display_megapixels(&mons),
        max_display_refresh_hz: max_display_refresh_hz(&mons),
    }
}

/// Probes full Windows platform capabilities, monitor layout, GPU summary, and Wintab presence.
pub fn probe_capabilities() -> PlatformCapabilities {
    let _ = monitors::enable_per_monitor_dpi_v2();
    let mons = monitors::enumerate_monitors();
    let (hw_gpu_ok, primary_gpu, gpu_count, gpu_backend_label) =
        WindowsD2dSurface::probe_gpu_summary();
    let wintab = pen_input::WintabLoader::is_present();
    let (power_source, battery_saver) = probe_windows_power_status();
    let total_ram_mb = probe_windows_ram_mb();
    let hw_spec = HardwareProfileSpec {
        logical_cores: logical_cores(),
        total_ram_mb,
        simd_tier: detect_simd_tier(),
        primary_gpu: primary_gpu.clone(),
        gpu_count,
        power_source,
        battery_saver,
        total_display_megapixels: sum_display_megapixels(&mons),
        max_display_refresh_hz: max_display_refresh_hz(&mons),
    };
    let rec = recommend_profile(&hw_spec, PerformanceProfile::Auto);
    let (gpu_vendor, gpu_name, gpu_vram_mb) = match &primary_gpu {
        Some(g) => (
            g.vendor.as_str().to_owned(),
            g.name.clone(),
            g.dedicated_vram_mb,
        ),
        None => (GpuVendor::Unknown.as_str().to_owned(), "None".to_owned(), 0),
    };

    let mut notes = vec![
        "Overlay uses WS_EX_NOREDIRECTIONBITMAP + DirectComposition + DWMWA_CLOAK (toggles WS_EX_LAYERED | WS_EX_TRANSPARENT only for kernel click-through without LWA)."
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
        gpu_backend: gpu_backend_label,
        gpu_available: hw_gpu_ok || WindowsD2dSurface::probe_available(),
        wintab_dll_present: wintab,
        capture_exclusion_supported: true,
        logical_cores: hw_spec.logical_cores,
        total_ram_mb: hw_spec.total_ram_mb,
        simd_tier: hw_spec.simd_tier.as_str().to_owned(),
        gpu_vendor,
        gpu_name,
        gpu_vram_mb,
        power_source: hw_spec.power_source.as_str().to_owned(),
        recommended_profile: rec.recommended.as_str().to_owned(),
        notes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harden_dll_search_path_and_os_probes_succeed_on_windows() {
        assert!(harden_dll_search_path());
        let _ = detect_system_theme();
        let _ = detect_system_locale();
        let _ = detect_system_reduced_motion();
        let hw = probe_hardware_spec();
        assert!(hw.logical_cores >= 1);
        assert!(hw.total_ram_mb >= 256);
    }

    #[test]
    fn attach_parent_console_respects_args_and_existing_handles() {
        assert!(!attach_parent_console_if_cli(false));
        assert!(!attach_parent_console_if_cli(true));
    }
}
