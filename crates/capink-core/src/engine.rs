use crate::config::AppConfig;
use crate::filter::OneEuroFilter2D;
use crate::history::{HistoryOp, HistoryStack};
use crate::model::{
    Aabb2D, ActiveTextSession, BoardDeck, BoardDocument, BoardMode, ColorRgba, FrozenFrame,
    GridStyle, MonitorRect, PointSample, ShapeItem, ShapeKind, StepBadgeItem, Stroke,
    StrokeStyleKind, TextItem, ToolKind,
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

#[derive(Debug, Clone)]
pub struct BoardPageState {
    pub doc: BoardDocument,
    pub history: HistoryStack,
    pub next_step_number: u32,
}

/// Pure-Rust stateful annotation engine unifying vector model, palm rejection,
/// One-Euro smoothing, incremental 256px dirty tiles, fading ink, multi-page decks,
/// interactive text/step badges, zoom, and undo/redo.
pub struct CapInkEngine {
    pub doc: BoardDocument,
    pub config: EngineConfig,
    pub active_tool: ToolKind,
    pub active_color: ColorRgba,
    pub click_through: bool,
    pub overlay_visible: bool,
    pub toolbar_excluded_from_capture: bool,
    pub fading_ink_enabled: bool,
    pub shape_filled: bool,
    pub stroke_style: StrokeStyleKind,
    pub next_step_number: u32,
    pub zoom_scale: f32,
    pub zoom_center: (f32, f32),
    pub spotlight_pos: Option<(f32, f32)>,
    pub frozen_frame: Option<FrozenFrame>,
    pub stats: PointerStats,
    next_id: u64,
    committed_revision: u64,
    fading_stroke_count: usize,
    smoothing_enabled: bool,
    shape_snap_angle_deg: f32,
    text_font_size_dip: f32,
    step_badge_radius_dip: f32,
    spotlight_radius_norm: f32,
    eraser_radius_norm: f32,
    on_battery: bool,
    filter: OneEuroFilter2D,
    palm: PalmRejectionState,
    tiles: TileGrid,
    quality: QualityController,
    history: HistoryStack,
    pages: Vec<BoardPageState>,
    active_page_index: usize,
    active_stroke: Option<Stroke>,
    active_shape_start: Option<(f32, f32)>,
    active_shape_preview: Option<ShapeItem>,
    active_text_session: Option<ActiveTextSession>,
}

impl CapInkEngine {
    pub fn new(monitor: MonitorRect, config: EngineConfig) -> Self {
        let tiles = TileGrid::new(monitor.physical_width(), monitor.physical_height());
        let palm = PalmRejectionState::new(config.palm_rejection);
        let quality = QualityController::new(config.quality_policy);
        let doc = BoardDocument::new(monitor);
        let placeholder = BoardPageState {
            doc: BoardDocument::new(monitor),
            history: HistoryStack::new(256),
            next_step_number: 1,
        };
        Self {
            doc,
            config,
            active_tool: ToolKind::Pen,
            active_color: ColorRgba::BLUE_ACCENT,
            click_through: false,
            overlay_visible: true,
            toolbar_excluded_from_capture: true,
            fading_ink_enabled: false,
            shape_filled: false,
            stroke_style: StrokeStyleKind::Solid,
            next_step_number: 1,
            zoom_scale: 1.0,
            zoom_center: (0.5, 0.5),
            spotlight_pos: None,
            frozen_frame: None,
            stats: PointerStats::default(),
            next_id: 1,
            committed_revision: 0,
            fading_stroke_count: 0,
            smoothing_enabled: true,
            shape_snap_angle_deg: 15.0,
            text_font_size_dip: 18.0,
            step_badge_radius_dip: 14.0,
            spotlight_radius_norm: 0.14,
            eraser_radius_norm: 0.02,
            on_battery: false,
            filter: OneEuroFilter2D::default(),
            palm,
            tiles,
            quality,
            history: HistoryStack::new(256),
            pages: vec![placeholder],
            active_page_index: 0,
            active_stroke: None,
            active_shape_start: None,
            active_shape_preview: None,
            active_text_session: None,
        }
    }

    pub fn active_stroke(&self) -> Option<&Stroke> {
        self.active_stroke.as_ref()
    }

    pub fn active_shape_preview(&self) -> Option<&ShapeItem> {
        self.active_shape_preview.as_ref()
    }

    pub fn active_text_session(&self) -> Option<&ActiveTextSession> {
        self.active_text_session.as_ref()
    }

    pub fn committed_revision(&self) -> u64 {
        self.committed_revision
    }

    pub fn has_active_animations(&self) -> bool {
        self.fading_stroke_count > 0
    }

    pub fn quality_tier(&self) -> QualityTier {
        self.quality.current_tier()
    }

    pub fn set_on_battery(&mut self, on_battery: bool) {
        self.on_battery = on_battery;
        self.quality.set_on_battery(on_battery);
        self.tiles.mark_all_dirty();
    }

    pub fn record_frame_time_us(&mut self, frame_time_us: u64) -> QualityTier {
        self.quality.record_frame_time_us(frame_time_us)
    }

    pub fn set_monitor(&mut self, monitor: MonitorRect) {
        self.doc.monitor = monitor;
        for page in &mut self.pages {
            page.doc.monitor = monitor;
        }
        self.tiles
            .resize(monitor.physical_width(), monitor.physical_height());
    }

    pub fn set_board_mode(&mut self, mode: BoardMode) {
        if self.doc.mode != mode {
            self.doc.mode = mode;
            self.committed_revision += 1;
            self.tiles.mark_all_dirty();
        }
    }

    pub fn set_grid_style(&mut self, grid: GridStyle) {
        if self.doc.grid != grid {
            self.doc.grid = grid;
            self.committed_revision += 1;
            self.tiles.mark_all_dirty();
        }
    }

    pub fn set_frozen_frame(&mut self, frame: Option<FrozenFrame>) {
        self.frozen_frame = frame;
        self.tiles.mark_all_dirty();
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

    pub fn set_pen_proximity(&mut self, in_proximity: bool, timestamp_us: u64) {
        self.palm.set_pen_proximity(in_proximity, timestamp_us);
    }

    pub fn reset_step_counter(&mut self) {
        self.next_step_number = 1;
    }

    pub fn apply_app_config(&mut self, cfg: &AppConfig) {
        let mut clean = cfg.clone();
        clean.sanitize();

        self.config.base_pen_width_dip = clean.tools.base_pen_width_dip;
        self.config.highlighter_width_dip = clean.tools.highlighter_width_dip;
        self.config.fading_lifetime_ms = clean.canvas.fading_ink.lifetime_ms;
        self.config.quality_policy = clean.performance.quality_policy;

        self.set_palm_config(clean.input.palm_rejection);
        self.quality = QualityController::new(clean.performance.quality_policy);
        self.quality.set_on_battery(self.on_battery);

        self.history.set_max_depth(clean.performance.max_undo_depth);
        for page in &mut self.pages {
            page.history.set_max_depth(clean.performance.max_undo_depth);
        }

        self.smoothing_enabled = clean.input.smoothing_enabled;
        self.filter = OneEuroFilter2D::new(
            clean.input.min_cutoff_hz,
            clean.input.beta,
            clean.input.d_cutoff_hz,
        );

        self.toolbar_excluded_from_capture = clean.toolbar.excluded_from_capture;
        self.fading_ink_enabled = clean.canvas.fading_ink.enabled;
        self.shape_filled = clean.tools.shape_filled_default;
        self.stroke_style = clean.tools.default_stroke_style;
        self.shape_snap_angle_deg = clean.tools.snap_angle_deg;
        self.text_font_size_dip = clean.tools.text_font_size_dip;
        self.step_badge_radius_dip = clean.tools.step_badge_radius_dip;
        self.spotlight_radius_norm = clean.canvas.spotlight.radius_norm;
        self.eraser_radius_norm = clean.tools.eraser_radius_norm;
        self.doc.grid = clean.canvas.grid_style;
        self.active_color = clean.palette.colors[clean.palette.active_index];

        self.tiles.mark_all_dirty();
    }

    pub fn mark_all_dirty(&mut self) {
        self.tiles.mark_all_dirty();
    }

    pub fn take_dirty_tiles(&mut self) -> Vec<DirtyTile> {
        self.tiles.take_dirty_tiles()
    }

    pub fn take_dirty_tiles_into(&mut self, out: &mut Vec<DirtyTile>) {
        self.tiles.take_dirty_tiles_into(out);
    }

    pub fn has_dirty(&self) -> bool {
        self.tiles.has_dirty()
    }

    // --- Multi-page deck management ---

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn active_page_index(&self) -> usize {
        self.active_page_index
    }

    pub fn add_page(&mut self) -> usize {
        let mut new_doc = BoardDocument::new(self.doc.monitor);
        new_doc.mode = self.doc.mode;
        new_doc.grid = self.doc.grid;
        let new_idx = self.pages.len();
        self.pages.push(BoardPageState {
            doc: new_doc,
            history: HistoryStack::new(256),
            next_step_number: 1,
        });
        let _ = self.switch_page(new_idx);
        new_idx
    }

    pub fn switch_page(&mut self, idx: usize) -> bool {
        if idx >= self.pages.len() {
            return false;
        }
        if idx == self.active_page_index {
            return true;
        }

        self.active_stroke = None;
        self.active_shape_start = None;
        self.active_shape_preview = None;
        self.active_text_session = None;

        let cur = self.active_page_index;
        std::mem::swap(&mut self.doc, &mut self.pages[cur].doc);
        std::mem::swap(&mut self.history, &mut self.pages[cur].history);
        std::mem::swap(
            &mut self.next_step_number,
            &mut self.pages[cur].next_step_number,
        );

        self.active_page_index = idx;
        std::mem::swap(&mut self.doc, &mut self.pages[idx].doc);
        std::mem::swap(&mut self.history, &mut self.pages[idx].history);
        std::mem::swap(
            &mut self.next_step_number,
            &mut self.pages[idx].next_step_number,
        );

        self.fading_stroke_count = self.doc.strokes.iter().filter(|s| s.fading).count();
        self.committed_revision += 1;
        self.tiles.mark_all_dirty();
        true
    }

    pub fn next_page(&mut self) -> bool {
        if self.active_page_index + 1 < self.pages.len() {
            self.switch_page(self.active_page_index + 1)
        } else {
            false
        }
    }

    pub fn prev_page(&mut self) -> bool {
        if self.active_page_index > 0 {
            self.switch_page(self.active_page_index - 1)
        } else {
            false
        }
    }

    pub fn export_deck_pages(&self) -> Vec<BoardDocument> {
        let mut out = Vec::with_capacity(self.pages.len());
        for (idx, page) in self.pages.iter().enumerate() {
            if idx == self.active_page_index {
                out.push(self.doc.clone());
            } else {
                out.push(page.doc.clone());
            }
        }
        out
    }

    pub fn export_deck(&self, title: impl Into<String>) -> BoardDeck {
        let mut deck = BoardDeck::new(title, self.export_deck_pages());
        deck.active_page_index = self.active_page_index;
        deck
    }

    // --- Pointer processing ---

    /// Processes a pointer event in normalized monitor coordinates `[0.0..1.0]`.
    pub fn handle_pointer(
        &mut self,
        source: PointerSource,
        button: PenButton,
        phase: PointerPhase,
        sample: PointSample,
    ) -> PointerResolution {
        self.handle_pointer_with_mods(source, button, phase, sample, false, false)
    }

    /// Processes a pointer event with keyboard modifier state (`shift_held` constrains shapes).
    pub fn handle_pointer_with_mods(
        &mut self,
        source: PointerSource,
        button: PenButton,
        phase: PointerPhase,
        sample: PointSample,
        shift_held: bool,
        _ctrl_held: bool,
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
                self.handle_shape(effective_tool, phase, sample, shift_held);
            }
            ToolKind::Spotlight => {
                self.handle_spotlight(phase, sample);
            }
            ToolKind::TextBlock => {
                if matches!(phase, PointerPhase::Down) {
                    self.begin_text_edit((sample.x, sample.y));
                }
            }
            ToolKind::StepBadge => {
                if matches!(phase, PointerPhase::Down) {
                    self.place_step_badge((sample.x, sample.y));
                }
            }
        }

        PointerResolution::Applied
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn filter_or_raw(&mut self, x: f32, y: f32, timestamp_us: u64) -> (f32, f32) {
        if self.smoothing_enabled {
            self.filter.filter_point(x, y, timestamp_us)
        } else {
            (x, y)
        }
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
        let pad_px = radius_px * 1.25 * if tool == ToolKind::Laser { 2.0 } else { 1.0 };

        match phase {
            PointerPhase::Down => {
                self.filter.reset();
                let (fx, fy) = self.filter_or_raw(sample.x, sample.y, sample.timestamp_us);
                let filtered = PointSample {
                    x: fx,
                    y: fy,
                    ..sample
                };
                let (px, py) = self.doc.monitor.normalized_to_physical(fx, fy);
                self.tiles.mark_segment_px(px, py, px, py, pad_px);

                let id = self.alloc_id();
                let mut points = Vec::with_capacity(64);
                points.push(filtered);
                let mut bounds = Aabb2D::EMPTY;
                bounds.expand_point(fx, fy);
                self.active_stroke = Some(Stroke {
                    id,
                    tool,
                    color,
                    base_width_dip,
                    points,
                    fading: self.fading_ink_enabled || tool == ToolKind::Laser,
                    opacity: 1.0,
                    created_at_us: sample.timestamp_us,
                    style: self.stroke_style,
                    bounds,
                    chunks: Vec::new(),
                });
            }
            PointerPhase::Move => {
                let (fx, fy) = self.filter_or_raw(sample.x, sample.y, sample.timestamp_us);
                if let Some(stroke) = self.active_stroke.as_mut() {
                    if let Some(prev) = stroke.points.last() {
                        let (x0, y0) = self.doc.monitor.normalized_to_physical(prev.x, prev.y);
                        let (x1, y1) = self.doc.monitor.normalized_to_physical(fx, fy);
                        let dx = x1 - x0;
                        let dy = y1 - y0;
                        // Sub-pixel decimation (< 0.35 px) avoids redundant dense vertices
                        if dx * dx + dy * dy < 0.35 * 0.35 {
                            return;
                        }
                        self.tiles.mark_segment_px(x0, y0, x1, y1, pad_px);
                    }
                    let filtered = PointSample {
                        x: fx,
                        y: fy,
                        ..sample
                    };
                    stroke.bounds.expand_point(fx, fy);
                    stroke.points.push(filtered);
                }
            }
            PointerPhase::Up => {
                let (fx, fy) = self.filter_or_raw(sample.x, sample.y, sample.timestamp_us);
                if let Some(mut stroke) = self.active_stroke.take() {
                    let filtered = PointSample {
                        x: fx,
                        y: fy,
                        ..sample
                    };
                    if let Some(prev) = stroke.points.last() {
                        let (x0, y0) = self.doc.monitor.normalized_to_physical(prev.x, prev.y);
                        let (x1, y1) = self.doc.monitor.normalized_to_physical(fx, fy);
                        self.tiles.mark_segment_px(x0, y0, x1, y1, pad_px);
                    }
                    stroke.points.push(filtered);
                    stroke.recompute_bounds();
                    if stroke.fading {
                        self.fading_stroke_count += 1;
                    } else {
                        self.history.push(HistoryOp::AddStroke(stroke.clone()));
                    }
                    self.doc.strokes.push(stroke);
                    self.committed_revision += 1;
                }
            }
        }
    }

    fn handle_eraser(&mut self, tool: ToolKind, phase: PointerPhase, sample: PointSample) {
        if matches!(phase, PointerPhase::Up) {
            return;
        }
        let threshold_norm = match tool {
            ToolKind::EraserArea => self.eraser_radius_norm.max(0.035),
            _ => self.eraser_radius_norm,
        };
        let threshold_sq = threshold_norm * threshold_norm;
        let mut erased_any = false;

        // 1. Strokes (AABB pre-check + point proximity)
        let mut idx = 0;
        while idx < self.doc.strokes.len() {
            let bounds_hit = !self.doc.strokes[idx].bounds.is_valid()
                || self.doc.strokes[idx]
                    .bounds
                    .contains_point(sample.x, sample.y, threshold_norm);
            let hit = bounds_hit
                && self.doc.strokes[idx].points.iter().any(|p| {
                    let dx = p.x - sample.x;
                    let dy = p.y - sample.y;
                    dx * dx + dy * dy <= threshold_sq
                });
            if hit {
                let removed = self.doc.strokes.remove(idx);
                if removed.fading {
                    self.fading_stroke_count = self.fading_stroke_count.saturating_sub(1);
                }
                mark_stroke_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                if !removed.fading {
                    self.history.push(HistoryOp::RemoveStroke {
                        index: idx,
                        stroke: removed,
                    });
                }
                erased_any = true;
            } else {
                idx += 1;
            }
        }

        // 2. Shapes
        let mut s_idx = 0;
        while s_idx < self.doc.shapes.len() {
            if shape_hits_point(&self.doc.shapes[s_idx], sample.x, sample.y, threshold_norm) {
                let removed = self.doc.shapes.remove(s_idx);
                mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                self.history.push(HistoryOp::RemoveShape {
                    index: s_idx,
                    shape: removed,
                });
                erased_any = true;
            } else {
                s_idx += 1;
            }
        }

        // 3. Text blocks
        let mut t_idx = 0;
        let w_dip = self.doc.monitor.width as f32;
        let h_dip = self.doc.monitor.height as f32;
        while t_idx < self.doc.texts.len() {
            let bounds = if self.doc.texts[t_idx].bounds.is_valid() {
                self.doc.texts[t_idx].bounds
            } else {
                TextItem::estimate_bounds(
                    self.doc.texts[t_idx].pos,
                    self.doc.texts[t_idx].font_size_dip,
                    &self.doc.texts[t_idx].markdown,
                    w_dip,
                    h_dip,
                )
            };
            if bounds.contains_point(sample.x, sample.y, threshold_norm) {
                let removed = self.doc.texts.remove(t_idx);
                mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                self.history.push(HistoryOp::RemoveText {
                    index: t_idx,
                    text: removed,
                });
                erased_any = true;
            } else {
                t_idx += 1;
            }
        }

        // 4. Step badges
        let mut b_idx = 0;
        let threshold_dip = threshold_norm * w_dip.min(h_dip);
        while b_idx < self.doc.steps.len() {
            let step = &self.doc.steps[b_idx];
            let dx_dip = (step.pos.0 - sample.x) * w_dip;
            let dy_dip = (step.pos.1 - sample.y) * h_dip;
            let hit_r = step.radius_dip + threshold_dip;
            if dx_dip * dx_dip + dy_dip * dy_dip <= hit_r * hit_r {
                let removed = self.doc.steps.remove(b_idx);
                mark_step_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                self.history.push(HistoryOp::RemoveStep {
                    index: b_idx,
                    step: removed,
                });
                erased_any = true;
            } else {
                b_idx += 1;
            }
        }

        if erased_any {
            self.committed_revision += 1;
        }
    }

    fn constrain_shape_end(
        &self,
        kind: ShapeKind,
        start: (f32, f32),
        raw_end: (f32, f32),
        shift_held: bool,
    ) -> (f32, f32) {
        if !shift_held {
            return raw_end;
        }
        let w = self.doc.monitor.width as f32;
        let h = self.doc.monitor.height as f32;
        let dx_dip = (raw_end.0 - start.0) * w;
        let dy_dip = (raw_end.1 - start.1) * h;

        match kind {
            ShapeKind::Line | ShapeKind::Arrow => {
                let len = (dx_dip * dx_dip + dy_dip * dy_dip).sqrt();
                if len <= 1e-4 {
                    return raw_end;
                }
                let snap_rad = self.shape_snap_angle_deg.max(1.0).to_radians();
                let angle = dy_dip.atan2(dx_dip);
                let snapped = (angle / snap_rad).round() * snap_rad;
                (
                    start.0 + (len * snapped.cos()) / w,
                    start.1 + (len * snapped.sin()) / h,
                )
            }
            ShapeKind::Rect | ShapeKind::Ellipse => {
                let side = dx_dip.abs().max(dy_dip.abs());
                let sx = if dx_dip >= 0.0 { 1.0 } else { -1.0 };
                let sy = if dy_dip >= 0.0 { 1.0 } else { -1.0 };
                (start.0 + (sx * side) / w, start.1 + (sy * side) / h)
            }
        }
    }

    fn handle_shape(
        &mut self,
        tool: ToolKind,
        phase: PointerPhase,
        sample: PointSample,
        shift_held: bool,
    ) {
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
                let mut shape = ShapeItem {
                    id,
                    kind,
                    color: self.active_color,
                    width_dip: self.config.base_pen_width_dip,
                    start: (sample.x, sample.y),
                    end: (sample.x, sample.y),
                    filled: self.shape_filled,
                    style: self.stroke_style,
                    bounds: Aabb2D::EMPTY,
                };
                shape.recompute_bounds();
                mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, &shape);
                self.active_shape_preview = Some(shape);
            }
            PointerPhase::Move => {
                if let Some(mut preview) = self.active_shape_preview.take() {
                    mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, &preview);
                    preview.end = self.constrain_shape_end(
                        preview.kind,
                        preview.start,
                        (sample.x, sample.y),
                        shift_held,
                    );
                    preview.recompute_bounds();
                    mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, &preview);
                    self.active_shape_preview = Some(preview);
                }
            }
            PointerPhase::Up => {
                self.active_shape_start = None;
                if let Some(mut shape) = self.active_shape_preview.take() {
                    mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, &shape);
                    shape.end = self.constrain_shape_end(
                        shape.kind,
                        shape.start,
                        (sample.x, sample.y),
                        shift_held,
                    );
                    shape.recompute_bounds();
                    mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, &shape);
                    self.history.push(HistoryOp::AddShape(shape.clone()));
                    self.doc.shapes.push(shape);
                    self.committed_revision += 1;
                }
            }
        }
    }

    fn handle_spotlight(&mut self, phase: PointerPhase, sample: PointSample) {
        let prev = self.spotlight_pos;
        match phase {
            PointerPhase::Down | PointerPhase::Move => {
                let next = (sample.x.clamp(0.0, 1.0), sample.y.clamp(0.0, 1.0));
                self.spotlight_pos = Some(next);
                match prev {
                    None => self.tiles.mark_all_dirty(),
                    Some(old) => {
                        self.mark_spotlight_dirty(old);
                        self.mark_spotlight_dirty(next);
                    }
                }
            }
            PointerPhase::Up => {
                self.spotlight_pos = None;
                if prev.is_some() {
                    self.tiles.mark_all_dirty();
                }
            }
        }
    }

    fn mark_spotlight_dirty(&mut self, center_norm: (f32, f32)) {
        let (cx, cy) = self
            .doc
            .monitor
            .normalized_to_physical(center_norm.0, center_norm.1);
        let max_dim_px = (self
            .doc
            .monitor
            .physical_width()
            .max(self.doc.monitor.physical_height())) as f32;
        let pad_px = (self.spotlight_radius_norm * max_dim_px) + 16.0;
        self.tiles.mark_rect_f32(cx, cy, cx, cy, pad_px);
    }

    fn place_step_badge(&mut self, pos_norm: (f32, f32)) {
        let id = self.alloc_id();
        let number = self.next_step_number;
        self.next_step_number = self.next_step_number.saturating_add(1);
        let item = StepBadgeItem {
            id,
            number,
            pos: (pos_norm.0.clamp(0.0, 1.0), pos_norm.1.clamp(0.0, 1.0)),
            color: self.active_color,
            radius_dip: self.step_badge_radius_dip,
        };
        mark_step_dirty_in(&self.doc.monitor, &mut self.tiles, &item);
        self.history.push(HistoryOp::AddStep(item.clone()));
        self.doc.steps.push(item);
        self.committed_revision += 1;
    }

    // --- Interactive text session ---

    pub fn begin_text_edit(&mut self, pos_norm: (f32, f32)) {
        if let Some(existing) = &self.active_text_session
            && !existing.buffer.trim().is_empty()
        {
            let _ = self.commit_text_edit();
        } else {
            self.cancel_text_edit();
        }
        let session = ActiveTextSession {
            pos: (pos_norm.0.clamp(0.0, 1.0), pos_norm.1.clamp(0.0, 1.0)),
            buffer: String::new(),
            font_size_dip: self.text_font_size_dip,
            color: self.active_color,
            cursor_char_idx: 0,
        };
        self.mark_text_session_dirty(&session);
        self.active_text_session = Some(session);
    }

    pub fn text_insert_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        let Some(mut session) = self.active_text_session.take() else {
            return;
        };
        self.mark_text_session_dirty(&session);
        let byte_idx = char_to_byte_idx(&session.buffer, session.cursor_char_idx);
        session.buffer.insert(byte_idx, ch);
        session.cursor_char_idx += 1;
        self.mark_text_session_dirty(&session);
        self.active_text_session = Some(session);
    }

    pub fn text_backspace(&mut self) {
        let Some(mut session) = self.active_text_session.take() else {
            return;
        };
        if session.cursor_char_idx > 0 {
            self.mark_text_session_dirty(&session);
            let remove_char_idx = session.cursor_char_idx - 1;
            let byte_idx = char_to_byte_idx(&session.buffer, remove_char_idx);
            if byte_idx < session.buffer.len() {
                session.buffer.remove(byte_idx);
                session.cursor_char_idx = remove_char_idx;
            }
            self.mark_text_session_dirty(&session);
        }
        self.active_text_session = Some(session);
    }

    pub fn text_newline(&mut self) {
        let Some(mut session) = self.active_text_session.take() else {
            return;
        };
        self.mark_text_session_dirty(&session);
        let byte_idx = char_to_byte_idx(&session.buffer, session.cursor_char_idx);
        session.buffer.insert(byte_idx, '\n');
        session.cursor_char_idx += 1;
        self.mark_text_session_dirty(&session);
        self.active_text_session = Some(session);
    }

    pub fn commit_text_edit(&mut self) -> bool {
        let Some(session) = self.active_text_session.take() else {
            return false;
        };
        self.mark_text_session_dirty(&session);
        if session.buffer.trim().is_empty() {
            return false;
        }
        let id = self.alloc_id();
        let mut item = TextItem {
            id,
            color: session.color,
            pos: session.pos,
            font_size_dip: session.font_size_dip,
            markdown: session.buffer,
            bounds: Aabb2D::EMPTY,
        };
        item.recompute_bounds(
            self.doc.monitor.width as f32,
            self.doc.monitor.height as f32,
        );
        mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, &item);
        self.history.push(HistoryOp::AddText(item.clone()));
        self.doc.texts.push(item);
        self.committed_revision += 1;
        true
    }

    pub fn cancel_text_edit(&mut self) {
        if let Some(session) = self.active_text_session.take() {
            self.mark_text_session_dirty(&session);
        }
    }

    fn mark_text_session_dirty(&mut self, session: &ActiveTextSession) {
        let bounds = TextItem::estimate_bounds(
            session.pos,
            session.font_size_dip,
            &session.buffer,
            self.doc.monitor.width as f32,
            self.doc.monitor.height as f32,
        );
        mark_aabb_dirty_in(&self.doc.monitor, &mut self.tiles, bounds, 8.0);
    }

    pub fn add_text_block(&mut self, pos_norm: (f32, f32), font_size_dip: f32, markdown: String) {
        let id = self.alloc_id();
        let mut item = TextItem {
            id,
            color: self.active_color,
            pos: pos_norm,
            font_size_dip,
            markdown,
            bounds: Aabb2D::EMPTY,
        };
        item.recompute_bounds(
            self.doc.monitor.width as f32,
            self.doc.monitor.height as f32,
        );
        mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, &item);
        self.history.push(HistoryOp::AddText(item.clone()));
        self.doc.texts.push(item);
        self.committed_revision += 1;
    }

    /// Advances fading ink / laser fade. Returns `true` only if visual pixels changed (`0` repaints on idle).
    pub fn tick(&mut self, now_us: u64) -> bool {
        if self.fading_stroke_count == 0 {
            return false;
        }
        let lifetime_us = self.config.fading_lifetime_ms.saturating_mul(1_000).max(1);
        let mut changed = false;
        let mut i = 0;
        while i < self.doc.strokes.len() {
            if self.doc.strokes[i].fading {
                let age = now_us.saturating_sub(self.doc.strokes[i].created_at_us);
                if age >= lifetime_us {
                    let removed = self.doc.strokes.remove(i);
                    self.fading_stroke_count = self.fading_stroke_count.saturating_sub(1);
                    mark_stroke_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                    changed = true;
                    continue;
                } else {
                    let next_opacity = 1.0 - (age as f32 / lifetime_us as f32);
                    if (self.doc.strokes[i].opacity - next_opacity).abs() > 0.02 {
                        self.doc.strokes[i].opacity = next_opacity;
                        mark_stroke_dirty_in(
                            &self.doc.monitor,
                            &mut self.tiles,
                            &self.doc.strokes[i],
                        );
                        changed = true;
                    }
                }
            }
            i += 1;
        }
        changed
    }

    pub fn clear(&mut self) {
        if self.doc.strokes.is_empty()
            && self.doc.shapes.is_empty()
            && self.doc.texts.is_empty()
            && self.doc.steps.is_empty()
        {
            return;
        }
        let op = HistoryOp::ClearBoard {
            strokes: std::mem::take(&mut self.doc.strokes),
            shapes: std::mem::take(&mut self.doc.shapes),
            texts: std::mem::take(&mut self.doc.texts),
            steps: std::mem::take(&mut self.doc.steps),
        };
        self.fading_stroke_count = 0;
        self.history.push(op);
        self.committed_revision += 1;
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
                    if removed.fading {
                        self.fading_stroke_count = self.fading_stroke_count.saturating_sub(1);
                    }
                    mark_stroke_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                }
            }
            HistoryOp::RemoveStroke { index, stroke } => {
                let idx = (*index).min(self.doc.strokes.len());
                if stroke.fading {
                    self.fading_stroke_count += 1;
                }
                self.doc.strokes.insert(idx, stroke.clone());
                mark_stroke_dirty_in(&self.doc.monitor, &mut self.tiles, stroke);
            }
            HistoryOp::AddShape(sh) => {
                if let Some(pos) = self.doc.shapes.iter().position(|x| x.id == sh.id) {
                    let removed = self.doc.shapes.remove(pos);
                    mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                }
            }
            HistoryOp::RemoveShape { index, shape } => {
                let idx = (*index).min(self.doc.shapes.len());
                self.doc.shapes.insert(idx, shape.clone());
                mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, shape);
            }
            HistoryOp::AddText(t) => {
                if let Some(pos) = self.doc.texts.iter().position(|x| x.id == t.id) {
                    let removed = self.doc.texts.remove(pos);
                    mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                }
            }
            HistoryOp::RemoveText { index, text } => {
                let idx = (*index).min(self.doc.texts.len());
                self.doc.texts.insert(idx, text.clone());
                mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, text);
            }
            HistoryOp::AddStep(st) => {
                if let Some(pos) = self.doc.steps.iter().position(|x| x.id == st.id) {
                    let removed = self.doc.steps.remove(pos);
                    mark_step_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                }
            }
            HistoryOp::RemoveStep { index, step } => {
                let idx = (*index).min(self.doc.steps.len());
                self.doc.steps.insert(idx, step.clone());
                mark_step_dirty_in(&self.doc.monitor, &mut self.tiles, step);
            }
            HistoryOp::ClearBoard {
                strokes,
                shapes,
                texts,
                steps,
            } => {
                self.doc.strokes = strokes.clone();
                self.doc.shapes = shapes.clone();
                self.doc.texts = texts.clone();
                self.doc.steps = steps.clone();
                self.fading_stroke_count = self.doc.strokes.iter().filter(|s| s.fading).count();
                self.tiles.mark_all_dirty();
            }
        }
        self.history.push_redo(op);
        self.committed_revision += 1;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(op) = self.history.pop_redo() else {
            return false;
        };
        match &op {
            HistoryOp::AddStroke(s) => {
                if s.fading {
                    self.fading_stroke_count += 1;
                }
                self.doc.strokes.push(s.clone());
                mark_stroke_dirty_in(&self.doc.monitor, &mut self.tiles, s);
            }
            HistoryOp::RemoveStroke { index, .. } => {
                if *index < self.doc.strokes.len() {
                    let removed = self.doc.strokes.remove(*index);
                    if removed.fading {
                        self.fading_stroke_count = self.fading_stroke_count.saturating_sub(1);
                    }
                    mark_stroke_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                }
            }
            HistoryOp::AddShape(sh) => {
                self.doc.shapes.push(sh.clone());
                mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, sh);
            }
            HistoryOp::RemoveShape { index, .. } => {
                if *index < self.doc.shapes.len() {
                    let removed = self.doc.shapes.remove(*index);
                    mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                }
            }
            HistoryOp::AddText(t) => {
                self.doc.texts.push(t.clone());
                mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, t);
            }
            HistoryOp::RemoveText { index, .. } => {
                if *index < self.doc.texts.len() {
                    let removed = self.doc.texts.remove(*index);
                    mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                }
            }
            HistoryOp::AddStep(st) => {
                self.doc.steps.push(st.clone());
                mark_step_dirty_in(&self.doc.monitor, &mut self.tiles, st);
            }
            HistoryOp::RemoveStep { index, .. } => {
                if *index < self.doc.steps.len() {
                    let removed = self.doc.steps.remove(*index);
                    mark_step_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                }
            }
            HistoryOp::ClearBoard { .. } => {
                self.doc.strokes.clear();
                self.doc.shapes.clear();
                self.doc.texts.clear();
                self.doc.steps.clear();
                self.fading_stroke_count = 0;
                self.tiles.mark_all_dirty();
            }
        }
        self.history.push_undo_direct(op);
        self.committed_revision += 1;
        true
    }

    pub fn save_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(&self.doc)
    }

    pub fn load_json(&mut self, raw: &str) -> Result<(), serde_json::Error> {
        let mut doc: BoardDocument = serde_json::from_str(raw)?;
        doc.recompute_all_bounds();

        let max_stroke_id = doc.strokes.iter().map(|s| s.id).max().unwrap_or(0);
        let max_shape_id = doc.shapes.iter().map(|s| s.id).max().unwrap_or(0);
        let max_text_id = doc.texts.iter().map(|t| t.id).max().unwrap_or(0);
        let max_step_id = doc.steps.iter().map(|s| s.id).max().unwrap_or(0);
        let max_id = max_stroke_id
            .max(max_shape_id)
            .max(max_text_id)
            .max(max_step_id);
        self.next_id = self.next_id.max(max_id.saturating_add(1));

        self.next_step_number = doc
            .steps
            .iter()
            .map(|s| s.number)
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        self.fading_stroke_count = doc.strokes.iter().filter(|s| s.fading).count();

        self.doc = doc;
        self.active_stroke = None;
        self.active_shape_start = None;
        self.active_shape_preview = None;
        self.active_text_session = None;
        self.committed_revision += 1;
        self.tiles.resize(
            self.doc.monitor.physical_width(),
            self.doc.monitor.physical_height(),
        );
        Ok(())
    }
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(byte_idx, _)| byte_idx)
        .unwrap_or(s.len())
}

