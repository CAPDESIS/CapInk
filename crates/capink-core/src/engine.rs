use crate::config::{
    AppConfig, CameraBubbleConfig, CameraFilter, CameraRingLight, CameraShape,
    CursorHighlightConfig, CursorHighlightShape, KeyCastConfig, KeyCastPosition, KeyCastStyle,
};
use crate::filter::OneEuroFilter2D;
use crate::history::{HistoryOp, HistoryStack};
use crate::model::{
    Aabb2D, ActiveTextSession, BoardDeck, BoardDocument, BoardMode, CHUNK_SIZE, ColorRgba,
    FrozenFrame, GridStyle, MonitorRect, PRESET_FONT_FAMILIES, PointSample, SegmentChunk,
    ShapeItem, ShapeKind, StepBadgeItem, Stroke, StrokeStyleKind, TextItem, ToolKind,
    default_text_font_family, hsv_to_rgba, sanitize_font_family,
};
use crate::palm::{
    PalmDecision, PalmRejectionConfig, PalmRejectionState, PenButton, PointerSource,
};
use crate::quality::{QualityController, QualityPolicy, QualityTier};
use crate::tiles::{DirtyTile, TileGrid};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Maximum number of pages allowed in a single `CapInkEngine` deck.
pub const MAX_PAGES: usize = 256;
/// Default click-ripple animation duration in microseconds.
pub const RIPPLE_DURATION_US: u64 = 380_000;
/// Default transient action HUD display duration in microseconds.
pub const ACTION_HUD_DURATION_US: u64 = 1_400_000;

/// Built-in presentation/break countdown timer overlay state (ZoomIt parity + progress HUD).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresenterTimer {
    /// Whether the presenter timer HUD is visible.
    pub visible: bool,
    /// Whether the countdown is actively ticking.
    pub running: bool,
    /// Configured initial duration in seconds.
    pub duration_secs: u32,
    /// Remaining countdown time in milliseconds.
    pub remaining_ms: u64,
    /// Monotonic timestamp in microseconds of the last timer tick.
    pub last_tick_us: u64,
    /// Normalized `(x, y)` screen anchor position for the timer HUD.
    pub position: (f32, f32),
}

impl Default for PresenterTimer {
    fn default() -> Self {
        Self {
            visible: false,
            running: false,
            duration_secs: 300,
            remaining_ms: 300_000,
            last_tick_us: 0,
            position: (0.86, 0.08),
        }
    }
}

/// Visual click ripple animation slot (Presentify / Cursor Pro parity, fixed-size zero-alloc).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClickRipple {
    /// Normalized horizontal ripple center coordinate.
    pub x: f32,
    /// Normalized vertical ripple center coordinate.
    pub y: f32,
    /// RGBA tint color of the ripple ring.
    pub color: ColorRgba,
    /// Start timestamp in microseconds.
    pub started_us: u64,
    /// Total animation duration in microseconds.
    pub duration_us: u64,
}

/// Ephemeral on-screen badge showing CapInk tool/command feedback (zero keylogging).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ActionHudState {
    /// Currently displayed transient status label, if any.
    pub label: Option<&'static str>,
    /// Expiration timestamp in microseconds for [`Self::label`].
    pub expires_at_us: u64,
}

/// KeyScreen-style on-screen keycap pill entry rendered transiently by the overlay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyCapEntry {
    /// Formatted keystroke chord string (e.g., `Ctrl+S`).
    pub keys: String,
    /// Optional human-readable action name for the chord.
    pub label: String,
    /// First display timestamp in microseconds.
    pub started_us: u64,
    /// Expiration timestamp in microseconds.
    pub expires_at_us: u64,
    /// Number of consecutive times this chord was repeated.
    pub repeat_count: u16,
}

/// Rolling multi-pill queue of active keycap overlays (`max_visible <= 4`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct KeyCastHudState {
    /// Ordered ring of active KeyCast entries.
    pub entries: Vec<KeyCapEntry>,
}

/// Lifecycle phase of an incoming pointer event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerPhase {
    /// Pointer pressed down.
    Down,
    /// Pointer moved while down or hovering.
    Move,
    /// Pointer released.
    Up,
}

/// Outcome returned after routing a pointer event through the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerResolution {
    /// Suppressed by palm-rejection heuristics.
    IgnoredPalm,
    /// Ignored because click-through mode is active.
    IgnoredClickThrough,
    /// Accepted and applied to the active tool state.
    Applied,
}

/// Counters summarizing pointer acceptance and palm rejections.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PointerStats {
    /// Total pointer events accepted by the engine.
    pub accepted_events: u64,
    /// Total pointer events rejected as palm contact.
    pub rejected_palm_events: u64,
}

/// Runtime parameters governing tool sizing, ink lifetime, palm rejection, and quality.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineConfig {
    /// Default pen stroke width in device-independent pixels.
    pub base_pen_width_dip: f32,
    /// Default highlighter stroke width in device-independent pixels.
    pub highlighter_width_dip: f32,
    /// Lifetime of fading ink strokes in milliseconds.
    pub fading_lifetime_ms: u64,
    /// Palm-rejection configuration.
    pub palm_rejection: PalmRejectionConfig,
    /// Adaptive frame quality policy.
    pub quality_policy: QualityPolicy,
    /// User-configured software-renderer worker cap from
    /// `performance.max_worker_threads` (0 = hardware recommendation).
    /// Carried on the engine so live software-render paths (headless
    /// snapshot PNG) can honour it, not only smoke/bench (#138).
    #[serde(default)]
    pub max_worker_threads: usize,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            base_pen_width_dip: 4.0,
            highlighter_width_dip: 18.0,
            fading_lifetime_ms: 2_200,
            palm_rejection: PalmRejectionConfig::default(),
            quality_policy: QualityPolicy::default(),
            max_worker_threads: 0,
        }
    }
}

/// Saved state for a single annotation page inside a multi-page deck.
#[derive(Debug, Clone)]
pub struct BoardPageState {
    /// Committed vector document for the page.
    pub doc: BoardDocument,
    /// Undo/redo history stack scoped to this page.
    pub history: HistoryStack,
    /// Next sequential step-badge number for this page.
    pub next_step_number: u32,
}

/// Pure-Rust stateful annotation engine unifying vector model, palm rejection,
/// One-Euro smoothing, incremental 256px dirty tiles, fading ink, multi-page decks,
/// interactive text/step badges, zoom, and undo/redo.
pub struct CapInkEngine {
    /// Active page vector document.
    pub doc: BoardDocument,
    /// Active engine configuration.
    pub config: EngineConfig,
    /// Currently selected drawing or presenter tool.
    pub active_tool: ToolKind,
    /// Currently selected ink color.
    pub active_color: ColorRgba,
    /// Whether pointer events pass through the overlay to underlying apps.
    pub click_through: bool,
    /// Whether the annotation overlay is visible.
    pub overlay_visible: bool,
    /// Whether the toolbar window is excluded from screen capture.
    pub toolbar_excluded_from_capture: bool,
    /// Whether new strokes fade out automatically.
    pub fading_ink_enabled: bool,
    /// Whether newly created shapes are filled.
    pub shape_filled: bool,
    /// Stroke dash style for new ink and shapes.
    pub stroke_style: StrokeStyleKind,
    /// Whether pen strokes cycle through rainbow hues.
    pub rainbow_ink: bool,
    /// Current hue angle in degrees for rainbow ink.
    pub rainbow_hue_deg: f32,
    /// Whether the magnification loupe is active.
    pub loupe_enabled: bool,
    /// Current loupe zoom factor.
    pub loupe_scale: f32,
    /// Current loupe aperture radius in device-independent pixels.
    pub loupe_radius_dip: f32,
    /// Normalized `(x, y)` center position of the loupe.
    pub loupe_pos: (f32, f32),
    /// Whether mouse click ripples are enabled.
    pub click_ripples_enabled: bool,
    /// Whether the presenter status HUD is enabled.
    pub presenter_hud_enabled: bool,
    /// Whether the spotlight follows the cursor automatically.
    pub spotlight_follow_cursor: bool,
    /// Whether sessions auto-save to disk.
    pub auto_save_sessions: bool,
    /// Custom opaque board background color.
    pub custom_board_color: ColorRgba,
    /// Cursor highlight halo settings.
    pub cursor_highlight: CursorHighlightConfig,
    /// Current normalized `(x, y)` position of the cursor halo, if visible.
    pub cursor_highlight_pos: Option<(f32, f32)>,
    /// On-screen KeyCast display settings.
    pub keycast_config: KeyCastConfig,
    /// Active KeyCast HUD state.
    pub keycast_hud: KeyCastHudState,
    /// Whether reduced-motion behavior is active.
    pub reduced_motion: bool,
    /// Webcam presenter bubble configuration.
    pub camera_config: CameraBubbleConfig,
    /// Whether the webcam bubble is currently active.
    pub camera_bubble_active: bool,
    /// Presenter countdown timer state.
    pub timer: PresenterTimer,
    /// Transient action status HUD state.
    pub action_hud: ActionHudState,
    ripples: [Option<ClickRipple>; 8],
    ripple_cursor: usize,
    active_ripple_count: u8,
    last_seen_us: u64,
    /// Next sequential number assigned to step-badge annotations on the active page.
    pub next_step_number: u32,
    /// Current viewport zoom scale factor.
    pub zoom_scale: f32,
    /// Normalized `(x, y)` viewport zoom center.
    pub zoom_center: (f32, f32),
    /// Normalized `(x, y)` spotlight aperture center, if active.
    pub spotlight_pos: Option<(f32, f32)>,
    /// Currently frozen screen frame snapshot, if active.
    pub frozen_frame: Option<FrozenFrame>,
    /// Cumulative pointer acceptance and palm-rejection counters.
    pub stats: PointerStats,
    next_id: u64,
    committed_revision: u64,
    append_only_revision: u64,
    frozen_frame_generation: u64,
    fading_stroke_count: usize,
    fading_item_count: usize,
    smoothing_enabled: bool,
    pressure_gamma: f32,
    pressure_min_width_ratio: f32,
    tilt_shading_strength: f32,
    eraser_tip_enabled: bool,
    laser_width_dip: f32,
    shape_width_dip: f32,
    highlighter_opacity: f32,
    per_tool_widths: BTreeMap<ToolKind, f32>,
    per_tool_opacities: BTreeMap<ToolKind, f32>,
    shape_snap_angle_deg: f32,
    text_font_size_dip: f32,
    text_font_family: String,
    text_bold: bool,
    text_italic: bool,
    text_background_pill: bool,
    step_badge_radius_dip: f32,
    spotlight_radius_norm: f32,
    spotlight_dim_opacity: f32,
    eraser_radius_norm: f32,
    on_battery: bool,
    filter: OneEuroFilter2D,
    palm: PalmRejectionState,
    tiles: TileGrid,
    quality: QualityController,
    history: HistoryStack,
    max_undo_depth: usize,
    pages: Vec<BoardPageState>,
    active_page_index: usize,
    /// Ids of the strokes, shapes and badges that some exported file holds. These never change
    /// once committed.
    exported_ids: Vec<u64>,
    /// Texts as some exported file holds them. An edit keeps the id, so the content counts.
    exported_texts: Vec<TextItem>,
    active_stroke: Option<Stroke>,
    active_shape_start: Option<(f32, f32)>,
    active_shape_preview: Option<ShapeItem>,
    active_text_session: Option<ActiveTextSession>,
}

