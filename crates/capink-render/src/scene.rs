//! Shared rendering surface trait, error type, and pure scene policy helpers.

use capink_core::CapInkEngine;
use capink_core::config::KeyCastStyle;
use capink_core::model::ColorRgba;
use capink_core::perceived_luma;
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

/// Chooses `INK_BLACK` on bright backgrounds (`luma > 160`) and `CHALK_WHITE` on dark ones.
/// Delegates to the canonical shared helper in `capink-core` so PDF export and renderers agree.
#[inline]
pub fn contrast_text_color(bg: ColorRgba) -> ColorRgba {
    capink_core::contrast_text_color(bg)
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

/// Clamps a KeyCast HUD pill width while guaranteeing `min_w <= max_w` on narrow surfaces.
#[inline]
pub(crate) fn keycast_pill_width(
    content_w: f32,
    scale: f32,
    accent_extra: f32,
    surface_w: f32,
    margin_x: f32,
) -> f32 {
    let max_w = (surface_w - margin_x * 2.0).max(80.0);
    (content_w + 22.0 * scale + accent_extra).clamp((68.0 * scale).min(max_w), max_w)
}

/// Fallible draw-session end paired with [`DrawGuard`].
#[cfg(any(target_os = "windows", test))]
pub(crate) trait DrawSession {
    type Error;
    fn end_draw(&self) -> Result<(), Self::Error>;
}

/// Ensures an active draw session is ended even on panic unwind; call [`DrawGuard::end`] for its result.
#[cfg(any(target_os = "windows", test))]
pub(crate) struct DrawGuard<'a, S: DrawSession + ?Sized> {
    session: &'a S,
}

#[cfg(any(target_os = "windows", test))]
impl<'a, S: DrawSession + ?Sized> DrawGuard<'a, S> {
    pub(crate) fn new(session: &'a S) -> Self {
        Self { session }
    }

    pub(crate) fn end(self) -> Result<(), S::Error> {
        let result = self.session.end_draw();
        std::mem::forget(self);
        result
    }
}

#[cfg(any(target_os = "windows", test))]
impl<S: DrawSession + ?Sized> Drop for DrawGuard<'_, S> {
    fn drop(&mut self) {
        let _ = self.session.end_draw();
    }
}

/// Computes the two arrowhead leg endpoints from `tip` along `(dx, dy)` with leg length `head`.
/// Returns `None` instead of non-finite coordinates so callers never feed Inf/NaN to a renderer.
#[inline]
pub fn arrowhead_legs(tip: (f32, f32), dx: f32, dy: f32, head: f32) -> Option<[(f32, f32); 2]> {
    if !tip.0.is_finite()
        || !tip.1.is_finite()
        || !dx.is_finite()
        || !dy.is_finite()
        || !head.is_finite()
    {
        return None;
    }
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    if !len.is_finite() {
        return None;
    }
    let (ux, uy) = (dx / len, dy / len);
    let (px, py) = (-uy, ux);
    let offset = head * 0.45;
    let a = (
        tip.0 - ux * head + px * offset,
        tip.1 - uy * head + py * offset,
    );
    let b = (
        tip.0 - ux * head - px * offset,
        tip.1 - uy * head - py * offset,
    );
    (a.0.is_finite() && a.1.is_finite() && b.0.is_finite() && b.1.is_finite()).then_some([a, b])
}

/// Visual tokens for each selectable `KeyCastStyle` format, shared across D2D, software, and GDI preview.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyCastPalette {
    pub outer_bg: ColorRgba,
    pub outer_border: ColorRgba,
    pub outer_border_width: f32,
    pub outer_radius: f32,
    pub accent_bar: Option<ColorRgba>,
    pub chip_bg: ColorRgba,
    pub chip_border: ColorRgba,
    pub chip_lip: Option<ColorRgba>,
    pub chip_top_highlight: Option<ColorRgba>,
    pub chip_text: ColorRgba,
    pub chip_radius: f32,
    pub label_text: ColorRgba,
    pub repeat_bg: ColorRgba,
    pub repeat_text: ColorRgba,
    pub row_height_base: f32,
    pub inline_plus_sep: bool,
    pub bubble_tail: bool,
}

