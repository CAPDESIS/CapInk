use crate::model::PointSample;
use serde::{Deserialize, Serialize};
use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq)]
struct LowPassFilter {
    initialized: bool,
    y_prev: f32,
}

impl LowPassFilter {
    const fn new() -> Self {
        Self {
            initialized: false,
            y_prev: 0.0,
        }
    }

    fn reset(&mut self) {
        self.initialized = false;
        self.y_prev = 0.0;
    }

    fn filter(&mut self, value: f32, alpha: f32) -> f32 {
        if !self.initialized {
            self.initialized = true;
            self.y_prev = value;
            return value;
        }
        let next = alpha * value + (1.0 - alpha) * self.y_prev;
        self.y_prev = next;
        next
    }
}

fn smoothing_factor(dt_sec: f32, cutoff_hz: f32) -> f32 {
    if !dt_sec.is_finite() || dt_sec <= 0.0 || !cutoff_hz.is_finite() || cutoff_hz <= 0.0 {
        return 0.0;
    }
    let r = 2.0 * PI * cutoff_hz * dt_sec;
    if !r.is_finite() {
        return 1.0;
    }
    r / (r + 1.0)
}

/// Adaptive 2D One-Euro Filter for low-jitter, low-lag stylus smoothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OneEuroFilter2D {
    min_cutoff: f32,
    beta: f32,
    d_cutoff: f32,
    last_ts_us: Option<u64>,
    x_filter: LowPassFilter,
    y_filter: LowPassFilter,
    dx_filter: LowPassFilter,
    dy_filter: LowPassFilter,
}

impl Default for OneEuroFilter2D {
    fn default() -> Self {
        Self::new(3.0, 0.08, 1.0)
    }
}

impl OneEuroFilter2D {
    /// Builds a filter, replacing NaN, infinite, zero or negative parameters with the defaults
    /// (a non-positive cutoff would freeze the output at the first sample).
    pub const fn new(min_cutoff: f32, beta: f32, d_cutoff: f32) -> Self {
        Self {
            min_cutoff: if min_cutoff.is_finite() && min_cutoff > 0.0 {
                min_cutoff
            } else {
                3.0
            },
            beta: if beta.is_finite() && beta >= 0.0 {
                beta
            } else {
                0.08
            },
            d_cutoff: if d_cutoff.is_finite() && d_cutoff > 0.0 {
                d_cutoff
            } else {
                1.0
            },
            last_ts_us: None,
            x_filter: LowPassFilter::new(),
            y_filter: LowPassFilter::new(),
            dx_filter: LowPassFilter::new(),
            dy_filter: LowPassFilter::new(),
        }
    }

    /// Clears internal filter state so the next point starts a fresh stroke.
    pub fn reset(&mut self) {
        self.last_ts_us = None;
        self.x_filter.reset();
        self.y_filter.reset();
        self.dx_filter.reset();
        self.dy_filter.reset();
    }

    /// Filters a raw pointer coordinate sampled at `timestamp_us` (microseconds).
    pub fn filter_point(&mut self, x: f32, y: f32, timestamp_us: u64) -> (f32, f32) {
        if !x.is_finite() || !y.is_finite() {
            return if self.x_filter.initialized && self.y_filter.initialized {
                (self.x_filter.y_prev, self.y_filter.y_prev)
            } else {
                (0.0, 0.0)
            };
        }
        let Some(prev_ts) = self.last_ts_us else {
            self.last_ts_us = Some(timestamp_us);
            let fx = self.x_filter.filter(x, 1.0);
            let fy = self.y_filter.filter(y, 1.0);
            self.dx_filter.filter(0.0, 1.0);
            self.dy_filter.filter(0.0, 1.0);
            return (fx, fy);
        };

        let dt_us = timestamp_us.saturating_sub(prev_ts).max(100);
        let dt_sec = (dt_us as f32) / 1_000_000.0;
        self.last_ts_us = Some(timestamp_us);

        let a_d = smoothing_factor(dt_sec, self.d_cutoff);
        let raw_dx = (x - self.x_filter.y_prev) / dt_sec;
        let raw_dy = (y - self.y_filter.y_prev) / dt_sec;
        let edx = if raw_dx.is_finite() {
            self.dx_filter.filter(raw_dx, a_d)
        } else {
            self.dx_filter.y_prev
        };
        let edy = if raw_dy.is_finite() {
            self.dy_filter.filter(raw_dy, a_d)
        } else {
            self.dy_filter.y_prev
        };

        let speed = edx.hypot(edy);
        let cutoff = if speed.is_finite() {
            (self.min_cutoff + self.beta * speed).max(0.0)
        } else {
            f32::MAX
        };
        let alpha = if cutoff.is_finite() {
            smoothing_factor(dt_sec, cutoff)
        } else {
            1.0
        };

        (
            self.x_filter.filter(x, alpha),
            self.y_filter.filter(y, alpha),
        )
    }
}

