use crate::config::{ToolbarConfig, ToolbarItem, ToolbarPosition};
use crate::hotkeys::{Action, HotkeyProfile, KeyboardLayout};
use crate::model::{ColorRgba, MonitorRect, ToolKind};

pub const BASE_GRIP_W: i32 = 24;
pub const BASE_BTN_W: i32 = 38;
pub const BASE_BTN_H: i32 = 36;
pub const ANIM_SETTLE_EPS: f32 = 0.002;

// Obsidian Stealth Pill Palette
pub const OBS_BG_RGBA: [u8; 4] = [0x0B, 0x11, 0x20, 0xFF];
pub const COL_OBSIDIAN_BG: ColorRgba = ColorRgba::new(0x0B, 0x11, 0x20, 0xFF);
pub const COL_BORDER_SLATE: ColorRgba = ColorRgba::new(0x33, 0x41, 0x55, 0xFF);
pub const COL_DIVIDER: ColorRgba = ColorRgba::new(0x1E, 0x29, 0x3B, 0xFF);
pub const COL_HOVER_GLASS: ColorRgba = ColorRgba::new(0x1A, 0x24, 0x38, 0xFF);
pub const COL_ACTIVE_COBALT: ColorRgba = ColorRgba::new(0x4F, 0x7C, 0xFF, 0xFF);
pub const COL_STEALTH_EMERALD: ColorRgba = ColorRgba::new(0x10, 0xB9, 0x81, 0xFF);
pub const COL_FREEZE_AMBER: ColorRgba = ColorRgba::new(0xF5, 0x9E, 0x0B, 0xFF);
pub const COL_CLOSE_ROSE: ColorRgba = ColorRgba::new(0xF4, 0x3F, 0x5E, 0xFF);
pub const COL_CLICK_SKY: ColorRgba = ColorRgba::new(0x38, 0xBD, 0xF8, 0xFF);
pub const COL_WHITEBOARD_BG: ColorRgba = ColorRgba::new(0xF1, 0xF5, 0xF9, 0xFF);
pub const COL_BLACKBOARD_BG: ColorRgba = ColorRgba::new(0x1E, 0x29, 0x3B, 0xFF);
pub const COL_FG_MUTED: ColorRgba = ColorRgba::new(0x64, 0x74, 0x8B, 0xFF);
pub const COL_FG_ICON: ColorRgba = ColorRgba::new(0xCB, 0xD5, 0xE1, 0xFF);
pub const COL_FG_BRIGHT: ColorRgba = ColorRgba::new(0xF8, 0xFA, 0xFC, 0xFF);
pub const COL_WHITE: ColorRgba = ColorRgba::new(0xFF, 0xFF, 0xFF, 0xFF);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolbarSlot {
    Grip,
    Item(ToolbarItem),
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
    )
}

#[inline]
pub fn tool_slot_index(slots: &[ToolbarSlot], tool: ToolKind) -> Option<usize> {
    slots
        .iter()
        .position(|slot| matches!(slot, ToolbarSlot::Item(item) if item_matches_tool(*item, tool)))
}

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
        )
    )
}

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
                    | ToolbarItem::Spotlight => 1,
                    ToolbarItem::BoardMode
                    | ToolbarItem::GridStyle
                    | ToolbarItem::FreezeZoom
                    | ToolbarItem::ColorCycle => 2,
                    ToolbarItem::Undo
                    | ToolbarItem::Redo
                    | ToolbarItem::ClearBoard
                    | ToolbarItem::PrevPage
                    | ToolbarItem::NextPage => 3,
                    ToolbarItem::StealthCapture
                    | ToolbarItem::ClickThrough
                    | ToolbarItem::HideOrQuit => 4,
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
    pub hovered_btn: Option<usize>,
    pub hover_t: Vec<f32>,
    pub pressed_btn: Option<usize>,
    pub press_t: Vec<f32>,
    pub active_pill_idx: Option<usize>,
    pub active_pill_x: f32,
    pub target_pill_x: f32,
    pub active_pill_alpha: f32,
    target_pill_alpha: f32,
    active_pill_vel: f32,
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
        }
    }

    pub fn set_hover(&mut self, idx: Option<usize>) {
        self.hovered_btn = idx.filter(|&i| i < self.hover_t.len());
    }

    pub fn set_pressed(&mut self, idx: Option<usize>) {
        self.pressed_btn = idx.filter(|&i| i < self.press_t.len());
    }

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
    }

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
        }
    }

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
        if !self.is_animating() {
            return false;
        }
        let dt = dt_sec.clamp(0.0, 0.1);
        if dt <= 0.0 {
            return false;
        }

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

#[inline]
pub fn effective_scale(dpi: u32, cfg_scale: f32) -> f32 {
    let scale = if cfg_scale.is_finite() {
        cfg_scale.clamp(0.6, 2.5)
    } else {
        1.0
    };
    (dpi.max(96) as f32 / 96.0) * scale
}