impl CapInkEngine {
    /// Creates a new engine instance targeting `monitor` with `config`.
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
            rainbow_ink: false,
            rainbow_hue_deg: 210.0,
            loupe_enabled: false,
            loupe_scale: 2.5,
            loupe_radius_dip: 110.0,
            loupe_pos: (0.5, 0.5),
            click_ripples_enabled: false,
            presenter_hud_enabled: true,
            spotlight_follow_cursor: false,
            auto_save_sessions: false,
            custom_board_color: ColorRgba::new(22, 48, 38, 255),
            cursor_highlight: CursorHighlightConfig::default(),
            cursor_highlight_pos: None,
            keycast_config: KeyCastConfig::default(),
            keycast_hud: KeyCastHudState::default(),
            reduced_motion: false,
            camera_config: CameraBubbleConfig::default(),
            camera_bubble_active: false,
            timer: PresenterTimer::default(),
            action_hud: ActionHudState::default(),
            ripples: [None; 8],
            ripple_cursor: 0,
            active_ripple_count: 0,
            last_seen_us: 0,
            next_step_number: 1,
            zoom_scale: 1.0,
            zoom_center: (0.5, 0.5),
            spotlight_pos: None,
            frozen_frame: None,
            stats: PointerStats::default(),
            next_id: 1,
            committed_revision: 0,
            append_only_revision: 0,
            frozen_frame_generation: 0,
            fading_stroke_count: 0,
            fading_item_count: 0,
            smoothing_enabled: true,
            pressure_gamma: 1.0,
            pressure_min_width_ratio: 0.25,
            tilt_shading_strength: 0.25,
            eraser_tip_enabled: true,
            laser_width_dip: 5.6,
            shape_width_dip: 4.0,
            highlighter_opacity: 0.533,
            per_tool_widths: BTreeMap::new(),
            per_tool_opacities: BTreeMap::new(),
            shape_snap_angle_deg: 15.0,
            text_font_size_dip: 18.0,
            text_font_family: default_text_font_family(),
            text_bold: false,
            text_italic: false,
            text_background_pill: false,
            step_badge_radius_dip: 14.0,
            spotlight_radius_norm: 0.14,
            spotlight_dim_opacity: 150.0 / 255.0,
            eraser_radius_norm: 0.02,
            on_battery: false,
            filter: OneEuroFilter2D::default(),
            palm,
            tiles,
            quality,
            history: HistoryStack::new(256),
            max_undo_depth: 256,
            pages: vec![placeholder],
            active_page_index: 0,
            exported_ids: Vec::new(),
            exported_texts: Vec::new(),
            active_stroke: None,
            active_shape_start: None,
            active_shape_preview: None,
            active_text_session: None,
        }
    }

    /// Returns the in-progress stroke while drawing, if any.
    pub fn active_stroke(&self) -> Option<&Stroke> {
        self.active_stroke.as_ref()
    }

    /// Returns the in-progress shape preview while dragging, if any.
    pub fn active_shape_preview(&self) -> Option<&ShapeItem> {
        self.active_shape_preview.as_ref()
    }

    /// Returns the active inline text-editing session, if any.
    pub fn active_text_session(&self) -> Option<&ActiveTextSession> {
        self.active_text_session.as_ref()
    }

    /// Monotonic counter incremented whenever committed document state changes.
    pub fn committed_revision(&self) -> u64 {
        self.committed_revision
    }

    /// Monotonic counter incremented only for append-only ink commits.
    pub fn append_only_revision(&self) -> u64 {
        self.append_only_revision
    }

    /// Returns the laser pointer trail width in device-independent pixels.
    #[inline]
    pub fn laser_width_dip(&self) -> f32 {
        self.laser_width_dip
    }

    /// Sets and clamps the laser pointer trail width in device-independent pixels.
    pub fn set_laser_width_dip(&mut self, width_dip: f32) {
        if width_dip.is_finite() {
            self.laser_width_dip = width_dip.clamp(0.5, 64.0);
        }
    }

    /// Returns the default shape outline width in device-independent pixels.
    #[inline]
    pub fn shape_width_dip(&self) -> f32 {
        self.shape_width_dip
    }

    /// Sets and clamps the default shape outline width in device-independent pixels.
    pub fn set_shape_width_dip(&mut self, width_dip: f32) {
        if width_dip.is_finite() {
            self.shape_width_dip = width_dip.clamp(0.5, 64.0);
        }
    }

    /// Returns the normalized eraser radius.
    #[inline]
    pub fn eraser_radius_norm(&self) -> f32 {
        self.eraser_radius_norm
    }

    /// Sets and clamps the normalized eraser radius.
    pub fn set_eraser_radius_norm(&mut self, radius_norm: f32) {
        if radius_norm.is_finite() {
            self.eraser_radius_norm = radius_norm.clamp(0.002, 0.2);
        }
    }

    /// Returns the text annotation font size in device-independent pixels.
    #[inline]
    pub fn text_font_size_dip(&self) -> f32 {
        self.text_font_size_dip
    }

    /// Sets and clamps the text annotation font size in device-independent pixels.
    pub fn set_text_font_size_dip(&mut self, size_dip: f32) {
        if size_dip.is_finite() {
            let clamped = size_dip.clamp(8.0, 128.0);
            self.text_font_size_dip = clamped;
            if let Some(mut session) = self.active_text_session.take() {
                self.mark_text_session_dirty(&session);
                session.font_size_dip = clamped;
                self.mark_text_session_dirty(&session);
                self.active_text_session = Some(session);
            }
        }
    }

    /// Sets the active ink color and updates the dirty region when needed.
    pub fn set_active_color(&mut self, color: ColorRgba) {
        self.active_color = color;
        if let Some(mut session) = self.active_text_session.take() {
            session.color = color;
            self.mark_text_session_dirty(&session);
            self.active_text_session = Some(session);
        }
    }

    /// Returns the sanitized font family name used for new text annotations.
    #[inline]
    pub fn text_font_family(&self) -> &str {
        &self.text_font_family
    }

    /// Sanitizes and sets the font family name for text annotations.
    pub fn set_text_font_family(&mut self, family: &str) {
        let clean = sanitize_font_family(family);
        self.text_font_family = clean.clone();
        if let Some(mut session) = self.active_text_session.take() {
            self.mark_text_session_dirty(&session);
            session.font_family = clean;
            self.mark_text_session_dirty(&session);
            self.active_text_session = Some(session);
        }
    }

    /// Cycles through the preset text font families and returns the newly selected name.
    pub fn cycle_text_font(&mut self) -> &'static str {
        let pos = PRESET_FONT_FAMILIES
            .iter()
            .position(|f| f.eq_ignore_ascii_case(&self.text_font_family))
            .map(|idx| (idx + 1) % PRESET_FONT_FAMILIES.len())
            .unwrap_or(0);
        let next = PRESET_FONT_FAMILIES[pos];
        self.set_text_font_family(next);
        next
    }

    /// Returns whether new text annotations are bold by default.
    #[inline]
    pub fn text_bold(&self) -> bool {
        self.text_bold
    }

    /// Sets whether new text annotations are bold by default.
    pub fn set_text_bold(&mut self, bold: bool) {
        self.text_bold = bold;
        if let Some(mut session) = self.active_text_session.take() {
            session.bold = bold;
            self.mark_text_session_dirty(&session);
            self.active_text_session = Some(session);
        }
    }

    /// Toggles bold text style and returns the updated state.
    pub fn toggle_text_bold(&mut self) -> bool {
        let next = !self.text_bold;
        self.set_text_bold(next);
        next
    }

    /// Returns whether new text annotations are italic by default.
    #[inline]
    pub fn text_italic(&self) -> bool {
        self.text_italic
    }

    /// Sets whether new text annotations are italic by default.
    pub fn set_text_italic(&mut self, italic: bool) {
        self.text_italic = italic;
        if let Some(mut session) = self.active_text_session.take() {
            session.italic = italic;
            self.mark_text_session_dirty(&session);
            self.active_text_session = Some(session);
        }
    }

    /// Toggles italic text style and returns the updated state.
    pub fn toggle_text_italic(&mut self) -> bool {
        let next = !self.text_italic;
        self.set_text_italic(next);
        next
    }

    /// Returns whether new text annotations draw a background pill.
    #[inline]
    pub fn text_background_pill(&self) -> bool {
        self.text_background_pill
    }

    /// Sets whether new text annotations draw a background pill.
    pub fn set_text_background_pill(&mut self, enabled: bool) {
        self.text_background_pill = enabled;
        if let Some(mut session) = self.active_text_session.take() {
            session.background_pill = enabled;
            self.mark_text_session_dirty(&session);
            self.active_text_session = Some(session);
        }
    }

    /// Toggles the text background pill and returns the updated state.
    pub fn toggle_text_background_pill(&mut self) -> bool {
        let next = !self.text_background_pill;
        self.set_text_background_pill(next);
        next
    }

    /// Returns the step-badge radius in device-independent pixels.
    #[inline]
    pub fn step_badge_radius_dip(&self) -> f32 {
        self.step_badge_radius_dip
    }

    /// Sets and clamps the step-badge radius in device-independent pixels.
    pub fn set_step_badge_radius_dip(&mut self, radius_dip: f32) {
        if radius_dip.is_finite() {
            self.step_badge_radius_dip = radius_dip.clamp(6.0, 64.0);
        }
    }

    /// Returns any explicit width override configured for `tool`.
    pub fn get_tool_width_dip(&self, tool: ToolKind) -> Option<f32> {
        self.per_tool_widths.get(&tool).copied()
    }

    /// Returns the map of explicit per-tool width overrides.
    #[inline]
    pub fn per_tool_widths(&self) -> &BTreeMap<ToolKind, f32> {
        &self.per_tool_widths
    }

    /// Sets and clamps an explicit width override for `tool`.
    pub fn set_tool_width_dip(&mut self, tool: ToolKind, width_dip: f32) {
        if width_dip.is_finite() {
            let clamped = match tool {
                ToolKind::Pen
                | ToolKind::Laser
                | ToolKind::Line
                | ToolKind::Arrow
                | ToolKind::Rect
                | ToolKind::Ellipse => width_dip.clamp(0.5, 64.0),
                ToolKind::Highlighter => width_dip.clamp(2.0, 128.0),
                ToolKind::Redact => width_dip.clamp(6.0, 48.0),
                ToolKind::TextBlock => width_dip.clamp(8.0, 128.0),
                ToolKind::StepBadge => width_dip.clamp(6.0, 64.0),
                ToolKind::EraserStroke | ToolKind::EraserArea | ToolKind::Spotlight => {
                    width_dip.clamp(0.5, 128.0)
                }
            };
            self.per_tool_widths.insert(tool, clamped);
        }
    }

    /// Sets explicit stroke/shape/annotation width in DIPs for `tool`, updating both
    /// underlying tool defaults and `per_tool_widths` consistently.
    /// Returns `false` if `width_dip` is non-finite or `tool` uses normalized radius rather than DIP width.
    pub fn apply_explicit_tool_width_dip(&mut self, tool: ToolKind, width_dip: f32) -> bool {
        if !width_dip.is_finite() {
            return false;
        }
        match tool {
            ToolKind::Pen => {
                let clamped = width_dip.clamp(0.5, 64.0);
                self.config.base_pen_width_dip = clamped;
                self.per_tool_widths.insert(tool, clamped);
                true
            }
            ToolKind::Highlighter => {
                let clamped = width_dip.clamp(2.0, 128.0);
                self.config.highlighter_width_dip = clamped;
                self.per_tool_widths.insert(tool, clamped);
                true
            }
            ToolKind::Laser => {
                let clamped = width_dip.clamp(0.5, 64.0);
                self.set_laser_width_dip(clamped);
                self.per_tool_widths.insert(tool, clamped);
                true
            }
            ToolKind::Line | ToolKind::Arrow | ToolKind::Rect | ToolKind::Ellipse => {
                let clamped = width_dip.clamp(0.5, 64.0);
                self.set_shape_width_dip(clamped);
                self.per_tool_widths.insert(tool, clamped);
                true
            }
            ToolKind::Redact => {
                let clamped = width_dip.clamp(6.0, 48.0);
                self.per_tool_widths.insert(tool, clamped);
                true
            }
            ToolKind::TextBlock => {
                let clamped = width_dip.clamp(8.0, 128.0);
                self.set_text_font_size_dip(clamped);
                self.per_tool_widths.insert(tool, clamped);
                true
            }
            ToolKind::StepBadge => {
                let clamped = width_dip.clamp(6.0, 64.0);
                self.set_step_badge_radius_dip(clamped);
                self.per_tool_widths.insert(tool, clamped);
                true
            }
            ToolKind::EraserStroke | ToolKind::EraserArea | ToolKind::Spotlight => false,
        }
    }

    /// Selects a preset pen width by index and returns the resulting width in DIPs.
    pub fn set_pen_width_preset(&mut self, idx: u8) -> f32 {
        const PRESETS: [f32; 5] = [2.0, 4.0, 8.0, 14.0, 24.0];
        let w = PRESETS[usize::from(idx).min(PRESETS.len() - 1)];
        self.config.base_pen_width_dip = w;
        if self.per_tool_widths.contains_key(&ToolKind::Pen) {
            self.per_tool_widths.insert(ToolKind::Pen, w);
        }
        w
    }

    /// Returns the effective stroke width in DIPs for the currently active tool.
    pub fn active_tool_width_dip(&self) -> f32 {
        let tool = self.active_tool;
        if let Some(ov) = self.per_tool_widths.get(&tool).copied() {
            return ov;
        }
        match tool {
            ToolKind::Highlighter => self.config.highlighter_width_dip,
            ToolKind::Laser => self.laser_width_dip,
            ToolKind::Line | ToolKind::Arrow | ToolKind::Rect | ToolKind::Ellipse => {
                self.shape_width_dip
            }
            ToolKind::Redact => 12.0,
            ToolKind::TextBlock => self.text_font_size_dip,
            ToolKind::StepBadge => self.step_badge_radius_dip,
            ToolKind::EraserStroke | ToolKind::EraserArea => self.eraser_radius_norm * 500.0,
            ToolKind::Spotlight => self.spotlight_radius_norm * 100.0,
            ToolKind::Pen => self.config.base_pen_width_dip,
        }
    }

    /// Cycles through preset stroke widths for the active tool and returns the new width.
    pub fn cycle_stroke_width_preset(&mut self) -> f32 {
        const PEN_PRESETS: [f32; 5] = [2.0, 4.0, 8.0, 14.0, 24.0];
        const HIGHLIGHTER_PRESETS: [f32; 5] = [8.0, 14.0, 20.0, 28.0, 40.0];
        const REDACT_PRESETS: [f32; 5] = [8.0, 12.0, 18.0, 26.0, 36.0];
        let tool = self.active_tool;
        let presets = match tool {
            ToolKind::Highlighter => &HIGHLIGHTER_PRESETS,
            ToolKind::Redact => &REDACT_PRESETS,
            _ => &PEN_PRESETS,
        };
        let cur = self.active_tool_width_dip();
        let next = presets
            .iter()
            .copied()
            .find(|&p| p > cur + 0.25)
            .unwrap_or(presets[0]);
        match tool {
            ToolKind::Highlighter => {
                self.config.highlighter_width_dip = next;
                if self.per_tool_widths.contains_key(&tool) {
                    self.per_tool_widths.insert(tool, next);
                }
            }
            ToolKind::Laser => {
                self.set_laser_width_dip(next);
                if self.per_tool_widths.contains_key(&tool) {
                    self.per_tool_widths.insert(tool, next);
                }
            }
            ToolKind::Line | ToolKind::Arrow | ToolKind::Rect | ToolKind::Ellipse => {
                self.set_shape_width_dip(next);
                if self.per_tool_widths.contains_key(&tool) {
                    self.per_tool_widths.insert(tool, next);
                }
            }
            ToolKind::Redact => {
                self.per_tool_widths.insert(ToolKind::Redact, next);
            }
            ToolKind::Spotlight => {
                const SPOT_PRESETS: [f32; 4] = [0.08, 0.14, 0.22, 0.34];
                let spot_cur = self.spotlight_radius_norm;
                let spot_next = SPOT_PRESETS
                    .iter()
                    .copied()
                    .find(|&p| p > spot_cur + 0.01)
                    .unwrap_or(SPOT_PRESETS[0]);
                self.set_spotlight_radius_norm(spot_next);
                return spot_next;
            }
            ToolKind::TextBlock => {
                const TEXT_PRESETS: [f32; 5] = [14.0, 18.0, 24.0, 34.0, 48.0];
                let text_next = TEXT_PRESETS
                    .iter()
                    .copied()
                    .find(|&p| p > cur + 0.5)
                    .unwrap_or(TEXT_PRESETS[0]);
                self.set_text_font_size_dip(text_next);
                if self.per_tool_widths.contains_key(&tool) {
                    self.per_tool_widths.insert(tool, text_next);
                }
                return text_next;
            }
            ToolKind::StepBadge => {
                const BADGE_PRESETS: [f32; 5] = [10.0, 14.0, 18.0, 24.0, 32.0];
                let badge_next = BADGE_PRESETS
                    .iter()
                    .copied()
                    .find(|&p| p > cur + 0.5)
                    .unwrap_or(BADGE_PRESETS[0]);
                self.set_step_badge_radius_dip(badge_next);
                if self.per_tool_widths.contains_key(&tool) {
                    self.per_tool_widths.insert(tool, badge_next);
                }
                return badge_next;
            }
            ToolKind::EraserStroke | ToolKind::EraserArea => {
                const ERASER_PRESETS: [f32; 4] = [0.01, 0.02, 0.04, 0.08];
                let eraser_cur = self.eraser_radius_norm;
                let eraser_next = ERASER_PRESETS
                    .iter()
                    .copied()
                    .find(|&p| p > eraser_cur + 0.002)
                    .unwrap_or(ERASER_PRESETS[0]);
                self.set_eraser_radius_norm(eraser_next);
                return eraser_next;
            }
            ToolKind::Pen => {
                self.config.base_pen_width_dip = next;
                if self.per_tool_widths.contains_key(&ToolKind::Pen) {
                    self.per_tool_widths.insert(ToolKind::Pen, next);
                }
            }
        }
        next
    }

    /// Returns whether any transient animations (fading ink, laser, ripples, HUD) are active.
    pub fn has_active_animations(&self) -> bool {
        self.fading_stroke_count > 0
            || self.fading_item_count > 0
            || (self.timer.visible && self.timer.running && self.timer.remaining_ms > 0)
            || self.active_ripple_count > 0
            || self.action_hud.label.is_some()
            || !self.keycast_hud.entries.is_empty()
    }

    /// Returns whether the active page contains any committed or in-progress annotations.
    #[inline]
    pub fn has_any_annotations(&self) -> bool {
        !self.doc.strokes.is_empty()
            || !self.doc.shapes.is_empty()
            || !self.doc.texts.is_empty()
            || !self.doc.steps.is_empty()
    }

    #[inline]
    fn recount_fading(&mut self) {
        self.fading_stroke_count = self.doc.strokes.iter().filter(|s| s.fading).count();
        self.fading_item_count = self.doc.shapes.iter().filter(|s| s.fading).count()
            + self.doc.texts.iter().filter(|t| t.fading).count()
            + self.doc.steps.iter().filter(|b| b.fading).count();
    }

    /// Records that the items of `doc` are now in an exported file.
    pub fn mark_exported(&mut self, doc: &BoardDocument) {
        for (id, _) in fixed_ids(doc) {
            if !self.exported_ids.contains(&id) {
                self.exported_ids.push(id);
            }
        }
        for text in &doc.texts {
            if !self.is_exported_text(text) {
                self.exported_texts.push(text.clone());
            }
        }
    }

    fn is_exported_text(&self, text: &TextItem) -> bool {
        self.exported_texts.iter().any(|held| same_text(held, text))
    }

    /// Returns whether closing now would lose work: an annotation on any page, or text still
    /// being typed, that no exported file holds. Fading ink disappears by itself and does not count.
    pub fn has_unexported_annotations(&self) -> bool {
        let typing = self.active_text_session.as_ref();
        typing.is_some_and(|t| !t.buffer.trim().is_empty())
            || self.pages.iter().enumerate().any(|(idx, page)| {
                let doc = if idx == self.active_page_index {
                    &self.doc
                } else {
                    &page.doc
                };
                fixed_ids(doc).any(|(id, fading)| !fading && !self.exported_ids.contains(&id))
                    || doc
                        .texts
                        .iter()
                        .any(|t| !t.fading && !self.is_exported_text(t))
            })
    }

    /// Returns whether any click ripples are currently active.
    #[inline]
    pub const fn has_active_ripples(&self) -> bool {
        self.active_ripple_count > 0
    }

    /// Returns whether the magnification loupe is enabled.
    #[inline]
    pub fn loupe_enabled(&self) -> bool {
        self.loupe_enabled
    }

    /// Returns the timestamp in microseconds of the most recent pointer event.
    #[inline]
    pub const fn last_seen_us(&self) -> u64 {
        self.last_seen_us
    }

    /// Toggles the screen magnification loupe on or off.
    pub fn toggle_loupe(&mut self) {
        self.loupe_enabled = !self.loupe_enabled;
        if !self.loupe_enabled
            && self.doc.mode != BoardMode::FrozenScreen
            && self.zoom_scale <= 1.05
        {
            self.set_frozen_frame(None);
        } else {
            self.tiles.mark_all_dirty();
        }
    }

    /// Moves the loupe aperture to normalized screen coordinates `(nx, ny)`.
    pub fn set_loupe_pos(&mut self, nx: f32, ny: f32) {
        if !nx.is_finite() || !ny.is_finite() {
            return;
        }
        let next = (nx.clamp(0.0, 1.0), ny.clamp(0.0, 1.0));
        if (next.0 - self.loupe_pos.0).abs() > 1e-4 || (next.1 - self.loupe_pos.1).abs() > 1e-4 {
            let old = self.loupe_pos;
            self.loupe_pos = next;
            if self.loupe_enabled {
                self.mark_loupe_dirty(old);
                self.mark_loupe_dirty(next);
            }
        }
    }

    fn mark_loupe_dirty(&mut self, center_norm: (f32, f32)) {
        let (cx, cy) = self
            .doc
            .monitor
            .normalized_to_physical(center_norm.0, center_norm.1);
        let r_px =
            (self.loupe_radius_dip * self.doc.monitor.dpi_scale.max(1.0)).clamp(36.0, 260.0) + 16.0;
        self.tiles.mark_rect_f32(cx, cy, cx, cy, r_px);
    }

    /// Toggles rainbow ink hue cycling on or off.
    pub fn toggle_rainbow_ink(&mut self) {
        self.rainbow_ink = !self.rainbow_ink;
    }

    fn next_ink_color(&mut self, base: ColorRgba) -> ColorRgba {
        if self.rainbow_ink {
            let out = hsv_to_rgba(self.rainbow_hue_deg, base.a);
            self.rainbow_hue_deg = (self.rainbow_hue_deg + 36.0) % 360.0;
            out
        } else {
            base
        }
    }

    /// Returns the normalized bounding box of the presenter timer HUD.
    pub fn timer_hud_aabb(&self) -> Aabb2D {
        let cx = self.timer.position.0.clamp(0.08, 0.92);
        let cy = self.timer.position.1.clamp(0.06, 0.94);
        Aabb2D::from_points(cx - 0.09, cy - 0.055, cx + 0.09, cy + 0.055)
    }

    /// Toggles the presenter timer using the current monotonic timestamp.
    pub fn toggle_timer_now(&mut self) {
        self.toggle_timer(0);
    }

    /// Toggles the presenter timer at `now_us`.
    pub fn toggle_timer(&mut self, now_us: u64) {
        if !self.timer.visible {
            self.timer.visible = true;
            if self.timer.remaining_ms == 0 {
                self.timer.remaining_ms = u64::from(self.timer.duration_secs) * 1_000;
            }
            self.timer.running = true;
            self.timer.last_tick_us = now_us;
        } else {
            self.timer.visible = false;
            self.timer.running = false;
        }
        self.mark_norm_aabb_dirty(self.timer_hud_aabb(), 12.0);
    }

    /// Pauses or resumes the presenter timer at `now_us`.
    pub fn timer_pause_resume(&mut self, now_us: u64) {
        if !self.timer.visible {
            self.timer.visible = true;
        }
        self.timer.running = !self.timer.running;
        self.timer.last_tick_us = now_us;
        self.mark_norm_aabb_dirty(self.timer_hud_aabb(), 12.0);
    }

    /// Adjusts the timer duration by `delta_secs` seconds, clamped to valid bounds.
    pub fn timer_adjust_secs(&mut self, delta_secs: i32) {
        let cur_secs = (self.timer.remaining_ms.div_ceil(1_000)) as i64;
        let next_secs = (cur_secs + i64::from(delta_secs)).clamp(10, 5_999) as u32;
        self.timer.duration_secs = next_secs;
        self.timer.remaining_ms = u64::from(next_secs) * 1_000;
        self.timer.visible = true;
        self.mark_norm_aabb_dirty(self.timer_hud_aabb(), 12.0);
    }

    /// Resets the presenter timer to its configured initial duration.
    pub fn timer_reset(&mut self) {
        self.timer.remaining_ms = u64::from(self.timer.duration_secs.clamp(10, 5_999)) * 1_000;
        self.timer.running = true;
        self.timer.visible = true;
        self.timer.last_tick_us = 0;
        self.mark_norm_aabb_dirty(self.timer_hud_aabb(), 12.0);
    }

    /// Spawns a click-ripple animation at normalized `(nx, ny)` for `button`.
    pub fn emit_click_ripple(&mut self, nx: f32, ny: f32, button: PenButton, now_us: u64) {
        if !self.click_ripples_enabled || !nx.is_finite() || !ny.is_finite() {
            return;
        }
        self.last_seen_us = self.last_seen_us.max(now_us);
        let color = match button {
            PenButton::Primary => self.active_color,
            PenButton::Barrel => ColorRgba::AMBER,
            PenButton::EraserTip => ColorRgba::CORAL_RED,
        };
        let ripple = ClickRipple {
            x: nx.clamp(0.0, 1.0),
            y: ny.clamp(0.0, 1.0),
            color,
            started_us: now_us,
            duration_us: RIPPLE_DURATION_US,
        };
        let slot = &mut self.ripples[self.ripple_cursor % 8];
        if slot.is_none() {
            self.active_ripple_count = self.active_ripple_count.saturating_add(1);
        }
        *slot = Some(ripple);
        self.ripple_cursor = (self.ripple_cursor + 1) % 8;
        self.mark_ripple_dirty(&ripple);
    }

    /// Returns the fixed-size backing array of click-ripple slots.
    pub fn click_ripples(&self) -> &[Option<ClickRipple>; 8] {
        &self.ripples
    }

    /// Iterates over click ripples still active at `now_us`.
    pub fn active_click_ripples(&self, now_us: u64) -> impl Iterator<Item = &ClickRipple> {
        self.ripples
            .iter()
            .flatten()
            .filter(move |r| now_us.saturating_sub(r.started_us) < r.duration_us)
    }

    fn mark_ripple_dirty(&mut self, r: &ClickRipple) {
        let (cx, cy) = self.doc.monitor.normalized_to_physical(r.x, r.y);
        let pad_px = (42.0 * self.doc.monitor.dpi_scale).max(24.0);
        self.tiles.mark_rect_f32(cx, cy, cx, cy, pad_px);
    }

    /// Returns the normalized bounding box of the transient action HUD.
    pub fn action_hud_aabb(&self) -> Aabb2D {
        Aabb2D::from_points(0.32, 0.84, 0.68, 0.96)
    }

    /// Displays `label` in the action HUD starting at `now_us`.
    pub fn push_action_hud(&mut self, label: &'static str, now_us: u64) {
        if !self.presenter_hud_enabled {
            return;
        }
        self.push_action_hud_inner(label, now_us);
    }

    /// Outcome notices (clipboard/export/settings feedback) are not presenter
    /// decorations: they must reach the user even with Presenter HUD off.
    pub fn push_action_hud_always(&mut self, label: &'static str, now_us: u64) {
        self.push_action_hud_inner(label, now_us);
    }

    fn push_action_hud_inner(&mut self, label: &'static str, now_us: u64) {
        self.last_seen_us = self.last_seen_us.max(now_us);
        self.action_hud = ActionHudState {
            label: Some(label),
            expires_at_us: now_us.saturating_add(ACTION_HUD_DURATION_US),
        };
        self.mark_norm_aabb_dirty(self.action_hud_aabb(), 12.0);
    }

    /// Returns the action HUD label if it has not expired at `now_us`.
    pub fn active_action_hud(&self, now_us: u64) -> Option<&'static str> {
        if now_us < self.action_hud.expires_at_us {
            self.action_hud.label
        } else {
            None
        }
    }

    /// Returns the normalized bounding box of the KeyCast HUD.
    pub fn keycast_hud_aabb(&self) -> Aabb2D {
        match self.keycast_config.position {
            KeyCastPosition::BottomCenter => Aabb2D::from_points(0.10, 0.58, 0.90, 0.99),
            KeyCastPosition::BottomLeft => Aabb2D::from_points(0.01, 0.58, 0.55, 0.99),
            KeyCastPosition::BottomRight => Aabb2D::from_points(0.45, 0.58, 0.99, 0.99),
            KeyCastPosition::TopCenter => Aabb2D::from_points(0.10, 0.01, 0.90, 0.42),
            KeyCastPosition::TopLeft => Aabb2D::from_points(0.01, 0.01, 0.55, 0.42),
            KeyCastPosition::TopRight => Aabb2D::from_points(0.45, 0.01, 0.99, 0.42),
        }
    }

    fn sanitize_keycap_field(raw: &str, max_chars: usize) -> String {
        let mut out = String::new();
        for ch in raw.chars() {
            if ch.is_control() {
                continue;
            }
            if out.chars().count() >= max_chars {
                break;
            }
            out.push(ch);
        }
        out.trim().to_owned()
    }

    /// Adds or increments a KeyCast entry for `keys` and optional action `label`.
    pub fn push_keycap(&mut self, keys: &str, label: &str, now_us: u64) {
        if !self.keycast_config.enabled {
            return;
        }
        let clean_keys = Self::sanitize_keycap_field(keys, 48);
        if clean_keys.is_empty() {
            return;
        }
        let clean_label = Self::sanitize_keycap_field(label, 48);
        self.last_seen_us = self.last_seen_us.max(now_us);
        let duration_us = self.keycast_config.duration_ms.clamp(400, 5_000) * 1_000;
        let expires_at_us = now_us.saturating_add(duration_us);

        self.keycast_hud
            .entries
            .retain(|entry| now_us < entry.expires_at_us);

        if let Some(last) = self.keycast_hud.entries.last_mut()
            && last.keys == clean_keys
            && last.label == clean_label
            && now_us.saturating_sub(last.started_us) <= 900_000
        {
            last.started_us = now_us;
            last.expires_at_us = expires_at_us;
            last.repeat_count = last.repeat_count.saturating_add(1);
            self.mark_norm_aabb_dirty(self.keycast_hud_aabb(), 16.0);
            return;
        }

        let cap = usize::from(self.keycast_config.max_visible.clamp(1, 5));
        if self.keycast_hud.entries.len() >= cap {
            let remove_n = (self.keycast_hud.entries.len() + 1).saturating_sub(cap);
            self.keycast_hud.entries.drain(0..remove_n);
        }
        self.keycast_hud.entries.push(KeyCapEntry {
            keys: clean_keys,
            label: clean_label,
            started_us: now_us,
            expires_at_us,
            repeat_count: 1,
        });
        self.mark_norm_aabb_dirty(self.keycast_hud_aabb(), 16.0);
    }

    /// Iterates over KeyCast entries still visible at `now_us`.
    pub fn active_keycaps(&self, now_us: u64) -> impl Iterator<Item = &KeyCapEntry> {
        self.keycast_hud
            .entries
            .iter()
            .filter(move |entry| now_us < entry.expires_at_us)
    }

    /// Toggles the KeyCast HUD on or off and returns the new state.
    pub fn toggle_keycast_hud(&mut self) -> bool {
        self.keycast_config.enabled = !self.keycast_config.enabled;
        if !self.keycast_config.enabled && !self.keycast_hud.entries.is_empty() {
            self.keycast_hud.entries.clear();
            self.mark_norm_aabb_dirty(self.keycast_hud_aabb(), 16.0);
        }
        self.keycast_config.enabled
    }

    /// Cycles to the next KeyCast anchor position and returns it.
    pub fn cycle_keycast_position(&mut self) -> KeyCastPosition {
        self.mark_norm_aabb_dirty(self.keycast_hud_aabb(), 16.0);
        self.keycast_config.position = match self.keycast_config.position {
            KeyCastPosition::BottomCenter => KeyCastPosition::BottomLeft,
            KeyCastPosition::BottomLeft => KeyCastPosition::BottomRight,
            KeyCastPosition::BottomRight => KeyCastPosition::TopCenter,
            KeyCastPosition::TopCenter => KeyCastPosition::TopLeft,
            KeyCastPosition::TopLeft => KeyCastPosition::TopRight,
            KeyCastPosition::TopRight => KeyCastPosition::BottomCenter,
        };
        if !self.keycast_hud.entries.is_empty() {
            self.mark_norm_aabb_dirty(self.keycast_hud_aabb(), 16.0);
        }
        self.keycast_config.position
    }

    /// Cycles to the next KeyCast visual style and returns it.
    pub fn cycle_keycast_style(&mut self) -> KeyCastStyle {
        let next = self.keycast_config.style.next();
        self.set_keycast_style(next);
        next
    }

    /// Sets the KeyCast visual style.
    pub fn set_keycast_style(&mut self, style: KeyCastStyle) {
        if self.keycast_config.style != style {
            self.keycast_config.style = style;
            if !self.keycast_hud.entries.is_empty() {
                self.mark_norm_aabb_dirty(self.keycast_hud_aabb(), 16.0);
            }
        }
    }

    /// Sets and clamps the KeyCast scale percentage.
    pub fn set_keycast_scale_pct(&mut self, pct: u16) {
        let clamped = pct.clamp(75, 160);
        if self.keycast_config.scale_pct != clamped {
            self.keycast_config.scale_pct = clamped;
            if !self.keycast_hud.entries.is_empty() {
                self.mark_norm_aabb_dirty(self.keycast_hud_aabb(), 16.0);
            }
        }
    }

    /// Sets and clamps the KeyCast display duration in milliseconds.
    pub fn set_keycast_duration_ms(&mut self, ms: u64) {
        let clamped = ms.clamp(400, 5_000);
        self.keycast_config.duration_ms = clamped;
    }

    /// Returns the normalized bounding box of the cursor highlight halo at `(nx, ny)`.
    pub fn cursor_halo_aabb(&self, nx: f32, ny: f32) -> Aabb2D {
        let mon_w = (self.doc.monitor.width.max(1) as f32) / self.doc.monitor.dpi_scale.max(1.0);
        let mon_h = (self.doc.monitor.height.max(1) as f32) / self.doc.monitor.dpi_scale.max(1.0);
        let pad_dip = self.cursor_highlight.radius_dip + self.cursor_highlight.ring_width_dip + 8.0;
        let dx = (pad_dip / mon_w).clamp(0.01, 0.25);
        let dy = (pad_dip / mon_h).clamp(0.01, 0.25);
        Aabb2D::from_points(
            (nx - dx).clamp(0.0, 1.0),
            (ny - dy).clamp(0.0, 1.0),
            (nx + dx).clamp(0.0, 1.0),
            (ny + dy).clamp(0.0, 1.0),
        )
    }

    /// Toggles the cursor highlight halo on or off and returns the new state.
    pub fn toggle_cursor_highlight(&mut self) -> bool {
        self.cursor_highlight.enabled = !self.cursor_highlight.enabled;
        if let Some((x, y)) = self.cursor_highlight_pos {
            self.mark_norm_aabb_dirty(self.cursor_halo_aabb(x, y), 10.0);
        } else {
            self.tiles.mark_all_dirty();
        }
        if !self.cursor_highlight.enabled {
            self.cursor_highlight_pos = None;
        }
        self.cursor_highlight.enabled
    }

    /// Updates the normalized cursor halo position and reports whether it changed.
    pub fn set_cursor_highlight_pos(&mut self, pos_norm: Option<(f32, f32)>) -> bool {
        let next = pos_norm.and_then(|(x, y)| {
            if x.is_finite() && y.is_finite() {
                Some((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)))
            } else {
                None
            }
        });
        match (self.cursor_highlight_pos, next) {
            (None, None) => false,
            (Some((ox, oy)), Some((nx, ny)))
                if (ox - nx).abs() < 1e-4 && (oy - ny).abs() < 1e-4 =>
            {
                false
            }
            (old, new_pos) => {
                if let Some((ox, oy)) = old {
                    self.mark_norm_aabb_dirty(self.cursor_halo_aabb(ox, oy), 10.0);
                }
                if let Some((nx, ny)) = new_pos {
                    self.mark_norm_aabb_dirty(self.cursor_halo_aabb(nx, ny), 10.0);
                }
                self.cursor_highlight_pos = new_pos;
                true
            }
        }
    }

    /// Sanitizes and applies a new cursor highlight configuration.
    pub fn set_cursor_highlight_config(&mut self, mut cfg: CursorHighlightConfig) {
        cfg.sanitize();
        if let Some((x, y)) = self.cursor_highlight_pos {
            self.mark_norm_aabb_dirty(self.cursor_halo_aabb(x, y), 10.0);
        }
        self.cursor_highlight = cfg;
        if !cfg.enabled {
            self.cursor_highlight_pos = None;
        } else if let Some((x, y)) = self.cursor_highlight_pos {
            self.mark_norm_aabb_dirty(self.cursor_halo_aabb(x, y), 10.0);
        }
    }

    /// Toggles the webcam bubble overlay on or off and returns the new state.
    pub fn toggle_camera_bubble(&mut self) -> bool {
        self.camera_bubble_active = !self.camera_bubble_active;
        self.camera_bubble_active
    }

    /// Cycles to the next webcam bubble shape and returns it.
    pub fn cycle_camera_shape(&mut self) -> CameraShape {
        self.camera_config.shape = self.camera_config.shape.next();
        self.camera_config.shape
    }

    /// Toggles horizontal mirroring of the webcam bubble and returns the new state.
    pub fn toggle_camera_mirror(&mut self) -> bool {
        self.camera_config.mirror = !self.camera_config.mirror;
        self.camera_config.mirror
    }

    /// Sets and clamps the webcam bubble digital zoom factor.
    pub fn set_camera_zoom(&mut self, zoom: f32) -> f32 {
        if zoom.is_finite() {
            self.camera_config.zoom = zoom.clamp(1.0, 3.0);
        }
        self.camera_config.zoom
    }

    /// Cycles to the next webcam color filter and returns it.
    pub fn cycle_camera_filter(&mut self) -> CameraFilter {
        self.camera_config.filter = self.camera_config.filter.next();
        self.camera_config.filter
    }

    /// Sets the webcam bubble color grading filter.
    pub fn set_camera_filter(&mut self, filter: CameraFilter) {
        self.camera_config.filter = filter;
    }

    /// Cycles to the next webcam ring light mode and returns it.
    pub fn cycle_camera_ring_light(&mut self) -> CameraRingLight {
        self.camera_config.ring_light = self.camera_config.ring_light.next();
        self.camera_config.ring_light
    }

    /// Toggles the dashed border style on the cursor highlight halo.
    pub fn toggle_cursor_halo_dashed(&mut self) -> bool {
        self.cursor_highlight.dashed = !self.cursor_highlight.dashed;
        if let Some((x, y)) = self.cursor_highlight_pos {
            self.mark_norm_aabb_dirty(self.cursor_halo_aabb(x, y), 10.0);
        }
        self.cursor_highlight.dashed
    }

    /// Cycles the cursor highlight halo shape and returns the new shape.
    pub fn toggle_cursor_halo_shape(&mut self) -> CursorHighlightShape {
        self.cursor_highlight.shape = match self.cursor_highlight.shape {
            CursorHighlightShape::Circle => CursorHighlightShape::Squircle,
            CursorHighlightShape::Squircle => CursorHighlightShape::Circle,
        };
        if let Some((x, y)) = self.cursor_highlight_pos {
            self.mark_norm_aabb_dirty(self.cursor_halo_aabb(x, y), 10.0);
        }
        self.cursor_highlight.shape
    }

    /// Sets the custom opaque board background color.
    pub fn set_custom_board_color(&mut self, mut color: ColorRgba) {
        color.a = 255;
        self.custom_board_color = color;
        self.doc.custom_board_color = color;
        for page in &mut self.pages {
            page.doc.custom_board_color = color;
        }
        if self.doc.mode == BoardMode::CustomColor {
            self.tiles.mark_all_dirty();
        }
    }

    /// Sets and clamps the spotlight backdrop dim opacity.
    pub fn set_spotlight_dim_opacity(&mut self, dim_opacity: f32) {
        if dim_opacity.is_finite() {
            self.spotlight_dim_opacity = dim_opacity.clamp(0.15, 0.92);
            if self.spotlight_pos.is_some() {
                self.tiles.mark_all_dirty();
            }
        }
    }

    /// Enables or disables automatic spotlight cursor tracking.
    pub fn set_spotlight_follow_cursor(&mut self, follow: bool) {
        self.spotlight_follow_cursor = follow;
        if !follow && self.active_tool != ToolKind::Spotlight && self.spotlight_pos.take().is_some()
        {
            self.tiles.mark_all_dirty();
        }
    }

    /// Updates the normalized spotlight aperture position and reports whether it changed.
    pub fn set_spotlight_pos(&mut self, pos_norm: Option<(f32, f32)>) -> bool {
        let next = pos_norm.and_then(|(x, y)| {
            if x.is_finite() && y.is_finite() {
                Some((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)))
            } else {
                None
            }
        });
        match (self.spotlight_pos, next) {
            (None, None) => false,
            (Some((ox, oy)), Some((nx, ny)))
                if (ox - nx).abs() < 1e-4 && (oy - ny).abs() < 1e-4 =>
            {
                false
            }
            (old, new_pos) => {
                if old.is_none() || new_pos.is_none() {
                    self.tiles.mark_all_dirty();
                } else {
                    if let Some(o) = old {
                        self.mark_spotlight_dirty(o);
                    }
                    if let Some(n) = new_pos {
                        self.mark_spotlight_dirty(n);
                    }
                }
                self.spotlight_pos = new_pos;
                true
            }
        }
    }

    /// Sets and clamps the fading-ink lifetime in milliseconds.
    pub fn set_fading_lifetime_ms(&mut self, ms: u64) {
        self.config.fading_lifetime_ms = ms.clamp(250, 30_000);
    }

    /// Marks tiles intersecting normalized `box_norm` (expanded by `pad_dip`) as dirty.
    pub fn mark_norm_aabb_dirty(&mut self, box_norm: Aabb2D, pad_dip: f32) {
        let (x0, y0) = self
            .doc
            .monitor
            .normalized_to_physical(box_norm.min_x, box_norm.min_y);
        let (x1, y1) = self
            .doc
            .monitor
            .normalized_to_physical(box_norm.max_x, box_norm.max_y);
        let pad_px = pad_dip * self.doc.monitor.dpi_scale.max(1.0);
        self.tiles.mark_rect_f32(x0, y0, x1, y1, pad_px);
    }

    /// Returns the currently active adaptive quality tier.
    pub fn quality_tier(&self) -> QualityTier {
        self.quality.current_tier()
    }

    /// Informs the adaptive quality controller whether the device is on battery power.
    pub fn set_on_battery(&mut self, on_battery: bool) {
        self.on_battery = on_battery;
        self.quality.set_on_battery(on_battery);
        self.tiles.mark_all_dirty();
    }

    /// Records a frame duration in microseconds and returns the resulting quality tier.
    pub fn record_frame_time_us(&mut self, frame_time_us: u64) -> QualityTier {
        self.quality.record_frame_time_us(frame_time_us)
    }

    /// Updates the active monitor geometry and recalculates dirty tiles.
    pub fn set_monitor(&mut self, monitor: MonitorRect) {
        // A real geometry change (other monitor, origin or physical size) mid-gesture must not
        // carry the in-progress interaction or a frozen frame captured at the old
        // resolution/orientation across the jump (#201). WM_DISPLAYCHANGE also arrives for
        // changes on OTHER monitors, so an identical geometry keeps strokes, text editing and
        // the frozen screen untouched.
        let current = self.doc.monitor;
        let geometry_changed = current.id != monitor.id
            || current.phys_x != monitor.phys_x
            || current.phys_y != monitor.phys_y
            || current.physical_width() != monitor.physical_width()
            || current.physical_height() != monitor.physical_height();
        if geometry_changed {
            self.cancel_active_interaction();
            // Magnifier and Redact also read `frozen_frame` outside FrozenScreen, so drop it
            // and reset the zoom whatever the mode is.
            self.frozen_frame = None;
            self.zoom_scale = 1.0;
            self.zoom_center = (0.5, 0.5);
            if self.doc.mode == BoardMode::FrozenScreen {
                self.set_board_mode(BoardMode::Transparent);
            }
        }
        self.doc.monitor = monitor;
        self.doc.recompute_all_bounds();
        for page in &mut self.pages {
            page.doc.monitor = monitor;
            page.doc.recompute_all_bounds();
        }
        self.tiles
            .resize(monitor.physical_width(), monitor.physical_height());
    }

    /// Switches the board background mode and invalidates the viewport.
    pub fn set_board_mode(&mut self, mode: BoardMode) {
        if self.doc.mode != mode {
            if self.doc.mode == BoardMode::FrozenScreen && mode != BoardMode::FrozenScreen {
                self.frozen_frame = None;
                self.zoom_scale = 1.0;
                self.zoom_center = (0.5, 0.5);
            }
            self.doc.mode = mode;
            self.committed_revision += 1;
            self.tiles.mark_all_dirty();
        }
    }

    /// Changes the canvas grid pattern and invalidates the viewport.
    pub fn set_grid_style(&mut self, grid: GridStyle) {
        if self.doc.grid != grid {
            self.doc.grid = grid;
            self.committed_revision += 1;
            self.tiles.mark_all_dirty();
        }
    }

    /// Sets or clears the frozen screen frame snapshot.
    pub fn set_frozen_frame(&mut self, frame: Option<FrozenFrame>) {
        if frame.is_some() {
            self.frozen_frame_generation = self.frozen_frame_generation.wrapping_add(1);
        }
        self.frozen_frame = frame;
        self.tiles.mark_all_dirty();
    }

    /// Returns the generation identifier of the active frozen frame, if any.
    pub fn frozen_frame_generation(&self) -> Option<u64> {
        self.frozen_frame
            .as_ref()
            .map(|_| self.frozen_frame_generation)
    }

    /// Returns the normalized spotlight aperture radius.
    #[inline]
    pub fn spotlight_radius_norm(&self) -> f32 {
        self.spotlight_radius_norm
    }

    /// Sets and clamps the normalized spotlight aperture radius.
    pub fn set_spotlight_radius_norm(&mut self, radius_norm: f32) {
        if radius_norm.is_finite() {
            let clamped = radius_norm.clamp(0.04, 0.45);
            if (clamped - self.spotlight_radius_norm).abs() > 1e-5 {
                self.spotlight_radius_norm = clamped;
                if self.spotlight_pos.is_some() {
                    self.tiles.mark_all_dirty();
                }
            }
        }
    }

    /// Adjusts the normalized spotlight aperture radius by `delta`.
    pub fn adjust_spotlight_radius(&mut self, delta: f32) {
        if delta.is_finite() {
            self.set_spotlight_radius_norm(self.spotlight_radius_norm + delta);
        }
    }

    /// Adjusts the magnification loupe scale factor by `delta`.
    pub fn adjust_loupe_scale(&mut self, delta: f32) {
        if delta.is_finite() {
            let next = (self.loupe_scale + delta).clamp(1.5, 6.0);
            if (next - self.loupe_scale).abs() > 1e-4 {
                self.loupe_scale = next;
                if self.loupe_enabled {
                    self.tiles.mark_all_dirty();
                }
            }
        }
    }

    /// Returns the spotlight backdrop dim opacity.
    #[inline]
    pub fn spotlight_dim_opacity(&self) -> f32 {
        self.spotlight_dim_opacity
    }

    /// Returns `(pressure_gamma, pressure_min_width_ratio, tilt_shading_strength)`.
    #[inline]
    pub fn pressure_params(&self) -> (f32, f32, f32) {
        (
            self.pressure_gamma,
            self.pressure_min_width_ratio,
            self.tilt_shading_strength,
        )
    }

    /// Converts normalized screen coordinates to zoomed document coordinates.
    #[inline]
    pub fn screen_norm_to_doc_norm(&self, nx: f32, ny: f32) -> (f32, f32) {
        if self.zoom_scale > 1.001 {
            let (cx, cy) = self.zoom_center;
            (
                cx + (nx - cx) / self.zoom_scale,
                cy + (ny - cy) / self.zoom_scale,
            )
        } else {
            (nx, ny)
        }
    }

    /// Converts normalized document coordinates to zoomed screen coordinates.
    #[inline]
    pub fn doc_norm_to_screen_norm(&self, nx: f32, ny: f32) -> (f32, f32) {
        if self.zoom_scale > 1.001 {
            let (cx, cy) = self.zoom_center;
            (
                cx + (nx - cx) * self.zoom_scale,
                cy + (ny - cy) * self.zoom_scale,
            )
        } else {
            (nx, ny)
        }
    }

    /// Sets and clamps viewport zoom `scale` centered around `center_norm`.
    pub fn set_zoom(&mut self, scale: f32, center_norm: (f32, f32)) {
        if !scale.is_finite() || !center_norm.0.is_finite() || !center_norm.1.is_finite() {
            return;
        }
        self.zoom_scale = scale.clamp(1.0, 8.0);
        self.zoom_center = (center_norm.0.clamp(0.0, 1.0), center_norm.1.clamp(0.0, 1.0));
        self.tiles.mark_all_dirty();
    }

    /// Updates the palm-rejection configuration.
    pub fn set_palm_config(&mut self, cfg: PalmRejectionConfig) {
        self.config.palm_rejection = cfg;
        self.palm.set_config(cfg);
    }

    /// Notifies palm rejection of stylus hover proximity state.
    pub fn set_pen_proximity(&mut self, in_proximity: bool, timestamp_us: u64) {
        self.palm.set_pen_proximity(in_proximity, timestamp_us);
    }

    /// Resets the sequential step-badge counter on the active page to `1`.
    pub fn reset_step_counter(&mut self) {
        self.next_step_number = 1;
    }

    /// Applies persisted [`AppConfig`] settings onto the live engine state.
    pub fn apply_app_config(&mut self, cfg: &AppConfig) {
        self.apply_app_config_with_max_tier(cfg, QualityTier::Q3Ultra);
    }

    /// Applies persisted [`AppConfig`] settings using hardware-derived defaults.
    pub fn apply_app_config_with_hardware(
        &mut self,
        cfg: &AppConfig,
        rec: &crate::hardware::HardwareRecommendation,
    ) {
        let mut effective_cfg = cfg.clone();
        effective_cfg.sanitize();
        effective_cfg
            .performance
            .quality_policy
            .target_frame_budget_us = if effective_cfg.performance.target_fps > 0 {
            crate::hardware::frame_budget_us_for_fps(effective_cfg.performance.target_fps)
        } else {
            rec.target_frame_budget_us
        };
        effective_cfg.performance.quality_policy.force_q0_on_battery = rec.force_q0_on_battery;
        self.apply_app_config_with_max_tier(&effective_cfg, rec.max_quality_tier);
    }

    /// Updates frame budget live (`1_000..=100_000 µs`) when monitor refresh rate or FPS limit changes.
    pub fn set_target_frame_budget_us(&mut self, budget_us: u64) {
        self.config.quality_policy.target_frame_budget_us = budget_us.clamp(1_000, 100_000);
        let max_tier = self.quality.max_tier();
        self.quality
            .set_policy_and_max_tier(self.config.quality_policy, max_tier);
        self.quality.set_on_battery(self.on_battery);
    }

    /// Updates quality policy and hardware tier ceiling live without resetting ink strokes or active tools.
    pub fn apply_hardware_recommendation(&mut self, rec: &crate::hardware::HardwareRecommendation) {
        self.config.quality_policy.target_frame_budget_us = rec.target_frame_budget_us;
        self.config.quality_policy.force_q0_on_battery = rec.force_q0_on_battery;
        self.quality
            .set_policy_and_max_tier(self.config.quality_policy, rec.max_quality_tier);
        self.quality.set_on_battery(self.on_battery);
        self.tiles.mark_all_dirty();
    }

    fn apply_app_config_with_max_tier(&mut self, cfg: &AppConfig, max_tier: QualityTier) {
        let mut clean = cfg.clone();
        clean.sanitize();

        self.config.base_pen_width_dip = clean.tools.base_pen_width_dip;
        self.config.highlighter_width_dip = clean.tools.highlighter_width_dip;
        self.config.fading_lifetime_ms = clean.canvas.fading_ink.lifetime_ms;
        self.config.quality_policy = clean.performance.quality_policy;

        self.set_palm_config(clean.input.palm_rejection);
        self.quality = QualityController::with_max_tier(clean.performance.quality_policy, max_tier);
        self.quality.set_on_battery(self.on_battery);

        self.config.max_worker_threads = clean.performance.max_worker_threads;
        self.max_undo_depth = clean.performance.max_undo_depth;
        self.history.set_max_depth(self.max_undo_depth);
        for page in &mut self.pages {
            page.history.set_max_depth(self.max_undo_depth);
        }

        self.smoothing_enabled = clean.input.smoothing_enabled;
        self.pressure_gamma = clean.input.pressure_gamma;
        self.pressure_min_width_ratio = clean.input.pressure_min_width_ratio;
        self.tilt_shading_strength = clean.input.tilt_shading_strength;
        self.eraser_tip_enabled = clean.input.eraser_tip_enabled;
        self.filter = OneEuroFilter2D::new(
            clean.input.min_cutoff_hz,
            clean.input.beta,
            clean.input.d_cutoff_hz,
        );

        self.toolbar_excluded_from_capture = clean.toolbar.excluded_from_capture;
        self.fading_ink_enabled = clean.canvas.fading_ink.enabled;
        self.shape_filled = clean.tools.shape_filled_default;
        self.stroke_style = clean.tools.default_stroke_style;
        self.rainbow_ink = clean.tools.rainbow_ink;
        self.laser_width_dip = clean.tools.laser_width_dip;
        self.shape_width_dip = clean.tools.shape_width_dip;
        self.highlighter_opacity = clean.tools.highlighter_opacity;
        self.per_tool_widths = clean.tools.per_tool_widths;
        self.per_tool_opacities = clean.tools.per_tool_opacities;
        self.shape_snap_angle_deg = clean.tools.snap_angle_deg;
        self.text_font_size_dip = clean.tools.text_font_size_dip;
        self.text_font_family = clean.tools.text_font_family;
        self.text_bold = clean.tools.text_bold;
        self.text_italic = clean.tools.text_italic;
        self.text_background_pill = clean.tools.text_background_pill;
        self.step_badge_radius_dip = clean.tools.step_badge_radius_dip;
        self.spotlight_radius_norm = clean.canvas.spotlight.radius_norm;
        self.spotlight_dim_opacity = clean.canvas.spotlight.dim_opacity;
        self.spotlight_follow_cursor = clean.canvas.spotlight.follow_cursor;
        self.spotlight_pos = if clean.canvas.spotlight.enabled {
            Some((0.5, 0.5))
        } else {
            None
        };
        self.eraser_radius_norm = clean.tools.eraser_radius_norm;
        self.click_ripples_enabled = clean.canvas.click_ripples;
        self.presenter_hud_enabled = clean.canvas.presenter_hud;
        self.auto_save_sessions = clean.canvas.auto_save_sessions;
        self.custom_board_color = clean.canvas.custom_board_color;
        self.doc.custom_board_color = clean.canvas.custom_board_color;
        for page in &mut self.pages {
            page.doc.custom_board_color = clean.canvas.custom_board_color;
        }
        self.cursor_highlight = clean.canvas.cursor_highlight;
        if !self.cursor_highlight.enabled {
            self.cursor_highlight_pos = None;
        }
        self.keycast_config = clean.canvas.keycast;
        if !self.keycast_config.enabled {
            self.keycast_hud.entries.clear();
        }
        self.camera_config = clean.camera;
        self.loupe_scale = clean.canvas.loupe_scale;
        self.timer.duration_secs = clean.canvas.timer_default_secs;
        if !self.timer.running {
            self.timer.remaining_ms = u64::from(clean.canvas.timer_default_secs) * 1_000;
        }
        if self.doc.mode != BoardMode::FrozenScreen {
            self.doc.mode = clean.canvas.default_board_mode;
        }
        self.doc.grid = clean.canvas.grid_style;
        self.active_color = clean.palette.colors[clean.palette.active_index];
        self.recount_fading();

        self.committed_revision = self.committed_revision.wrapping_add(1);
        self.tiles.mark_all_dirty();
    }

    /// Marks the entire tile grid dirty for a full redraw.
    pub fn mark_all_dirty(&mut self) {
        self.tiles.mark_all_dirty();
    }

    /// Drains and returns all currently dirty tiles.
    pub fn take_dirty_tiles(&mut self) -> Vec<DirtyTile> {
        self.tiles.take_dirty_tiles()
    }

    /// Drains all currently dirty tiles into the caller-provided buffer `out`.
    pub fn take_dirty_tiles_into(&mut self, out: &mut Vec<DirtyTile>) {
        self.tiles.take_dirty_tiles_into(out);
    }

    /// Returns whether any tiles are currently marked dirty.
    pub fn has_dirty(&self) -> bool {
        self.tiles.has_dirty()
    }

    // --- Multi-page deck management ---

    /// Returns the total number of pages in the deck.
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Returns the zero-based index of the active page.
    pub fn active_page_index(&self) -> usize {
        self.active_page_index
    }

    /// Appends a new blank page (capped at [`MAX_PAGES`]) and returns its index.
    pub fn add_page(&mut self) -> usize {
        self.try_add_page().unwrap_or(self.active_page_index)
    }

    /// Attempts to append a new blank page, returning `None` if [`MAX_PAGES`] is reached.
    pub fn try_add_page(&mut self) -> Option<usize> {
        if self.pages.len() >= MAX_PAGES {
            return None;
        }
        let mut new_doc = BoardDocument::new(self.doc.monitor);
        new_doc.mode = self.doc.mode;
        new_doc.custom_board_color = self.custom_board_color;
        new_doc.grid = self.doc.grid;
        let new_idx = self.pages.len();
        self.pages.push(BoardPageState {
            doc: new_doc,
            history: HistoryStack::new(self.max_undo_depth),
            next_step_number: 1,
        });
        let _ = self.switch_page(new_idx);
        Some(new_idx)
    }

    /// Switches to page `idx` if valid and returns whether the active page changed.
    pub fn switch_page(&mut self, idx: usize) -> bool {
        if idx >= self.pages.len() {
            return false;
        }
        if idx == self.active_page_index {
            return true;
        }

        if self.active_text_session.is_some() {
            let _ = self.commit_text_edit();
        }
        self.commit_active_stroke_as_is();
        self.commit_active_shape_as_is();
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

        self.recount_fading();
        self.committed_revision += 1;
        self.tiles.mark_all_dirty();
        true
    }

    /// Switches to the next page if one exists and returns whether it changed.
    pub fn next_page(&mut self) -> bool {
        if self.active_page_index + 1 < self.pages.len() {
            self.switch_page(self.active_page_index + 1)
        } else {
            false
        }
    }

    /// Switches to the previous page if one exists and returns whether it changed.
    pub fn prev_page(&mut self) -> bool {
        if self.active_page_index > 0 {
            self.switch_page(self.active_page_index - 1)
        } else {
            false
        }
    }

    /// Returns `true` when every page in the deck has no committed annotations.
    pub(crate) fn is_deck_empty(&self) -> bool {
        self.pages.iter().enumerate().all(|(idx, page)| {
            let doc = if idx == self.active_page_index {
                &self.doc
            } else {
                &page.doc
            };
            doc.strokes.is_empty()
                && doc.shapes.is_empty()
                && doc.texts.is_empty()
                && doc.steps.is_empty()
        })
    }

    /// Iterates over all pages in deck order without cloning.
    pub(crate) fn iter_deck_pages(&self) -> impl Iterator<Item = &BoardDocument> {
        self.pages.iter().enumerate().map(|(idx, page)| {
            if idx == self.active_page_index {
                &self.doc
            } else {
                &page.doc
            }
        })
    }

    /// Clones and returns all pages in deck order for export.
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

    /// Builds a serializable [`BoardDeck`] snapshot titled `title`.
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

    /// Processes a pointer event with keyboard modifier state (`shift_held` constrains shapes/lines).
    pub fn handle_pointer_with_mods(
        &mut self,
        source: PointerSource,
        button: PenButton,
        phase: PointerPhase,
        sample: PointSample,
        shift_held: bool,
        ctrl_held: bool,
    ) -> PointerResolution {
        self.handle_pointer_with_all_mods(
            source, button, phase, sample, shift_held, ctrl_held, false,
        )
    }

    /// Processes a pointer event with full modifier state (`shift_held` constrains shapes/freehand,
    /// `alt_held` inverts filled/outline mode on rectangles and ellipses).
    #[allow(clippy::too_many_arguments)]
    pub fn handle_pointer_with_all_mods(
        &mut self,
        source: PointerSource,
        button: PenButton,
        phase: PointerPhase,
        mut sample: PointSample,
        shift_held: bool,
        _ctrl_held: bool,
        alt_held: bool,
    ) -> PointerResolution {
        if self.click_through {
            return PointerResolution::IgnoredClickThrough;
        }

        let is_active = !matches!(phase, PointerPhase::Up);
        let effective_button = if !self.eraser_tip_enabled && button == PenButton::EraserTip {
            PenButton::Primary
        } else {
            button
        };
        let decision = self
            .palm
            .evaluate(source, effective_button, is_active, sample.timestamp_us);
        let effective_tool = match decision {
            PalmDecision::RejectPalm => {
                self.stats.rejected_palm_events += 1;
                return PointerResolution::IgnoredPalm;
            }
            PalmDecision::AllowErase => ToolKind::EraserStroke,
            PalmDecision::AllowDraw => self.active_tool,
        };

        self.last_seen_us = self.last_seen_us.max(sample.timestamp_us);
        let screen_pos = (sample.x, sample.y);
        if self.loupe_enabled && !matches!(phase, PointerPhase::Up) {
            self.set_loupe_pos(screen_pos.0, screen_pos.1);
        }
        if matches!(phase, PointerPhase::Down) && self.click_ripples_enabled {
            self.emit_click_ripple(
                screen_pos.0,
                screen_pos.1,
                effective_button,
                sample.timestamp_us,
            );
        }

        if !(self.active_tool == ToolKind::Spotlight && effective_button != PenButton::EraserTip) {
            let (dx, dy) = self.screen_norm_to_doc_norm(sample.x, sample.y);
            sample.x = dx;
            sample.y = dy;
        }

        self.stats.accepted_events += 1;

        match effective_tool {
            ToolKind::Pen | ToolKind::Highlighter | ToolKind::Laser => {
                self.handle_freehand(effective_tool, phase, sample, shift_held);
            }
            ToolKind::EraserStroke | ToolKind::EraserArea => {
                self.handle_eraser(effective_tool, phase, sample);
            }
            ToolKind::Line
            | ToolKind::Arrow
            | ToolKind::Rect
            | ToolKind::Ellipse
            | ToolKind::Redact => {
                self.handle_shape(effective_tool, phase, sample, shift_held, alt_held);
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
                    self.place_step_badge((sample.x, sample.y), sample.timestamp_us);
                }
            }
        }

        PointerResolution::Applied
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    /// Commits a mid-gesture stroke exactly as drawn so far (history, doc, dirty tiles) instead of
    /// dropping it. Used when the gesture is interrupted (page switch, second contact, bad `Up`).
    fn commit_active_stroke_as_is(&mut self) {
        let Some(stroke) = self.active_stroke.take() else {
            return;
        };
        let tilt_mult = self.stroke_dirty_tilt_mult();
        mark_stroke_dirty_zoomed(
            &self.doc.monitor,
            &mut self.tiles,
            &stroke,
            tilt_mult,
            self.zoom_scale,
            self.zoom_center,
        );
        if stroke.fading {
            self.fading_stroke_count += 1;
        } else {
            self.history.push(HistoryOp::AddStroke(stroke.clone()));
            self.append_only_revision += 1;
        }
        self.doc.strokes.push(stroke);
        self.committed_revision += 1;
    }

    /// Shape counterpart of [`Self::commit_active_stroke_as_is`].
    fn commit_active_shape_as_is(&mut self) {
        self.active_shape_start = None;
        let Some(shape) = self.active_shape_preview.take() else {
            return;
        };
        mark_shape_dirty_zoomed(
            &self.doc.monitor,
            &mut self.tiles,
            &shape,
            self.zoom_scale,
            self.zoom_center,
        );
        if shape.fading {
            self.fading_item_count += 1;
        } else {
            self.history.push(HistoryOp::AddShape(shape.clone()));
            self.append_only_revision += 1;
        }
        self.doc.shapes.push(shape);
        self.committed_revision += 1;
    }

    fn stroke_dirty_tilt_mult(&self) -> f32 {
        1.0 + self.tilt_shading_strength.clamp(0.0, 2.0)
    }

    /// Cancels any mid-gesture stroke, shape preview, live spotlight, or text edit buffer
    /// and dirties the affected tiles without modifying committed history.
    pub fn cancel_active_interaction(&mut self) {
        let tilt_mult = self.stroke_dirty_tilt_mult();
        if let Some(stroke) = self.active_stroke.take() {
            mark_stroke_dirty_zoomed(
                &self.doc.monitor,
                &mut self.tiles,
                &stroke,
                tilt_mult,
                self.zoom_scale,
                self.zoom_center,
            );
        }
        self.active_shape_start = None;
        if let Some(shape) = self.active_shape_preview.take() {
            mark_shape_dirty_zoomed(
                &self.doc.monitor,
                &mut self.tiles,
                &shape,
                self.zoom_scale,
                self.zoom_center,
            );
        }
        if self.spotlight_pos.take().is_some() {
            self.tiles.mark_all_dirty();
        }
        // Cancelling a text re-edit must restore the original item that was
        // removed from the document when the session opened; dropping the
        // session here would permanently lose it (not even undoable),
        // e.g. when clear() snapshots the board right after cancelling (#188).
        self.cancel_text_edit();
        self.filter.reset();
    }

    /// Selects `tool` as the active drawing or presenter tool.
    pub fn set_active_tool(&mut self, tool: ToolKind) {
        if self.active_tool != tool {
            if self.active_text_session.is_some() {
                let _ = self.commit_text_edit();
            }
            self.cancel_active_interaction();
            self.active_tool = tool;
        }
        self.click_through = false;
    }

    /// Enables or disables click-through pass-through mode.
    pub fn set_click_through(&mut self, ct: bool) {
        if self.click_through != ct {
            self.click_through = ct;
            if ct {
                if self.active_text_session.is_some() {
                    let _ = self.commit_text_edit();
                }
                self.cancel_active_interaction();
            }
        }
    }

    fn filter_or_raw(&mut self, x: f32, y: f32, timestamp_us: u64) -> (f32, f32) {
        if self.smoothing_enabled {
            // Run OneEuroFilter2D in monitor DIP space so velocity beta scales properly across display sizes.
            let mon_w = (self.doc.monitor.width as f32).max(1.0);
            let mon_h = (self.doc.monitor.height as f32).max(1.0);
            let sx = x * mon_w;
            let sy = y * mon_h;
            if !sx.is_finite() || !sy.is_finite() {
                return (x, y);
            }
            let (fx, fy) = self.filter.filter_point(sx, sy, timestamp_us);
            (fx / mon_w, fy / mon_h)
        } else {
            (x, y)
        }
    }

    fn handle_freehand(
        &mut self,
        tool: ToolKind,
        phase: PointerPhase,
        sample: PointSample,
        shift_held: bool,
    ) {
        if !sample.x.is_finite() || !sample.y.is_finite() {
            if matches!(phase, PointerPhase::Up) {
                self.filter.reset();
                self.commit_active_stroke_as_is();
            }
            return;
        }
        let pad_mult = if tool == ToolKind::Laser { 2.0 } else { 1.0 };
        let tilt_mult = self.stroke_dirty_tilt_mult();

        match phase {
            PointerPhase::Down => {
                // A second contact must not destroy the first contact's stroke.
                self.commit_active_stroke_as_is();
                self.cancel_active_interaction();
                let base_width_dip =
                    self.per_tool_widths
                        .get(&tool)
                        .copied()
                        .unwrap_or(match tool {
                            ToolKind::Highlighter => self.config.highlighter_width_dip,
                            ToolKind::Laser => self.laser_width_dip,
                            _ => self.config.base_pen_width_dip,
                        });
                let base_color = if let Some(&op) = self.per_tool_opacities.get(&tool) {
                    let base = match tool {
                        ToolKind::Laser => ColorRgba::LASER_CRIMSON,
                        _ => self.active_color,
                    };
                    ColorRgba {
                        a: (f32::from(base.a) * op.clamp(0.05, 1.0))
                            .round()
                            .clamp(1.0, 255.0) as u8,
                        ..base
                    }
                } else {
                    match tool {
                        ToolKind::Highlighter if self.active_color.a == 255 => ColorRgba {
                            a: (self.highlighter_opacity.clamp(0.05, 1.0) * 255.0)
                                .round()
                                .clamp(1.0, 255.0) as u8,
                            ..self.active_color
                        },
                        ToolKind::Laser => ColorRgba::LASER_CRIMSON,
                        _ => self.active_color,
                    }
                };
                let rainbow = self.rainbow_ink && tool != ToolKind::Laser;
                let rainbow_seed_deg = self.rainbow_hue_deg;
                let color = if tool == ToolKind::Laser {
                    base_color
                } else {
                    self.next_ink_color(base_color)
                };
                let radius_px = (base_width_dip * 0.5 * self.doc.monitor.dpi_scale).max(2.0);
                let pad_px = radius_px * tilt_mult * pad_mult;

                self.filter.reset();
                let (fx, fy) = self.filter_or_raw(sample.x, sample.y, sample.timestamp_us);
                let filtered = PointSample {
                    x: fx,
                    y: fy,
                    ..sample
                };
                let (sx, sy) = self.doc_norm_to_screen_norm(fx, fy);
                let (px, py) = self.doc.monitor.normalized_to_physical(sx, sy);
                self.tiles
                    .mark_segment_px(px, py, px, py, pad_px * self.zoom_scale);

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
                    rainbow,
                    rainbow_seed_deg,
                    bounds,
                    chunks: vec![SegmentChunk {
                        start_idx: 0,
                        end_idx: 1,
                        bounds,
                    }],
                });
            }
            PointerPhase::Move => {
                let (fx, fy) = if shift_held {
                    (sample.x, sample.y)
                } else {
                    self.filter_or_raw(sample.x, sample.y, sample.timestamp_us)
                };
                let mut dirty_prev = false;
                if let Some(stroke) = self.active_stroke.as_mut() {
                    let radius_px =
                        (stroke.base_width_dip * 0.5 * self.doc.monitor.dpi_scale).max(2.0);
                    let pad_px = radius_px * tilt_mult * pad_mult;
                    if shift_held && !stroke.points.is_empty() {
                        dirty_prev = true;
                        let anchor = stroke.points[0];
                        let (sx0, sy0) = doc_norm_to_screen(
                            self.zoom_scale,
                            self.zoom_center,
                            anchor.x,
                            anchor.y,
                        );
                        let (sx1, sy1) =
                            doc_norm_to_screen(self.zoom_scale, self.zoom_center, fx, fy);
                        let (x0, y0) = self.doc.monitor.normalized_to_physical(sx0, sy0);
                        let (x1, y1) = self.doc.monitor.normalized_to_physical(sx1, sy1);
                        if let Some(old_prev) = stroke.points.last() {
                            let (ox, oy) = doc_norm_to_screen(
                                self.zoom_scale,
                                self.zoom_center,
                                old_prev.x,
                                old_prev.y,
                            );
                            let (px_old, py_old) = self.doc.monitor.normalized_to_physical(ox, oy);
                            self.tiles.mark_segment_px(
                                x0,
                                y0,
                                px_old,
                                py_old,
                                pad_px * self.zoom_scale,
                            );
                        }
                        self.tiles
                            .mark_segment_px(x0, y0, x1, y1, pad_px * self.zoom_scale);
                        stroke.points.truncate(1);
                        stroke.points.push(PointSample {
                            x: fx,
                            y: fy,
                            ..sample
                        });
                        stroke.recompute_bounds();
                    } else {
                        if let Some(prev) = stroke.points.last() {
                            let (sx0, sy0) = doc_norm_to_screen(
                                self.zoom_scale,
                                self.zoom_center,
                                prev.x,
                                prev.y,
                            );
                            let (sx1, sy1) =
                                doc_norm_to_screen(self.zoom_scale, self.zoom_center, fx, fy);
                            let (x0, y0) = self.doc.monitor.normalized_to_physical(sx0, sy0);
                            let (x1, y1) = self.doc.monitor.normalized_to_physical(sx1, sy1);
                            let dx = x1 - x0;
                            let dy = y1 - y0;
                            // Sub-pixel decimation (< 0.35 px) avoids redundant dense vertices
                            if dx * dx + dy * dy < 0.35 * 0.35 {
                                return;
                            }
                            self.tiles
                                .mark_segment_px(x0, y0, x1, y1, pad_px * self.zoom_scale);
                        }
                        let filtered = PointSample {
                            x: fx,
                            y: fy,
                            ..sample
                        };
                        push_stroke_point_incremental(stroke, filtered);
                    }
                }
                let _ = dirty_prev;
            }
            PointerPhase::Up => {
                // Terminate freehand strokes on the exact release coordinate so strokes never trail behind lift.
                self.filter.reset();
                let (fx, fy) = (sample.x, sample.y);
                if let Some(mut stroke) = self.active_stroke.take() {
                    let radius_px =
                        (stroke.base_width_dip * 0.5 * self.doc.monitor.dpi_scale).max(2.0);
                    let pad_px = radius_px * tilt_mult * pad_mult;
                    let filtered = PointSample {
                        x: fx,
                        y: fy,
                        ..sample
                    };
                    if shift_held && !stroke.points.is_empty() {
                        mark_stroke_dirty_zoomed(
                            &self.doc.monitor,
                            &mut self.tiles,
                            &stroke,
                            tilt_mult,
                            self.zoom_scale,
                            self.zoom_center,
                        );
                        stroke.points.truncate(1);
                        stroke.points.push(filtered);
                        stroke.recompute_bounds();
                        mark_stroke_dirty_zoomed(
                            &self.doc.monitor,
                            &mut self.tiles,
                            &stroke,
                            tilt_mult,
                            self.zoom_scale,
                            self.zoom_center,
                        );
                    } else {
                        if let Some(prev) = stroke.points.last() {
                            let (sx0, sy0) = doc_norm_to_screen(
                                self.zoom_scale,
                                self.zoom_center,
                                prev.x,
                                prev.y,
                            );
                            let (sx1, sy1) =
                                doc_norm_to_screen(self.zoom_scale, self.zoom_center, fx, fy);
                            let (x0, y0) = self.doc.monitor.normalized_to_physical(sx0, sy0);
                            let (x1, y1) = self.doc.monitor.normalized_to_physical(sx1, sy1);
                            self.tiles
                                .mark_segment_px(x0, y0, x1, y1, pad_px * self.zoom_scale);
                        }
                        push_stroke_point_incremental(&mut stroke, filtered);
                    }
                    stroke.created_at_us = sample.timestamp_us;
                    if stroke.fading {
                        self.fading_stroke_count += 1;
                    } else {
                        self.history.push(HistoryOp::AddStroke(stroke.clone()));
                        self.append_only_revision += 1;
                    }
                    self.doc.strokes.push(stroke);
                    self.committed_revision += 1;
                }
            }
        }
    }

    fn handle_eraser(&mut self, tool: ToolKind, phase: PointerPhase, sample: PointSample) {
        if matches!(phase, PointerPhase::Up) || !sample.x.is_finite() || !sample.y.is_finite() {
            return;
        }
        let threshold_norm = match tool {
            ToolKind::EraserArea => self.eraser_radius_norm.max(0.035),
            _ => self.eraser_radius_norm,
        };
        let mut erased_any = false;

        // 1. Strokes (AABB + chunk AABB pre-filter + aspect-corrected point-to-segment distance)
        let w_dip = self.doc.monitor.width.max(1) as f32;
        let h_dip = self.doc.monitor.height.max(1) as f32;
        let mut idx = 0;
        let tilt_mult = self.stroke_dirty_tilt_mult();
        while idx < self.doc.strokes.len() {
            let hit = stroke_hits_point(
                &self.doc.strokes[idx],
                sample.x,
                sample.y,
                threshold_norm,
                w_dip,
                h_dip,
            );
            if hit {
                let removed = self.doc.strokes.remove(idx);
                if removed.fading {
                    self.fading_stroke_count = self.fading_stroke_count.saturating_sub(1);
                }
                mark_stroke_dirty_with_mult(
                    &self.doc.monitor,
                    &mut self.tiles,
                    &removed,
                    tilt_mult,
                );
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
            if shape_hits_point(
                &self.doc.shapes[s_idx],
                sample.x,
                sample.y,
                threshold_norm,
                w_dip,
                h_dip,
            ) {
                let removed = self.doc.shapes.remove(s_idx);
                if removed.fading {
                    self.fading_item_count = self.fading_item_count.saturating_sub(1);
                }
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
                if removed.fading {
                    self.fading_item_count = self.fading_item_count.saturating_sub(1);
                }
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
                if removed.fading {
                    self.fading_item_count = self.fading_item_count.saturating_sub(1);
                }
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
            if self.zoom_scale > 1.001 {
                self.tiles.mark_all_dirty();
            }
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
            ShapeKind::Rect | ShapeKind::Ellipse | ShapeKind::Redact => {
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
        alt_held: bool,
    ) {
        if !sample.x.is_finite() || !sample.y.is_finite() {
            if matches!(phase, PointerPhase::Up) {
                self.commit_active_shape_as_is();
            }
            return;
        }
        let kind = match tool {
            ToolKind::Line => ShapeKind::Line,
            ToolKind::Arrow => ShapeKind::Arrow,
            ToolKind::Rect => ShapeKind::Rect,
            ToolKind::Ellipse => ShapeKind::Ellipse,
            ToolKind::Redact => ShapeKind::Redact,
            _ => return,
        };

        let width_dip =
            self.per_tool_widths
                .get(&tool)
                .copied()
                .unwrap_or(if tool == ToolKind::Redact {
                    12.0
                } else {
                    self.shape_width_dip
                });
        let base_color = if tool == ToolKind::Redact {
            ColorRgba::new(0x1E, 0x29, 0x3B, 0xFF)
        } else if let Some(&op) = self.per_tool_opacities.get(&tool) {
            ColorRgba {
                a: (f32::from(self.active_color.a) * op.clamp(0.05, 1.0))
                    .round()
                    .clamp(1.0, 255.0) as u8,
                ..self.active_color
            }
        } else {
            self.active_color
        };
        let color = if tool == ToolKind::Redact || !matches!(phase, PointerPhase::Down) {
            base_color
        } else {
            self.next_ink_color(base_color)
        };
        let effective_filled = (self.shape_filled ^ alt_held) || matches!(kind, ShapeKind::Redact);

        match phase {
            PointerPhase::Down => {
                self.cancel_active_interaction();
                self.active_shape_start = Some((sample.x, sample.y));
                let id = self.alloc_id();
                let mut shape = ShapeItem {
                    id,
                    kind,
                    color,
                    width_dip,
                    start: (sample.x, sample.y),
                    end: (sample.x, sample.y),
                    filled: effective_filled,
                    style: self.stroke_style,
                    fading: self.fading_ink_enabled && kind != ShapeKind::Redact,
                    opacity: 1.0,
                    created_at_us: sample.timestamp_us,
                    bounds: Aabb2D::EMPTY,
                };
                shape.recompute_bounds();
                mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, &shape);
                if self.zoom_scale > 1.001 {
                    self.tiles.mark_all_dirty();
                }
                self.active_shape_preview = Some(shape);
            }
            PointerPhase::Move => {
                if let Some(mut preview) = self.active_shape_preview.take() {
                    mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, &preview);
                    preview.filled = effective_filled;
                    preview.end = self.constrain_shape_end(
                        preview.kind,
                        preview.start,
                        (sample.x, sample.y),
                        shift_held,
                    );
                    preview.recompute_bounds();
                    mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, &preview);
                    if self.zoom_scale > 1.001 {
                        self.tiles.mark_all_dirty();
                    }
                    self.active_shape_preview = Some(preview);
                }
            }
            PointerPhase::Up => {
                self.active_shape_start = None;
                if let Some(mut shape) = self.active_shape_preview.take() {
                    mark_shape_dirty_zoomed(
                        &self.doc.monitor,
                        &mut self.tiles,
                        &shape,
                        self.zoom_scale,
                        self.zoom_center,
                    );
                    shape.filled = effective_filled;
                    shape.created_at_us = sample.timestamp_us;
                    shape.end = self.constrain_shape_end(
                        shape.kind,
                        shape.start,
                        (sample.x, sample.y),
                        shift_held,
                    );
                    shape.recompute_bounds();
                    mark_shape_dirty_zoomed(
                        &self.doc.monitor,
                        &mut self.tiles,
                        &shape,
                        self.zoom_scale,
                        self.zoom_center,
                    );
                    if shape.fading {
                        self.fading_item_count += 1;
                    } else {
                        self.history.push(HistoryOp::AddShape(shape.clone()));
                        self.append_only_revision += 1;
                    }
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
                if !sample.x.is_finite() || !sample.y.is_finite() {
                    return;
                }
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
                if !self.spotlight_follow_cursor {
                    self.spotlight_pos = None;
                    if prev.is_some() {
                        self.tiles.mark_all_dirty();
                    }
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
        let pad_px = (self.spotlight_radius_norm * max_dim_px)
            .max(72.0 * self.doc.monitor.dpi_scale.max(1.0))
            + 16.0;
        self.tiles.mark_rect_f32(cx, cy, cx, cy, pad_px);
    }

    fn place_step_badge(&mut self, pos_norm: (f32, f32), timestamp_us: u64) {
        if !pos_norm.0.is_finite() || !pos_norm.1.is_finite() {
            return;
        }
        let id = self.alloc_id();
        let number = self.next_step_number;
        self.next_step_number = self.next_step_number.saturating_add(1);
        let color = self.next_ink_color(self.active_color);
        let fading = self.fading_ink_enabled;
        let item = StepBadgeItem {
            id,
            number,
            pos: (pos_norm.0.clamp(0.0, 1.0), pos_norm.1.clamp(0.0, 1.0)),
            color,
            radius_dip: self.step_badge_radius_dip,
            fading,
            opacity: 1.0,
            created_at_us: timestamp_us,
        };
        mark_step_dirty_zoomed(
            &self.doc.monitor,
            &mut self.tiles,
            &item,
            self.zoom_scale,
            self.zoom_center,
        );
        if item.fading {
            self.fading_item_count += 1;
        } else {
            self.history.push(HistoryOp::AddStep(item.clone()));
            self.append_only_revision += 1;
        }
        self.doc.steps.push(item);
        self.committed_revision += 1;
    }

    // --- Interactive text session ---

    /// Starts an inline text-editing session at normalized `pos_norm`.
    pub fn begin_text_edit(&mut self, pos_norm: (f32, f32)) {
        if !pos_norm.0.is_finite() || !pos_norm.1.is_finite() {
            return;
        }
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
            font_family: self.text_font_family.clone(),
            bold: self.text_bold,
            italic: self.text_italic,
            background_pill: self.text_background_pill,
            color: self.active_color,
            cursor_char_idx: 0,
            editing_original: None,
        };
        self.mark_text_session_dirty(&session);
        self.active_text_session = Some(session);
    }

    /// Re-opens an existing `TextItem` at `pos_norm` (topmost first) for live inline editing.
    pub fn begin_reedit_text_at(&mut self, pos_norm: (f32, f32)) -> bool {
        if !pos_norm.0.is_finite() || !pos_norm.1.is_finite() {
            return false;
        }
        let (x, y) = (pos_norm.0.clamp(0.0, 1.0), pos_norm.1.clamp(0.0, 1.0));
        let pad = 0.01f32;
        let hit_idx = self
            .doc
            .texts
            .iter()
            .enumerate()
            .rev()
            .find_map(|(idx, item)| {
                let b = if item.bounds.is_valid() {
                    item.bounds
                } else {
                    TextItem::estimate_bounds(
                        item.pos,
                        item.font_size_dip,
                        &item.markdown,
                        self.doc.monitor.width as f32,
                        self.doc.monitor.height as f32,
                    )
                };
                if x >= b.min_x - pad
                    && x <= b.max_x + pad
                    && y >= b.min_y - pad
                    && y <= b.max_y + pad
                {
                    Some(idx)
                } else {
                    None
                }
            });
        let Some(hit_idx) = hit_idx else {
            return false;
        };
        // Closing the active session may re-insert its original `TextItem`
        // at `orig_idx`, shifting every index `>= orig_idx` by +1. Capture the
        // clicked item before closing and resolve its index again afterwards.
        let target = self.doc.texts[hit_idx].clone();
        let target_id = target.id;
        if let Some(existing) = &self.active_text_session {
            if !existing.buffer.trim().is_empty() || existing.editing_original.is_some() {
                let _ = self.commit_text_edit();
            } else {
                self.cancel_text_edit();
            }
        }
        let idx = if self.doc.texts.get(hit_idx) == Some(&target) {
            hit_idx
        } else if self.doc.texts.get(hit_idx + 1) == Some(&target) {
            hit_idx + 1
        } else if target_id != 0 {
            match self.doc.texts.iter().rposition(|t| t.id == target_id) {
                Some(idx) => idx,
                None => return false,
            }
        } else {
            return false;
        };
        if idx >= self.doc.texts.len() {
            return false;
        }
        let item = self.doc.texts.remove(idx);
        mark_text_dirty_zoomed(
            &self.doc.monitor,
            &mut self.tiles,
            &item,
            self.zoom_scale,
            self.zoom_center,
        );
        self.committed_revision += 1;
        let cursor_char_idx = item.markdown.chars().count();
        let session = ActiveTextSession {
            pos: item.pos,
            buffer: item.markdown.clone(),
            font_size_dip: item.font_size_dip,
            font_family: sanitize_font_family(&item.font_family),
            bold: item.bold,
            italic: item.italic,
            background_pill: item.background_pill,
            color: item.color,
            cursor_char_idx,
            editing_original: Some((idx, item)),
        };
        self.mark_text_session_dirty(&session);
        self.active_text_session = Some(session);
        true
    }

    /// Inserts a multi-character pasted string (normalizing `\r\n`/`\r` to `\n`, stripping unsafe controls).
    pub fn text_insert_str(&mut self, raw: &str) {
        if raw.is_empty() {
            return;
        }
        let Some(mut session) = self.active_text_session.take() else {
            return;
        };
        self.mark_text_session_dirty(&session);
        let mut clean = String::with_capacity(raw.len().min(4096));
        let mut chars_iter = raw.chars().peekable();
        let mut count = 0usize;
        while let Some(ch) = chars_iter.next() {
            if count >= 4096 {
                break;
            }
            if ch == '\r' {
                if chars_iter.peek() == Some(&'\n') {
                    let _ = chars_iter.next();
                }
                clean.push('\n');
                count += 1;
            } else if ch == '\n' {
                clean.push('\n');
                count += 1;
            } else if ch == '\t' {
                clean.push_str("  ");
                count += 2;
            } else if !ch.is_control() {
                clean.push(ch);
                count += 1;
            }
        }
        if !clean.is_empty() {
            let byte_idx = char_to_byte_idx(&session.buffer, session.cursor_char_idx);
            session.buffer.insert_str(byte_idx, &clean);
            session.cursor_char_idx += count;
        }
        self.mark_text_session_dirty(&session);
        self.active_text_session = Some(session);
    }

    /// Deletes the word preceding the caret in the active text session.
    pub fn text_delete_word_backward(&mut self) {
        let Some(mut session) = self.active_text_session.take() else {
            return;
        };
        if session.cursor_char_idx > 0 {
            self.mark_text_session_dirty(&session);
            let cur_byte = char_to_byte_idx(&session.buffer, session.cursor_char_idx);
            let prefix = &session.buffer[..cur_byte];
            let chars_vec: Vec<(usize, char)> = prefix.char_indices().collect();
            let mut idx = chars_vec.len();
            while idx > 0 && chars_vec[idx - 1].1.is_whitespace() && chars_vec[idx - 1].1 != '\n' {
                idx -= 1;
            }
            if idx == chars_vec.len() && idx > 0 && chars_vec[idx - 1].1 == '\n' {
                idx -= 1;
            } else {
                while idx > 0 && !chars_vec[idx - 1].1.is_whitespace() {
                    idx -= 1;
                }
            }
            let start_byte = chars_vec.get(idx).map(|&(b, _)| b).unwrap_or(0);
            if start_byte < cur_byte {
                session.buffer.drain(start_byte..cur_byte);
                session.cursor_char_idx = session.buffer[..start_byte].chars().count();
            }
            self.mark_text_session_dirty(&session);
        }
        self.active_text_session = Some(session);
    }

    /// Moves the caret one line up in the active text session.
    pub fn text_move_up(&mut self) {
        let Some(mut session) = self.active_text_session.take() else {
            return;
        };
        let byte_idx = char_to_byte_idx(&session.buffer, session.cursor_char_idx);
        let before = &session.buffer[..byte_idx];
        if let Some(cur_nl) = before.rfind('\n') {
            let col_chars = before[cur_nl + 1..].chars().count();
            let prev_start = before[..cur_nl].rfind('\n').map(|i| i + 1).unwrap_or(0);
            let prev_line = &before[prev_start..cur_nl];
            let prev_chars = prev_line.chars().count();
            let target_in_line = col_chars.min(prev_chars);
            let line_prefix_chars = before[..prev_start].chars().count();
            session.cursor_char_idx = line_prefix_chars + target_in_line;
            self.mark_text_session_dirty(&session);
        }
        self.active_text_session = Some(session);
    }

    /// Moves the caret one line down in the active text session.
    pub fn text_move_down(&mut self) {
        let Some(mut session) = self.active_text_session.take() else {
            return;
        };
        let byte_idx = char_to_byte_idx(&session.buffer, session.cursor_char_idx);
        let cur_line_start = session.buffer[..byte_idx]
            .rfind('\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        let col_chars = session.buffer[cur_line_start..byte_idx].chars().count();
        if let Some(rel_nl) = session.buffer[byte_idx..].find('\n') {
            let next_start = byte_idx + rel_nl + 1;
            let next_end = session.buffer[next_start..]
                .find('\n')
                .map(|r| next_start + r)
                .unwrap_or(session.buffer.len());
            let next_line_chars = session.buffer[next_start..next_end].chars().count();
            let target_in_line = col_chars.min(next_line_chars);
            let prefix_chars = session.buffer[..next_start].chars().count();
            session.cursor_char_idx = prefix_chars + target_in_line;
            self.mark_text_session_dirty(&session);
        }
        self.active_text_session = Some(session);
    }

    /// Inserts character `ch` at the caret in the active text session.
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

    /// Deletes the character before the caret in the active text session.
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

    /// Inserts a newline at the caret in the active text session.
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

    /// Moves the caret one character left in the active text session.
    pub fn text_move_left(&mut self) {
        let Some(mut session) = self.active_text_session.take() else {
            return;
        };
        if session.cursor_char_idx > 0 {
            session.cursor_char_idx -= 1;
            self.mark_text_session_dirty(&session);
        }
        self.active_text_session = Some(session);
    }

    /// Moves the caret one character right in the active text session.
    pub fn text_move_right(&mut self) {
        let Some(mut session) = self.active_text_session.take() else {
            return;
        };
        let char_len = session.buffer.chars().count();
        if session.cursor_char_idx < char_len {
            session.cursor_char_idx += 1;
            self.mark_text_session_dirty(&session);
        }
        self.active_text_session = Some(session);
    }

    /// Moves the caret to the start of the current line.
    pub fn text_move_home(&mut self) {
        let Some(mut session) = self.active_text_session.take() else {
            return;
        };
        let byte_idx = char_to_byte_idx(&session.buffer, session.cursor_char_idx);
        let line_start_bytes = session.buffer[..byte_idx]
            .rfind('\n')
            .map(|idx| idx + 1)
            .unwrap_or(0);
        let new_char_idx = session.buffer[..line_start_bytes].chars().count();
        if new_char_idx != session.cursor_char_idx {
            session.cursor_char_idx = new_char_idx;
            self.mark_text_session_dirty(&session);
        }
        self.active_text_session = Some(session);
    }

    /// Moves the caret to the end of the current line.
    pub fn text_move_end(&mut self) {
        let Some(mut session) = self.active_text_session.take() else {
            return;
        };
        let byte_idx = char_to_byte_idx(&session.buffer, session.cursor_char_idx);
        let line_end_bytes = session.buffer[byte_idx..]
            .find('\n')
            .map(|rel| byte_idx + rel)
            .unwrap_or(session.buffer.len());
        let new_char_idx = session.buffer[..line_end_bytes].chars().count();
        if new_char_idx != session.cursor_char_idx {
            session.cursor_char_idx = new_char_idx;
            self.mark_text_session_dirty(&session);
        }
        self.active_text_session = Some(session);
    }

    /// Deletes the character after the caret in the active text session.
    pub fn text_delete_forward(&mut self) {
        let Some(mut session) = self.active_text_session.take() else {
            return;
        };
        let byte_idx = char_to_byte_idx(&session.buffer, session.cursor_char_idx);
        if byte_idx < session.buffer.len() {
            self.mark_text_session_dirty(&session);
            session.buffer.remove(byte_idx);
            self.mark_text_session_dirty(&session);
        }
        self.active_text_session = Some(session);
    }

    /// Commits the active text session into the document and returns whether anything was saved.
    pub fn commit_text_edit(&mut self) -> bool {
        let Some(mut session) = self.active_text_session.take() else {
            return false;
        };
        let editing_original = session.editing_original.take();
        self.mark_text_session_dirty(&session);
        if session.buffer.trim().is_empty() {
            if let Some((idx, prev)) = editing_original {
                self.history.push(HistoryOp::RemoveText {
                    index: idx,
                    text: prev,
                });
                self.committed_revision += 1;
            }
            return false;
        }
        let preserved_id = editing_original
            .as_ref()
            .map(|(_, prev)| prev.id)
            .unwrap_or_else(|| self.alloc_id());
        let is_new = editing_original.is_none();
        let mut item = TextItem {
            id: preserved_id,
            color: session.color,
            pos: session.pos,
            font_size_dip: session.font_size_dip,
            font_family: sanitize_font_family(&session.font_family),
            bold: session.bold,
            italic: session.italic,
            background_pill: session.background_pill,
            markdown: session.buffer,
            fading: is_new && self.fading_ink_enabled,
            opacity: 1.0,
            created_at_us: self.last_seen_us,
            bounds: Aabb2D::EMPTY,
        };
        item.recompute_bounds(
            self.doc.monitor.width as f32,
            self.doc.monitor.height as f32,
        );
        mark_text_dirty_zoomed(
            &self.doc.monitor,
            &mut self.tiles,
            &item,
            self.zoom_scale,
            self.zoom_center,
        );
        if let Some((orig_idx, prev)) = editing_original {
            let insert_idx = orig_idx.min(self.doc.texts.len());
            self.history.push(HistoryOp::ReplaceText {
                index: insert_idx,
                previous: prev,
                next: item.clone(),
            });
            self.doc.texts.insert(insert_idx, item);
        } else {
            if item.fading {
                self.fading_item_count += 1;
            } else {
                self.history.push(HistoryOp::AddText(item.clone()));
                self.append_only_revision += 1;
            }
            self.doc.texts.push(item);
        }
        self.committed_revision += 1;
        true
    }

    /// Cancels and discards the active text-editing session.
    pub fn cancel_text_edit(&mut self) {
        if let Some(mut session) = self.active_text_session.take() {
            let orig = session.editing_original.take();
            self.mark_text_session_dirty(&session);
            if let Some((orig_idx, prev)) = orig {
                let insert_idx = orig_idx.min(self.doc.texts.len());
                mark_text_dirty_zoomed(
                    &self.doc.monitor,
                    &mut self.tiles,
                    &prev,
                    self.zoom_scale,
                    self.zoom_center,
                );
                self.doc.texts.insert(insert_idx, prev);
                self.committed_revision += 1;
            }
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
        if self.zoom_scale > 1.001 {
            self.tiles.mark_all_dirty();
        }
    }

    /// Adds a committed text annotation block directly to the active page.
    pub fn add_text_block(&mut self, pos_norm: (f32, f32), font_size_dip: f32, markdown: String) {
        if !pos_norm.0.is_finite() || !pos_norm.1.is_finite() || !font_size_dip.is_finite() {
            return;
        }
        let id = self.alloc_id();
        let mut item = TextItem {
            id,
            color: self.active_color,
            pos: pos_norm,
            font_size_dip,
            font_family: self.text_font_family.clone(),
            bold: self.text_bold,
            italic: self.text_italic,
            background_pill: self.text_background_pill,
            markdown,
            fading: self.fading_ink_enabled,
            opacity: 1.0,
            created_at_us: self.last_seen_us,
            bounds: Aabb2D::EMPTY,
        };
        item.recompute_bounds(
            self.doc.monitor.width as f32,
            self.doc.monitor.height as f32,
        );
        mark_text_dirty_zoomed(
            &self.doc.monitor,
            &mut self.tiles,
            &item,
            self.zoom_scale,
            self.zoom_center,
        );
        if item.fading {
            self.fading_item_count += 1;
        } else {
            self.history.push(HistoryOp::AddText(item.clone()));
            self.append_only_revision += 1;
        }
        self.doc.texts.push(item);
        self.committed_revision += 1;
    }

    /// Advances fading ink, presenter timer, click ripples, and action HUD.
    /// Returns `true` only if visual pixels changed (`0` repaints on idle).
    pub fn tick(&mut self, now_us: u64) -> bool {
        self.last_seen_us = self.last_seen_us.max(now_us);
        let mut changed = false;

        // 1. Presenter break timer (only marks dirty when whole displayed second changes)
        if self.timer.visible && self.timer.running && self.timer.remaining_ms > 0 {
            if self.timer.last_tick_us == 0 || now_us < self.timer.last_tick_us {
                self.timer.last_tick_us = now_us;
            } else {
                let dt_ms = now_us.saturating_sub(self.timer.last_tick_us) / 1_000;
                if dt_ms > 0 {
                    self.timer.last_tick_us += dt_ms * 1_000;
                    let prev_sec = self.timer.remaining_ms.div_ceil(1_000);
                    self.timer.remaining_ms = self.timer.remaining_ms.saturating_sub(dt_ms);
                    let next_sec = self.timer.remaining_ms.div_ceil(1_000);
                    if self.timer.remaining_ms == 0 {
                        self.timer.running = false;
                        self.mark_norm_aabb_dirty(self.timer_hud_aabb(), 12.0);
                        changed = true;
                    } else if next_sec != prev_sec {
                        self.mark_norm_aabb_dirty(self.timer_hud_aabb(), 12.0);
                        changed = true;
                    }
                }
            }
        }

        // 2. Active click ripples
        if self.active_ripple_count > 0 {
            for idx in 0..self.ripples.len() {
                if let Some(ripple) = self.ripples[idx] {
                    if now_us.saturating_sub(ripple.started_us) >= ripple.duration_us {
                        self.ripples[idx] = None;
                        self.active_ripple_count = self.active_ripple_count.saturating_sub(1);
                    }
                    self.mark_ripple_dirty(&ripple);
                    changed = true;
                }
            }
        }

        // 3. Action HUD expiry
        if self.action_hud.label.is_some() && now_us >= self.action_hud.expires_at_us {
            self.action_hud.label = None;
            self.mark_norm_aabb_dirty(self.action_hud_aabb(), 12.0);
            changed = true;
        }

        // 3b. KeyCast HUD enter/fade/expiry animations (0 repaints during steady middle plateau)
        if !self.keycast_hud.entries.is_empty() {
            let before = self.keycast_hud.entries.len();
            self.keycast_hud
                .entries
                .retain(|entry| now_us < entry.expires_at_us);
            let removed = self.keycast_hud.entries.len() != before;
            let animating = self.keycast_hud.entries.iter().any(|entry| {
                let in_enter =
                    !self.reduced_motion && now_us.saturating_sub(entry.started_us) <= 130_000;
                let in_fade = entry.expires_at_us.saturating_sub(now_us) <= 360_000;
                in_enter || in_fade
            });
            if removed || animating {
                self.mark_norm_aabb_dirty(self.keycast_hud_aabb(), 16.0);
                changed = true;
            }
        }

        // 4. Fading ink / laser strokes
        let tilt_mult = self.stroke_dirty_tilt_mult();
        let lifetime_us = self.config.fading_lifetime_ms.saturating_mul(1_000).max(1);
        if self.fading_stroke_count > 0 {
            let mut i = 0;
            while i < self.doc.strokes.len() {
                if self.doc.strokes[i].fading {
                    let age = now_us.saturating_sub(self.doc.strokes[i].created_at_us);
                    if age >= lifetime_us {
                        let removed = self.doc.strokes.remove(i);
                        self.fading_stroke_count = self.fading_stroke_count.saturating_sub(1);
                        mark_stroke_dirty_with_mult(
                            &self.doc.monitor,
                            &mut self.tiles,
                            &removed,
                            tilt_mult,
                        );
                        changed = true;
                        continue;
                    } else {
                        let next_opacity = 1.0 - (age as f32 / lifetime_us as f32);
                        if (self.doc.strokes[i].opacity - next_opacity).abs() > 0.02 {
                            self.doc.strokes[i].opacity = next_opacity;
                            mark_stroke_dirty_with_mult(
                                &self.doc.monitor,
                                &mut self.tiles,
                                &self.doc.strokes[i],
                                tilt_mult,
                            );
                            changed = true;
                        }
                    }
                }
                i += 1;
            }
        }

        // 4b. Universal auto-erase for shapes, text blocks, and step badges
        if self.fading_item_count > 0 {
            let mut si = 0;
            while si < self.doc.shapes.len() {
                if self.doc.shapes[si].fading {
                    let age = now_us.saturating_sub(self.doc.shapes[si].created_at_us);
                    if age >= lifetime_us {
                        let removed = self.doc.shapes.remove(si);
                        self.fading_item_count = self.fading_item_count.saturating_sub(1);
                        mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                        changed = true;
                        continue;
                    } else {
                        let next_op = 1.0 - (age as f32 / lifetime_us as f32);
                        if (self.doc.shapes[si].opacity - next_op).abs() > 0.02 {
                            self.doc.shapes[si].opacity = next_op;
                            mark_shape_dirty_in(
                                &self.doc.monitor,
                                &mut self.tiles,
                                &self.doc.shapes[si],
                            );
                            changed = true;
                        }
                    }
                }
                si += 1;
            }

            let mut ti = 0;
            while ti < self.doc.texts.len() {
                if self.doc.texts[ti].fading {
                    let age = now_us.saturating_sub(self.doc.texts[ti].created_at_us);
                    if age >= lifetime_us {
                        let removed = self.doc.texts.remove(ti);
                        self.fading_item_count = self.fading_item_count.saturating_sub(1);
                        mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                        changed = true;
                        continue;
                    } else {
                        let next_op = 1.0 - (age as f32 / lifetime_us as f32);
                        if (self.doc.texts[ti].opacity - next_op).abs() > 0.02 {
                            self.doc.texts[ti].opacity = next_op;
                            mark_text_dirty_in(
                                &self.doc.monitor,
                                &mut self.tiles,
                                &self.doc.texts[ti],
                            );
                            changed = true;
                        }
                    }
                }
                ti += 1;
            }

            let mut bi = 0;
            while bi < self.doc.steps.len() {
                if self.doc.steps[bi].fading {
                    let age = now_us.saturating_sub(self.doc.steps[bi].created_at_us);
                    if age >= lifetime_us {
                        let removed = self.doc.steps.remove(bi);
                        self.fading_item_count = self.fading_item_count.saturating_sub(1);
                        mark_step_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                        changed = true;
                        continue;
                    } else {
                        let next_op = 1.0 - (age as f32 / lifetime_us as f32);
                        if (self.doc.steps[bi].opacity - next_op).abs() > 0.02 {
                            self.doc.steps[bi].opacity = next_op;
                            mark_step_dirty_in(
                                &self.doc.monitor,
                                &mut self.tiles,
                                &self.doc.steps[bi],
                            );
                            changed = true;
                        }
                    }
                }
                bi += 1;
            }
        }
        if changed && self.zoom_scale > 1.001 {
            self.tiles.mark_all_dirty();
        }
        changed
    }

    /// Clears all annotations on the active page while recording undo history.
    pub fn clear(&mut self) {
        self.cancel_active_interaction();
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
        self.fading_item_count = 0;
        self.history.push(op);
        self.committed_revision += 1;
        self.tiles.mark_all_dirty();
    }

    /// Undoes the most recent operation on the active page and returns whether state changed.
    pub fn undo(&mut self) -> bool {
        let Some(mut op) = self.history.pop_undo() else {
            return false;
        };
        let tilt_mult = self.stroke_dirty_tilt_mult();
        match &mut op {
            HistoryOp::AddStroke(s) => {
                if let Some(pos) = self.doc.strokes.iter().rposition(|x| x.id == s.id) {
                    let removed = self.doc.strokes.remove(pos);
                    if removed.fading {
                        self.fading_stroke_count = self.fading_stroke_count.saturating_sub(1);
                    }
                    mark_stroke_dirty_with_mult(
                        &self.doc.monitor,
                        &mut self.tiles,
                        &removed,
                        tilt_mult,
                    );
                }
            }
            HistoryOp::RemoveStroke { index, stroke } => {
                let idx = (*index).min(self.doc.strokes.len());
                if stroke.fading {
                    self.fading_stroke_count += 1;
                }
                self.doc.strokes.insert(idx, stroke.clone());
                mark_stroke_dirty_with_mult(&self.doc.monitor, &mut self.tiles, stroke, tilt_mult);
            }
            HistoryOp::AddShape(sh) => {
                if let Some(pos) = self.doc.shapes.iter().rposition(|x| x.id == sh.id) {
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
                if let Some(pos) = self.doc.texts.iter().rposition(|x| x.id == t.id) {
                    let removed = self.doc.texts.remove(pos);
                    mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                }
            }
            HistoryOp::RemoveText { index, text } => {
                let idx = (*index).min(self.doc.texts.len());
                self.doc.texts.insert(idx, text.clone());
                mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, text);
            }
            HistoryOp::ReplaceText {
                index,
                previous,
                next,
            } => {
                if let Some(pos) = self.doc.texts.iter().rposition(|x| x.id == next.id) {
                    let removed = self.doc.texts.remove(pos);
                    mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                    let idx = pos.min(self.doc.texts.len());
                    self.doc.texts.insert(idx, previous.clone());
                } else {
                    let idx = (*index).min(self.doc.texts.len());
                    self.doc.texts.insert(idx, previous.clone());
                }
                mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, previous);
            }
            HistoryOp::AddStep(st) => {
                if let Some(pos) = self.doc.steps.iter().rposition(|x| x.id == st.id) {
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
                // Move the saved board out of the history op instead of cloning every stroke,
                // shape, text and step. `redo` moves the document vectors back into the op.
                self.doc.strokes = std::mem::take(strokes);
                self.doc.shapes = std::mem::take(shapes);
                self.doc.texts = std::mem::take(texts);
                self.doc.steps = std::mem::take(steps);
                self.fading_stroke_count = self.doc.strokes.iter().filter(|s| s.fading).count();
                self.tiles.mark_all_dirty();
            }
        }
        self.history.push_redo(op);
        self.recount_fading();
        if self.zoom_scale > 1.001 {
            self.tiles.mark_all_dirty();
        }
        self.committed_revision += 1;
        true
    }

    /// Redoes the most recently undone operation on the active page and returns whether state changed.
    pub fn redo(&mut self) -> bool {
        let Some(mut op) = self.history.pop_redo() else {
            return false;
        };
        let tilt_mult = self.stroke_dirty_tilt_mult();
        match &mut op {
            HistoryOp::AddStroke(s) => {
                if s.fading {
                    self.fading_stroke_count += 1;
                }
                self.doc.strokes.push(s.clone());
                mark_stroke_dirty_with_mult(&self.doc.monitor, &mut self.tiles, s, tilt_mult);
            }
            HistoryOp::RemoveStroke { stroke, .. } => {
                if let Some(pos) = self.doc.strokes.iter().rposition(|x| x.id == stroke.id) {
                    let removed = self.doc.strokes.remove(pos);
                    if removed.fading {
                        self.fading_stroke_count = self.fading_stroke_count.saturating_sub(1);
                    }
                    mark_stroke_dirty_with_mult(
                        &self.doc.monitor,
                        &mut self.tiles,
                        &removed,
                        tilt_mult,
                    );
                }
            }
            HistoryOp::AddShape(sh) => {
                self.doc.shapes.push(sh.clone());
                mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, sh);
            }
            HistoryOp::RemoveShape { shape, .. } => {
                if let Some(pos) = self.doc.shapes.iter().rposition(|x| x.id == shape.id) {
                    let removed = self.doc.shapes.remove(pos);
                    mark_shape_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                }
            }
            HistoryOp::AddText(t) => {
                self.doc.texts.push(t.clone());
                mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, t);
            }
            HistoryOp::RemoveText { text, .. } => {
                if let Some(pos) = self.doc.texts.iter().rposition(|x| x.id == text.id) {
                    let removed = self.doc.texts.remove(pos);
                    mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                }
            }
            HistoryOp::ReplaceText {
                index,
                previous,
                next,
            } => {
                if let Some(pos) = self.doc.texts.iter().rposition(|x| x.id == previous.id) {
                    let removed = self.doc.texts.remove(pos);
                    mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                    let idx = pos.min(self.doc.texts.len());
                    self.doc.texts.insert(idx, next.clone());
                } else {
                    let idx = (*index).min(self.doc.texts.len());
                    self.doc.texts.insert(idx, next.clone());
                }
                mark_text_dirty_in(&self.doc.monitor, &mut self.tiles, next);
            }
            HistoryOp::AddStep(st) => {
                self.doc.steps.push(st.clone());
                mark_step_dirty_in(&self.doc.monitor, &mut self.tiles, st);
            }
            HistoryOp::RemoveStep { step, .. } => {
                if let Some(pos) = self.doc.steps.iter().rposition(|x| x.id == step.id) {
                    let removed = self.doc.steps.remove(pos);
                    mark_step_dirty_in(&self.doc.monitor, &mut self.tiles, &removed);
                }
            }
            HistoryOp::ClearBoard {
                strokes,
                shapes,
                texts,
                steps,
            } => {
                // Capture the current board by move so a following undo restores it without
                // cloning; the undo stack owns the op until it is popped again.
                *strokes = std::mem::take(&mut self.doc.strokes);
                *shapes = std::mem::take(&mut self.doc.shapes);
                *texts = std::mem::take(&mut self.doc.texts);
                *steps = std::mem::take(&mut self.doc.steps);
                self.fading_stroke_count = 0;
                self.tiles.mark_all_dirty();
            }
        }
        self.history.push_undo_direct(op);
        self.recount_fading();
        if self.zoom_scale > 1.001 {
            self.tiles.mark_all_dirty();
        }
        self.committed_revision += 1;
        true
    }

    /// Serializes the active engine deck state to JSON.
    pub fn save_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(&self.doc)
    }

    /// Deserializes and validates JSON deck state into the engine.
    pub fn load_json(&mut self, raw: &str) -> Result<(), serde_json::Error> {
        let mut doc: BoardDocument = serde_json::from_str(raw)?;
        validate_board_document_finite(&doc).map_err(limit_err)?;
        validate_board_document_limits(&doc).map_err(limit_err)?;
        repair_board_document_ids(&mut doc);
        sanitize_and_recompute_doc(&mut doc);

        // `repair_board_document_ids` keeps every id at or below `MAX_LOAD_ID`, so `+ 1` cannot overflow.
        let max_id = max_doc_id(&doc);
        self.next_id = self.next_id.max(max_id + 1);

        self.next_step_number = doc
            .steps
            .iter()
            .map(|s| s.number)
            .max()
            .unwrap_or(0)
            .saturating_add(1);

        self.doc = doc;
        self.exported_ids.clear();
        self.exported_texts.clear();
        self.recount_fading();
        self.history.clear();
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

    /// Serializes the entire multi-page deck (including the active page index) to JSON.
    pub fn save_deck_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&self.export_deck(""))
    }

    /// Deserializes and validates a multi-page [`BoardDeck`] JSON payload into the engine.
    ///
    /// Every page and deck-level bound is checked before mutating `self`, so a rejected payload
    /// leaves the live deck completely untouched. Export tracking is cleared because recovered
    /// annotations may not exist in any exported PDF or PNG yet.
    pub fn load_deck_json(&mut self, raw: &str) -> Result<(), serde_json::Error> {
        let deck: BoardDeck = serde_json::from_str(raw)?;
        self.load_deck(deck).map_err(limit_err)
    }

    /// Validates and installs a multi-page [`BoardDeck`] into the engine without mutating `self`
    /// on error. Export tracking is cleared because recovered annotations may not exist in any
    /// exported PDF or PNG yet.
    pub(crate) fn load_deck(&mut self, mut deck: BoardDeck) -> Result<(), &'static str> {
        if deck.schema_version != BoardDeck::CURRENT_SCHEMA_VERSION {
            return Err("unsupported board deck schema_version");
        }
        if deck.pages.is_empty() || deck.pages.len() > MAX_PAGES {
            return Err("invalid page count in board deck");
        }
        if deck.active_page_index >= deck.pages.len() {
            return Err("active_page_index out of range in board deck");
        }

        let mut total_points = 0usize;
        for doc in &deck.pages {
            validate_board_document_finite(doc)?;
            validate_board_document_limits(doc)?;
            for stroke in &doc.strokes {
                total_points = total_points.saturating_add(stroke.points.len());
                if total_points > MAX_LOAD_TOTAL_POINTS {
                    return Err("too many stroke points in board deck");
                }
            }
        }

        repair_deck_ids(&mut deck.pages);
        for doc in &mut deck.pages {
            sanitize_and_recompute_doc(doc);
        }

        let mut max_id = 0u64;
        let mut page_states = Vec::with_capacity(deck.pages.len());
        for doc in deck.pages {
            max_id = max_id.max(max_doc_id(&doc));
            let next_step_number = doc
                .steps
                .iter()
                .map(|s| s.number)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            page_states.push(BoardPageState {
                doc,
                history: HistoryStack::new(self.max_undo_depth),
                next_step_number,
            });
        }

        let active_idx = deck.active_page_index;
        let placeholder = BoardDocument::new(page_states[active_idx].doc.monitor);
        let active_doc = std::mem::replace(&mut page_states[active_idx].doc, placeholder);
        let active_history = std::mem::replace(
            &mut page_states[active_idx].history,
            HistoryStack::new(self.max_undo_depth),
        );
        let active_next_step = std::mem::replace(&mut page_states[active_idx].next_step_number, 1);

        // `repair_deck_ids` keeps every id at or below `MAX_LOAD_ID`, so `+ 1` cannot overflow.
        self.next_id = self.next_id.max(max_id + 1);
        self.pages = page_states;
        self.active_page_index = active_idx;
        self.doc = active_doc;
        self.history = active_history;
        self.next_step_number = active_next_step;
        self.exported_ids.clear();
        self.exported_texts.clear();
        self.recount_fading();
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

/// Largest number of strokes a loaded board may hold.
pub const MAX_LOAD_STROKES: usize = 50_000;
/// Largest number of points in a single loaded stroke.
pub const MAX_LOAD_POINTS_PER_STROKE: usize = 100_000;
/// Largest total number of stroke points in a loaded board.
pub const MAX_LOAD_TOTAL_POINTS: usize = 2_000_000;
/// Largest number of shapes, texts or step badges (each) in a loaded board.
pub const MAX_LOAD_ITEMS: usize = 20_000;
/// Largest text item (markdown) length, in bytes, in a loaded board.
pub const MAX_LOAD_TEXT_BYTES: usize = 1024 * 1024;
/// Largest object id kept on load; larger or duplicate ids are renumbered (keeps `alloc_id` far from overflow).
pub const MAX_LOAD_ID: u64 = u32::MAX as u64;
/// Coordinates outside `[-COORD_LIMIT, COORD_LIMIT]` (normalized units) are rejected on load.
pub const LOAD_COORD_LIMIT: f32 = 16.0;

/// Id and fading flag of every stroke, shape and badge in `doc`. Ids are never reused within a
/// board.
fn fixed_ids(doc: &BoardDocument) -> impl Iterator<Item = (u64, bool)> {
    let strokes = doc.strokes.iter().map(|x| (x.id, x.fading));
    let shapes = doc.shapes.iter().map(|x| (x.id, x.fading));
    let steps = doc.steps.iter().map(|x| (x.id, x.fading));
    strokes.chain(shapes).chain(steps)
}

/// Whether `a` and `b` are the same text block and look the same in a file.
fn same_text(a: &TextItem, b: &TextItem) -> bool {
    a.id == b.id
        && a.markdown == b.markdown
        && a.pos == b.pos
        && a.color == b.color
        && a.font_size_dip == b.font_size_dip
        && a.font_family == b.font_family
        && (a.bold, a.italic, a.background_pill) == (b.bold, b.italic, b.background_pill)
}

fn limit_err(msg: &str) -> serde_json::Error {
    <serde_json::Error as serde::de::Error>::custom(msg.to_string())
}

fn check_opacity(opacity: f32) -> Result<(), &'static str> {
    if (0.0..=1.0).contains(&opacity) {
        Ok(())
    } else {
        Err("opacity out of range in board document")
    }
}

fn coord_ok(v: f32) -> bool {
    (-LOAD_COORD_LIMIT..=LOAD_COORD_LIMIT).contains(&v)
}

/// Rejects documents whose sizes, coordinates or opacities are outside what the engine can safely
/// hold (counts and text length caps, range checks). Bad ids are repaired, not rejected.
fn validate_board_document_limits(doc: &BoardDocument) -> Result<(), &'static str> {
    if doc.strokes.len() > MAX_LOAD_STROKES
        || doc.shapes.len() > MAX_LOAD_ITEMS
        || doc.texts.len() > MAX_LOAD_ITEMS
        || doc.steps.len() > MAX_LOAD_ITEMS
    {
        return Err("too many items in board document");
    }
    let mut total_points = 0usize;
    for stroke in &doc.strokes {
        if stroke.points.len() > MAX_LOAD_POINTS_PER_STROKE {
            return Err("stroke has too many points in board document");
        }
        total_points += stroke.points.len();
        if total_points > MAX_LOAD_TOTAL_POINTS {
            return Err("too many stroke points in board document");
        }
        check_opacity(stroke.opacity)?;
        if stroke
            .points
            .iter()
            .any(|p| !coord_ok(p.x) || !coord_ok(p.y))
        {
            return Err("stroke coordinate out of range in board document");
        }
    }
    for shape in &doc.shapes {
        if !coord_ok(shape.start.0)
            || !coord_ok(shape.start.1)
            || !coord_ok(shape.end.0)
            || !coord_ok(shape.end.1)
        {
            return Err("shape coordinate out of range in board document");
        }
        check_opacity(shape.opacity)?;
    }
    for text in &doc.texts {
        if text.markdown.len() > MAX_LOAD_TEXT_BYTES {
            return Err("text too long in board document");
        }
        if !coord_ok(text.pos.0) || !coord_ok(text.pos.1) {
            return Err("text position out of range in board document");
        }
        check_opacity(text.opacity)?;
    }
    for step in &doc.steps {
        if !coord_ok(step.pos.0) || !coord_ok(step.pos.1) {
            return Err("step position out of range in board document");
        }
        check_opacity(step.opacity)?;
    }
    Ok(())
}

