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

/// Registration state of a system tray icon, shared by the Windows shell integration.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TrayIconState {
    added: bool,
    taskbar_created_msg: u32,
}

#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
impl TrayIconState {
    pub(crate) fn new(added: bool, taskbar_created_msg: u32) -> Self {
        Self {
            added,
            taskbar_created_msg,
        }
    }

    pub(crate) fn is_added(&self) -> bool {
        self.added
    }

    pub(crate) fn taskbar_created_message(&self) -> u32 {
        self.taskbar_created_msg
    }

    /// Returns `true` only for the registered, non-zero `TaskbarCreated` broadcast message.
    pub(crate) fn is_taskbar_created(&self, msg: u32) -> bool {
        let registered = self.taskbar_created_message();
        registered != 0 && msg == registered
    }

    /// Records the outcome of re-adding the icon after `TaskbarCreated`; `added` becomes true
    /// only on success so tooltip updates and teardown never target an icon that is not present.
    pub(crate) fn record_readd(&mut self, succeeded: bool) -> bool {
        self.added = succeeded;
        succeeded
    }
}

#[cfg(test)]
mod tests {
    use super::TrayIconState;

    #[test]
    fn tray_icon_state_matches_only_registered_taskbar_created_message() {
        let state = TrayIconState::new(true, 0xC123);
        assert!(state.is_added());
        assert_eq!(state.taskbar_created_message(), 0xC123);
        assert!(!state.is_taskbar_created(0));
        assert!(!state.is_taskbar_created(0xC122));
        assert!(!state.is_taskbar_created(0xC124));
        assert!(state.is_taskbar_created(0xC123));

        let unregistered = TrayIconState::new(true, 0);
        assert!(!unregistered.is_taskbar_created(0));
    }

    #[test]
    fn tray_icon_state_tracks_readd_outcome_and_clears_on_failure() {
        let mut state = TrayIconState::new(true, 0xC123);
        assert!(!state.record_readd(false));
        assert!(!state.is_added());
        assert!(state.record_readd(true));
        assert!(state.is_added());
        assert!(!state.record_readd(false));
        assert!(!state.is_added());
    }
}