#[inline]
pub fn scale_px_with(dip: i32, dpi: u32, cfg_scale: f32) -> i32 {
    ((dip as f32) * effective_scale(dpi, cfg_scale))
        .round()
        .max(1.0) as i32
}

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

#[inline]
pub fn toolbar_dimensions_for(slot_count: usize, dpi: u32) -> (i32, i32, i32, i32) {
    toolbar_dimensions_for_scale(slot_count, dpi, 1.0)
}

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

#[inline]
pub fn slot_bounds_px(idx: usize, grip_w: i32, btn_w: i32) -> (f32, f32) {
    if idx == 0 {
        (0.0, grip_w as f32)
    } else {
        let left = (grip_w + (idx as i32 - 1) * btn_w) as f32;
        (left, left + btn_w as f32)
    }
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
        ToolbarItem::BoardMode | ToolbarItem::GridStyle | ToolbarItem::HideOrQuit => None,
        ToolbarItem::FreezeZoom => Some(Action::ToggleFreezeZoom),
        ToolbarItem::ColorCycle => Some(Action::CycleColor),
        ToolbarItem::Undo => Some(Action::Undo),
        ToolbarItem::Redo => Some(Action::Redo),
        ToolbarItem::ClearBoard => Some(Action::ClearBoard),
        ToolbarItem::PrevPage => Some(Action::PrevPage),
        ToolbarItem::NextPage => Some(Action::NextPage),
        ToolbarItem::StealthCapture => Some(Action::ToggleToolbarCaptureVisibility),
        ToolbarItem::ClickThrough => Some(Action::ToggleClickThrough),
    }
}

/// Returns a concise human-readable tooltip label for any `ToolbarSlot`, dynamically reflecting `hotkeys`.
pub fn button_tooltip_for_slot(
    slot: ToolbarSlot,
    compact: bool,
    hotkeys: Option<&HotkeyProfile>,
) -> String {
    match slot {
        ToolbarSlot::Grip => "Move Toolbar (Drag)".to_owned(),
        ToolbarSlot::ToggleCompact => {
            if compact {
                "Expand Toolbar".to_owned()
            } else {
                "Collapse Toolbar".to_owned()
            }
        }
        ToolbarSlot::Item(item) => {
            let base = match item {
                ToolbarItem::Pen => "Pen — Draw",
                ToolbarItem::Highlighter => "Highlighter",
                ToolbarItem::Eraser => "Eraser",
                ToolbarItem::Arrow => "Arrow",
                ToolbarItem::Rect => "Rectangle",
                ToolbarItem::Ellipse => "Ellipse",
                ToolbarItem::Line => "Line",
                ToolbarItem::Text => "Text Block",
                ToolbarItem::StepBadge => "Step Badge",
                ToolbarItem::Laser => "Laser Pointer",
                ToolbarItem::Spotlight => "Spotlight",
                ToolbarItem::BoardMode => "Board Mode (White / Black / Clear)",
                ToolbarItem::GridStyle => "Cycle Canvas Grid",
                ToolbarItem::FreezeZoom => "Freeze + Zoom",
                ToolbarItem::ColorCycle => "Cycle Color",
                ToolbarItem::Undo => "Undo",
                ToolbarItem::Redo => "Redo",
                ToolbarItem::ClearBoard => "Clear Board",
                ToolbarItem::PrevPage => "Previous Page",
                ToolbarItem::NextPage => "Next Page",
                ToolbarItem::StealthCapture => "Hide from Capture",
                ToolbarItem::ClickThrough => "Click-Through",
                ToolbarItem::HideOrQuit => "Hide to Tray (Shift+Click to Quit)",
            };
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

        assert!(is_tool_slot(ToolbarSlot::Item(ToolbarItem::Pen)));
        assert!(!is_tool_slot(ToolbarSlot::Item(ToolbarItem::Undo)));
        assert_eq!(tool_slot_index(&slots, ToolKind::Pen), Some(1));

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
        let cfg = ToolbarConfig {
            compact: false,
            ..Default::default()
        };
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
            "Laser Pointer (Ctrl+Shift+6)"
        );
        assert_eq!(
            button_tooltip_for_slot(ToolbarSlot::Item(ToolbarItem::FreezeZoom), true, None),
            "Freeze + Zoom (Ctrl+Shift+M)"
        );
        assert_eq!(
            button_tooltip_for_slot(ToolbarSlot::Item(ToolbarItem::ColorCycle), true, None),
            "Cycle Color (Ctrl+Shift+C)"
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

        // Group boundary dividers in expanded toolbar (group 1 -> 2 -> 3 -> 4)
        let board_idx = full_slots
            .iter()
            .position(|&s| s == ToolbarSlot::Item(ToolbarItem::BoardMode))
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
}