/// Ids above `MAX_LOAD_ID` or repeated within one collection cannot be honored as-is, but the
/// items themselves are valid user content: renumber every item (1..) instead of refusing the
/// whole board. Nothing references item ids across items and history is cleared on load.
fn repair_board_document_ids(doc: &mut BoardDocument) {
    use std::collections::HashSet;
    fn needs_repair(ids: impl Iterator<Item = u64>) -> bool {
        let mut seen = HashSet::new();
        ids.into_iter()
            .any(|id| id > MAX_LOAD_ID || !seen.insert(id))
    }
    if !(needs_repair(doc.strokes.iter().map(|s| s.id))
        || needs_repair(doc.shapes.iter().map(|s| s.id))
        || needs_repair(doc.texts.iter().map(|t| t.id))
        || needs_repair(doc.steps.iter().map(|s| s.id)))
    {
        return;
    }
    // Counts are capped by `validate_board_document_limits`, so `next` stays far below `MAX_LOAD_ID`.
    let mut next = 1u64;
    let mut fresh = || {
        let id = next;
        next += 1;
        id
    };
    // Creation order is lost here, so Redacts are numbered last: they keep covering everything.
    let redact = |s: &&mut ShapeItem| s.kind == ShapeKind::Redact;
    doc.strokes.iter_mut().for_each(|s| s.id = fresh());
    doc.shapes
        .iter_mut()
        .filter(|s| !redact(s))
        .for_each(|s| s.id = fresh());
    doc.texts.iter_mut().for_each(|t| t.id = fresh());
    doc.steps.iter_mut().for_each(|s| s.id = fresh());
    doc.shapes
        .iter_mut()
        .filter(redact)
        .for_each(|s| s.id = fresh());
}

