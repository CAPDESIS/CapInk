use crate::config::{ToolbarConfig, ToolbarItem, ToolbarOrientation, ToolbarPosition};
use crate::hotkeys::{Action, HotkeyProfile, KeyboardLayout};
use crate::i18n::{Locale, UiKey, tr};
use crate::model::{ColorRgba, MonitorRect, ToolKind, is_bright_color};

/// Baseline toolbar drag-grip width in DIPs at 100% scale.
pub const BASE_GRIP_W: i32 = 24;
/// Baseline toolbar button width in DIPs at 100% scale.
pub const BASE_BTN_W: i32 = 38;
/// Baseline toolbar button height in DIPs at 100% scale.
pub const BASE_BTN_H: i32 = 36;
/// Convergence epsilon below which animated toolbar values snap to their targets.
pub const ANIM_SETTLE_EPS: f32 = 0.002;

/// Resolved visual theme for CapInk surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ResolvedTheme {
    /// Obsidian dark chrome palette.
    #[default]
    Dark,
    /// Light slate chrome palette.
    Light,
    /// Maximum-contrast black/white/cyan accessibility palette.
    HighContrast,
}

/// Complete color palette for toolbar, tooltips, badges, and boards under a resolved theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolbarPalette {
    /// Theme variant this palette corresponds to.
    pub theme: ResolvedTheme,
    /// Primary toolbar background fill.
    pub bg: ColorRgba,
    /// Outer toolbar border color.
    pub border: ColorRgba,
    /// Group separator rule color inside the toolbar.
    pub divider: ColorRgba,
    /// Button background fill while hovered.
    pub hover_glass: ColorRgba,
    /// Button background fill while pressed.
    pub press_glass: ColorRgba,
    /// Active selection pill fill for drawing tools.
    pub active_accent: ColorRgba,
    /// Active pill fill for capture-stealth mode.
    pub stealth_emerald: ColorRgba,
    /// Active pill fill for freeze/zoom mode.
    pub freeze_amber: ColorRgba,
    /// Destructive/close accent fill.
    pub close_rose: ColorRgba,
    /// Active pill fill for click-through mode.
    pub click_sky: ColorRgba,
    /// Muted foreground color for secondary glyphs and captions.
    pub fg_muted: ColorRgba,
    /// Standard toolbar icon foreground color.
    pub fg_icon: ColorRgba,
    /// High-emphasis foreground color for active/primary labels.
    pub fg_bright: ColorRgba,
    /// Foreground color rendered atop active pill fills.
    pub fg_on_active: ColorRgba,
    /// Tooltip panel background fill.
    pub tooltip_bg: ColorRgba,
    /// Tooltip panel border color.
    pub tooltip_border: ColorRgba,
    /// Tooltip label foreground color.
    pub tooltip_fg: ColorRgba,
    /// Settings window background fill.
    pub settings_bg: ColorRgba,
    /// Settings input field background fill.
    pub settings_input_bg: ColorRgba,
    /// Settings primary text foreground color.
    pub settings_text: ColorRgba,
    /// Settings primary accent color.
    pub settings_accent: ColorRgba,
    /// Settings section divider color.
    pub settings_divider: ColorRgba,
    /// Settings validation error foreground color.
    pub settings_error_fg: ColorRgba,
    /// Background fill when a hotkey-capture box is armed.
    pub capture_armed_bg: ColorRgba,
    /// Border color when a hotkey-capture box is armed.
    pub capture_armed_border: ColorRgba,
    /// Foreground color when a hotkey-capture box is armed.
    pub capture_armed_fg: ColorRgba,
    /// Background fill when a hotkey-capture box is idle.
    pub capture_unarmed_bg: ColorRgba,
    /// Border color when a hotkey-capture box is idle.
    pub capture_unarmed_border: ColorRgba,
    /// Foreground color when a hotkey-capture box is idle.
    pub capture_unarmed_fg: ColorRgba,
}

impl ToolbarPalette {
    /// Returns the canonical WCAG-checked palette for `theme`.
    pub const fn for_theme(theme: ResolvedTheme) -> Self {
        match theme {
            ResolvedTheme::Dark => Self {
                theme: ResolvedTheme::Dark,
                bg: COL_OBSIDIAN_BG,
                border: COL_BORDER_SLATE,
                divider: COL_DIVIDER,
                hover_glass: COL_HOVER_GLASS,
                press_glass: ColorRgba::new(0x28, 0x35, 0x4E, 0xFF),
                active_accent: COL_ACTIVE_COBALT,
                stealth_emerald: COL_STEALTH_EMERALD,
                freeze_amber: COL_FREEZE_AMBER,
                close_rose: COL_CLOSE_ROSE,
                click_sky: COL_CLICK_SKY,
                fg_muted: COL_FG_MUTED,
                fg_icon: COL_FG_ICON,
                fg_bright: COL_FG_BRIGHT,
                fg_on_active: COL_WHITE,
                tooltip_bg: COL_OBSIDIAN_BG,
                tooltip_border: COL_BORDER_SLATE,
                tooltip_fg: COL_FG_BRIGHT,
                settings_bg: ColorRgba::new(0x10, 0x14, 0x1D, 0xFF),
                settings_input_bg: ColorRgba::new(0x18, 0x1E, 0x2B, 0xFF),
                settings_text: ColorRgba::new(0xF5, 0xF8, 0xFC, 0xFF),
                settings_accent: ColorRgba::new(0x4F, 0x7C, 0xFF, 0xFF),
                settings_divider: ColorRgba::new(0x2E, 0x38, 0x4A, 0xFF),
                settings_error_fg: ColorRgba::new(0xFC, 0xA5, 0xA5, 0xFF),
                capture_armed_bg: ColorRgba::new(0x1E, 0x2D, 0x44, 0xFF),
                capture_armed_border: ColorRgba::new(0x3B, 0x82, 0xF6, 0xFF),
                capture_armed_fg: COL_WHITE,
                capture_unarmed_bg: ColorRgba::new(0x1D, 0x24, 0x33, 0xFF),
                capture_unarmed_border: ColorRgba::new(0x94, 0xA3, 0xB8, 0xFF),
                capture_unarmed_fg: COL_FG_BRIGHT,
            },
            ResolvedTheme::Light => Self {
                theme: ResolvedTheme::Light,
                bg: ColorRgba::new(0xF8, 0xFA, 0xFC, 0xFF),
                border: ColorRgba::new(0xCB, 0xD5, 0xE1, 0xFF),
                divider: ColorRgba::new(0xE2, 0xE8, 0xF0, 0xFF),
                hover_glass: ColorRgba::new(0xE2, 0xE8, 0xF0, 0xFF),
                press_glass: ColorRgba::new(0xCB, 0xD5, 0xE1, 0xFF),
                // All active pill fills achieve >= 4.7:1 contrast against both white glyphs and #F8FAFC surface.
                active_accent: ColorRgba::new(0x24, 0x54, 0xD8, 0xFF),
                stealth_emerald: ColorRgba::new(0x04, 0x78, 0x57, 0xFF),
                freeze_amber: ColorRgba::new(0xB4, 0x53, 0x09, 0xFF),
                close_rose: ColorRgba::new(0xD1, 0x18, 0x40, 0xFF),
                click_sky: ColorRgba::new(0x03, 0x69, 0xA1, 0xFF),
                fg_muted: ColorRgba::new(0x47, 0x55, 0x69, 0xFF),
                fg_icon: ColorRgba::new(0x1E, 0x29, 0x3B, 0xFF),
                fg_bright: ColorRgba::new(0x0F, 0x17, 0x2A, 0xFF),
                fg_on_active: COL_WHITE,
                tooltip_bg: ColorRgba::new(0xFF, 0xFF, 0xFF, 0xFF),
                tooltip_border: ColorRgba::new(0x94, 0xA3, 0xB8, 0xFF),
                tooltip_fg: ColorRgba::new(0x0F, 0x17, 0x2A, 0xFF),
                settings_bg: ColorRgba::new(0xF1, 0xF5, 0xF9, 0xFF),
                settings_input_bg: COL_WHITE,
                settings_text: ColorRgba::new(0x0F, 0x17, 0x2A, 0xFF),
                settings_accent: COL_ACTIVE_COBALT,
                settings_divider: ColorRgba::new(0xCE, 0xD8, 0xE1, 0xFF),
                settings_error_fg: ColorRgba::new(0xB9, 0x1C, 0x1C, 0xFF),
                capture_armed_bg: ColorRgba::new(0x1E, 0x2D, 0x44, 0xFF),
                capture_armed_border: ColorRgba::new(0x3B, 0x82, 0xF6, 0xFF),
                capture_armed_fg: COL_WHITE,
                capture_unarmed_bg: COL_WHITE,
                capture_unarmed_border: ColorRgba::new(0x64, 0x74, 0x8B, 0xFF),
                capture_unarmed_fg: ColorRgba::new(0x1E, 0x29, 0x3B, 0xFF),
            },
            ResolvedTheme::HighContrast => Self {
                theme: ResolvedTheme::HighContrast,
                bg: ColorRgba::new(0x00, 0x00, 0x00, 0xFF),
                border: COL_WHITE,
                divider: ColorRgba::new(0xFF, 0xFF, 0x00, 0xFF),
                hover_glass: ColorRgba::new(0x1A, 0x1A, 0x1A, 0xFF),
                press_glass: ColorRgba::new(0x33, 0x33, 0x33, 0xFF),
                active_accent: ColorRgba::new(0x00, 0xFF, 0xFF, 0xFF),
                stealth_emerald: ColorRgba::new(0x00, 0xFF, 0x7F, 0xFF),
                freeze_amber: ColorRgba::new(0xFF, 0xD7, 0x00, 0xFF),
                close_rose: ColorRgba::new(0xFF, 0x7A, 0x90, 0xFF),
                click_sky: ColorRgba::new(0x38, 0xBD, 0xF8, 0xFF),
                fg_muted: ColorRgba::new(0xD4, 0xD4, 0xD8, 0xFF),
                fg_icon: COL_WHITE,
                fg_bright: COL_WHITE,
                fg_on_active: ColorRgba::new(0x00, 0x00, 0x00, 0xFF),
                tooltip_bg: ColorRgba::new(0x00, 0x00, 0x00, 0xFF),
                tooltip_border: COL_WHITE,
                tooltip_fg: COL_WHITE,
                settings_bg: ColorRgba::new(0x00, 0x00, 0x00, 0xFF),
                settings_input_bg: ColorRgba::new(0x00, 0x00, 0x00, 0xFF),
                settings_text: COL_WHITE,
                settings_accent: ColorRgba::new(0xFF, 0xFF, 0x00, 0xFF),
                settings_divider: COL_WHITE,
                settings_error_fg: COL_WHITE,
                capture_armed_bg: ColorRgba::new(0x1E, 0x2D, 0x44, 0xFF),
                capture_armed_border: ColorRgba::new(0x3B, 0x82, 0xF6, 0xFF),
                capture_armed_fg: COL_WHITE,
                capture_unarmed_bg: ColorRgba::new(0x00, 0x00, 0x00, 0xFF),
                capture_unarmed_border: COL_WHITE,
                capture_unarmed_fg: COL_WHITE,
            },
        }
    }
}

