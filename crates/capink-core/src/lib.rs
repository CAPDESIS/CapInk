#![forbid(unsafe_code)]
#![deny(missing_docs)]
//! CapInk Core Engine: persistent configuration, normalized vector ink model,
//! One-Euro smoothing, strict palm rejection, 256px dirty-tile bitset tracking,
//! adaptive quality tiers, AltGr-safe US/LATAM hotkeys, multi-page undo/redo
//! history, and pure-Rust PDF 1.4 export.
//!
//! # Example
//!
//! ```
//! use capink_core::debounce::{ActionDebouncer, DebounceKey};
//!
//! let mut debouncer = ActionDebouncer::new(220);
//! assert!(debouncer.try_trigger(DebounceKey::ToggleOverlay, 1_000));
//! // A double click 50 ms later is suppressed; repeatable actions never are.
//! assert!(!debouncer.try_trigger(DebounceKey::ToggleOverlay, 1_050));
//! assert!(debouncer.try_trigger(DebounceKey::Repeatable, 1_050));
//! ```

/// Persistent configuration types and validation helpers.
pub mod config;
/// Deterministic action debouncing and single-flight guards.
pub mod debounce;
/// Main drawing engine state machine and presenter helpers.
pub mod engine;
/// Pure-Rust PDF 1.4 board and deck exporter.
pub mod export_pdf;
/// One-Euro pointer smoothing and variable-width stroke tessellation.
pub mod filter;
/// Hardware probing and adaptive performance profile recommendations.
pub mod hardware;
/// Multi-page undo/redo history stack.
pub mod history;
/// AltGr-safe US/LATAM keyboard layout mapping and hotkey bindings.
pub mod hotkeys;
/// Localized UI string tables and formatting helpers.
pub mod i18n;
/// Normalized vector ink document model and color utilities.
pub mod model;
/// Strict stylus-only palm rejection state machine.
pub mod palm;
/// Adaptive rendering quality tier controller.
pub mod quality;
/// Atomic, bounded multi-page session recovery snapshots.
pub mod recovery;
/// Privacy Redact paint order and removal of covered content from vector exports.
pub mod redact;
/// High-level action and toolbar dispatch producing host effects.
pub mod session;
/// Compact 256px dirty-tile invalidation bitset.
pub mod tiles;
/// Temporary file cleanup utilities.
pub mod tmpsweep;
/// Floating toolbar layout, palette, and hit-testing logic.
pub mod toolbar;

