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
    let r = 2.0 * PI * cutoff_hz * dt_sec;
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
        Self::new(1.5, 0.05, 1.0)
    }
}

impl OneEuroFilter2D {
    pub const fn new(min_cutoff: f32, beta: f32, d_cutoff: f32) -> Self {
        Self {
            min_cutoff,
            beta,
            d_cutoff,
            last_ts_us: None,
            x_filter: LowPassFilter::new(),
            y_filter: LowPassFilter::new(),
            dx_filter: LowPassFilter::new(),
            dy_filter: LowPassFilter::new(),
        }
    }

    pub fn reset(&mut self) {
        self.last_ts_us = None;
        self.x_filter.reset();
        self.y_filter.reset();
        self.dx_filter.reset();
        self.dy_filter.reset();
    }

    pub fn filter_point(&mut self, x: f32, y: f32, timestamp_us: u64) -> (f32, f32) {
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
        let edx = self.dx_filter.filter(raw_dx, a_d);
        let edy = self.dy_filter.filter(raw_dy, a_d);

        let speed = (edx * edx + edy * edy).sqrt();
        let cutoff = self.min_cutoff + self.beta * speed;
        let alpha = smoothing_factor(dt_sec, cutoff);

        (
            self.x_filter.filter(x, alpha),
            self.y_filter.filter(y, alpha),
        )
    }
}

/// GPU-ready vertex for variable-width pressure stroke ribbon rendering.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RibbonVertex {
    pub x: f32,
    pub y: f32,
    pub edge_distance: f32,
}

/// A tessellated triangle-strip ribbon representing a variable-width stroke in DIP coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrokeRibbon {
    pub vertices: Vec<RibbonVertex>,
    pub indices: Vec<u32>,
}

/// Computes effective stroke radius in DIPs factoring in pressure and optional tilt shading.
pub fn pressure_radius_dip(base_width_dip: f32, sample: &PointSample) -> f32 {
    let p = sample.pressure.clamp(0.05, 1.0);
    let tilt_mag = (sample.tilt_x * sample.tilt_x + sample.tilt_y * sample.tilt_y)
        .sqrt()
        .min(60.0);
    let tilt_boost = 1.0 + (tilt_mag / 60.0) * 0.25;
    (base_width_dip * 0.5) * (0.25 + 0.75 * p) * tilt_boost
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
    fn one_euro_filter_suppresses_jitter_while_tracking_step() {
        let mut filter = OneEuroFilter2D::default();
        let mut outputs = Vec::new();
        for i in 0..20 {
            let jitter = if i % 2 == 0 { 0.004 } else { -0.004 };
            let (fx, fy) = filter.filter_point(0.5 + jitter, 0.5 - jitter, (i as u64) * 8_333);
            outputs.push((fx, fy));
        }
        let max_dev = outputs
            .iter()
            .skip(4)
            .map(|(x, _)| (x - 0.5).abs())
            .fold(0.0_f32, f32::max);
        assert!(max_dev < 0.004, "expected jitter damping, got {max_dev}");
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
}
