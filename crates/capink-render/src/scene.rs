//! Shared rendering surface trait, error type, and pure scene policy helpers.

use capink_core::CapInkEngine;
use capink_core::model::ColorRgba;
use thiserror::Error;

/// Arrowhead leg length multiplier relative to stroke width in DIPs.
pub const ARROW_HEAD_RATIO: f32 = 3.8;

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("PNG encoding error: {0}")]
    Png(String),
    #[error("Renderer backend error: {0}")]
    Backend(String),
}

/// Unified rendering surface abstraction implemented by both the Windows Direct2D
/// compositor surface and the cross-platform 256×256 software tiled renderer.
pub trait SurfaceRenderer {
    fn resize(&mut self, width: u32, height: u32, dpi_scale: f32) -> Result<(), RenderError>;
    fn render_if_dirty(&mut self, engine: &mut CapInkEngine) -> Result<bool, RenderError>;
    fn trim_memory(&mut self) {}
}

#[inline]
fn perceived_luma(c: ColorRgba) -> f32 {
    0.299 * f32::from(c.r) + 0.587 * f32::from(c.g) + 0.114 * f32::from(c.b)
}

/// Chooses `INK_BLACK` on bright backgrounds (`luma > 160`) and `CHALK_WHITE` on dark ones.
#[inline]
pub fn contrast_text_color(bg: ColorRgba) -> ColorRgba {
    if perceived_luma(bg) > 160.0 {
        ColorRgba::INK_BLACK
    } else {
        ColorRgba::CHALK_WHITE
    }
}

/// Returns `(pill_fill, pill_border)` for the active inline text editor pill,
/// switching to a frosted light backdrop when the foreground ink is dark (`luma < 110`).
#[inline]
pub fn active_text_pill_colors(fg: ColorRgba) -> (ColorRgba, ColorRgba) {
    if perceived_luma(fg) < 110.0 {
        (
            ColorRgba::new(248, 250, 252, 232),
            ColorRgba::new(100, 116, 139, 160),
        )
    } else {
        (
            ColorRgba::new(16, 20, 28, 210),
            ColorRgba::new(148, 163, 184, 140),
        )
    }
}

/// Converts normalized spotlight dim opacity (`0.0..=1.0`) to an `0..=255` alpha byte.
#[inline]
pub fn spotlight_alpha(dim_opacity: f32) -> u8 {
    if !dim_opacity.is_finite() {
        return 0;
    }
    (dim_opacity.clamp(0.0, 1.0) * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_text_color_switches_at_luma_threshold() {
        assert_eq!(
            contrast_text_color(ColorRgba::INK_BLACK),
            ColorRgba::CHALK_WHITE
        );
        assert_eq!(
            contrast_text_color(ColorRgba::CHALK_WHITE),
            ColorRgba::INK_BLACK
        );
        assert_eq!(contrast_text_color(ColorRgba::AMBER), ColorRgba::INK_BLACK);
        assert_eq!(
            contrast_text_color(ColorRgba::BLUE_ACCENT),
            ColorRgba::CHALK_WHITE
        );
        // Boundary: luma == 160.0 -> CHALK_WHITE, luma == 161.0 -> INK_BLACK
        assert_eq!(
            contrast_text_color(ColorRgba::new(160, 160, 160, 255)),
            ColorRgba::CHALK_WHITE
        );
        assert_eq!(
            contrast_text_color(ColorRgba::new(161, 161, 161, 255)),
            ColorRgba::INK_BLACK
        );
    }

    #[test]
    fn active_text_pill_colors_adapts_to_dark_and_light_foreground() {
        let (light_fill, light_border) = active_text_pill_colors(ColorRgba::INK_BLACK);
        assert_eq!(light_fill, ColorRgba::new(248, 250, 252, 232));
        assert_eq!(light_border, ColorRgba::new(100, 116, 139, 160));

        let (dark_fill, dark_border) = active_text_pill_colors(ColorRgba::CHALK_WHITE);
        assert_eq!(dark_fill, ColorRgba::new(16, 20, 28, 210));
        assert_eq!(dark_border, ColorRgba::new(148, 163, 184, 140));
    }

    #[test]
    fn spotlight_alpha_clamps_and_handles_non_finite() {
        assert_eq!(spotlight_alpha(0.0), 0);
        assert_eq!(spotlight_alpha(1.0), 255);
        assert_eq!(spotlight_alpha(150.0 / 255.0), 150);
        assert_eq!(spotlight_alpha(-0.5), 0);
        assert_eq!(spotlight_alpha(2.0), 255);
        assert_eq!(spotlight_alpha(f32::NAN), 0);
        assert_eq!(spotlight_alpha(f32::INFINITY), 0);
    }
}
