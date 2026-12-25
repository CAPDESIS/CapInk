/// Logical action categories for click, double-click, and burst suppression.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DebounceKey {
    /// Toggle visibility of the annotation overlay.
    ToggleOverlay,
    /// Toggle click-through passthrough mode.
    ToggleClickThrough,
    /// Toggle freeze-frame zoom capture mode.
    ToggleFreezeZoom,
    /// Cycle between transparent, whiteboard, and blackboard modes.
    CycleBoardMode,
    /// Cycle background grid styles.
    CycleGridStyle,
    /// Clear all ink on the current page.
    ClearBoard,
    /// Export the current board or deck to PDF.
    ExportPdf,
    /// Copy a board screenshot to the clipboard.
    ScreenshotClipboard,
    /// Export diagnostic logs and state.
    ExportDiagnostics,
    /// Toggle compact toolbar presentation.
    ToggleCompact,
    /// Toggle capture-exclusion stealth mode.
    ToggleStealthCapture,
    /// Move the overlay to another monitor.
    SwitchMonitor,
    /// Change toolbar or app theme.
    ChangeTheme,
    /// Change active UI language.
    ChangeLanguage,
    /// Switch active hotkey or performance profile.
    ChangeProfile,
    /// Hide the overlay or quit the app.
    HideOrQuit,
    /// Toggle filled shape rendering.
    ToggleShapeFilled,
    /// Cycle solid, dashed, and dotted stroke styles.
    CycleStrokeStyle,
    /// Save a PNG snapshot to disk.
    SaveSnapshotPng,
    /// Toggle the presenter countdown timer.
    ToggleTimer,
    /// Toggle the screen magnifier loupe.
    ToggleLoupe,
    /// Toggle rainbow ink gradient mode.
    ToggleRainbowInk,
    /// Cycle the text tool font family.
    CycleTextFont,
    /// Toggle the pill backdrop behind text annotations.
    ToggleTextBackdrop,
    /// Toggle the cursor highlight halo.
    ToggleCursorHighlight,
    /// Toggle the presenter camera bubble overlay.
    ToggleCameraBubble,
    /// Toggle the keycast HUD overlay.
    ToggleKeyCastHud,
    /// Undo, Redo, ColorCycle, StrokeWidth, Page navigation, etc. are never debounced.
    Repeatable,
}

impl DebounceKey {
    const COUNT: usize = 28;

    #[inline]
    const fn index(self) -> usize {
        match self {
            Self::ToggleOverlay => 0,
            Self::ToggleClickThrough => 1,
            Self::ToggleFreezeZoom => 2,
            Self::CycleBoardMode => 3,
            Self::CycleGridStyle => 4,
            Self::ClearBoard => 5,
            Self::ExportPdf => 6,
            Self::ScreenshotClipboard => 7,
            Self::ExportDiagnostics => 8,
            Self::ToggleCompact => 9,
            Self::ToggleStealthCapture => 10,
            Self::SwitchMonitor => 11,
            Self::ChangeTheme => 12,
            Self::ChangeLanguage => 13,
            Self::ChangeProfile => 14,
            Self::HideOrQuit => 15,
            Self::ToggleShapeFilled => 16,
            Self::CycleStrokeStyle => 17,
            Self::SaveSnapshotPng => 18,
            Self::ToggleTimer => 19,
            Self::ToggleLoupe => 20,
            Self::ToggleRainbowInk => 21,
            Self::CycleTextFont => 22,
            Self::ToggleTextBackdrop => 23,
            Self::ToggleCursorHighlight => 24,
            Self::ToggleCameraBubble => 25,
            Self::ToggleKeyCastHud => 26,
            Self::Repeatable => 27,
        }
    }

    /// Returns the effective cooldown in milliseconds for this key given `base_ms`.
    #[inline]
    pub const fn cooldown_ms(self, base_ms: u64) -> u64 {
        match self {
            Self::Repeatable => 0,
            Self::ExportPdf
            | Self::ExportDiagnostics
            | Self::ScreenshotClipboard
            | Self::SaveSnapshotPng => {
                if base_ms > 350 {
                    base_ms
                } else {
                    350
                }
            }
            _ => base_ms,
        }
    }
}

/// Deterministic timestamp-driven zero-allocation debouncer + single-flight guard (`#![forbid(unsafe_code)]`).
#[derive(Debug, Clone)]
pub struct ActionDebouncer {
    base_cooldown_ms: u64,
    last_trigger_ms: [Option<u64>; DebounceKey::COUNT],
    inflight_mask: u32,
}

impl Default for ActionDebouncer {
    fn default() -> Self {
        Self::new(220)
    }
}

impl ActionDebouncer {
    /// Creates a debouncer with `base_cooldown_ms` clamped to at most 1,000 ms.
    pub const fn new(base_cooldown_ms: u64) -> Self {
        let clamped = if base_cooldown_ms > 1_000 {
            1_000
        } else {
            base_cooldown_ms
        };
        Self {
            base_cooldown_ms: clamped,
            last_trigger_ms: [None; DebounceKey::COUNT],
            inflight_mask: 0,
        }
    }

    /// Returns the configured base cooldown in milliseconds.
    pub const fn base_cooldown_ms(&self) -> u64 {
        self.base_cooldown_ms
    }

    /// Updates the base cooldown in milliseconds, clamped to at most 1,000 ms.
    pub fn set_base_cooldown_ms(&mut self, ms: u64) {
        self.base_cooldown_ms = ms.min(1_000);
    }

    /// Returns `true` and records timestamp when `key` is allowed at `now_ms`.
    /// Rejects accidental double-clicks/multi-clicks within the cooldown or while inflight.
    #[inline]
    pub fn try_trigger(&mut self, key: DebounceKey, now_ms: u64) -> bool {
        if key == DebounceKey::Repeatable {
            return true;
        }
        let idx = key.index();
        let bit = 1u32 << idx;
        if (self.inflight_mask & bit) != 0 {
            return false;
        }
        let cooldown = key.cooldown_ms(self.base_cooldown_ms);
        if cooldown == 0 {
            return true;
        }
        if let Some(prev) = self.last_trigger_ms[idx]
            && now_ms.saturating_sub(prev) < cooldown
        {
            return false;
        }
        self.last_trigger_ms[idx] = Some(now_ms);
        true
    }

    /// Acquires an exclusive in-flight guard for async/blocking actions (e.g. Export PDF / diag.zip).
    #[inline]
    pub fn try_begin_inflight(&mut self, key: DebounceKey, now_ms: u64) -> bool {
        if !self.try_trigger(key, now_ms) {
            return false;
        }
        if key == DebounceKey::Repeatable {
            return true;
        }
        self.inflight_mask |= 1u32 << key.index();
        true
    }

    /// Releases an in-flight guard once the operation completes.
    #[inline]
    pub fn finish_inflight(&mut self, key: DebounceKey) {
        self.inflight_mask &= !(1u32 << key.index());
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

    #[test]
    fn repeatable_is_never_blocked_even_when_marked_inflight() {
        let mut deb = ActionDebouncer::default();
        assert!(deb.try_begin_inflight(DebounceKey::Repeatable, 100));
        for t in 0..5 {
            assert!(deb.try_trigger(DebounceKey::Repeatable, 100 + t));
        }
        assert!(deb.try_begin_inflight(DebounceKey::Repeatable, 101));
    }
}
