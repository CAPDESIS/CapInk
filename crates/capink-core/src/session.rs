use crate::config::ToolbarItem;
use crate::engine::CapInkEngine;
use crate::hotkeys::Action;
use crate::model::{BoardMode, ColorRgba, GridStyle, ToolKind};

/// Side-effect requested from the platform host after applying an action or toolbar command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostEffect {
    /// No host action is required.
    None,
    /// Synchronize overlay visibility, click-through, and dirty tiles with the OS.
    SyncOverlay,
    /// Capture a frame for freeze-zoom or loupe magnification.
    CaptureFreezeZoom,
    /// Copy a rendered screenshot of the board to the clipboard.
    ScreenshotClipboard,
    /// Save a PNG snapshot of the current board to disk.
    SaveSnapshotPng,
    /// Export the current board or deck as a PDF document.
    ExportPdf,
    /// Move the overlay window to the monitor at the given index.
    SwitchMonitor(usize),
    /// Open the settings window.
    OpenSettings,
    /// Terminate the application.
    Quit,
}

/// Applies a logical `Action` to `CapInkEngine` and returns any host/OS side-effect required.
pub fn apply_action(eng: &mut CapInkEngine, palette: &[ColorRgba], action: Action) -> HostEffect {
    match action {
        Action::ToggleOverlay => {
            eng.overlay_visible = !eng.overlay_visible;
            HostEffect::SyncOverlay
        }
        Action::ToggleClickThrough => {
            eng.set_click_through(!eng.click_through);
            HostEffect::SyncOverlay
        }
        Action::ToggleToolbarCaptureVisibility => {
            eng.toolbar_excluded_from_capture = !eng.toolbar_excluded_from_capture;
            HostEffect::SyncOverlay
        }
        Action::ClearBoard => {
            eng.clear();
            HostEffect::SyncOverlay
        }
        Action::Undo => {
            let _ = eng.undo();
            HostEffect::SyncOverlay
        }
        Action::Redo => {
            let _ = eng.redo();
            HostEffect::SyncOverlay
        }
        Action::SelectTool(tool) => {
            eng.set_active_tool(tool);
            HostEffect::SyncOverlay
        }
        Action::CycleColor => {
            if !palette.is_empty() {
                let pos = palette
                    .iter()
                    .position(|&c| c == eng.active_color)
                    .unwrap_or(0);
                eng.set_active_color(palette[(pos + 1) % palette.len()]);
            }
            HostEffect::SyncOverlay
        }
        Action::ToggleWhiteboard => {
            let next = if eng.doc.mode == BoardMode::Whiteboard {
                BoardMode::Transparent
            } else {
                BoardMode::Whiteboard
            };
            eng.set_board_mode(next);
            HostEffect::SyncOverlay
        }
        Action::ToggleBlackboard => {
            let next = if eng.doc.mode == BoardMode::Blackboard {
                BoardMode::Transparent
            } else {
                BoardMode::Blackboard
            };
            eng.set_board_mode(next);
            HostEffect::SyncOverlay
        }
        Action::ToggleFreezeZoom => {
            if eng.doc.mode != BoardMode::FrozenScreen {
                HostEffect::CaptureFreezeZoom
            } else {
                eng.set_board_mode(BoardMode::Transparent);
                HostEffect::SyncOverlay
            }
        }
        Action::ToggleFadingInk => {
            eng.fading_ink_enabled = !eng.fading_ink_enabled;
            HostEffect::SyncOverlay
        }
        Action::ToggleShapeFilled => {
            eng.shape_filled = !eng.shape_filled;
            HostEffect::SyncOverlay
        }
        Action::CycleStrokeStyle => {
            eng.stroke_style = match eng.stroke_style {
                crate::model::StrokeStyleKind::Solid => crate::model::StrokeStyleKind::Dashed,
                crate::model::StrokeStyleKind::Dashed => crate::model::StrokeStyleKind::Dotted,
                crate::model::StrokeStyleKind::Dotted => crate::model::StrokeStyleKind::Solid,
            };
            HostEffect::SyncOverlay
        }
        Action::CycleTextFont => {
            let _ = eng.cycle_text_font();
            HostEffect::SyncOverlay
        }
        Action::ToggleTextBackdrop => {
            let _ = eng.toggle_text_background_pill();
            HostEffect::SyncOverlay
        }
        Action::ToggleTimer => {
            eng.toggle_timer_now();
            HostEffect::SyncOverlay
        }
        Action::AdjustTimerSecs(delta) => {
            eng.timer_adjust_secs(delta);
            HostEffect::SyncOverlay
        }
        Action::ResetTimer => {
            eng.timer_reset();
            HostEffect::SyncOverlay
        }
        Action::ToggleLoupe => {
            eng.toggle_loupe();
            if eng.loupe_enabled() && eng.frozen_frame.is_none() {
                HostEffect::CaptureFreezeZoom
            } else {
                HostEffect::SyncOverlay
            }
        }
        Action::ToggleRainbowInk => {
            eng.toggle_rainbow_ink();
            HostEffect::SyncOverlay
        }
        Action::ToggleCursorHighlight => {
            let _ = eng.toggle_cursor_highlight();
            HostEffect::SyncOverlay
        }
        Action::ToggleCameraBubble => {
            let _ = eng.toggle_camera_bubble();
            HostEffect::SyncOverlay
        }
        Action::ToggleKeyCastHud => {
            let _ = eng.toggle_keycast_hud();
            HostEffect::SyncOverlay
        }
        Action::ScreenshotClipboard => HostEffect::ScreenshotClipboard,
        Action::SaveSnapshotPng => HostEffect::SaveSnapshotPng,
        Action::ExportPdf => HostEffect::ExportPdf,
        Action::NextPage => {
            let _ = eng.next_page();
            HostEffect::SyncOverlay
        }
        Action::PrevPage => {
            let _ = eng.prev_page();
            HostEffect::SyncOverlay
        }
        Action::NewPage => {
            let _ = eng.add_page();
            HostEffect::SyncOverlay
        }
        Action::IncreaseWidth => {
            adjust_active_tool_width(eng, 1.0);
            HostEffect::SyncOverlay
        }
        Action::DecreaseWidth => {
            adjust_active_tool_width(eng, -1.0);
            HostEffect::SyncOverlay
        }
    }
}