pub const fn keycast_palette(style: KeyCastStyle) -> KeyCastPalette {
    match style {
        KeyCastStyle::Keycap3D => KeyCastPalette {
            outer_bg: ColorRgba::new(0x0B, 0x11, 0x20, 232),
            outer_border: ColorRgba::new(0x33, 0x41, 0x55, 215),
            outer_border_width: 1.1,
            outer_radius: 10.0,
            accent_bar: None,
            chip_bg: ColorRgba::new(0x1E, 0x29, 0x3B, 252),
            chip_border: ColorRgba::new(0x64, 0x74, 0x8B, 235),
            chip_lip: Some(ColorRgba::new(0x07, 0x0B, 0x14, 255)),
            chip_top_highlight: Some(ColorRgba::new(0x94, 0xA3, 0xB8, 110)),
            chip_text: ColorRgba::new(0xF8, 0xFA, 0xFC, 255),
            chip_radius: 6.0,
            label_text: ColorRgba::new(0xCB, 0xD5, 0xE1, 245),
            repeat_bg: ColorRgba::new(0x4F, 0x7C, 0xFF, 240),
            repeat_text: ColorRgba::new(0xFF, 0xFF, 0xFF, 255),
            row_height_base: 38.0,
            inline_plus_sep: false,
            bubble_tail: false,
        },
        KeyCastStyle::GlassPill => KeyCastPalette {
            outer_bg: ColorRgba::new(0x0A, 0x10, 0x22, 210),
            outer_border: ColorRgba::new(0x60, 0xA5, 0xFA, 140),
            outer_border_width: 1.1,
            outer_radius: 18.0,
            accent_bar: Some(ColorRgba::new(0x4F, 0x7C, 0xFF, 245)),
            chip_bg: ColorRgba::new(0x17, 0x25, 0x54, 235),
            chip_border: ColorRgba::new(0x3B, 0x82, 0xF6, 185),
            chip_lip: None,
            chip_top_highlight: None,
            chip_text: ColorRgba::new(0xDB, 0xEA, 0xFE, 255),
            chip_radius: 11.0,
            label_text: ColorRgba::new(0xE2, 0xE8, 0xF0, 245),
            repeat_bg: ColorRgba::new(0x38, 0xBD, 0xF8, 245),
            repeat_text: ColorRgba::new(0x0B, 0x11, 0x20, 255),
            row_height_base: 36.0,
            inline_plus_sep: false,
            bubble_tail: false,
        },
        KeyCastStyle::LightCard => KeyCastPalette {
            outer_bg: ColorRgba::new(0xFF, 0xFF, 0xFF, 244),
            outer_border: ColorRgba::new(0xCB, 0xD5, 0xE1, 240),
            outer_border_width: 1.2,
            outer_radius: 10.0,
            accent_bar: None,
            chip_bg: ColorRgba::new(0xF8, 0xFA, 0xFC, 255),
            chip_border: ColorRgba::new(0x94, 0xA3, 0xB8, 220),
            chip_lip: Some(ColorRgba::new(0xCB, 0xD5, 0xE1, 255)),
            chip_top_highlight: Some(ColorRgba::new(0xFF, 0xFF, 0xFF, 255)),
            chip_text: ColorRgba::new(0x0F, 0x17, 0x2A, 255),
            chip_radius: 6.0,
            label_text: ColorRgba::new(0x33, 0x41, 0x55, 245),
            repeat_bg: ColorRgba::new(0x25, 0x63, 0xEB, 245),
            repeat_text: ColorRgba::new(0xFF, 0xFF, 0xFF, 255),
            row_height_base: 38.0,
            inline_plus_sep: false,
            bubble_tail: false,
        },
        KeyCastStyle::ChatBubble => KeyCastPalette {
            outer_bg: ColorRgba::new(0x11, 0x18, 0x27, 238),
            outer_border: ColorRgba::new(0x4F, 0x7C, 0xFF, 175),
            outer_border_width: 1.2,
            outer_radius: 16.0,
            accent_bar: Some(ColorRgba::new(0x22, 0xC5, 0x5E, 235)),
            chip_bg: ColorRgba::new(0x1F, 0x29, 0x37, 252),
            chip_border: ColorRgba::new(0x47, 0x55, 0x69, 220),
            chip_lip: Some(ColorRgba::new(0x09, 0x0D, 0x16, 240)),
            chip_top_highlight: None,
            chip_text: ColorRgba::new(0xF9, 0xFA, 0xFB, 255),
            chip_radius: 8.0,
            label_text: ColorRgba::new(0xE5, 0xE7, 0xEB, 245),
            repeat_bg: ColorRgba::new(0x22, 0xC5, 0x5E, 245),
            repeat_text: ColorRgba::new(0x05, 0x2E, 0x16, 255),
            row_height_base: 38.0,
            inline_plus_sep: false,
            bubble_tail: true,
        },
        KeyCastStyle::MinimalTape => KeyCastPalette {
            outer_bg: ColorRgba::new(0x0F, 0x17, 0x2A, 196),
            outer_border: ColorRgba::new(0x47, 0x55, 0x69, 150),
            outer_border_width: 1.0,
            outer_radius: 6.0,
            accent_bar: None,
            chip_bg: ColorRgba::new(0x1E, 0x29, 0x3B, 220),
            chip_border: ColorRgba::new(0x33, 0x41, 0x55, 190),
            chip_lip: None,
            chip_top_highlight: None,
            chip_text: ColorRgba::new(0xF8, 0xFA, 0xFC, 255),
            chip_radius: 4.0,
            label_text: ColorRgba::new(0x94, 0xA3, 0xB8, 240),
            repeat_bg: ColorRgba::new(0x63, 0x66, 0xF1, 240),
            repeat_text: ColorRgba::new(0xFF, 0xFF, 0xFF, 255),
            row_height_base: 28.0,
            inline_plus_sep: true,
            bubble_tail: false,
        },
        KeyCastStyle::HighContrast => KeyCastPalette {
            outer_bg: ColorRgba::new(0x00, 0x00, 0x00, 252),
            outer_border: ColorRgba::new(0xFA, 0xCC, 0x15, 255),
            outer_border_width: 2.0,
            outer_radius: 8.0,
            accent_bar: None,
            chip_bg: ColorRgba::new(0xFA, 0xCC, 0x15, 255),
            chip_border: ColorRgba::new(0xFF, 0xFF, 0xFF, 255),
            chip_lip: Some(ColorRgba::new(0xA1, 0x62, 0x07, 255)),
            chip_top_highlight: None,
            chip_text: ColorRgba::new(0x00, 0x00, 0x00, 255),
            chip_radius: 5.0,
            label_text: ColorRgba::new(0xFF, 0xFF, 0xFF, 255),
            repeat_bg: ColorRgba::new(0xFF, 0xFF, 0xFF, 255),
            repeat_text: ColorRgba::new(0x00, 0x00, 0x00, 255),
            row_height_base: 40.0,
            inline_plus_sep: false,
            bubble_tail: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keycast_pill_width_keeps_min_below_max_on_narrow_and_high_dpi_surfaces() {
        // Windows D2D: mon_w=120, scale_pct=160 -> 68*1.6=108.8 would invert clamp(max=80).
        let w = keycast_pill_width(40.0, 1.6, 0.0, 120.0, 24.0);
        assert!(w.is_finite());
        assert_eq!(w, 80.0);
        // Software: 128x128 @dpi1.0 scale 1.2; 128x128 @dpi1.25 scale 1.0; 1200x800 @dpi8.0 scale 1.6.
        for (content, sc, extra, sw, margin, expected) in [
            (40.0, 1.2, 0.0, 128.0, 24.0, 80.0),
            (40.0, 1.25, 0.0, 128.0, 30.0, 80.0),
            (40.0, 8.0 * 1.6, 0.0, 1200.0, 192.0, 816.0),
            // Wide surface behavior unchanged: content-driven, floored at 68*d, capped at max_w.
            (100.0, 1.0, 0.0, 1920.0, 24.0, 122.0),
            (0.0, 1.0, 0.0, 1920.0, 24.0, 68.0),
            (4000.0, 1.0, 0.0, 1920.0, 24.0, 1872.0),
        ] {
            let got = keycast_pill_width(content, sc, extra, sw, margin);
            assert_eq!(got, expected, "content={content} sc={sc} sw={sw}");
        }
        for &(d, sw, margin) in &[
            (1.2f32, 128.0f32, 24.0f32),
            (1.25, 128.0, 30.0),
            (12.8, 1200.0, 192.0),
            (1.6, 120.0, 24.0),
            (0.75, 1.0, 24.0),
        ] {
            let max_w = (sw - margin * 2.0).max(80.0);
            let min_w = (68.0 * d).min(max_w);
            assert!(min_w <= max_w, "d={d} sw={sw} margin={margin}");
            let w = keycast_pill_width(0.0, d, 0.0, sw, margin);
            assert!(w.is_finite() && w >= min_w && w <= max_w);
        }
    }

    struct FakeSession {
        ends: std::cell::Cell<u32>,
        fail: bool,
    }

    impl DrawSession for FakeSession {
        type Error = &'static str;
        fn end_draw(&self) -> Result<(), &'static str> {
            self.ends.set(self.ends.get() + 1);
            if self.fail { Err("end failed") } else { Ok(()) }
        }
    }

    #[test]
    fn draw_guard_ends_once_on_normal_return_error_and_panic_unwind() {
        let ok = FakeSession {
            ends: std::cell::Cell::new(0),
            fail: false,
        };
        {
            let guard = DrawGuard::new(&ok);
            assert_eq!(guard.end(), Ok(()));
        }
        assert_eq!(ok.ends.get(), 1);

        let fail = FakeSession {
            ends: std::cell::Cell::new(0),
            fail: true,
        };
        assert_eq!(DrawGuard::new(&fail).end(), Err("end failed"));
        assert_eq!(fail.ends.get(), 1);

        let panicked = FakeSession {
            ends: std::cell::Cell::new(0),
            fail: false,
        };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = DrawGuard::new(&panicked);
            panic!("draw panic");
        }));
        assert!(result.is_err());
        assert_eq!(panicked.ends.get(), 1);
    }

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

    #[test]
    fn arrowhead_legs_stay_finite_for_clamped_width_and_reject_overflow() {
        let width = capink_core::model::clamp_width_dip(2e38);
        assert_eq!(width, capink_core::model::MAX_STROKE_WIDTH_DIP);
        let head = (width * ARROW_HEAD_RATIO).max(12.0);
        assert!(head.is_finite() && head <= 500.0);
        let legs = arrowhead_legs((256.0, 128.0), -100.0, 50.0, head).unwrap();
        assert!(legs.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
        assert!(
            legs.iter()
                .all(|p| p.0 > 0.0 && p.0 < 1024.0 && p.1 > -512.0 && p.1 < 1024.0)
        );
        // An unclamped huge head or non-finite input never reaches a renderer draw call.
        assert!(arrowhead_legs((256.0, 128.0), -100.0, 50.0, 2e38 * ARROW_HEAD_RATIO).is_none());
        assert!(arrowhead_legs((f32::NAN, 128.0), -100.0, 50.0, 12.0).is_none());
        assert!(arrowhead_legs((256.0, 128.0), f32::INFINITY, 50.0, 12.0).is_none());
        assert!(arrowhead_legs((256.0, 128.0), -100.0, 50.0, f32::INFINITY).is_none());
        assert!(arrowhead_legs((f32::MAX, f32::MAX), -f32::MAX, -f32::MAX, f32::MAX).is_none());
    }

    #[test]
    fn keycast_palettes_cover_all_styles_with_distinct_signatures() {
        let mut sigs = Vec::new();
        for style in KeyCastStyle::ALL {
            let pal = keycast_palette(style);
            assert!(pal.row_height_base >= 24.0);
            assert!(pal.outer_radius >= 4.0);
            assert!(pal.chip_radius >= 3.0);
            sigs.push((pal.outer_bg, pal.chip_bg, pal.outer_radius));
        }
        for i in 0..sigs.len() {
            for j in (i + 1)..sigs.len() {
                assert_ne!(
                    sigs[i], sigs[j],
                    "style palettes {i} and {j} must be visually distinct"
                );
            }
        }
    }
}
