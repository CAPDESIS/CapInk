use serde::{Deserialize, Serialize};

/// Rendering quality tier ordered from lowest latency to highest visual fidelity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum QualityTier {
    /// Minimum latency mode: disables shadows/halo AA, forces battery power-save.
    Q0LowLatency = 0,
    /// Balanced mode: fast polyline strokes, simplified highlighter.
    Q1Balanced = 1,
    /// High quality: standard AA strokes, single-pass glow.
    Q2High = 2,
    /// Ultra quality: full AA variable-width ribbons, multi-pass laser halo, spotlight vignette.
    Q3Ultra = 3,
}

/// Policy parameters governing adaptive quality tier transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct QualityPolicy {
    /// Target frame budget in microseconds (default `8_333` for 120Hz or `16_000` for 60Hz).
    pub target_frame_budget_us: u64,
    /// Force `Q0LowLatency` whenever system runs on battery.
    pub force_q0_on_battery: bool,
}

impl Default for QualityPolicy {
    fn default() -> Self {
        Self {
            target_frame_budget_us: 16_000,
            force_q0_on_battery: true,
        }
    }
}

/// Adaptive quality tier controller with hysteresis so rendering degrades smoothly `Q3 -> Q0` before latency spikes.
#[derive(Debug, Clone)]
pub struct QualityController {
    policy: QualityPolicy,
    tier: QualityTier,
    max_tier: QualityTier,
    on_battery: bool,
    consecutive_over_budget: u8,
    consecutive_under_budget: u8,
}

impl Default for QualityController {
    fn default() -> Self {
        Self::new(QualityPolicy::default())
    }
}

const fn clamp_quality_tier(tier: QualityTier, max_tier: QualityTier) -> QualityTier {
    match (tier, max_tier) {
        (QualityTier::Q0LowLatency, _) | (_, QualityTier::Q0LowLatency) => {
            QualityTier::Q0LowLatency
        }
        (QualityTier::Q1Balanced, _) | (_, QualityTier::Q1Balanced) => QualityTier::Q1Balanced,
        (QualityTier::Q2High, _) | (_, QualityTier::Q2High) => QualityTier::Q2High,
        (QualityTier::Q3Ultra, QualityTier::Q3Ultra) => QualityTier::Q3Ultra,
    }
}

impl QualityController {
    /// Creates a controller with `policy` and `QualityTier::Q3Ultra` as the ceiling.
    pub const fn new(policy: QualityPolicy) -> Self {
        Self::with_max_tier(policy, QualityTier::Q3Ultra)
    }

    /// Creates a controller with `policy` capped at `max_tier`.
    pub const fn with_max_tier(policy: QualityPolicy, max_tier: QualityTier) -> Self {
        Self {
            policy,
            tier: max_tier,
            max_tier,
            on_battery: false,
            consecutive_over_budget: 0,
            consecutive_under_budget: 0,
        }
    }

    /// Returns the configured maximum quality tier.
    pub const fn max_tier(&self) -> QualityTier {
        self.max_tier
    }

    /// Updates the policy and ceiling tier, clamping the current tier and resetting hysteresis counters.
    pub fn set_policy_and_max_tier(&mut self, policy: QualityPolicy, max_tier: QualityTier) {
        self.policy = policy;
        self.max_tier = max_tier;
        self.tier = clamp_quality_tier(self.tier, max_tier);
        self.consecutive_over_budget = 0;
        self.consecutive_under_budget = 0;
    }

    /// Returns the active quality tier after applying battery power-save and ceiling clamps.
    pub const fn current_tier(&self) -> QualityTier {
        if self.on_battery && self.policy.force_q0_on_battery {
            QualityTier::Q0LowLatency
        } else {
            clamp_quality_tier(self.tier, self.max_tier)
        }
    }

    /// Updates whether the host is currently running on battery power.
    pub fn set_on_battery(&mut self, on_battery: bool) {
        self.on_battery = on_battery;
    }

