use std::collections::{HashMap, HashSet};

/// Logical action categories for click, double-click, and burst suppression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DebounceKey {
    ToggleOverlay,
    ToggleClickThrough,
    ToggleFreezeZoom,
    CycleBoardMode,
    CycleGridStyle,
    ClearBoard,
    ExportPdf,
    ScreenshotClipboard,
    ExportDiagnostics,
    ToggleCompact,
    ToggleStealthCapture,
    SwitchMonitor,
    ChangeTheme,
    ChangeLanguage,
    ChangeProfile,
    HideOrQuit,
    /// Undo, Redo, ColorCycle, StrokeWidth, Page navigation, etc. are never debounced.
    Repeatable,
}

impl DebounceKey {
    #[inline]
    pub const fn cooldown_ms(self, base_ms: u64) -> u64 {
        match self {
            Self::Repeatable => 0,
            Self::ExportPdf | Self::ExportDiagnostics | Self::ScreenshotClipboard => {
                if base_ms > 350 { base_ms } else { 350 }
            }
            _ => base_ms,
        }
    }
}

/// Deterministic timestamp-driven debouncer + single-flight guard (`#![forbid(unsafe_code)]`).
#[derive(Debug, Clone)]
pub struct ActionDebouncer {
    base_cooldown_ms: u64,
    last_trigger_ms: HashMap<DebounceKey, u64>,
    inflight: HashSet<DebounceKey>,
}

impl Default for ActionDebouncer {
    fn default() -> Self {
        Self::new(220)
    }
}

impl ActionDebouncer {
    pub fn new(base_cooldown_ms: u64) -> Self {
        Self {
            base_cooldown_ms: base_cooldown_ms.min(1_000),
            last_trigger_ms: HashMap::new(),
            inflight: HashSet::new(),
        }
    }

    pub const fn base_cooldown_ms(&self) -> u64 {
        self.base_cooldown_ms
    }

    pub fn set_base_cooldown_ms(&mut self, ms: u64) {
        self.base_cooldown_ms = ms.min(1_000);
    }

    /// Returns `true` and records timestamp when `key` is allowed at `now_ms`.
    /// Rejects accidental double-clicks/multi-clicks within the cooldown or while inflight.
    pub fn try_trigger(&mut self, key: DebounceKey, now_ms: u64) -> bool {
        if self.inflight.contains(&key) {
            return false;
        }
        let cooldown = key.cooldown_ms(self.base_cooldown_ms);
        if cooldown == 0 {
            return true;
        }
        if let Some(&prev) = self.last_trigger_ms.get(&key)
            && now_ms.saturating_sub(prev) < cooldown
        {
            return false;
        }
        self.last_trigger_ms.insert(key, now_ms);
        true
    }

    /// Acquires an exclusive in-flight guard for async/blocking actions (e.g. Export PDF / diag.zip).
    pub fn try_begin_inflight(&mut self, key: DebounceKey, now_ms: u64) -> bool {
        if !self.try_trigger(key, now_ms) {
            return false;
        }
        self.inflight.insert(key);
        true
    }

    /// Releases an in-flight guard once the operation completes.
    pub fn finish_inflight(&mut self, key: DebounceKey) {
        self.inflight.remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suppresses_double_clicks_within_cooldown_and_allows_repeatables() {
        let mut deb = ActionDebouncer::new(220);

        assert!(deb.try_trigger(DebounceKey::ToggleFreezeZoom, 1_000));
        // Double click 50ms later is suppressed
        assert!(!deb.try_trigger(DebounceKey::ToggleFreezeZoom, 1_050));
        // Other action is independent
        assert!(deb.try_trigger(DebounceKey::CycleBoardMode, 1_060));
        // After cooldown elapses, allowed again
        assert!(deb.try_trigger(DebounceKey::ToggleFreezeZoom, 1_220));

        // Repeatables (Undo/Redo/Color) never blocked
        for t in 0..10 {
            assert!(deb.try_trigger(DebounceKey::Repeatable, 1_000 + t));
        }
    }

    #[test]
    fn inflight_guard_blocks_concurrent_export_until_finished() {
        let mut deb = ActionDebouncer::default();
        assert!(deb.try_begin_inflight(DebounceKey::ExportPdf, 5_000));
        // Still inflight even after cooldown expires
        assert!(!deb.try_trigger(DebounceKey::ExportPdf, 9_000));
        deb.finish_inflight(DebounceKey::ExportPdf);
        assert!(deb.try_trigger(DebounceKey::ExportPdf, 9_000));
    }
}
