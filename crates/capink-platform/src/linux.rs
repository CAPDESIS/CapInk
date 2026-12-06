use crate::{
    PlatformCapabilities, detect_simd_tier, logical_cores, parse_pci_vendor_hex,
    parse_proc_meminfo_mb, sum_display_megapixels,
};
use capink_core::hardware::{
    GpuAdapterInfo, GpuVendor, HardwareProfileSpec, PerformanceProfile, PowerSource,
    recommend_profile,
};
use capink_core::{MonitorId, MonitorRect};

#[derive(Debug, Default, Clone, Copy)]
pub struct LinuxDisplayProbe;

impl crate::traits::DisplayProbe for LinuxDisplayProbe {
    fn enumerate_monitors(&self) -> Vec<MonitorRect> {
        probe_capabilities().monitors
    }
}

fn probe_linux_power_source() -> PowerSource {
    let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") else {
        return PowerSource::Unknown;
    };
    let mut saw_mains_offline = false;
    let mut saw_battery = false;
    for entry in entries.flatten() {
        let dir = entry.path();
        let kind = std::fs::read_to_string(dir.join("type")).unwrap_or_default();
        let trimmed = kind.trim();
        if trimmed.eq_ignore_ascii_case("Mains")
            && let Ok(online) = std::fs::read_to_string(dir.join("online"))
        {
            if online.trim() == "1" {
                return PowerSource::Ac;
            }
            if online.trim() == "0" {
                saw_mains_offline = true;
            }
        } else if trimmed.eq_ignore_ascii_case("Battery") {
            saw_battery = true;
        }
    }
    if saw_mains_offline || saw_battery {
        PowerSource::Battery
    } else {
        PowerSource::Ac
    }
}

fn probe_linux_drm_gpus() -> Vec<GpuAdapterInfo> {
    let mut cards: Vec<(String, std::path::PathBuf)> = std::fs::read_dir("/sys/class/drm")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("card") && !name.contains('-') {
                Some((name, entry.path()))
            } else {
                None
            }
        })
        .collect();
    cards.sort_by(|a, b| a.0.cmp(&b.0));

    let mut out = Vec::new();
    for (name, card_path) in cards {
        let dev_dir = card_path.join("device");
        let Ok(vendor_raw) = std::fs::read_to_string(dev_dir.join("vendor")) else {
            continue;
        };
        let Some(vendor_id) = parse_pci_vendor_hex(&vendor_raw) else {
            continue;
        };
        let vendor = GpuVendor::from_pci_vendor_id(vendor_id);
        let device_id = std::fs::read_to_string(dev_dir.join("device"))
            .ok()
            .and_then(|s| parse_pci_vendor_hex(&s))
            .unwrap_or(0);
        let label = format!("{} DRM ({name})", vendor.as_str());
        out.push(GpuAdapterInfo::classify(
            label, vendor, device_id, 0, 0, false,
        ));
    }
    out
}

pub(crate) fn parse_drm_mode_resolution(raw: &str) -> Option<(u32, u32)> {
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((w_raw, h_rest)) = trimmed.split_once('x') else {
            continue;
        };
        if w_raw.is_empty() || !w_raw.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let digit_end = h_rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(h_rest.len());
        if digit_end == 0 {
            continue;
        }
        let h_raw = &h_rest[..digit_end];
        let suffix = &h_rest[digit_end..];
        if !suffix.is_empty() && !suffix.bytes().all(|b| b.is_ascii_alphabetic()) {
            continue;
        }
        let Ok(w) = w_raw.parse::<u32>() else {
            continue;
        };
        let Ok(h) = h_raw.parse::<u32>() else {
            continue;
        };
        if (1..=65_535).contains(&w) && (1..=65_535).contains(&h) {
            return Some((w, h));
        }
    }
    None
}

pub(crate) fn probe_linux_drm_monitors_from_dir(drm_dir: &std::path::Path) -> Vec<MonitorRect> {
    let mut connectors: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(drm_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with("card") && name.contains('-') {
                Some((name, entry.path()))
            } else {
                None
            }
        })
        .collect();
    connectors.sort_by(|a, b| a.0.cmp(&b.0));

    let mut monitors = Vec::new();
    let mut x_offset: i32 = 0;
    for (_name, path) in connectors {
        let Ok(status) = std::fs::read_to_string(path.join("status")) else {
            continue;
        };
        if !status.trim().eq_ignore_ascii_case("connected") {
            continue;
        }
        let Ok(modes) = std::fs::read_to_string(path.join("modes")) else {
            continue;
        };
        let Some((w, h)) = parse_drm_mode_resolution(&modes) else {
            continue;
        };
        let id = MonitorId(monitors.len() as u32 + 1);
        if let Ok(mon) = MonitorRect::new(id, x_offset, 0, w, h, 1.0) {
            x_offset = x_offset.saturating_add(w.min(i32::MAX as u32) as i32);
            monitors.push(mon);
        }
    }

    if monitors.is_empty() {
        MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0)
            .into_iter()
            .collect()
    } else {
        monitors
    }
}