    /// Records a measured frame duration in microseconds and returns the resulting tier.
    pub fn record_frame_time_us(&mut self, frame_time_us: u64) -> QualityTier {
        if self.on_battery && self.policy.force_q0_on_battery {
            return QualityTier::Q0LowLatency;
        }

        let degrade_threshold = self.policy.target_frame_budget_us;
        let upgrade_threshold = self.policy.target_frame_budget_us / 2;

        if frame_time_us > degrade_threshold {
            self.consecutive_over_budget = self.consecutive_over_budget.saturating_add(1);
            self.consecutive_under_budget = 0;
            if self.consecutive_over_budget >= 3 {
                self.consecutive_over_budget = 0;
                self.tier = match self.tier {
                    QualityTier::Q3Ultra => QualityTier::Q2High,
                    QualityTier::Q2High => QualityTier::Q1Balanced,
                    QualityTier::Q1Balanced | QualityTier::Q0LowLatency => {
                        QualityTier::Q0LowLatency
                    }
                };
            }
        } else if frame_time_us < upgrade_threshold {
            self.consecutive_under_budget = self.consecutive_under_budget.saturating_add(1);
            self.consecutive_over_budget = 0;
            if self.consecutive_under_budget >= 12 {
                self.consecutive_under_budget = 0;
                let next = match self.tier {
                    QualityTier::Q0LowLatency => QualityTier::Q1Balanced,
                    QualityTier::Q1Balanced => QualityTier::Q2High,
                    QualityTier::Q2High | QualityTier::Q3Ultra => QualityTier::Q3Ultra,
                };
                self.tier = clamp_quality_tier(next, self.max_tier);
            }
        } else {
            self.consecutive_over_budget = 0;
            self.consecutive_under_budget = 0;
        }

        self.current_tier()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degrades_q3_to_q0_under_load_and_forces_q0_on_battery() {
        let mut ctrl = QualityController::default();
        assert_eq!(ctrl.current_tier(), QualityTier::Q3Ultra);

        for _ in 0..3 {
            ctrl.record_frame_time_us(22_000);
        }
        assert_eq!(ctrl.current_tier(), QualityTier::Q2High);

        for _ in 0..6 {
            ctrl.record_frame_time_us(24_000);
        }
        assert_eq!(ctrl.current_tier(), QualityTier::Q0LowLatency);

        // Plugged back & fast frames recover
        for _ in 0..36 {
            ctrl.record_frame_time_us(3_000);
        }
        assert_eq!(ctrl.current_tier(), QualityTier::Q3Ultra);

        // Battery immediately forces Q0
        ctrl.set_on_battery(true);
        assert_eq!(ctrl.current_tier(), QualityTier::Q0LowLatency);
    }

    #[test]
    fn hysteresis_deadband_upgrade_count_and_battery_policy() {
        let mut ctrl = QualityController::new(QualityPolicy {
            target_frame_budget_us: 16_000,
            force_q0_on_battery: false,
        });

        // force_q0_on_battery = false must not force Q0
        ctrl.set_on_battery(true);
        assert_eq!(ctrl.current_tier(), QualityTier::Q3Ultra);

        // 2 over-budget frames + 1 deadband frame resets consecutive_over_budget (no degrade on 3rd)
        assert_eq!(ctrl.record_frame_time_us(20_000), QualityTier::Q3Ultra);
        assert_eq!(ctrl.record_frame_time_us(20_000), QualityTier::Q3Ultra);
        assert_eq!(ctrl.record_frame_time_us(12_000), QualityTier::Q3Ultra);
        assert_eq!(ctrl.record_frame_time_us(20_000), QualityTier::Q3Ultra);
        assert_eq!(ctrl.record_frame_time_us(20_000), QualityTier::Q3Ultra);
        assert_eq!(ctrl.record_frame_time_us(20_000), QualityTier::Q2High);

        // Upgrade requires 12 consecutive frames strictly < 8_000; 11 is not enough
        for _ in 0..11 {
            assert_eq!(ctrl.record_frame_time_us(5_000), QualityTier::Q2High);
        }
        // Deadband frame (8_000..=16_000) resets upgrade counter
        assert_eq!(ctrl.record_frame_time_us(8_000), QualityTier::Q2High);
        for _ in 0..11 {
            assert_eq!(ctrl.record_frame_time_us(5_000), QualityTier::Q2High);
        }
        // 12th consecutive under-budget frame upgrades back to Q3Ultra
        assert_eq!(ctrl.record_frame_time_us(5_000), QualityTier::Q3Ultra);
    }

    #[test]
    fn max_tier_caps_upgrades_and_clamps_on_profile_change() {
        let mut ctrl =
            QualityController::with_max_tier(QualityPolicy::default(), QualityTier::Q1Balanced);
        assert_eq!(ctrl.current_tier(), QualityTier::Q1Balanced);
        // Even with 100 fast frames, tier stays capped at Q1Balanced
        for _ in 0..100 {
            assert_eq!(ctrl.record_frame_time_us(500), QualityTier::Q1Balanced);
        }
        // Dropping max_tier to Q2High from Q3Ultra clamps immediately
        ctrl.set_policy_and_max_tier(QualityPolicy::default(), QualityTier::Q3Ultra);
        assert_eq!(ctrl.current_tier(), QualityTier::Q1Balanced);
        for _ in 0..24 {
            ctrl.record_frame_time_us(500);
        }
        assert_eq!(ctrl.current_tier(), QualityTier::Q3Ultra);
        ctrl.set_policy_and_max_tier(QualityPolicy::default(), QualityTier::Q2High);
        assert_eq!(ctrl.current_tier(), QualityTier::Q2High);
    }
}
