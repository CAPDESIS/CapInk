//! Cross-crate regression tests for canonical perceived luma (#162): PDF export, software
//! renderer scene policy, and toolbar highlighter swatch chrome must agree on the 160 threshold.

use capink_core::{
    BRIGHT_LUMA_THRESHOLD, BoardDocument, CapInkEngine, ColorRgba, EngineConfig, MonitorId,
    MonitorRect, ResolvedTheme, StepBadgeItem, TextItem, ToolbarPalette, contrast_text_color,
    export_board_to_pdf, highlighter_swatch_color, is_bright_color, lerp_color, perceived_luma,
};
use capink_render::{SoftwareTiledRenderer, contrast_text_color as scene_contrast_text_color};

fn gray(v: u8) -> ColorRgba {
    ColorRgba::new(v, v, v, 255)
}

#[test]
fn canonical_luma_boundaries_match_render_scene_policy() {
    assert_eq!(BRIGHT_LUMA_THRESHOLD, 160.0);
    assert_eq!(perceived_luma(gray(160)), 160.0);
    assert_eq!(perceived_luma(gray(163)), 163.0);
    assert!(!is_bright_color(gray(160)));
    assert!(is_bright_color(gray(161)));
    assert!(is_bright_color(gray(163)));

    // Render scene policy delegates to the canonical core decision at and around the boundary.
    for color in [
        gray(160),
        gray(161),
        gray(163),
        ColorRgba::INK_BLACK,
        ColorRgba::CHALK_WHITE,
        ColorRgba::AMBER,
    ] {
        assert_eq!(scene_contrast_text_color(color), contrast_text_color(color));
    }
    assert_eq!(scene_contrast_text_color(gray(160)), ColorRgba::CHALK_WHITE);
    assert_eq!(scene_contrast_text_color(gray(163)), ColorRgba::INK_BLACK);
}

#[test]
fn pdf_step_text_software_render_and_toolbar_swatch_agree_on_gray_163_and_160() {
    let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 480, 1.0).unwrap();
    let light = ToolbarPalette::for_theme(ResolvedTheme::Light);
    let dark = ToolbarPalette::for_theme(ResolvedTheme::Dark);

    for color in [gray(160), gray(163)] {
        let bright = scene_contrast_text_color(color) == ColorRgba::INK_BLACK;
        assert_eq!(bright, is_bright_color(color));

        // 1. PDF step badge label uses the same text-contrast decision as the render scene.
        let mut badge_doc = BoardDocument::new(mon);
        badge_doc.steps.push(StepBadgeItem {
            id: 1,
            number: 1,
            pos: (0.5, 0.5),
            color,
            ..Default::default()
        });
        let badge_pdf =
            String::from_utf8_lossy(&export_board_to_pdf(&badge_doc, 640.0, 480.0)).into_owned();
        if bright {
            assert!(badge_pdf.contains("0.067 0.094 0.153 rg\nBT /F1 16.1 Tf"));
            assert!(!badge_pdf.contains("0.973 0.980 0.988 rg\nBT /F1 16.1 Tf"));
        } else {
            assert!(badge_pdf.contains("0.973 0.980 0.988 rg\nBT /F1 16.1 Tf"));
            assert!(!badge_pdf.contains("0.067 0.094 0.153 rg\nBT /F1 16.1 Tf"));
        }

        // 2. PDF text backdrop card follows the same bright/dark branch.
        let mut text_doc = BoardDocument::new(mon);
        text_doc.texts.push(TextItem {
            id: 1,
            color,
            pos: (0.1, 0.2),
            font_size_dip: 18.0,
            background_pill: true,
            markdown: "Card".to_owned(),
            ..Default::default()
        });
        let text_pdf =
            String::from_utf8_lossy(&export_board_to_pdf(&text_doc, 640.0, 480.0)).into_owned();
        if bright {
            assert!(text_pdf.contains("0.043 0.067 0.125 rg\n"));
            assert!(!text_pdf.contains("0.973 0.980 0.988 rg\n"));
        } else {
            assert!(text_pdf.contains("0.973 0.980 0.988 rg\n"));
            assert!(!text_pdf.contains("0.043 0.067 0.125 rg\n"));
        }

        // 3. Actual software renderer glyph pixels inside the step badge match the scene decision.
        let render_mon = MonitorRect::new(MonitorId(1), 0, 0, 256, 256, 1.0).unwrap();
        let mut engine = CapInkEngine::new(render_mon, EngineConfig::default());
        engine.doc.steps.push(StepBadgeItem {
            id: 1,
            number: 1,
            pos: (0.5, 0.5),
            color,
            ..Default::default()
        });
        engine.mark_all_dirty();
        let mut renderer = SoftwareTiledRenderer::new(256, 256);
        renderer.render_incremental(&mut engine);
        let mut dark_digit_pixels = 0usize;
        let mut light_digit_pixels = 0usize;
        for py in 118..=138u32 {
            for px in 118..=138u32 {
                let i = ((py * 256 + px) as usize) * 4;
                if renderer.rgba_buf[i + 3] == 255 {
                    if renderer.rgba_buf[i] < 60 {
                        dark_digit_pixels += 1;
                    } else if renderer.rgba_buf[i] > 220 {
                        light_digit_pixels += 1;
                    }
                }
            }
        }
        if bright {
            assert!(
                dark_digit_pixels > 5,
                "gray {} badge must draw INK_BLACK glyph pixels, got {dark_digit_pixels}",
                color.r
            );
            assert_eq!(light_digit_pixels, 0);
        } else {
            assert!(
                light_digit_pixels > 5,
                "gray {} badge must draw CHALK_WHITE glyph pixels, got {light_digit_pixels}",
                color.r
            );
            assert_eq!(dark_digit_pixels, 0);
        }

        // 4. Toolbar Light swatch lerps exactly when the canonical bright decision fires.
        let swatch = highlighter_swatch_color(color, light.fg_bright, ResolvedTheme::Light);
        if bright {
            assert_eq!(swatch, lerp_color(color, light.fg_bright, 0.28));
            assert_ne!(swatch, color);
        } else {
            assert_eq!(swatch, color);
        }
        assert_eq!(
            highlighter_swatch_color(color, dark.fg_bright, ResolvedTheme::Dark),
            color
        );
    }
}