/// Adjusts the width of the active drawing tool by `delta_steps` increments.
pub fn adjust_active_tool_width(eng: &mut CapInkEngine, delta_steps: f32) {
    if !delta_steps.is_finite() {
        return;
    }
    let tool = eng.active_tool;
    match tool {
        ToolKind::Highlighter => {
            if let Some(ov) = eng.get_tool_width_dip(tool) {
                let next = (ov + delta_steps * 2.0).clamp(2.0, 128.0);
                eng.set_tool_width_dip(tool, next);
                eng.config.highlighter_width_dip = next;
            } else {
                eng.config.highlighter_width_dip =
                    (eng.config.highlighter_width_dip + delta_steps * 2.0).clamp(2.0, 128.0);
            }
        }
        ToolKind::Laser => {
            if let Some(ov) = eng.get_tool_width_dip(tool) {
                let next = (ov + delta_steps).clamp(0.5, 64.0);
                eng.set_tool_width_dip(tool, next);
                eng.set_laser_width_dip(next);
            } else {
                let next = (eng.laser_width_dip() + delta_steps).clamp(0.5, 64.0);
                eng.set_laser_width_dip(next);
            }
        }
        ToolKind::Line | ToolKind::Arrow | ToolKind::Rect | ToolKind::Ellipse => {
            if let Some(ov) = eng.get_tool_width_dip(tool) {
                let next = (ov + delta_steps).clamp(0.5, 64.0);
                eng.set_tool_width_dip(tool, next);
                eng.set_shape_width_dip(next);
            } else {
                let next = (eng.shape_width_dip() + delta_steps).clamp(0.5, 64.0);
                eng.set_shape_width_dip(next);
            }
        }
        ToolKind::Redact => {
            let cur = eng.get_tool_width_dip(ToolKind::Redact).unwrap_or(12.0);
            let next = (cur + delta_steps * 2.0).clamp(6.0, 48.0);
            eng.set_tool_width_dip(ToolKind::Redact, next);
        }
        ToolKind::EraserStroke | ToolKind::EraserArea => {
            let next = (eng.eraser_radius_norm() + delta_steps * 0.005).clamp(0.002, 0.2);
            eng.set_eraser_radius_norm(next);
        }
        ToolKind::TextBlock => {
            let next = (eng.text_font_size_dip() + delta_steps * 2.0).clamp(8.0, 128.0);
            eng.set_text_font_size_dip(next);
        }
        ToolKind::StepBadge => {
            let next = (eng.step_badge_radius_dip() + delta_steps).clamp(6.0, 64.0);
            eng.set_step_badge_radius_dip(next);
        }
        ToolKind::Spotlight => {
            eng.adjust_spotlight_radius(delta_steps * 0.015);
        }
        ToolKind::Pen => {
            if let Some(ov) = eng.get_tool_width_dip(ToolKind::Pen) {
                let next = (ov + delta_steps).clamp(0.5, 64.0);
                eng.set_tool_width_dip(ToolKind::Pen, next);
                eng.config.base_pen_width_dip = next;
            } else {
                eng.config.base_pen_width_dip =
                    (eng.config.base_pen_width_dip + delta_steps).clamp(0.5, 64.0);
            }
        }
    }
}

