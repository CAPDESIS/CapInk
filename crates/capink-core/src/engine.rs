use crate::filter::OneEuroFilter2D;
use crate::history::{HistoryOp, HistoryStack};
use crate::model::{
    BoardDocument, BoardMode, ColorRgba, MonitorRect, PointSample, ShapeItem, ShapeKind, Stroke,
    TextItem, ToolKind,
};
use crate::palm::{
    PalmDecision, PalmRejectionConfig, PalmRejectionState, PenButton, PointerSource,
};
use crate::quality::{QualityController, QualityPolicy, QualityTier};
use crate::tiles::{DirtyTile, TileGrid};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerPhase {
    Down,
    Move,
    Up,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerResolution {
    IgnoredPalm,
    IgnoredClickThrough,
    Applied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PointerStats {
    pub accepted_events: u64,
    pub rejected_palm_events: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineConfig {
    pub base_pen_width_dip: f32,
    pub highlighter_width_dip: f32,
    pub fading_lifetime_ms: u64,
    pub palm_rejection: PalmRejectionConfig,
    pub quality_policy: QualityPolicy,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            base_pen_width_dip: 4.0,
            highlighter_width_dip: 18.0,
            fading_lifetime_ms: 2_200,
            palm_rejection: PalmRejectionConfig::default(),
            quality_policy: QualityPolicy::default(),
        }
    }
}

/// Pure-Rust stateful annotation engine unifying vector model, palm rejection,
/// One-Euro smoothing, incremental 256px dirty tiles, fading ink, zoom, and undo/redo.
pub struct CapInkEngine {
    pub doc: BoardDocument,
    pub config: EngineConfig,
    pub active_tool: ToolKind,
    pub active_color: ColorRgba,
    pub click_through: bool,
    pub overlay_visible: bool,
    pub toolbar_excluded_from_capture: bool,
    pub fading_ink_enabled: bool,
    pub zoom_scale: f32,
    pub zoom_center: (f32, f32),
    pub spotlight_pos: Option<(f32, f32)>,
    pub stats: PointerStats,
    next_id: u64,
    filter: OneEuroFilter2D,
    palm: PalmRejectionState,
    tiles: TileGrid,
    quality: QualityController,
    history: HistoryStack,
    active_stroke: Option<Stroke>,
    active_shape_start: Option<(f32, f32)>,
    active_shape_preview: Option<ShapeItem>,
}

impl CapInkEngine {
    pub fn new(monitor: MonitorRect, config: EngineConfig) -> Self {
        let tiles = TileGrid::new(monitor.physical_width(), monitor.physical_height());
        let palm = PalmRejectionState::new(config.palm_rejection);
        let quality = QualityController::new(config.quality_policy);
        Self {
            doc: BoardDocument::new(monitor),
            config,
            active_tool: ToolKind::Pen,
            active_color: ColorRgba::BLUE_ACCENT,
            click_through: false,
            overlay_visible: true,
            toolbar_excluded_from_capture: true,
            fading_ink_enabled: false,
            zoom_scale: 1.0,
            zoom_center: (0.5, 0.5),
            spotlight_pos: None,
            stats: PointerStats::default(),
            next_id: 1,
            filter: OneEuroFilter2D::default(),
            palm,
            tiles,
            quality,
            history: HistoryStack::new(256),
            active_stroke: None,
            active_shape_start: None,
            active_shape_preview: None,
        }
    }

    pub fn active_stroke(&self) -> Option<&Stroke> {
        self.active_stroke.as_ref()
    }

    pub fn active_shape_preview(&self) -> Option<&ShapeItem> {
        self.active_shape_preview.as_ref()
    }

    pub fn quality_tier(&self) -> QualityTier {
        self.quality.current_tier()
    }

    pub fn set_on_battery(&mut self, on_battery: bool) {
        self.quality.set_on_battery(on_battery);
        self.tiles.mark_all_dirty();
    }

    pub fn record_frame_time_us(&mut self, frame_time_us: u64) -> QualityTier {
        self.quality.record_frame_time_us(frame_time_us)
    }

    pub fn set_monitor(&mut self, monitor: MonitorRect) {
        self.doc.monitor = monitor;
        self.tiles
            .resize(monitor.physical_width(), monitor.physical_height());
    }

    pub fn set_board_mode(&mut self, mode: BoardMode) {
        if self.doc.mode != mode {
            self.doc.mode = mode;
            self.tiles.mark_all_dirty();
        }
    }

    pub fn set_zoom(&mut self, scale: f32, center_norm: (f32, f32)) {
        self.zoom_scale = scale.clamp(1.0, 8.0);
        self.zoom_center = (center_norm.0.clamp(0.0, 1.0), center_norm.1.clamp(0.0, 1.0));
        self.tiles.mark_all_dirty();
    }

    pub fn set_palm_config(&mut self, cfg: PalmRejectionConfig) {
        self.config.palm_rejection = cfg;
        self.palm.set_config(cfg);
    }

    pub fn take_dirty_tiles(&mut self) -> Vec<DirtyTile> {
        self.tiles.take_dirty_tiles()
    }

    pub fn has_dirty(&self) -> bool {
        self.tiles.has_dirty()
    }

    /// Processes a pointer event in normalized monitor coordinates `[0.0..1.0]`.
    pub fn handle_pointer(
        &mut self,
        source: PointerSource,
        button: PenButton,
        phase: PointerPhase,
        sample: PointSample,
    ) -> PointerResolution {
        if self.click_through {
            return PointerResolution::IgnoredClickThrough;
        }

        let is_active = !matches!(phase, PointerPhase::Up);
        let decision = self
            .palm
            .evaluate(source, button, is_active, sample.timestamp_us);
        let effective_tool = match decision {
            PalmDecision::RejectPalm => {
                self.stats.rejected_palm_events += 1;
                return PointerResolution::IgnoredPalm;
            }
            PalmDecision::AllowErase => ToolKind::EraserStroke,
            PalmDecision::AllowDraw => self.active_tool,
        };

        self.stats.accepted_events += 1;

        match effective_tool {
            ToolKind::Pen | ToolKind::Highlighter | ToolKind::Laser => {
                self.handle_freehand(effective_tool, phase, sample);
            }
            ToolKind::EraserStroke | ToolKind::EraserArea => {
                self.handle_eraser(effective_tool, phase, sample);
            }
            ToolKind::Line | ToolKind::Arrow | ToolKind::Rect | ToolKind::Ellipse => {
                self.handle_shape(effective_tool, phase, sample);
            }
            ToolKind::Spotlight => {
                match phase {
                    PointerPhase::Down | PointerPhase::Move => {
                        self.spotlight_pos = Some((sample.x, sample.y));
                    }
                    PointerPhase::Up => {
                        self.spotlight_pos = None;
                    }
                }
                self.tiles.mark_all_dirty();
            }
            ToolKind::TextBlock => {}
        }

        PointerResolution::Applied
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn handle_freehand(&mut self, tool: ToolKind, phase: PointerPhase, sample: PointSample) {
        let base_width_dip = match tool {
            ToolKind::Highlighter => self.config.highlighter_width_dip,
            ToolKind::Laser => self.config.base_pen_width_dip * 1.4,
            _ => self.config.base_pen_width_dip,
        };
        let color = match tool {
            ToolKind::Highlighter if self.active_color.a == 255 => ColorRgba {
                a: 0x88,
                ..self.active_color
            },
            ToolKind::Laser => ColorRgba::LASER_CRIMSON,
            _ => self.active_color,
        };
        let radius_px = (base_width_dip * 0.5 * self.doc.monitor.dpi_scale).max(2.0);

        match phase {
            PointerPhase::Down => {
                self.filter.reset();
                let (fx, fy) = self
                    .filter
                    .filter_point(sample.x, sample.y, sample.timestamp_us);
                let filtered = PointSample {
                    x: fx,
                    y: fy,
                    ..sample
                };
                let (px, py) = self.doc.monitor.normalized_to_physical(fx, fy);
                self.tiles.mark_segment_px(px, py, px, py, radius_px);

                let id = self.alloc_id();
                self.active_stroke = Some(Stroke {
                    id,
                    tool,
                    color,
                    base_width_dip,
                    points: vec![filtered],
                    fading: self.fading_ink_enabled || tool == ToolKind::Laser,
                    opacity: 1.0,
                    created_at_us: sample.timestamp_us,
                });
            }
            PointerPhase::Move => {
                if let Some(stroke) = self.active_stroke.as_mut() {
                    let (fx, fy) =
                        self.filter
                            .filter_point(sample.x, sample.y, sample.timestamp_us);
                    let filtered = PointSample {
                        x: fx,
                        y: fy,
                        ..sample
                    };
                    if let Some(prev) = stroke.points.last() {
                        let (x0, y0) = self.doc.monitor.normalized_to_physical(prev.x, prev.y);
                        let (x1, y1) = self.doc.monitor.normalized_to_physical(fx, fy);
                        self.tiles.mark_segment_px(x0, y0, x1, y1, radius_px);
                    }
                    stroke.points.push(filtered);
                }
            }
            PointerPhase::Up => {
                if let Some(mut stroke) = self.active_stroke.take() {
                    let (fx, fy) =
                        self.filter
                            .filter_point(sample.x, sample.y, sample.timestamp_us);
                    let filtered = PointSample {
                        x: fx,
                        y: fy,
                        ..sample
                    };
                    if let Some(prev) = stroke.points.last() {
                        let (x0, y0) = self.doc.monitor.normalized_to_physical(prev.x, prev.y);
                        let (x1, y1) = self.doc.monitor.normalized_to_physical(fx, fy);
                        self.tiles.mark_segment_px(x0, y0, x1, y1, radius_px);
                    }
                    stroke.points.push(filtered);
                    if !stroke.fading {
                        self.history.push(HistoryOp::AddStroke(stroke.clone()));
                    }
                    self.doc.strokes.push(stroke);
                }
            }
        }
    }

    fn handle_eraser(&mut self, tool: ToolKind, phase: PointerPhase, sample: PointSample) {
        if matches!(phase, PointerPhase::Up) {
            return;
        }
        let threshold_norm = match tool {
            ToolKind::EraserArea => 0.035_f32,
            _ => 0.02_f32,
        };
        let threshold_sq = threshold_norm * threshold_norm;
        let mut idx = 0;
        while idx < self.doc.strokes.len() {
            let hit = self.doc.strokes[idx].points.iter().any(|p| {
                let dx = p.x - sample.x;
                let dy = p.y - sample.y;
                dx * dx + dy * dy <= threshold_sq
            });
            if hit {
                let removed = self.doc.strokes.remove(idx);
                self.mark_stroke_dirty(&removed);
                self.history.push(HistoryOp::RemoveStroke {
                    index: idx,
                    stroke: removed,
                });
            } else {
                idx += 1;
            }
        }
    }

    fn handle_shape(&mut self, tool: ToolKind, phase: PointerPhase, sample: PointSample) {
        let kind = match tool {
            ToolKind::Line => ShapeKind::Line,
            ToolKind::Arrow => ShapeKind::Arrow,
            ToolKind::Rect => ShapeKind::Rect,
            ToolKind::Ellipse => ShapeKind::Ellipse,
            _ => return,
        };

        match phase {
            PointerPhase::Down => {
                self.active_shape_start = Some((sample.x, sample.y));
                let id = self.alloc_id();
                self.active_shape_preview = Some(ShapeItem {
                    id,
                    kind,
                    color: self.active_color,
                    width_dip: self.config.base_pen_width_dip,
                    start: (sample.x, sample.y),
                    end: (sample.x, sample.y),
                    filled: false,
                });
                self.tiles.mark_all_dirty();
            }
            PointerPhase::Move => {
                if let Some(preview) = self.active_shape_preview.as_mut() {
                    preview.end = (sample.x, sample.y);
                    self.tiles.mark_all_dirty();
                }
            }
            PointerPhase::Up => {
                self.active_shape_start = None;
                if let Some(mut shape) = self.active_shape_preview.take() {
                    shape.end = (sample.x, sample.y);
                    self.mark_shape_dirty(&shape);
                    self.history.push(HistoryOp::AddShape(shape.clone()));
                    self.doc.shapes.push(shape);
                }
            }
        }
    }

    pub fn add_text_block(&mut self, pos_norm: (f32, f32), font_size_dip: f32, markdown: String) {
        let id = self.alloc_id();
        let item = TextItem {
            id,
            color: self.active_color,
            pos: pos_norm,
            font_size_dip,
            markdown,
        };
        self.history.push(HistoryOp::AddText(item.clone()));
        self.doc.texts.push(item);
        self.tiles.mark_all_dirty();
    }

    /// Advances fading ink / laser fade. Returns `true` only if visual pixels changed (`0` repaints on idle).
    pub fn tick(&mut self, now_us: u64) -> bool {
        let lifetime_us = self.config.fading_lifetime_ms.saturating_mul(1_000).max(1);
        let mut changed = false;
        let mut i = 0;
        while i < self.doc.strokes.len() {
            if self.doc.strokes[i].fading {
                let age = now_us.saturating_sub(self.doc.strokes[i].created_at_us);
                if age >= lifetime_us {
                    let removed = self.doc.strokes.remove(i);
                    self.mark_stroke_dirty(&removed);
                    changed = true;
                    continue;
                } else {
                    let next_opacity = 1.0 - (age as f32 / lifetime_us as f32);
                    if (self.doc.strokes[i].opacity - next_opacity).abs() > 0.02 {
                        self.doc.strokes[i].opacity = next_opacity;
                        let s = self.doc.strokes[i].clone();
                        self.mark_stroke_dirty(&s);
                        changed = true;
                    }
                }
            }
            i += 1;
        }
        changed
    }

    pub fn clear(&mut self) {
        if self.doc.strokes.is_empty() && self.doc.shapes.is_empty() && self.doc.texts.is_empty() {
            return;
        }
        let op = HistoryOp::ClearBoard {
            strokes: std::mem::take(&mut self.doc.strokes),
            shapes: std::mem::take(&mut self.doc.shapes),
            texts: std::mem::take(&mut self.doc.texts),
        };
        self.history.push(op);
        self.tiles.mark_all_dirty();
    }

    pub fn undo(&mut self) -> bool {
        let Some(op) = self.history.pop_undo() else {
            return false;
        };
        match &op {
            HistoryOp::AddStroke(s) => {
                if let Some(pos) = self.doc.strokes.iter().position(|x| x.id == s.id) {
                    let removed = self.doc.strokes.remove(pos);
                    self.mark_stroke_dirty(&removed);
                }
            }
            HistoryOp::RemoveStroke { index, stroke } => {
                let idx = (*index).min(self.doc.strokes.len());
                self.doc.strokes.insert(idx, stroke.clone());
                self.mark_stroke_dirty(stroke);
            }
            HistoryOp::AddShape(sh) => {
                if let Some(pos) = self.doc.shapes.iter().position(|x| x.id == sh.id) {
                    self.doc.shapes.remove(pos);
                }
                self.tiles.mark_all_dirty();
            }
            HistoryOp::AddText(t) => {
                if let Some(pos) = self.doc.texts.iter().position(|x| x.id == t.id) {
                    self.doc.texts.remove(pos);
                }
                self.tiles.mark_all_dirty();
            }
            HistoryOp::ClearBoard {
                strokes,
                shapes,
                texts,
            } => {
                self.doc.strokes = strokes.clone();
                self.doc.shapes = shapes.clone();
                self.doc.texts = texts.clone();
                self.tiles.mark_all_dirty();
            }
        }
        self.history.push_redo(op);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(op) = self.history.pop_redo() else {
            return false;
        };
        match &op {
            HistoryOp::AddStroke(s) => {
                self.doc.strokes.push(s.clone());
                self.mark_stroke_dirty(s);
            }
            HistoryOp::RemoveStroke { index, .. } => {
                if *index < self.doc.strokes.len() {
                    let removed = self.doc.strokes.remove(*index);
                    self.mark_stroke_dirty(&removed);
                }
            }
            HistoryOp::AddShape(sh) => {
                self.doc.shapes.push(sh.clone());
                self.mark_shape_dirty(sh);
            }
            HistoryOp::AddText(t) => {
                self.doc.texts.push(t.clone());
                self.tiles.mark_all_dirty();
            }
            HistoryOp::ClearBoard { .. } => {
                self.doc.strokes.clear();
                self.doc.shapes.clear();
                self.doc.texts.clear();
                self.tiles.mark_all_dirty();
            }
        }
        self.history.push_undo_direct(op);
        true
    }

    fn mark_stroke_dirty(&mut self, stroke: &Stroke) {
        let r = (stroke.base_width_dip * 0.5 * self.doc.monitor.dpi_scale).max(4.0);
        if stroke.points.len() == 1 {
            let (px, py) = self
                .doc
                .monitor
                .normalized_to_physical(stroke.points[0].x, stroke.points[0].y);
            self.tiles.mark_segment_px(px, py, px, py, r);
            return;
        }
        for pair in stroke.points.windows(2) {
            let (x0, y0) = self
                .doc
                .monitor
                .normalized_to_physical(pair[0].x, pair[0].y);
            let (x1, y1) = self
                .doc
                .monitor
                .normalized_to_physical(pair[1].x, pair[1].y);
            self.tiles.mark_segment_px(x0, y0, x1, y1, r);
        }
    }

    fn mark_shape_dirty(&mut self, shape: &ShapeItem) {
        let r = (shape.width_dip * 2.0 * self.doc.monitor.dpi_scale).max(8.0);
        let (x0, y0) = self
            .doc
            .monitor
            .normalized_to_physical(shape.start.0, shape.start.1);
        let (x1, y1) = self
            .doc
            .monitor
            .normalized_to_physical(shape.end.0, shape.end.1);
        self.tiles.mark_segment_px(x0, y0, x1, y1, r);
    }

    pub fn save_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(&self.doc)
    }

    pub fn load_json(&mut self, raw: &str) -> Result<(), serde_json::Error> {
        let doc: BoardDocument = serde_json::from_str(raw)?;
        self.doc = doc;
        self.tiles.resize(
            self.doc.monitor.physical_width(),
            self.doc.monitor.physical_height(),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::MonitorId;

    #[test]
    fn engine_stroke_undo_redo_clear_and_idle_zero_repaints() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        assert!(engine.take_dirty_tiles().is_empty());

        // Touch rejected by strict palm rejection
        let res_touch = engine.handle_pointer(
            PointerSource::Touch,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000),
        );
        assert_eq!(res_touch, PointerResolution::IgnoredPalm);
        assert!(engine.take_dirty_tiles().is_empty());

        // Pen draws stroke
        assert_eq!(
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.1, 0.1, 0.5, 2_000),
            ),
            PointerResolution::Applied
        );
        assert_eq!(
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Up,
                PointSample::new(0.15, 0.15, 0.8, 10_000),
            ),
            PointerResolution::Applied
        );
        assert_eq!(engine.doc.strokes.len(), 1);
        assert!(!engine.take_dirty_tiles().is_empty());
        assert!(!engine.tick(20_000)); // Idle tick -> 0 repaints

        // Clear is fully reversible with Undo/Redo
        engine.clear();
        assert!(engine.doc.strokes.is_empty());
        assert!(engine.undo());
        assert_eq!(engine.doc.strokes.len(), 1);
        assert!(engine.redo());
        assert!(engine.doc.strokes.is_empty());
    }

    #[test]
    fn fading_laser_expires_cleanly() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        engine.active_tool = ToolKind::Laser;
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.5, 0.5, 0.6, 1_000_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.6, 0.6, 0.6, 1_010_000),
        );
        assert_eq!(engine.doc.strokes.len(), 1);
        assert!(engine.tick(2_000_000)); // partially faded
        assert_eq!(engine.doc.strokes.len(), 1);
        assert!(engine.tick(4_000_000)); // expired
        assert!(engine.doc.strokes.is_empty());
    }
}
