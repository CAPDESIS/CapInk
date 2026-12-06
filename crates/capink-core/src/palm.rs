use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PointerSource {
    Pen,
    Touch,
    Mouse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PenButton {
    Primary,
    Barrel,
    EraserTip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PalmRejectionConfig {
    /// When `true` (default), touch input never draws on the canvas.
    pub strict_stylus_only: bool,
    /// Guard window in milliseconds after lifting the pen where accidental touch is suppressed.
    pub post_lift_guard_ms: u64,
}

impl Default for PalmRejectionConfig {
    fn default() -> Self {
        Self {
            strict_stylus_only: true,
            post_lift_guard_ms: 350,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PalmDecision {
    AllowDraw,
    AllowErase,
    RejectPalm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PalmRejectionState {
    config: PalmRejectionConfig,
    pen_in_proximity: bool,
    pen_down: bool,
    last_pen_event_us: Option<u64>,
}

impl Default for PalmRejectionState {
    fn default() -> Self {
        Self::new(PalmRejectionConfig::default())
    }
}

impl PalmRejectionState {
    pub const fn new(config: PalmRejectionConfig) -> Self {
        Self {
            config,
            pen_in_proximity: false,
            pen_down: false,
            last_pen_event_us: None,
        }
    }

    pub const fn config(&self) -> PalmRejectionConfig {
        self.config
    }

    pub fn set_config(&mut self, config: PalmRejectionConfig) {
        self.config = config;
    }

    pub fn set_pen_proximity(&mut self, in_proximity: bool, timestamp_us: u64) {
        self.pen_in_proximity = in_proximity;
        if in_proximity {
            self.last_pen_event_us = Some(timestamp_us);
        } else {
            self.pen_down = false;
        }
    }

    /// Evaluates whether an incoming pointer event should draw, erase, or be rejected as palm/touch.
    pub fn evaluate(
        &mut self,
        source: PointerSource,
        button: PenButton,
        is_down_or_active: bool,
        timestamp_us: u64,
    ) -> PalmDecision {
        match source {
            PointerSource::Pen => {
                self.pen_in_proximity = true;
                self.pen_down = is_down_or_active;
                self.last_pen_event_us = Some(timestamp_us);
                match button {
                    PenButton::EraserTip => PalmDecision::AllowErase,
                    PenButton::Primary | PenButton::Barrel => PalmDecision::AllowDraw,
                }
            }
            PointerSource::Touch => {
                if self.config.strict_stylus_only {
                    return PalmDecision::RejectPalm;
                }
                if self.pen_in_proximity || self.pen_down {
                    return PalmDecision::RejectPalm;
                }
                if let Some(last_pen) = self.last_pen_event_us {
                    let guard_us = self.config.post_lift_guard_ms.saturating_mul(1_000);
                    if timestamp_us.saturating_sub(last_pen) < guard_us {
                        return PalmDecision::RejectPalm;
                    }
                }
                PalmDecision::AllowDraw
            }
            PointerSource::Mouse => {
                if self.pen_down {
                    // Prevent mouse jitter generated concurrently by certain drivers during active pen stroke.
                    return PalmDecision::RejectPalm;
                }
                if let Some(last_pen) = self.last_pen_event_us {
                    let guard_us = 100_000;
                    if self.pen_in_proximity && timestamp_us.saturating_sub(last_pen) < guard_us {
                        return PalmDecision::RejectPalm;
                    }
                }
                PalmDecision::AllowDraw
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_palm_rejection_blocks_all_touch_and_routes_eraser() {
        let mut palm = PalmRejectionState::default();
        assert_eq!(
            palm.evaluate(PointerSource::Touch, PenButton::Primary, true, 1_000),
            PalmDecision::RejectPalm
        );
        assert_eq!(
            palm.evaluate(PointerSource::Pen, PenButton::Primary, true, 2_000),
            PalmDecision::AllowDraw
        );
        assert_eq!(
            palm.evaluate(PointerSource::Pen, PenButton::EraserTip, true, 3_000),
            PalmDecision::AllowErase
        );
        assert_eq!(
            palm.evaluate(PointerSource::Mouse, PenButton::Primary, true, 4_000),
            PalmDecision::RejectPalm
        );
    }

    #[test]
    fn permissive_touch_respects_post_lift_guard_window() {
        let mut palm = PalmRejectionState::new(PalmRejectionConfig {
            strict_stylus_only: false,
            post_lift_guard_ms: 350,
        });
        assert_eq!(
            palm.evaluate(PointerSource::Pen, PenButton::Primary, false, 100_000),
            PalmDecision::AllowDraw
        );
        palm.set_pen_proximity(false, 100_000);
        // 150ms later -> still within 350ms guard
        assert_eq!(
            palm.evaluate(PointerSource::Touch, PenButton::Primary, true, 250_000),
            PalmDecision::RejectPalm
        );
        // 400ms later -> allowed
        assert_eq!(
            palm.evaluate(PointerSource::Touch, PenButton::Primary, true, 500_000),
            PalmDecision::AllowDraw
        );
    }

    #[test]
    fn mouse_proximity_guard_and_barrel_button() {
        let mut palm = PalmRejectionState::default();

        // Pen Barrel button maps to AllowDraw
        assert_eq!(
            palm.evaluate(PointerSource::Pen, PenButton::Barrel, true, 10_000),
            PalmDecision::AllowDraw
        );

        // Lift pen (pen_down = false, pen_in_proximity = true)
        assert_eq!(
            palm.evaluate(PointerSource::Pen, PenButton::Primary, false, 20_000),
            PalmDecision::AllowDraw
        );
        // Mouse within 100ms while pen_in_proximity == true -> RejectPalm
        assert_eq!(
            palm.evaluate(PointerSource::Mouse, PenButton::Primary, true, 80_000),
            PalmDecision::RejectPalm
        );
        // Mouse at >= 100ms while pen_in_proximity == true -> AllowDraw
        assert_eq!(
            palm.evaluate(PointerSource::Mouse, PenButton::Primary, true, 120_000),
            PalmDecision::AllowDraw
        );

        // When pen leaves proximity, Mouse is immediately allowed even < 100ms
        assert_eq!(
            palm.evaluate(PointerSource::Pen, PenButton::Primary, false, 200_000),
            PalmDecision::AllowDraw
        );
        palm.set_pen_proximity(false, 200_000);
        assert_eq!(
            palm.evaluate(PointerSource::Mouse, PenButton::Primary, true, 210_000),
            PalmDecision::AllowDraw
        );
    }

    #[test]
    fn mouse_unblocked_on_pen_proximity_leave_without_explicit_up() {
        let mut palm = PalmRejectionState::default();
        // Pen Down sets pen_down = true; Mouse is blocked
        assert_eq!(
            palm.evaluate(PointerSource::Pen, PenButton::Primary, true, 10_000),
            PalmDecision::AllowDraw
        );
        assert_eq!(
            palm.evaluate(PointerSource::Mouse, PenButton::Primary, true, 15_000),
            PalmDecision::RejectPalm
        );

        // Pen leaves proximity directly without an explicit Up event -> clears pen_down
        palm.set_pen_proximity(false, 20_000);
        assert_eq!(
            palm.evaluate(PointerSource::Mouse, PenButton::Primary, true, 21_000),
            PalmDecision::AllowDraw
        );
    }
}