fn toggle_or_select_toolbar_tool(eng: &mut CapInkEngine, tool: ToolKind) -> HostEffect {
    let matches_current = if tool == ToolKind::EraserStroke {
        matches!(
            eng.active_tool,
            ToolKind::EraserStroke | ToolKind::EraserArea
        )
    } else {
        eng.active_tool == tool
    };
    if !eng.click_through && matches_current {
        // Clicking the currently active drawing tool toggles back to normal mouse (click-through).
        eng.click_through = true;
    } else {
        eng.active_tool = tool;
        eng.click_through = false;
        eng.overlay_visible = true;
    }
    HostEffect::SyncOverlay
}

/// Applies a clicked `ToolbarItem` to `CapInkEngine` and returns any host/OS side-effect required.
pub fn apply_toolbar_item(
    eng: &mut CapInkEngine,
    palette: &[ColorRgba],
    item: ToolbarItem,
    shift_held: bool,
) -> HostEffect {
    match item {
        ToolbarItem::Pen => toggle_or_select_toolbar_tool(eng, ToolKind::Pen),
        ToolbarItem::Highlighter => toggle_or_select_toolbar_tool(eng, ToolKind::Highlighter),
        ToolbarItem::Eraser => toggle_or_select_toolbar_tool(
            eng,
            if shift_held {
                ToolKind::EraserArea
            } else {
                ToolKind::EraserStroke
            },
        ),
        ToolbarItem::Arrow => toggle_or_select_toolbar_tool(eng, ToolKind::Arrow),
        ToolbarItem::Rect => toggle_or_select_toolbar_tool(eng, ToolKind::Rect),
        ToolbarItem::Ellipse => toggle_or_select_toolbar_tool(eng, ToolKind::Ellipse),
        ToolbarItem::Line => toggle_or_select_toolbar_tool(eng, ToolKind::Line),
        ToolbarItem::Text => toggle_or_select_toolbar_tool(eng, ToolKind::TextBlock),
        ToolbarItem::StepBadge => toggle_or_select_toolbar_tool(eng, ToolKind::StepBadge),
        ToolbarItem::Laser => toggle_or_select_toolbar_tool(eng, ToolKind::Laser),
        ToolbarItem::Spotlight => toggle_or_select_toolbar_tool(eng, ToolKind::Spotlight),
        ToolbarItem::Redact => toggle_or_select_toolbar_tool(eng, ToolKind::Redact),
        ToolbarItem::Loupe => apply_action(eng, palette, Action::ToggleLoupe),
        ToolbarItem::Timer => apply_action(eng, palette, Action::ToggleTimer),
        ToolbarItem::Rainbow => apply_action(eng, palette, Action::ToggleRainbowInk),
        ToolbarItem::CursorHalo => apply_action(eng, palette, Action::ToggleCursorHighlight),
        ToolbarItem::Camera => apply_action(eng, palette, Action::ToggleCameraBubble),
        ToolbarItem::BoardMode => {
            let next = match eng.doc.mode {
                BoardMode::Transparent => BoardMode::Whiteboard,
                BoardMode::Whiteboard => BoardMode::Blackboard,
                BoardMode::Blackboard => BoardMode::CustomColor,
                BoardMode::CustomColor | BoardMode::FrozenScreen => BoardMode::Transparent,
            };
            eng.set_board_mode(next);
            HostEffect::SyncOverlay
        }
        ToolbarItem::GridStyle => {
            let next = match eng.doc.grid {
                GridStyle::Blank => GridStyle::Dots,
                GridStyle::Dots => GridStyle::Ruled,
                GridStyle::Ruled => GridStyle::Grid,
                GridStyle::Grid => GridStyle::Blank,
            };
            eng.set_grid_style(next);
            HostEffect::SyncOverlay
        }
        ToolbarItem::FreezeZoom => apply_action(eng, palette, Action::ToggleFreezeZoom),
        ToolbarItem::ToggleFill => apply_action(eng, palette, Action::ToggleShapeFilled),
        ToolbarItem::StrokeStyle => apply_action(eng, palette, Action::CycleStrokeStyle),
        ToolbarItem::ColorCycle => apply_action(eng, palette, Action::CycleColor),
        ToolbarItem::DecreaseWidth => apply_action(eng, palette, Action::DecreaseWidth),
        ToolbarItem::IncreaseWidth => apply_action(eng, palette, Action::IncreaseWidth),
        ToolbarItem::WidthCycle => {
            let _ = eng.cycle_stroke_width_preset();
            HostEffect::SyncOverlay
        }
        ToolbarItem::Undo => apply_action(eng, palette, Action::Undo),
        ToolbarItem::Redo => apply_action(eng, palette, Action::Redo),
        ToolbarItem::ClearBoard => apply_action(eng, palette, Action::ClearBoard),
        ToolbarItem::PrevPage => apply_action(eng, palette, Action::PrevPage),
        ToolbarItem::NextPage => apply_action(eng, palette, Action::NextPage),
        ToolbarItem::StealthCapture => {
            apply_action(eng, palette, Action::ToggleToolbarCaptureVisibility)
        }
        ToolbarItem::ClickThrough => apply_action(eng, palette, Action::ToggleClickThrough),
        ToolbarItem::Settings => HostEffect::OpenSettings,
        ToolbarItem::HideOrQuit => {
            if shift_held {
                HostEffect::Quit
            } else {
                apply_action(eng, palette, Action::ToggleOverlay)
            }
        }
    }
}