fn mark_aabb_dirty_in(monitor: &MonitorRect, tiles: &mut TileGrid, bounds: Aabb2D, pad_px: f32) {
    if !bounds.is_valid() {
        return;
    }
    let (x0, y0) = monitor.normalized_to_physical(bounds.min_x, bounds.min_y);
    let (x1, y1) = monitor.normalized_to_physical(bounds.max_x, bounds.max_y);
    tiles.mark_rect_f32(x0, y0, x1, y1, pad_px);
}

fn mark_stroke_dirty_in(monitor: &MonitorRect, tiles: &mut TileGrid, stroke: &Stroke) {
    let base_r = (stroke.base_width_dip * 0.5 * monitor.dpi_scale).max(4.0);
    let pad_px = base_r
        * 1.25
        * if stroke.tool == ToolKind::Laser {
            2.0
        } else {
            1.0
        };
    if stroke.points.len() == 1 {
        let (px, py) = monitor.normalized_to_physical(stroke.points[0].x, stroke.points[0].y);
        tiles.mark_segment_px(px, py, px, py, pad_px);
        return;
    }
    for pair in stroke.points.windows(2) {
        let (x0, y0) = monitor.normalized_to_physical(pair[0].x, pair[0].y);
        let (x1, y1) = monitor.normalized_to_physical(pair[1].x, pair[1].y);
        tiles.mark_segment_px(x0, y0, x1, y1, pad_px);
    }
}