fn probe_linux_drm_monitors() -> Vec<MonitorRect> {
    probe_linux_drm_monitors_from_dir(std::path::Path::new("/sys/class/drm"))
}

pub fn probe_hardware_spec() -> HardwareProfileSpec {
    let total_ram_mb = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| parse_proc_meminfo_mb(&s))
        .unwrap_or(8192);
    let gpus = probe_linux_drm_gpus();
    let monitors = probe_linux_drm_monitors();
    HardwareProfileSpec {
        logical_cores: logical_cores(),
        total_ram_mb,
        simd_tier: detect_simd_tier(),
        primary_gpu: gpus.first().cloned(),
        gpu_count: gpus.len(),
        power_source: probe_linux_power_source(),
        battery_saver: false,
        total_display_megapixels: sum_display_megapixels(&monitors),
        max_display_refresh_hz: crate::max_display_refresh_hz(&monitors),
    }
}

/// Detects Linux X11 vs Wayland compositor capabilities (`KDE KWin` / `wlroots` / `GNOME Mutter`).
/// Reports truthful `gpu_available: false` and `capture_exclusion_supported: false`
/// until native Wayland/X11 backends are built.
pub fn probe_capabilities() -> PlatformCapabilities {
    let wayland = std::env::var("WAYLAND_DISPLAY").ok();
    let x11 = std::env::var("DISPLAY").ok();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok();
    let wsl = std::env::var("WSL_DISTRO_NAME").ok();
    probe_capabilities_from_env(
        wayland.as_deref(),
        x11.as_deref(),
        desktop.as_deref(),
        wsl.as_deref(),
    )
}

pub(crate) fn probe_capabilities_from_env(
    wayland: Option<&str>,
    x11: Option<&str>,
    desktop: Option<&str>,
    wsl: Option<&str>,
) -> PlatformCapabilities {
    let desktop = desktop.unwrap_or("");
    let has_wayland = wayland.is_some_and(|s| !s.is_empty());
    let has_x11 = x11.is_some_and(|s| !s.is_empty());
    let is_wsl = wsl.is_some_and(|s| !s.is_empty());

    let (session_type, mut notes) = if has_wayland {
        let lower = desktop.to_ascii_lowercase();
        if lower.contains("kde") || lower.contains("hyprland") || lower.contains("sway") {
            (
                format!("wayland ({desktop})"),
                vec!["Planned: zwlr_layer_shell_v1 + wl_surface.set_input_region + zwp_tablet_manager_v2.".to_owned()],
            )
        } else if lower.contains("gnome") {
            (
                format!("wayland ({desktop})"),
                vec!["GNOME Mutter omits wlr-layer-shell; planned XWayland fallback or CapInk GNOME Shell bridge.".to_owned()],
            )
        } else {
            (
                format!("wayland ({desktop})"),
                vec![
                    "Planned: wlr-layer-shell when compositor advertises zwlr_layer_shell_v1."
                        .to_owned(),
                ],
            )
        }
    } else if has_x11 {
        (
            format!("x11 ({desktop})"),
            vec![
                "Planned: ARGB visual + XShape click-through + XInput2 tablet support.".to_owned(),
            ],
        )
    } else {
        (
            format!("headless ({desktop})"),
            vec![
                "No WAYLAND_DISPLAY or DISPLAY set; planned X11 ARGB + XShape / Wayland layer-shell.".to_owned(),
            ],
        )
    };

    if is_wsl {
        notes.push(
            "WSL2 detected: valid for compilation and headless tests only; benchmark GPU/Wacom on physical Linux."
                .to_owned(),
        );
    }

    let monitors = probe_linux_drm_monitors();
    let hw_spec = probe_hardware_spec();
    let rec = recommend_profile(&hw_spec, PerformanceProfile::Auto);
    let (gpu_vendor, gpu_name, gpu_vram_mb) = match &hw_spec.primary_gpu {
        Some(g) => (
            g.vendor.as_str().to_owned(),
            g.name.clone(),
            g.dedicated_vram_mb,
        ),
        None => (GpuVendor::Unknown.as_str().to_owned(), "None".to_owned(), 0),
    };

    PlatformCapabilities {
        os: "linux".to_owned(),
        session_type,
        monitors,
        gpu_backend: "SoftwareTiledRenderer (Wayland/X11 shm)".to_owned(),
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