/// Adjusts zoom scale while keeping the document point under `cursor_norm` stationary.
pub fn zoom_toward_cursor(eng: &mut CapInkEngine, next_scale: f32, cursor_norm: (f32, f32)) {
    if !next_scale.is_finite() || !cursor_norm.0.is_finite() || !cursor_norm.1.is_finite() {
        return;
    }
    if next_scale <= 1.001 {
        eng.set_zoom(1.0, (0.5, 0.5));
        return;
    }
    let scale = next_scale.clamp(1.0, 8.0);
    let (dx, dy) = eng.screen_norm_to_doc_norm(cursor_norm.0, cursor_norm.1);
    let denom = scale - 1.0;
    let cx = ((scale * dx - cursor_norm.0) / denom).clamp(0.0, 1.0);
    let cy = ((scale * dy - cursor_norm.1) / denom).clamp(0.0, 1.0);
    eng.set_zoom(scale, (cx, cy));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::EngineConfig;
    use crate::model::{FrozenFrame, MonitorId, MonitorRect};

    fn test_engine() -> CapInkEngine {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        CapInkEngine::new(mon, EngineConfig::default())
    }

    #[test]
    fn selecting_drawing_tool_disables_click_through() {
        let mut eng = test_engine();
        let palette = ColorRgba::default_palette();

        for tool in [
            ToolKind::Pen,
            ToolKind::Highlighter,
            ToolKind::EraserStroke,
            ToolKind::EraserArea,
            ToolKind::Line,
            ToolKind::Arrow,
            ToolKind::Rect,
            ToolKind::Ellipse,
            ToolKind::TextBlock,
            ToolKind::StepBadge,
            ToolKind::Laser,
            ToolKind::Spotlight,
            ToolKind::Redact,
        ] {
            eng.click_through = true;
            assert_eq!(
                apply_action(&mut eng, &palette, Action::SelectTool(tool)),
                HostEffect::SyncOverlay
            );
            assert_eq!(eng.active_tool, tool);
            assert!(!eng.click_through);
        }

        eng.click_through = true;
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::Rect, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.active_tool, ToolKind::Rect);
        assert!(!eng.click_through);
    }

    #[test]
    fn freeze_zoom_and_toolbar_actions_return_expected_effects() {
        let mut eng = test_engine();
        let palette = ColorRgba::default_palette();

        // Unfrozen -> requests capture
        assert_eq!(
            apply_action(&mut eng, &palette, Action::ToggleFreezeZoom),
            HostEffect::CaptureFreezeZoom
        );

        // Simulate host freeze
        eng.set_frozen_frame(Some(FrozenFrame {
            width: 4,
            height: 4,
            rgba: vec![255; 64],
        }));
        eng.set_board_mode(BoardMode::FrozenScreen);
        eng.set_zoom(2.0, (0.5, 0.5));

        // ToggleFreezeZoom when frozen -> unfreezes cleanly & clears frozen_frame + zoom
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::FreezeZoom, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.doc.mode, BoardMode::Transparent);
        assert!(eng.frozen_frame.is_none());
        assert_eq!(eng.zoom_scale, 1.0);

        // HideOrQuit vs Shift+HideOrQuit
        assert!(eng.overlay_visible);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::HideOrQuit, false),
            HostEffect::SyncOverlay
        );
        assert!(!eng.overlay_visible);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::HideOrQuit, true),
            HostEffect::Quit
        );

        // Host-effect actions
        assert_eq!(
            apply_action(&mut eng, &palette, Action::ScreenshotClipboard),
            HostEffect::ScreenshotClipboard
        );
        assert_eq!(
            apply_action(&mut eng, &palette, Action::ExportPdf),
            HostEffect::ExportPdf
        );
        assert_eq!(
            apply_action(&mut eng, &palette, Action::SaveSnapshotPng),
            HostEffect::SaveSnapshotPng
        );
    }

    #[test]
    fn width_adjustment_and_shape_style_actions_work_for_all_tools() {
        let mut eng = test_engine();
        let palette = ColorRgba::default_palette();

        // Highlighter width scales by 2 DIP (fallback path & explicit per_tool_widths override path)
        eng.active_tool = ToolKind::Highlighter;
        let orig_hi = eng.config.highlighter_width_dip;
        apply_action(&mut eng, &palette, Action::IncreaseWidth);
        assert_eq!(eng.config.highlighter_width_dip, orig_hi + 2.0);
        assert_eq!(eng.get_tool_width_dip(ToolKind::Highlighter), None);
        apply_action(&mut eng, &palette, Action::DecreaseWidth);
        assert_eq!(eng.config.highlighter_width_dip, orig_hi);

        eng.set_tool_width_dip(ToolKind::Highlighter, 24.0);
        apply_action(&mut eng, &palette, Action::IncreaseWidth);
        assert_eq!(eng.get_tool_width_dip(ToolKind::Highlighter), Some(26.0));

        // Laser & Shape widths
        eng.active_tool = ToolKind::Laser;
        let orig_laser = eng.laser_width_dip();
        apply_action(&mut eng, &palette, Action::IncreaseWidth);
        assert_eq!(eng.laser_width_dip(), orig_laser + 1.0);

        eng.active_tool = ToolKind::Rect;
        let orig_shape = eng.shape_width_dip();
        apply_action(&mut eng, &palette, Action::IncreaseWidth);
        assert_eq!(eng.shape_width_dip(), orig_shape + 1.0);

        // Toggle fill and cycle stroke style
        assert!(!eng.shape_filled);
        apply_action(&mut eng, &palette, Action::ToggleShapeFilled);
        assert!(eng.shape_filled);

        assert_eq!(eng.stroke_style, crate::model::StrokeStyleKind::Solid);
        apply_action(&mut eng, &palette, Action::CycleStrokeStyle);
        assert_eq!(eng.stroke_style, crate::model::StrokeStyleKind::Dashed);
        apply_action(&mut eng, &palette, Action::CycleStrokeStyle);
        assert_eq!(eng.stroke_style, crate::model::StrokeStyleKind::Dotted);
        apply_action(&mut eng, &palette, Action::CycleStrokeStyle);
        assert_eq!(eng.stroke_style, crate::model::StrokeStyleKind::Solid);
    }

    #[test]
    fn spotlight_redact_and_width_cycle_adjust_cleanly() {
        let mut eng = test_engine();
        let palette = ColorRgba::default_palette();

        // Spotlight width adjust updates spotlight_radius_norm without altering Pen width
        let pen_w0 = eng.config.base_pen_width_dip;
        let spot_r0 = eng.spotlight_radius_norm();
        eng.active_tool = ToolKind::Spotlight;
        apply_action(&mut eng, &palette, Action::IncreaseWidth);
        assert!(eng.spotlight_radius_norm() > spot_r0);
        assert_eq!(eng.config.base_pen_width_dip, pen_w0);

        // Redact adjusts mosaic block size independently from shape_width_dip
        let shape_w0 = eng.shape_width_dip();
        eng.active_tool = ToolKind::Redact;
        apply_action(&mut eng, &palette, Action::IncreaseWidth);
        assert_eq!(eng.get_tool_width_dip(ToolKind::Redact), Some(14.0));
        assert_eq!(eng.shape_width_dip(), shape_w0);

        // Toolbar WidthCycle cycles Pen presets cleanly
        eng.active_tool = ToolKind::Pen;
        eng.config.base_pen_width_dip = 4.0;
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::WidthCycle, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.config.base_pen_width_dip, 8.0);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::WidthCycle, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.config.base_pen_width_dip, 14.0);
    }

    #[test]
    fn zoom_toward_cursor_keeps_cursor_doc_point_stationary_and_resets_at_1x() {
        let mut eng = test_engine();
        let cursor = (0.7, 0.3);
        let before = eng.screen_norm_to_doc_norm(cursor.0, cursor.1);
        zoom_toward_cursor(&mut eng, 2.0, cursor);
        let after = eng.screen_norm_to_doc_norm(cursor.0, cursor.1);
        assert!((after.0 - before.0).abs() < 1e-5);
        assert!((after.1 - before.1).abs() < 1e-5);

        zoom_toward_cursor(&mut eng, 3.0, cursor);
        let after3 = eng.screen_norm_to_doc_norm(cursor.0, cursor.1);
        assert!((after3.0 - before.0).abs() < 1e-5);
        assert!((after3.1 - before.1).abs() < 1e-5);

        zoom_toward_cursor(&mut eng, 1.0, cursor);
        assert_eq!(eng.zoom_scale, 1.0);
        assert_eq!(eng.zoom_center, (0.5, 0.5));

        // Non-finite inputs are ignored without poisoning zoom state
        zoom_toward_cursor(&mut eng, 2.5, (0.25, 0.75));
        let saved_scale = eng.zoom_scale;
        let saved_center = eng.zoom_center;
        zoom_toward_cursor(&mut eng, f32::NAN, (0.5, 0.5));
        zoom_toward_cursor(&mut eng, f32::INFINITY, (0.5, 0.5));
        zoom_toward_cursor(&mut eng, 3.0, (f32::NAN, 0.5));
        zoom_toward_cursor(&mut eng, 3.0, (0.5, f32::NEG_INFINITY));
        assert_eq!(eng.zoom_scale, saved_scale);
        assert_eq!(eng.zoom_center, saved_center);
    }

    #[test]
    fn apply_action_covers_all_state_transitions_and_clamping() {
        use crate::engine::PointerPhase;
        use crate::model::PointSample;
        use crate::palm::{PenButton, PointerSource};

        let mut eng = test_engine();
        let palette = ColorRgba::default_palette();

        // Draw a stroke to test Undo / Redo / ClearBoard
        eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.5, 1_000),
        );
        eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.2, 0.2, 0.5, 2_000),
        );
        assert_eq!(eng.doc.strokes.len(), 1);

        assert_eq!(
            apply_action(&mut eng, &palette, Action::Undo),
            HostEffect::SyncOverlay
        );
        assert!(eng.doc.strokes.is_empty());

        assert_eq!(
            apply_action(&mut eng, &palette, Action::Redo),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.doc.strokes.len(), 1);

        assert_eq!(
            apply_action(&mut eng, &palette, Action::ClearBoard),
            HostEffect::SyncOverlay
        );
        assert!(eng.doc.strokes.is_empty());

        // Pages: NewPage, PrevPage, NextPage
        assert_eq!(eng.page_count(), 1);
        assert_eq!(
            apply_action(&mut eng, &palette, Action::NewPage),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.page_count(), 2);
        assert_eq!(eng.active_page_index(), 1);

        assert_eq!(
            apply_action(&mut eng, &palette, Action::PrevPage),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.active_page_index(), 0);

        assert_eq!(
            apply_action(&mut eng, &palette, Action::NextPage),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.active_page_index(), 1);

        // IncreaseWidth / DecreaseWidth + bounds clamping (0.5..=64.0)
        let w0 = eng.config.base_pen_width_dip;
        assert_eq!(
            apply_action(&mut eng, &palette, Action::IncreaseWidth),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.config.base_pen_width_dip, w0 + 1.0);
        assert_eq!(
            apply_action(&mut eng, &palette, Action::DecreaseWidth),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.config.base_pen_width_dip, w0);

        eng.config.base_pen_width_dip = 63.5;
        apply_action(&mut eng, &palette, Action::IncreaseWidth);
        assert_eq!(eng.config.base_pen_width_dip, 64.0);
        eng.config.base_pen_width_dip = 0.8;
        apply_action(&mut eng, &palette, Action::DecreaseWidth);
        assert_eq!(eng.config.base_pen_width_dip, 0.5);

        // Board modes: ToggleWhiteboard, ToggleBlackboard
        assert_eq!(eng.doc.mode, BoardMode::Transparent);
        assert_eq!(
            apply_action(&mut eng, &palette, Action::ToggleWhiteboard),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.doc.mode, BoardMode::Whiteboard);
        assert_eq!(
            apply_action(&mut eng, &palette, Action::ToggleWhiteboard),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.doc.mode, BoardMode::Transparent);

        assert_eq!(
            apply_action(&mut eng, &palette, Action::ToggleBlackboard),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.doc.mode, BoardMode::Blackboard);
        assert_eq!(
            apply_action(&mut eng, &palette, Action::ToggleBlackboard),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.doc.mode, BoardMode::Transparent);

        // ToggleFadingInk
        assert!(!eng.fading_ink_enabled);
        assert_eq!(
            apply_action(&mut eng, &palette, Action::ToggleFadingInk),
            HostEffect::SyncOverlay
        );
        assert!(eng.fading_ink_enabled);
        apply_action(&mut eng, &palette, Action::ToggleFadingInk);
        assert!(!eng.fading_ink_enabled);

        // CycleColor: cycles & wraps; empty palette is a safe no-op
        eng.active_color = palette[0];
        for expected in palette.iter().skip(1) {
            assert_eq!(
                apply_action(&mut eng, &palette, Action::CycleColor),
                HostEffect::SyncOverlay
            );
            assert_eq!(eng.active_color, *expected);
        }
        apply_action(&mut eng, &palette, Action::CycleColor);
        assert_eq!(eng.active_color, palette[0]);

        let before_empty = eng.active_color;
        assert_eq!(
            apply_action(&mut eng, &[], Action::CycleColor),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.active_color, before_empty);

        // Visibility / capture / click-through toggles
        assert!(eng.overlay_visible);
        assert_eq!(
            apply_action(&mut eng, &palette, Action::ToggleOverlay),
            HostEffect::SyncOverlay
        );
        assert!(!eng.overlay_visible);
        apply_action(&mut eng, &palette, Action::ToggleOverlay);
        assert!(eng.overlay_visible);

        assert!(!eng.click_through);
        assert_eq!(
            apply_action(&mut eng, &palette, Action::ToggleClickThrough),
            HostEffect::SyncOverlay
        );
        assert!(eng.click_through);
        apply_action(&mut eng, &palette, Action::ToggleClickThrough);
        assert!(!eng.click_through);

        let stealth0 = eng.toolbar_excluded_from_capture;
        assert_eq!(
            apply_action(&mut eng, &palette, Action::ToggleToolbarCaptureVisibility),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.toolbar_excluded_from_capture, !stealth0);
    }

    #[test]
    fn apply_toolbar_item_covers_every_variant() {
        use crate::engine::PointerPhase;
        use crate::model::PointSample;
        use crate::palm::{PenButton, PointerSource};

        let mut eng = test_engine();
        let palette = ColorRgba::default_palette();

        let tool_mappings = [
            (ToolbarItem::Pen, ToolKind::Pen),
            (ToolbarItem::Highlighter, ToolKind::Highlighter),
            (ToolbarItem::Eraser, ToolKind::EraserStroke),
            (ToolbarItem::Arrow, ToolKind::Arrow),
            (ToolbarItem::Rect, ToolKind::Rect),
            (ToolbarItem::Ellipse, ToolKind::Ellipse),
            (ToolbarItem::Line, ToolKind::Line),
            (ToolbarItem::Text, ToolKind::TextBlock),
            (ToolbarItem::StepBadge, ToolKind::StepBadge),
            (ToolbarItem::Laser, ToolKind::Laser),
            (ToolbarItem::Spotlight, ToolKind::Spotlight),
        ];
        for (item, expected_tool) in tool_mappings {
            eng.click_through = true;
            assert_eq!(
                apply_toolbar_item(&mut eng, &palette, item, false),
                HostEffect::SyncOverlay
            );
            assert_eq!(eng.active_tool, expected_tool);
            assert!(!eng.click_through);
        }

        // BoardMode cycles Transparent -> Whiteboard -> Blackboard -> Transparent, and FrozenScreen -> Transparent
        assert_eq!(eng.doc.mode, BoardMode::Transparent);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::BoardMode, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.doc.mode, BoardMode::Whiteboard);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::BoardMode, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.doc.mode, BoardMode::Blackboard);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::BoardMode, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.doc.mode, BoardMode::CustomColor);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::BoardMode, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.doc.mode, BoardMode::Transparent);

        let rbw_before = eng.rainbow_ink;
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::Rainbow, false),
            HostEffect::SyncOverlay
        );
        assert_ne!(eng.rainbow_ink, rbw_before);
        let halo_before = eng.cursor_highlight.enabled;
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::CursorHalo, false),
            HostEffect::SyncOverlay
        );
        assert_ne!(eng.cursor_highlight.enabled, halo_before);
        let cam_before = eng.camera_bubble_active;
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::Camera, false),
            HostEffect::SyncOverlay
        );
        assert_ne!(eng.camera_bubble_active, cam_before);

        eng.set_board_mode(BoardMode::FrozenScreen);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::BoardMode, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.doc.mode, BoardMode::Transparent);

        // GridStyle cycles Blank -> Dots -> Ruled -> Grid -> Blank
        assert_eq!(eng.doc.grid, GridStyle::Blank);
        for expected_grid in [
            GridStyle::Dots,
            GridStyle::Ruled,
            GridStyle::Grid,
            GridStyle::Blank,
        ] {
            assert_eq!(
                apply_toolbar_item(&mut eng, &palette, ToolbarItem::GridStyle, false),
                HostEffect::SyncOverlay
            );
            assert_eq!(eng.doc.grid, expected_grid);
        }

        // FreezeZoom when unfrozen requests capture
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::FreezeZoom, false),
            HostEffect::CaptureFreezeZoom
        );

        // ColorCycle
        eng.active_color = palette[0];
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::ColorCycle, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.active_color, palette[1]);

        // Undo / Redo / ClearBoard via toolbar
        eng.active_tool = ToolKind::Pen;
        eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.5, 1_000),
        );
        eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.3, 0.3, 0.5, 2_000),
        );
        assert_eq!(eng.doc.strokes.len(), 1);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::Undo, false),
            HostEffect::SyncOverlay
        );
        assert!(eng.doc.strokes.is_empty());
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::Redo, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.doc.strokes.len(), 1);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::ClearBoard, false),
            HostEffect::SyncOverlay
        );
        assert!(eng.doc.strokes.is_empty());

        // PrevPage / NextPage via toolbar
        let _ = eng.add_page();
        assert_eq!(eng.active_page_index(), 1);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::PrevPage, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.active_page_index(), 0);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::NextPage, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.active_page_index(), 1);

        // StealthCapture / ClickThrough / HideOrQuit
        let stealth = eng.toolbar_excluded_from_capture;
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::StealthCapture, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.toolbar_excluded_from_capture, !stealth);

        assert!(!eng.click_through);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::ClickThrough, false),
            HostEffect::SyncOverlay
        );
        assert!(eng.click_through);

        // ToggleFill / StrokeStyle / Settings
        assert!(!eng.shape_filled);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::ToggleFill, false),
            HostEffect::SyncOverlay
        );
        assert!(eng.shape_filled);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::ToggleFill, false),
            HostEffect::SyncOverlay
        );
        assert!(!eng.shape_filled);

        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::StrokeStyle, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.stroke_style, crate::model::StrokeStyleKind::Dashed);

        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::Settings, false),
            HostEffect::OpenSettings
        );

        assert!(eng.overlay_visible);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::HideOrQuit, false),
            HostEffect::SyncOverlay
        );
        assert!(!eng.overlay_visible);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::HideOrQuit, true),
            HostEffect::Quit
        );

        // Clicking an active drawing tool toggles back to mouse (click-through) mode,
        // and clicking it again resumes drawing with that tool.
        eng.overlay_visible = true;
        eng.click_through = true;
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::Pen, false),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.active_tool, ToolKind::Pen);
        assert!(!eng.click_through);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::Pen, false),
            HostEffect::SyncOverlay
        );
        assert!(eng.click_through);
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::Pen, false),
            HostEffect::SyncOverlay
        );
        assert!(!eng.click_through);

        // Clicking Eraser while EraserArea is active also toggles click_through cleanly.
        eng.active_tool = ToolKind::EraserArea;
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::Eraser, false),
            HostEffect::SyncOverlay
        );
        assert!(eng.click_through);

        // Shift+click on Eraser selects EraserArea directly from the desktop toolbar (#140).
        eng.active_tool = ToolKind::EraserStroke;
        eng.click_through = false;
        assert_eq!(
            apply_toolbar_item(&mut eng, &palette, ToolbarItem::Eraser, true),
            HostEffect::SyncOverlay
        );
        assert_eq!(eng.active_tool, ToolKind::EraserArea);
        assert!(!eng.click_through);
    }
}
