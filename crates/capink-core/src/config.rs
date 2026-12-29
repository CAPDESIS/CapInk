use crate::hardware::PerformanceProfile;
use crate::hotkeys::{Action, HotkeyBinding, HotkeyError, HotkeyProfile, KeyboardLayout};
use crate::i18n::LanguageSetting;
use crate::model::{
    BoardMode, ColorRgba, GridStyle, StrokeStyleKind, ToolKind, default_text_font_family,
    sanitize_font_family,
};
use crate::palm::PalmRejectionConfig;
use crate::quality::QualityPolicy;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use thiserror::Error;

#[inline]
fn clamp_finite(value: f32, default: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        default
    }
}

/// Errors returned when loading or saving configuration files.
#[derive(Debug, Error)]
pub enum ConfigError {
    /// Filesystem I/O failure.
    #[error("config I/O error: {0}")]
    Io(#[from] std::io::Error),
    /// JSON serialization or deserialization failure.
    #[error("config JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Persisted ink color palette and currently selected swatch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaletteConfig {
    /// Ordered list of RGBA palette swatches.
    pub colors: Vec<ColorRgba>,
    /// Index of the active swatch in [`Self::colors`].
    pub active_index: usize,
}

impl Default for PaletteConfig {
    fn default() -> Self {
        Self {
            colors: ColorRgba::default_palette().to_vec(),
            active_index: 0,
        }
    }
}

impl PaletteConfig {
    /// Minimum number of colors retained after sanitization.
    pub const MIN_COLORS: usize = 6;
    /// Maximum number of colors retained after sanitization.
    pub const MAX_COLORS: usize = 24;

    /// Clamps the palette length to `[MIN_COLORS, MAX_COLORS]` and resets out-of-range selection.
    pub fn sanitize(&mut self) {
        if self.colors.len() < Self::MIN_COLORS {
            let defaults = ColorRgba::default_palette();
            while self.colors.len() < Self::MIN_COLORS {
                let idx = self.colors.len() % defaults.len();
                self.colors.push(defaults[idx]);
            }
        } else if self.colors.len() > Self::MAX_COLORS {
            self.colors.truncate(Self::MAX_COLORS);
        }
        if self.active_index >= self.colors.len() {
            self.active_index = 0;
        }
    }
}

/// Default widths, opacities, and style settings for drawing tools.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolsConfig {
    /// Base pen stroke width in device-independent pixels.
    pub base_pen_width_dip: f32,
    /// Highlighter stroke width in device-independent pixels.
    pub highlighter_width_dip: f32,
    /// Laser pointer trail width in device-independent pixels.
    pub laser_width_dip: f32,
    /// Shape outline stroke width in device-independent pixels.
    pub shape_width_dip: f32,
    /// Normalized eraser radius relative to the canvas dimension.
    pub eraser_radius_norm: f32,
    /// Default opacity for highlighter strokes in `[0.05, 1.0]`.
    pub highlighter_opacity: f32,
    /// Whether newly drawn shapes are filled by default.
    pub shape_filled_default: bool,
    /// Default stroke dash style for new ink and shape elements.
    pub default_stroke_style: StrokeStyleKind,
    /// Enables rainbow gradient cycling along pen strokes.
    #[serde(default)]
    pub rainbow_ink: bool,
    /// Angle snapping increment in degrees when constraining lines or arrows.
    pub snap_angle_deg: f32,
    /// Default font size in device-independent pixels for text annotations.
    pub text_font_size_dip: f32,
    /// Sanitized font family name for text annotations.
    #[serde(default = "default_text_font_family")]
    pub text_font_family: String,
    /// Renders text annotations in bold by default.
    #[serde(default)]
    pub text_bold: bool,
    /// Renders text annotations in italics by default.
    #[serde(default)]
    pub text_italic: bool,
    /// Draws a rounded background pill behind text annotations by default.
    #[serde(default)]
    pub text_background_pill: bool,
    /// Radius of numbered step badges in device-independent pixels.
    pub step_badge_radius_dip: f32,
    /// Optional per-tool width overrides in device-independent pixels.
    pub per_tool_widths: BTreeMap<ToolKind, f32>,
    /// Optional per-tool opacity overrides in `[0.05, 1.0]`.
    pub per_tool_opacities: BTreeMap<ToolKind, f32>,
}

impl Default for ToolsConfig {
    fn default() -> Self {
        Self {
            base_pen_width_dip: 4.0,
            highlighter_width_dip: 18.0,
            laser_width_dip: 5.6,
            shape_width_dip: 4.0,
            eraser_radius_norm: 0.02,
            highlighter_opacity: 0.533,
            shape_filled_default: false,
            default_stroke_style: StrokeStyleKind::Solid,
            rainbow_ink: false,
            snap_angle_deg: 15.0,
            text_font_size_dip: 18.0,
            text_font_family: default_text_font_family(),
            text_bold: false,
            text_italic: false,
            text_background_pill: false,
            step_badge_radius_dip: 14.0,
            per_tool_widths: BTreeMap::new(),
            per_tool_opacities: BTreeMap::new(),
        }
    }
}

impl ToolsConfig {
    /// Clamps numeric fields, sanitizes the font family, and normalizes per-tool maps.
    pub fn sanitize(&mut self) {
        self.base_pen_width_dip = clamp_finite(self.base_pen_width_dip, 4.0, 0.5, 64.0);
        self.highlighter_width_dip = clamp_finite(self.highlighter_width_dip, 18.0, 2.0, 128.0);
        self.laser_width_dip = clamp_finite(self.laser_width_dip, 5.6, 0.5, 64.0);
        self.shape_width_dip = clamp_finite(self.shape_width_dip, 4.0, 0.5, 64.0);
        self.eraser_radius_norm = clamp_finite(self.eraser_radius_norm, 0.02, 0.002, 0.2);
        self.highlighter_opacity = clamp_finite(self.highlighter_opacity, 0.533, 0.05, 1.0);
        self.snap_angle_deg = clamp_finite(self.snap_angle_deg, 15.0, 1.0, 90.0);
        self.text_font_size_dip = clamp_finite(self.text_font_size_dip, 18.0, 8.0, 128.0);
        self.text_font_family = sanitize_font_family(&self.text_font_family);
        self.step_badge_radius_dip = clamp_finite(self.step_badge_radius_dip, 14.0, 6.0, 64.0);

        for width in self.per_tool_widths.values_mut() {
            *width = clamp_finite(*width, 4.0, 0.5, 128.0);
        }
        for opacity in self.per_tool_opacities.values_mut() {
            *opacity = clamp_finite(*opacity, 1.0, 0.05, 1.0);
        }
    }
}

/// Platform tablet/stylus input backend selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum TabletBackend {
    /// Automatically choose the best available backend for the host OS.
    #[default]
    Auto,
    /// Windows Ink API.
    WindowsInk,
    /// Legacy Wintab driver API.
    Wintab,
    /// Generic pointer events API.
    PointerEvents,
}

/// Stylus pressure, tilt, smoothing, and palm-rejection settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputConfig {
    /// Exponent curve applied to normalized stylus pressure.
    pub pressure_gamma: f32,
    /// Minimum stroke width ratio at lowest non-zero pressure.
    pub pressure_min_width_ratio: f32,
    /// Strength of tilt-based shading adjustments.
    pub tilt_shading_strength: f32,
    /// Enables One Euro stroke smoothing.
    pub smoothing_enabled: bool,
    /// Minimum cutoff frequency in Hz for stroke smoothing.
    pub min_cutoff_hz: f32,
    /// Speed coefficient controlling adaptive smoothing responsiveness.
    pub beta: f32,
    /// Derivative cutoff frequency in Hz for stroke smoothing.
    pub d_cutoff_hz: f32,
    /// Palm-rejection thresholds and guard durations.
    pub palm_rejection: PalmRejectionConfig,
    /// Enables switching to the eraser when using the stylus tail end.
    pub eraser_tip_enabled: bool,
    /// Preferred tablet input backend.
    pub tablet_backend: TabletBackend,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            pressure_gamma: 1.0,
            pressure_min_width_ratio: 0.25,
            tilt_shading_strength: 0.25,
            smoothing_enabled: true,
            min_cutoff_hz: 3.0,
            beta: 0.08,
            d_cutoff_hz: 1.0,
            palm_rejection: PalmRejectionConfig::default(),
            eraser_tip_enabled: true,
            tablet_backend: TabletBackend::Auto,
        }
    }
}

impl InputConfig {
    /// Clamps filter, pressure, tilt, and palm-rejection parameters into valid bounds.
    pub fn sanitize(&mut self) {
        self.pressure_gamma = clamp_finite(self.pressure_gamma, 1.0, 0.2, 4.0);
        self.pressure_min_width_ratio =
            clamp_finite(self.pressure_min_width_ratio, 0.25, 0.05, 1.0);
        self.tilt_shading_strength = clamp_finite(self.tilt_shading_strength, 0.25, 0.0, 2.0);
        self.min_cutoff_hz = clamp_finite(self.min_cutoff_hz, 3.0, 0.1, 30.0);
        self.beta = clamp_finite(self.beta, 0.08, 0.0, 5.0);
        self.d_cutoff_hz = clamp_finite(self.d_cutoff_hz, 1.0, 0.1, 30.0);
        self.palm_rejection.post_lift_guard_ms = self.palm_rejection.post_lift_guard_ms.min(5_000);
    }
}

mod overrides_as_vec {
    use crate::hotkeys::{Action, HotkeyBinding};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::BTreeMap;

    #[derive(Serialize, Deserialize)]
    struct OverrideEntry {
        action: Action,
        binding: HotkeyBinding,
    }

    pub fn serialize<S>(
        map: &BTreeMap<Action, HotkeyBinding>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let entries: Vec<OverrideEntry> = map
            .iter()
            .map(|(&action, &binding)| OverrideEntry { action, binding })
            .collect();
        entries.serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<BTreeMap<Action, HotkeyBinding>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let entries = Vec::<OverrideEntry>::deserialize(deserializer)?;
        let mut map = BTreeMap::new();
        for entry in entries {
            map.insert(entry.action, entry.binding);
        }
        Ok(map)
    }
}

/// Keyboard layout, global shortcut toggle, and user binding overrides.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeysConfig {
    /// Active keyboard layout used to resolve default bindings and AltGr safety rules.
    pub layout: KeyboardLayout,
    /// Enables global OS-level shortcuts while the overlay is inactive.
    pub global_enabled: bool,
    /// Per-action overrides layered over the layout's default hotkey profile.
    #[serde(with = "overrides_as_vec")]
    pub overrides: BTreeMap<Action, HotkeyBinding>,
}

impl Default for HotkeysConfig {
    fn default() -> Self {
        Self {
            layout: KeyboardLayout::UsAnsi,
            global_enabled: true,
            overrides: BTreeMap::new(),
        }
    }
}

impl HotkeysConfig {
    /// Drops invalid, duplicate, or colliding overrides so the resolved profile stays valid.
    pub fn sanitize(&mut self) {
        let defaults = HotkeyProfile::default_for(self.layout);
        let raw_overrides = std::mem::take(&mut self.overrides);
        let mut filtered: BTreeMap<Action, HotkeyBinding> = BTreeMap::new();
        for (action, binding) in raw_overrides {
            let has_modifier = binding.modifiers.ctrl
                || binding.modifiers.alt
                || binding.modifiers.meta
                || binding.modifiers.right_alt_gr;
            if !has_modifier {
                continue;
            }
            if self.layout == KeyboardLayout::LatamEs && binding.modifiers.collides_with_alt_gr() {
                continue;
            }
            if filtered.values().any(|&b| b == binding) {
                continue;
            }
            filtered.insert(action, binding);
        }

        // Drop only overrides colliding with non-overridden defaults; swaps/cycles stay valid.
        loop {
            let mut colliding_override = None;
            for (&action, &binding) in &filtered {
                let hits_unoverridden_default =
                    defaults.bindings.iter().any(|(&def_act, &def_bind)| {
                        def_act != action && !filtered.contains_key(&def_act) && def_bind == binding
                    });
                if hits_unoverridden_default {
                    colliding_override = Some(action);
                    break;
                }
            }
            if let Some(act) = colliding_override {
                filtered.remove(&act);
            } else {
                break;
            }
        }

        let mut profile = defaults;
        for (&action, &binding) in &filtered {
            profile.bindings.insert(action, binding);
        }
        if profile.validate().is_ok() {
            self.overrides = filtered;
        } else {
            self.overrides.clear();
        }
    }

    /// Builds a validated `HotkeyProfile` by applying `overrides` onto the layout's defaults.
    pub fn resolve_profile(&self) -> Result<HotkeyProfile, HotkeyError> {
        let mut profile = HotkeyProfile::default_for(self.layout);
        for (&action, &binding) in &self.overrides {
            profile.bindings.insert(action, binding);
        }
        profile.validate()?;
        Ok(profile)
    }
}

/// Docked or custom normalized screen position for the floating toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum ToolbarPosition {
    /// Docked near the top-left corner.
    TopLeft,
    /// Centered near the top edge.
    TopCenter,
    /// Docked near the top-right corner.
    TopRight,
    /// Docked near the bottom-left corner.
    BottomLeft,
    /// Centered near the bottom edge.
    #[default]
    BottomCenter,
    /// Docked near the bottom-right corner.
    BottomRight,
    /// Custom normalized anchor position in `[0.0, 1.0]`.
    Custom {
        /// Normalized horizontal position in `[0.0, 1.0]`.
        x_norm: f32,
        /// Normalized vertical position in `[0.0, 1.0]`.
        y_norm: f32,
    },
}

