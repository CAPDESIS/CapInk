use crate::{PlatformCapabilities, detect_simd_tier, logical_cores, sum_display_megapixels};
use capink_core::hardware::{
    GpuAdapterInfo, GpuVendor, HardwareProfileSpec, PerformanceProfile, PowerSource,
    recommend_profile,
};
use capink_core::{MonitorId, MonitorRect};

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
mod cg {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct CGPoint {
        pub x: f64,
        pub y: f64,
    }

    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct CGSize {
        pub width: f64,
        pub height: f64,
    }

    #[repr(C)]
    #[derive(Debug, Clone, Copy, Default)]
    pub struct CGRect {
        pub origin: CGPoint,
        pub size: CGSize,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {}

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        pub fn CGGetActiveDisplayList(
            max_displays: u32,
            active_displays: *mut u32,
            display_count: *mut u32,
        ) -> i32;
        pub fn CGMainDisplayID() -> u32;
        pub fn CGDisplayBounds(display: u32) -> CGRect;
        pub fn CGDisplayCopyDisplayMode(display: u32) -> *mut c_void;
        pub fn CGDisplayModeGetPixelWidth(mode: *const c_void) -> usize;
        pub fn CGDisplayModeGetWidth(mode: *const c_void) -> usize;
        pub fn CGDisplayModeGetRefreshRate(mode: *const c_void) -> f64;
        pub fn CGDisplayModeRelease(mode: *mut c_void);
    }
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn build_macos_monitor(
    id: MonitorId,
    x_dip: f64,
    y_dip: f64,
    w_dip: f64,
    h_dip: f64,
    pixel_w: usize,
    mode_w: usize,
) -> Option<MonitorRect> {
    let logical_w = if w_dip > 0.0 {
        w_dip
    } else {
        (mode_w as f64).max(1.0)
    };
    let logical_h = h_dip.max(1.0);
    let dpi_scale = if pixel_w > 0 && logical_w > 0.0 {
        (pixel_w as f32 / logical_w as f32).clamp(1.0, 4.0)
    } else {
        1.0
    };
    let dip_x = x_dip.round() as i32;
    let dip_y = y_dip.round() as i32;
    let dip_w = logical_w.round().max(1.0) as u32;
    let dip_h = logical_h.round().max(1.0) as u32;
    let phys_x = (x_dip * f64::from(dpi_scale)).round() as i32;
    let phys_y = (y_dip * f64::from(dpi_scale)).round() as i32;
    let phys_w = if pixel_w > 0 {
        u32::try_from(pixel_w).unwrap_or(u32::MAX).max(1)
    } else {
        (logical_w * f64::from(dpi_scale)).round().max(1.0) as u32
    };
    let phys_h = (logical_h * f64::from(dpi_scale)).round().max(1.0) as u32;

    MonitorRect::with_physical_bounds(
        id, dip_x, dip_y, dip_w, dip_h, phys_x, phys_y, phys_w, phys_h, dpi_scale,
    )
    .ok()
}

#[cfg(any(target_os = "macos", test))]
pub(crate) fn sort_macos_displays_main_first(
    entries: &mut [(u32, MonitorRect)],
    main_id: u32,
) -> Vec<MonitorRect> {
    entries.sort_by_key(|(cg_id, _)| std::cmp::Reverse(*cg_id == main_id));
    entries
        .iter()
        .enumerate()
        .map(|(idx, (_, rect))| {
            let mut m = *rect;
            m.id = MonitorId((idx as u32) + 1);
            m
        })
        .collect()
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
fn enumerate_macos_monitors() -> Vec<MonitorRect> {
    const MAX_DISPLAYS: usize = 16;
    let mut ids = [0u32; MAX_DISPLAYS];
    let mut count: u32 = 0;

    // SAFETY: Calling CoreGraphics `CGGetActiveDisplayList` with a 16-element stack buffer and valid `count` pointer.
    let err =
        unsafe { cg::CGGetActiveDisplayList(MAX_DISPLAYS as u32, ids.as_mut_ptr(), &mut count) };
    if err != 0 || count == 0 {
        return Vec::new();
    }

    let n = (count as usize).min(MAX_DISPLAYS);
    // SAFETY: `CGMainDisplayID` takes no pointers and returns the active main display ID.
    let main_id = unsafe { cg::CGMainDisplayID() };

    let mut entries = Vec::with_capacity(n);
    for (idx, &disp_id) in ids[..n].iter().enumerate() {
        // SAFETY: `disp_id` came from `CGGetActiveDisplayList`.
        let bounds = unsafe { cg::CGDisplayBounds(disp_id) };
        // SAFETY: `CGDisplayCopyDisplayMode` returns an owned `CGDisplayModeRef` (or null) that we release below.
        let mode = unsafe { cg::CGDisplayCopyDisplayMode(disp_id) };
        let (pixel_w, mode_w, refresh_hz) = if !mode.is_null() {
            // SAFETY: Non-null `CGDisplayModeRef` queried and immediately released via `CGDisplayModeRelease`.
            unsafe {
                let pw = cg::CGDisplayModeGetPixelWidth(mode);
                let mw = cg::CGDisplayModeGetWidth(mode);
                let hz = cg::CGDisplayModeGetRefreshRate(mode);
                cg::CGDisplayModeRelease(mode);
                let clamped_hz = if hz.is_finite() && hz >= 30.0 {
                    (hz.round() as u32).clamp(30, 1_000) as u16
                } else {
                    60
                };
                (pw, mw, clamped_hz)
            }
        } else {
            (0, 0, 60)
        };

        if let Some(mon) = build_macos_monitor(
            MonitorId((idx as u32) + 1),
            bounds.origin.x,
            bounds.origin.y,
            bounds.size.width,
            bounds.size.height,
            pixel_w,
            mode_w,
        ) {
            entries.push((disp_id, mon.with_refresh_rate_hz(refresh_hz).unwrap_or(mon)));
        }
    }

    sort_macos_displays_main_first(&mut entries, main_id)
}

/// Surfaced in `PlatformCapabilities::notes` when enumeration found no display.
pub(crate) const FALLBACK_MONITOR_NOTE: &str = "WARNING: no display could be enumerated; reporting a fictional 1920x1080 @ 2.0x fallback monitor.";

/// macOS display probe backed by CoreGraphics enumeration.
#[derive(Debug, Default, Clone, Copy)]
pub struct MacosDisplayProbe;

impl crate::traits::DisplayProbe for MacosDisplayProbe {
    fn enumerate_monitors(&self) -> Vec<MonitorRect> {
        probe_capabilities().monitors
    }
}

#[cfg(all(target_os = "macos", target_pointer_width = "64"))]
fn query_macos_ram_mb() -> Option<u64> {
    use std::ffi::{c_char, c_int, c_void};
    unsafe extern "C" {
        fn sysctlbyname(
            name: *const c_char,
            oldp: *mut c_void,
            oldlenp: *mut usize,
            newp: *const c_void,
            newlen: usize,
        ) -> c_int;
    }
    let key = c"hw.memsize";
    let mut mem_bytes: u64 = 0;
    let mut len = std::mem::size_of::<u64>();
    // SAFETY: Standard Darwin sysctlbyname("hw.memsize") querying a u64 byte size.
    let rc = unsafe {
        sysctlbyname(
            key.as_ptr(),
            (&mut mem_bytes as *mut u64).cast::<c_void>(),
            &mut len,
            std::ptr::null(),
            0,
        )
    };
    if rc == 0 && mem_bytes > 0 {
        Some(mem_bytes / (1024 * 1024))
    } else {
        None
    }
}

/// Classifies `pmset -g batt` output: the first line names the active source
/// (`Now drawing from 'AC Power'` / `'Battery Power'`). Anything else is `Unknown`.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn parse_pmset_power_source(raw: &str) -> PowerSource {
    let Some(first) = raw.lines().find(|l| l.contains("Now drawing from")) else {
        return PowerSource::Unknown;
    };
    let lower = first.to_ascii_lowercase();
    if lower.contains("battery power") {
        PowerSource::Battery
    } else if lower.contains("ac power") || lower.contains("ups power") {
        PowerSource::Ac
    } else {
        PowerSource::Unknown
    }
}

#[cfg(target_os = "macos")]
fn probe_macos_power_source() -> PowerSource {
    match std::process::Command::new("pmset")
        .args(["-g", "batt"])
        .output()
    {
        Ok(out) if out.status.success() => {
            parse_pmset_power_source(&String::from_utf8_lossy(&out.stdout))
        }
        _ => PowerSource::Unknown,
    }
}

#[cfg(not(target_os = "macos"))]
fn probe_macos_power_source() -> PowerSource {
    PowerSource::Unknown
}

/// Probes macOS hardware specifications (CPU, RAM, GPU, and monitors).
pub fn probe_hardware_spec() -> HardwareProfileSpec {
    #[cfg(all(target_os = "macos", target_pointer_width = "64"))]
    let total_ram_mb = query_macos_ram_mb().unwrap_or(8192);
    #[cfg(not(all(target_os = "macos", target_pointer_width = "64")))]
    let total_ram_mb = 8192;

    let vendor = if cfg!(target_arch = "aarch64") {
        GpuVendor::Apple
    } else {
        GpuVendor::Unknown
    };
    let gpu = if vendor == GpuVendor::Apple {
        Some(GpuAdapterInfo::classify(
            "Apple Silicon Integrated GPU (Metal pending)".to_owned(),
            GpuVendor::Apple,
            0,
            0,
            (total_ram_mb / 2).min(16_384),
            false,
        ))
    } else {
        None
    };

    #[cfg(all(target_os = "macos", target_pointer_width = "64"))]
    let (total_display_megapixels, max_display_refresh_hz) = {
        let mons = enumerate_macos_monitors();
        if mons.is_empty() {
            (8.3, 60)
        } else {
            (
                sum_display_megapixels(&mons),
                crate::max_display_refresh_hz(&mons),
            )
        }
    };
    #[cfg(not(all(target_os = "macos", target_pointer_width = "64")))]
    let (total_display_megapixels, max_display_refresh_hz) = (8.3, 60);

    HardwareProfileSpec {
        logical_cores: logical_cores(),
        total_ram_mb,
        simd_tier: detect_simd_tier(),
        gpu_count: usize::from(gpu.is_some()),
        primary_gpu: gpu,
        power_source: probe_macos_power_source(),
        battery_saver: false,
        total_display_megapixels,
        max_display_refresh_hz,
    }
}

/// Reports macOS overlay/sandbox strategy (`NSApplicationActivationPolicyAccessory`,
/// `[.canJoinAllSpaces, .fullScreenAuxiliary]`, `NSWindow.sharingType = .none`).
/// Uses real `CoreGraphics` display enumeration on macOS (falling back to 1920x1080 @ 2.0x in headless CI)
/// and reports truthful `gpu_available: false` and `capture_exclusion_supported: false`
/// until the native Metal/Cocoa backend is compiled on macOS.
pub fn probe_capabilities() -> PlatformCapabilities {
    #[cfg(all(target_os = "macos", target_pointer_width = "64"))]
    let (monitors, session_type, fallback_monitor) = {
        let enumerated = enumerate_macos_monitors();
        if enumerated.is_empty() {
            let fallback = MonitorRect::with_physical_bounds(
                MonitorId(1),
                0,
                0,
                1920,
                1080,
                0,
                0,
                3840,
                2160,
                2.0,
            )
            .into_iter()
            .collect();
            (
                fallback,
                "Cocoa / CoreGraphics (headless fallback)".to_owned(),
                true,
            )
        } else {
            (enumerated, "Cocoa / CoreGraphics".to_owned(), false)
        }
    };

    #[cfg(not(all(target_os = "macos", target_pointer_width = "64")))]
    let (monitors, session_type, fallback_monitor): (Vec<MonitorRect>, String, bool) = {
        let fallback_mon: Vec<MonitorRect> = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 2.0)
            .into_iter()
            .collect();
        (fallback_mon, "Cocoa / CoreGraphics (stub)".to_owned(), true)
    };