/// GPU-ready vertex for variable-width pressure stroke ribbon rendering.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RibbonVertex {
    /// X coordinate in DIPs.
    pub x: f32,
    /// Y coordinate in DIPs.
    pub y: f32,
    /// Signed distance from the stroke centerline normalized for anti-aliasing.
    pub edge_distance: f32,
}

/// A tessellated triangle-strip ribbon representing a variable-width stroke in DIP coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrokeRibbon {
    /// Tessellated ribbon vertices.
    pub vertices: Vec<RibbonVertex>,
    /// Triangle indices referencing [`Self::vertices`].
    pub indices: Vec<u32>,
}

/// Computes effective stroke radius in DIPs factoring in customizable pressure curve and tilt shading.
pub fn pressure_radius_dip_with(
    base_width_dip: f32,
    sample: &PointSample,
    pressure_gamma: f32,
    min_width_ratio: f32,
    tilt_strength: f32,
) -> f32 {
    let base = if base_width_dip.is_finite() {
        base_width_dip.clamp(0.0, 4096.0)
    } else {
        4.0
    };
    let gamma = if pressure_gamma.is_finite() {
        pressure_gamma.clamp(0.2, 4.0)
    } else {
        1.0
    };
    let min_ratio = if min_width_ratio.is_finite() {
        min_width_ratio.clamp(0.05, 1.0)
    } else {
        0.25
    };
    let tilt_k = if tilt_strength.is_finite() {
        tilt_strength.clamp(0.0, 2.0)
    } else {
        0.25
    };

    let pressure = if sample.pressure.is_finite() {
        sample.pressure.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let p = if (gamma - 1.0).abs() < 1e-4 {
        pressure
    } else {
        pressure.powf(gamma)
    };
    let tilt_boost = if tilt_k == 0.0 || (sample.tilt_x == 0.0 && sample.tilt_y == 0.0) {
        1.0
    } else {
        let tx = if sample.tilt_x.is_finite() {
            sample.tilt_x.clamp(-90.0, 90.0)
        } else {
            0.0
        };
        let ty = if sample.tilt_y.is_finite() {
            sample.tilt_y.clamp(-90.0, 90.0)
        } else {
            0.0
        };
        let tilt_mag = (tx * tx + ty * ty).sqrt().min(60.0);
        1.0 + (tilt_mag / 60.0) * tilt_k
    };
    (base * 0.5) * (min_ratio + (1.0 - min_ratio) * p) * tilt_boost
}

/// Computes effective stroke radius in DIPs factoring in pressure and optional tilt shading.
pub fn pressure_radius_dip(base_width_dip: f32, sample: &PointSample) -> f32 {
    pressure_radius_dip_with(base_width_dip, sample, 1.0, 0.25, 0.25)
}

/// Tessellates normalized stroke points into a variable-width triangle-mesh ribbon in DIP space.
pub fn tessellate_stroke(
    points: &[PointSample],
    base_width_dip: f32,
    viewport_width_dip: f32,
    viewport_height_dip: f32,
) -> StrokeRibbon {
    if points.is_empty() {
        return StrokeRibbon {
            vertices: Vec::new(),
            indices: Vec::new(),
        };
    }

    let mut vertices = Vec::with_capacity(points.len() * 2 + 4);
    let mut indices = Vec::with_capacity(points.len() * 6);

    if points.len() == 1 {
        let p = &points[0];
        let cx = p.x * viewport_width_dip;
        let cy = p.y * viewport_height_dip;
        let r = pressure_radius_dip(base_width_dip, p);
        vertices.extend_from_slice(&[
            RibbonVertex {
                x: cx - r,
                y: cy - r,
                edge_distance: 1.0,
            },
            RibbonVertex {
                x: cx + r,
                y: cy - r,
                edge_distance: 1.0,
            },
            RibbonVertex {
                x: cx + r,
                y: cy + r,
                edge_distance: 1.0,
            },
            RibbonVertex {
                x: cx - r,
                y: cy + r,
                edge_distance: 1.0,
            },
        ]);
        indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        return StrokeRibbon { vertices, indices };
    }

    for (i, p) in points.iter().enumerate() {
        let cx = p.x * viewport_width_dip;
        let cy = p.y * viewport_height_dip;
        let (dx, dy) = if i == 0 {
            let n = &points[1];
            (
                (n.x - p.x) * viewport_width_dip,
                (n.y - p.y) * viewport_height_dip,
            )
        } else if i + 1 == points.len() {
            let prev = &points[i - 1];
            (
                (p.x - prev.x) * viewport_width_dip,
                (p.y - prev.y) * viewport_height_dip,
            )
        } else {
            let prev = &points[i - 1];
            let next = &points[i + 1];
            (
                (next.x - prev.x) * viewport_width_dip,
                (next.y - prev.y) * viewport_height_dip,
            )
        };

        let len = (dx * dx + dy * dy).sqrt();
        let (nx, ny) = if len > 1e-4 {
            (-dy / len, dx / len)
        } else {
            (0.0, 1.0)
        };
        let r = pressure_radius_dip(base_width_dip, p);

        vertices.push(RibbonVertex {
            x: cx + nx * r,
            y: cy + ny * r,
            edge_distance: 1.0,
        });
        vertices.push(RibbonVertex {
            x: cx - nx * r,
            y: cy - ny * r,
            edge_distance: -1.0,
        });

        if i > 0 {
            let base = ((i - 1) * 2) as u32;
            indices.extend_from_slice(&[base, base + 1, base + 2, base + 1, base + 3, base + 2]);
        }
    }

    StrokeRibbon { vertices, indices }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_parameters_fall_back_to_defaults_and_output_keeps_tracking() {
        let mut f = OneEuroFilter2D::new(f32::NAN, -1.0, 0.0);
        let mut last = (0.0, 0.0);
        for i in 0..30u64 {
            last = f.filter_point(i as f32, 0.0, i * 8_333);
        }
        assert!(last.0.is_finite());
        assert!(
            last.0 > 10.0,
            "output froze near the first sample: {last:?}"
        );
        let g = OneEuroFilter2D::new(f32::INFINITY, f32::NAN, -5.0);
        let d = OneEuroFilter2D::default();
        assert_eq!(g.min_cutoff, d.min_cutoff);
        assert_eq!(g.beta, d.beta);
        assert_eq!(g.d_cutoff, d.d_cutoff);
    }

    #[test]
    fn one_euro_filter_suppresses_jitter_while_tracking_step() {
        let mut filter = OneEuroFilter2D::default();
        let mut jitter_outputs = Vec::new();
        for i in 0..20 {
            let jitter = if i % 2 == 0 { 0.004 } else { -0.004 };
            let (fx, fy) = filter.filter_point(0.1 + jitter, 0.1 - jitter, (i as u64) * 8_333);
            jitter_outputs.push((fx, fy));
        }
        let max_dev = jitter_outputs
            .iter()
            .skip(4)
            .map(|(x, _)| (x - 0.1).abs())
            .fold(0.0_f32, f32::max);
        assert!(max_dev < 0.004, "expected jitter damping, got {max_dev}");

        // Step from 0.1 to 0.9 and verify fast convergence
        let mut last = (0.0_f32, 0.0_f32);
        for i in 20..50 {
            last = filter.filter_point(0.9, 0.9, (i as u64) * 8_333);
        }
        assert!(
            (last.0 - 0.9).abs() < 0.02 && (last.1 - 0.9).abs() < 0.02,
            "expected step convergence near (0.9, 0.9), got {last:?}"
        );
    }

    #[test]
    fn pressure_radius_dip_with_custom_gamma_and_tilt() {
        let s = PointSample::new(0.5, 0.5, 0.5, 0).with_tilt(60.0, 0.0);
        let default_r = pressure_radius_dip(10.0, &s);
        let custom_r = pressure_radius_dip_with(10.0, &s, 1.0, 0.25, 0.25);
        assert!((default_r - custom_r).abs() < 1e-5);

        let stiff = pressure_radius_dip_with(10.0, &s, 2.0, 0.1, 0.0);
        assert!(stiff < default_r);
    }

    #[test]
    fn ribbon_tessellates_variable_pressure_and_tilt() {
        let pts = vec![
            PointSample::new(0.1, 0.2, 0.1, 0),
            PointSample::new(0.5, 0.5, 0.9, 8_000).with_tilt(45.0, 0.0),
            PointSample::new(0.9, 0.3, 0.4, 16_000),
        ];
        let ribbon = tessellate_stroke(&pts, 8.0, 1920.0, 1080.0);
        assert_eq!(ribbon.vertices.len(), 6);
        assert_eq!(ribbon.indices.len(), 12);
        let r_low = pressure_radius_dip(8.0, &pts[0]);
        let r_high = pressure_radius_dip(8.0, &pts[1]);
        assert!(r_high > r_low * 2.0);
    }

    #[test]
    fn one_euro_reset_and_non_monotonic_timestamps() {
        let mut filter = OneEuroFilter2D::default();
        assert_eq!(filter.filter_point(0.1, 0.2, 10_000), (0.1, 0.2));
        let moved = filter.filter_point(0.8, 0.7, 20_000);
        assert!(moved.0 > 0.1 && moved.0 < 0.8);

        // Non-monotonic timestamp (< prev_ts) safely clamps dt_us and stays finite
        let non_mono = filter.filter_point(0.9, 0.9, 5_000);
        assert!(non_mono.0.is_finite() && non_mono.1.is_finite());

        // Reset restores uninitialized behavior so next sample returns exact coords
        filter.reset();
        assert_eq!(filter.filter_point(0.42, 0.73, 1_000), (0.42, 0.73));
    }

    #[test]
    fn pressure_radius_non_finite_and_independent_params() {
        let s_half = PointSample::new(0.5, 0.5, 0.5, 0);
        let s_low = PointSample::new(0.5, 0.5, 0.05, 0);
        let s_tilt = PointSample::new(0.5, 0.5, 0.5, 0).with_tilt(60.0, 0.0);

        // Independent gamma: higher gamma reduces radius for pressure=0.5
        let r_g1 = pressure_radius_dip_with(10.0, &s_half, 1.0, 0.25, 0.0);
        let r_g3 = pressure_radius_dip_with(10.0, &s_half, 3.0, 0.25, 0.0);
        assert!(r_g3 < r_g1);

        // Independent min_width_ratio: higher floor increases radius at low pressure
        let r_min_low = pressure_radius_dip_with(10.0, &s_low, 1.0, 0.1, 0.0);
        let r_min_high = pressure_radius_dip_with(10.0, &s_low, 1.0, 0.8, 0.0);
        assert!(r_min_high > r_min_low);

        // Independent tilt_strength: higher tilt_strength boosts radius when tilted
        let r_tilt0 = pressure_radius_dip_with(10.0, &s_tilt, 1.0, 0.25, 0.0);
        let r_tilt2 = pressure_radius_dip_with(10.0, &s_tilt, 1.0, 0.25, 2.0);
        assert!((r_tilt2 - r_tilt0 * 3.0).abs() < 1e-4);

        // Non-finite and negative inputs fallback/clamp cleanly
        let r_nan_base = pressure_radius_dip_with(f32::NAN, &s_half, 1.0, 0.25, 0.25);
        assert_eq!(
            r_nan_base,
            pressure_radius_dip_with(4.0, &s_half, 1.0, 0.25, 0.25)
        );
        assert_eq!(
            pressure_radius_dip_with(-5.0, &s_half, 1.0, 0.25, 0.25),
            0.0
        );
        assert_eq!(
            pressure_radius_dip_with(10.0, &s_half, f32::INFINITY, f32::NAN, f32::NEG_INFINITY),
            pressure_radius_dip_with(10.0, &s_half, 1.0, 0.25, 0.25)
        );
        assert_eq!(
            pressure_radius_dip_with(10.0, &s_half, -2.0, 0.0, -1.0),
            pressure_radius_dip_with(10.0, &s_half, 0.2, 0.05, 0.0)
        );

        // Non-finite PointSample fields (pressure/tilt_x/tilt_y) never produce NaN/Inf
        let bad_sample = PointSample {
            x: 0.5,
            y: 0.5,
            pressure: f32::NAN,
            tilt_x: f32::INFINITY,
            tilt_y: f32::NEG_INFINITY,
            timestamp_us: 0,
        };
        let r_bad = pressure_radius_dip_with(10.0, &bad_sample, 1.5, 0.25, 0.5);
        let expected_fallback = pressure_radius_dip_with(10.0, &s_half, 1.5, 0.25, 0.5);
        assert!(r_bad.is_finite());
        assert_eq!(r_bad, expected_fallback);

        let inf_pressure = PointSample {
            pressure: f32::INFINITY,
            tilt_x: f32::NAN,
            tilt_y: f32::NAN,
            ..s_half
        };
        let r_inf_p = pressure_radius_dip_with(10.0, &inf_pressure, 1.0, 0.25, 1.0);
        assert!(r_inf_p.is_finite());
        assert_eq!(
            r_inf_p,
            pressure_radius_dip_with(10.0, &s_half, 1.0, 0.25, 1.0)
        );

        // Huge finite base_width_dip stays finite even with max tilt boost
        let r_huge_base = pressure_radius_dip_with(f32::MAX, &s_tilt, 1.0, 0.25, 2.0);
        assert!(r_huge_base.is_finite());
    }

    #[test]
    fn tessellate_empty_single_point_coincident_and_vertex_width() {
        let empty = tessellate_stroke(&[], 8.0, 1920.0, 1080.0);
        assert!(empty.vertices.is_empty());
        assert!(empty.indices.is_empty());

        let single_pt = PointSample::new(0.5, 0.5, 0.8, 0);
        let single = tessellate_stroke(&[single_pt], 10.0, 1000.0, 1000.0);
        assert_eq!(single.vertices.len(), 4);
        assert_eq!(single.indices.len(), 6);
        let r_single = pressure_radius_dip(10.0, &single_pt);
        assert!(((single.vertices[1].x - single.vertices[0].x) - 2.0 * r_single).abs() < 1e-4);

        // Coincident points use fallback normal without NaN
        let coin = vec![
            PointSample::new(0.4, 0.4, 0.5, 0),
            PointSample::new(0.4, 0.4, 0.5, 1_000),
        ];
        let coin_ribbon = tessellate_stroke(&coin, 8.0, 1920.0, 1080.0);
        assert_eq!(coin_ribbon.vertices.len(), 4);
        for v in &coin_ribbon.vertices {
            assert!(v.x.is_finite() && v.y.is_finite());
        }
        let r_coin = pressure_radius_dip(8.0, &coin[0]);
        let dx_c = coin_ribbon.vertices[0].x - coin_ribbon.vertices[1].x;
        let dy_c = coin_ribbon.vertices[0].y - coin_ribbon.vertices[1].y;
        assert!(((dx_c * dx_c + dy_c * dy_c).sqrt() - 2.0 * r_coin).abs() < 1e-3);

        // Multi-point ribbon pair width matches 2 * pressure_radius_dip at each vertex
        let pts = vec![
            PointSample::new(0.1, 0.2, 0.2, 0),
            PointSample::new(0.4, 0.6, 0.8, 1_000).with_tilt(30.0, 0.0),
            PointSample::new(0.8, 0.3, 1.0, 2_000),
        ];
        let ribbon = tessellate_stroke(&pts, 12.0, 1920.0, 1080.0);
        assert_eq!(ribbon.vertices.len(), 6);
        for (i, pt) in pts.iter().enumerate() {
            let v0 = ribbon.vertices[i * 2];
            let v1 = ribbon.vertices[i * 2 + 1];
            assert!(v0.x.is_finite() && v0.y.is_finite() && v1.x.is_finite() && v1.y.is_finite());
            let width = ((v0.x - v1.x).powi(2) + (v0.y - v1.y).powi(2)).sqrt();
            let expected = 2.0 * pressure_radius_dip(12.0, pt);
            assert!(
                (width - expected).abs() < 1e-3,
                "vertex {i} width mismatch: {width} vs {expected}"
            );
        }
    }

    #[test]
    fn pressure_radius_fast_paths_match_general_curve() {
        let sample = PointSample::new(0.25, 0.75, 0.65, 1_000);
        let fast = pressure_radius_dip_with(6.0, &sample, 1.0, 0.25, 0.25);
        let near = pressure_radius_dip_with(6.0, &sample, 1.0005, 0.25, 0.25);
        assert!((fast - near).abs() < 2e-3, "fast={fast} vs near={near}");

        let tilted = PointSample::new(0.25, 0.75, 0.65, 1_000).with_tilt(30.0, 40.0);
        let zero_k = pressure_radius_dip_with(6.0, &tilted, 1.0, 0.25, 0.0);
        assert_eq!(zero_k, fast);
    }

    #[test]
    fn one_euro_extreme_and_non_finite_coords_never_produce_nan() {
        let mut f = OneEuroFilter2D::new(3.0, 0.08, 1.0);
        let (x0, y0) = f.filter_point(100.0, 200.0, 1_000);
        assert!(x0.is_finite() && y0.is_finite());

        // Huge coordinate jump that previously overflowed edx*edx + edy*edy -> inf -> alpha=NaN
        let (x1, y1) = f.filter_point(1e36, -1e36, 1_100);
        assert!(x1.is_finite() && y1.is_finite());

        // Subsequent normal point must remain finite and not poisoned
        let (x2, y2) = f.filter_point(120.0, 220.0, 2_000);
        assert!(x2.is_finite() && y2.is_finite());

        // NaN/Inf inputs return last valid point cleanly
        let (xn, yn) = f.filter_point(f32::NAN, f32::INFINITY, 3_000);
        assert_eq!((xn, yn), (x2, y2));
    }
}