/// Layout orientation of the floating toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ToolbarOrientation {
    /// Buttons arranged in a horizontal bar.
    #[default]
    Horizontal,
    /// Buttons arranged in a vertical rail.
    Vertical,
}

/// Visual theme for the floating toolbar chrome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ToolbarTheme {
    /// Dark translucent chrome.
    Dark,
    /// Light translucent chrome.
    Light,
    /// Follow the operating system appearance.
    #[default]
    System,
    /// High-contrast accessible chrome.
    HighContrast,
}

/// Motion reduction preference for UI transitions and animations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum MotionPreference {
    /// Follow the operating system reduced-motion setting.
    #[default]
    System,
    /// Minimize or disable non-essential animations.
    Reduced,
    /// Allow all animations.
    Full,
}

/// Accessibility preferences affecting motion, contrast, and input debouncing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccessibilityConfig {
    /// Reduced-motion policy for transitions and animations.
    pub reduced_motion: MotionPreference,
    /// Enables high-contrast styling overrides.
    pub high_contrast: bool,
    /// Minimum debounce interval in milliseconds for repeated triggers.
    pub debounce_ms: u64,
}

impl Default for AccessibilityConfig {
    fn default() -> Self {
        Self {
            reduced_motion: MotionPreference::System,
            high_contrast: false,
            debounce_ms: 220,
        }
    }
}

impl AccessibilityConfig {
    /// Caps `debounce_ms` to at most `1_000` milliseconds.
    pub fn sanitize(&mut self) {
        self.debounce_ms = self.debounce_ms.min(1_000);
    }
}

/// Strategy for selecting which monitor(s) the overlay targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum MonitorTargetMode {
    /// Target the monitor containing the active window or cursor.
    #[default]
    ActiveMonitor,
    /// Span across all connected monitors.
    AllMonitors,
    /// Pin the overlay to a specific monitor index.
    SpecificMonitor {
        /// Zero-based monitor index.
        index: usize,
    },
}

/// Display targeting preferences for multi-monitor setups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayConfig {
    /// Active monitor targeting strategy.
    pub monitor_target: MonitorTargetMode,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self {
            monitor_target: MonitorTargetMode::ActiveMonitor,
        }
    }
}

impl DisplayConfig {
    /// Clamps `SpecificMonitor.index` to at most `15`.
    pub fn sanitize(&mut self) {
        if let MonitorTargetMode::SpecificMonitor { index } = &mut self.monitor_target {
            *index = (*index).min(15);
        }
    }
}

/// Individual action or tool button that can appear on the floating toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolbarItem {
    /// Freehand pen tool.
    Pen,
    /// Translucent highlighter tool.
    Highlighter,
    /// Stroke eraser tool.
    Eraser,
    /// Arrow shape tool.
    Arrow,
    /// Rectangle shape tool.
    Rect,
    /// Ellipse shape tool.
    Ellipse,
    /// Straight line tool.
    Line,
    /// Text annotation tool.
    Text,
    /// Numbered step badge tool.
    StepBadge,
    /// Ephemeral laser pointer tool.
    Laser,
    /// Screen spotlight dim/focus toggle.
    Spotlight,
    /// Redaction rectangle tool.
    Redact,
    /// Screen magnification loupe toggle.
    Loupe,
    /// Presenter countdown timer toggle.
    Timer,
    /// Cycle board background mode.
    BoardMode,
    /// Cycle canvas grid style.
    GridStyle,
    /// Toggle frozen screen zoom.
    FreezeZoom,
    /// Cycle active ink color.
    ColorCycle,
    /// Undo the last change.
    Undo,
    /// Redo the last undone change.
    Redo,
    /// Clear all annotations on the active page.
    ClearBoard,
    /// Switch to the previous annotation page.
    PrevPage,
    /// Switch to the next annotation page.
    NextPage,
    /// Capture screen excluding toolbar chrome.
    StealthCapture,
    /// Toggle click-through pass-through mode.
    ClickThrough,
    /// Open the settings window.
    Settings,
    /// Hide the overlay or quit the app.
    HideOrQuit,
    /// Toggle filled shapes by default.
    ToggleFill,
    /// Cycle stroke dash style.
    StrokeStyle,
    /// Decrease active tool width.
    DecreaseWidth,
    /// Increase active tool width.
    IncreaseWidth,
    /// Cycle through preset stroke widths.
    WidthCycle,
    /// Toggle webcam bubble overlay.
    Camera,
    /// Toggle rainbow ink mode.
    Rainbow,
    /// Toggle cursor highlight halo.
    CursorHalo,
}

/// Layout, appearance, and item configuration for the floating toolbar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolbarConfig {
    /// Whether the floating toolbar is shown.
    pub visible: bool,
    /// Docked or custom anchor position on screen.
    pub position: ToolbarPosition,
    /// Horizontal or vertical toolbar layout.
    pub orientation: ToolbarOrientation,
    /// Visual theme for the toolbar surface.
    pub theme: ToolbarTheme,
    /// Toolbar background opacity in `[0.25, 1.0]`.
    pub opacity: f32,
    /// Toolbar UI scale factor in `[0.6, 2.5]`.
    pub scale: f32,
    /// Excludes the toolbar window from screen capture when supported.
    pub excluded_from_capture: bool,
    /// Automatically hides the toolbar while actively drawing.
    pub auto_hide_while_drawing: bool,
    /// Uses [`Self::compact_items`] instead of [`Self::full_items`].
    pub compact: bool,
    /// Ordered buttons shown in compact toolbar mode.
    pub compact_items: Vec<ToolbarItem>,
    /// Ordered buttons shown in full toolbar mode.
    pub full_items: Vec<ToolbarItem>,
}

impl Default for ToolbarConfig {
    fn default() -> Self {
        Self {
            visible: true,
            position: ToolbarPosition::BottomCenter,
            orientation: ToolbarOrientation::Horizontal,
            theme: ToolbarTheme::System,
            opacity: 0.94,
            scale: 1.0,
            excluded_from_capture: true,
            auto_hide_while_drawing: false,
            compact: true,
            compact_items: Self::default_compact_items(),
            full_items: Self::default_full_items(),
        }
    }
}

fn dedup_toolbar_items(items: &mut Vec<ToolbarItem>) {
    let mut seen = Vec::with_capacity(items.len());
    items.retain(|item| {
        if seen.contains(item) {
            false
        } else {
            seen.push(*item);
            true
        }
    });
}

impl ToolbarConfig {
    /// Returns the default button list for compact toolbar mode.
    pub fn default_compact_items() -> Vec<ToolbarItem> {
        vec![
            ToolbarItem::ClickThrough,
            ToolbarItem::Pen,
            ToolbarItem::Highlighter,
            ToolbarItem::Eraser,
            ToolbarItem::ColorCycle,
            ToolbarItem::WidthCycle,
            ToolbarItem::Undo,
            ToolbarItem::HideOrQuit,
        ]
    }

    /// Returns the default button list for full toolbar mode.
    pub fn default_full_items() -> Vec<ToolbarItem> {
        vec![
            ToolbarItem::ClickThrough,
            ToolbarItem::Pen,
            ToolbarItem::Highlighter,
            ToolbarItem::Eraser,
            ToolbarItem::Line,
            ToolbarItem::Arrow,
            ToolbarItem::Rect,
            ToolbarItem::Ellipse,
            ToolbarItem::Text,
            ToolbarItem::StepBadge,
            ToolbarItem::Laser,
            ToolbarItem::Spotlight,
            ToolbarItem::Redact,
            ToolbarItem::BoardMode,
            ToolbarItem::GridStyle,
            ToolbarItem::FreezeZoom,
            ToolbarItem::Loupe,
            ToolbarItem::Timer,
            ToolbarItem::Rainbow,
            ToolbarItem::CursorHalo,
            ToolbarItem::Camera,
            ToolbarItem::ColorCycle,
            ToolbarItem::ToggleFill,
            ToolbarItem::StrokeStyle,
            ToolbarItem::DecreaseWidth,
            ToolbarItem::IncreaseWidth,
            ToolbarItem::Undo,
            ToolbarItem::Redo,
            ToolbarItem::PrevPage,
            ToolbarItem::NextPage,
            ToolbarItem::ClearBoard,
            ToolbarItem::StealthCapture,
            ToolbarItem::Settings,
            ToolbarItem::HideOrQuit,
        ]
    }

    /// Clamps numeric values, deduplicates toolbar items, and keeps `ClickThrough` accessible.
    pub fn sanitize(&mut self) {
        self.opacity = clamp_finite(self.opacity, 0.94, 0.25, 1.0);
        self.scale = clamp_finite(self.scale, 1.0, 0.6, 2.5);
        if let ToolbarPosition::Custom { x_norm, y_norm } = &mut self.position {
            *x_norm = clamp_finite(*x_norm, 0.5, 0.0, 1.0);
            *y_norm = clamp_finite(*y_norm, 0.9, 0.0, 1.0);
        }

        dedup_toolbar_items(&mut self.compact_items);
        if self.compact_items.len() < 3 {
            self.compact_items = Self::default_compact_items();
        }
        self.compact_items.truncate(10);
        if !self.compact_items.contains(&ToolbarItem::ClickThrough) {
            if self.compact_items.len() >= 10 {
                if let Some(hide_pos) = self
                    .compact_items
                    .iter()
                    .position(|&x| x == ToolbarItem::HideOrQuit)
                {
                    if hide_pos > 0 {
                        self.compact_items.remove(hide_pos - 1);
                    } else {
                        self.compact_items.pop();
                    }
                } else {
                    self.compact_items.pop();
                }
            }
            if let Some(hide_pos) = self
                .compact_items
                .iter()
                .position(|&x| x == ToolbarItem::HideOrQuit)
            {
                self.compact_items
                    .insert(hide_pos, ToolbarItem::ClickThrough);
            } else {
                self.compact_items.push(ToolbarItem::ClickThrough);
            }
        }

        dedup_toolbar_items(&mut self.full_items);
        if self.full_items.len() < 4 {
            self.full_items = Self::default_full_items();
        }
        self.full_items.truncate(36);
    }
}

/// Spotlight vignette settings used to focus attention on a screen region.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpotlightConfig {
    /// Whether the spotlight overlay is active.
    pub enabled: bool,
    /// Normalized radius of the illuminated aperture.
    pub radius_norm: f32,
    /// Opacity of the dimmed backdrop outside the aperture.
    pub dim_opacity: f32,
    /// Continuously moves the spotlight aperture to follow the cursor.
    #[serde(default)]
    pub follow_cursor: bool,
}

impl Default for SpotlightConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            radius_norm: 0.14,
            dim_opacity: 0.65,
            follow_cursor: false,
        }
    }
}

/// Ephemeral ink fade-out settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FadingInkConfig {
    /// Whether strokes automatically fade away after [`Self::lifetime_ms`].
    pub enabled: bool,
    /// Duration in milliseconds before ink fades out completely.
    pub lifetime_ms: u64,
}

impl Default for FadingInkConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            lifetime_ms: 2_200,
        }
    }
}

#[inline]
const fn canvas_default_true() -> bool {
    true
}

#[inline]
const fn canvas_default_loupe_scale() -> f32 {
    2.5
}

#[inline]
const fn canvas_default_timer_secs() -> u32 {
    300
}

/// Geometric shape rendered for the cursor highlight halo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CursorHighlightShape {
    /// Circular highlight halo.
    #[default]
    Circle,
    /// Rounded squircle highlight halo.
    Squircle,
}

/// Appearance and tracking settings for the cursor highlight halo.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CursorHighlightConfig {
    /// Whether the cursor highlight halo is rendered.
    pub enabled: bool,
    /// Base RGBA color of the halo ring and translucent fill.
    pub color: ColorRgba,
    /// Halo radius in device-independent pixels.
    pub radius_dip: f32,
    /// Fill opacity inside the halo in `[0.0, 0.6]`.
    pub fill_opacity: f32,
    /// Ring stroke width in device-independent pixels.
    pub ring_width_dip: f32,
    /// Keeps tracking the cursor while click-through mode is enabled.
    pub follow_in_click_through: bool,
    /// Geometric outline shape of the halo.
    #[serde(default)]
    pub shape: CursorHighlightShape,
    /// Renders the halo ring with a dashed stroke.
    #[serde(default)]
    pub dashed: bool,
}

impl Default for CursorHighlightConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            color: ColorRgba::new(255, 204, 0, 255),
            radius_dip: 28.0,
            fill_opacity: 0.24,
            ring_width_dip: 2.5,
            follow_in_click_through: true,
            shape: CursorHighlightShape::Circle,
            dashed: false,
        }
    }
}

impl CursorHighlightConfig {
    /// Clamps radius, fill opacity, and ring width, and enforces an opaque ring color.
    pub fn sanitize(&mut self) {
        self.radius_dip = clamp_finite(self.radius_dip, 28.0, 12.0, 96.0);
        self.fill_opacity = clamp_finite(self.fill_opacity, 0.24, 0.0, 0.6);
        self.ring_width_dip = clamp_finite(self.ring_width_dip, 2.5, 1.0, 6.0);
        self.color.a = 255;
    }
}

/// Visual rendering theme for KeyCast on-screen keystroke overlays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum KeyCastStyle {
    /// Elevated 3D keycap style.
    #[default]
    Keycap3D,
    /// Translucent glass pill style.
    GlassPill,
    /// Light card surface style.
    LightCard,
    /// Rounded chat-bubble style.
    ChatBubble,
    /// Minimal horizontal ticker tape style.
    MinimalTape,
    /// High-contrast AAA-friendly style.
    HighContrast,
}