// Obsidian Stealth Pill Palette (all Dark active pill fills >= 4.5:1 WCAG AA vs white)
/// Raw sRGBA bytes for the obsidian dark toolbar background.
pub const OBS_BG_RGBA: [u8; 4] = [0x0B, 0x11, 0x20, 0xFF];
/// Obsidian dark toolbar background color.
pub const COL_OBSIDIAN_BG: ColorRgba = ColorRgba::new(0x0B, 0x11, 0x20, 0xFF);
/// Slate toolbar border color.
pub const COL_BORDER_SLATE: ColorRgba = ColorRgba::new(0x33, 0x41, 0x55, 0xFF);
/// Subtle toolbar group divider color.
pub const COL_DIVIDER: ColorRgba = ColorRgba::new(0x1E, 0x29, 0x3B, 0xFF);
/// Translucent-style hover glass fill for dark toolbar buttons.
pub const COL_HOVER_GLASS: ColorRgba = ColorRgba::new(0x1A, 0x24, 0x38, 0xFF);
/// Active cobalt selection pill fill.
pub const COL_ACTIVE_COBALT: ColorRgba = ColorRgba::new(0x25, 0x63, 0xEB, 0xFF);
/// Active emerald pill fill for capture-stealth mode.
pub const COL_STEALTH_EMERALD: ColorRgba = ColorRgba::new(0x04, 0x78, 0x57, 0xFF);
/// Active amber pill fill for freeze/zoom mode.
pub const COL_FREEZE_AMBER: ColorRgba = ColorRgba::new(0xB4, 0x53, 0x09, 0xFF);
/// Active rose pill fill for close/hide actions.
pub const COL_CLOSE_ROSE: ColorRgba = ColorRgba::new(0xBE, 0x12, 0x3C, 0xFF);
/// Active sky pill fill for click-through mode.
pub const COL_CLICK_SKY: ColorRgba = ColorRgba::new(0x03, 0x69, 0xA1, 0xFF);
/// Default whiteboard surface fill.
pub const COL_WHITEBOARD_BG: ColorRgba = ColorRgba::new(0xF1, 0xF5, 0xF9, 0xFF);
/// Default blackboard surface fill.
pub const COL_BLACKBOARD_BG: ColorRgba = ColorRgba::new(0x1E, 0x29, 0x3B, 0xFF);

// Shared board & cursor-halo color presets (single source of truth for settings and tray).
/// Slate blackboard preset color.
pub const BOARD_COLOR_SLATE: ColorRgba = COL_BLACKBOARD_BG;
/// Deep navy board preset color.
pub const BOARD_COLOR_NAVY: ColorRgba = ColorRgba::new(0x0F, 0x17, 0x2A, 0xFF);
/// Forest green chalkboard preset color.
pub const BOARD_COLOR_FOREST: ColorRgba = ColorRgba::new(0x0B, 0x2E, 0x24, 0xFF);
/// Warm espresso board preset color.
pub const BOARD_COLOR_WARM: ColorRgba = ColorRgba::new(0x1F, 0x17, 0x14, 0xFF);
/// Off-white paper board preset color.
pub const BOARD_COLOR_PAPER: ColorRgba = ColorRgba::new(0xFA, 0xF7, 0xF2, 0xFF);
/// Ordered list of built-in custom board color presets.
pub const BOARD_COLOR_PRESETS: [ColorRgba; 5] = [
    BOARD_COLOR_SLATE,
    BOARD_COLOR_NAVY,
    BOARD_COLOR_FOREST,
    BOARD_COLOR_WARM,
    BOARD_COLOR_PAPER,
];

/// Amber cursor-halo preset color.
pub const HALO_COLOR_AMBER: ColorRgba = ColorRgba::new(255, 204, 0, 255);
/// Sky-blue cursor-halo preset color.
pub const HALO_COLOR_BLUE: ColorRgba = ColorRgba::new(56, 189, 248, 255);
/// Pink cursor-halo preset color.
pub const HALO_COLOR_PINK: ColorRgba = ColorRgba::new(244, 114, 182, 255);
/// Green cursor-halo preset color.
pub const HALO_COLOR_GREEN: ColorRgba = ColorRgba::new(74, 222, 128, 255);
/// Ordered list of built-in cursor-halo color presets.
pub const HALO_COLOR_PRESETS: [ColorRgba; 4] = [
    HALO_COLOR_AMBER,
    HALO_COLOR_BLUE,
    HALO_COLOR_PINK,
    HALO_COLOR_GREEN,
];
/// Muted foreground color for secondary toolbar chrome.
pub const COL_FG_MUTED: ColorRgba = ColorRgba::new(0x64, 0x74, 0x8B, 0xFF);
/// Standard icon foreground color for dark toolbar chrome.
pub const COL_FG_ICON: ColorRgba = ColorRgba::new(0xCB, 0xD5, 0xE1, 0xFF);
/// Bright foreground color for high-emphasis dark toolbar chrome.
pub const COL_FG_BRIGHT: ColorRgba = ColorRgba::new(0xF8, 0xFA, 0xFC, 0xFF);
/// Pure opaque white color constant.
pub const COL_WHITE: ColorRgba = ColorRgba::new(0xFF, 0xFF, 0xFF, 0xFF);

/// A single rendered slot along the floating toolbar strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarSlot {
    /// Drag-handle grip at the leading edge of the toolbar.
    Grip,
    /// Action or tool button corresponding to a configured [`ToolbarItem`].
    Item(ToolbarItem),
    /// Trailing toggle that expands or collapses the compact toolbar layout.
    ToggleCompact,
}

/// Builds the ordered toolbar slot list from `ToolbarConfig`.
pub fn build_slots(cfg: &ToolbarConfig) -> Vec<ToolbarSlot> {
    let items = if cfg.compact {
        &cfg.compact_items
    } else {
        &cfg.full_items
    };
    let mut slots = Vec::with_capacity(items.len() + 2);
    slots.push(ToolbarSlot::Grip);
    for &item in items {
        slots.push(ToolbarSlot::Item(item));
    }
    slots.push(ToolbarSlot::ToggleCompact);
    slots
}

/// Returns `true` when `item` selects or highlights the given drawing `tool`.
#[inline]
pub fn item_matches_tool(item: ToolbarItem, tool: ToolKind) -> bool {
    matches!(
        (item, tool),
        (ToolbarItem::Pen, ToolKind::Pen)
            | (ToolbarItem::Highlighter, ToolKind::Highlighter)
            | (
                ToolbarItem::Eraser,
                ToolKind::EraserStroke | ToolKind::EraserArea
            )
            | (ToolbarItem::Arrow, ToolKind::Arrow)
            | (ToolbarItem::Rect, ToolKind::Rect)
            | (ToolbarItem::Ellipse, ToolKind::Ellipse)
            | (ToolbarItem::Line, ToolKind::Line)
            | (ToolbarItem::Text, ToolKind::TextBlock)
            | (ToolbarItem::StepBadge, ToolKind::StepBadge)
            | (ToolbarItem::Laser, ToolKind::Laser)
            | (ToolbarItem::Spotlight, ToolKind::Spotlight)
            | (ToolbarItem::Redact, ToolKind::Redact)
    )
}

/// Returns the index in `slots` matching `tool`, if present.
#[inline]
pub fn tool_slot_index(slots: &[ToolbarSlot], tool: ToolKind) -> Option<usize> {
    slots
        .iter()
        .position(|slot| matches!(slot, ToolbarSlot::Item(item) if item_matches_tool(*item, tool)))
}

/// Returns `true` when `slot` represents a selectable drawing/presentation tool.
#[inline]
pub fn is_tool_slot(slot: ToolbarSlot) -> bool {
    matches!(
        slot,
        ToolbarSlot::Item(
            ToolbarItem::Pen
                | ToolbarItem::Highlighter
                | ToolbarItem::Eraser
                | ToolbarItem::Arrow
                | ToolbarItem::Rect
                | ToolbarItem::Ellipse
                | ToolbarItem::Line
                | ToolbarItem::Text
                | ToolbarItem::StepBadge
                | ToolbarItem::Laser
                | ToolbarItem::Spotlight
                | ToolbarItem::Redact
        )
    )
}

/// Returns `true` when a vertical/horizontal divider should be drawn immediately before `idx`.
#[inline]
pub fn is_divider_before(slots: &[ToolbarSlot], idx: usize) -> bool {
    if idx == 0 || idx >= slots.len() {
        return false;
    }
    match (slots[idx - 1], slots[idx]) {
        (ToolbarSlot::Grip, _) => true,
        (_, ToolbarSlot::ToggleCompact) => true,
        (ToolbarSlot::Item(prev), ToolbarSlot::Item(cur)) => {
            let group = |it: ToolbarItem| -> u8 {
                match it {
                    ToolbarItem::Pen
                    | ToolbarItem::Highlighter
                    | ToolbarItem::Eraser
                    | ToolbarItem::Arrow
                    | ToolbarItem::Rect
                    | ToolbarItem::Ellipse
                    | ToolbarItem::Line
                    | ToolbarItem::Text
                    | ToolbarItem::StepBadge
                    | ToolbarItem::Laser
                    | ToolbarItem::Spotlight
                    | ToolbarItem::Redact => 1,
                    ToolbarItem::BoardMode
                    | ToolbarItem::GridStyle
                    | ToolbarItem::FreezeZoom
                    | ToolbarItem::Loupe
                    | ToolbarItem::Timer
                    | ToolbarItem::CursorHalo
                    | ToolbarItem::Camera => 2,
                    ToolbarItem::ColorCycle
                    | ToolbarItem::ToggleFill
                    | ToolbarItem::StrokeStyle
                    | ToolbarItem::DecreaseWidth
                    | ToolbarItem::IncreaseWidth
                    | ToolbarItem::WidthCycle
                    | ToolbarItem::Rainbow => 3,
                    ToolbarItem::Undo
                    | ToolbarItem::Redo
                    | ToolbarItem::ClearBoard
                    | ToolbarItem::PrevPage
                    | ToolbarItem::NextPage => 4,
                    ToolbarItem::StealthCapture
                    | ToolbarItem::ClickThrough
                    | ToolbarItem::Settings
                    | ToolbarItem::HideOrQuit => 5,
                }
            };
            group(prev) != group(cur)
        }
        _ => false,
    }
}