pub use config::{
    AccessibilityConfig, AccountLicenseBadge, AccountLicenseConfig, AppConfig, CameraBubbleConfig,
    CameraCorner, CameraFilter, CameraRingLight, CameraShape, CanvasConfig, ConfigError,
    CursorHighlightConfig, CursorHighlightShape, DisplayConfig, FadingInkConfig, HotkeysConfig,
    InputConfig, KeyCastConfig, KeyCastPosition, KeyCastStyle, MonitorTargetMode, MotionPreference,
    NetworkControlConfig, PaletteConfig, PerformanceConfig, RendererBackend, SpotlightConfig,
    SystemConfig, TabletBackend, ToolbarConfig, ToolbarItem, ToolbarOrientation, ToolbarPosition,
    ToolbarTheme, ToolsConfig, UpdateChannel, format_keycast_token, format_keycast_token_ascii,
};
pub use debounce::{ActionDebouncer, DebounceKey};
pub use engine::{
    ActionHudState, BoardPageState, CapInkEngine, ClickRipple, EngineConfig, KeyCapEntry,
    KeyCastHudState, PointerPhase, PointerResolution, PointerStats, PresenterTimer,
    RIPPLE_DURATION_US,
};
pub use export_pdf::{export_board_to_pdf, export_deck_to_pdf, format_export_pdf_filename};
pub use filter::{
    OneEuroFilter2D, RibbonVertex, StrokeRibbon, pressure_radius_dip, pressure_radius_dip_with,
    tessellate_stroke,
};
pub use hardware::{
    GpuAdapterInfo, GpuClass, GpuVendor, HardwareProfileSpec, HardwareRecommendation,
    PerformanceProfile, PowerSource, ProfileAdvisory, ProfileAdvisoryCode, SimdTier,
    TARGET_FPS_AUTO, TARGET_FPS_MIN, TARGET_FPS_UNCAPPED, animation_timer_ms_for_fps,
    frame_budget_us_for_fps, parse_target_fps_override, recommend_profile,
    resolve_effective_target_fps, sanitize_target_fps,
};
pub use history::{HistoryOp, HistoryStack};
pub use hotkeys::{
    Action, HotkeyBinding, HotkeyError, HotkeyProfile, HotkeyScope, KeyCode, KeyboardLayout,
    Modifiers,
};
pub use i18n::{
    LanguageSetting, Locale, UiKey, format_monitor_label, format_refresh_auto_label,
    keycast_style_label, tr,
};
pub use model::{
    Aabb2D, ActiveTextSession, BRIGHT_LUMA_THRESHOLD, BoardDeck, BoardDocument, BoardMode,
    CHUNK_SIZE, ColorRgba, DEFAULT_TEXT_FONT_FAMILY, FontGenericCategory, FrozenFrame, GridStyle,
    MAX_STROKE_WIDTH_DIP, MarkdownBlock, MarkdownLine, MarkdownLineRef, ModelError, MonitorId,
    MonitorRect, PRESET_FONT_FAMILIES, PointSample, SegmentChunk, ShapeItem, ShapeKind,
    StepBadgeItem, Stroke, StrokeStyleKind, TextItem, ToolKind, classify_font_family,
    contrast_text_color, default_text_font_family, hsv_to_rgba, is_bright_color,
    iter_markdown_lines, parse_markdown_lines, perceived_luma, rainbow_color_at_arc,
    sanitize_font_family,
};
pub use palm::{PalmDecision, PalmRejectionConfig, PalmRejectionState, PenButton, PointerSource};
pub use quality::{QualityController, QualityPolicy, QualityTier};
pub use recovery::{
    CrashRecovery, MAX_RECOVERY_BYTES, RECOVERY_FILE_NAME, RecoveryError, clear_recovery,
    load_recovery, recovery_path_for_config, save_recovery_atomic,
};
pub use session::{
    HostEffect, adjust_active_tool_width, apply_action, apply_toolbar_item, zoom_toward_cursor,
};
pub use tiles::{DirtyRect, DirtyTile, TILE_SIZE, TileGrid};
pub use toolbar::{
    ANIM_SETTLE_EPS, BASE_BTN_H, BASE_BTN_W, BASE_GRIP_W, BOARD_COLOR_FOREST, BOARD_COLOR_NAVY,
    BOARD_COLOR_PAPER, BOARD_COLOR_PRESETS, BOARD_COLOR_SLATE, BOARD_COLOR_WARM, COL_ACTIVE_COBALT,
    COL_BLACKBOARD_BG, COL_BORDER_SLATE, COL_CLICK_SKY, COL_CLOSE_ROSE, COL_DIVIDER, COL_FG_BRIGHT,
    COL_FG_ICON, COL_FG_MUTED, COL_FREEZE_AMBER, COL_HOVER_GLASS, COL_OBSIDIAN_BG,
    COL_STEALTH_EMERALD, COL_WHITE, COL_WHITEBOARD_BG, HALO_COLOR_AMBER, HALO_COLOR_BLUE,
    HALO_COLOR_GREEN, HALO_COLOR_PINK, HALO_COLOR_PRESETS, OBS_BG_RGBA, ResolvedTheme,
    ResponsiveToolbarLayout, ToolbarAnimState, ToolbarPalette, ToolbarSlot, build_slots,
    button_tooltip_for_slot, button_tooltip_for_slot_localized, compute_responsive_toolbar_layout,
    compute_responsive_toolbar_layout_oriented, compute_toolbar_origin_for_dims,
    compute_toolbar_origin_in_rect, compute_toolbar_origin_responsive, effective_scale,
    highlighter_swatch_color, hit_test_slot_index, hit_test_slot_index_layout,
    hit_test_slot_index_oriented, is_divider_before, is_tool_slot, item_matches_tool, lerp_color,
    scale_px_with, slot_bounds_px, slot_bounds_px_layout, slot_left_px, slot_left_px_layout,
    slot_rect_px_oriented, tool_slot_index, toolbar_dimensions_for, toolbar_dimensions_for_scale,
};