impl KeyCastStyle {
    /// Ordered list of all available KeyCast styles.
    pub const ALL: [Self; 6] = [
        Self::Keycap3D,
        Self::GlassPill,
        Self::LightCard,
        Self::ChatBubble,
        Self::MinimalTape,
        Self::HighContrast,
    ];

    /// Advances to the next style in [`Self::ALL`], wrapping around.
    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::Keycap3D => Self::GlassPill,
            Self::GlassPill => Self::LightCard,
            Self::LightCard => Self::ChatBubble,
            Self::ChatBubble => Self::MinimalTape,
            Self::MinimalTape => Self::HighContrast,
            Self::HighContrast => Self::Keycap3D,
        }
    }

    /// Returns the canonical lowercase identifier for this style.
    #[inline]
    pub const fn canonical_name(self) -> &'static str {
        match self {
            Self::Keycap3D => "keycap3d",
            Self::GlassPill => "glass",
            Self::LightCard => "light",
            Self::ChatBubble => "chat",
            Self::MinimalTape => "minimal",
            Self::HighContrast => "contrast",
        }
    }

    /// Parses a style name or alias case-insensitively.
    pub fn parse_name(raw: &str) -> Option<Self> {
        const TABLE: &[(&str, KeyCastStyle)] = &[
            ("keycap3d", KeyCastStyle::Keycap3D),
            ("keycap_3d", KeyCastStyle::Keycap3D),
            ("keycap", KeyCastStyle::Keycap3D),
            ("3d", KeyCastStyle::Keycap3D),
            ("glass", KeyCastStyle::GlassPill),
            ("glasspill", KeyCastStyle::GlassPill),
            ("glass_pill", KeyCastStyle::GlassPill),
            ("light", KeyCastStyle::LightCard),
            ("lightcard", KeyCastStyle::LightCard),
            ("light_card", KeyCastStyle::LightCard),
            ("chat", KeyCastStyle::ChatBubble),
            ("chatbubble", KeyCastStyle::ChatBubble),
            ("chat_bubble", KeyCastStyle::ChatBubble),
            ("bubble", KeyCastStyle::ChatBubble),
            ("minimal", KeyCastStyle::MinimalTape),
            ("minimaltape", KeyCastStyle::MinimalTape),
            ("minimal_tape", KeyCastStyle::MinimalTape),
            ("tape", KeyCastStyle::MinimalTape),
            ("contrast", KeyCastStyle::HighContrast),
            ("highcontrast", KeyCastStyle::HighContrast),
            ("high_contrast", KeyCastStyle::HighContrast),
            ("aaa", KeyCastStyle::HighContrast),
        ];
        let trimmed = raw.trim();
        for &(alias, style) in TABLE {
            if trimmed.eq_ignore_ascii_case(alias) {
                return Some(style);
            }
        }
        None
    }
}

/// Zero-allocation token formatter for KeyCast keychips (`D2D` / Unicode UI).
pub fn format_keycast_token(token: &str, compact_symbols: bool) -> &str {
    const SYMBOLS: &[(&str, &str)] = &[
        ("ctrl", "\u{2303}"),
        ("control", "\u{2303}"),
        ("shift", "\u{21E7}"),
        ("alt", "\u{2325}"),
        ("option", "\u{2325}"),
        ("win", "\u{229E}"),
        ("meta", "\u{229E}"),
        ("cmd", "\u{229E}"),
        ("super", "\u{229E}"),
        ("esc", "\u{238B}"),
        ("escape", "\u{238B}"),
        ("enter", "\u{21B5}"),
        ("return", "\u{21B5}"),
        ("backspace", "\u{232B}"),
        ("tab", "\u{21E5}"),
        ("space", "\u{2423}"),
        ("click", "LMB"),
        ("right click", "RMB"),
        ("middle click", "MMB"),
    ];
    let trimmed = token.trim();
    if !compact_symbols {
        return trimmed;
    }
    for &(alias, mapped) in SYMBOLS {
        if trimmed.eq_ignore_ascii_case(alias) {
            return mapped;
        }
    }
    trimmed
}

/// Zero-allocation ASCII token formatter for the 5x7 software pixel font.
pub fn format_keycast_token_ascii(token: &str, compact_symbols: bool) -> &str {
    const ASCII_SYMBOLS: &[(&str, &str)] = &[
        ("ctrl", "^"),
        ("control", "^"),
        ("shift", "Sh"),
        ("alt", "Alt"),
        ("option", "Alt"),
        ("win", "Win"),
        ("meta", "Win"),
        ("cmd", "Win"),
        ("super", "Win"),
        ("esc", "Esc"),
        ("escape", "Esc"),
        ("enter", "Ret"),
        ("return", "Ret"),
        ("backspace", "Del"),
        ("tab", "Tab"),
        ("space", "Spc"),
        ("click", "LMB"),
        ("right click", "RMB"),
        ("middle click", "MMB"),
    ];
    let trimmed = token.trim();
    if trimmed == "Wheel \u{2191}" {
        return "Wh+";
    }
    if trimmed == "Wheel \u{2193}" {
        return "Wh-";
    }
    if !compact_symbols {
        return trimmed;
    }
    for &(alias, mapped) in ASCII_SYMBOLS {
        if trimmed.eq_ignore_ascii_case(alias) {
            return mapped;
        }
    }
    trimmed
}

/// Screen anchor corner or edge for the KeyCast overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum KeyCastPosition {
    /// Bottom center of the screen.
    #[default]
    BottomCenter,
    /// Bottom-left corner.
    BottomLeft,
    /// Bottom-right corner.
    BottomRight,
    /// Top center of the screen.
    TopCenter,
    /// Top-left corner.
    TopLeft,
    /// Top-right corner.
    TopRight,
}

/// On-screen keystroke and mouse-click display settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyCastConfig {
    /// Whether KeyCast overlay rendering is enabled.
    pub enabled: bool,
    /// Visual theme applied to KeyCast pills/keycaps.
    pub style: KeyCastStyle,
    /// Screen anchor position for KeyCast entries.
    pub position: KeyCastPosition,
    /// Display lifetime of each entry in milliseconds.
    pub duration_ms: u64,
    /// Scale percentage in `[75, 160]`.
    pub scale_pct: u16,
    /// Opacity percentage in `[45, 100]`.
    pub opacity_pct: u8,
    /// Shows mouse click events alongside keystrokes.
    pub show_mouse_clicks: bool,
    /// Shows friendly action names for recognized hotkeys.
    pub show_action_label: bool,
    /// Uses compact symbols instead of full key words.
    pub compact_symbols: bool,
    /// Maximum number of simultaneous visible entries in `[1, 5]`.
    pub max_visible: u8,
}

impl Default for KeyCastConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            style: KeyCastStyle::Keycap3D,
            position: KeyCastPosition::BottomCenter,
            duration_ms: 1_600,
            scale_pct: 100,
            opacity_pct: 94,
            show_mouse_clicks: true,
            show_action_label: true,
            compact_symbols: false,
            max_visible: 4,
        }
    }
}

impl KeyCastConfig {
    /// Clamps duration, scale, opacity, and max visible entry count.
    pub fn sanitize(&mut self) {
        self.duration_ms = self.duration_ms.clamp(400, 5_000);
        self.scale_pct = self.scale_pct.clamp(75, 160);
        self.opacity_pct = self.opacity_pct.clamp(45, 100);
        self.max_visible = self.max_visible.clamp(1, 5);
    }

    /// Returns [`Self::scale_pct`] normalized as a multiplier in `[0.75, 1.6]`.
    #[inline]
    pub fn scale_factor(self) -> f32 {
        f32::from(self.scale_pct.clamp(75, 160)) / 100.0
    }

    /// Returns [`Self::opacity_pct`] normalized to `[0.45, 1.0]`.
    #[inline]
    pub fn opacity_factor(self) -> f32 {
        f32::from(self.opacity_pct.clamp(45, 100)) / 100.0
    }
}

/// Masking shape applied to the webcam presenter bubble.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CameraShape {
    /// Circular frame.
    #[default]
    Circle,
    /// Rounded square frame.
    RoundedSquare,
    /// Squircle (superellipse) frame.
    Squircle,
    /// Vertical/horizontal oval frame.
    Oval,
    /// Portrait aspect frame.
    Portrait,
    /// Widescreen 16:9 frame.
    Wide16x9,
}

impl CameraShape {
    /// Ordered list of all supported camera bubble shapes.
    pub const ALL: [Self; 6] = [
        Self::Circle,
        Self::RoundedSquare,
        Self::Squircle,
        Self::Oval,
        Self::Portrait,
        Self::Wide16x9,
    ];

    /// Advances to the next shape in [`Self::ALL`], wrapping around.
    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::Circle => Self::RoundedSquare,
            Self::RoundedSquare => Self::Squircle,
            Self::Squircle => Self::Oval,
            Self::Oval => Self::Portrait,
            Self::Portrait => Self::Wide16x9,
            Self::Wide16x9 => Self::Circle,
        }
    }

    /// Returns the canonical lowercase identifier for this shape.
    #[inline]
    pub const fn canonical_name(self) -> &'static str {
        match self {
            Self::Circle => "circle",
            Self::RoundedSquare => "square",
            Self::Squircle => "squircle",
            Self::Oval => "oval",
            Self::Portrait => "portrait",
            Self::Wide16x9 => "wide",
        }
    }

    /// Parses a shape name or alias case-insensitively.
    pub fn parse_name(raw: &str) -> Option<Self> {
        let t = raw.trim();
        for &variant in &Self::ALL {
            if t.eq_ignore_ascii_case(variant.canonical_name()) {
                return Some(variant);
            }
        }
        if t.eq_ignore_ascii_case("rounded_square") || t.eq_ignore_ascii_case("roundedsquare") {
            return Some(Self::RoundedSquare);
        }
        if t.eq_ignore_ascii_case("wide16x9") || t.eq_ignore_ascii_case("16x9") {
            return Some(Self::Wide16x9);
        }
        None
    }
}

/// Color grading filter applied to the webcam bubble feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CameraFilter {
    /// Unmodified camera feed.
    #[default]
    None,
    /// Warm color temperature shift.
    Warm,
    /// Cool color temperature shift.
    Cool,
    /// Enhanced studio contrast curve.
    StudioContrast,
    /// Monochrome grayscale conversion.
    BlackAndWhite,
}

impl CameraFilter {
    /// Ordered list of all available camera filters.
    pub const ALL: [Self; 5] = [
        Self::None,
        Self::Warm,
        Self::Cool,
        Self::StudioContrast,
        Self::BlackAndWhite,
    ];

    /// Advances to the next filter in [`Self::ALL`], wrapping around.
    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::None => Self::Warm,
            Self::Warm => Self::Cool,
            Self::Cool => Self::StudioContrast,
            Self::StudioContrast => Self::BlackAndWhite,
            Self::BlackAndWhite => Self::None,
        }
    }

    /// Returns the canonical lowercase identifier for this filter.
    #[inline]
    pub const fn canonical_name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Warm => "warm",
            Self::Cool => "cool",
            Self::StudioContrast => "studio",
            Self::BlackAndWhite => "bw",
        }
    }

    /// Parses a filter name or alias case-insensitively.
    pub fn parse_name(raw: &str) -> Option<Self> {
        let t = raw.trim();
        for &variant in &Self::ALL {
            if t.eq_ignore_ascii_case(variant.canonical_name()) {
                return Some(variant);
            }
        }
        if t.eq_ignore_ascii_case("studiocontrast")
            || t.eq_ignore_ascii_case("studio_contrast")
            || t.eq_ignore_ascii_case("contrast")
        {
            return Some(Self::StudioContrast);
        }
        if t.eq_ignore_ascii_case("blackandwhite") || t.eq_ignore_ascii_case("mono") {
            return Some(Self::BlackAndWhite);
        }
        None
    }
}

/// Simulated key-light ring rendered around the webcam bubble border.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CameraRingLight {
    /// No ring light effect.
    #[default]
    Off,
    /// Neutral daylight glow.
    Daylight,
    /// Warm tungsten glow.
    Warm,
    /// Soft diffused glow.
    SoftGlow,
}

impl CameraRingLight {
    /// Ordered list of all available ring light modes.
    pub const ALL: [Self; 4] = [Self::Off, Self::Daylight, Self::Warm, Self::SoftGlow];

    /// Advances to the next ring light mode in [`Self::ALL`], wrapping around.
    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::Off => Self::Daylight,
            Self::Daylight => Self::Warm,
            Self::Warm => Self::SoftGlow,
            Self::SoftGlow => Self::Off,
        }
    }

    /// Returns the canonical lowercase identifier for this mode.
    #[inline]
    pub const fn canonical_name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Daylight => "daylight",
            Self::Warm => "warm",
            Self::SoftGlow => "soft",
        }
    }

    /// Parses a ring light mode name or alias case-insensitively.
    pub fn parse_name(raw: &str) -> Option<Self> {
        let t = raw.trim();
        for &variant in &Self::ALL {
            if t.eq_ignore_ascii_case(variant.canonical_name()) {
                return Some(variant);
            }
        }
        if t.eq_ignore_ascii_case("softglow") || t.eq_ignore_ascii_case("soft_glow") {
            return Some(Self::SoftGlow);
        }
        None
    }
}

#[inline]
const fn cam_default_border_width() -> f32 {
    3.5
}

#[inline]
const fn cam_default_zoom() -> f32 {
    1.0
}

#[inline]
const fn default_custom_board_color() -> ColorRgba {
    ColorRgba::new(22, 48, 38, 255)
}