fn sanitize_and_recompute_doc(doc: &mut BoardDocument) {
    for text in &mut doc.texts {
        text.font_family = sanitize_font_family(&text.font_family);
        text.font_size_dip = crate::model::clamp_finite_range(
            text.font_size_dip,
            18.0,
            crate::model::MIN_TEXT_FONT_SIZE_DIP,
            crate::model::MAX_TEXT_FONT_SIZE_DIP,
        );
    }
    for stroke in &mut doc.strokes {
        stroke.base_width_dip = stroke
            .base_width_dip
            .clamp(0.0, crate::model::MAX_STROKE_WIDTH_DIP);
    }
    for shape in &mut doc.shapes {
        shape.width_dip = crate::model::clamp_width_dip(shape.width_dip);
    }
    for step in &mut doc.steps {
        step.radius_dip = crate::model::clamp_finite_range(
            step.radius_dip,
            14.0,
            crate::model::MIN_STEP_RADIUS_DIP,
            crate::model::MAX_STEP_RADIUS_DIP,
        );
    }
    doc.recompute_all_bounds();
}

fn max_doc_id(doc: &BoardDocument) -> u64 {
    let max_stroke_id = doc.strokes.iter().map(|s| s.id).max().unwrap_or(0);
    let max_shape_id = doc.shapes.iter().map(|s| s.id).max().unwrap_or(0);
    let max_text_id = doc.texts.iter().map(|t| t.id).max().unwrap_or(0);
    let max_step_id = doc.steps.iter().map(|s| s.id).max().unwrap_or(0);
    max_stroke_id
        .max(max_shape_id)
        .max(max_text_id)
        .max(max_step_id)
}