/// Pure animation state machine for toolbar hover, press, and active-tool pill transitions.
#[derive(Debug, Clone)]
pub struct ToolbarAnimState {
    /// Slot index currently hovered by the pointer, if any.
    pub hovered_btn: Option<usize>,
    /// Per-slot normalized hover interpolation values `[0.0..=1.0]`.
    pub hover_t: Vec<f32>,
    /// Slot index currently pressed by the pointer, if any.
    pub pressed_btn: Option<usize>,
    /// Per-slot normalized press interpolation values `[0.0..=1.0]`.
    pub press_t: Vec<f32>,
    /// Slot index currently holding the active-tool pill, if visible in this layout.
    pub active_pill_idx: Option<usize>,
    /// Current animated pill origin coordinate in toolbar-local physical pixels.
    pub active_pill_x: f32,
    /// Target pill origin coordinate in toolbar-local physical pixels.
    pub target_pill_x: f32,
    /// Current active-pill opacity `[0.0..=1.0]`.
    pub active_pill_alpha: f32,
    target_pill_alpha: f32,
    active_pill_vel: f32,
    /// When `true`, state transitions snap immediately with zero animation frames.
    pub reduced_motion: bool,
}

impl ToolbarAnimState {
    /// Creates a settled `ToolbarAnimState` for the given slot slice, initial tool, DPI, and user scale.
    pub fn new(slots: &[ToolbarSlot], initial_tool: ToolKind, dpi: u32, cfg_scale: f32) -> Self {
        let count = slots.len().max(1);
        let active_pill_idx = tool_slot_index(slots, initial_tool);
        let initial_x = active_pill_idx
            .map(|idx| slot_left_px(idx, dpi, cfg_scale))
            .unwrap_or(0.0);
        let alpha = if active_pill_idx.is_some() { 1.0 } else { 0.0 };
        Self {
            hovered_btn: None,
            hover_t: vec![0.0; count],
            pressed_btn: None,
            press_t: vec![0.0; count],
            active_pill_idx,
            active_pill_x: initial_x,
            target_pill_x: initial_x,
            active_pill_alpha: alpha,
            target_pill_alpha: alpha,
            active_pill_vel: 0.0,
            reduced_motion: false,
        }
    }

    /// Snaps all hover, press, and active-pill transitions immediately when `enabled == true`.
    pub fn set_reduced_motion(&mut self, enabled: bool) {
        self.reduced_motion = enabled;
        if enabled {
            self.snap_all_to_targets();
        }
    }

    /// Immediately snaps hover, press, and active-pill state to their current target values.
    pub fn snap_all_to_targets(&mut self) {
        for (i, h) in self.hover_t.iter_mut().enumerate() {
            *h = if self.hovered_btn == Some(i) {
                1.0
            } else {
                0.0
            };
        }
        for (i, p) in self.press_t.iter_mut().enumerate() {
            *p = if self.pressed_btn == Some(i) {
                1.0
            } else {
                0.0
            };
        }
        self.active_pill_x = self.target_pill_x;
        self.active_pill_vel = 0.0;
        self.active_pill_alpha = self.target_pill_alpha;
    }

    /// Updates the currently hovered slot index, clamping out-of-bounds indices to `None`.
    pub fn set_hover(&mut self, idx: Option<usize>) {
        self.hovered_btn = idx.filter(|&i| i < self.hover_t.len());
        if self.reduced_motion {
            self.snap_all_to_targets();
        }
    }

    /// Updates the currently pressed slot index, clamping out-of-bounds indices to `None`.
    pub fn set_pressed(&mut self, idx: Option<usize>) {
        self.pressed_btn = idx.filter(|&i| i < self.press_t.len());
        if self.reduced_motion {
            self.snap_all_to_targets();
        }
    }

    /// Sets the active tool and slides the pill toward its horizontal slot position.
    pub fn set_active_tool(
        &mut self,
        slots: &[ToolbarSlot],
        tool: ToolKind,
        dpi: u32,
        cfg_scale: f32,
    ) {
        if let Some(idx) = tool_slot_index(slots, tool) {
            let next_x = slot_left_px(idx, dpi, cfg_scale);
            // Snap X immediately if pill was completely faded out (returning from non-toolbar tool like Line/Ellipse/Spotlight).
            if self.active_pill_idx.is_none() && self.active_pill_alpha <= ANIM_SETTLE_EPS {
                self.active_pill_x = next_x;
                self.active_pill_vel = 0.0;
            }
            self.active_pill_idx = Some(idx);
            self.target_pill_x = next_x;
            self.target_pill_alpha = 1.0;
        } else {
            self.active_pill_idx = None;
            self.target_pill_alpha = 0.0;
        }
        if self.reduced_motion {
            self.snap_all_to_targets();
        }
    }

    /// Sets the active tool using the horizontal coordinates from `layout`.
    pub fn set_active_tool_with_layout(
        &mut self,
        slots: &[ToolbarSlot],
        tool: ToolKind,
        layout: ResponsiveToolbarLayout,
    ) {
        if let Some(idx) = tool_slot_index(slots, tool) {
            let next_x = slot_left_px_layout(idx, layout);
            if self.active_pill_idx.is_none() && self.active_pill_alpha <= ANIM_SETTLE_EPS {
                self.active_pill_x = next_x;
                self.active_pill_vel = 0.0;
            }
            self.active_pill_idx = Some(idx);
            self.target_pill_x = next_x;
            self.target_pill_alpha = 1.0;
        } else {
            self.active_pill_idx = None;
            self.target_pill_alpha = 0.0;
        }
        if self.reduced_motion {
            self.snap_all_to_targets();
        }
    }

    /// Synchronizes slot buffers and pill coordinates for a horizontal responsive layout.
    pub fn sync_layout_responsive(
        &mut self,
        slots: &[ToolbarSlot],
        layout: ResponsiveToolbarLayout,
    ) {
        self.sync_layout_oriented(slots, layout, ToolbarOrientation::Horizontal);
    }

    /// Sets the active tool and slides the spring pill along `Horizontal` or `Vertical` layout axis.
    pub fn set_active_tool_oriented(
        &mut self,
        slots: &[ToolbarSlot],
        tool: ToolKind,
        layout: ResponsiveToolbarLayout,
        orientation: ToolbarOrientation,
    ) {
        if let Some(idx) = tool_slot_index(slots, tool) {
            let (l, t, _, _) = slot_rect_px_oriented(idx, layout, orientation);
            let next_pos = match orientation {
                ToolbarOrientation::Horizontal => l,
                ToolbarOrientation::Vertical => t,
            };
            if self.active_pill_idx.is_none() && self.active_pill_alpha <= ANIM_SETTLE_EPS {
                self.active_pill_x = next_pos;
                self.active_pill_vel = 0.0;
            }
            self.active_pill_idx = Some(idx);
            self.target_pill_x = next_pos;
            self.target_pill_alpha = 1.0;
        } else {
            self.active_pill_idx = None;
            self.target_pill_alpha = 0.0;
        }
        if self.reduced_motion {
            self.snap_all_to_targets();
        }
    }

    /// Synchronizes slot arrays and active-pill target coordinate under `orientation`.
    pub fn sync_layout_oriented(
        &mut self,
        slots: &[ToolbarSlot],
        layout: ResponsiveToolbarLayout,
        orientation: ToolbarOrientation,
    ) {
        let count = slots.len().max(1);
        self.hover_t.resize(count, 0.0);
        self.press_t.resize(count, 0.0);
        self.hovered_btn = self.hovered_btn.filter(|&i| i < count);
        self.pressed_btn = self.pressed_btn.filter(|&i| i < count);
        if let Some(idx) = self.active_pill_idx.filter(|&i| i < count) {
            let (l, t, _, _) = slot_rect_px_oriented(idx, layout, orientation);
            let next_pos = match orientation {
                ToolbarOrientation::Horizontal => l,
                ToolbarOrientation::Vertical => t,
            };
            self.target_pill_x = next_pos;
            self.active_pill_x = next_pos;
            self.active_pill_vel = 0.0;
        } else if self.active_pill_idx.is_some() {
            self.active_pill_idx = None;
            self.active_pill_alpha = 0.0;
            self.target_pill_alpha = 0.0;
            self.active_pill_vel = 0.0;
        }
        if self.reduced_motion {
            self.snap_all_to_targets();
        }
    }

    /// Resets hover/press state and snaps the active pill for a newly rebuilt slot list and orientation.
    pub fn reset_for_slots_oriented(
        &mut self,
        slots: &[ToolbarSlot],
        active_tool: ToolKind,
        layout: ResponsiveToolbarLayout,
        orientation: ToolbarOrientation,
    ) {
        let count = slots.len().max(1);
        self.hovered_btn = None;
        self.pressed_btn = None;
        self.hover_t.clear();
        self.hover_t.resize(count, 0.0);
        self.press_t.clear();
        self.press_t.resize(count, 0.0);
        self.active_pill_idx = tool_slot_index(slots, active_tool);
        if let Some(idx) = self.active_pill_idx {
            let (l, t, _, _) = slot_rect_px_oriented(idx, layout, orientation);
            let pos = match orientation {
                ToolbarOrientation::Horizontal => l,
                ToolbarOrientation::Vertical => t,
            };
            self.active_pill_x = pos;
            self.target_pill_x = pos;
            self.active_pill_alpha = 1.0;
            self.target_pill_alpha = 1.0;
        } else {
            self.active_pill_alpha = 0.0;
            self.target_pill_alpha = 0.0;
        }
        self.active_pill_vel = 0.0;
    }

    /// Resizes slot buffers and snaps the active pill for a changed slot count or scale.
    pub fn sync_layout(&mut self, slots: &[ToolbarSlot], dpi: u32, cfg_scale: f32) {
        let count = slots.len().max(1);
        self.hover_t.resize(count, 0.0);
        self.press_t.resize(count, 0.0);
        self.hovered_btn = self.hovered_btn.filter(|&i| i < count);
        self.pressed_btn = self.pressed_btn.filter(|&i| i < count);
        if let Some(idx) = self.active_pill_idx.filter(|&i| i < count) {
            let next_x = slot_left_px(idx, dpi, cfg_scale);
            self.target_pill_x = next_x;
            self.active_pill_x = next_x;
            self.active_pill_vel = 0.0;
        } else if self.active_pill_idx.is_some() {
            self.active_pill_idx = None;
            self.active_pill_alpha = 0.0;
            self.target_pill_alpha = 0.0;
            self.active_pill_vel = 0.0;
        }
    }

