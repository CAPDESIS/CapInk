use capink_core::MonitorRect;

/// Cross-platform display monitor enumeration interface.
pub trait DisplayProbe {
    /// Enumerates active displays in deterministic order (primary display first).
    fn enumerate_monitors(&self) -> Vec<MonitorRect>;
}

/// Host-platform monitor probe delegating to the active OS backend.
#[derive(Debug, Default, Clone, Copy)]
pub struct PlatformMonitorProbe;

impl DisplayProbe for PlatformMonitorProbe {
    fn enumerate_monitors(&self) -> Vec<MonitorRect> {
        #[cfg(target_os = "windows")]
        {
            crate::windows::monitors::WindowsDisplayProbe.enumerate_monitors()
        }
        #[cfg(target_os = "macos")]
        {
            crate::macos::MacosDisplayProbe.enumerate_monitors()
        }
        #[cfg(target_os = "linux")]
        {
            crate::linux::LinuxDisplayProbe.enumerate_monitors()
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
        {
            Vec::new()
        }
    }
}