    let mut hw_spec = probe_hardware_spec();
    hw_spec.total_display_megapixels = sum_display_megapixels(&monitors);
    hw_spec.max_display_refresh_hz = crate::max_display_refresh_hz(&monitors);
    let rec = recommend_profile(&hw_spec, PerformanceProfile::Auto);
    let (gpu_vendor, gpu_name, gpu_vram_mb) = match &hw_spec.primary_gpu {
        Some(g) => (
            g.vendor.as_str().to_owned(),
            g.name.clone(),
            g.dedicated_vram_mb,
        ),
        None => (GpuVendor::Unknown.as_str().to_owned(), "None".to_owned(), 0),
    };

    let mut notes = vec![
        "Native Cocoa/Metal overlay backend not yet built; reporting truthful gpu_available=false and capture_exclusion_supported=false."
            .to_owned(),
        "Planned: NSWindow.sharingType = .none for Zoom/OBS/ScreenCaptureKit exclusion and App Store sandbox RegisterEventHotKey."
            .to_owned(),
    ];
    if fallback_monitor {
        notes.push(FALLBACK_MONITOR_NOTE.to_owned());
    }

    PlatformCapabilities {
        os: "macos".to_owned(),
        session_type,
        monitors,
        gpu_backend: "SoftwareTiledRenderer (Metal backend pending)".to_owned(),
        gpu_available: false,
        wintab_dll_present: false,
        capture_exclusion_supported: false,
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
    fn macos_retina_display_sorting_and_scale_clamping_are_exact() {
        let ext = build_macos_monitor(MonitorId(1), -1920.0, 0.0, 1920.0, 1080.0, 1920, 1920)
            .expect("external 1x display should build");
        assert_eq!(ext.dpi_scale, 1.0);
        assert_eq!(ext.phys_x, -1920);
        assert_eq!(ext.physical_width(), 1920);

        // Built-in MacBook Pro Retina display (1728x1117 DIP -> 3456px wide @ 2.0x)
        let retina = build_macos_monitor(MonitorId(2), 0.0, 0.0, 1728.0, 1117.0, 3456, 1728)
            .expect("Retina display should build");
        assert_eq!(retina.dpi_scale, 2.0);
        assert_eq!(retina.width, 1728);
        assert_eq!(retina.height, 1117);
        assert_eq!(retina.physical_width(), 3456);
        assert_eq!(retina.physical_height(), 2234);

        // Extreme/missing mode pixel width clamps safely to [1.0, 4.0]
        let clamped_hi = build_macos_monitor(MonitorId(3), 0.0, 0.0, 1000.0, 800.0, 8000, 1000)
            .expect("clamped hi display should build");
        assert_eq!(clamped_hi.dpi_scale, 4.0);
        let fallback_1x = build_macos_monitor(MonitorId(4), 0.0, 0.0, 1280.0, 720.0, 0, 0)
            .expect("fallback 1x display should build");
        assert_eq!(fallback_1x.dpi_scale, 1.0);

        let mut entries = vec![(101u32, ext), (202u32, retina)];
        let sorted = sort_macos_displays_main_first(&mut entries, 202);
        assert_eq!(sorted.len(), 2);
        assert_eq!(sorted[0].id, MonitorId(1));
        assert_eq!(sorted[0].width, 1728);
        assert_eq!(sorted[0].dpi_scale, 2.0);
        assert_eq!(sorted[1].id, MonitorId(2));
        assert_eq!(sorted[1].phys_x, -1920);
    }
}