    /// Resets hover/press state and snaps the active pill for a new horizontal slot list.
    pub fn reset_for_slots(
        &mut self,
        slots: &[ToolbarSlot],
        active_tool: ToolKind,
        dpi: u32,
        cfg_scale: f32,
    ) {
        let count = slots.len().max(1);
        self.hovered_btn = None;
        self.pressed_btn = None;
        self.hover_t.clear();
        self.hover_t.resize(count, 0.0);
        self.press_t.clear();
        self.press_t.resize(count, 0.0);
        self.active_pill_idx = tool_slot_index(slots, active_tool);
        if let Some(idx) = self.active_pill_idx {
            let x = slot_left_px(idx, dpi, cfg_scale);
            self.active_pill_x = x;
            self.target_pill_x = x;
            self.active_pill_alpha = 1.0;
            self.target_pill_alpha = 1.0;
        } else {
            self.active_pill_alpha = 0.0;
            self.target_pill_alpha = 0.0;
        }
        self.active_pill_vel = 0.0;
    }

    /// Returns `true` when any hover, press, or pill value has not yet settled to its target.
    pub fn is_animating(&self) -> bool {
        for i in 0..self.hover_t.len() {
            let h_target = if self.hovered_btn == Some(i) {
                1.0
            } else {
                0.0
            };
            if (self.hover_t[i] - h_target).abs() > ANIM_SETTLE_EPS {
                return true;
            }
            let p_target = if self.pressed_btn == Some(i) {
                1.0
            } else {
                0.0
            };
            if (self.press_t[i] - p_target).abs() > ANIM_SETTLE_EPS {
                return true;
            }
        }
        (self.active_pill_x - self.target_pill_x).abs() > ANIM_SETTLE_EPS
            || self.active_pill_vel.abs() > ANIM_SETTLE_EPS
            || (self.active_pill_alpha - self.target_pill_alpha).abs() > ANIM_SETTLE_EPS
    }

    /// Advances active animations by `dt_sec`; returns `true` if any state changed.
    pub fn step(&mut self, dt_sec: f32) -> bool {
        if !dt_sec.is_finite() || dt_sec <= 0.0 {
            return false;
        }
        if self.reduced_motion {
            if self.is_animating() {
                self.snap_all_to_targets();
                return true;
            }
            return false;
        }
        if !self.is_animating() {
            return false;
        }
        let dt = dt_sec.clamp(0.0, 0.1);

        let mut changed = false;

        for i in 0..self.hover_t.len() {
            let h_target = if self.hovered_btn == Some(i) {
                1.0
            } else {
                0.0
            };
            if (self.hover_t[i] - h_target).abs() > ANIM_SETTLE_EPS {
                let rate = if h_target > self.hover_t[i] {
                    18.0
                } else {
                    12.0
                };
                let k = 1.0 - (-rate * dt).exp();
                self.hover_t[i] += (h_target - self.hover_t[i]) * k;
                if (self.hover_t[i] - h_target).abs() <= ANIM_SETTLE_EPS {
                    self.hover_t[i] = h_target;
                }
                changed = true;
            } else if self.hover_t[i] != h_target {
                self.hover_t[i] = h_target;
                changed = true;
            }

            let p_target = if self.pressed_btn == Some(i) {
                1.0
            } else {
                0.0
            };
            if (self.press_t[i] - p_target).abs() > ANIM_SETTLE_EPS {
                let rate = if p_target > self.press_t[i] {
                    28.0
                } else {
                    20.0
                };
                let k = 1.0 - (-rate * dt).exp();
                self.press_t[i] += (p_target - self.press_t[i]) * k;
                if (self.press_t[i] - p_target).abs() <= ANIM_SETTLE_EPS {
                    self.press_t[i] = p_target;
                }
                changed = true;
            } else if self.press_t[i] != p_target {
                self.press_t[i] = p_target;
                changed = true;
            }
        }

        // Critically damped spring for sliding active cobalt pill (zero overshoot from rest).
        if (self.active_pill_x - self.target_pill_x).abs() > ANIM_SETTLE_EPS
            || self.active_pill_vel.abs() > ANIM_SETTLE_EPS
        {
            const OMEGA: f32 = 22.0;
            let x = self.active_pill_x - self.target_pill_x;
            let v = self.active_pill_vel;
            let exp_term = (-OMEGA * dt).exp();
            let new_x = (x + (v + OMEGA * x) * dt) * exp_term;
            let new_v = (v - (v + OMEGA * x) * OMEGA * dt) * exp_term;
            self.active_pill_x = self.target_pill_x + new_x;
            self.active_pill_vel = new_v;

            if (self.active_pill_x - self.target_pill_x).abs() <= ANIM_SETTLE_EPS
                && self.active_pill_vel.abs() <= ANIM_SETTLE_EPS
            {
                self.active_pill_x = self.target_pill_x;
                self.active_pill_vel = 0.0;
            }
            changed = true;
        }

        if (self.active_pill_alpha - self.target_pill_alpha).abs() > ANIM_SETTLE_EPS {
            let k = 1.0 - (-18.0 * dt).exp();
            self.active_pill_alpha += (self.target_pill_alpha - self.active_pill_alpha) * k;
            if (self.active_pill_alpha - self.target_pill_alpha).abs() <= ANIM_SETTLE_EPS {
                self.active_pill_alpha = self.target_pill_alpha;
            }
            changed = true;
        } else if self.active_pill_alpha != self.target_pill_alpha {
            self.active_pill_alpha = self.target_pill_alpha;
            changed = true;
        }

        changed
    }
}

/// Linearly interpolates between two RGBA colors, clamping `t` to `[0.0, 1.0]`.
pub fn lerp_color(a: ColorRgba, b: ColorRgba, t: f32) -> ColorRgba {
    let t = t.clamp(0.0, 1.0);
    let mix = |ca: u8, cb: u8| -> u8 {
        (f32::from(ca) + (f32::from(cb) - f32::from(ca)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    ColorRgba::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), mix(a.a, b.a))
}

/// Visible highlighter swatch color for toolbar chrome.
///
/// On the Light palette, bright ink colors (`perceived_luma > 160`, canonical shared threshold)
/// are lerped 28% toward `fg_bright` so the swatch stays legible on light chrome; darker colors
/// and Dark/HighContrast palettes keep the raw active color.
#[inline]
pub fn highlighter_swatch_color(
    active_color: ColorRgba,
    fg_bright: ColorRgba,
    theme: ResolvedTheme,
) -> ColorRgba {
    if theme == ResolvedTheme::Light && is_bright_color(active_color) {
        lerp_color(active_color, fg_bright, 0.28)
    } else {
        active_color
    }
}

/// Computes the combined DPI and user-configured toolbar scale factor (clamped to `[0.6, 2.5]`).
#[inline]
pub fn effective_scale(dpi: u32, cfg_scale: f32) -> f32 {
    let scale = if cfg_scale.is_finite() {
        cfg_scale.clamp(0.6, 2.5)
    } else {
        1.0
    };
    (dpi.max(96) as f32 / 96.0) * scale
}

/// Converts a DIP measurement to rounded physical pixels (minimum `1`) using DPI and user scale.
#[inline]
pub fn scale_px_with(dip: i32, dpi: u32, cfg_scale: f32) -> i32 {
    ((dip as f32) * effective_scale(dpi, cfg_scale))
        .round()
        .max(1.0) as i32
}

/// Returns `(grip_w, btn_w, btn_h, total_w)` in physical pixels for `slot_count`, `dpi`, and `cfg_scale`.
#[inline]
pub fn toolbar_dimensions_for_scale(
    slot_count: usize,
    dpi: u32,
    cfg_scale: f32,
) -> (i32, i32, i32, i32) {
    let grip_w = scale_px_with(BASE_GRIP_W, dpi, cfg_scale);
    let btn_w = scale_px_with(BASE_BTN_W, dpi, cfg_scale);
    let btn_h = scale_px_with(BASE_BTN_H, dpi, cfg_scale);
    let action_count = slot_count.saturating_sub(1) as i32;
    let total_w = grip_w + action_count * btn_w;
    (grip_w, btn_w, btn_h, total_w)
}

/// Returns `(grip_w, btn_w, btn_h, total_w)` in physical pixels at default user scale (`1.0`).
#[inline]
pub fn toolbar_dimensions_for(slot_count: usize, dpi: u32) -> (i32, i32, i32, i32) {
    toolbar_dimensions_for_scale(slot_count, dpi, 1.0)
}

/// Returns the left physical-pixel X offset for slot `idx`.
#[inline]
pub fn slot_left_px(idx: usize, dpi: u32, cfg_scale: f32) -> f32 {
    let grip_w = scale_px_with(BASE_GRIP_W, dpi, cfg_scale);
    let btn_w = scale_px_with(BASE_BTN_W, dpi, cfg_scale);
    if idx == 0 {
        0.0
    } else {
        (grip_w + (idx as i32 - 1) * btn_w) as f32
    }
}

/// Returns `(left, right)` physical-pixel bounds for slot `idx`.
#[inline]
pub fn slot_bounds_px(idx: usize, grip_w: i32, btn_w: i32) -> (f32, f32) {
    if idx == 0 {
        (0.0, grip_w as f32)
    } else {
        let left = (grip_w + (idx as i32 - 1) * btn_w) as f32;
        (left, left + btn_w as f32)
    }
}

/// Work-area-aware responsive toolbar dimensions & ergonomic ultrawide insets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResponsiveToolbarLayout {
    /// Final scale factor after clamping to the monitor work area.
    pub effective_scale: f32,
    /// Scaled grip thickness in physical pixels.
    pub grip_w: i32,
    /// Scaled button width in physical pixels.
    pub btn_w: i32,
    /// Scaled button height in physical pixels.
    pub btn_h: i32,
    /// Total toolbar width in physical pixels.
    pub total_w: i32,
    /// Total toolbar height in physical pixels.
    pub total_h: i32,
    /// Horizontal edge margin (widened on ultrawide monitors).
    pub margin_x: i32,
    /// Vertical edge margin in physical pixels.
    pub margin_y: i32,
}