/// Screen corner or custom normalized position for the webcam bubble.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub enum CameraCorner {
    /// Top-left screen corner.
    TopLeft,
    /// Top-right screen corner.
    TopRight,
    /// Bottom-left screen corner.
    BottomLeft,
    /// Bottom-right screen corner.
    #[default]
    BottomRight,
    /// Custom normalized anchor position in `[0.0, 1.0]`.
    Custom {
        /// Normalized horizontal position in `[0.0, 1.0]`.
        x_norm: f32,
        /// Normalized vertical position in `[0.0, 1.0]`.
        y_norm: f32,
    },
}

/// Appearance, framing, device, and capture settings for the webcam bubble overlay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraBubbleConfig {
    /// Masking shape applied to the camera feed.
    pub shape: CameraShape,
    /// Bubble size in device-independent pixels.
    pub size_dip: f32,
    /// Mirrors the video feed horizontally.
    pub mirror: bool,
    /// Draws a border ring around the bubble.
    pub border_enabled: bool,
    /// Opaque RGBA color of the border ring.
    pub border_color: ColorRgba,
    /// Border stroke width in device-independent pixels.
    #[serde(default = "cam_default_border_width")]
    pub border_width_dip: f32,
    /// Overall bubble opacity in `[0.35, 1.0]`.
    pub opacity: f32,
    /// Anchor corner or custom normalized screen position.
    pub corner: CameraCorner,
    /// Zero-based camera capture device index.
    pub device_index: u32,
    /// Requested capture frame rate in `[15, 60]`.
    pub target_fps: u16,
    /// Digital zoom factor in `[1.0, 3.0]`.
    #[serde(default = "cam_default_zoom")]
    pub zoom: f32,
    /// Color grading filter applied to frames.
    #[serde(default)]
    pub filter: CameraFilter,
    /// Simulated ring light effect around the border.
    #[serde(default)]
    pub ring_light: CameraRingLight,
    /// Renders a drop shadow behind the bubble.
    #[serde(default = "canvas_default_true")]
    pub shadow_enabled: bool,
    /// Displays a text nameplate beneath the bubble.
    #[serde(default)]
    pub label_enabled: bool,
    /// Text shown in the nameplate when enabled (trimmed and capped to 48 characters).
    #[serde(default)]
    pub label_text: String,
    /// Excludes the camera bubble window from screen capture when supported.
    #[serde(default)]
    pub excluded_from_capture: bool,
}

impl Default for CameraBubbleConfig {
    fn default() -> Self {
        Self {
            shape: CameraShape::Circle,
            size_dip: 220.0,
            mirror: true,
            border_enabled: true,
            border_color: ColorRgba::BLUE_ACCENT,
            border_width_dip: cam_default_border_width(),
            opacity: 1.0,
            corner: CameraCorner::BottomRight,
            device_index: 0,
            target_fps: 30,
            zoom: cam_default_zoom(),
            filter: CameraFilter::None,
            ring_light: CameraRingLight::Off,
            shadow_enabled: true,
            label_enabled: false,
            label_text: String::new(),
            excluded_from_capture: false,
        }
    }
}

impl CameraBubbleConfig {
    /// Clamps dimensions, opacity, frame rate, zoom, nameplate text, and custom coordinates.
    pub fn sanitize(&mut self) {
        self.size_dip = clamp_finite(self.size_dip, 220.0, 120.0, 440.0);
        self.border_width_dip = clamp_finite(self.border_width_dip, 3.5, 1.5, 8.0);
        self.opacity = clamp_finite(self.opacity, 1.0, 0.35, 1.0);
        self.border_color.a = 255;
        self.target_fps = self.target_fps.clamp(15, 60);
        self.zoom = clamp_finite(self.zoom, 1.0, 1.0, 3.0);
        let cleaned: String = self
            .label_text
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(48)
            .collect();
        self.label_text = cleaned;
        if let CameraCorner::Custom { x_norm, y_norm } = &mut self.corner {
            *x_norm = clamp_finite(*x_norm, 0.85, 0.0, 1.0);
            *y_norm = clamp_finite(*y_norm, 0.78, 0.0, 1.0);
        }
    }
}

/// Default canvas appearance and presenter-aid settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CanvasConfig {
    /// Initial board background mode on launch.
    pub default_board_mode: BoardMode,
    /// Grid pattern rendered on opaque board modes.
    pub grid_style: GridStyle,
    /// Draws a subtle ring around the active cursor.
    pub cursor_ring: bool,
    /// Animates expanding ripples on mouse clicks.
    #[serde(default = "canvas_default_true")]
    pub click_ripples: bool,
    /// Shows the compact presenter status HUD.
    #[serde(default = "canvas_default_true")]
    pub presenter_hud: bool,
    /// Magnification factor for the screen loupe in `[1.5, 6.0]`.
    #[serde(default = "canvas_default_loupe_scale")]
    pub loupe_scale: f32,
    /// Default countdown timer duration in seconds.
    #[serde(default = "canvas_default_timer_secs")]
    pub timer_default_secs: u32,
    /// Spotlight dim/focus overlay settings.
    pub spotlight: SpotlightConfig,
    /// Fading-ink lifetime settings.
    pub fading_ink: FadingInkConfig,
    /// Cursor highlight halo settings.
    #[serde(default)]
    pub cursor_highlight: CursorHighlightConfig,
    /// On-screen KeyCast settings.
    #[serde(default)]
    pub keycast: KeyCastConfig,
    /// Automatically persists annotation sessions to disk.
    #[serde(default)]
    pub auto_save_sessions: bool,
    /// Opaque RGBA background color used for the custom board mode.
    #[serde(default = "default_custom_board_color")]
    pub custom_board_color: ColorRgba,
}

impl Default for CanvasConfig {
    fn default() -> Self {
        Self {
            default_board_mode: BoardMode::Transparent,
            grid_style: GridStyle::Blank,
            cursor_ring: true,
            click_ripples: true,
            presenter_hud: true,
            loupe_scale: canvas_default_loupe_scale(),
            timer_default_secs: canvas_default_timer_secs(),
            spotlight: SpotlightConfig::default(),
            fading_ink: FadingInkConfig::default(),
            cursor_highlight: CursorHighlightConfig::default(),
            keycast: KeyCastConfig::default(),
            auto_save_sessions: false,
            custom_board_color: default_custom_board_color(),
        }
    }
}

impl CanvasConfig {
    /// Clamps canvas limits, delegates nested sanitization, and keeps board color opaque.
    pub fn sanitize(&mut self) {
        self.loupe_scale = clamp_finite(self.loupe_scale, 2.5, 1.5, 6.0);
        self.timer_default_secs = self.timer_default_secs.clamp(10, 5_999);
        self.spotlight.radius_norm = clamp_finite(self.spotlight.radius_norm, 0.14, 0.04, 0.45);
        self.spotlight.dim_opacity = clamp_finite(self.spotlight.dim_opacity, 0.65, 0.15, 0.92);
        self.fading_ink.lifetime_ms = self.fading_ink.lifetime_ms.clamp(250, 30_000);
        self.cursor_highlight.sanitize();
        self.keycast.sanitize();
        self.custom_board_color.a = 255;
    }
}

/// Preferred 2D rendering backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum RendererBackend {
    /// Automatically select hardware rendering with software fallback.
    #[default]
    Auto,
    /// Direct2D hardware-accelerated renderer on Windows.
    Direct2D,
    /// Portable CPU software renderer.
    Software,
}

/// Frame-rate, rendering, worker-pool, and undo-history limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceConfig {
    /// Adaptive frame quality policy.
    pub quality_policy: QualityPolicy,
    /// Maximum number of undo steps retained in memory.
    pub max_undo_depth: usize,
    /// Preferred 2D rendering backend.
    pub renderer: RendererBackend,
    /// Hardware performance profile preset.
    pub profile: PerformanceProfile,
    /// `0` means automatic scaling derived from hardware probe + selected `profile`.
    pub max_worker_threads: usize,
    /// `0` adapts automatically to active monitor's native Hz (`60–480Hz+`); `30..=1000` sets an explicit FPS cap.
    pub target_fps: u16,
}

impl Default for PerformanceConfig {
    fn default() -> Self {
        Self {
            quality_policy: QualityPolicy::default(),
            max_undo_depth: 256,
            renderer: RendererBackend::Auto,
            profile: PerformanceProfile::Auto,
            max_worker_threads: 0,
            target_fps: 0,
        }
    }
}

impl PerformanceConfig {
    /// Clamps frame budget, undo depth, worker threads, and target FPS.
    pub fn sanitize(&mut self) {
        self.quality_policy.target_frame_budget_us = self
            .quality_policy
            .target_frame_budget_us
            .clamp(1_000, 100_000);
        self.max_undo_depth = self.max_undo_depth.clamp(16, 4_096);
        self.max_worker_threads = self.max_worker_threads.min(64);
        self.target_fps = crate::hardware::sanitize_target_fps(self.target_fps);
    }
}

/// Local OSC and TCP remote-control listener settings.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkControlConfig {
    /// Enables the UDP/OSC remote control listener.
    pub osc_enabled: bool,
    /// IP address or hostname bound by the OSC listener.
    pub osc_bind_addr: String,
    /// UDP port bound by the OSC listener.
    pub osc_port: u16,
    /// Enables the TCP remote control listener.
    pub tcp_enabled: bool,
    /// IP address or hostname bound by the TCP listener.
    pub tcp_bind_addr: String,
    /// TCP port bound by the TCP listener.
    pub tcp_port: u16,
    /// Requires presenting [`Self::auth_token`] on incoming control commands.
    pub require_auth: bool,
    /// Shared secret token required when [`Self::require_auth`] is `true`.
    pub auth_token: String,
}

impl std::fmt::Debug for NetworkControlConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetworkControlConfig")
            .field("osc_enabled", &self.osc_enabled)
            .field("osc_bind_addr", &self.osc_bind_addr)
            .field("osc_port", &self.osc_port)
            .field("tcp_enabled", &self.tcp_enabled)
            .field("tcp_bind_addr", &self.tcp_bind_addr)
            .field("tcp_port", &self.tcp_port)
            .field("require_auth", &self.require_auth)
            .field("auth_token", &"[REDACTED]")
            .finish()
    }
}

impl Default for NetworkControlConfig {
    fn default() -> Self {
        Self {
            osc_enabled: false,
            osc_bind_addr: "127.0.0.1".to_owned(),
            osc_port: 9001,
            tcp_enabled: false,
            tcp_bind_addr: "127.0.0.1".to_owned(),
            tcp_port: 9002,
            require_auth: true,
            auth_token: String::new(),
        }
    }
}

impl NetworkControlConfig {
    /// Restores loopback defaults when bind addresses are blank or ports are zero.
    pub fn sanitize(&mut self) {
        if self.osc_bind_addr.trim().is_empty() {
            self.osc_bind_addr = "127.0.0.1".to_owned();
        }
        if self.tcp_bind_addr.trim().is_empty() {
            self.tcp_bind_addr = "127.0.0.1".to_owned();
        }
        if self.osc_port == 0 {
            self.osc_port = 9001;
        }
        if self.tcp_port == 0 {
            self.tcp_port = 9002;
        }
    }
}

/// Operating-system integration and locale preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SystemConfig {
    /// Launches CapInk automatically when signing into the OS session.
    pub autostart: bool,
    /// Canonical BCP-47 language tag or `"system"` to follow the OS locale.
    pub language: String,
}

impl Default for SystemConfig {
    fn default() -> Self {
        Self {
            autostart: false,
            language: "system".to_owned(),
        }
    }
}

impl SystemConfig {
    /// Normalizes `language` to a supported canonical tag or `"system"`.
    pub fn sanitize(&mut self) {
        self.language = LanguageSetting::from_str_lossy(&self.language)
            .canonical_tag()
            .to_owned();
    }
}

/// Application update distribution channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UpdateChannel {
    /// Manual updates for the open-source build.
    #[default]
    ManualOss,
    /// Automatic updates enabled for verified Pro licenses.
    ProAutoUpdate,
}

/// License status badge displayed in the account settings UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AccountLicenseBadge {
    /// Open-source build using manual updates.
    #[default]
    OssManual,
    /// Active verified Pro license with automatic updates.
    ProAutoUpdate,
    /// Pro license inside its offline grace period.
    ProGrace,
    /// Stored license token failed verification.
    Invalid,
}

/// Persistent account/licensing preferences (offline Ed25519 `CAPINK1` + update channel).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountLicenseConfig {
    /// Email address associated with the license (display metadata only).
    pub email: String,
    /// Raw offline-verifiable `CAPINK1` license token string.
    pub license_token: String,
    /// Selected application update channel.
    pub update_channel: UpdateChannel,
    /// Saved preference for update checks (no background network checker is active in this
    /// build; verify releases manually via `--verify-update-manifest`).
    pub auto_check_updates: bool,
    /// Highest wall-clock Unix time ever observed (anti-rollback floor for license expiry).
    pub last_seen_unix: u64,
}

impl Default for AccountLicenseConfig {
    fn default() -> Self {
        Self {
            email: String::new(),
            license_token: String::new(),
            update_channel: UpdateChannel::ManualOss,
            auto_check_updates: true,
            last_seen_unix: 0,
        }
    }
}

impl std::fmt::Debug for AccountLicenseConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountLicenseConfig")
            .field("email", &self.email)
            .field(
                "license_token",
                if self.license_token.is_empty() {
                    &""
                } else {
                    &"<REDACTED>"
                },
            )
            .field("update_channel", &self.update_channel)
            .field("auto_check_updates", &self.auto_check_updates)
            .field("last_seen_unix", &self.last_seen_unix)
            .finish()
    }
}

