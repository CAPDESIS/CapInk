#![forbid(unsafe_code)]
//! CapInk Core Engine: persistent configuration, normalized vector ink model,
//! One-Euro smoothing, strict palm rejection, 256px dirty-tile bitset tracking,
//! adaptive quality tiers, AltGr-safe US/LATAM hotkeys, multi-page undo/redo
//! history, and pure-Rust PDF 1.4 export.

pub mod config;
pub mod engine;
pub mod export_pdf;
pub mod filter;
pub mod history;
pub mod hotkeys;
pub mod model;
pub mod palm;
pub mod quality;
pub mod tiles;

pub use config::{
    AppConfig, CanvasConfig, ConfigError, FadingInkConfig, HotkeysConfig, InputConfig,
    NetworkControlConfig, PaletteConfig, PerformanceConfig, RendererBackend, SpotlightConfig,
    SystemConfig, TabletBackend, ToolbarConfig, ToolbarItem, ToolbarOrientation, ToolbarPosition,
    ToolbarTheme, ToolsConfig,
};
pub use engine::{
    BoardPageState, CapInkEngine, EngineConfig, PointerPhase, PointerResolution, PointerStats,
};
pub use export_pdf::{export_board_to_pdf, export_deck_to_pdf};
pub use filter::{
    OneEuroFilter2D, RibbonVertex, StrokeRibbon, pressure_radius_dip, pressure_radius_dip_with,
    tessellate_stroke,
};
pub use history::{HistoryOp, HistoryStack};
pub use hotkeys::{
    Action, HotkeyBinding, HotkeyError, HotkeyProfile, KeyCode, KeyboardLayout, Modifiers,
};
pub use model::{
    Aabb2D, ActiveTextSession, BoardDeck, BoardDocument, BoardMode, CHUNK_SIZE, ColorRgba,
    FrozenFrame, GridStyle, MarkdownBlock, MarkdownLine, ModelError, MonitorId, MonitorRect,
    PointSample, SegmentChunk, ShapeItem, ShapeKind, StepBadgeItem, Stroke, StrokeStyleKind,
    TextItem, ToolKind, parse_markdown_lines,
};
pub use palm::{PalmDecision, PalmRejectionConfig, PalmRejectionState, PenButton, PointerSource};
pub use quality::{QualityController, QualityPolicy, QualityTier};
pub use tiles::{DirtyRect, DirtyTile, TILE_SIZE, TileGrid};
