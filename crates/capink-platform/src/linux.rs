use crate::PlatformCapabilities;
use capink_core::{MonitorId, MonitorRect};

#[derive(Debug, Default, Clone, Copy)]
pub struct LinuxDisplayProbe;

impl crate::traits::DisplayProbe for LinuxDisplayProbe {
    fn enumerate_monitors(&self) -> Vec<MonitorRect> {
        probe_capabilities().monitors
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

    let fallback_mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0)
        .into_iter()
        .collect();

    PlatformCapabilities {
        os: "linux".to_owned(),
        session_type,
        monitors: fallback_mon,
        gpu_backend: "SoftwareTiledRenderer (Wayland/X11 shm)".to_owned(),
        gpu_available: false,
        wintab_dll_present: false,
        capture_exclusion_supported: false,
        notes,
    }
}