/// Computes toolbar dimensions clamped to `work_w × work_h` and comfort-banded on ultrawide displays.
pub fn compute_responsive_toolbar_layout(
    slot_count: usize,
    dpi: u32,
    cfg_scale: f32,
    work_w: u32,
    work_h: u32,
) -> ResponsiveToolbarLayout {
    compute_responsive_toolbar_layout_oriented(
        slot_count,
        dpi,
        cfg_scale,
        work_w,
        work_h,
        ToolbarOrientation::Horizontal,
    )
}

/// Orientation-aware responsive toolbar dimensions clamped cleanly to `work_w × work_h`.
pub fn compute_responsive_toolbar_layout_oriented(
    slot_count: usize,
    dpi: u32,
    cfg_scale: f32,
    work_w: u32,
    work_h: u32,
    orientation: ToolbarOrientation,
) -> ResponsiveToolbarLayout {
    let pw = work_w.max(64).min(i32::MAX as u32) as i32;
    let ph = work_h.max(64).min(i32::MAX as u32) as i32;
    let base_scale = effective_scale(dpi, cfg_scale);
    let dpi_scale = dpi.max(96) as f32 / 96.0;

    let (mut grip_w, mut btn_w, mut btn_h, _) =
        toolbar_dimensions_for_scale(slot_count, dpi, cfg_scale);
    let action_count = slot_count.saturating_sub(1) as i32;

    let (eff_scale, total_w, total_h) = match orientation {
        ToolbarOrientation::Horizontal => {
            let max_tb_w = pw.saturating_sub(16).max(32);
            let mut total_w = grip_w + action_count * btn_w;
            let eff = if total_w > max_tb_w && action_count > 0 {
                let fit = (max_tb_w as f32 / total_w as f32).clamp(0.25, 1.0);
                grip_w = ((grip_w as f32) * fit).round().max(8.0) as i32;
                btn_w = ((btn_w as f32) * fit).floor().max(12.0) as i32;
                btn_h = ((btn_h as f32) * fit).round().max(18.0) as i32;
                total_w = grip_w + action_count * btn_w;
                while total_w > max_tb_w && btn_w > 8 {
                    btn_w -= 1;
                    total_w = grip_w + action_count * btn_w;
                }
                base_scale * fit
            } else {
                base_scale
            };
            let max_tb_h = ph.saturating_sub(16).max(20);
            if btn_h > max_tb_h {
                btn_h = max_tb_h;
            }
            (eff, total_w, btn_h)
        }
        ToolbarOrientation::Vertical => {
            let max_tb_h = ph.saturating_sub(16).max(32);
            // Vertical grip bar height reuses scaled grip thickness, action buttons stack vertically.
            let mut grip_h = grip_w;
            let mut cell_h = btn_h;
            let mut cell_w = btn_w.max(btn_h);
            let mut total_h = grip_h + action_count * cell_h;
            let eff = if total_h > max_tb_h && action_count > 0 {
                let fit = (max_tb_h as f32 / total_h as f32).clamp(0.25, 1.0);
                grip_h = ((grip_h as f32) * fit).round().max(8.0) as i32;
                cell_h = ((cell_h as f32) * fit).floor().max(12.0) as i32;
                cell_w = ((cell_w as f32) * fit).round().max(18.0) as i32;
                total_h = grip_h + action_count * cell_h;
                while total_h > max_tb_h && cell_h > 8 {
                    cell_h -= 1;
                    total_h = grip_h + action_count * cell_h;
                }
                base_scale * fit
            } else {
                base_scale
            };
            let max_tb_w = pw.saturating_sub(16).max(20);
            if cell_w > max_tb_w {
                cell_w = max_tb_w;
            }
            grip_w = grip_h;
            btn_w = cell_w;
            btn_h = cell_h;
            (eff, btn_w, total_h)
        }
    };

    let base_margin_x = (24.0 * dpi_scale).round() as i32;
    let base_margin_y = (24.0 * dpi_scale).round() as i32;
    let comfort_band_w = (2160.0 * dpi_scale).round() as i32;
    let margin_x = if pw >= 2560 && pw > comfort_band_w + 160 {
        let inset = (pw - comfort_band_w) / 2;
        let max_safe_inset = ((pw - total_w) / 2).max(base_margin_x);
        inset.max(base_margin_x).min(max_safe_inset)
    } else {
        base_margin_x.min((pw - total_w).max(0))
    };

    ResponsiveToolbarLayout {
        effective_scale: eff_scale,
        grip_w,
        btn_w,
        btn_h,
        total_w,
        total_h,
        margin_x,
        margin_y: base_margin_y,
    }
}

/// Returns `(left, top, right, bottom)` in toolbar-local physical pixels for `idx` under `orientation`.
#[inline]
pub fn slot_rect_px_oriented(
    idx: usize,
    layout: ResponsiveToolbarLayout,
    orientation: ToolbarOrientation,
) -> (f32, f32, f32, f32) {
    match orientation {
        ToolbarOrientation::Horizontal => {
            let (l, r) = slot_bounds_px_layout(idx, layout);
            (l, 0.0, r, layout.btn_h as f32)
        }
        ToolbarOrientation::Vertical => {
            if idx == 0 {
                (0.0, 0.0, layout.total_w as f32, layout.grip_w as f32)
            } else {
                let top = (layout.grip_w + (idx as i32 - 1) * layout.btn_h) as f32;
                (0.0, top, layout.total_w as f32, top + layout.btn_h as f32)
            }
        }
    }
}

/// Hit-tests `(x, y)` in toolbar-local pixels against `slot_count` slots under `orientation`.
pub fn hit_test_slot_index_oriented(
    x: i32,
    y: i32,
    slot_count: usize,
    layout: ResponsiveToolbarLayout,
    orientation: ToolbarOrientation,
) -> usize {
    if slot_count <= 1 {
        return 0;
    }
    match orientation {
        ToolbarOrientation::Horizontal => hit_test_slot_index_layout(x, slot_count, layout),
        ToolbarOrientation::Vertical => {
            if y < layout.grip_w {
                0
            } else {
                let action_count = (slot_count - 1) as i32;
                1 + ((y - layout.grip_w) / layout.btn_h.max(1)).clamp(0, action_count - 1) as usize
            }
        }
    }
}

/// Returns the left physical-pixel X offset for slot `idx` under `layout`.
#[inline]
pub fn slot_left_px_layout(idx: usize, layout: ResponsiveToolbarLayout) -> f32 {
    if idx == 0 {
        0.0
    } else {
        (layout.grip_w + (idx as i32 - 1) * layout.btn_w) as f32
    }
}

/// Returns `(left, right)` physical-pixel bounds for slot `idx` under `layout`.
#[inline]
pub fn slot_bounds_px_layout(idx: usize, layout: ResponsiveToolbarLayout) -> (f32, f32) {
    slot_bounds_px(idx, layout.grip_w, layout.btn_w)
}

/// Hit-tests horizontal coordinate `x` in toolbar-local pixels under `layout`.
pub fn hit_test_slot_index_layout(
    x: i32,
    slot_count: usize,
    layout: ResponsiveToolbarLayout,
) -> usize {
    if slot_count <= 1 {
        return 0;
    }
    if x < layout.grip_w {
        0
    } else {
        let action_count = (slot_count - 1) as i32;
        1 + ((x - layout.grip_w) / layout.btn_w.max(1)).clamp(0, action_count - 1) as usize
    }
}

/// Computes toolbar `(x, y)` inside `work_rect` honoring `ResponsiveToolbarLayout` ultrawide insets.
pub fn compute_toolbar_origin_responsive(
    work_x: i32,
    work_y: i32,
    work_w: u32,
    work_h: u32,
    pos: ToolbarPosition,
    layout: ResponsiveToolbarLayout,
) -> (i32, i32) {
    let pw = work_w.max(1).min(i32::MAX as u32) as i32;
    let ph = work_h.max(1).min(i32::MAX as u32) as i32;
    let w = layout.total_w.max(1).min(pw.saturating_sub(16).max(1));
    let h = layout.total_h.max(1).min(ph.saturating_sub(16).max(1));
    let mx = layout.margin_x.min((pw - w).max(0));
    let my = layout.margin_y.min((ph - h).max(0));

    let (dx, dy) = match pos {
        ToolbarPosition::TopLeft => (mx, my),
        ToolbarPosition::TopCenter => (((pw - w) / 2).max(0), my),
        ToolbarPosition::TopRight => ((pw - w - mx).max(0), my),
        ToolbarPosition::BottomLeft => (mx, (ph - h - my).max(0)),
        ToolbarPosition::BottomCenter => (((pw - w) / 2).max(0), (ph - h - my).max(0)),
        ToolbarPosition::BottomRight => ((pw - w - mx).max(0), (ph - h - my).max(0)),
        ToolbarPosition::Custom { x_norm, y_norm } => {
            let xn = if x_norm.is_finite() {
                x_norm.clamp(0.0, 1.0)
            } else {
                0.5
            };
            let yn = if y_norm.is_finite() {
                y_norm.clamp(0.0, 1.0)
            } else {
                0.9
            };
            (
                ((xn * pw as f32).round() as i32).min((pw - w).max(0)),
                ((yn * ph as f32).round() as i32).min((ph - h).max(0)),
            )
        }
    };
    (work_x.saturating_add(dx), work_y.saturating_add(dy))
}

/// Computes pixel-exact toolbar `(x, y)` inside an arbitrary work rectangle `(work_x, work_y, work_w, work_h)`.
#[allow(clippy::too_many_arguments)]
pub fn compute_toolbar_origin_in_rect(
    work_x: i32,
    work_y: i32,
    work_w: u32,
    work_h: u32,
    dpi_scale: f32,
    pos: ToolbarPosition,
    tb_w: i32,
    tb_h: i32,
) -> (i32, i32) {
    let pw = work_w.max(1).min(i32::MAX as u32) as i32;
    let ph = work_h.max(1).min(i32::MAX as u32) as i32;
    let w = tb_w.max(1).min(pw.saturating_sub(16).max(1));
    let h = tb_h.max(1).min(ph.saturating_sub(16).max(1));
    let scale = if dpi_scale.is_finite() {
        dpi_scale.clamp(0.25, 8.0)
    } else {
        1.0
    };
    let margin = (24.0 * scale).round() as i32;

    let (dx, dy) = match pos {
        ToolbarPosition::TopLeft => (margin.min((pw - w).max(0)), margin.min((ph - h).max(0))),
        ToolbarPosition::TopCenter => (((pw - w) / 2).max(0), margin.min((ph - h).max(0))),
        ToolbarPosition::TopRight => ((pw - w - margin).max(0), margin.min((ph - h).max(0))),
        ToolbarPosition::BottomLeft => (margin.min((pw - w).max(0)), (ph - h - margin).max(0)),
        ToolbarPosition::BottomCenter => (((pw - w) / 2).max(0), (ph - h - margin).max(0)),
        ToolbarPosition::BottomRight => ((pw - w - margin).max(0), (ph - h - margin).max(0)),
        ToolbarPosition::Custom { x_norm, y_norm } => {
            let xn = if x_norm.is_finite() {
                x_norm.clamp(0.0, 1.0)
            } else {
                0.5
            };
            let yn = if y_norm.is_finite() {
                y_norm.clamp(0.0, 1.0)
            } else {
                0.9
            };
            (
                ((xn * pw as f32).round() as i32).min((pw - w).max(0)),
                ((yn * ph as f32).round() as i32).min((ph - h).max(0)),
            )
        }
    };
    (work_x.saturating_add(dx), work_y.saturating_add(dy))
}

