use serde::{Deserialize, Serialize};

/// Physical input device class originating a pointer event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PointerSource {
    /// Active stylus or digitizer pen.
    Pen,
    /// Capacitive finger or palm touch contact.
    Touch,
    /// Mouse or trackpad pointer.
    Mouse,
}

/// Logical stylus button state associated with a pointer event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PenButton {
    /// Primary pen tip or left mouse button.
    Primary,
    /// Side barrel button on the stylus.
    Barrel,
    /// Inverted eraser end of the stylus.
    EraserTip,
}

/// Configuration for strict stylus-only palm rejection.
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

/// Outcome returned by palm rejection for an incoming pointer event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PalmDecision {
    /// Allow the event to draw with the active tool.
    AllowDraw,
    /// Allow the event to erase ink.
    AllowErase,
    /// Ignore the event as accidental palm or suppressed touch input.
    RejectPalm,
}

/// Stateful palm rejection tracker handling stylus proximity, contacts, and post-lift guards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PalmRejectionState {
    config: PalmRejectionConfig,
    pen_in_proximity: bool,
    /// Pen contacts currently down, tracked by contact id so one Up cannot release the others.
    down_contacts: [u32; MAX_PEN_CONTACTS],
    down_count: usize,
    last_pen_event_us: Option<u64>,
    /// Instant the pen left proximity; the post-lift guard is measured from here.
    proximity_exit_us: Option<u64>,
}

/// Maximum simultaneous pen contacts tracked (hardware exposes far fewer).
const MAX_PEN_CONTACTS: usize = 8;

impl Default for PalmRejectionState {
    fn default() -> Self {
        Self::new(PalmRejectionConfig::default())
    }
}

impl PalmRejectionState {
    /// Creates a new tracker initialized with `config`.
    pub const fn new(config: PalmRejectionConfig) -> Self {
        Self {
            config,
            pen_in_proximity: false,
            down_contacts: [0; MAX_PEN_CONTACTS],
            down_count: 0,
            last_pen_event_us: None,
            proximity_exit_us: None,
        }
    }

    fn pen_down(&self) -> bool {
        self.down_count > 0
    }

    fn set_contact(&mut self, contact_id: u32, down: bool) {
        let live = &self.down_contacts[..self.down_count];
        let pos = live.iter().position(|c| *c == contact_id);
        match (down, pos) {
            (true, None) if self.down_count < MAX_PEN_CONTACTS => {
                self.down_contacts[self.down_count] = contact_id;
                self.down_count += 1;
            }
            (false, Some(i)) => {
                self.down_contacts[i] = self.down_contacts[self.down_count - 1];
                self.down_count -= 1;
            }
            _ => {}
        }
    }

    /// Returns the active palm rejection configuration.
    pub const fn config(&self) -> PalmRejectionConfig {
        self.config
    }

    /// Replaces the active palm rejection configuration.
    pub fn set_config(&mut self, config: PalmRejectionConfig) {
        self.config = config;
    }

    /// Records whether a stylus is currently inside digitizer proximity at `timestamp_us`.
    pub fn set_pen_proximity(&mut self, in_proximity: bool, timestamp_us: u64) {
        self.pen_in_proximity = in_proximity;
        if in_proximity {
            self.last_pen_event_us = Some(timestamp_us);
            self.proximity_exit_us = None;
        } else {
            self.down_count = 0;
            self.proximity_exit_us = Some(timestamp_us);
        }
    }

    /// Evaluates whether an incoming pointer event should draw, erase, or be rejected as palm/touch.
    ///
    /// Callers without per-contact identity are treated as a single pen contact (id 0).
    pub fn evaluate(
        &mut self,
        source: PointerSource,
        button: PenButton,
        is_down_or_active: bool,
        timestamp_us: u64,
    ) -> PalmDecision {
        self.evaluate_contact(source, button, is_down_or_active, timestamp_us, 0)
    }

    /// Same as [`Self::evaluate`] but with a pen contact id: the mouse stays rejected until
    /// every pen contact that went down has gone up (or the pen leaves proximity).
    pub fn evaluate_contact(
        &mut self,
        source: PointerSource,
        button: PenButton,
        is_down_or_active: bool,
        timestamp_us: u64,
        contact_id: u32,
    ) -> PalmDecision {
        match source {
            PointerSource::Pen => {
                self.pen_in_proximity = true;
                self.proximity_exit_us = None;
                self.set_contact(contact_id, is_down_or_active);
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
                if self.pen_in_proximity || self.pen_down() {
                    return PalmDecision::RejectPalm;
                }
                if let Some(last_pen) = self.proximity_exit_us.or(self.last_pen_event_us) {
                    let guard_us = self.config.post_lift_guard_ms.saturating_mul(1_000);
                    if timestamp_us.saturating_sub(last_pen) < guard_us {
                        return PalmDecision::RejectPalm;
                    }
                }
                PalmDecision::AllowDraw
            }
            PointerSource::Mouse => {
                if self.pen_down() {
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

    #[test]
    fn mouse_stays_rejected_until_every_pen_contact_is_up() {
        let mut palm = PalmRejectionState::default();
        for id in [1, 2] {
            assert_eq!(
                palm.evaluate_contact(PointerSource::Pen, PenButton::Primary, true, 10_000, id),
                PalmDecision::AllowDraw
            );
        }
        // One contact lifts; the other is still down one second later.
        palm.evaluate_contact(PointerSource::Pen, PenButton::Primary, false, 20_000, 1);
        assert_eq!(
            palm.evaluate(PointerSource::Mouse, PenButton::Primary, true, 1_020_000),
            PalmDecision::RejectPalm
        );
        palm.evaluate_contact(PointerSource::Pen, PenButton::Primary, false, 1_030_000, 2);
        // Pen still hovering: the 100 ms proximity guard has passed.
        assert_eq!(
            palm.evaluate(PointerSource::Mouse, PenButton::Primary, true, 1_200_000),
            PalmDecision::AllowDraw
        );
    }

    #[test]
    fn post_lift_guard_is_measured_from_proximity_exit() {
        let mut palm = PalmRejectionState::new(PalmRejectionConfig {
            strict_stylus_only: false,
            post_lift_guard_ms: 350,
        });
        palm.set_pen_proximity(true, 1_000);
        // Pen hovers for 10 s without events, then leaves.
        palm.set_pen_proximity(false, 10_000_000);
        assert_eq!(
            palm.evaluate(PointerSource::Touch, PenButton::Primary, true, 10_200_000),
            PalmDecision::RejectPalm
        );
        assert_eq!(
            palm.evaluate(PointerSource::Touch, PenButton::Primary, true, 10_349_999),
            PalmDecision::RejectPalm
        );
        assert_eq!(
            palm.evaluate(PointerSource::Touch, PenButton::Primary, true, 10_350_000),
            PalmDecision::AllowDraw
        );
    }
}
