use crate::config::ToolbarItem;
use crate::engine::CapInkEngine;
use crate::hotkeys::Action;
use crate::model::{BoardMode, ColorRgba, GridStyle, ToolKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostEffect {
    None,
    SyncOverlay,
    CaptureFreezeZoom,
    ScreenshotClipboard,
    ExportPdf,
    SwitchMonitor(usize),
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
            eng.click_through = !eng.click_through;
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
            eng.active_tool = tool;
            eng.click_through = false;
            HostEffect::SyncOverlay
        }
        Action::CycleColor => {
            if !palette.is_empty() {
                let pos = palette
                    .iter()
                    .position(|&c| c == eng.active_color)
                    .unwrap_or(0);
                eng.active_color = palette[(pos + 1) % palette.len()];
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
        Action::ScreenshotClipboard => HostEffect::ScreenshotClipboard,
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
            eng.config.base_pen_width_dip = (eng.config.base_pen_width_dip + 1.0).clamp(0.5, 64.0);
            HostEffect::SyncOverlay
        }
        Action::DecreaseWidth => {
            eng.config.base_pen_width_dip = (eng.config.base_pen_width_dip - 1.0).clamp(0.5, 64.0);
            HostEffect::SyncOverlay
        }
    }
}

/// Applies a clicked `ToolbarItem` to `CapInkEngine` and returns any host/OS side-effect required.
pub fn apply_toolbar_item(
    eng: &mut CapInkEngine,
    palette: &[ColorRgba],
    item: ToolbarItem,
    shift_held: bool,
) -> HostEffect {
    match item {
        ToolbarItem::Pen => apply_action(eng, palette, Action::SelectTool(ToolKind::Pen)),
        ToolbarItem::Highlighter => {
            apply_action(eng, palette, Action::SelectTool(ToolKind::Highlighter))
        }
        ToolbarItem::Eraser => {
            apply_action(eng, palette, Action::SelectTool(ToolKind::EraserStroke))
        }
        ToolbarItem::Arrow => apply_action(eng, palette, Action::SelectTool(ToolKind::Arrow)),
        ToolbarItem::Rect => apply_action(eng, palette, Action::SelectTool(ToolKind::Rect)),
        ToolbarItem::Ellipse => apply_action(eng, palette, Action::SelectTool(ToolKind::Ellipse)),
        ToolbarItem::Line => apply_action(eng, palette, Action::SelectTool(ToolKind::Line)),
        ToolbarItem::Text => apply_action(eng, palette, Action::SelectTool(ToolKind::TextBlock)),
        ToolbarItem::StepBadge => {
            apply_action(eng, palette, Action::SelectTool(ToolKind::StepBadge))
        }
        ToolbarItem::Laser => apply_action(eng, palette, Action::SelectTool(ToolKind::Laser)),
        ToolbarItem::Spotlight => {
            apply_action(eng, palette, Action::SelectTool(ToolKind::Spotlight))
        }
        ToolbarItem::BoardMode => {
            let next = match eng.doc.mode {
                BoardMode::Transparent => BoardMode::Whiteboard,
                BoardMode::Whiteboard => BoardMode::Blackboard,
                BoardMode::Blackboard | BoardMode::FrozenScreen => BoardMode::Transparent,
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
        ToolbarItem::ColorCycle => apply_action(eng, palette, Action::CycleColor),
        ToolbarItem::Undo => apply_action(eng, palette, Action::Undo),
        ToolbarItem::Redo => apply_action(eng, palette, Action::Redo),
        ToolbarItem::ClearBoard => apply_action(eng, palette, Action::ClearBoard),
        ToolbarItem::PrevPage => apply_action(eng, palette, Action::PrevPage),
        ToolbarItem::NextPage => apply_action(eng, palette, Action::NextPage),
        ToolbarItem::StealthCapture => {
            apply_action(eng, palette, Action::ToggleToolbarCaptureVisibility)
        }
        ToolbarItem::ClickThrough => apply_action(eng, palette, Action::ToggleClickThrough),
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
    if !next_scale.is_finite() || next_scale <= 1.001 {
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
    }
}