/// Computes pixel-exact toolbar `(x, y)` inside `monitor` for explicit toolbar pixel dimensions `(tb_w, tb_h)`.
pub fn compute_toolbar_origin_for_dims(
    monitor: MonitorRect,
    pos: ToolbarPosition,
    tb_w: i32,
    tb_h: i32,
) -> (i32, i32) {
    compute_toolbar_origin_in_rect(
        monitor.phys_x,
        monitor.phys_y,
        monitor.physical_width(),
        monitor.physical_height(),
        monitor.dpi_scale,
        pos,
        tb_w,
        tb_h,
    )
}

/// Maps a `ToolbarItem` to its corresponding `Action` when a hotkey binding exists conceptually.
fn toolbar_item_action(item: ToolbarItem) -> Option<Action> {
    match item {
        ToolbarItem::Pen => Some(Action::SelectTool(ToolKind::Pen)),
        ToolbarItem::Highlighter => Some(Action::SelectTool(ToolKind::Highlighter)),
        ToolbarItem::Eraser => Some(Action::SelectTool(ToolKind::EraserStroke)),
        ToolbarItem::Arrow => Some(Action::SelectTool(ToolKind::Arrow)),
        ToolbarItem::Rect => Some(Action::SelectTool(ToolKind::Rect)),
        ToolbarItem::Ellipse => Some(Action::SelectTool(ToolKind::Ellipse)),
        ToolbarItem::Line => Some(Action::SelectTool(ToolKind::Line)),
        ToolbarItem::Text => Some(Action::SelectTool(ToolKind::TextBlock)),
        ToolbarItem::StepBadge => Some(Action::SelectTool(ToolKind::StepBadge)),
        ToolbarItem::Laser => Some(Action::SelectTool(ToolKind::Laser)),
        ToolbarItem::Spotlight => Some(Action::SelectTool(ToolKind::Spotlight)),
        ToolbarItem::Redact => Some(Action::SelectTool(ToolKind::Redact)),
        ToolbarItem::Loupe => Some(Action::ToggleLoupe),
        ToolbarItem::Timer => Some(Action::ToggleTimer),
        ToolbarItem::Rainbow => Some(Action::ToggleRainbowInk),
        ToolbarItem::CursorHalo => Some(Action::ToggleCursorHighlight),
        ToolbarItem::Camera => Some(Action::ToggleCameraBubble),
        ToolbarItem::BoardMode
        | ToolbarItem::GridStyle
        | ToolbarItem::Settings
        | ToolbarItem::HideOrQuit => None,
        ToolbarItem::ToggleFill => Some(Action::ToggleShapeFilled),
        ToolbarItem::StrokeStyle => Some(Action::CycleStrokeStyle),
        ToolbarItem::FreezeZoom => Some(Action::ToggleFreezeZoom),
        ToolbarItem::ColorCycle => Some(Action::CycleColor),
        ToolbarItem::DecreaseWidth => Some(Action::DecreaseWidth),
        ToolbarItem::IncreaseWidth => Some(Action::IncreaseWidth),
        ToolbarItem::WidthCycle => None,
        ToolbarItem::Undo => Some(Action::Undo),
        ToolbarItem::Redo => Some(Action::Redo),
        ToolbarItem::ClearBoard => Some(Action::ClearBoard),
        ToolbarItem::PrevPage => Some(Action::PrevPage),
        ToolbarItem::NextPage => Some(Action::NextPage),
        ToolbarItem::StealthCapture => Some(Action::ToggleToolbarCaptureVisibility),
        ToolbarItem::ClickThrough => Some(Action::ToggleClickThrough),
    }
}

/// Returns a concise human-readable tooltip label for any `ToolbarSlot`, dynamically reflecting `hotkeys` and `locale`.
pub fn button_tooltip_for_slot_localized(
    slot: ToolbarSlot,
    compact: bool,
    hotkeys: Option<&HotkeyProfile>,
    locale: Locale,
) -> String {
    match slot {
        ToolbarSlot::Grip => tr(locale, UiKey::ToolbarGripTooltip).to_owned(),
        ToolbarSlot::ToggleCompact => {
            if compact {
                tr(locale, UiKey::ToolbarExpandTooltip).to_owned()
            } else {
                tr(locale, UiKey::ToolbarCollapseTooltip).to_owned()
            }
        }
        ToolbarSlot::Item(item) => {
            let key = match item {
                ToolbarItem::Pen => UiKey::ToolPen,
                ToolbarItem::Highlighter => UiKey::ToolHighlighter,
                ToolbarItem::Eraser => UiKey::ToolEraser,
                ToolbarItem::Arrow => UiKey::ToolArrow,
                ToolbarItem::Rect => UiKey::ToolRectangle,
                ToolbarItem::Ellipse => UiKey::ToolEllipse,
                ToolbarItem::Line => UiKey::ToolLine,
                ToolbarItem::Text => UiKey::ToolTextBlock,
                ToolbarItem::StepBadge => UiKey::ToolStepBadge,
                ToolbarItem::Laser => UiKey::ToolLaserPointer,
                ToolbarItem::Spotlight => UiKey::ToolSpotlight,
                ToolbarItem::Redact => UiKey::ToolRedact,
                ToolbarItem::Loupe => UiKey::ToolLoupe,
                ToolbarItem::Timer => UiKey::ToolTimer,
                ToolbarItem::Rainbow => UiKey::ToolRainbowInk,
                ToolbarItem::CursorHalo => UiKey::ToolCursorHalo,
                ToolbarItem::Camera => UiKey::ToolFloatingCamera,
                ToolbarItem::BoardMode => UiKey::ToolBoardMode,
                ToolbarItem::GridStyle => UiKey::ToolCycleGrid,
                ToolbarItem::FreezeZoom => UiKey::ToolFreezeZoom,
                ToolbarItem::ColorCycle => UiKey::ToolCycleColor,
                ToolbarItem::DecreaseWidth => UiKey::ToolDecreaseWidth,
                ToolbarItem::IncreaseWidth => UiKey::ToolIncreaseWidth,
                ToolbarItem::WidthCycle => UiKey::ToolCycleWidth,
                ToolbarItem::Undo => UiKey::ToolUndo,
                ToolbarItem::Redo => UiKey::ToolRedo,
                ToolbarItem::ClearBoard => UiKey::ToolClearBoard,
                ToolbarItem::PrevPage => UiKey::ToolPrevPage,
                ToolbarItem::NextPage => UiKey::ToolNextPage,
                ToolbarItem::StealthCapture => UiKey::ToolHideFromCapture,
                ToolbarItem::ClickThrough => UiKey::ToolClickThrough,
                ToolbarItem::ToggleFill => UiKey::ToolToggleFill,
                ToolbarItem::StrokeStyle => UiKey::ToolStrokeStyle,
                ToolbarItem::Settings => UiKey::ToolSettings,
                ToolbarItem::HideOrQuit => UiKey::ToolHideOrQuit,
            };
            let base = tr(locale, key);
            let shortcut = toolbar_item_action(item).and_then(|action| {
                hotkeys.and_then(|hp| hp.binding_label(action)).or_else(|| {
                    HotkeyProfile::default_for(KeyboardLayout::UsAnsi).binding_label(action)
                })
            });
            match shortcut {
                Some(label) => format!("{base} ({label})"),
                None => base.to_owned(),
            }
        }
    }
}

/// Returns a concise English tooltip label for any `ToolbarSlot`, dynamically reflecting `hotkeys`.
pub fn button_tooltip_for_slot(
    slot: ToolbarSlot,
    compact: bool,
    hotkeys: Option<&HotkeyProfile>,
) -> String {
    button_tooltip_for_slot_localized(slot, compact, hotkeys, Locale::En)
}

