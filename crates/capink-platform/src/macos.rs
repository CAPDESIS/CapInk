use crate::PlatformCapabilities;
use capink_core::{MonitorId, MonitorRect};

/// Reports macOS overlay/sandbox strategy (`NSApplicationActivationPolicyAccessory`,
/// `[.canJoinAllSpaces, .fullScreenAuxiliary]`, `NSWindow.sharingType = .none`).
pub fn probe_capabilities() -> PlatformCapabilities {
    let fallback_mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 2.0)
        .into_iter()
        .collect();

    PlatformCapabilities {
        os: "macos".to_owned(),
        session_type: "Cocoa / CoreGraphics".to_owned(),
        monitors: fallback_mon,
        gpu_backend: "Metal / SoftwareTiledRenderer".to_owned(),
        gpu_available: true,
        wintab_dll_present: false,
        capture_exclusion_supported: true,
        notes: vec![
            "Uses NSWindow.sharingType = .none to exclude mini-toolbar from Zoom/OBS/ScreenCaptureKit."
                .to_owned(),
            "App Store sandbox builds use RegisterEventHotKey (no CGEventTap) and disable self-updater."
                .to_owned(),
        ],
    }
}
