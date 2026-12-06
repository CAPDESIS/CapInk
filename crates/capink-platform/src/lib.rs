//! Cross-platform OS adapters for CapInk.

pub mod linux;
pub mod macos;
#[cfg(target_os = "windows")]
pub mod windows;

use capink_core::MonitorRect;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("OS API error: {0}")]
    Os(String),
    #[error("feature unsupported on this compositor/OS: {0}")]
    Unsupported(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaptureVisibility {
    VisibleInCapture,
    ExcludedFromCapture,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformCapabilities {
    pub os: String,
    pub session_type: String,
    pub monitors: Vec<MonitorRect>,
    pub gpu_backend: String,
    pub gpu_available: bool,
    pub wintab_dll_present: bool,
    pub capture_exclusion_supported: bool,
    pub notes: Vec<String>,
}

pub fn probe_platform_capabilities() -> PlatformCapabilities {
    #[cfg(target_os = "windows")]
    {
        windows::probe_capabilities()
    }
    #[cfg(target_os = "macos")]
    {
        macos::probe_capabilities()
    }
    #[cfg(target_os = "linux")]
    {
        linux::probe_capabilities()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        PlatformCapabilities {
            os: std::env::consts::OS.to_owned(),
            session_type: "unknown".to_owned(),
            monitors: Vec::new(),
            gpu_backend: "SoftwareTiledRenderer".to_owned(),
            gpu_available: false,
            wintab_dll_present: false,
            capture_exclusion_supported: false,
            notes: vec!["Unsupported desktop target".to_owned()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_and_linux_capability_probes_report_truthful_stub_flags() {
        let mac = macos::probe_capabilities();
        assert_eq!(mac.os, "macos");
        assert!(!mac.gpu_available);
        assert!(!mac.capture_exclusion_supported);
        assert!(!mac.wintab_dll_present);
        assert!(!mac.monitors.is_empty());

        let lin = linux::probe_capabilities();
        assert_eq!(lin.os, "linux");
        assert!(!lin.gpu_available);
        assert!(!lin.capture_exclusion_supported);
        assert!(!lin.wintab_dll_present);
        assert!(!lin.monitors.is_empty());
    }

    #[test]
    fn platform_capabilities_monitors_have_valid_dimensions_and_dpi() {
        for caps in [macos::probe_capabilities(), linux::probe_capabilities()] {
            assert!(!caps.monitors.is_empty());
            for mon in &caps.monitors {
                assert!(mon.width > 0);
                assert!(mon.height > 0);
                assert!(mon.dpi_scale.is_finite() && (0.25..=8.0).contains(&mon.dpi_scale));
            }
        }
        assert_ne!(
            CaptureVisibility::VisibleInCapture,
            CaptureVisibility::ExcludedFromCapture
        );
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn host_platform_probe_returns_non_empty_monitors_and_valid_dpi() {
        let caps = probe_platform_capabilities();
        assert!(!caps.os.is_empty());
        assert!(!caps.monitors.is_empty());
        for mon in &caps.monitors {
            assert!(mon.width > 0);
            assert!(mon.height > 0);
            assert!(mon.dpi_scale.is_finite() && (0.25..=8.0).contains(&mon.dpi_scale));
        }
    }
}