impl AccountLicenseConfig {
    /// Trims and caps email/token lengths and falls back to `ManualOss` without a token.
    pub fn sanitize(&mut self) {
        self.email = self.email.trim().chars().take(320).collect();
        self.license_token = self.license_token.trim().chars().take(16_384).collect();
        if self.license_token.is_empty() && self.update_channel == UpdateChannel::ProAutoUpdate {
            self.update_channel = UpdateChannel::ManualOss;
        }
    }

    /// Badge shown when no cryptographic verification has been performed.
    ///
    /// `config.json` is user-editable, so an unverified token must never grant a Pro badge:
    /// this always returns `OssManual` (fail closed). Pro badges come only from a successful
    /// `verify_token` against the embedded public key.
    pub fn fallback_badge(&self) -> AccountLicenseBadge {
        AccountLicenseBadge::OssManual
    }

    /// Records `now_unix` into the persisted max-seen clock and returns the effective time to
    /// use for expiry checks: `max(now_unix, last_seen_unix)`. Rolling the system clock back
    /// therefore never revives an expired license.
    pub fn observe_time(&mut self, now_unix: u64) -> u64 {
        if now_unix > self.last_seen_unix {
            self.last_seen_unix = now_unix;
        }
        self.last_seen_unix
    }
}

/// Top-level persistent configuration for CapInk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Persisted configuration schema version.
    pub schema_version: u32,
    /// Ink color palette settings.
    pub palette: PaletteConfig,
    /// Drawing tool widths, opacities, and defaults.
    pub tools: ToolsConfig,
    /// Stylus input, smoothing, and palm-rejection settings.
    pub input: InputConfig,
    /// Keyboard layout and hotkey overrides.
    pub hotkeys: HotkeysConfig,
    /// Floating toolbar layout and item lists.
    pub toolbar: ToolbarConfig,
    /// Canvas background and presenter-aid settings.
    pub canvas: CanvasConfig,
    /// Performance, renderer, and undo-depth settings.
    pub performance: PerformanceConfig,
    /// Local OSC/TCP remote control settings.
    pub network: NetworkControlConfig,
    /// OS integration and language preferences.
    pub system: SystemConfig,
    /// Accessibility motion, contrast, and debounce preferences.
    pub accessibility: AccessibilityConfig,
    /// Multi-monitor display targeting preferences.
    pub display: DisplayConfig,
    /// Webcam bubble overlay preferences.
    #[serde(default)]
    pub camera: CameraBubbleConfig,
    /// Account, offline license token, and update channel preferences.
    pub account: AccountLicenseConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            palette: PaletteConfig::default(),
            tools: ToolsConfig::default(),
            input: InputConfig::default(),
            hotkeys: HotkeysConfig::default(),
            toolbar: ToolbarConfig::default(),
            canvas: CanvasConfig::default(),
            performance: PerformanceConfig::default(),
            network: NetworkControlConfig::default(),
            system: SystemConfig::default(),
            accessibility: AccessibilityConfig::default(),
            display: DisplayConfig::default(),
            camera: CameraBubbleConfig::default(),
            account: AccountLicenseConfig::default(),
        }
    }
}

const CONFIG_WRITER_THREAD_NAME: &str = "capink-config-writer";

type ConfigMutation = Arc<dyn Fn(&mut AppConfig) + Send + Sync>;

enum ConfigWriteJob {
    Update {
        id: u64,
        path: PathBuf,
        mutate: ConfigMutation,
    },
    Flush(mpsc::Sender<()>),
}

/// Updates queued on the writer thread that have not finished yet, oldest first. Readers that
/// must not lag behind queued saves (the Settings snapshot) apply them on top of the file via
/// [`AppConfig::load_with_pending`] instead of blocking on the writer.
struct PendingConfigUpdate {
    id: u64,
    path: PathBuf,
    mutate: ConfigMutation,
}

static PENDING_CONFIG_UPDATES: Mutex<Vec<PendingConfigUpdate>> = Mutex::new(Vec::new());
static NEXT_PENDING_UPDATE_ID: AtomicU64 = AtomicU64::new(1);

fn finish_pending_update(id: u64) {
    if let Ok(mut pending) = PENDING_CONFIG_UPDATES.lock() {
        pending.retain(|u| u.id != id);
    }
}

/// Upper bound for [`AppConfig::flush_pending_config_updates`]: shutdown must not hang forever
/// behind a config file whose OS lock another process keeps holding.
const CONFIG_FLUSH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

static CONFIG_WRITER_TX: OnceLock<mpsc::Sender<ConfigWriteJob>> = OnceLock::new();

type ConfigSaveErrorHook = Arc<dyn Fn(&str) + Send + Sync>;

static CONFIG_SAVE_ERROR_HOOK: OnceLock<Mutex<Option<ConfigSaveErrorHook>>> = OnceLock::new();

fn config_writer_sender() -> mpsc::Sender<ConfigWriteJob> {
    CONFIG_WRITER_TX
        .get_or_init(|| {
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new()
                .name(CONFIG_WRITER_THREAD_NAME.to_owned())
                .spawn(move || config_writer_loop(rx))
                .expect("spawn capink config writer thread");
            tx
        })
        .clone()
}

fn config_writer_loop(rx: mpsc::Receiver<ConfigWriteJob>) {
    while let Ok(job) = rx.recv() {
        match job {
            ConfigWriteJob::Update { id, path, mutate } => {
                let result = AppConfig::update_locked_at(&path, &mut |cfg| mutate(cfg));
                finish_pending_update(id);
                if let Err(e) = result {
                    report_config_write_error(&e.to_string());
                }
            }
            ConfigWriteJob::Flush(ack) => {
                let _ = ack.send(());
            }
        }
    }
}

fn report_config_write_error(detail: &str) {
    let hook = CONFIG_SAVE_ERROR_HOOK
        .get()
        .and_then(|slot| slot.lock().ok().and_then(|guard| guard.clone()));
    match hook {
        Some(hook) => hook(detail),
        None => eprintln!("capink: config save failed: {detail}"),
    }
}

impl AppConfig {
    /// Current configuration schema version written on save.
    pub const CURRENT_SCHEMA_VERSION: u32 = 1;

    /// Returns the OS-conventional configuration path for CapInk.
    pub fn default_path() -> PathBuf {
        #[cfg(target_os = "windows")]
        {
            if let Some(appdata) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
                return PathBuf::from(appdata).join("CapInk").join("config.json");
            }
            if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
                return PathBuf::from(profile)
                    .join("AppData")
                    .join("Roaming")
                    .join("CapInk")
                    .join("config.json");
            }
            PathBuf::from("CapInk").join("config.json")
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("CapInk")
                    .join("config.json");
            }
            PathBuf::from("CapInk").join("config.json")
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
                return PathBuf::from(xdg).join("capink").join("config.json");
            }
            if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
                return PathBuf::from(home)
                    .join(".config")
                    .join("capink")
                    .join("config.json");
            }
            PathBuf::from("capink").join("config.json")
        }
    }

    /// Largest config file `load_or_default` will read; bigger files are treated as unusable.
    pub const MAX_CONFIG_BYTES: u64 = 1024 * 1024;

    /// Clamps and validates every field in place so out-of-range or NaN values are safe.
    pub fn sanitize(&mut self) {
        self.schema_version = Self::CURRENT_SCHEMA_VERSION;
        self.palette.sanitize();
        self.tools.sanitize();
        self.input.sanitize();
        self.hotkeys.sanitize();
        self.toolbar.sanitize();
        self.canvas.sanitize();
        self.performance.sanitize();
        self.network.sanitize();
        self.system.sanitize();
        self.accessibility.sanitize();
        self.display.sanitize();
        self.camera.sanitize();
        self.account.sanitize();
    }

    /// Loads config from `path`, falling back to `Self::default()` if missing or malformed,
    /// recovering unaffected sections if only one section fails to parse, and always runs `sanitize()`.
    pub fn load_or_default(path: impl AsRef<Path>) -> Self {
        Self::load_or_default_at(path.as_ref())
    }

    // Non-generic body: one copy in the binary instead of one per path type.
    fn load_or_default_at(path: &Path) -> Self {
        if let Ok(meta) = fs::metadata(path)
            && meta.len() > Self::MAX_CONFIG_BYTES
        {
            return Self::default();
        }
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut cfg = match serde_json::from_str::<Self>(&raw) {
            Ok(parsed) => parsed,
            Err(_) => Self::load_sections_resilient(&raw),
        };
        cfg.sanitize();
        cfg
    }

    fn load_sections_resilient(raw: &str) -> Self {
        let mut cfg = Self::default();
        let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(raw)
        else {
            return cfg;
        };
        if let Some(v) = map.get("schema_version").and_then(|v| v.as_u64())
            && let Ok(ver) = u32::try_from(v)
        {
            cfg.schema_version = ver;
        }
        fn decode_section<T: serde::de::DeserializeOwned>(
            map: &serde_json::Map<String, serde_json::Value>,
            key: &str,
            slot: &mut T,
        ) {
            if let Some(val) = map.get(key)
                && let Ok(parsed) = serde_json::from_value::<T>(val.clone())
            {
                *slot = parsed;
            }
        }
        decode_section(&map, "palette", &mut cfg.palette);
        decode_section(&map, "tools", &mut cfg.tools);
        decode_section(&map, "input", &mut cfg.input);
        decode_section(&map, "hotkeys", &mut cfg.hotkeys);
        decode_section(&map, "toolbar", &mut cfg.toolbar);
        decode_section(&map, "canvas", &mut cfg.canvas);
        decode_section(&map, "performance", &mut cfg.performance);
        decode_section(&map, "network", &mut cfg.network);
        decode_section(&map, "system", &mut cfg.system);
        decode_section(&map, "accessibility", &mut cfg.accessibility);
        decode_section(&map, "display", &mut cfg.display);
        decode_section(&map, "camera", &mut cfg.camera);
        decode_section(&map, "account", &mut cfg.account);
        cfg
    }

    /// Load -> modify -> save under an exclusive lock (in-process mutex plus an OS advisory lock on
    /// `<path>.lock`) so concurrent writers (settings window, toolbar, overlay) cannot lose each
    /// other's updates. Returns the save error instead of swallowing it.
    pub fn update_locked(
        path: impl AsRef<Path>,
        mutate: impl FnOnce(&mut AppConfig),
    ) -> Result<(), ConfigError> {
        let mut mutate = Some(mutate);
        Self::update_locked_at(path.as_ref(), &mut |cfg| {
            if let Some(m) = mutate.take() {
                m(cfg);
            }
        })
    }

    // Non-generic body: one copy in the binary instead of one per path/closure type.
    fn update_locked_at(
        path: &Path,
        mutate: &mut dyn FnMut(&mut AppConfig),
    ) -> Result<(), ConfigError> {
        static IN_PROCESS_LOCK: Mutex<()> = Mutex::new(());
        let _guard = IN_PROCESS_LOCK.lock().unwrap_or_else(|e| e.into_inner());

        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
            ensure_not_symlink(parent)?;
        }
        let mut lock_os = path.as_os_str().to_os_string();
        lock_os.push(".lock");
        let lock_path = PathBuf::from(lock_os);
        ensure_not_symlink(&lock_path)?;
        let lock_file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_path)?;
        lock_file.lock()?;

        let mut cfg = Self::load_or_default_at(path);
        mutate(&mut cfg);
        cfg.sanitize();
        let result = cfg.save_atomic_at(path);
        let _ = lock_file.unlock();
        result
    }

    /// Replaces the whole config file under the same lock as [`Self::update_locked`].
    pub fn save_locked(&self, path: impl AsRef<Path>) -> Result<(), ConfigError> {
        let snapshot = self.clone();
        Self::update_locked(path, move |cfg| *cfg = snapshot)
    }

    /// Queues a read-modify-write update on the background config writer
    /// thread and returns immediately. Jobs run FIFO through the exact same
    /// [`Self::update_locked`] path (in-process mutex + OS file lock +
    /// atomic rename), so ordering and durability semantics match the
    /// synchronous call; only the waiting moves off the caller's thread.
    /// UI message pumps must use this instead of blocking on disk I/O
    /// (#190); failures are reported through the hook installed by
    /// [`Self::set_config_save_error_hook`]. If the writer thread is gone
    /// the update falls back to running synchronously so it is never
    /// silently dropped.
    ///
    /// The mutation must be idempotent (assign values, do not toggle): while it is queued,
    /// [`Self::load_with_pending`] may apply it on top of a file that already contains it.
    pub fn enqueue_update_locked(
        path: impl AsRef<Path>,
        mutate: impl Fn(&mut AppConfig) + Send + Sync + 'static,
    ) {
        let path = path.as_ref().to_path_buf();
        let mutate: ConfigMutation = Arc::new(mutate);
        let id = NEXT_PENDING_UPDATE_ID.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut pending) = PENDING_CONFIG_UPDATES.lock() {
            pending.push(PendingConfigUpdate {
                id,
                path: path.clone(),
                mutate: Arc::clone(&mutate),
            });
        }
        let job = ConfigWriteJob::Update { id, path, mutate };
        if let Err(mpsc::SendError(job)) = config_writer_sender().send(job) {
            match job {
                ConfigWriteJob::Update { id, path, mutate } => {
                    let result = Self::update_locked_at(&path, &mut |cfg| mutate(cfg));
                    finish_pending_update(id);
                    if let Err(e) = result {
                        report_config_write_error(&e.to_string());
                    }
                }
                ConfigWriteJob::Flush(_) => unreachable!("flush job is never enqueued here"),
            }
        }
    }

    /// Loads `path` and applies the updates queued for it that the writer has not finished yet,
    /// so a reader never starts from data older than what the user already changed. Never waits
    /// for the writer or for the file lock.
    pub fn load_with_pending(path: impl AsRef<Path>) -> AppConfig {
        Self::load_with_pending_at(path.as_ref())
    }

    fn load_with_pending_at(path: &Path) -> AppConfig {
        // Snapshot the queue BEFORE reading the file: an update that finishes in between is then
        // applied twice (harmless, mutations are idempotent) instead of being missed.
        let queued: Vec<ConfigMutation> = PENDING_CONFIG_UPDATES
            .lock()
            .map(|pending| {
                pending
                    .iter()
                    .filter(|u| u.path == path)
                    .map(|u| Arc::clone(&u.mutate))
                    .collect()
            })
            .unwrap_or_default();
        let mut cfg = Self::load_or_default_at(path);
        for mutate in queued {
            mutate(&mut cfg);
        }
        cfg.sanitize();
        cfg
    }

    /// Blocks until every update queued so far has been applied by the
    /// writer thread, for at most [`CONFIG_FLUSH_TIMEOUT`]. Call at shutdown/teardown so queued
    /// saves are not lost when the process exits. No-op when nothing was ever queued
    /// or when called from the writer thread itself. On timeout (for example another process
    /// keeps the file lock) the expiry is logged and the call returns.
    pub fn flush_pending_config_updates() {
        if !Self::flush_pending_config_updates_within(CONFIG_FLUSH_TIMEOUT) {
            eprintln!(
                "capink: config flush timed out after {} s; queued saves may be lost",
                CONFIG_FLUSH_TIMEOUT.as_secs()
            );
        }
    }

    /// Like [`Self::flush_pending_config_updates`] with an explicit bound; returns `false` when
    /// the writer did not finish within `timeout`.
    pub fn flush_pending_config_updates_within(timeout: std::time::Duration) -> bool {
        if std::thread::current().name() == Some(CONFIG_WRITER_THREAD_NAME) {
            return true;
        }
        let Some(tx) = CONFIG_WRITER_TX.get() else {
            return true;
        };
        let (ack_tx, ack_rx) = mpsc::channel();
        if tx.send(ConfigWriteJob::Flush(ack_tx)).is_err() {
            return true;
        }
        ack_rx.recv_timeout(timeout).is_ok()
    }

    /// Installs the callback invoked (on the writer thread) when a queued
    /// update fails. The platform layer uses it to surface the failure in
    /// the UI exactly like the synchronous path did.
    pub fn set_config_save_error_hook(hook: impl Fn(&str) + Send + Sync + 'static) {
        let slot = CONFIG_SAVE_ERROR_HOOK.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = slot.lock() {
            *guard = Some(Arc::new(hook));
        }
    }

    /// Atomically saves a sanitized copy of this config using a unique temp file -> `sync_all()` -> `rename`.
    pub fn save_atomic(&self, path: impl AsRef<Path>) -> Result<(), ConfigError> {
        self.save_atomic_at(path.as_ref())
    }

    // Non-generic body: one copy in the binary instead of one per path type.
    fn save_atomic_at(&self, path: &Path) -> Result<(), ConfigError> {
        static SAVE_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            let _parent_existed = parent.exists();
            fs::create_dir_all(parent)?;
            ensure_not_symlink(parent)?;
            #[cfg(unix)]
            if !_parent_existed {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
            }
        }

        ensure_not_symlink(path)?;
        preserve_unusable_original(path);

        let mut clean = self.clone();
        clean.sanitize();
        let json = serde_json::to_string_pretty(&clean)?;

        let seq = SAVE_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let mut tmp_os = path.as_os_str().to_os_string();
        tmp_os.push(format!(".{pid}.{seq}.tmp"));
        let tmp_path = PathBuf::from(tmp_os);

        let write_result = (|| -> std::io::Result<()> {
            let mut opts = fs::OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut file = opts.open(&tmp_path)?;
            file.write_all(json.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(err.into());
        }

        let rename_result = ensure_not_symlink(path).and_then(|()| {
            let mut last_err = None;
            for attempt in 0..16u64 {
                match fs::rename(&tmp_path, path) {
                    Ok(()) => return Ok(()),
                    Err(err) => {
                        let transient = err.kind() == std::io::ErrorKind::PermissionDenied
                            || matches!(err.raw_os_error(), Some(5 | 32));
                        if transient && attempt < 15 {
                            std::thread::sleep(std::time::Duration::from_millis(
                                20 * (attempt + 1),
                            ));
                            last_err = Some(err);
                            continue;
                        }
                        return Err(err);
                    }
                }
            }
            Err(last_err.unwrap_or_else(|| {
                std::io::Error::new(std::io::ErrorKind::PermissionDenied, "rename failed")
            }))
        });

        if let Err(err) = rename_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(err.into());
        }
        sync_parent_dir(path);
        Ok(())
    }
}

