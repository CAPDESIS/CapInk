#![forbid(unsafe_code)]
//! CapInk Core Engine: normalized vector ink model, One-Euro smoothing,
//! strict palm rejection, 256px dirty-tile tracking, adaptive quality tiers,
//! AltGr-safe US/LATAM hotkeys, undo/redo history, and pure-Rust PDF 1.4 export.

pub mod engine;
pub mod export_pdf;
pub mod filter;
pub mod history;
pub mod hotkeys;
pub mod model;
pub mod palm;
pub mod quality;
pub mod tiles;

pub use engine::{CapInkEngine, EngineConfig, PointerPhase, PointerResolution, PointerStats};
pub use export_pdf::export_board_to_pdf;
pub use filter::{OneEuroFilter2D, RibbonVertex, StrokeRibbon, tessellate_stroke};
pub use history::HistoryOp;
pub use hotkeys::{
    Action, HotkeyBinding, HotkeyError, HotkeyProfile, KeyCode, KeyboardLayout, Modifiers,
};
pub use model::{
    BoardDocument, BoardMode, ColorRgba, MarkdownBlock, MarkdownLine, MonitorId, MonitorRect,
    PointSample, ShapeItem, Stroke, TextItem, ToolKind, parse_markdown_lines,
};
pub use palm::{PalmRejectionConfig, PalmRejectionState, PenButton, PointerSource};
pub use quality::{QualityController, QualityPolicy, QualityTier};
pub use tiles::{DirtyRect, DirtyTile, TILE_SIZE, TileGrid};