fn mark_shape_dirty_in(monitor: &MonitorRect, tiles: &mut TileGrid, shape: &ShapeItem) {
    let arrow_pad = if shape.kind == ShapeKind::Arrow {
        (shape.width_dip * 3.5).max(12.0) * monitor.dpi_scale
    } else {
        0.0
    };
    let r = (shape.width_dip * 2.0 * monitor.dpi_scale).max(8.0) + arrow_pad;
    let (x0, y0) = monitor.normalized_to_physical(shape.start.0, shape.start.1);
    let (x1, y1) = monitor.normalized_to_physical(shape.end.0, shape.end.1);
    tiles.mark_rect_f32(x0, y0, x1, y1, r);
}

fn mark_text_dirty_in(monitor: &MonitorRect, tiles: &mut TileGrid, text: &TextItem) {
    let bounds = if text.bounds.is_valid() {
        text.bounds
    } else {
        TextItem::estimate_bounds(
            text.pos,
            text.font_size_dip,
            &text.markdown,
            monitor.width as f32,
            monitor.height as f32,
        )
    };
    mark_aabb_dirty_in(monitor, tiles, bounds, 8.0 * monitor.dpi_scale);
}

fn mark_step_dirty_in(monitor: &MonitorRect, tiles: &mut TileGrid, step: &StepBadgeItem) {
    let (px, py) = monitor.normalized_to_physical(step.pos.0, step.pos.1);
    let r_px = (step.radius_dip * monitor.dpi_scale).max(6.0) + 4.0;
    tiles.mark_rect_f32(px, py, px, py, r_px);
}