/// Flushes the parent directory entry so a completed rename survives power loss (unix only;
/// Windows cannot open a directory for sync and ignores the error).
pub fn sync_parent_dir(path: &Path) {
    #[cfg(unix)]
    {
        let parent = match path.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// Copies an existing config that `load_or_default` could not honor (corrupt JSON or written by
/// a newer schema) to a `.bak` sibling before a save overwrites it.
///
/// Oversized configs are skipped: `load_or_default` rejects them without reading, and copying a
/// multi-GiB file to `.oversized.bak` would duplicate it on disk before the save replaces it.
fn preserve_unusable_original(path: &Path) {
    let Ok(meta) = fs::metadata(path) else {
        return;
    };
    if !meta.is_file() {
        return;
    }
    if meta.len() > AppConfig::MAX_CONFIG_BYTES {
        return;
    }
    let Ok(file) = fs::File::open(path) else {
        return;
    };
    let mut bytes = Vec::new();
    if file
        .take(AppConfig::MAX_CONFIG_BYTES + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() as u64 > AppConfig::MAX_CONFIG_BYTES
    {
        return;
    }
    let reason = match std::str::from_utf8(&bytes) {
        Ok(raw) => match serde_json::from_str::<serde_json::Value>(raw) {
            Ok(v) => {
                let ver = v
                    .get("schema_version")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                if ver > u64::from(AppConfig::CURRENT_SCHEMA_VERSION) {
                    Some(format!("v{ver}"))
                } else if serde_json::from_value::<AppConfig>(v).is_err() {
                    Some("corrupt".to_string())
                } else {
                    None
                }
            }
            Err(_) => Some("corrupt".to_string()),
        },
        Err(_) => Some("unreadable".to_string()),
    };
    if let Some(reason) = reason {
        let mut bak = path.as_os_str().to_os_string();
        bak.push(format!(".{reason}.bak"));
        let bak = PathBuf::from(bak);
        if write_private_backup(&bak, &bytes).is_ok() {
            eprintln!(
                "capink: preserved unusable config ({reason}) at {}",
                bak.display()
            );
        }
    }
}

fn write_private_backup(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    ensure_not_symlink(path)?;
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(bytes)?;
    file.sync_all()
}

fn ensure_not_symlink(path: &Path) -> std::io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "refusing to overwrite symlink config path",
                ));
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
                if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidInput,
                        "refusing to overwrite reparse-point config path",
                    ));
                }
            }
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotkeys::{KeyCode, Modifiers};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_config_path(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let base = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(std::env::temp_dir);
        base.join(format!("capink_cfg_test_{nonce}_{name}"))
            .join("config.json")
    }

    /// All paths share the writer and the in-process mutex in update_locked_at.
    /// Keep the 40-write stress test and foreign lock tests out of the FIFO
    /// flush window. Each test still runs its competing threads concurrently.
    static WRITER_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn hold_os_lock(path: &Path) -> fs::File {
        let mut lock_os = path.as_os_str().to_os_string();
        lock_os.push(".lock");
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(PathBuf::from(lock_os))
            .unwrap();
        file.lock().unwrap();
        file
    }

    #[test]
    fn enqueue_returns_without_waiting_for_a_held_lock_and_readers_see_the_change() {
        let _serial = WRITER_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let path = temp_config_path("enqueue_held_lock");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        AppConfig::default().save_atomic(&path).unwrap();
        let foreign = hold_os_lock(&path);

        let started = std::time::Instant::now();
        AppConfig::enqueue_update_locked(&path, |cfg| cfg.tools.base_pen_width_dip = 9.5);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "enqueue must not wait for the OS file lock"
        );

        // The writer is stuck behind the foreign lock: disk is stale, the queued change is not.
        assert_ne!(
            AppConfig::load_or_default(&path).tools.base_pen_width_dip,
            9.5
        );
        assert_eq!(
            AppConfig::load_with_pending(&path).tools.base_pen_width_dip,
            9.5,
            "a Settings snapshot must include queued updates"
        );
        // A bounded flush gives up instead of hanging behind the lock.
        assert!(!AppConfig::flush_pending_config_updates_within(
            std::time::Duration::from_millis(200)
        ));

        foreign.unlock().unwrap();
        assert!(AppConfig::flush_pending_config_updates_within(
            std::time::Duration::from_secs(10)
        ));
        assert_eq!(
            AppConfig::load_or_default(&path).tools.base_pen_width_dip,
            9.5
        );
        assert!(
            PENDING_CONFIG_UPDATES
                .lock()
                .unwrap()
                .iter()
                .all(|u| u.path != path)
        );
    }

    #[test]
    fn enqueue_update_applies_in_fifo_order_on_flush() {
        let _serial = WRITER_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let path = temp_config_path("enqueue_fifo");
        AppConfig::enqueue_update_locked(&path, |cfg| {
            cfg.tools.base_pen_width_dip = 3.25;
        });
        AppConfig::enqueue_update_locked(&path, |cfg| {
            cfg.tools.highlighter_width_dip = 7.5;
        });
        AppConfig::enqueue_update_locked(&path, |cfg| {
            cfg.tools.base_pen_width_dip = 4.0;
        });
        assert!(
            AppConfig::flush_pending_config_updates_within(CONFIG_FLUSH_TIMEOUT),
            "writer must acknowledge all three updates before reading disk"
        );
        assert!(
            PENDING_CONFIG_UPDATES
                .lock()
                .unwrap()
                .iter()
                .all(|u| u.path != path)
        );
        let cfg = AppConfig::load_or_default(&path);
        assert_eq!(cfg.tools.base_pen_width_dip, 4.0);
        assert_eq!(cfg.tools.highlighter_width_dip, 7.5);
    }

    #[test]
    fn save_preserves_unusable_originals_and_never_backs_up_a_healthy_config() {
        let path = temp_config_path("preserve");
        let dir = path.parent().unwrap().to_path_buf();
        let bak = |reason: &str| dir.join(format!("config.json.{reason}.bak"));
        let cfg = AppConfig::default();

        cfg.save_atomic(&path).unwrap();
        cfg.save_atomic(&path).unwrap();
        assert!(
            !bak("corrupt").exists(),
            "healthy config must not be backed up"
        );

        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(AppConfig::load_or_default(&path), AppConfig::default());
        cfg.save_atomic(&path).unwrap();
        assert_eq!(
            std::fs::read_to_string(bak("corrupt")).unwrap(),
            "{ not json"
        );

        let newer = format!(
            r#"{{"schema_version":{}}}"#,
            AppConfig::CURRENT_SCHEMA_VERSION + 1
        );
        std::fs::write(&path, &newer).unwrap();
        cfg.save_atomic(&path).unwrap();
        let ver_bak = bak(&format!("v{}", AppConfig::CURRENT_SCHEMA_VERSION + 1));
        assert_eq!(std::fs::read_to_string(ver_bak).unwrap(), newer);

        // Oversized configs are rejected without reading and must never be copied to `.bak`:
        // a sparse file above the cap must be replaced without duplicating it on disk.
        let _ = std::fs::remove_file(&path);
        {
            let file = std::fs::File::create(&path).unwrap();
            file.set_len(AppConfig::MAX_CONFIG_BYTES * 4).unwrap();
        }
        assert_eq!(AppConfig::load_or_default(&path), AppConfig::default());
        cfg.save_atomic(&path).unwrap();
        assert!(
            !bak("oversized").exists(),
            "oversized config must not be backed up"
        );
        let leftovers: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".bak"))
            .collect();
        assert!(
            !leftovers.iter().any(|name| name.contains("oversized")),
            "unexpected oversized backup: {leftovers:?}"
        );
        let saved = std::fs::metadata(&path).unwrap().len();
        assert!(saved <= AppConfig::MAX_CONFIG_BYTES);
        assert_eq!(AppConfig::load_or_default(&path), AppConfig::default());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn save_restricts_unusable_backup_permissions_to_owner_only() {
        use std::os::unix::fs::PermissionsExt;

        let path = temp_config_path("preserve_mode");
        let dir = path.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&dir).unwrap();
        let bak = dir.join("config.json.corrupt.bak");
        let cfg = AppConfig::default();
        let corrupt = r#"{"account":{"license_token":"test-only-placeholder""#;

        // Fresh backup created from a loose 0644 unusable config must be 0600.
        std::fs::write(&path, corrupt).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        cfg.save_atomic(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), corrupt);
        assert_eq!(
            std::fs::metadata(&bak).unwrap().permissions().mode() & 0o777,
            0o600,
            "fresh .bak must be owner-only (0600)"
        );

        // Pre-existing loose 0644 backup must also be tightened to 0600 on overwrite.
        std::fs::write(&path, corrupt).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::set_permissions(&bak, std::fs::Permissions::from_mode(0o644)).unwrap();
        cfg.save_atomic(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&bak).unwrap(), corrupt);
        assert_eq!(
            std::fs::metadata(&bak).unwrap().permissions().mode() & 0o777,
            0o600,
            "existing loose .bak must be tightened to 0600"
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn last_seen_unix_floor_survives_save_and_reload() {
        let path = temp_config_path("last_seen");
        let mut cfg = AppConfig::default();
        assert_eq!(cfg.account.observe_time(1_800_000_000), 1_800_000_000);
        cfg.save_atomic(&path).unwrap();

        let mut reloaded = AppConfig::load_or_default(&path);
        assert_eq!(reloaded.account.last_seen_unix, 1_800_000_000);
        // A rolled-back wall clock after restart still returns the persisted floor.
        assert_eq!(reloaded.account.observe_time(1_700_000_000), 1_800_000_000);

        // Configs written before the field existed load with a zero floor.
        std::fs::write(
            &path,
            r#"{"account":{"license_token":"","auto_check_updates":true}}"#,
        )
        .unwrap();
        assert_eq!(AppConfig::load_or_default(&path).account.last_seen_unix, 0);

        if let Some(dir) = path.parent() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    #[test]
    fn sanitize_clamps_out_of_range_and_non_finite_values() {
        let mut cfg = AppConfig {
            schema_version: 999,
            ..Default::default()
        };
        cfg.palette.colors = vec![ColorRgba::BLUE_ACCENT];
        cfg.palette.active_index = 42;
        cfg.tools.base_pen_width_dip = f32::NAN;
        cfg.tools.snap_angle_deg = 200.0;
        cfg.input.pressure_gamma = -5.0;
        cfg.input.pressure_min_width_ratio = f32::INFINITY;
        cfg.input.palm_rejection.post_lift_guard_ms = 999_999;
        cfg.toolbar.opacity = 0.01;
        cfg.toolbar.scale = 99.0;
        cfg.canvas.spotlight.radius_norm = 5.0;
        cfg.canvas.fading_ink.lifetime_ms = 10;
        cfg.performance.max_undo_depth = 2;
        cfg.network.osc_port = 0;
        cfg.network.tcp_bind_addr = "   ".to_owned();
        cfg.system.language = "  ".to_owned();

        cfg.sanitize();
        assert_eq!(cfg.schema_version, 1);
        assert_eq!(cfg.palette.colors.len(), PaletteConfig::MIN_COLORS);
        assert_eq!(cfg.palette.active_index, 0);
        assert_eq!(cfg.tools.base_pen_width_dip, 4.0);
        assert_eq!(cfg.tools.snap_angle_deg, 90.0);
        assert_eq!(cfg.input.pressure_gamma, 0.2);
        assert_eq!(cfg.input.pressure_min_width_ratio, 0.25);
        assert_eq!(cfg.input.palm_rejection.post_lift_guard_ms, 5_000);
        assert_eq!(cfg.toolbar.opacity, 0.25);
        assert_eq!(cfg.toolbar.scale, 2.5);
        assert_eq!(cfg.canvas.spotlight.radius_norm, 0.45);
        assert_eq!(cfg.canvas.fading_ink.lifetime_ms, 250);
        assert_eq!(cfg.performance.max_undo_depth, 16);
        assert_eq!(cfg.network.osc_port, 9001);
        assert_eq!(cfg.network.tcp_bind_addr, "127.0.0.1");
        assert_eq!(cfg.system.language, "system");

        cfg.system.language = "  es-MX ".to_owned();
        cfg.accessibility.debounce_ms = 9_999;
        cfg.performance.max_worker_threads = 512;
        cfg.display.monitor_target = MonitorTargetMode::SpecificMonitor { index: 99 };
        cfg.sanitize();
        assert_eq!(cfg.system.language, "es-ES");
        assert_eq!(cfg.accessibility.debounce_ms, 1_000);
        assert_eq!(cfg.performance.max_worker_threads, 64);
        assert_eq!(
            cfg.display.monitor_target,
            MonitorTargetMode::SpecificMonitor { index: 15 }
        );
    }

    #[test]
    fn atomic_save_and_load_or_default_roundtrip() {
        let path = temp_config_path("roundtrip");
        let mut cfg = AppConfig::default();
        cfg.hotkeys.overrides.insert(
            Action::SelectTool(ToolKind::Pen),
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::F9),
        );
        cfg.tools.shape_filled_default = true;
        cfg.canvas.grid_style = GridStyle::Dots;

        cfg.save_atomic(&path)
            .unwrap_or_else(|e| panic!("save_atomic({path:?}) failed: {e}"));
        let loaded = AppConfig::load_or_default(&path);
        assert_eq!(cfg, loaded);
        assert!(loaded.hotkeys.resolve_profile().is_ok());

        // Overwrite existing file atomically and ensure no .tmp file remains
        cfg.toolbar.auto_hide_while_drawing = true;
        cfg.save_atomic(&path).unwrap();
        let reloaded = AppConfig::load_or_default(&path);
        assert_eq!(reloaded, cfg);
        let mut tmp_os = path.as_os_str().to_os_string();
        tmp_os.push(".tmp");
        assert!(!PathBuf::from(tmp_os).exists());

        // Partial / invalid JSON safely falls back
        let bad_path = temp_config_path("malformed");
        fs::create_dir_all(bad_path.parent().unwrap()).unwrap();
        fs::write(&bad_path, "{ bad json").unwrap();
        let fallback = AppConfig::load_or_default(&bad_path);
        assert_eq!(fallback, AppConfig::default());

        let _ = fs::remove_dir_all(path.parent().unwrap());
        let _ = fs::remove_dir_all(bad_path.parent().unwrap());
    }

    #[test]
    fn default_path_is_populated() {
        let p = AppConfig::default_path();
        assert!(p.ends_with("config.json"));
    }

    #[test]
    fn sanitize_custom_toolbar_per_tool_maps_palette_truncation_and_resolve_errors() {
        let mut cfg = AppConfig::default();

        // Palette truncation: 30 -> 24 colors and out-of-range active_index -> 0
        cfg.palette.colors = vec![ColorRgba::BLUE_ACCENT; 30];
        cfg.palette.active_index = 25;

        // ToolbarPosition::Custom NaN and out-of-bounds clamping
        cfg.toolbar.position = ToolbarPosition::Custom {
            x_norm: f32::NAN,
            y_norm: 2.5,
        };
        cfg.tools.per_tool_widths.insert(ToolKind::Pen, f32::NAN);
        cfg.tools
            .per_tool_widths
            .insert(ToolKind::Highlighter, 999.0);
        cfg.tools.per_tool_opacities.insert(ToolKind::Pen, 0.0);
        cfg.tools
            .per_tool_opacities
            .insert(ToolKind::Laser, f32::INFINITY);

        cfg.sanitize();
        assert_eq!(cfg.palette.colors.len(), PaletteConfig::MAX_COLORS);
        assert_eq!(cfg.palette.active_index, 0);
        assert_eq!(
            cfg.toolbar.position,
            ToolbarPosition::Custom {
                x_norm: 0.5,
                y_norm: 1.0,
            }
        );
        assert_eq!(cfg.tools.per_tool_widths[&ToolKind::Pen], 4.0);
        assert_eq!(cfg.tools.per_tool_widths[&ToolKind::Highlighter], 128.0);
        assert_eq!(cfg.tools.per_tool_opacities[&ToolKind::Pen], 0.05);
        assert_eq!(cfg.tools.per_tool_opacities[&ToolKind::Laser], 1.0);

        let mut cfg2 = AppConfig::default();
        cfg2.toolbar.position = ToolbarPosition::Custom {
            x_norm: -1.0,
            y_norm: f32::NEG_INFINITY,
        };
        cfg2.sanitize();
        assert_eq!(
            cfg2.toolbar.position,
            ToolbarPosition::Custom {
                x_norm: 0.0,
                y_norm: 0.9,
            }
        );

        // resolve_profile: valid override replaces default binding
        let custom_binding = HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::F12);
        cfg.hotkeys
            .overrides
            .insert(Action::ClearBoard, custom_binding);
        let profile = cfg.hotkeys.resolve_profile().unwrap();
        assert_eq!(profile.bindings[&Action::ClearBoard], custom_binding);

        // resolve_profile: AltGrCollision on LatamEs
        let mut altgr_cfg = AppConfig::default();
        altgr_cfg.hotkeys.layout = KeyboardLayout::LatamEs;
        altgr_cfg.hotkeys.overrides.insert(
            Action::ClearBoard,
            HotkeyBinding::new(
                Modifiers {
                    ctrl: true,
                    alt: true,
                    ..Modifiers::default()
                },
                KeyCode::X,
            ),
        );
        assert_eq!(
            altgr_cfg.hotkeys.resolve_profile(),
            Err(HotkeyError::AltGrCollision {
                action: Action::ClearBoard
            })
        );

        // resolve_profile: DuplicateBinding
        let mut dup_cfg = AppConfig::default();
        dup_cfg.hotkeys.overrides.insert(
            Action::ClearBoard,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::Z), // same as Undo
        );
        assert!(matches!(
            dup_cfg.hotkeys.resolve_profile(),
            Err(HotkeyError::DuplicateBinding { .. })
        ));

        // save_atomic sanitizes NaN values before writing, and missing file -> default
        let path = temp_config_path("sanitize_save");
        let mut dirty_cfg = AppConfig::default();
        dirty_cfg.tools.base_pen_width_dip = f32::NAN;
        dirty_cfg.toolbar.position = ToolbarPosition::Custom {
            x_norm: f32::NAN,
            y_norm: -0.5,
        };
        dirty_cfg.save_atomic(&path).unwrap();
        let reloaded = AppConfig::load_or_default(&path);
        assert_eq!(reloaded.tools.base_pen_width_dip, 4.0);
        assert_eq!(
            reloaded.toolbar.position,
            ToolbarPosition::Custom {
                x_norm: 0.5,
                y_norm: 0.0,
            }
        );

        let missing = temp_config_path("does_not_exist");
        assert_eq!(AppConfig::load_or_default(&missing), AppConfig::default());

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn toolbar_config_items_sanitize_dedup_defaults_safety_and_legacy_json() {
        let def = ToolbarConfig::default();
        assert!(def.compact);
        assert_eq!(def.compact_items, ToolbarConfig::default_compact_items());
        assert_eq!(def.full_items, ToolbarConfig::default_full_items());
        assert!(def.compact_items.contains(&ToolbarItem::ClickThrough));

        // Legacy JSON without compact / compact_items / full_items deserializes cleanly
        let legacy_json = r#"{
            "visible": true,
            "position": "TopRight",
            "orientation": "Vertical",
            "theme": "Light",
            "opacity": 0.8,
            "scale": 1.25,
            "excluded_from_capture": false,
            "auto_hide_while_drawing": true
        }"#;
        let mut legacy: ToolbarConfig = serde_json::from_str(legacy_json).unwrap();
        legacy.sanitize();
        assert!(legacy.compact);
        assert_eq!(legacy.compact_items, ToolbarConfig::default_compact_items());
        assert_eq!(legacy.full_items, ToolbarConfig::default_full_items());

        // Legacy top-level AppConfig JSON omitting newer accessibility/display/profile fields
        let legacy_app_json = r#"{
            "performance": { "renderer": "Auto" },
            "system": { "language": "es-MX" }
        }"#;
        let mut legacy_app: AppConfig = serde_json::from_str(legacy_app_json).unwrap();
        legacy_app.sanitize();
        assert_eq!(legacy_app.toolbar.theme, ToolbarTheme::System);
        assert_eq!(
            legacy_app.display.monitor_target,
            MonitorTargetMode::ActiveMonitor
        );
        assert_eq!(
            legacy_app.accessibility.reduced_motion,
            MotionPreference::System
        );
        assert_eq!(
            legacy_app.performance.profile,
            crate::hardware::PerformanceProfile::Auto
        );
        assert_eq!(legacy_app.performance.max_worker_threads, 0);
        assert_eq!(legacy_app.system.language, "es-ES");

        // Deduplication + ClickThrough safety insertion before HideOrQuit
        let mut cfg = ToolbarConfig {
            compact_items: vec![
                ToolbarItem::Pen,
                ToolbarItem::Pen,
                ToolbarItem::Eraser,
                ToolbarItem::HideOrQuit,
                ToolbarItem::Eraser,
            ],
            full_items: vec![
                ToolbarItem::Pen,
                ToolbarItem::Pen,
                ToolbarItem::Highlighter,
                ToolbarItem::Eraser,
                ToolbarItem::Undo,
            ],
            ..Default::default()
        };
        cfg.sanitize();
        assert_eq!(
            cfg.compact_items,
            vec![
                ToolbarItem::Pen,
                ToolbarItem::Eraser,
                ToolbarItem::ClickThrough,
                ToolbarItem::HideOrQuit,
            ]
        );
        assert_eq!(
            cfg.full_items,
            vec![
                ToolbarItem::Pen,
                ToolbarItem::Highlighter,
                ToolbarItem::Eraser,
                ToolbarItem::Undo,
            ]
        );

        // Empty / too-short lists restore defaults
        cfg.compact_items = vec![ToolbarItem::Pen, ToolbarItem::Pen];
        cfg.full_items = vec![ToolbarItem::Pen, ToolbarItem::Eraser];
        cfg.sanitize();
        assert_eq!(cfg.compact_items, ToolbarConfig::default_compact_items());
        assert_eq!(cfg.full_items, ToolbarConfig::default_full_items());

        // Over-limit compact list (10+ without ClickThrough) clamps to 10 and keeps ClickThrough
        cfg.compact_items = vec![
            ToolbarItem::Pen,
            ToolbarItem::Highlighter,
            ToolbarItem::Eraser,
            ToolbarItem::Arrow,
            ToolbarItem::Rect,
            ToolbarItem::Ellipse,
            ToolbarItem::Line,
            ToolbarItem::Text,
            ToolbarItem::StepBadge,
            ToolbarItem::HideOrQuit,
            ToolbarItem::Laser,
        ];
        cfg.sanitize();
        assert_eq!(cfg.compact_items.len(), 10);
        assert!(cfg.compact_items.contains(&ToolbarItem::ClickThrough));
        assert!(cfg.compact_items.contains(&ToolbarItem::HideOrQuit));
    }

    #[test]
    fn network_control_config_debug_redacts_auth_token() {
        let net = NetworkControlConfig {
            auth_token: "super-secret-token-123".to_owned(),
            ..Default::default()
        };
        let debug_str = format!("{net:?}");
        assert!(!debug_str.contains("super-secret-token-123"));
        assert!(debug_str.contains("[REDACTED]"));
    }

    #[test]
    fn save_atomic_leaves_no_tmp_files_and_refuses_symlinks() {
        let path = temp_config_path("atomic_unique");
        let dir = path.parent().unwrap();
        let cfg = AppConfig::default();

        cfg.save_atomic(&path).unwrap();
        cfg.save_atomic(&path).unwrap();

        let entries: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["config.json".to_owned()]);

        // Symlink refusal check
        let target_path = dir.join("real_target.json");
        fs::write(&target_path, "sentinel").unwrap();
        let link_path = dir.join("symlink_config.json");

        #[cfg(unix)]
        let link_created = std::os::unix::fs::symlink(&target_path, &link_path).is_ok();
        #[cfg(windows)]
        let link_created = std::os::windows::fs::symlink_file(&target_path, &link_path).is_ok();

        if link_created {
            let err = cfg.save_atomic(&link_path).unwrap_err();
            assert!(matches!(
                err,
                ConfigError::Io(ref io_err) if io_err.kind() == std::io::ErrorKind::InvalidInput
            ));
            assert_eq!(fs::read_to_string(&target_path).unwrap(), "sentinel");
            let remaining_tmp = fs::read_dir(dir)
                .unwrap()
                .filter_map(|e| e.ok())
                .any(|e| e.file_name().to_string_lossy().ends_with(".tmp"));
            assert!(!remaining_tmp);
        }

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn performance_config_target_fps_defaults_auto_and_sanitizes_bounds() {
        let mut cfg: AppConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(cfg.performance.target_fps, 0);

        cfg.performance.target_fps = 5;
        cfg.sanitize();
        assert_eq!(cfg.performance.target_fps, 30);

        cfg.performance.target_fps = 5_000;
        cfg.sanitize();
        assert_eq!(cfg.performance.target_fps, 1_000);

        cfg.performance.target_fps = 240;
        cfg.sanitize();
        assert_eq!(cfg.performance.target_fps, 240);
    }

    #[test]
    fn hotkeys_sanitize_and_section_wise_load_recovery_work() {
        let mut dirty_hk = HotkeysConfig {
            layout: KeyboardLayout::LatamEs,
            global_enabled: true,
            overrides: BTreeMap::new(),
        };
        // Missing modifier + AltGr collision on LatamEs + duplicate with default Undo
        dirty_hk.overrides.insert(
            Action::ClearBoard,
            HotkeyBinding::new(Modifiers::default(), KeyCode::C),
        );
        dirty_hk.overrides.insert(
            Action::ToggleClickThrough,
            HotkeyBinding::new(
                Modifiers {
                    ctrl: true,
                    alt: true,
                    ..Modifiers::default()
                },
                KeyCode::X,
            ),
        );
        dirty_hk.overrides.insert(
            Action::Redo,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::Z),
        );
        dirty_hk.sanitize();
        assert!(dirty_hk.overrides.is_empty());
        assert!(dirty_hk.resolve_profile().is_ok());

        // Section-wise recovery preserves valid sections when one section has corrupt type
        let path = temp_config_path("section_recover");
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir).unwrap();
        fs::write(
            &path,
            r#"{
              "system": { "autostart": true, "language": "es" },
              "performance": "corrupt-string-instead-of-object",
              "canvas": { "grid_style": "Dots" }
            }"#,
        )
        .unwrap();
        let recovered = AppConfig::load_or_default(&path);
        assert!(recovered.system.autostart);
        assert_eq!(recovered.system.language, "es-ES");
        assert_eq!(recovered.canvas.grid_style, GridStyle::Dots);
        assert_eq!(recovered.performance, PerformanceConfig::default());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn keycast_style_config_compat_sanitize_and_tokens_work() {
        let mut cfg: AppConfig = serde_json::from_str(
            r#"{"canvas":{"keycast":{"enabled":false,"position":"TopRight","duration_ms":2200,"show_mouse_clicks":false,"max_visible":3}}}"#,
        )
        .unwrap();
        assert!(!cfg.canvas.keycast.enabled);
        assert_eq!(cfg.canvas.keycast.style, KeyCastStyle::Keycap3D);
        assert_eq!(cfg.canvas.keycast.position, KeyCastPosition::TopRight);
        assert_eq!(cfg.canvas.keycast.scale_pct, 100);
        assert_eq!(cfg.canvas.keycast.opacity_pct, 94);
        assert!(cfg.canvas.keycast.show_action_label);
        assert!(!cfg.canvas.keycast.compact_symbols);
        assert_eq!(cfg.canvas.keycast.max_visible, 3);

        cfg.canvas.keycast.scale_pct = 999;
        cfg.canvas.keycast.opacity_pct = 10;
        cfg.canvas.keycast.max_visible = 9;
        cfg.canvas.keycast.duration_ms = 100;
        cfg.sanitize();
        assert_eq!(cfg.canvas.keycast.scale_pct, 160);
        assert_eq!(cfg.canvas.keycast.opacity_pct, 45);
        assert_eq!(cfg.canvas.keycast.max_visible, 5);
        assert_eq!(cfg.canvas.keycast.duration_ms, 400);
        assert!((cfg.canvas.keycast.scale_factor() - 1.60).abs() < 1e-4);
        assert!((cfg.canvas.keycast.opacity_factor() - 0.45).abs() < 1e-4);

        let mut style = KeyCastStyle::Keycap3D;
        for _ in 0..KeyCastStyle::ALL.len() {
            let parsed = KeyCastStyle::parse_name(style.canonical_name()).unwrap();
            assert_eq!(parsed, style);
            style = style.next();
        }
        assert_eq!(style, KeyCastStyle::Keycap3D);
        assert_eq!(
            KeyCastStyle::parse_name("high_contrast"),
            Some(KeyCastStyle::HighContrast)
        );
        assert!(KeyCastStyle::parse_name("unknown").is_none());

        assert_eq!(format_keycast_token(" Ctrl ", false), "Ctrl");
        assert_eq!(format_keycast_token("Ctrl", true), "\u{2303}");
        assert_eq!(format_keycast_token("Shift", true), "\u{21E7}");
        assert_eq!(format_keycast_token("Right Click", true), "RMB");
        assert_eq!(format_keycast_token_ascii("Ctrl", true), "^");
        assert_eq!(format_keycast_token_ascii("Wheel \u{2191}", false), "Wh+");
        assert_eq!(format_keycast_token_ascii("Wheel \u{2193}", true), "Wh-");
    }

    #[test]
    fn camera_halo_and_canvas_upgrades_sanitize_and_roundtrip() {
        let mut cam = CameraBubbleConfig {
            shape: CameraShape::Squircle,
            zoom: 9.0,
            border_width_dip: 20.0,
            filter: CameraFilter::StudioContrast,
            ring_light: CameraRingLight::Warm,
            label_enabled: true,
            label_text: format!("  Ana\n\tPerez {} ", "X".repeat(80)),
            shadow_enabled: true,
            excluded_from_capture: true,
            ..Default::default()
        };
        cam.sanitize();
        assert!((cam.zoom - 3.0).abs() < 1e-6);
        assert!((cam.border_width_dip - 8.0).abs() < 1e-6);
        assert_eq!(cam.label_text.chars().count(), 48);
        assert!(!cam.label_text.contains('\n'));

        let mut shape = CameraShape::Circle;
        for _ in 0..CameraShape::ALL.len() {
            assert_eq!(CameraShape::parse_name(shape.canonical_name()), Some(shape));
            shape = shape.next();
        }
        assert_eq!(shape, CameraShape::Circle);

        let mut filter = CameraFilter::None;
        for _ in 0..CameraFilter::ALL.len() {
            assert_eq!(
                CameraFilter::parse_name(filter.canonical_name()),
                Some(filter)
            );
            filter = filter.next();
        }
        assert_eq!(filter, CameraFilter::None);

        let mut rl = CameraRingLight::Off;
        for _ in 0..CameraRingLight::ALL.len() {
            assert_eq!(CameraRingLight::parse_name(rl.canonical_name()), Some(rl));
            rl = rl.next();
        }
        assert_eq!(rl, CameraRingLight::Off);

        let mut cfg = AppConfig::default();
        cfg.canvas.spotlight.dim_opacity = 0.01;
        cfg.canvas.custom_board_color = ColorRgba::new(10, 20, 30, 50);
        cfg.sanitize();
        assert!((cfg.canvas.spotlight.dim_opacity - 0.15).abs() < 1e-6);
        assert_eq!(cfg.canvas.custom_board_color.a, 255);
        assert!(!cfg.canvas.spotlight.follow_cursor);
    }

    #[test]
    fn update_locked_does_not_lose_concurrent_updates() {
        let _serial = WRITER_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!(
            "capink-cfg-lock-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        AppConfig::default().save_atomic(&path).unwrap();

        let threads: Vec<_> = (0..8)
            .map(|_| {
                let p = path.clone();
                std::thread::spawn(move || {
                    for _ in 0..5 {
                        AppConfig::update_locked(&p, |c| c.performance.max_worker_threads += 1)
                            .unwrap();
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(
            AppConfig::load_or_default(&path)
                .performance
                .max_worker_threads,
            40
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_locked_waits_for_another_holder_of_the_os_file_lock() {
        let _serial = WRITER_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Another process holding `<path>.lock` is simulated by a separate open file description,
        // which the in-process mutex knows nothing about.
        let dir = std::env::temp_dir().join(format!(
            "capink-cfg-oslock-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        AppConfig::default().save_atomic(&path).unwrap();
        let foreign = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("settings.json.lock"))
            .unwrap();
        foreign.lock().unwrap();

        let p = path.clone();
        let writer = std::thread::spawn(move || {
            AppConfig::update_locked(&p, |c| c.performance.max_worker_threads = 7).unwrap();
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(
            !writer.is_finished(),
            "update_locked ignored the OS file lock"
        );
        assert_ne!(
            AppConfig::load_or_default(&path)
                .performance
                .max_worker_threads,
            7
        );
        foreign.unlock().unwrap();
        writer.join().unwrap();
        assert_eq!(
            AppConfig::load_or_default(&path)
                .performance
                .max_worker_threads,
            7
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_locked_reports_save_failure() {
        let _serial = WRITER_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("capink-cfg-lock-fail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("settings.json").join("child")).unwrap();
        // The target is a non-empty directory, so the atomic rename must fail and be reported.
        assert!(AppConfig::update_locked(dir.join("settings.json"), |_| {}).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hotkeys_sanitize_preserves_valid_swaps_and_three_way_rotations() {
        use crate::hotkeys::{HotkeyBinding, KeyCode, Modifiers};
        let defaults = HotkeyProfile::default_for(KeyboardLayout::UsAnsi);
        let b_undo = *defaults.bindings.get(&Action::Undo).unwrap();
        let b_redo = *defaults.bindings.get(&Action::Redo).unwrap();
        let b_clear = *defaults.bindings.get(&Action::ClearBoard).unwrap();

        // Swap Undo <-> Redo
        let mut swap_cfg = HotkeysConfig::default();
        swap_cfg.overrides.insert(Action::Undo, b_redo);
        swap_cfg.overrides.insert(Action::Redo, b_undo);
        swap_cfg.sanitize();
        assert_eq!(swap_cfg.overrides.get(&Action::Undo), Some(&b_redo));
        assert_eq!(swap_cfg.overrides.get(&Action::Redo), Some(&b_undo));

        // 3-way rotation: Undo -> Redo -> ClearBoard -> Undo
        let mut rot_cfg = HotkeysConfig::default();
        rot_cfg.overrides.insert(Action::Undo, b_redo);
        rot_cfg.overrides.insert(Action::Redo, b_clear);
        rot_cfg.overrides.insert(Action::ClearBoard, b_undo);
        rot_cfg.sanitize();
        assert_eq!(rot_cfg.overrides.len(), 3);
        assert!(rot_cfg.resolve_profile().is_ok());

        // Single collision with an un-overridden default still drops the override, and AltGr fails LatamEs
        let mut collide_cfg = HotkeysConfig {
            layout: KeyboardLayout::LatamEs,
            global_enabled: true,
            overrides: BTreeMap::new(),
        };
        collide_cfg.overrides.insert(Action::Undo, b_redo);
        collide_cfg.overrides.insert(
            Action::Redo,
            HotkeyBinding {
                modifiers: Modifiers {
                    ctrl: true,
                    alt: true,
                    shift: false,
                    meta: false,
                    right_alt_gr: false,
                },
                key: KeyCode::Y,
            },
        );
        collide_cfg.sanitize();
        assert!(collide_cfg.overrides.is_empty());
    }
}