/// Ensures every item id across the entire deck is at most `MAX_LOAD_ID` and globally unique so
/// `export_deck` / `exported_ids` cannot collide between pages. Keeps `Redact` shapes numbered last
/// on each page so they continue covering earlier items after repair.
fn repair_deck_ids(pages: &mut [BoardDocument]) {
    use std::collections::HashSet;
    let mut seen = HashSet::new();
    let needs_repair = pages.iter().any(|doc| {
        doc.strokes
            .iter()
            .map(|s| s.id)
            .chain(doc.shapes.iter().map(|s| s.id))
            .chain(doc.texts.iter().map(|t| t.id))
            .chain(doc.steps.iter().map(|s| s.id))
            .any(|id| id > MAX_LOAD_ID || !seen.insert(id))
    });
    if !needs_repair {
        return;
    }
    let mut next = 1u64;
    let mut fresh = || {
        let id = next;
        next += 1;
        id
    };
    let redact = |s: &&mut ShapeItem| s.kind == ShapeKind::Redact;
    for doc in pages {
        doc.strokes.iter_mut().for_each(|s| s.id = fresh());
        doc.shapes
            .iter_mut()
            .filter(|s| !redact(s))
            .for_each(|s| s.id = fresh());
        doc.texts.iter_mut().for_each(|t| t.id = fresh());
        doc.steps.iter_mut().for_each(|s| s.id = fresh());
        doc.shapes
            .iter_mut()
            .filter(redact)
            .for_each(|s| s.id = fresh());
    }
}

fn validate_board_document_finite(doc: &BoardDocument) -> Result<(), &'static str> {
    if !doc.monitor.dpi_scale.is_finite() {
        return Err("non-finite monitor dpi_scale in board document");
    }
    for stroke in &doc.strokes {
        if !stroke.base_width_dip.is_finite()
            || !stroke.opacity.is_finite()
            || !stroke.rainbow_seed_deg.is_finite()
        {
            return Err("non-finite stroke value in board document");
        }
        for pt in &stroke.points {
            if !pt.x.is_finite()
                || !pt.y.is_finite()
                || !pt.pressure.is_finite()
                || !pt.tilt_x.is_finite()
                || !pt.tilt_y.is_finite()
            {
                return Err("non-finite stroke point value in board document");
            }
        }
    }
    for shape in &doc.shapes {
        if !shape.width_dip.is_finite()
            || !shape.opacity.is_finite()
            || !shape.start.0.is_finite()
            || !shape.start.1.is_finite()
            || !shape.end.0.is_finite()
            || !shape.end.1.is_finite()
            || !shape.bounds.min_x.is_finite()
            || !shape.bounds.min_y.is_finite()
            || !shape.bounds.max_x.is_finite()
            || !shape.bounds.max_y.is_finite()
        {
            return Err("non-finite shape value in board document");
        }
    }
    for text in &doc.texts {
        if !text.pos.0.is_finite()
            || !text.pos.1.is_finite()
            || !text.font_size_dip.is_finite()
            || !text.opacity.is_finite()
            || !text.bounds.min_x.is_finite()
            || !text.bounds.min_y.is_finite()
            || !text.bounds.max_x.is_finite()
            || !text.bounds.max_y.is_finite()
        {
            return Err("non-finite text value in board document");
        }
    }
    for step in &doc.steps {
        if !step.pos.0.is_finite()
            || !step.pos.1.is_finite()
            || !step.radius_dip.is_finite()
            || !step.opacity.is_finite()
        {
            return Err("non-finite step badge value in board document");
        }
    }
    Ok(())
}

fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(byte_idx, _)| byte_idx)
        .unwrap_or(s.len())
}

#[inline]
fn doc_norm_to_screen(zoom_scale: f32, zoom_center: (f32, f32), nx: f32, ny: f32) -> (f32, f32) {
    if zoom_scale > 1.001 {
        (
            zoom_center.0 + (nx - zoom_center.0) * zoom_scale,
            zoom_center.1 + (ny - zoom_center.1) * zoom_scale,
        )
    } else {
        (nx, ny)
    }
}

fn push_stroke_point_incremental(stroke: &mut Stroke, filtered: PointSample) {
    let fx = filtered.x;
    let fy = filtered.y;
    stroke.bounds.expand_point(fx, fy);
    stroke.points.push(filtered);
    let new_len = stroke.points.len();
    if let Some(last) = stroke.chunks.last_mut() {
        if (last.end_idx - last.start_idx) < CHUNK_SIZE as u32 {
            last.end_idx = new_len as u32;
            last.bounds.expand_point(fx, fy);
        } else {
            let new_start = (last.end_idx as usize).saturating_sub(1);
            let mut chunk_bounds = Aabb2D::EMPTY;
            let prev_p = &stroke.points[new_start];
            chunk_bounds.expand_point(prev_p.x, prev_p.y);
            chunk_bounds.expand_point(fx, fy);
            stroke.chunks.push(SegmentChunk {
                start_idx: new_start as u32,
                end_idx: new_len as u32,
                bounds: chunk_bounds,
            });
        }
    } else {
        stroke.recompute_bounds();
    }
}

fn mark_aabb_dirty_zoomed(
    monitor: &MonitorRect,
    tiles: &mut TileGrid,
    bounds: Aabb2D,
    pad_px: f32,
    zoom_scale: f32,
    zoom_center: (f32, f32),
) {
    if !bounds.is_valid() {
        return;
    }
    let (s0x, s0y) = doc_norm_to_screen(zoom_scale, zoom_center, bounds.min_x, bounds.min_y);
    let (s1x, s1y) = doc_norm_to_screen(zoom_scale, zoom_center, bounds.max_x, bounds.max_y);
    let (x0, y0) = monitor.normalized_to_physical(s0x, s0y);
    let (x1, y1) = monitor.normalized_to_physical(s1x, s1y);
    tiles.mark_rect_f32(x0, y0, x1, y1, pad_px * zoom_scale.max(1.0));
}

fn mark_aabb_dirty_in(monitor: &MonitorRect, tiles: &mut TileGrid, bounds: Aabb2D, pad_px: f32) {
    mark_aabb_dirty_zoomed(monitor, tiles, bounds, pad_px, 1.0, (0.5, 0.5));
}

fn mark_stroke_dirty_with_mult(
    monitor: &MonitorRect,
    tiles: &mut TileGrid,
    stroke: &Stroke,
    tilt_mult: f32,
) {
    mark_stroke_dirty_zoomed(monitor, tiles, stroke, tilt_mult, 1.0, (0.5, 0.5));
}

fn mark_stroke_dirty_zoomed(
    monitor: &MonitorRect,
    tiles: &mut TileGrid,
    stroke: &Stroke,
    tilt_mult: f32,
    zoom_scale: f32,
    zoom_center: (f32, f32),
) {
    let base_r = (stroke.base_width_dip * 0.5 * monitor.dpi_scale).max(4.0);
    let pad_px = base_r
        * tilt_mult.clamp(1.0, 3.0)
        * if stroke.tool == ToolKind::Laser {
            2.0
        } else {
            1.0
        };
    if !stroke.chunks.is_empty() {
        for chunk in &stroke.chunks {
            mark_aabb_dirty_zoomed(
                monitor,
                tiles,
                chunk.bounds,
                pad_px,
                zoom_scale,
                zoom_center,
            );
        }
        return;
    }
    let scale = zoom_scale.max(1.0);
    if stroke.points.len() == 1 {
        let (sx, sy) = doc_norm_to_screen(
            zoom_scale,
            zoom_center,
            stroke.points[0].x,
            stroke.points[0].y,
        );
        let (px, py) = monitor.normalized_to_physical(sx, sy);
        tiles.mark_segment_px(px, py, px, py, pad_px * scale);
        return;
    }
    for pair in stroke.points.windows(2) {
        let (sx0, sy0) = doc_norm_to_screen(zoom_scale, zoom_center, pair[0].x, pair[0].y);
        let (sx1, sy1) = doc_norm_to_screen(zoom_scale, zoom_center, pair[1].x, pair[1].y);
        let (x0, y0) = monitor.normalized_to_physical(sx0, sy0);
        let (x1, y1) = monitor.normalized_to_physical(sx1, sy1);
        tiles.mark_segment_px(x0, y0, x1, y1, pad_px * scale);
    }
}

fn mark_shape_dirty_zoomed(
    monitor: &MonitorRect,
    tiles: &mut TileGrid,
    shape: &ShapeItem,
    zoom_scale: f32,
    zoom_center: (f32, f32),
) {
    let width_dip = crate::model::clamp_width_dip(shape.width_dip);
    let arrow_pad = if shape.kind == ShapeKind::Arrow {
        (width_dip * 3.5).max(12.0) * monitor.dpi_scale
    } else {
        0.0
    };
    let r = (((width_dip * 2.0 * monitor.dpi_scale).max(8.0) + arrow_pad) * zoom_scale.max(1.0))
        .min(1_000_000.0);
    let (s0x, s0y) = doc_norm_to_screen(zoom_scale, zoom_center, shape.start.0, shape.start.1);
    let (s1x, s1y) = doc_norm_to_screen(zoom_scale, zoom_center, shape.end.0, shape.end.1);
    let (x0, y0) = monitor.normalized_to_physical(s0x, s0y);
    let (x1, y1) = monitor.normalized_to_physical(s1x, s1y);
    tiles.mark_rect_f32(x0, y0, x1, y1, r);
}

fn mark_shape_dirty_in(monitor: &MonitorRect, tiles: &mut TileGrid, shape: &ShapeItem) {
    mark_shape_dirty_zoomed(monitor, tiles, shape, 1.0, (0.5, 0.5));
}

fn mark_text_dirty_zoomed(
    monitor: &MonitorRect,
    tiles: &mut TileGrid,
    text: &TextItem,
    zoom_scale: f32,
    zoom_center: (f32, f32),
) {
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
    mark_aabb_dirty_zoomed(
        monitor,
        tiles,
        bounds,
        8.0 * monitor.dpi_scale,
        zoom_scale,
        zoom_center,
    );
}

fn mark_text_dirty_in(monitor: &MonitorRect, tiles: &mut TileGrid, text: &TextItem) {
    mark_text_dirty_zoomed(monitor, tiles, text, 1.0, (0.5, 0.5));
}

fn mark_step_dirty_zoomed(
    monitor: &MonitorRect,
    tiles: &mut TileGrid,
    step: &StepBadgeItem,
    zoom_scale: f32,
    zoom_center: (f32, f32),
) {
    let (sx, sy) = doc_norm_to_screen(zoom_scale, zoom_center, step.pos.0, step.pos.1);
    let (px, py) = monitor.normalized_to_physical(sx, sy);
    let radius_dip = crate::model::clamp_finite_range(
        step.radius_dip,
        14.0,
        crate::model::MIN_STEP_RADIUS_DIP,
        crate::model::MAX_STEP_RADIUS_DIP,
    );
    let r_px =
        (((radius_dip * monitor.dpi_scale).max(6.0) + 4.0) * zoom_scale.max(1.0)).min(1_000_000.0);
    tiles.mark_rect_f32(px, py, px, py, r_px);
}

fn mark_step_dirty_in(monitor: &MonitorRect, tiles: &mut TileGrid, step: &StepBadgeItem) {
    mark_step_dirty_zoomed(monitor, tiles, step, 1.0, (0.5, 0.5));
}

fn aabb_contains_xy(bounds: &Aabb2D, x: f32, y: f32, pad_x: f32, pad_y: f32) -> bool {
    bounds.is_valid()
        && x >= bounds.min_x - pad_x
        && x <= bounds.max_x + pad_x
        && y >= bounds.min_y - pad_y
        && y <= bounds.max_y + pad_y
}