fn point_to_segment_dist_sq(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let abx = bx - ax;
    let aby = by - ay;
    let len_sq = abx * abx + aby * aby;
    if len_sq <= 1e-10 {
        let dx = px - ax;
        let dy = py - ay;
        return dx * dx + dy * dy;
    }
    let t = (((px - ax) * abx + (py - ay) * aby) / len_sq).clamp(0.0, 1.0);
    let cx = ax + t * abx;
    let cy = ay + t * aby;
    let dx = px - cx;
    let dy = py - cy;
    dx * dx + dy * dy
}

fn shape_hits_point(shape: &ShapeItem, px: f32, py: f32, threshold_norm: f32) -> bool {
    let bounds = if shape.bounds.is_valid() {
        shape.bounds
    } else {
        Aabb2D::from_points(shape.start.0, shape.start.1, shape.end.0, shape.end.1)
    };
    if !bounds.contains_point(px, py, threshold_norm) {
        return false;
    }
    let thr_sq = threshold_norm * threshold_norm;
    match shape.kind {
        ShapeKind::Line | ShapeKind::Arrow => {
            point_to_segment_dist_sq(
                px,
                py,
                shape.start.0,
                shape.start.1,
                shape.end.0,
                shape.end.1,
            ) <= thr_sq
        }
        ShapeKind::Rect => {
            if shape.filled {
                return true;
            }
            let min_x = shape.start.0.min(shape.end.0);
            let max_x = shape.start.0.max(shape.end.0);
            let min_y = shape.start.1.min(shape.end.1);
            let max_y = shape.start.1.max(shape.end.1);
            point_to_segment_dist_sq(px, py, min_x, min_y, max_x, min_y) <= thr_sq
                || point_to_segment_dist_sq(px, py, max_x, min_y, max_x, max_y) <= thr_sq
                || point_to_segment_dist_sq(px, py, max_x, max_y, min_x, max_y) <= thr_sq
                || point_to_segment_dist_sq(px, py, min_x, max_y, min_x, min_y) <= thr_sq
        }
        ShapeKind::Ellipse => {
            let cx = (shape.start.0 + shape.end.0) * 0.5;
            let cy = (shape.start.1 + shape.end.1) * 0.5;
            let rx = ((shape.end.0 - shape.start.0).abs() * 0.5).max(1e-4);
            let ry = ((shape.end.1 - shape.start.1).abs() * 0.5).max(1e-4);
            let nx = (px - cx) / rx;
            let ny = (py - cy) / ry;
            let dist = (nx * nx + ny * ny).sqrt();
            let tol = threshold_norm / rx.min(ry);
            if shape.filled {
                dist <= 1.0 + tol
            } else {
                (dist - 1.0).abs() <= tol
            }
        }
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
        assert!(engine.doc.strokes[0].bounds.is_valid());
        assert!(!engine.take_dirty_tiles().is_empty());
        assert!(!engine.has_active_animations());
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
        assert!(engine.has_active_animations());
        assert!(engine.tick(2_000_000)); // partially faded
        assert_eq!(engine.doc.strokes.len(), 1);
        assert!(engine.tick(4_000_000)); // expired
        assert!(engine.doc.strokes.is_empty());
        assert!(!engine.has_active_animations());
    }

    #[test]
    fn multi_page_deck_isolated_history_and_state() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        assert_eq!(engine.page_count(), 1);
        assert_eq!(engine.active_page_index(), 0);

        engine.active_tool = ToolKind::StepBadge;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000),
        );
        assert_eq!(engine.doc.steps.len(), 1);
        assert_eq!(engine.doc.steps[0].number, 1);

        let p1 = engine.add_page();
        assert_eq!(p1, 1);
        assert_eq!(engine.page_count(), 2);
        assert!(engine.doc.steps.is_empty());
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.4, 0.4, 0.5, 2_000),
        );
        assert_eq!(engine.doc.steps[0].number, 1);

        assert!(engine.prev_page());
        assert_eq!(engine.active_page_index(), 0);
        assert_eq!(engine.doc.steps.len(), 1);
        assert!(engine.next_page());
        assert_eq!(engine.active_page_index(), 1);

        let pages = engine.export_deck_pages();
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].steps.len(), 1);
        assert_eq!(pages[1].steps.len(), 1);
    }

    #[test]
    fn interactive_text_session_and_shift_constrained_shapes() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1000, 1000, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        engine.begin_text_edit((0.2, 0.3));
        engine.text_insert_char('H');
        engine.text_insert_char('i');
        engine.text_insert_char('!');
        engine.text_backspace();
        engine.text_newline();
        engine.text_insert_char('2');
        assert_eq!(
            engine.active_text_session().unwrap().buffer,
            "Hi\n2".to_owned()
        );
        assert!(engine.commit_text_edit());
        assert!(engine.active_text_session().is_none());
        assert_eq!(engine.doc.texts.len(), 1);
        assert!(engine.doc.texts[0].bounds.is_valid());

        // Shift-constrained Rect becomes a square
        engine.active_tool = ToolKind::Rect;
        engine.shape_filled = true;
        engine.handle_pointer_with_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.5, 10_000),
            true,
            false,
        );
        engine.handle_pointer_with_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.4, 0.2, 0.5, 20_000),
            true,
            false,
        );
        let rect = &engine.doc.shapes[0];
        assert!(rect.filled);
        assert!(
            ((rect.end.0 - rect.start.0).abs() - (rect.end.1 - rect.start.1).abs()).abs() < 1e-4
        );

        // Eraser removes shape, text, and step badges with undo/redo
        engine.active_tool = ToolKind::EraserStroke;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.25, 0.25, 0.5, 30_000),
        );
        assert!(engine.doc.shapes.is_empty());
        assert!(engine.undo());
        assert_eq!(engine.doc.shapes.len(), 1);
    }

    #[test]
    fn load_json_updates_next_id_and_bounds_and_decimation() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.5, 1_000),
        );
        // Move by 0.01 px -> decimated
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.100001, 0.100001, 0.5, 2_000),
        );
        assert_eq!(engine.active_stroke().unwrap().points.len(), 1);
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.2, 0.2, 0.5, 3_000),
        );

        let rev_before = engine.committed_revision();
        let mut doc = engine.doc.clone();
        doc.strokes[0].id = 42;
        let json = serde_json::to_string(&doc).unwrap();
        engine.load_json(&json).unwrap();
        assert!(engine.committed_revision() > rev_before);
        assert!(engine.doc.strokes[0].bounds.is_valid());

        // Next stroke must get id >= 43
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.3, 0.3, 0.5, 4_000),
        );
        assert_eq!(engine.active_stroke().unwrap().id, 43);
    }

    #[test]
    fn apply_app_config_proximity_frozen_frame_and_erase_text_step() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        let mut cfg = AppConfig::default();
        cfg.tools.shape_filled_default = true;
        cfg.tools.default_stroke_style = StrokeStyleKind::Dashed;
        cfg.canvas.grid_style = GridStyle::Ruled;
        cfg.canvas.fading_ink.enabled = true;
        cfg.input.palm_rejection.strict_stylus_only = false;
        cfg.input.palm_rejection.post_lift_guard_ms = 200;
        engine.apply_app_config(&cfg);

        assert!(engine.shape_filled);
        assert_eq!(engine.stroke_style, StrokeStyleKind::Dashed);
        assert_eq!(engine.doc.grid, GridStyle::Ruled);
        assert!(engine.fading_ink_enabled);

        engine.set_pen_proximity(true, 10_000);
        assert_eq!(
            engine.handle_pointer(
                PointerSource::Touch,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.5, 0.5, 0.5, 20_000),
            ),
            PointerResolution::IgnoredPalm
        );
        engine.set_pen_proximity(false, 20_000);

        engine.set_frozen_frame(Some(FrozenFrame {
            width: 2,
            height: 2,
            rgba: vec![255; 16],
        }));
        assert!(engine.frozen_frame.is_some());

        // Add text + step badge, then erase both and undo/redo
        engine.add_text_block((0.2, 0.2), 16.0, "Hello".into());
        engine.active_tool = ToolKind::StepBadge;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.7, 0.7, 0.5, 300_000),
        );
        engine.reset_step_counter();
        assert_eq!(engine.next_step_number, 1);

        engine.active_tool = ToolKind::EraserArea;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.21, 0.21, 0.5, 310_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.7, 0.7, 0.5, 320_000),
        );
        assert!(engine.doc.texts.is_empty());
        assert!(engine.doc.steps.is_empty());
        assert!(engine.undo());
        assert_eq!(engine.doc.steps.len(), 1);
        assert!(engine.undo());
        assert_eq!(engine.doc.texts.len(), 1);
        assert!(engine.redo());
        assert!(engine.doc.texts.is_empty());

        engine.mark_all_dirty();
        assert!(engine.has_dirty());
    }
}
