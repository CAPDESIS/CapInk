use crate::PlatformCapabilities;
use capink_core::{MonitorId, MonitorRect};

/// Reports macOS overlay/sandbox strategy (`NSApplicationActivationPolicyAccessory`,
/// `[.canJoinAllSpaces, .fullScreenAuxiliary]`, `NSWindow.sharingType = .none`).
/// Reports truthful `gpu_available: false` and `capture_exclusion_supported: false`
/// until the native Metal/Cocoa backend is compiled on macOS.
pub fn probe_capabilities() -> PlatformCapabilities {
    let fallback_mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 2.0)
        .into_iter()
        .collect();

    PlatformCapabilities {
        os: "macos".to_owned(),
        session_type: "Cocoa / CoreGraphics (stub)".to_owned(),
        monitors: fallback_mon,
        gpu_backend: "SoftwareTiledRenderer (Metal backend pending)".to_owned(),
        gpu_available: false,
        wintab_dll_present: false,
        capture_exclusion_supported: false,
        notes: vec![
            "Native Cocoa/Metal overlay backend not yet built; reporting truthful gpu_available=false and capture_exclusion_supported=false."
                .to_owned(),
            "Planned: NSWindow.sharingType = .none for Zoom/OBS/ScreenCaptureKit exclusion and App Store sandbox RegisterEventHotKey."
                .to_owned(),
        ],
    }
}