fn stroke_hits_point(
    stroke: &Stroke,
    px: f32,
    py: f32,
    threshold_norm: f32,
    w_dip: f32,
    h_dip: f32,
) -> bool {
    if stroke.points.is_empty() {
        return false;
    }
    let threshold_dip = threshold_norm * w_dip.max(h_dip);
    let thr_sq = threshold_dip * threshold_dip;
    let pad_x = threshold_dip / w_dip;
    let pad_y = threshold_dip / h_dip;

    if stroke.bounds.is_valid() && !aabb_contains_xy(&stroke.bounds, px, py, pad_x, pad_y) {
        return false;
    }

    let qx = px * w_dip;
    let qy = py * h_dip;

    if stroke.points.len() == 1 {
        let dx = stroke.points[0].x * w_dip - qx;
        let dy = stroke.points[0].y * h_dip - qy;
        return dx * dx + dy * dy <= thr_sq;
    }

    if !stroke.chunks.is_empty() {
        for chunk in &stroke.chunks {
            if !aabb_contains_xy(&chunk.bounds, px, py, pad_x, pad_y) {
                continue;
            }
            let start = chunk.start_idx as usize;
            let end = (chunk.end_idx as usize).min(stroke.points.len());
            if end <= start {
                continue;
            }
            if end - start == 1 {
                let dx = stroke.points[start].x * w_dip - qx;
                let dy = stroke.points[start].y * h_dip - qy;
                if dx * dx + dy * dy <= thr_sq {
                    return true;
                }
            } else {
                for pair in stroke.points[start..end].windows(2) {
                    if point_to_segment_dist_sq(
                        qx,
                        qy,
                        pair[0].x * w_dip,
                        pair[0].y * h_dip,
                        pair[1].x * w_dip,
                        pair[1].y * h_dip,
                    ) <= thr_sq
                    {
                        return true;
                    }
                }
            }
        }
        return false;
    }

    stroke.points.windows(2).any(|pair| {
        point_to_segment_dist_sq(
            qx,
            qy,
            pair[0].x * w_dip,
            pair[0].y * h_dip,
            pair[1].x * w_dip,
            pair[1].y * h_dip,
        ) <= thr_sq
    })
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

fn shape_hits_point(
    shape: &ShapeItem,
    px: f32,
    py: f32,
    threshold_norm: f32,
    w_dip: f32,
    h_dip: f32,
) -> bool {
    let threshold_dip = threshold_norm * w_dip.max(h_dip);
    let thr_sq_dip = threshold_dip * threshold_dip;
    let pad_x = threshold_dip / w_dip.max(1.0);
    let pad_y = threshold_dip / h_dip.max(1.0);
    let bounds = if shape.bounds.is_valid() {
        shape.bounds
    } else {
        Aabb2D::from_points(shape.start.0, shape.start.1, shape.end.0, shape.end.1)
    };
    if !aabb_contains_xy(&bounds, px, py, pad_x, pad_y) {
        return false;
    }
    let qx = px * w_dip;
    let qy = py * h_dip;
    let sx0 = shape.start.0 * w_dip;
    let sy0 = shape.start.1 * h_dip;
    let sx1 = shape.end.0 * w_dip;
    let sy1 = shape.end.1 * h_dip;
    match shape.kind {
        ShapeKind::Line | ShapeKind::Arrow => {
            point_to_segment_dist_sq(qx, qy, sx0, sy0, sx1, sy1) <= thr_sq_dip
        }
        ShapeKind::Rect | ShapeKind::Redact => {
            if shape.filled || shape.kind == ShapeKind::Redact {
                return true;
            }
            let min_x = sx0.min(sx1);
            let max_x = sx0.max(sx1);
            let min_y = sy0.min(sy1);
            let max_y = sy0.max(sy1);
            point_to_segment_dist_sq(qx, qy, min_x, min_y, max_x, min_y) <= thr_sq_dip
                || point_to_segment_dist_sq(qx, qy, max_x, min_y, max_x, max_y) <= thr_sq_dip
                || point_to_segment_dist_sq(qx, qy, max_x, max_y, min_x, max_y) <= thr_sq_dip
                || point_to_segment_dist_sq(qx, qy, min_x, max_y, min_x, min_y) <= thr_sq_dip
        }
        ShapeKind::Ellipse => {
            let cx = (sx0 + sx1) * 0.5;
            let cy = (sy0 + sy1) * 0.5;
            let rx = ((sx1 - sx0).abs() * 0.5).max(1.0);
            let ry = ((sy1 - sy0).abs() * 0.5).max(1.0);
            let nx = (qx - cx) / rx;
            let ny = (qy - cy) / ry;
            let dist = (nx * nx + ny * ny).sqrt();
            let tol = threshold_dip / rx.min(ry);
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
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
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

        // Shift-constrained Rect becomes a square in DIP space (NOT equal normalized deltas on 1920x1080)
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
        let dx_norm = (rect.end.0 - rect.start.0).abs();
        let dy_norm = (rect.end.1 - rect.start.1).abs();
        let dx_dip = dx_norm * 1920.0;
        let dy_dip = dy_norm * 1080.0;
        assert!(
            (dx_dip - dy_dip).abs() < 1e-2,
            "expected square DIP aspect ratio, got {dx_dip}x{dy_dip}"
        );
        assert!(
            (dx_norm - dy_norm).abs() > 0.1,
            "normalized deltas must differ on 16:9 monitor, got dx={dx_norm}, dy={dy_norm}"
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

    fn draw_stroke(engine: &mut CapInkEngine, x: f32, t0: u64) {
        for (phase, dx, t) in [
            (PointerPhase::Down, 0.0, t0),
            (PointerPhase::Move, 0.05, t0 + 1_000),
            (PointerPhase::Up, 0.1, t0 + 2_000),
        ] {
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                phase,
                PointSample::new(x + dx, 0.3 + dx, 0.5, t),
            );
        }
    }

    fn test_engine() -> CapInkEngine {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        CapInkEngine::new(mon, EngineConfig::default())
    }

    fn doc_json_with(engine: &CapInkEngine, f: impl FnOnce(&mut BoardDocument)) -> String {
        let mut doc = engine.doc.clone();
        f(&mut doc);
        serde_json::to_string(&doc).unwrap()
    }

    #[test]
    fn load_json_rejects_out_of_range_values() {
        let mut engine = test_engine();
        draw_stroke(&mut engine, 0.2, 1_000);
        draw_stroke(&mut engine, 0.4, 10_000);
        assert_eq!(engine.doc.strokes.len(), 2);

        let far = doc_json_with(&engine, |d| d.strokes[0].points[0].x = 1e30);
        assert!(engine.load_json(&far).is_err());
        let opaque = doc_json_with(&engine, |d| d.strokes[0].opacity = 2.0);
        assert!(engine.load_json(&opaque).is_err());

        // A rejected load leaves the live document untouched and ids keep increasing.
        assert_eq!(engine.doc.strokes.len(), 2);
        let ok = doc_json_with(&engine, |_| {});
        engine.load_json(&ok).unwrap();
        draw_stroke(&mut engine, 0.6, 20_000);
        let ids: Vec<u64> = engine.doc.strokes.iter().map(|s| s.id).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "ids must stay unique: {ids:?}");
    }

    #[test]
    fn load_json_repairs_huge_and_duplicate_ids_instead_of_refusing_the_board() {
        let mut engine = test_engine();
        draw_stroke(&mut engine, 0.2, 1_000);
        draw_stroke(&mut engine, 0.4, 10_000);
        draw_stroke(&mut engine, 0.6, 20_000);
        let bad = doc_json_with(&engine, |d| {
            d.strokes[0].id = u64::MAX;
            d.strokes[2].id = d.strokes[1].id;
        });
        engine.load_json(&bad).unwrap();
        assert_eq!(engine.doc.strokes.len(), 3, "no user content dropped");
        draw_stroke(&mut engine, 0.8, 30_000);
        let ids: Vec<u64> = engine.doc.strokes.iter().map(|s| s.id).collect();
        assert!(ids.iter().all(|&id| id <= MAX_LOAD_ID), "{ids:?}");
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "ids must be unique: {ids:?}");
        // A board that the engine itself saved round-trips, even with a long text block.
        engine.add_text_block((0.5, 0.5), 18.0, "x".repeat(200 * 1024));
        let saved = engine.save_json().unwrap();
        engine.load_json(&saved).unwrap();
        assert_eq!(engine.doc.texts.len(), 1);
    }

    #[test]
    fn load_json_enforces_count_and_text_caps() {
        let mut engine = test_engine();
        draw_stroke(&mut engine, 0.2, 1_000);
        let base = engine.doc.strokes[0].clone();
        let too_many = doc_json_with(&engine, |d| {
            d.strokes = (0..=MAX_LOAD_STROKES as u64)
                .map(|i| {
                    let mut s = base.clone();
                    s.id = i + 1;
                    s
                })
                .collect();
        });
        assert!(engine.load_json(&too_many).is_err());
        let long_points = doc_json_with(&engine, |d| {
            let p = d.strokes[0].points[0];
            d.strokes[0].points = vec![p; MAX_LOAD_POINTS_PER_STROKE + 1];
        });
        assert!(engine.load_json(&long_points).is_err());
        engine.add_text_block((0.5, 0.5), 18.0, "hi".into());
        let long_text = doc_json_with(&engine, |d| {
            d.texts[0].markdown = "x".repeat(MAX_LOAD_TEXT_BYTES + 1);
        });
        assert!(engine.load_json(&long_text).is_err());
    }

    #[test]
    fn load_json_recounts_fading_annotations_and_tick_expires_them() {
        let mut engine = test_engine();
        let raw = doc_json_with(&engine, |d| {
            let stroke = |id: u64, fading: bool| {
                let mut s = Stroke {
                    id,
                    fading,
                    ..Default::default()
                };
                s.points = vec![PointSample::new(0.2, 0.2, 0.5, 0)];
                s
            };
            d.strokes = vec![stroke(1, true), stroke(2, false)];
            d.shapes = vec![
                ShapeItem {
                    id: 3,
                    fading: true,
                    start: (0.1, 0.1),
                    end: (0.3, 0.3),
                    ..Default::default()
                },
                ShapeItem {
                    id: 4,
                    start: (0.5, 0.5),
                    end: (0.6, 0.6),
                    ..Default::default()
                },
            ];
            d.texts = vec![
                TextItem {
                    id: 5,
                    fading: true,
                    markdown: "fade".into(),
                    ..Default::default()
                },
                TextItem {
                    id: 6,
                    markdown: "stay".into(),
                    ..Default::default()
                },
            ];
            d.steps = vec![
                StepBadgeItem {
                    id: 7,
                    number: 1,
                    fading: true,
                    ..Default::default()
                },
                StepBadgeItem {
                    id: 8,
                    number: 2,
                    ..Default::default()
                },
            ];
        });

        engine.load_json(&raw).unwrap();
        assert_eq!(engine.fading_stroke_count, 1);
        assert_eq!(engine.fading_item_count, 3);
        assert!(engine.has_active_animations());

        // Loaded fading annotations expire on tick; non-fading ones stay untouched.
        assert!(engine.tick(1_000_000)); // mid fade: opacities change
        assert!(engine.tick(2_200_000)); // age >= lifetime: fading items removed
        assert_eq!(engine.doc.strokes.len(), 1);
        assert!(!engine.doc.strokes[0].fading);
        assert_eq!(engine.doc.shapes.len(), 1);
        assert!(!engine.doc.shapes[0].fading);
        assert_eq!(engine.doc.texts.len(), 1);
        assert_eq!(engine.doc.texts[0].markdown, "stay");
        assert_eq!(engine.doc.steps.len(), 1);
        assert_eq!(engine.doc.steps[0].number, 2);
        assert_eq!(engine.fading_stroke_count, 0);
        assert_eq!(engine.fading_item_count, 0);
        assert!(!engine.has_active_animations());
        assert!(!engine.tick(2_300_000)); // idle: zero repaints
    }

    #[test]
    fn load_json_without_fading_clears_previous_fading_state() {
        let mut engine = test_engine();
        // Seed every fading counter the engine tracks through its normal drawing path.
        engine.fading_ink_enabled = true;
        draw_stroke(&mut engine, 0.2, 1_000);
        engine.active_tool = ToolKind::Rect;
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 1.0, 10_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.4, 0.4, 1.0, 11_000),
        );
        engine.add_text_block((0.4, 0.4), 18.0, "fade".into());
        engine.active_tool = ToolKind::StepBadge;
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.5, 0.5, 1.0, 11_000),
        );
        engine.begin_text_edit((0.6, 0.6));
        assert_eq!(engine.fading_stroke_count, 1);
        assert_eq!(engine.fading_item_count, 3);
        assert!(engine.has_active_animations());

        // Replace the board with the same annotations marked non-fading.
        let non_fading = doc_json_with(&engine, |d| {
            for s in &mut d.strokes {
                s.fading = false;
            }
            for s in &mut d.shapes {
                s.fading = false;
            }
            for t in &mut d.texts {
                t.fading = false;
            }
            for b in &mut d.steps {
                b.fading = false;
            }
        });
        engine.load_json(&non_fading).unwrap();
        assert_eq!(engine.fading_stroke_count, 0);
        assert_eq!(engine.fading_item_count, 0);
        assert!(!engine.has_active_animations());
        assert!(!engine.tick(10_000_000)); // P01: idle board must not repaint
        assert!(engine.active_stroke().is_none());
        assert!(engine.active_text_session().is_none());
        assert!(!engine.undo());
        assert!(!engine.redo());
    }

    #[test]
    fn switch_page_commits_the_in_progress_stroke_so_undo_returns_to_it() {
        let mut engine = test_engine();
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.4, 0.4, 0.5, 2_000),
        );
        assert!(engine.active_stroke().is_some());
        engine.add_page();
        assert!(engine.active_stroke().is_none());
        assert!(engine.doc.strokes.is_empty(), "new page starts empty");
        assert!(engine.switch_page(0));
        assert_eq!(
            engine.doc.strokes.len(),
            1,
            "stroke survived the page switch"
        );
        assert!(engine.undo(), "the stroke is in the history of its page");
        assert!(engine.doc.strokes.is_empty());
    }

    #[test]
    fn second_pen_down_keeps_the_first_contacts_stroke() {
        let mut engine = test_engine();
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.3, 0.3, 0.5, 2_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.7, 0.7, 0.5, 3_000),
        );
        assert_eq!(engine.doc.strokes.len(), 1, "first stroke committed");
        assert!(engine.active_stroke().is_some(), "second stroke started");
        assert!(engine.undo());
        assert!(engine.doc.strokes.is_empty());
    }

    #[test]
    fn non_finite_up_commits_the_stroke_instead_of_leaving_ghost_tiles() {
        let mut engine = test_engine();
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.3, 0.3, 0.5, 2_000),
        );
        // `PointSample::new` would sanitize NaN to 0, so build the raw sample a driver could send.
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample {
                x: f32::NAN,
                y: f32::NAN,
                ..PointSample::new(0.0, 0.0, 0.5, 3_000)
            },
        );
        assert!(engine.active_stroke().is_none());
        assert_eq!(engine.doc.strokes.len(), 1);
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
        cfg.performance.max_undo_depth = 20;
        cfg.performance.max_worker_threads = 7;
        engine.apply_app_config(&cfg);
        assert_eq!(engine.config.max_worker_threads, 7);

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

        let _ = engine.take_dirty_tiles();
        assert!(!engine.has_dirty());
        engine.mark_all_dirty();
        assert!(engine.has_dirty());

        // New page must inherit configured max_undo_depth = 20
        let page_idx = engine.add_page();
        assert_eq!(page_idx, 1);
        engine.fading_ink_enabled = false;
        engine.active_tool = ToolKind::StepBadge;
        for i in 0..22u64 {
            engine.handle_pointer(
                PointerSource::Mouse,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.1 + (i as f32) * 0.02, 0.5, 0.5, 400_000 + i * 1_000),
            );
        }
        assert_eq!(engine.doc.steps.len(), 22);
        let mut undo_count = 0usize;
        while engine.undo() {
            undo_count += 1;
        }
        assert_eq!(undo_count, 20);
        assert_eq!(engine.doc.steps.len(), 2);
    }

    #[test]
    fn tools_highlighter_arrow_line_ellipse_and_shift_constraints_nonsquare() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        // Highlighter with opaque active_color -> a == 0x88 and highlighter width
        engine.active_tool = ToolKind::Highlighter;
        engine.active_color = ColorRgba::BLUE_ACCENT;
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.5, 1_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.2, 0.1, 0.5, 5_000),
        );
        assert_eq!(engine.doc.strokes[0].color.a, 0x88);
        assert_eq!(
            engine.doc.strokes[0].base_width_dip,
            engine.config.highlighter_width_dip
        );

        // Highlighter with non-255 active_color -> preserves existing alpha
        engine.active_color = ColorRgba::new(10, 200, 30, 0x44);
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.3, 0.1, 0.5, 10_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.4, 0.1, 0.5, 15_000),
        );
        assert_eq!(engine.doc.strokes[1].color.a, 0x44);

        // Line Move preview + dirty tiles + Shift 15-deg snapping (near horizontal -> 0 deg)
        engine.active_tool = ToolKind::Line;
        engine.active_color = ColorRgba::CORAL_RED;
        engine.handle_pointer_with_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 200_000),
            true,
            false,
        );
        let _ = engine.take_dirty_tiles();
        engine.handle_pointer_with_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.5, 0.21, 0.5, 205_000),
            true,
            false,
        );
        assert!(engine.active_shape_preview().is_some());
        assert!(!engine.take_dirty_tiles().is_empty());
        engine.handle_pointer_with_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.5, 0.21, 0.5, 210_000),
            true,
            false,
        );
        assert!(engine.active_shape_preview().is_none());
        let line = &engine.doc.shapes[0];
        assert_eq!(line.kind, ShapeKind::Line);
        assert!((line.end.1 - line.start.1).abs() < 1e-4);

        // Arrow Move preview + dirty tiles + Shift 15-deg snapping (near 30 deg in DIP space)
        engine.active_tool = ToolKind::Arrow;
        engine.handle_pointer_with_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.5, 0.5, 0.5, 220_000),
            true,
            false,
        );
        let _ = engine.take_dirty_tiles();
        // dx_dip = 192, dy_dip = 118 -> ~31.6 deg -> snaps to 30.0 deg
        engine.handle_pointer_with_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.6, 0.5 + 118.0 / 1080.0, 0.5, 225_000),
            true,
            false,
        );
        assert!(engine.active_shape_preview().is_some());
        assert!(!engine.take_dirty_tiles().is_empty());
        engine.handle_pointer_with_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.6, 0.5 + 118.0 / 1080.0, 0.5, 230_000),
            true,
            false,
        );
        let arrow = &engine.doc.shapes[1];
        assert_eq!(arrow.kind, ShapeKind::Arrow);
        let dx_dip = (arrow.end.0 - arrow.start.0) * 1920.0;
        let dy_dip = (arrow.end.1 - arrow.start.1) * 1080.0;
        let angle_deg = dy_dip.atan2(dx_dip).to_degrees();
        assert!(
            (angle_deg - 30.0).abs() < 0.1,
            "expected 30 deg snap, got {angle_deg}"
        );

        // Rect & Ellipse Shift drag up-left (dx < 0, dy < 0) preserves square DIP aspect ratio
        for tool in [ToolKind::Rect, ToolKind::Ellipse] {
            engine.active_tool = tool;
            engine.handle_pointer_with_mods(
                PointerSource::Mouse,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.7, 0.7, 0.5, 240_000),
                true,
                false,
            );
            engine.handle_pointer_with_mods(
                PointerSource::Mouse,
                PenButton::Primary,
                PointerPhase::Up,
                PointSample::new(0.55, 0.65, 0.5, 250_000),
                true,
                false,
            );
            let s = engine.doc.shapes.last().unwrap();
            let sdx = (s.end.0 - s.start.0) * 1920.0;
            let sdy = (s.end.1 - s.start.1) * 1080.0;
            assert!(sdx < 0.0 && sdy < 0.0);
            assert!((sdx.abs() - sdy.abs()).abs() < 1e-2);
            assert!(((s.end.0 - s.start.0).abs() - (s.end.1 - s.start.1).abs()).abs() > 0.05);
        }
    }

    #[test]
    fn spotlight_click_through_eraser_tip_and_raw_mode() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let total_tiles = crate::tiles::TileGrid::new(1920, 1080).total_tiles() as usize;

        // click_through = true ignores input and leaves stats unchanged
        engine.click_through = true;
        assert_eq!(
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.5, 0.5, 0.5, 1_000),
            ),
            PointerResolution::IgnoredClickThrough
        );
        assert_eq!(engine.stats.accepted_events, 0);
        assert_eq!(engine.stats.rejected_palm_events, 0);
        engine.click_through = false;

        // Spotlight Down -> all dirty; Move -> localized < total; Up -> all dirty; 2nd Up -> clean
        engine.active_tool = ToolKind::Spotlight;
        let _ = engine.take_dirty_tiles();
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.5, 0.5, 0.5, 2_000),
        );
        assert!(engine.spotlight_pos.is_some());
        assert_eq!(engine.take_dirty_tiles().len(), total_tiles);

        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.52, 0.52, 0.5, 3_000),
        );
        let move_tiles = engine.take_dirty_tiles().len();
        assert!(move_tiles > 0 && move_tiles < total_tiles);

        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.52, 0.52, 0.5, 4_000),
        );
        assert!(engine.spotlight_pos.is_none());
        assert_eq!(engine.take_dirty_tiles().len(), total_tiles);

        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.52, 0.52, 0.5, 5_000),
        );
        assert!(!engine.has_dirty());

        // Raw mode (smoothing_enabled = false) keeps exact unfiltered coordinates
        let mut cfg = AppConfig::default();
        cfg.input.smoothing_enabled = false;
        engine.apply_app_config(&cfg);
        engine.active_tool = ToolKind::Pen;
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.10, 0.20, 0.5, 10_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.30, 0.40, 0.5, 18_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.50, 0.60, 0.5, 26_000),
        );
        assert_eq!(engine.doc.strokes.len(), 1);
        let pts = &engine.doc.strokes[0].points;
        assert_eq!((pts[0].x, pts[0].y), (0.10, 0.20));
        assert_eq!((pts[1].x, pts[1].y), (0.30, 0.40));
        assert_eq!((pts[2].x, pts[2].y), (0.50, 0.60));

        // PenButton::EraserTip erases while active_tool == Pen
        assert_eq!(engine.active_tool, ToolKind::Pen);
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::EraserTip,
            PointerPhase::Down,
            PointSample::new(0.30, 0.40, 0.5, 30_000),
        );
        assert!(engine.doc.strokes.is_empty());
    }

    #[test]
    fn eraser_geometry_hit_testing_and_fading_stroke_erasure() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        // Unfilled Rect: center miss, edge hit
        engine.active_tool = ToolKind::Rect;
        engine.shape_filled = false;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.6, 0.6, 0.5, 2_000),
        );
        engine.active_tool = ToolKind::EraserStroke;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.4, 0.4, 0.5, 3_000),
        );
        assert_eq!(engine.doc.shapes.len(), 1);
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.4, 0.5, 4_000),
        );
        assert!(engine.doc.shapes.is_empty());

        // Unfilled Ellipse: center miss, perimeter hit
        engine.active_tool = ToolKind::Ellipse;
        engine.shape_filled = false;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 5_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.6, 0.6, 0.5, 6_000),
        );
        engine.active_tool = ToolKind::EraserStroke;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.4, 0.4, 0.5, 7_000),
        );
        assert_eq!(engine.doc.shapes.len(), 1);
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.6, 0.4, 0.5, 8_000),
        );
        assert!(engine.doc.shapes.is_empty());

        // Filled Ellipse: center hit
        engine.active_tool = ToolKind::Ellipse;
        engine.shape_filled = true;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 9_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.6, 0.6, 0.5, 10_000),
        );
        engine.active_tool = ToolKind::EraserStroke;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.4, 0.4, 0.5, 11_000),
        );
        assert!(engine.doc.shapes.is_empty());

        // Line & Arrow: off-segment miss, midpoint hit
        for tool in [ToolKind::Line, ToolKind::Arrow] {
            engine.active_tool = tool;
            engine.handle_pointer(
                PointerSource::Mouse,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.1, 0.1, 0.5, 12_000),
            );
            engine.handle_pointer(
                PointerSource::Mouse,
                PenButton::Primary,
                PointerPhase::Up,
                PointSample::new(0.5, 0.1, 0.5, 13_000),
            );
            engine.active_tool = ToolKind::EraserStroke;
            engine.handle_pointer(
                PointerSource::Mouse,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.3, 0.2, 0.5, 14_000),
            );
            assert_eq!(engine.doc.shapes.len(), 1);
            engine.handle_pointer(
                PointerSource::Mouse,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.3, 0.1, 0.5, 15_000),
            );
            assert!(engine.doc.shapes.is_empty());
        }

        // EraserArea hits 0.03 dist where EraserStroke (0.02) misses
        engine.active_tool = ToolKind::Pen;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.5, 0.5, 0.5, 16_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.5, 0.5, 0.5, 17_000),
        );
        engine.active_tool = ToolKind::EraserStroke;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.53, 0.5, 0.5, 18_000),
        );
        assert_eq!(engine.doc.strokes.len(), 1);
        engine.active_tool = ToolKind::EraserArea;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.53, 0.5, 0.5, 19_000),
        );
        assert!(engine.doc.strokes.is_empty());

        // Switch to fresh page so undo stack is empty, then draw & erase a fading stroke
        let _ = engine.add_page();
        engine.active_tool = ToolKind::Laser;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.5, 0.5, 0.5, 20_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.6, 0.5, 0.5, 21_000),
        );
        assert!(engine.has_active_animations());

        engine.active_tool = ToolKind::EraserStroke;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.5, 0.5, 0.5, 22_000),
        );
        assert!(engine.doc.strokes.is_empty());
        assert!(!engine.has_active_animations());
        assert!(
            !engine.undo(),
            "erasing fading stroke must not push RemoveStroke"
        );
    }

    #[test]
    fn text_session_utf8_controls_cancel_autocommit_and_noop_guards() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        // No-session no-op safety
        engine.text_insert_char('a');
        engine.text_backspace();
        engine.text_newline();
        assert!(!engine.commit_text_edit());
        engine.cancel_text_edit();
        assert!(engine.active_text_session().is_none());
        assert!(engine.doc.texts.is_empty());

        // TextBlock Down opens session
        engine.active_tool = ToolKind::TextBlock;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.3, 0.5, 1_000),
        );
        assert!(engine.active_text_session().is_some());

        // Control chars (\t, \x07) ignored; UTF-8 'ñ' + '😀' + backspace removes '😀'
        engine.text_insert_char('\t');
        engine.text_insert_char('\x07');
        engine.text_insert_char('ñ');
        engine.text_insert_char('😀');
        {
            let s = engine.active_text_session().unwrap();
            assert_eq!(s.buffer, "ñ😀");
            assert_eq!(s.cursor_char_idx, 2);
        }
        engine.text_backspace();
        {
            let s = engine.active_text_session().unwrap();
            assert_eq!(s.buffer, "ñ");
            assert_eq!(s.cursor_char_idx, 1);
        }

        // Backspace to 0 and extra backspace at 0 are safe
        engine.text_backspace();
        engine.text_backspace();
        {
            let s = engine.active_text_session().unwrap();
            assert_eq!(s.buffer, "");
            assert_eq!(s.cursor_char_idx, 0);
        }

        // Whitespace-only commit returns false and adds no TextItem
        engine.text_insert_char(' ');
        engine.text_newline();
        assert!(!engine.commit_text_edit());
        assert!(engine.active_text_session().is_none());
        assert!(engine.doc.texts.is_empty());

        // cancel_text_edit discards non-empty buffer
        engine.begin_text_edit((0.1, 0.1));
        engine.text_insert_char('x');
        engine.cancel_text_edit();
        assert!(engine.active_text_session().is_none());
        assert!(engine.doc.texts.is_empty());

        // begin_text_edit auto-commits existing non-empty session
        engine.begin_text_edit((0.1, 0.1));
        engine.text_insert_char('A');
        engine.begin_text_edit((0.5, 0.5));
        assert_eq!(engine.doc.texts.len(), 1);
        assert_eq!(engine.doc.texts[0].markdown, "A");
        let next = engine.active_text_session().unwrap();
        assert_eq!(next.pos, (0.5, 0.5));
        assert!(next.buffer.is_empty());
    }

    #[test]
    fn undo_redo_all_ops_deck_switching_monitor_zoom_and_json_roundtrip() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        // Empty undo / redo / clear guards
        assert!(!engine.undo());
        assert!(!engine.redo());
        let rev0 = engine.committed_revision();
        engine.clear();
        assert_eq!(engine.committed_revision(), rev0);
        assert!(!engine.undo());

        // 1 & 2: AddStroke + RemoveStroke undo/redo
        engine.active_tool = ToolKind::Pen;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.5, 1_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.1, 0.1, 0.5, 2_000),
        );
        assert!(engine.undo());
        assert!(engine.doc.strokes.is_empty());
        assert!(engine.redo());
        assert_eq!(engine.doc.strokes.len(), 1);

        engine.active_tool = ToolKind::EraserStroke;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.5, 3_000),
        );
        assert!(engine.doc.strokes.is_empty());
        assert!(engine.undo()); // restores stroke
        assert_eq!(engine.doc.strokes.len(), 1);
        assert!(engine.redo()); // removes stroke again
        assert!(engine.doc.strokes.is_empty());
        assert!(engine.undo()); // keep stroke for ClearBoard

        // 3 & 4: AddShape + RemoveShape undo/redo
        engine.active_tool = ToolKind::Rect;
        engine.shape_filled = true;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.3, 0.3, 0.5, 4_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.4, 0.4, 0.5, 5_000),
        );
        assert!(engine.undo());
        assert!(engine.doc.shapes.is_empty());
        assert!(engine.redo());
        assert_eq!(engine.doc.shapes.len(), 1);

        engine.active_tool = ToolKind::EraserStroke;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.35, 0.35, 0.5, 6_000),
        );
        assert!(engine.doc.shapes.is_empty());
        assert!(engine.undo());
        assert_eq!(engine.doc.shapes.len(), 1);
        assert!(engine.redo());
        assert!(engine.doc.shapes.is_empty());
        assert!(engine.undo()); // keep shape for ClearBoard

        // 5 & 6: AddText + RemoveText undo/redo
        engine.add_text_block((0.6, 0.2), 16.0, "Note".into());
        assert!(engine.undo());
        assert!(engine.doc.texts.is_empty());
        assert!(engine.redo());
        assert_eq!(engine.doc.texts.len(), 1);

        engine.active_tool = ToolKind::EraserArea;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.61, 0.21, 0.5, 7_000),
        );
        assert!(engine.doc.texts.is_empty());
        assert!(engine.undo());
        assert_eq!(engine.doc.texts.len(), 1);
        assert!(engine.redo());
        assert!(engine.doc.texts.is_empty());
        assert!(engine.undo()); // keep text for ClearBoard

        // 7 & 8: AddStep + RemoveStep undo/redo
        engine.active_tool = ToolKind::StepBadge;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.8, 0.8, 0.5, 8_000),
        );
        assert!(engine.undo());
        assert!(engine.doc.steps.is_empty());
        assert!(engine.redo());
        assert_eq!(engine.doc.steps.len(), 1);

        engine.active_tool = ToolKind::EraserStroke;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.8, 0.8, 0.5, 9_000),
        );
        assert!(engine.doc.steps.is_empty());
        assert!(engine.undo());
        assert_eq!(engine.doc.steps.len(), 1);
        assert!(engine.redo());
        assert!(engine.doc.steps.is_empty());
        assert!(engine.undo()); // keep step for ClearBoard

        // 9: ClearBoard undo/redo
        engine.clear();
        assert!(
            engine.doc.strokes.is_empty()
                && engine.doc.shapes.is_empty()
                && engine.doc.texts.is_empty()
                && engine.doc.steps.is_empty()
        );
        assert!(engine.undo());
        assert_eq!(engine.doc.strokes.len(), 1);
        assert_eq!(engine.doc.shapes.len(), 1);
        assert_eq!(engine.doc.texts.len(), 1);
        assert_eq!(engine.doc.steps.len(), 1);
        assert!(engine.redo());
        assert!(
            engine.doc.strokes.is_empty()
                && engine.doc.shapes.is_empty()
                && engine.doc.texts.is_empty()
                && engine.doc.steps.is_empty()
        );
        assert!(engine.undo());

        // Zoom clamping
        engine.set_zoom(0.2, (-0.5, 1.5));
        assert_eq!(engine.zoom_scale, 1.0);
        assert_eq!(engine.zoom_center, (0.0, 1.0));
        engine.set_zoom(12.0, (0.4, 0.6));
        assert_eq!(engine.zoom_scale, 8.0);
        assert_eq!(engine.zoom_center, (0.4, 0.6));

        // set_board_mode & set_grid_style idempotency
        let _ = engine.take_dirty_tiles();
        let rev_before = engine.committed_revision();
        engine.set_board_mode(BoardMode::Transparent);
        engine.set_grid_style(GridStyle::Blank);
        assert_eq!(engine.committed_revision(), rev_before);
        assert!(!engine.has_dirty());

        engine.set_board_mode(BoardMode::Blackboard);
        assert_eq!(engine.committed_revision(), rev_before + 1);
        assert!(engine.has_dirty());
        let _ = engine.take_dirty_tiles();
        engine.set_grid_style(GridStyle::Grid);
        assert_eq!(engine.committed_revision(), rev_before + 2);
        assert!(engine.has_dirty());

        // Multi-page switching, OOB, boundaries, active cancellation, per-page animations, set_monitor
        assert!(!engine.prev_page());
        assert!(!engine.next_page());
        assert!(!engine.switch_page(99));

        let p1 = engine.add_page();
        assert_eq!(p1, 1);
        assert!(!engine.next_page());
        assert!(!engine.has_active_animations());

        // Add Laser stroke on page 1
        engine.active_tool = ToolKind::Laser;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 10_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.3, 0.3, 0.5, 11_000),
        );
        assert!(engine.has_active_animations());

        // Start active text session & verify switch_page(same) preserves, switch_page(0) cancels
        engine.begin_text_edit((0.4, 0.4));
        assert!(engine.switch_page(1));
        assert!(engine.active_text_session().is_some());

        assert!(engine.switch_page(0));
        assert!(engine.active_text_session().is_none());
        assert!(!engine.has_active_animations());
        assert!(engine.switch_page(1));
        assert!(engine.has_active_animations());

        // set_monitor updates all pages
        let mon2 = MonitorRect::new(MonitorId(2), 1920, 0, 2560, 1440, 1.5).unwrap();
        engine.set_monitor(mon2);
        for page in engine.export_deck_pages() {
            assert_eq!(page.monitor, mon2);
        }

        // export_deck
        let deck = engine.export_deck("Demo Deck");
        assert_eq!(deck.title, "Demo Deck");
        assert_eq!(deck.active_page_index, 1);
        assert_eq!(deck.pages.len(), 2);

        // save_json -> load_json roundtrip & malformed JSON preserves existing doc
        assert!(engine.switch_page(0));
        let saved = engine.save_json().unwrap();
        let doc_before = engine.doc.clone();
        assert!(engine.load_json("{ malformed json").is_err());
        assert_eq!(engine.doc, doc_before);

        engine.clear();
        assert!(engine.doc.strokes.is_empty());
        engine.load_json(&saved).unwrap();
        assert_eq!(engine.doc.strokes.len(), 1);
        assert_eq!(engine.doc.shapes.len(), 1);
        assert_eq!(engine.doc.texts.len(), 1);
        assert_eq!(engine.doc.steps.len(), 1);
    }

    #[test]
    fn zoom_screen_to_doc_norm_and_spotlight_viewport_space() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut cfg = AppConfig::default();
        cfg.input.smoothing_enabled = false;
        engine.apply_app_config(&cfg);

        // At 1.0x zoom, screen_norm_to_doc_norm is identity
        assert_eq!(engine.screen_norm_to_doc_norm(0.25, 0.75), (0.25, 0.75));
        assert!((engine.spotlight_radius_norm() - 0.14).abs() < 1e-6);

        // At 2.0x zoom centered at (0.5, 0.5), screen [0.0..1.0] maps to doc [0.25..0.75]
        engine.set_zoom(2.0, (0.5, 0.5));
        let (dx0, dy0) = engine.screen_norm_to_doc_norm(0.0, 0.0);
        let (dx1, dy1) = engine.screen_norm_to_doc_norm(1.0, 1.0);
        assert!((dx0 - 0.25).abs() < 1e-6);
        assert!((dy0 - 0.25).abs() < 1e-6);
        assert!((dx1 - 0.75).abs() < 1e-6);
        assert!((dy1 - 0.75).abs() < 1e-6);

        // Drawing while zoomed 2.0x writes doc-space coordinates in 0.25..=0.75 and marks localized zoomed tiles dirty
        let _ = engine.take_dirty_tiles();
        engine.active_tool = ToolKind::Pen;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.0, 0.0, 0.5, 1_000),
        );
        let total_tiles = crate::tiles::TileGrid::new(1920, 1080).total_tiles() as usize;
        let d_down = engine.take_dirty_tiles().len();
        assert!(d_down > 0 && d_down < total_tiles);

        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.5, 0.5, 0.5, 2_000),
        );
        let d_move = engine.take_dirty_tiles().len();
        assert!(d_move > 0 && d_move < total_tiles);

        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(1.0, 1.0, 0.5, 3_000),
        );
        let d_up = engine.take_dirty_tiles().len();
        assert!(d_up > 0 && d_up < total_tiles);

        let pts = &engine.doc.strokes[0].points;
        assert!((pts[0].x - 0.25).abs() < 1e-6 && (pts[0].y - 0.25).abs() < 1e-6);
        assert!((pts[1].x - 0.50).abs() < 1e-6 && (pts[1].y - 0.50).abs() < 1e-6);
        assert!((pts[2].x - 0.75).abs() < 1e-6 && (pts[2].y - 0.75).abs() < 1e-6);

        // Spotlight operates in viewport space (not transformed by screen_norm_to_doc_norm)
        engine.active_tool = ToolKind::Spotlight;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.9, 0.5, 4_000),
        );
        let spos = engine.spotlight_pos.unwrap();
        assert!((spos.0 - 0.1).abs() < 1e-6 && (spos.1 - 0.9).abs() < 1e-6);
    }

    #[test]
    fn rolling_active_stroke_chunks_during_move_and_mark_stroke_dirty() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut cfg = AppConfig::default();
        cfg.input.smoothing_enabled = false;
        engine.apply_app_config(&cfg);

        engine.active_tool = ToolKind::Pen;
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.01, 0.1, 0.5, 1_000),
        );
        assert_eq!(engine.active_stroke().unwrap().chunks.len(), 1);

        // Feed points 1..=63 (total 64 points) -> still 1 chunk (0..64)
        for i in 1..64usize {
            let x = 0.01 + (i as f32) * 0.005;
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Move,
                PointSample::new(x, 0.1 + (i as f32) * 0.001, 0.5, (i as u64 + 1) * 1_000),
            );
        }
        {
            let active = engine.active_stroke().unwrap();
            assert_eq!(active.points.len(), 64);
            assert_eq!(active.chunks.len(), 1);
            assert_eq!(
                (active.chunks[0].start_idx, active.chunks[0].end_idx),
                (0, 64)
            );
        }

        // 65th point opens second chunk (63..65), and 130 points produces 3 chunks matching recompute_bounds
        for i in 64..129usize {
            let x = 0.01 + (i as f32) * 0.005;
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Move,
                PointSample::new(x, 0.1 + (i as f32) * 0.001, 0.5, (i as u64 + 1) * 1_000),
            );
        }
        {
            let active = engine.active_stroke().unwrap();
            assert_eq!(active.points.len(), 129);
            assert_eq!(active.chunks.len(), 3);
            assert_eq!(
                (active.chunks[0].start_idx, active.chunks[0].end_idx),
                (0, 64)
            );
            assert_eq!(
                (active.chunks[1].start_idx, active.chunks[1].end_idx),
                (63, 127)
            );
            assert_eq!(
                (active.chunks[2].start_idx, active.chunks[2].end_idx),
                (126, 129)
            );
            assert!(active.chunks[2].bounds.is_valid());
        }

        // Up adds 130th point and finalizes chunks identically
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.01 + 129.0 * 0.005, 0.229, 0.5, 130_000),
        );
        let committed = &engine.doc.strokes[0];
        assert_eq!(committed.points.len(), 130);
        assert_eq!(committed.chunks.len(), 3);
        assert_eq!(
            (committed.chunks[2].start_idx, committed.chunks[2].end_idx),
            (126, 130)
        );

        // Erasing the chunked stroke marks dirty tiles via chunk AABBs
        let _ = engine.take_dirty_tiles();
        engine.active_tool = ToolKind::EraserStroke;
        assert_eq!(
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.01, 0.1, 0.5, 200_000),
            ),
            PointerResolution::Applied
        );
        assert!(engine.doc.strokes.is_empty());
        assert!(!engine.take_dirty_tiles().is_empty());
    }

    #[test]
    fn eraser_hits_long_stroke_segment_midpoint_with_chunk_prefilter() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut cfg = AppConfig::default();
        cfg.input.smoothing_enabled = false;
        engine.apply_app_config(&cfg);

        // Two-point long horizontal stroke across screen: endpoints far from midpoint (0.5, 0.2)
        engine.active_tool = ToolKind::Pen;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.2, 0.5, 1_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.9, 0.2, 0.5, 2_000),
        );
        assert_eq!(engine.doc.strokes.len(), 1);

        engine.active_tool = ToolKind::EraserStroke;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.5, 0.2, 0.5, 3_000),
        );
        assert!(engine.doc.strokes.is_empty());
    }

    #[test]
    fn set_monitor_cancels_interaction_and_invalidates_frozen_frame() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        // Mid-gesture stroke in progress when the monitor changes.
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.3, 0.25, 0.5, 1_100_000),
        );
        assert!(engine.active_stroke().is_some());

        // Frozen frame captured at the old resolution/orientation.
        engine.set_frozen_frame(Some(FrozenFrame {
            width: 2,
            height: 2,
            rgba: vec![255; 16],
        }));
        engine.set_board_mode(BoardMode::FrozenScreen);
        assert_eq!(engine.doc.mode, BoardMode::FrozenScreen);
        assert!(engine.frozen_frame.is_some());

        // Rotate to portrait geometry: the gesture and the frozen frame
        // belong to the old monitor and must not survive the jump (#201).
        let mon2 = MonitorRect::new(MonitorId(1), 0, 0, 720, 1280, 1.0).unwrap();
        engine.set_monitor(mon2);

        assert!(engine.active_stroke().is_none());
        assert_ne!(engine.doc.mode, BoardMode::FrozenScreen);
        assert!(engine.frozen_frame.is_none());
        assert_eq!(engine.doc.monitor, mon2);
    }

    #[test]
    fn set_monitor_with_same_geometry_keeps_stroke_and_frozen_screen() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000_000),
        );
        engine.set_frozen_frame(Some(FrozenFrame {
            width: 2,
            height: 2,
            rgba: vec![255; 16],
        }));
        engine.set_board_mode(BoardMode::FrozenScreen);
        engine.set_zoom(2.0, (0.3, 0.4));

        // Same id, origin and physical size: a display change on
        // another monitor must not wipe the user's work.
        let same = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        engine.set_monitor(same);

        assert!(engine.active_stroke().is_some());
        assert_eq!(engine.doc.mode, BoardMode::FrozenScreen);
        assert!(engine.frozen_frame.is_some());
        assert_eq!(engine.zoom_scale, 2.0);
    }

    #[test]
    fn set_monitor_geometry_change_drops_frozen_frame_outside_frozen_mode() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        // Magnifier/Redact style use: a frozen frame while the board is Transparent.
        engine.set_frozen_frame(Some(FrozenFrame {
            width: 2,
            height: 2,
            rgba: vec![255; 16],
        }));
        engine.set_zoom(2.0, (0.3, 0.4));
        assert_eq!(engine.doc.mode, BoardMode::Transparent);
        assert!(engine.frozen_frame.is_some());

        let moved = MonitorRect::new(MonitorId(2), 1280, 0, 1280, 720, 1.0).unwrap();
        engine.set_monitor(moved);

        assert!(engine.frozen_frame.is_none());
        assert_eq!(engine.zoom_scale, 1.0);
        assert_eq!(engine.zoom_center, (0.5, 0.5));
    }

    #[test]
    fn frozen_frame_generation_unfreeze_and_fading_up_timestamp() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        assert_eq!(engine.frozen_frame_generation(), None);

        engine.set_frozen_frame(Some(FrozenFrame {
            width: 2,
            height: 2,
            rgba: vec![255; 16],
        }));
        assert_eq!(engine.frozen_frame_generation(), Some(1));
        engine.set_frozen_frame(Some(FrozenFrame {
            width: 2,
            height: 2,
            rgba: vec![128; 16],
        }));
        assert_eq!(engine.frozen_frame_generation(), Some(2));

        engine.set_board_mode(BoardMode::FrozenScreen);
        engine.set_zoom(2.5, (0.3, 0.4));
        engine.set_board_mode(BoardMode::Transparent);
        assert_eq!(engine.frozen_frame_generation(), None);
        assert!(engine.frozen_frame.is_none());
        assert_eq!(engine.zoom_scale, 1.0);
        assert_eq!(engine.zoom_center, (0.5, 0.5));

        // Long laser stroke held for 5s before Up must NOT vanish on first tick after Up
        engine.active_tool = ToolKind::Laser;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.4, 0.4, 0.5, 6_000_000),
        );
        assert_eq!(engine.doc.strokes[0].created_at_us, 6_000_000);
        assert!(engine.tick(6_500_000));
        assert_eq!(engine.doc.strokes.len(), 1);
    }

    #[test]
    fn switch_page_commits_text_load_json_clears_history_and_redo_uses_id() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        // Non-empty text session auto-commits when switching page
        engine.begin_text_edit((0.2, 0.2));
        engine.text_insert_char('H');
        engine.text_insert_char('i');
        let p1 = engine.add_page();
        assert_eq!(p1, 1);
        assert!(engine.active_text_session().is_none());
        assert!(engine.switch_page(0));
        assert_eq!(engine.doc.texts.len(), 1);
        assert_eq!(engine.doc.texts[0].markdown, "Hi");

        // load_json clears undo/redo history so old Undo cannot corrupt loaded doc
        assert!(engine.undo());
        assert!(engine.redo());
        let saved = engine.save_json().unwrap();
        engine.load_json(&saved).unwrap();
        assert!(!engine.undo());
        assert!(!engine.redo());

        // Redo RemoveStroke locates by id even if indices shifted
        engine.active_tool = ToolKind::Pen;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.5, 1_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.2, 0.1, 0.5, 2_000),
        );
        let target_id = engine.doc.strokes[0].id;
        engine.active_tool = ToolKind::EraserStroke;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.5, 3_000),
        );
        assert!(engine.undo());
        assert_eq!(engine.doc.strokes[0].id, target_id);
        // Simulate shifting index by inserting a dummy stroke at index 0
        let mut shifted = engine.doc.strokes[0].clone();
        shifted.id = 9999;
        engine.doc.strokes.insert(0, shifted);
        assert!(engine.redo());
        assert_eq!(engine.doc.strokes.len(), 1);
        assert_eq!(engine.doc.strokes[0].id, 9999);
    }

    #[test]
    fn app_config_wires_pressure_eraser_tip_tool_overrides_and_spotlight_opacity() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        assert_eq!(engine.pressure_params(), (1.0, 0.25, 0.25));
        assert!((engine.spotlight_dim_opacity() - 150.0 / 255.0).abs() < 1e-6);

        let mut cfg = AppConfig::default();
        cfg.input.smoothing_enabled = false;
        cfg.input.pressure_gamma = 1.6;
        cfg.input.pressure_min_width_ratio = 0.4;
        cfg.input.tilt_shading_strength = 0.7;
        cfg.input.eraser_tip_enabled = false;
        cfg.tools.laser_width_dip = 9.0;
        cfg.tools.shape_width_dip = 7.5;
        cfg.tools.highlighter_opacity = 0.4;
        cfg.tools.per_tool_widths.insert(ToolKind::Pen, 11.0);
        cfg.tools.per_tool_opacities.insert(ToolKind::Rect, 0.5);
        cfg.canvas.spotlight.dim_opacity = 0.8;
        engine.apply_app_config(&cfg);

        assert_eq!(engine.pressure_params(), (1.6, 0.4, 0.7));
        assert!((engine.spotlight_dim_opacity() - 0.8).abs() < 1e-6);

        // Pen uses per_tool_widths[Pen] = 11.0
        engine.active_tool = ToolKind::Pen;
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.3, 0.2, 0.5, 2_000),
        );
        assert_eq!(engine.doc.strokes[0].base_width_dip, 11.0);

        // EraserTip coerced to Primary when eraser_tip_enabled == false -> draws instead of erasing
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::EraserTip,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 3_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::EraserTip,
            PointerPhase::Up,
            PointSample::new(0.25, 0.2, 0.5, 4_000),
        );
        assert_eq!(engine.doc.strokes.len(), 2);

        // Rect uses shape_width_dip and per_tool_opacities[Rect]
        engine.active_tool = ToolKind::Rect;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.4, 0.4, 0.5, 500_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.6, 0.6, 0.5, 501_000),
        );
        assert_eq!(engine.doc.shapes[0].width_dip, 7.5);
        assert_eq!(engine.doc.shapes[0].color.a, 128);
    }

    #[test]
    fn add_page_caps_at_max_pages_and_apply_config_bumps_committed_revision() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        for expected in 1..MAX_PAGES {
            assert_eq!(engine.add_page(), expected);
        }
        assert_eq!(engine.page_count(), MAX_PAGES);
        assert_eq!(engine.active_page_index(), MAX_PAGES - 1);

        // Additional add_page calls at cap keep page_count and active_page_index unchanged
        assert_eq!(engine.add_page(), MAX_PAGES - 1);
        assert_eq!(engine.page_count(), MAX_PAGES);

        // Switch to page 3 and verify add_page at cap returns current active index (3)
        assert!(engine.switch_page(3));
        assert_eq!(engine.add_page(), 3);
        assert_eq!(engine.page_count(), MAX_PAGES);

        // apply_app_config increments committed_revision and marks all dirty
        let _ = engine.take_dirty_tiles();
        let rev_before = engine.committed_revision();
        let mut cfg = AppConfig::default();
        cfg.input.pressure_gamma = 2.2;
        engine.apply_app_config(&cfg);
        assert_eq!(engine.committed_revision(), rev_before.wrapping_add(1));
        assert!(engine.has_dirty());
    }

    #[test]
    fn engine_guards_non_finite_zoom_spotlight_step_text_and_load_json() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        // set_zoom ignores non-finite inputs without poisoning valid zoom state
        engine.set_zoom(2.5, (0.3, 0.7));
        engine.set_zoom(f32::NAN, (0.5, 0.5));
        engine.set_zoom(3.0, (f32::INFINITY, 0.5));
        engine.set_zoom(3.0, (0.5, f32::NEG_INFINITY));
        assert_eq!(engine.zoom_scale, 2.5);
        assert_eq!(engine.zoom_center, (0.3, 0.7));

        // handle_spotlight ignores non-finite coordinates without poisoning spotlight_pos
        engine.active_tool = ToolKind::Spotlight;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample {
                x: f32::NAN,
                y: 0.5,
                pressure: 0.5,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_us: 1_000,
            },
        );
        assert!(engine.spotlight_pos.is_none());
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.4, 0.6, 0.5, 2_000),
        );
        assert_eq!(engine.spotlight_pos, Some((0.4, 0.6)));
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample {
                x: 0.5,
                y: f32::INFINITY,
                pressure: 0.5,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_us: 3_000,
            },
        );
        assert_eq!(engine.spotlight_pos, Some((0.4, 0.6)));

        // place_step_badge ignores non-finite coordinates
        engine.active_tool = ToolKind::StepBadge;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample {
                x: f32::NEG_INFINITY,
                y: 0.2,
                pressure: 0.5,
                tilt_x: 0.0,
                tilt_y: 0.0,
                timestamp_us: 4_000,
            },
        );
        assert!(engine.doc.steps.is_empty());

        // begin_text_edit ignores non-finite coordinates
        engine.begin_text_edit((f32::NAN, 0.5));
        assert!(engine.active_text_session().is_none());
        engine.begin_text_edit((0.5, f32::INFINITY));
        assert!(engine.active_text_session().is_none());

        // load_json rejects documents containing overflowing/non-finite f32 fields (e.g., 1e39 -> inf)
        let base_doc = engine.doc.clone();
        let valid_json = serde_json::to_string(&base_doc).unwrap();
        engine.load_json(&valid_json).unwrap();

        let bad_stroke_pt = r#"{"schema_version":1,"monitor":{"id":1,"x":0,"y":0,"width":1920,"height":1080,"dpi_scale":1.0},"strokes":[{"id":1,"tool":"Pen","color":{"r":79,"g":124,"b":255,"a":255},"base_width_dip":4.0,"points":[{"x":1e39,"y":0.5,"pressure":0.5,"tilt_x":0.0,"tilt_y":0.0,"timestamp_us":0}],"fading":false,"opacity":1.0,"created_at_us":0}]}"#;
        assert!(engine.load_json(bad_stroke_pt).is_err());

        let bad_stroke_w = r#"{"schema_version":1,"monitor":{"id":1,"x":0,"y":0,"width":1920,"height":1080,"dpi_scale":1.0},"strokes":[{"id":1,"tool":"Pen","color":{"r":79,"g":124,"b":255,"a":255},"base_width_dip":1e39,"points":[],"fading":false,"opacity":1.0,"created_at_us":0}]}"#;
        assert!(engine.load_json(bad_stroke_w).is_err());

        let bad_shape = r#"{"schema_version":1,"monitor":{"id":1,"x":0,"y":0,"width":1920,"height":1080,"dpi_scale":1.0},"shapes":[{"id":1,"kind":"Rect","color":{"r":79,"g":124,"b":255,"a":255},"width_dip":2.0,"start":[0.1,1e39],"end":[0.4,0.5],"filled":false}]}"#;
        assert!(engine.load_json(bad_shape).is_err());

        let bad_text = r#"{"schema_version":1,"monitor":{"id":1,"x":0,"y":0,"width":1920,"height":1080,"dpi_scale":1.0},"texts":[{"id":1,"color":{"r":79,"g":124,"b":255,"a":255},"pos":[0.1,0.2],"font_size_dip":1e39,"markdown":"Hi"}]}"#;
        assert!(engine.load_json(bad_text).is_err());

        let bad_step = r#"{"schema_version":1,"monitor":{"id":1,"x":0,"y":0,"width":1920,"height":1080,"dpi_scale":1.0},"steps":[{"id":1,"number":1,"pos":[0.5,0.5],"color":{"r":79,"g":124,"b":255,"a":255},"radius_dip":1e39}]}"#;
        assert!(engine.load_json(bad_step).is_err());
    }

    #[test]
    fn zoom_dirty_projection_append_only_revision_and_text_cursor_navigation() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let total_tiles = 1920_u32.div_ceil(256) * 1080_u32.div_ceil(256);

        // Zoom in 2x around center (0.5, 0.5) -> visible doc range is [0.25..0.75]
        engine.set_zoom(2.0, (0.5, 0.5));
        let _ = engine.take_dirty_tiles();

        // Off-screen stroke in doc coords [0.02..0.05] projects completely outside [0..1] screen -> 0 dirty tiles!
        let offscreen_start = engine.doc_norm_to_screen_norm(0.02, 0.02);
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(offscreen_start.0, offscreen_start.1, 0.5, 1_000),
        );
        assert!(engine.take_dirty_tiles().is_empty());
        // Release the off-screen stroke: a new Down would otherwise commit it mid-test.
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(offscreen_start.0, offscreen_start.1, 0.5, 1_500),
        );
        let _ = engine.take_dirty_tiles();

        // On-screen zoomed stroke near center marks subset of tiles (< total_tiles)
        let center_a = engine.doc_norm_to_screen_norm(0.50, 0.50);
        let center_b = engine.doc_norm_to_screen_norm(0.51, 0.51);
        let rev_before = engine.committed_revision();
        let append_before = engine.append_only_revision();
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(center_a.0, center_a.1, 0.6, 2_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(center_b.0, center_b.1, 0.6, 3_000),
        );
        let dirty = engine.take_dirty_tiles();
        assert!(!dirty.is_empty());
        assert!((dirty.len() as u32) < total_tiles);
        assert_eq!(engine.committed_revision(), rev_before + 1);
        assert_eq!(engine.append_only_revision(), append_before + 1);

        // Undo bumps committed_revision without bumping append_only_revision
        assert!(engine.undo());
        assert_eq!(engine.committed_revision(), rev_before + 2);
        assert_eq!(engine.append_only_revision(), append_before + 1);

        // Text cursor Left / Right / Home / End / Delete
        engine.begin_text_edit((0.5, 0.5));
        for ch in ['a', 'b', 'c'] {
            engine.text_insert_char(ch);
        }
        engine.text_move_left();
        engine.text_insert_char('X');
        engine.text_move_home();
        engine.text_delete_forward();
        engine.text_move_end();
        engine.text_insert_char('!');
        assert!(engine.commit_text_edit());
        assert_eq!(engine.doc.texts.last().unwrap().markdown, "bXc!");
    }

    #[test]
    fn apply_hardware_recommendation_updates_quality_cap_and_preserves_ink_and_spotlight_config() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        let mut cfg = AppConfig::default();
        cfg.canvas.spotlight.enabled = true;
        engine.apply_app_config(&cfg);
        assert_eq!(engine.spotlight_pos, Some((0.5, 0.5)));

        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.5, 0.5, 0.5, 2_000),
        );
        assert_eq!(engine.doc.strokes.len(), 1);

        let eco_rec = crate::hardware::recommend_profile(
            &crate::hardware::HardwareProfileSpec::default(),
            crate::hardware::PerformanceProfile::Eco,
        );
        engine.apply_hardware_recommendation(&eco_rec);
        assert_eq!(engine.quality_tier(), QualityTier::Q1Balanced);
        assert_eq!(engine.doc.strokes.len(), 1);
    }

    #[test]
    fn competitor_superset_redact_timer_ripples_loupe_rainbow_and_hud_zero_idle() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        engine.click_ripples_enabled = true;

        // 1. Redact shape commits filled, supports Shift-constrain & PDF export
        engine.active_tool = ToolKind::Redact;
        engine.shape_filled = false;
        engine.handle_pointer_with_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.2, 0.5, 10_000),
            true,
            false,
        );
        engine.handle_pointer_with_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.35, 0.28, 0.5, 20_000),
            true,
            false,
        );
        assert_eq!(engine.doc.shapes.len(), 1);
        assert_eq!(engine.doc.shapes[0].kind, ShapeKind::Redact);
        assert!(engine.doc.shapes[0].filled);
        let pdf = crate::export_pdf::export_board_to_pdf(&engine.doc, 960.0, 540.0);
        let pdf_s = String::from_utf8_lossy(&pdf);
        assert!(pdf_s.contains("0.12 0.16 0.23 rg"));

        // 2. Click ripples & Action HUD expire cleanly with 0 idle repaints
        assert!(engine.has_active_animations());
        engine.push_action_hud("Privacy Redact", 20_000);
        assert_eq!(engine.active_action_hud(500_000), Some("Privacy Redact"));
        assert!(engine.tick(450_000)); // ripple expired
        assert!(engine.tick(1_500_000)); // action HUD expired
        assert_eq!(engine.active_action_hud(1_500_000), None);
        assert!(!engine.has_active_animations());
        assert!(!engine.tick(1_600_000));

        // 2b. Outcome notices bypass the presenter gate; decorations do not.
        engine.presenter_hud_enabled = false;
        engine.push_action_hud("Gated", 2_000_000);
        assert_eq!(engine.active_action_hud(2_000_000), None);
        engine.push_action_hud_always("Always", 2_000_000);
        assert_eq!(engine.active_action_hud(2_000_000), Some("Always"));
        engine.presenter_hud_enabled = true;
        engine.action_hud.label = None;

        // 3. Presenter Timer repaints only on whole-second changes and stops cleanly at 0
        engine.timer_adjust_secs(-290); // 10s visible
        engine.toggle_timer(2_000_000); // hide first
        engine.toggle_timer(2_000_000); // show + run
        assert!(engine.timer.visible && engine.timer.running);
        assert!(!engine.tick(2_200_000)); // sub-second: same whole second -> 0 repaints
        assert!(engine.tick(3_050_000)); // crossed 1s boundary
        assert!(engine.tick(13_000_000)); // reached 00:00 and stopped
        assert!(!engine.timer.running);
        assert_eq!(engine.timer.remaining_ms, 0);
        assert!(!engine.has_active_animations());

        // 4. Rainbow Ink & Loupe
        engine.toggle_rainbow_ink();
        assert!(engine.rainbow_ink);
        engine.active_tool = ToolKind::Pen;
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.6, 14_000_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.4, 0.4, 0.6, 14_010_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.5, 0.5, 0.6, 14_020_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.6, 0.6, 0.6, 14_030_000),
        );
        assert_eq!(engine.doc.strokes.len(), 2);
        assert_ne!(engine.doc.strokes[0].color, engine.doc.strokes[1].color);

        engine.toggle_loupe();
        assert!(engine.loupe_enabled());
        engine.set_loupe_pos(0.75, 0.25);
        assert_eq!(engine.loupe_pos, (0.75, 0.25));

        // Settle active click ripples from Rainbow Ink strokes above before testing stale last_seen_us
        let _ = engine.tick(20_000_000);
        // Stale last_seen_us must not drain timer when toggled via toggle_timer_now() or timer_reset()
        engine.toggle_timer_now(); // hide expired 00:00 timer from step 3
        engine.toggle_timer_now(); // re-show & start 10s timer
        assert!(engine.timer.visible && engine.timer.running);
        let full_ms = engine.timer.remaining_ms;
        assert_eq!(full_ms, 10_000);
        assert!(!engine.tick(600_000_000));
        assert_eq!(engine.timer.remaining_ms, full_ms);
        engine.timer_reset();
        assert!(!engine.tick(900_000_000));
        assert_eq!(engine.timer.remaining_ms, full_ms);
    }

    #[test]
    fn one_euro_dip_space_tracks_fast_sweep_with_minimal_lag_and_exact_endpoint() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        for (min_cutoff, beta) in [(3.0_f32, 0.08_f32), (1.5_f32, 0.05_f32)] {
            let mut cfg = AppConfig::default();
            cfg.input.smoothing_enabled = true;
            cfg.input.min_cutoff_hz = min_cutoff;
            cfg.input.beta = beta;
            cfg.input.d_cutoff_hz = 1.0;

            let mut engine = CapInkEngine::new(mon, EngineConfig::default());
            engine.apply_app_config(&cfg);
            engine.active_tool = ToolKind::Pen;

            let mut ts = 10_000u64;
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.1, 0.5, 0.6, ts),
            );

            // Simulate 120 Hz fast sweep over 250 ms (`0.1 -> 0.9`, ~6144 DIP/s)
            const STEPS: usize = 30;
            for step in 1..STEPS {
                ts += 8_333;
                let x = 0.1 + 0.8 * (step as f32 / STEPS as f32);
                engine.handle_pointer(
                    PointerSource::Pen,
                    PenButton::Primary,
                    PointerPhase::Move,
                    PointSample::new(x, 0.5, 0.6, ts),
                );
                if step >= 5 {
                    let tip = engine.active_stroke().unwrap().points.last().unwrap().x;
                    let lag_dip = (x - tip).abs() * 1920.0;
                    assert!(
                        lag_dip < 15.0,
                        "expected <15 DIP lag for ({min_cutoff}, {beta}) at step {step}, got {lag_dip:.2} DIP"
                    );
                }
            }

            ts += 8_333;
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Up,
                PointSample::new(0.9, 0.5, 0.6, ts),
            );
            let last_pt = engine.doc.strokes.last().unwrap().points.last().unwrap();
            assert!((last_pt.x - 0.9).abs() < 1e-6);
            assert!((last_pt.y - 0.5).abs() < 1e-6);
        }
    }

    #[test]
    fn clear_and_tool_switch_cancel_active_interactions_and_sync_width() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        assert!(engine.apply_explicit_tool_width_dip(ToolKind::TextBlock, 26.0));
        assert_eq!(engine.get_tool_width_dip(ToolKind::TextBlock), Some(26.0));
        assert_eq!(engine.text_font_size_dip(), 26.0);
        assert!(engine.apply_explicit_tool_width_dip(ToolKind::StepBadge, 22.0));
        assert_eq!(engine.get_tool_width_dip(ToolKind::StepBadge), Some(22.0));
        assert_eq!(engine.step_badge_radius_dip(), 22.0);
        assert!(!engine.apply_explicit_tool_width_dip(ToolKind::EraserStroke, 10.0));
        assert!(!engine.apply_explicit_tool_width_dip(ToolKind::Spotlight, 10.0));

        // Active stroke on an otherwise empty board is cleared cleanly by `clear()`
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000),
        );
        assert!(engine.active_stroke().is_some());
        engine.clear();
        assert!(engine.active_stroke().is_none());

        // Switching tool cancels active shape preview without committing
        engine.set_active_tool(ToolKind::Rect);
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.5, 2_000),
        );
        assert!(engine.active_shape_preview().is_some());
        engine.set_active_tool(ToolKind::Pen);
        assert!(engine.active_shape_preview().is_none());
        assert!(engine.doc.shapes.is_empty());
    }

    #[test]
    fn cancel_and_clear_during_text_reedit_restore_original_item() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        engine.add_text_block((0.1, 0.1), 24.0, "T0".to_string());
        engine.add_text_block((0.1, 0.4), 24.0, "T1".to_string());
        let ids: Vec<u64> = engine.doc.texts.iter().map(|t| t.id).collect();

        // Cancelling the interaction mid-reedit restores the original item
        // (unedited) instead of discarding it with the session (#188).
        assert!(engine.begin_reedit_text_at((0.11, 0.4)));
        engine.text_insert_str(" edited");
        assert_eq!(engine.doc.texts.len(), 1);
        engine.cancel_active_interaction();
        assert!(engine.active_text_session().is_none());
        let restored: Vec<(u64, &str)> = engine
            .doc
            .texts
            .iter()
            .map(|t| (t.id, t.markdown.as_str()))
            .collect();
        assert_eq!(restored, [(ids[0], "T0"), (ids[1], "T1")]);

        // Clearing mid-reedit snapshots the restored original into the
        // ClearBoard history op, so undo recovers it (no permanent loss).
        assert!(engine.begin_reedit_text_at((0.11, 0.4)));
        engine.text_insert_str(" edited again");
        engine.clear();
        assert!(engine.doc.texts.is_empty());
        assert!(engine.undo());
        let restored: Vec<(u64, &str)> = engine
            .doc
            .texts
            .iter()
            .map(|t| (t.id, t.markdown.as_str()))
            .collect();
        assert_eq!(restored, [(ids[0], "T0"), (ids[1], "T1")]);
    }

    #[test]
    fn text_fonts_live_styling_paste_multiline_nav_and_reedit_undo_redo_work() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        assert_eq!(engine.text_font_family(), "Segoe UI");

        engine.set_text_font_family("  Georgia\n");
        assert_eq!(engine.text_font_family(), "Georgia");
        assert!(engine.toggle_text_bold());
        assert!(engine.toggle_text_italic());
        assert!(engine.toggle_text_background_pill());

        engine.begin_text_edit((0.2, 0.2));
        engine.text_insert_str("Alpha line\r\nBeta word");
        let active = engine.active_text_session().unwrap();
        assert_eq!(active.font_family, "Georgia");
        assert!(active.bold);
        assert!(active.italic);
        assert!(active.background_pill);

        // Up/Down + Ctrl+Backspace
        engine.text_move_up();
        assert_eq!(engine.active_text_session().unwrap().cursor_char_idx, 9);
        engine.text_move_down();
        assert_eq!(
            engine.active_text_session().unwrap().cursor_char_idx,
            engine.active_text_session().unwrap().buffer.chars().count()
        );
        engine.text_delete_word_backward();
        assert_eq!(
            engine.active_text_session().unwrap().buffer,
            "Alpha line\nBeta "
        );

        // Live font switch updates active session immediately
        let cycled = engine.cycle_text_font();
        assert_eq!(cycled, PRESET_FONT_FAMILIES[4]);
        assert_eq!(
            engine.active_text_session().unwrap().font_family,
            PRESET_FONT_FAMILIES[4]
        );
        assert!(engine.commit_text_edit());
        assert_eq!(engine.doc.texts.len(), 1);
        let original_id = engine.doc.texts[0].id;

        // Re-edit via double-click hit + cancel restores untouched item
        assert!(engine.begin_reedit_text_at((0.21, 0.2)));
        assert!(engine.doc.texts.is_empty());
        engine.text_insert_str("TEMP");
        engine.cancel_text_edit();
        assert_eq!(engine.doc.texts.len(), 1);
        assert_eq!(engine.doc.texts[0].markdown, "Alpha line\nBeta ");
        assert_eq!(engine.doc.texts[0].id, original_id);

        // Re-edit and commit produces ReplaceText undo/redo preserving item identity
        assert!(engine.begin_reedit_text_at((0.21, 0.2)));
        engine.text_insert_str("v2");
        assert!(engine.commit_text_edit());
        assert_eq!(engine.doc.texts[0].markdown, "Alpha line\nBeta v2");
        assert_eq!(engine.doc.texts[0].id, original_id);
        assert!(engine.undo());
        assert_eq!(engine.doc.texts[0].markdown, "Alpha line\nBeta ");
        assert!(engine.redo());
        assert_eq!(engine.doc.texts[0].markdown, "Alpha line\nBeta v2");
    }

    #[test]
    fn reedit_text_after_prior_reedit_commit_opens_clicked_item() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let positions = [(0.1, 0.1), (0.1, 0.4), (0.1, 0.7)];
        for (idx, markdown) in ["T0", "T1", "T2"].into_iter().enumerate() {
            engine.add_text_block(positions[idx], 24.0, markdown.to_string());
        }
        let ids: Vec<u64> = engine.doc.texts.iter().map(|t| t.id).collect();

        // Start re-editing T0 and change it, then click T2 without closing.
        assert!(engine.begin_reedit_text_at((0.11, 0.1)));
        assert_eq!(engine.active_text_session().unwrap().buffer, "T0");
        engine.text_insert_str(" edited");
        assert!(engine.begin_reedit_text_at((0.11, 0.7)));

        let active = engine.active_text_session().unwrap();
        assert_eq!(active.buffer, "T2");
        assert_eq!(active.pos, positions[2]);
        let (orig_idx, prev) = active.editing_original.as_ref().unwrap();
        assert_eq!(*orig_idx, 2);
        assert_eq!(prev.id, ids[2]);
        let markdowns: Vec<&str> = engine
            .doc
            .texts
            .iter()
            .map(|t| t.markdown.as_str())
            .collect();
        assert_eq!(markdowns, ["T0 edited", "T1"]);
        assert_eq!(engine.doc.texts.len(), 2);

        // Committing the clicked session restores T2 at the end in order.
        assert!(engine.commit_text_edit());
        let markdowns: Vec<&str> = engine
            .doc
            .texts
            .iter()
            .map(|t| t.markdown.as_str())
            .collect();
        assert_eq!(markdowns, ["T0 edited", "T1", "T2"]);
        assert_eq!(
            engine.doc.texts.iter().map(|t| t.id).collect::<Vec<_>>(),
            ids
        );
        assert_eq!(
            engine.doc.texts.iter().map(|t| t.pos).collect::<Vec<_>>(),
            positions
        );
    }

    #[test]
    fn reedit_text_on_second_of_two_texts_opens_clicked_item() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let positions = [(0.1, 0.1), (0.1, 0.4)];
        engine.add_text_block(positions[0], 24.0, "T0".to_string());
        engine.add_text_block(positions[1], 24.0, "T1".to_string());
        let ids: Vec<u64> = engine.doc.texts.iter().map(|t| t.id).collect();

        assert!(engine.begin_reedit_text_at((0.11, 0.1)));
        assert_eq!(engine.active_text_session().unwrap().buffer, "T0");
        assert!(engine.begin_reedit_text_at((0.11, 0.4)));

        let active = engine.active_text_session().unwrap();
        assert_eq!(active.buffer, "T1");
        assert_eq!(active.pos, positions[1]);
        let (orig_idx, prev) = active.editing_original.as_ref().unwrap();
        assert_eq!(*orig_idx, 1);
        assert_eq!(prev.id, ids[1]);
        assert_eq!(engine.doc.texts.len(), 1);
        assert_eq!(engine.doc.texts[0].markdown, "T0");

        assert!(engine.commit_text_edit());
        assert_eq!(engine.doc.texts.len(), 2);
        assert_eq!(
            engine
                .doc
                .texts
                .iter()
                .map(|t| (t.markdown.as_str(), t.id, t.pos))
                .collect::<Vec<_>>(),
            vec![("T0", ids[0], positions[0]), ("T1", ids[1], positions[1]),]
        );
    }

    #[test]
    fn reedit_text_after_prior_reedit_cleared_buffer_removes_original_before_target() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let positions = [(0.1, 0.1), (0.1, 0.4)];
        engine.add_text_block(positions[0], 24.0, "T0".to_string());
        engine.add_text_block(positions[1], 24.0, "T1".to_string());
        let ids: Vec<u64> = engine.doc.texts.iter().map(|t| t.id).collect();

        assert!(engine.begin_reedit_text_at((0.11, 0.1)));
        engine.text_delete_word_backward();
        assert_eq!(engine.active_text_session().unwrap().buffer, "");

        // Closing the emptied re-edit deletes T0 instead of reinserting it.
        assert!(engine.begin_reedit_text_at((0.11, 0.4)));
        let active = engine.active_text_session().unwrap();
        assert_eq!(active.buffer, "T1");
        assert_eq!(active.pos, positions[1]);
        let (orig_idx, prev) = active.editing_original.as_ref().unwrap();
        assert_eq!(*orig_idx, 0);
        assert_eq!(prev.id, ids[1]);
        assert!(engine.doc.texts.is_empty());

        assert!(engine.commit_text_edit());
        assert_eq!(engine.doc.texts.len(), 1);
        assert_eq!(engine.doc.texts[0].markdown, "T1");
        assert_eq!(engine.doc.texts[0].id, ids[1]);
        assert_eq!(engine.doc.texts[0].pos, positions[1]);
    }

    #[test]
    fn reedit_text_targets_clicked_item_after_cancel_and_new_text_commit() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let positions = [(0.1, 0.1), (0.1, 0.4), (0.1, 0.7)];
        for (idx, markdown) in ["T0", "T1", "T2"].into_iter().enumerate() {
            engine.add_text_block(positions[idx], 24.0, markdown.to_string());
        }
        let ids: Vec<u64> = engine.doc.texts.iter().map(|t| t.id).collect();

        // Empty new session takes the cancel path; clicked T1 must still open.
        engine.begin_text_edit((0.8, 0.8));
        assert!(engine.begin_reedit_text_at((0.11, 0.4)));
        let active = engine.active_text_session().unwrap();
        assert_eq!(active.buffer, "T1");
        assert_eq!(active.pos, positions[1]);
        assert_eq!(active.editing_original.as_ref().unwrap().0, 1);
        assert_eq!(active.editing_original.as_ref().unwrap().1.id, ids[1]);
        assert!(engine.commit_text_edit());
        assert_eq!(
            engine
                .doc
                .texts
                .iter()
                .map(|t| (t.id, t.pos))
                .collect::<Vec<_>>(),
            vec![
                (ids[0], positions[0]),
                (ids[1], positions[1]),
                (ids[2], positions[2]),
            ]
        );

        // Non-empty new session appends at the end; clicked T1 still opens.
        engine.begin_text_edit((0.8, 0.8));
        engine.text_insert_str("NEW");
        assert!(engine.begin_reedit_text_at((0.11, 0.4)));
        let active = engine.active_text_session().unwrap();
        assert_eq!(active.buffer, "T1");
        assert_eq!(active.pos, positions[1]);
        assert_eq!(active.editing_original.as_ref().unwrap().0, 1);
        assert_eq!(active.editing_original.as_ref().unwrap().1.id, ids[1]);
        let markdowns: Vec<&str> = engine
            .doc
            .texts
            .iter()
            .map(|t| t.markdown.as_str())
            .collect();
        assert_eq!(markdowns, ["T0", "T2", "NEW"]);
        assert!(engine.commit_text_edit());
        let markdowns: Vec<&str> = engine
            .doc
            .texts
            .iter()
            .map(|t| t.markdown.as_str())
            .collect();
        assert_eq!(markdowns, ["T0", "T1", "T2", "NEW"]);
    }

    #[test]
    fn studio_pack_cursor_halo_keycast_and_camera_config_work_without_idle_repaints() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        // 1. Cursor Halo follows pointer only on real movement and disables cleanly
        assert!(!engine.cursor_highlight.enabled);
        assert!(engine.toggle_cursor_highlight());
        assert!(engine.set_cursor_highlight_pos(Some((0.4, 0.4))));
        assert!(engine.tiles.has_dirty());
        let _ = engine.take_dirty_tiles();
        assert!(!engine.set_cursor_highlight_pos(Some((0.4, 0.4))));
        assert!(!engine.tiles.has_dirty());
        assert!(!engine.toggle_cursor_highlight());
        assert!(engine.cursor_highlight_pos.is_none());

        // 2. KeyCast HUD strips control chars, coalesces repeats, caps max_visible, and expires to 0 idle
        engine.push_keycap("Ctrl+Shift+\nP", "Pluma", 100_000);
        assert_eq!(engine.active_keycaps(100_000).count(), 1);
        engine.push_keycap("Ctrl+Shift+P", "Pluma", 400_000);
        assert_eq!(engine.active_keycaps(400_000).count(), 1);
        assert_eq!(
            engine.active_keycaps(400_000).next().unwrap().repeat_count,
            2
        );
        for idx in 0..5 {
            engine.push_keycap(&format!("Ctrl+Shift+{idx}"), "Tool", 500_000 + idx * 10_000);
        }
        assert_eq!(engine.active_keycaps(600_000).count(), 4);
        assert!(engine.has_active_animations());
        assert!(engine.tick(3_000_000));
        assert!(!engine.has_active_animations());
        assert!(!engine.tick(3_050_000));

        // 3. Camera config & privacy default (never starts open by default)
        assert!(!engine.camera_bubble_active);
        assert!(engine.toggle_camera_bubble());
        assert_eq!(engine.cycle_camera_shape(), CameraShape::RoundedSquare);
        assert_eq!(engine.cycle_camera_shape(), CameraShape::Squircle);
        assert_eq!(engine.cycle_camera_shape(), CameraShape::Oval);
        assert_eq!(engine.cycle_camera_shape(), CameraShape::Portrait);
        assert_eq!(engine.cycle_camera_shape(), CameraShape::Wide16x9);
        assert_eq!(engine.cycle_camera_shape(), CameraShape::Circle);
        assert!(!engine.toggle_camera_mirror());

        // 4. AppConfig serialization roundtrip + NaN/bounds sanitization + style/pos cycling
        let mut cfg = AppConfig::default();
        cfg.canvas.cursor_highlight.radius_dip = f32::NAN;
        cfg.canvas.keycast.duration_ms = 99_999;
        cfg.canvas.keycast.max_visible = 99;
        cfg.camera.size_dip = 9_999.0;
        cfg.camera.opacity = f32::INFINITY;
        cfg.camera.target_fps = 999;
        cfg.sanitize();
        assert_eq!(cfg.canvas.cursor_highlight.radius_dip, 28.0);
        assert_eq!(cfg.canvas.keycast.duration_ms, 5_000);
        assert_eq!(cfg.canvas.keycast.max_visible, 5);
        assert_eq!(cfg.camera.size_dip, 440.0);
        assert_eq!(cfg.camera.opacity, 1.0);
        assert_eq!(cfg.camera.target_fps, 60);

        assert_eq!(engine.cycle_keycast_style(), KeyCastStyle::GlassPill);
        assert_eq!(engine.cycle_keycast_style(), KeyCastStyle::LightCard);
        engine.set_keycast_scale_pct(145);
        assert_eq!(engine.keycast_config.scale_pct, 145);
        engine.set_keycast_duration_ms(2_500);
        assert_eq!(engine.keycast_config.duration_ms, 2_500);
        assert_eq!(engine.cycle_keycast_position(), KeyCastPosition::BottomLeft);
        assert_eq!(
            engine.cycle_keycast_position(),
            KeyCastPosition::BottomRight
        );
        assert_eq!(engine.cycle_keycast_position(), KeyCastPosition::TopCenter);
        assert_eq!(engine.cycle_keycast_position(), KeyCastPosition::TopLeft);
        assert_eq!(engine.cycle_keycast_position(), KeyCastPosition::TopRight);
        assert_eq!(
            engine.cycle_keycast_position(),
            KeyCastPosition::BottomCenter
        );
    }

    #[test]
    fn three_app_parity_features_keycast_tick_rainbow_mods_fade_and_spotlight() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        // 1. KeyCast tick() animates enter window (<= 130ms), stays idle in plateau, animates fade (<= 360ms), then expires
        engine.keycast_config.duration_ms = 1_200;
        engine.push_keycap("Ctrl+S", "Save", 1_000_000);
        let _ = engine.take_dirty_tiles();
        assert!(engine.tick(1_050_000), "enter window must tick");
        assert!(
            !engine.tick(1_500_000),
            "middle plateau must trigger 0 repaints"
        );
        assert!(engine.tick(2_000_000), "fade-out window must tick");
        assert!(engine.tick(2_300_000), "expiry removal must tick");
        assert!(!engine.has_active_animations());

        // 2. Rainbow stroke stamps rainbow flag + Shift constrains freehand to 2-point straight line
        engine.rainbow_ink = true;
        engine.active_tool = ToolKind::Pen;
        engine.handle_pointer_with_all_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.2, 0.5, 100),
            true,
            false,
            false,
        );
        for step in 1..=5 {
            engine.handle_pointer_with_all_mods(
                PointerSource::Mouse,
                PenButton::Primary,
                PointerPhase::Move,
                PointSample::new(0.1 + step as f32 * 0.05, 0.3, 0.5, 100 + step * 10),
                true,
                false,
                false,
            );
        }
        engine.handle_pointer_with_all_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.6, 0.7, 0.5, 200),
            true,
            false,
            false,
        );
        assert_eq!(engine.doc.strokes.len(), 1);
        assert!(engine.doc.strokes[0].rainbow);
        assert_eq!(engine.doc.strokes[0].points.len(), 2);

        // 3. Alt inverts shape fill & universal fading erases shapes/steps/texts after lifetime
        engine.shape_filled = false;
        engine.fading_ink_enabled = true;
        engine.set_fading_lifetime_ms(1_000);
        engine.active_tool = ToolKind::Rect;
        engine.handle_pointer_with_all_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 1.0, 10_000),
            false,
            false,
            true,
        );
        engine.handle_pointer_with_all_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.4, 0.4, 1.0, 11_000),
            false,
            false,
            true,
        );
        assert_eq!(engine.doc.shapes.len(), 1);
        assert!(
            engine.doc.shapes[0].filled,
            "Alt must temporarily fill rect"
        );
        assert!(engine.doc.shapes[0].fading);

        engine.active_tool = ToolKind::StepBadge;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.5, 0.5, 1.0, 11_000),
        );
        assert_eq!(engine.doc.steps.len(), 1);
        assert!(engine.doc.steps[0].fading);

        assert!(engine.tick(511_000)); // mid fade (0.5s of 1.0s)
        assert!(engine.doc.shapes[0].opacity < 0.7);
        assert!(engine.tick(1_200_000)); // expired (> 1.0s)!
        assert!(engine.doc.shapes.is_empty());
        assert!(engine.doc.steps.is_empty());

        // 4. Follow-cursor spotlight stays visible on pointer up until switching tools
        engine.active_tool = ToolKind::Spotlight;
        engine.set_spotlight_follow_cursor(true);
        assert!(engine.set_spotlight_pos(Some((0.35, 0.45))));
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.35, 0.45, 0.0, 20_000),
        );
        assert!(engine.spotlight_pos.is_some());
        engine.set_active_tool(ToolKind::Pen);
        assert!(engine.spotlight_pos.is_none());
    }

    #[test]
    fn load_json_clamps_corrupt_shape_width_text_font_and_step_radius() {
        let mut engine = test_engine();
        engine.doc.shapes = vec![ShapeItem::default(); 4];
        engine.doc.texts = vec![TextItem::default(); 4];
        engine.doc.steps = vec![StepBadgeItem::default(); 4];
        let raw = doc_json_with(&engine, |d| {
            for (shape, width) in d.shapes.iter_mut().zip([1e30, 2e38, -5.0, 6.5]) {
                shape.width_dip = width;
            }
            for (text, size) in d.texts.iter_mut().zip([1e30, 2e38, 1.0, 18.0]) {
                text.font_size_dip = size;
            }
            for (step, radius) in d.steps.iter_mut().zip([1e30, 2e38, -5.0, 14.0]) {
                step.radius_dip = radius;
            }
        });
        engine.load_json(&raw).unwrap();
        let max_w = crate::model::MAX_STROKE_WIDTH_DIP;
        let widths: Vec<f32> = engine.doc.shapes.iter().map(|s| s.width_dip).collect();
        assert_eq!(widths, vec![max_w, max_w, 0.0, 6.5]);
        let sizes: Vec<f32> = engine.doc.texts.iter().map(|t| t.font_size_dip).collect();
        assert_eq!(
            sizes,
            vec![
                crate::model::MAX_TEXT_FONT_SIZE_DIP,
                crate::model::MAX_TEXT_FONT_SIZE_DIP,
                crate::model::MIN_TEXT_FONT_SIZE_DIP,
                18.0
            ]
        );
        let radii: Vec<f32> = engine.doc.steps.iter().map(|s| s.radius_dip).collect();
        assert_eq!(
            radii,
            vec![
                crate::model::MAX_STEP_RADIUS_DIP,
                crate::model::MAX_STEP_RADIUS_DIP,
                crate::model::MIN_STEP_RADIUS_DIP,
                14.0
            ]
        );
    }

    #[test]
    fn load_json_rejects_item_opacity_out_of_range_and_non_finite_fields() {
        let mut engine = test_engine();
        engine.doc.shapes.push(ShapeItem::default());
        engine.doc.texts.push(TextItem::default());
        engine.doc.steps.push(StepBadgeItem::default());
        for bad in [
            doc_json_with(&engine, |d| d.shapes[0].opacity = 5.0),
            doc_json_with(&engine, |d| d.texts[0].opacity = -0.5),
            doc_json_with(&engine, |d| d.steps[0].opacity = 2.0),
        ] {
            assert!(engine.load_json(&bad).is_err());
        }
        let overflow = r#"{"schema_version":1,"monitor":{"id":1,"x":0,"y":0,"width":1920,"height":1080,"dpi_scale":1.0},"shapes":[{"id":1,"kind":"Rect","color":{"r":1,"g":2,"b":3,"a":255},"width_dip":1e39,"start":[0.1,0.1],"end":[0.2,0.2],"filled":false}]}"#;
        assert!(engine.load_json(overflow).is_err());

        // JSON cannot encode NaN/Inf, so exercise the finite validator via direct mutation.
        let mut doc = engine.doc.clone();
        validate_board_document_finite(&doc).unwrap();
        doc.shapes[0].width_dip = f32::NAN;
        assert!(validate_board_document_finite(&doc).is_err());
        doc.shapes[0].width_dip = 4.0;
        doc.shapes[0].opacity = f32::INFINITY;
        assert!(validate_board_document_finite(&doc).is_err());
        doc.shapes[0].opacity = 1.0;
        doc.texts[0].font_size_dip = f32::NEG_INFINITY;
        assert!(validate_board_document_finite(&doc).is_err());
        doc.texts[0].font_size_dip = 18.0;
        doc.texts[0].opacity = f32::NAN;
        assert!(validate_board_document_finite(&doc).is_err());
        doc.texts[0].opacity = 1.0;
        doc.steps[0].radius_dip = f32::INFINITY;
        assert!(validate_board_document_finite(&doc).is_err());
        doc.steps[0].radius_dip = 14.0;
        doc.steps[0].opacity = f32::NAN;
        assert!(validate_board_document_finite(&doc).is_err());
    }

    #[test]
    fn mark_shape_dirty_zoomed_bounds_huge_width_to_corner_tiles() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 4096, 4096, 1.0).unwrap();
        let shape = |width_dip: f32| ShapeItem {
            id: 1,
            kind: ShapeKind::Arrow,
            width_dip,
            start: (0.01, 0.01),
            end: (0.05, 0.03),
            ..Default::default()
        };
        let dirty_for = |width_dip: f32, zoom: f32, center: (f32, f32)| {
            let mut tiles = TileGrid::new(4096, 4096);
            mark_shape_dirty_zoomed(&mon, &mut tiles, &shape(width_dip), zoom, center);
            let mut dirty = tiles.take_dirty_tiles();
            dirty.sort_unstable();
            dirty
        };
        let legit = dirty_for(crate::model::MAX_STROKE_WIDTH_DIP, 1.0, (0.5, 0.5));
        assert!(!legit.is_empty() && legit.len() < 64);
        assert!(legit.iter().all(|t| t.tx < 4 && t.ty < 4));
        for width in [1e30, 2e38, f32::MAX] {
            assert_eq!(dirty_for(width, 1.0, (0.5, 0.5)), legit);
        }
        let zoomed = dirty_for(2e38, 2.0, (0.0, 0.0));
        assert!(!zoomed.is_empty() && zoomed.len() < 256);
        assert!(zoomed.iter().all(|t| t.tx < 8 && t.ty < 8));
        for width in [-50.0, f32::NAN] {
            let dirty = dirty_for(width, 1.0, (0.5, 0.5));
            assert!(!dirty.is_empty() && dirty.len() < 64);
        }
    }

    #[test]
    fn load_json_clamps_corrupt_stroke_width_to_max_legit_width() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let raw = r#"{"schema_version":1,"monitor":{"id":1,"x":0,"y":0,"width":1920,"height":1080,"dpi_scale":1.0},"strokes":[{"id":1,"tool":"Highlighter","color":{"r":79,"g":124,"b":255,"a":255},"base_width_dip":3.4e38,"points":[],"fading":false,"opacity":1.0,"created_at_us":0},{"id":2,"tool":"Pen","color":{"r":79,"g":124,"b":255,"a":255},"base_width_dip":-5.0,"points":[],"fading":false,"opacity":1.0,"created_at_us":0},{"id":3,"tool":"Pen","color":{"r":79,"g":124,"b":255,"a":255},"base_width_dip":6.5,"points":[],"fading":false,"opacity":1.0,"created_at_us":0}]}"#;
        engine.load_json(raw).unwrap();
        let widths: Vec<f32> = engine
            .doc
            .strokes
            .iter()
            .map(|s| s.base_width_dip)
            .collect();
        assert_eq!(widths, vec![crate::model::MAX_STROKE_WIDTH_DIP, 0.0, 6.5]);
    }

    fn draw_pen_stroke_with_points(
        engine: &mut CapInkEngine,
        base_x: f32,
        base_y: f32,
        points: usize,
        timestamp_us: u64,
    ) {
        engine.active_tool = ToolKind::Pen;
        for index in 0..points {
            let phase = if index == 0 {
                PointerPhase::Down
            } else if index + 1 == points {
                PointerPhase::Up
            } else {
                PointerPhase::Move
            };
            let step = index as f32 * 0.001;
            assert_eq!(
                engine.handle_pointer(
                    PointerSource::Pen,
                    PenButton::Primary,
                    phase,
                    PointSample::new(
                        base_x + step,
                        base_y + step * 0.5,
                        0.5,
                        timestamp_us + index as u64 * 1_000,
                    ),
                ),
                PointerResolution::Applied
            );
        }
    }

    #[test]
    fn clear_board_undo_redo_swaps_owned_vectors_and_restores_fading_across_cycles() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        // 90 solid strokes + 10 fading strokes, each with 10 points.
        for id in 1..=100u64 {
            let fading = id > 90;
            let points = (0..10)
                .map(|point| {
                    PointSample::new(
                        0.02 + (id % 10) as f32 * 0.09 + point as f32 * 0.002,
                        0.05 + (id / 10) as f32 * 0.08 + point as f32 * 0.001,
                        0.5,
                        id * 100_000 + point as u64 * 1_000,
                    )
                })
                .collect();
            engine.doc.strokes.push(Stroke {
                id,
                tool: ToolKind::Pen,
                points,
                fading,
                created_at_us: id * 100_000,
                ..Stroke::default()
            });
        }
        // 2 solid + 1 fading shape, text and step badge.
        for id in 201..=203u64 {
            let fading = id == 203;
            engine.doc.shapes.push(ShapeItem {
                id,
                fading,
                ..ShapeItem::default()
            });
            engine.doc.texts.push(TextItem {
                id,
                markdown: format!("Note {id}"),
                fading,
                ..TextItem::default()
            });
            engine.doc.steps.push(StepBadgeItem {
                id,
                number: (id - 200) as u32,
                fading,
                ..StepBadgeItem::default()
            });
        }
        engine.recount_fading();

        assert_eq!(engine.doc.strokes.len(), 100);
        assert_eq!(engine.doc.shapes.len(), 3);
        assert_eq!(engine.doc.texts.len(), 3);
        assert_eq!(engine.doc.steps.len(), 3);
        assert_eq!(
            engine
                .doc
                .strokes
                .iter()
                .map(|s| s.points.len())
                .sum::<usize>(),
            1_000
        );
        assert_eq!(engine.fading_stroke_count, 10);
        assert_eq!(engine.fading_item_count, 3);
        assert!(engine.has_active_animations());

        let expected_strokes = engine.doc.strokes.clone();
        let expected_shapes = engine.doc.shapes.clone();
        let expected_texts = engine.doc.texts.clone();
        let expected_steps = engine.doc.steps.clone();
        let stroke_ids: Vec<u64> = expected_strokes.iter().map(|s| s.id).collect();

        engine.clear();
        assert!(engine.doc.strokes.is_empty());
        assert!(engine.doc.shapes.is_empty());
        assert!(engine.doc.texts.is_empty());
        assert!(engine.doc.steps.is_empty());
        assert_eq!(engine.fading_stroke_count, 0);
        assert_eq!(engine.fading_item_count, 0);
        assert!(!engine.has_active_animations());
        assert!(!engine.take_dirty_tiles().is_empty());

        // Multiple undo/redo cycles must move the same owned vectors back and forth.
        for cycle in 0..4 {
            let rev_before_undo = engine.committed_revision();
            assert!(engine.undo(), "undo cycle {cycle}");
            assert_eq!(engine.doc.strokes, expected_strokes, "cycle {cycle}");
            assert_eq!(
                engine.doc.strokes.iter().map(|s| s.id).collect::<Vec<_>>(),
                stroke_ids,
                "stroke order/ids cycle {cycle}"
            );
            assert_eq!(engine.doc.shapes, expected_shapes, "cycle {cycle}");
            assert_eq!(engine.doc.texts, expected_texts, "cycle {cycle}");
            assert_eq!(engine.doc.steps, expected_steps, "cycle {cycle}");
            assert_eq!(engine.fading_stroke_count, 10, "cycle {cycle}");
            assert_eq!(engine.fading_item_count, 3, "cycle {cycle}");
            assert!(engine.has_active_animations(), "cycle {cycle}");
            assert_eq!(engine.committed_revision(), rev_before_undo + 1);
            assert!(!engine.take_dirty_tiles().is_empty(), "cycle {cycle}");

            let rev_before_redo = engine.committed_revision();
            assert!(engine.redo(), "redo cycle {cycle}");
            assert!(engine.doc.strokes.is_empty(), "cycle {cycle}");
            assert!(engine.doc.shapes.is_empty(), "cycle {cycle}");
            assert!(engine.doc.texts.is_empty(), "cycle {cycle}");
            assert!(engine.doc.steps.is_empty(), "cycle {cycle}");
            assert_eq!(engine.fading_stroke_count, 0, "cycle {cycle}");
            assert_eq!(engine.fading_item_count, 0, "cycle {cycle}");
            assert!(!engine.has_active_animations(), "cycle {cycle}");
            assert_eq!(engine.committed_revision(), rev_before_redo + 1);
            assert!(!engine.take_dirty_tiles().is_empty(), "cycle {cycle}");
        }

        // A final undo after redo must still restore the complete board (redo captured it).
        assert!(engine.undo());
        assert_eq!(engine.doc.strokes, expected_strokes);
        assert_eq!(engine.doc.shapes, expected_shapes);
        assert_eq!(engine.doc.texts, expected_texts);
        assert_eq!(engine.doc.steps, expected_steps);
        assert_eq!(engine.fading_stroke_count, 10);
        assert_eq!(engine.fading_item_count, 3);
        assert!(engine.redo());
        assert!(engine.doc.strokes.is_empty());
        assert!(!engine.redo());
    }

    #[test]
    fn clear_board_undo_then_new_edit_drops_redo_and_keeps_history_consistent() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        draw_pen_stroke_with_points(&mut engine, 0.1, 0.1, 4, 1_000);
        draw_pen_stroke_with_points(&mut engine, 0.3, 0.3, 4, 10_000);
        engine.add_text_block((0.5, 0.5), 16.0, "Keep".into());
        let expected_strokes = engine.doc.strokes.clone();
        let expected_texts = engine.doc.texts.clone();

        engine.clear();
        assert!(engine.undo());
        assert_eq!(engine.doc.strokes, expected_strokes);
        assert_eq!(engine.doc.texts, expected_texts);

        // A new edit after undo must invalidate the pending ClearBoard redo.
        draw_pen_stroke_with_points(&mut engine, 0.7, 0.7, 4, 20_000);
        assert_eq!(engine.doc.strokes.len(), expected_strokes.len() + 1);
        assert_eq!(engine.doc.texts, expected_texts);
        assert!(!engine.redo());
        assert_eq!(engine.doc.strokes.len(), expected_strokes.len() + 1);
        assert_eq!(engine.doc.texts, expected_texts);

        // Undo removes the new stroke, leaving the restored board untouched.
        assert!(engine.undo());
        assert_eq!(engine.doc.strokes, expected_strokes);
        assert_eq!(engine.doc.texts, expected_texts);
        assert!(engine.redo());
        assert_eq!(engine.doc.strokes.len(), expected_strokes.len() + 1);
    }
}
