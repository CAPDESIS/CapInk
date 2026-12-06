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