/// Hit-tests horizontal coordinate `x` in toolbar-local pixels using DPI and user scale.
pub fn hit_test_slot_index(x: i32, slot_count: usize, dpi: u32, cfg_scale: f32) -> usize {
    if slot_count <= 1 {
        return 0;
    }
    let (grip_w, btn_w, _, _) = toolbar_dimensions_for_scale(slot_count, dpi, cfg_scale);
    if x < grip_w {
        0
    } else {
        let action_count = (slot_count - 1) as i32;
        1 + ((x - grip_w) / btn_w).clamp(0, action_count - 1) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotkeys::{HotkeyBinding, KeyCode, Modifiers};
    use crate::model::MonitorId;

    #[test]
    fn slots_dividers_dimensions_and_hit_testing() {
        let cfg = ToolbarConfig::default();
        let slots = build_slots(&cfg);
        assert_eq!(slots.first(), Some(&ToolbarSlot::Grip));
        assert_eq!(slots.last(), Some(&ToolbarSlot::ToggleCompact));
        assert!(is_divider_before(&slots, 1));
        assert!(is_divider_before(&slots, slots.len() - 1));
        assert!(!is_divider_before(&slots, 0));

        assert_eq!(
            slots.get(1),
            Some(&ToolbarSlot::Item(ToolbarItem::ClickThrough))
        );
        assert!(is_tool_slot(ToolbarSlot::Item(ToolbarItem::Pen)));
        assert!(!is_tool_slot(ToolbarSlot::Item(ToolbarItem::Undo)));
        assert_eq!(tool_slot_index(&slots, ToolKind::Pen), Some(2));

        let (grip_w, btn_w, btn_h, total_w) = toolbar_dimensions_for_scale(slots.len(), 96, 1.0);
        assert_eq!(grip_w, BASE_GRIP_W);
        assert_eq!(btn_w, BASE_BTN_W);
        assert_eq!(btn_h, BASE_BTN_H);
        assert_eq!(total_w, grip_w + (slots.len() as i32 - 1) * btn_w);

        assert_eq!(hit_test_slot_index(0, slots.len(), 96, 1.0), 0);
        assert_eq!(hit_test_slot_index(grip_w, slots.len(), 96, 1.0), 1);
        assert_eq!(
            hit_test_slot_index(total_w + 50, slots.len(), 96, 1.0),
            slots.len() - 1
        );
    }

    #[test]
    fn anim_state_transitions_and_lerp_color() {
        let mut cfg = ToolbarConfig {
            compact: false,
            ..Default::default()
        };
        cfg.full_items.retain(|&item| item != ToolbarItem::Line);
        let slots = build_slots(&cfg);
        let mut anim = ToolbarAnimState::new(&slots, ToolKind::Pen, 96, 1.0);
        assert!(!anim.is_animating());

        anim.set_hover(Some(2));
        anim.set_active_tool(&slots, ToolKind::EraserStroke, 96, 1.0);
        assert!(anim.is_animating());

        for _ in 0..120 {
            anim.step(1.0 / 60.0);
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.hover_t[2], 1.0);
        assert!((anim.active_pill_x - anim.target_pill_x).abs() <= ANIM_SETTLE_EPS);

        // Moving to a non-toolbar tool fades out pill alpha cleanly
        anim.set_active_tool(&slots, ToolKind::Line, 96, 1.0);
        for _ in 0..120 {
            anim.step(1.0 / 60.0);
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.active_pill_alpha, 0.0);

        assert_eq!(
            lerp_color(
                ColorRgba::new(0, 0, 0, 255),
                ColorRgba::new(200, 100, 50, 255),
                0.5
            ),
            ColorRgba::new(100, 50, 25, 255)
        );
    }

    #[test]
    fn toolbar_origin_and_work_rect_clamping() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let (x, y) = compute_toolbar_origin_for_dims(mon, ToolbarPosition::BottomCenter, 400, 36);
        assert_eq!(x, (1920 - 400) / 2);
        assert_eq!(y, 1080 - 36 - 24);

        // Taskbar-inset work rect keeps toolbar above taskbar
        let (wx, wy) = compute_toolbar_origin_in_rect(
            100,
            40,
            1920,
            1040,
            1.0,
            ToolbarPosition::BottomCenter,
            400,
            36,
        );
        assert_eq!(wx, 100 + (1920 - 400) / 2);
        assert_eq!(wy, 40 + 1040 - 36 - 24);
    }

    #[test]
    fn tooltips_match_hotkey_profile_and_overrides() {
        assert_eq!(
            button_tooltip_for_slot(ToolbarSlot::Grip, true, None),
            "Move Toolbar (Drag)"
        );
        assert_eq!(
            button_tooltip_for_slot(ToolbarSlot::ToggleCompact, true, None),
            "Expand Toolbar"
        );
        assert_eq!(
            button_tooltip_for_slot(ToolbarSlot::ToggleCompact, false, None),
            "Collapse Toolbar"
        );
        assert_eq!(
            button_tooltip_for_slot(ToolbarSlot::Item(ToolbarItem::Text), true, None),
            "Text Block (Ctrl+Shift+T)"
        );
        assert_eq!(
            button_tooltip_for_slot(ToolbarSlot::Item(ToolbarItem::Laser), true, None),
            "Laser Pointer (Ctrl+Shift+L)"
        );
        assert_eq!(
            button_tooltip_for_slot(ToolbarSlot::Item(ToolbarItem::FreezeZoom), true, None),
            "Freeze + Zoom (Ctrl+Shift+Alt+Z)"
        );
        assert_eq!(
            button_tooltip_for_slot(ToolbarSlot::Item(ToolbarItem::ToggleFill), false, None),
            "Shape Fill (Background) (Ctrl+Shift+F)"
        );
        assert_eq!(
            button_tooltip_for_slot(ToolbarSlot::Item(ToolbarItem::ColorCycle), true, None),
            "Cycle Color (Ctrl+Shift+C)"
        );
        assert_eq!(
            button_tooltip_for_slot(ToolbarSlot::Item(ToolbarItem::Settings), false, None),
            "Settings & Shortcuts"
        );

        let mut custom = HotkeyProfile::default_for(KeyboardLayout::UsAnsi);
        custom.bindings.insert(
            Action::SelectTool(ToolKind::TextBlock),
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::F10),
        );
        custom.bindings.insert(
            Action::Undo,
            HotkeyBinding::new(Modifiers::CTRL_SHIFT, KeyCode::F11),
        );
        assert_eq!(
            button_tooltip_for_slot(ToolbarSlot::Item(ToolbarItem::Text), false, Some(&custom)),
            "Text Block (Ctrl+Shift+F10)"
        );
        assert_eq!(
            button_tooltip_for_slot(ToolbarSlot::Item(ToolbarItem::Undo), false, Some(&custom)),
            "Undo (Ctrl+Shift+F11)"
        );
        assert_eq!(
            button_tooltip_for_slot(
                ToolbarSlot::Item(ToolbarItem::BoardMode),
                false,
                Some(&custom)
            ),
            "Board Mode (White / Black / Clear)"
        );
        assert_eq!(
            button_tooltip_for_slot(
                ToolbarSlot::Item(ToolbarItem::GridStyle),
                false,
                Some(&custom)
            ),
            "Cycle Canvas Grid"
        );
        assert_eq!(
            button_tooltip_for_slot(
                ToolbarSlot::Item(ToolbarItem::HideOrQuit),
                false,
                Some(&custom)
            ),
            "Hide to Tray (Shift+Click to Quit)"
        );
    }

    #[test]
    fn compact_vs_expanded_slots_dividers_and_anim_press_settle() {
        let compact_cfg = ToolbarConfig {
            compact: true,
            ..Default::default()
        };
        let full_cfg = ToolbarConfig {
            compact: false,
            ..Default::default()
        };
        let compact_slots = build_slots(&compact_cfg);
        let full_slots = build_slots(&full_cfg);

        assert_eq!(compact_slots.len(), compact_cfg.compact_items.len() + 2);
        assert_eq!(full_slots.len(), full_cfg.full_items.len() + 2);
        assert!(full_slots.len() > compact_slots.len());
        assert_eq!(compact_slots.first(), Some(&ToolbarSlot::Grip));
        assert_eq!(compact_slots.last(), Some(&ToolbarSlot::ToggleCompact));
        assert_eq!(full_slots.first(), Some(&ToolbarSlot::Grip));
        assert_eq!(full_slots.last(), Some(&ToolbarSlot::ToggleCompact));

        // Compact defaults omit Line/Ellipse/Spotlight/StepBadge/Laser so tool_slot_index returns None
        assert_eq!(tool_slot_index(&compact_slots, ToolKind::Ellipse), None);
        assert_eq!(tool_slot_index(&compact_slots, ToolKind::Laser), None);
        assert!(tool_slot_index(&full_slots, ToolKind::Laser).is_some());
        let custom_ellipse_slots = build_slots(&ToolbarConfig {
            compact: false,
            full_items: vec![ToolbarItem::Pen, ToolbarItem::Ellipse],
            ..Default::default()
        });
        assert_eq!(
            tool_slot_index(&custom_ellipse_slots, ToolKind::Ellipse),
            Some(2)
        );

        // Group boundary dividers in expanded toolbar (group 1 -> 2 -> 3 -> 4 -> 5)
        let board_idx = full_slots
            .iter()
            .position(|&s| s == ToolbarSlot::Item(ToolbarItem::BoardMode))
            .unwrap();
        let color_idx = full_slots
            .iter()
            .position(|&s| s == ToolbarSlot::Item(ToolbarItem::ColorCycle))
            .unwrap();
        let undo_idx = full_slots
            .iter()
            .position(|&s| s == ToolbarSlot::Item(ToolbarItem::Undo))
            .unwrap();
        let stealth_idx = full_slots
            .iter()
            .position(|&s| s == ToolbarSlot::Item(ToolbarItem::StealthCapture))
            .unwrap();
        assert!(is_divider_before(&full_slots, board_idx));
        assert!(is_divider_before(&full_slots, color_idx));
        assert!(is_divider_before(&full_slots, undo_idx));
        assert!(is_divider_before(&full_slots, stealth_idx));
        assert!(!is_divider_before(&full_slots, full_slots.len()));

        // slot_bounds_px for grip & action slots
        let (grip_w, btn_w, _, _) = toolbar_dimensions_for(full_slots.len(), 96);
        assert_eq!(slot_bounds_px(0, grip_w, btn_w), (0.0, grip_w as f32));
        assert_eq!(
            slot_bounds_px(1, grip_w, btn_w),
            (grip_w as f32, (grip_w + btn_w) as f32)
        );

        // ToolbarAnimState hover + press + active pill settling and layout reset
        let mut anim = ToolbarAnimState::new(&full_slots, ToolKind::Pen, 96, 1.0);
        anim.set_hover(Some(999)); // OOB ignored
        anim.set_pressed(Some(999)); // OOB ignored
        assert_eq!(anim.hovered_btn, None);
        assert_eq!(anim.pressed_btn, None);
        assert!(!anim.is_animating());

        anim.set_hover(Some(3));
        anim.set_pressed(Some(3));
        anim.set_active_tool(&full_slots, ToolKind::Arrow, 96, 1.0);
        assert!(anim.is_animating());
        for _ in 0..180 {
            anim.step(1.0 / 60.0);
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.hover_t[3], 1.0);
        assert_eq!(anim.press_t[3], 1.0);

        // Release hover & press and verify settling back to 0.0
        anim.set_hover(None);
        anim.set_pressed(None);
        assert!(anim.is_animating());
        for _ in 0..180 {
            anim.step(1.0 / 60.0);
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.hover_t[3], 0.0);
        assert_eq!(anim.press_t[3], 0.0);

        // sync_layout & reset_for_slots resize cleanly when switching compact <-> full
        anim.set_hover(Some(full_slots.len() - 1));
        anim.sync_layout(&compact_slots, 144, 1.25);
        assert_eq!(anim.hover_t.len(), compact_slots.len());
        assert_eq!(anim.hovered_btn, None);

        anim.reset_for_slots(&compact_slots, ToolKind::Line, 96, 1.0);
        assert_eq!(anim.active_pill_idx, None);
        assert_eq!(anim.active_pill_alpha, 0.0);
        assert!(!anim.is_animating());
    }

    #[test]
    fn toolbar_origin_all_positions_custom_clamping_zero_and_huge_work_rects() {
        let w = 400;
        let h = 36;
        let wx = 100;
        let wy = 50;
        let ww = 1600;
        let wh = 900;
        let margin = 24;

        assert_eq!(
            compute_toolbar_origin_in_rect(wx, wy, ww, wh, 1.0, ToolbarPosition::TopLeft, w, h),
            (wx + margin, wy + margin)
        );
        assert_eq!(
            compute_toolbar_origin_in_rect(wx, wy, ww, wh, 1.0, ToolbarPosition::TopCenter, w, h),
            (wx + (ww as i32 - w) / 2, wy + margin)
        );
        assert_eq!(
            compute_toolbar_origin_in_rect(wx, wy, ww, wh, 1.0, ToolbarPosition::TopRight, w, h),
            (wx + ww as i32 - w - margin, wy + margin)
        );
        assert_eq!(
            compute_toolbar_origin_in_rect(wx, wy, ww, wh, 1.0, ToolbarPosition::BottomLeft, w, h),
            (wx + margin, wy + wh as i32 - h - margin)
        );
        assert_eq!(
            compute_toolbar_origin_in_rect(
                wx,
                wy,
                ww,
                wh,
                1.0,
                ToolbarPosition::BottomCenter,
                w,
                h
            ),
            (wx + (ww as i32 - w) / 2, wy + wh as i32 - h - margin)
        );
        assert_eq!(
            compute_toolbar_origin_in_rect(wx, wy, ww, wh, 1.0, ToolbarPosition::BottomRight, w, h),
            (wx + ww as i32 - w - margin, wy + wh as i32 - h - margin)
        );

        // Custom positioning + clamping + non-finite fallback
        assert_eq!(
            compute_toolbar_origin_in_rect(
                0,
                0,
                1000,
                800,
                1.0,
                ToolbarPosition::Custom {
                    x_norm: -2.0,
                    y_norm: 5.0
                },
                200,
                40
            ),
            (0, 760)
        );
        assert_eq!(
            compute_toolbar_origin_in_rect(
                0,
                0,
                1000,
                800,
                1.0,
                ToolbarPosition::Custom {
                    x_norm: f32::NAN,
                    y_norm: f32::INFINITY
                },
                200,
                40
            ),
            (500, 720)
        );

        // Zero work rect clamps safely without panic/negative wrap
        assert_eq!(
            compute_toolbar_origin_in_rect(
                10,
                20,
                0,
                0,
                1.0,
                ToolbarPosition::BottomRight,
                400,
                36
            ),
            (10, 20)
        );

        // Huge (u32::MAX) work rect clamps to i32::MAX without wrapping negative
        let (hx, hy) = compute_toolbar_origin_in_rect(
            0,
            0,
            u32::MAX,
            u32::MAX,
            1.0,
            ToolbarPosition::BottomRight,
            400,
            36,
        );
        assert_eq!(hx, i32::MAX - 400 - 24);
        assert_eq!(hy, i32::MAX - 36 - 24);
    }

    #[test]
    fn palettes_cover_dark_light_high_contrast_and_responsive_ultrawide_layouts() {
        let dark = ToolbarPalette::for_theme(ResolvedTheme::Dark);
        let light = ToolbarPalette::for_theme(ResolvedTheme::Light);
        let hc = ToolbarPalette::for_theme(ResolvedTheme::HighContrast);
        assert_ne!(dark.bg, light.bg);
        assert_ne!(light.fg_bright, dark.fg_bright);
        assert_eq!(hc.bg, ColorRgba::new(0, 0, 0, 255));
        assert_eq!(hc.fg_on_active, ColorRgba::new(0, 0, 0, 255));

        // Small screen (1280x720, full 18 slots @ 200% DPI + 2.0 scale) must clamp inside 1280px
        let small = compute_responsive_toolbar_layout(18, 192, 2.0, 1280, 720);
        assert!(small.total_w <= 1280 - 16);
        assert_eq!(
            hit_test_slot_index_layout(small.grip_w + small.btn_w, 18, small),
            2
        );

        // Ultrawide 3440x1440 pulls Left/Right corners into ergonomic central comfort band
        let uw = compute_responsive_toolbar_layout(9, 96, 1.0, 3440, 1440);
        assert!(
            uw.margin_x >= 400,
            "ultrawide inset should pull corners inward: {}",
            uw.margin_x
        );
        let (rx, _) =
            compute_toolbar_origin_responsive(0, 0, 3440, 1440, ToolbarPosition::BottomRight, uw);
        assert!(rx + uw.total_w <= 3440 - uw.margin_x + 1);

        // Reduced motion snaps animation immediately with zero pending steps
        let slots = build_slots(&ToolbarConfig::default());
        let mut anim = ToolbarAnimState::new(&slots, ToolKind::Pen, 96, 1.0);
        anim.set_reduced_motion(true);
        anim.set_hover(Some(2));
        anim.set_active_tool_with_layout(&slots, ToolKind::EraserStroke, uw);
        assert!(!anim.is_animating());
        assert_eq!(anim.hover_t[2], 1.0);
        assert!(!anim.step(0.016));

        // Localized ES tooltips
        let es_tip = button_tooltip_for_slot_localized(
            ToolbarSlot::Item(ToolbarItem::Eraser),
            true,
            None,
            Locale::Es,
        );
        assert!(es_tip.contains("Borrador"));

        // Dark & Light active pill contrast meets >= 4.5:1 AA; HighContrast meets >= 7.0:1 AAA
        let srgb_lum = |c: ColorRgba| -> f32 {
            let lin = |ch: u8| {
                let s = f32::from(ch) / 255.0;
                if s <= 0.04045 {
                    s / 12.92
                } else {
                    ((s + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
        };
        for (name, pal, min_ratio) in [
            ("dark", dark, 4.5f32),
            ("light", light, 4.5f32),
            ("high_contrast", hc, 7.0f32),
        ] {
            let fg_lum = srgb_lum(pal.fg_on_active);
            for pill in [
                pal.active_accent,
                pal.stealth_emerald,
                pal.freeze_amber,
                pal.close_rose,
                pal.click_sky,
            ] {
                let pl = srgb_lum(pill);
                let ratio = (fg_lum.max(pl) + 0.05) / (fg_lum.min(pl) + 0.05);
                assert!(
                    ratio >= min_ratio,
                    "{name} pill {pill:?} contrast vs {:?} was {ratio:.2} (< {min_ratio})",
                    pal.fg_on_active
                );
            }
        }

        // Vertical toolbar layout stacks vertically & hit-tests Y axis
        let vlay = compute_responsive_toolbar_layout_oriented(
            10,
            96,
            1.0,
            1920,
            1080,
            ToolbarOrientation::Vertical,
        );
        assert!(vlay.total_h > vlay.total_w);
        assert_eq!(
            hit_test_slot_index_oriented(8, 0, 10, vlay, ToolbarOrientation::Vertical),
            0
        );
        assert_eq!(
            hit_test_slot_index_oriented(
                8,
                vlay.grip_w + vlay.btn_h + 2,
                10,
                vlay,
                ToolbarOrientation::Vertical
            ),
            2
        );

        // NaN dt must never poison animation state, and shrinking slot list clears out-of-range pill
        let mut anim2 = ToolbarAnimState::new(&slots, ToolKind::Highlighter, 96, 1.0);
        assert!(!anim2.step(f32::NAN));
        assert!(anim2.active_pill_x.is_finite() && anim2.active_pill_alpha.is_finite());
        let tiny_cfg = ToolbarConfig {
            full_items: vec![ToolbarItem::Pen],
            ..ToolbarConfig::default()
        };
        let single_slot = [ToolbarSlot::Item(tiny_cfg.full_items[0])];
        let old_idx = anim2.active_pill_idx;
        anim2.active_pill_idx = Some(5);
        anim2.sync_layout(&single_slot, 96, 1.0);
        assert_ne!(old_idx, None);
        assert_eq!(anim2.active_pill_idx, None);
        assert_eq!(anim2.active_pill_alpha, 0.0);
    }

    #[test]
    fn highlighter_swatch_uses_canonical_perceived_luma_threshold() {
        let light = ToolbarPalette::for_theme(ResolvedTheme::Light);
        let dark = ToolbarPalette::for_theme(ResolvedTheme::Dark);
        let hc = ToolbarPalette::for_theme(ResolvedTheme::HighContrast);
        let gray160 = ColorRgba::new(160, 160, 160, 255);
        let gray161 = ColorRgba::new(161, 161, 161, 255);
        let gray163 = ColorRgba::new(163, 163, 163, 255);

        // Light theme: gray 163 is bright (>160) and lerps toward fg_bright; gray 160 stays raw.
        let swatch163 = highlighter_swatch_color(gray163, light.fg_bright, ResolvedTheme::Light);
        assert_ne!(swatch163, gray163);
        assert_eq!(swatch163, lerp_color(gray163, light.fg_bright, 0.28));
        assert_ne!(
            highlighter_swatch_color(gray161, light.fg_bright, ResolvedTheme::Light),
            gray161
        );
        assert_eq!(
            highlighter_swatch_color(gray160, light.fg_bright, ResolvedTheme::Light),
            gray160
        );
        // Dark and HighContrast palettes preserve the raw active color.
        assert_eq!(
            highlighter_swatch_color(gray163, dark.fg_bright, ResolvedTheme::Dark),
            gray163
        );
        assert_eq!(
            highlighter_swatch_color(gray163, hc.fg_bright, ResolvedTheme::HighContrast),
            gray163
        );
    }

    #[test]
    fn shared_board_and_halo_color_presets_match_canonical_palette() {
        assert_eq!(BOARD_COLOR_PRESETS.len(), 5);
        assert_eq!(BOARD_COLOR_PRESETS[0], COL_BLACKBOARD_BG);
        assert_eq!(BOARD_COLOR_PRESETS[0], BOARD_COLOR_SLATE);
        assert_eq!(BOARD_COLOR_PRESETS[1], BOARD_COLOR_NAVY);
        assert_eq!(BOARD_COLOR_PRESETS[2], BOARD_COLOR_FOREST);
        assert_eq!(BOARD_COLOR_PRESETS[3], BOARD_COLOR_WARM);
        assert_eq!(BOARD_COLOR_PRESETS[4], BOARD_COLOR_PAPER);
        assert_eq!(
            BOARD_COLOR_PRESETS.len(),
            crate::i18n::BOARD_COLOR_PRESET_KEYS.len()
        );

        assert_eq!(HALO_COLOR_PRESETS.len(), 4);
        assert_eq!(HALO_COLOR_PRESETS[0], HALO_COLOR_AMBER);
        assert_eq!(HALO_COLOR_PRESETS[1], HALO_COLOR_BLUE);
        assert_eq!(HALO_COLOR_PRESETS[2], HALO_COLOR_PINK);
        assert_eq!(HALO_COLOR_PRESETS[3], HALO_COLOR_GREEN);
    }
}
