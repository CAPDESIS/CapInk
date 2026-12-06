use crate::PlatformCapabilities;
use capink_core::{MonitorId, MonitorRect};

/// Detects Linux X11 vs Wayland compositor capabilities (`KDE KWin` / `wlroots` / `GNOME Mutter`).
pub fn probe_capabilities() -> PlatformCapabilities {
    let wayland = std::env::var("WAYLAND_DISPLAY").ok();
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let is_wsl = std::env::var("WSL_DISTRO_NAME").is_ok();

    let (session_type, mut notes) = if wayland.is_some() {
        let lower = desktop.to_ascii_lowercase();
        if lower.contains("kde") || lower.contains("hyprland") || lower.contains("sway") {
            (
                format!("wayland ({desktop})"),
                vec!["Supports zwlr_layer_shell_v1 + wl_surface.set_input_region + zwp_tablet_manager_v2.".to_owned()],
            )
        } else if lower.contains("gnome") {
            (
                format!("wayland ({desktop})"),
                vec!["GNOME Mutter omits wlr-layer-shell; use XWayland fallback or CapInk GNOME Shell bridge.".to_owned()],
            )
        } else {
            (
                format!("wayland ({desktop})"),
                vec![
                    "Using wlr-layer-shell when compositor advertises zwlr_layer_shell_v1."
                        .to_owned(),
                ],
            )
        }
    } else {
        (
            format!("x11 ({desktop})"),
            vec!["Uses ARGB visual + XShape click-through + XInput2 tablet support.".to_owned()],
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
