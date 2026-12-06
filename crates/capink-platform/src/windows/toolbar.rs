use crate::{CaptureVisibility, PlatformError};
use capink_core::{
    AppConfig, BoardMode, CapInkEngine, ColorRgba, MonitorRect, ToolKind, ToolbarConfig,
    ToolbarItem, ToolbarPosition,
};
use parking_lot::Mutex;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::Arc;
use windows::Win32::Foundation::{
    COLORREF, D2DERR_RECREATE_TARGET, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID, D2D1_ELLIPSE,
    D2D1_FACTORY_OPTIONS, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_LINE_JOIN_ROUND, D2D1_PRESENT_OPTIONS_NONE, D2D1_QUADRATIC_BEZIER_SEGMENT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1CreateFactory, ID2D1Factory, ID2D1HwndRenderTarget,
    ID2D1PathGeometry, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush,
    DEFAULT_GUI_FONT, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW,
    EndPaint, FillRect, FrameRect, GetDC, GetStockObject, GetTextExtentPoint32W, InvalidateRect,
    PAINTSTRUCT, ReleaseDC, SRCCOPY, ScreenToClient, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE, TME_NONCLIENT, TRACKMOUSEEVENT,
    TrackMouseEvent, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW, GetWindowRect, HTCAPTION,
    HWND_TOPMOST, IDC_HAND, IDC_SIZEALL, KillTimer, LoadCursorW, MA_NOACTIVATE, MF_CHECKED,
    MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, PostMessageW, RegisterClassW, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetCursor,
    SetForegroundWindow, SetTimer, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_APP, WM_CAPTURECHANGED, WM_CREATE, WM_DESTROY,
    WM_DPICHANGED, WM_ERASEBKGND, WM_EXITSIZEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST, WM_NCMOUSEMOVE, WM_NULL, WM_PAINT, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SHOWWINDOW, WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::w;
use windows_numerics::{Matrix3x2, Vector2};

/// Window message sent from OS to suppress touch flicks/hold-right-click on toolbar.
const WM_TABLET_QUERYSYSTEMGESTURESTATUS: u32 = 0x02CC;
/// Win32 non-client mouse leave notification (`WinUser.h`).
const WM_NCMOUSELEAVE: u32 = 0x02A2;

/// Shared custom messages posted between toolbar and `overlay_hwnd`.
pub(crate) const WM_APP_SYNC_AND_RENDER: u32 = WM_APP + 1;
pub(crate) const WM_APP_EXEC_ACTION: u32 = WM_APP + 2;
pub(crate) const WM_APP_SET_TOOLBAR_MONITOR: u32 = WM_APP + 3;

pub(crate) const EXEC_ACTION_TOGGLE_FREEZE_ZOOM: usize = 1;
pub(crate) const EXEC_ACTION_TOGGLE_OVERLAY: usize = 2;
pub(crate) const EXEC_ACTION_QUIT: usize = 3;

const BASE_GRIP_W: i32 = 24;
const BASE_BTN_W: i32 = 38;
const BASE_BTN_H: i32 = 36;

const TIMER_TOOLBAR_ANIM: usize = 1;
const ANIM_TIMER_MS: u32 = 16;
const ANIM_SETTLE_EPS: f32 = 0.002;

// Right-click menu command IDs
const IDM_TB_COMPACT: usize = 5001;
const IDM_TB_STEALTH: usize = 5002;
const IDM_TB_SCALE_80: usize = 5010;
const IDM_TB_SCALE_100: usize = 5011;
const IDM_TB_SCALE_125: usize = 5012;
const IDM_TB_SCALE_150: usize = 5013;
const IDM_TB_POS_BOTTOM_CENTER: usize = 5020;
const IDM_TB_POS_TOP_CENTER: usize = 5021;
const IDM_TB_POS_TOP_RIGHT: usize = 5022;
const IDM_TB_POS_BOTTOM_RIGHT: usize = 5023;
const IDM_TB_RESET: usize = 5030;

// Obsidian Stealth Pill Palette
const COL_OBSIDIAN_BG: ColorRgba = ColorRgba::new(0x0B, 0x11, 0x20, 0xFF);
const COL_BORDER_SLATE: ColorRgba = ColorRgba::new(0x33, 0x41, 0x55, 0xFF);
const COL_DIVIDER: ColorRgba = ColorRgba::new(0x1E, 0x29, 0x3B, 0xFF);
const COL_HOVER_GLASS: ColorRgba = ColorRgba::new(0x1A, 0x24, 0x38, 0xFF);
const COL_ACTIVE_COBALT: ColorRgba = ColorRgba::new(0x4F, 0x7C, 0xFF, 0xFF);
const COL_STEALTH_EMERALD: ColorRgba = ColorRgba::new(0x10, 0xB9, 0x81, 0xFF);
const COL_FREEZE_AMBER: ColorRgba = ColorRgba::new(0xF5, 0x9E, 0x0B, 0xFF);
const COL_CLOSE_ROSE: ColorRgba = ColorRgba::new(0xF4, 0x3F, 0x5E, 0xFF);
const COL_CLICK_SKY: ColorRgba = ColorRgba::new(0x38, 0xBD, 0xF8, 0xFF);
const COL_WHITEBOARD_BG: ColorRgba = ColorRgba::new(0xF1, 0xF5, 0xF9, 0xFF);
const COL_BLACKBOARD_BG: ColorRgba = ColorRgba::new(0x1E, 0x29, 0x3B, 0xFF);
const COL_FG_MUTED: ColorRgba = ColorRgba::new(0x64, 0x74, 0x8B, 0xFF);
const COL_FG_ICON: ColorRgba = ColorRgba::new(0xCB, 0xD5, 0xE1, 0xFF);
const COL_FG_BRIGHT: ColorRgba = ColorRgba::new(0xF8, 0xFA, 0xFC, 0xFF);
const COL_WHITE: ColorRgba = ColorRgba::new(0xFF, 0xFF, 0xFF, 0xFF);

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
pub(crate) fn item_matches_tool(item: ToolbarItem, tool: ToolKind) -> bool {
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
pub(crate) fn tool_slot_index(slots: &[ToolbarSlot], tool: ToolKind) -> Option<usize> {
    slots
        .iter()
        .position(|slot| matches!(slot, ToolbarSlot::Item(item) if item_matches_tool(*item, tool)))
}

#[inline]
pub(crate) fn is_tool_slot(slot: ToolbarSlot) -> bool {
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
pub(crate) fn is_divider_before(slots: &[ToolbarSlot], idx: usize) -> bool {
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
pub(crate) struct ToolbarAnimState {
    pub(crate) hovered_btn: Option<usize>,
    pub(crate) hover_t: Vec<f32>,
    pub(crate) pressed_btn: Option<usize>,
    pub(crate) press_t: Vec<f32>,
    pub(crate) active_pill_idx: Option<usize>,
    pub(crate) active_pill_x: f32,
    pub(crate) target_pill_x: f32,
    pub(crate) active_pill_alpha: f32,
    target_pill_alpha: f32,
    active_pill_vel: f32,
}

impl ToolbarAnimState {
    /// Creates a settled `ToolbarAnimState` for the given slot slice, initial tool, DPI, and user scale.
    pub(crate) fn new(
        slots: &[ToolbarSlot],
        initial_tool: ToolKind,
        dpi: u32,
        cfg_scale: f32,
    ) -> Self {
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

    pub(crate) fn set_hover(&mut self, idx: Option<usize>) {
        self.hovered_btn = idx.filter(|&i| i < self.hover_t.len());
    }

    pub(crate) fn set_pressed(&mut self, idx: Option<usize>) {
        self.pressed_btn = idx.filter(|&i| i < self.press_t.len());
    }

    pub(crate) fn set_active_tool(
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

    pub(crate) fn sync_layout(&mut self, slots: &[ToolbarSlot], dpi: u32, cfg_scale: f32) {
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

    pub(crate) fn reset_for_slots(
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

    pub(crate) fn is_animating(&self) -> bool {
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
    pub(crate) fn step(&mut self, dt_sec: f32) -> bool {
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
pub(crate) fn lerp_color(a: ColorRgba, b: ColorRgba, t: f32) -> ColorRgba {
    let t = t.clamp(0.0, 1.0);
    let mix = |ca: u8, cb: u8| -> u8 {
        (f32::from(ca) + (f32::from(cb) - f32::from(ca)) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    ColorRgba::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), mix(a.a, b.a))
}

/// Returns a concise human-readable tooltip label for any `ToolbarSlot`.
pub fn button_tooltip_for_slot(slot: &ToolbarSlot, compact: bool) -> &'static str {
    match slot {
        ToolbarSlot::Grip => "Move Toolbar (Drag)",
        ToolbarSlot::ToggleCompact => {
            if compact {
                "Expand Toolbar"
            } else {
                "Collapse Toolbar"
            }
        }
        ToolbarSlot::Item(item) => match item {
            ToolbarItem::Pen => "Pen — Draw (Ctrl+Shift+1)",
            ToolbarItem::Highlighter => "Highlighter (Ctrl+Shift+2)",
            ToolbarItem::Eraser => "Eraser (Ctrl+Shift+3)",
            ToolbarItem::Arrow => "Arrow (Ctrl+Shift+4)",
            ToolbarItem::Rect => "Rectangle (Ctrl+Shift+5)",
            ToolbarItem::Ellipse => "Ellipse",
            ToolbarItem::Line => "Line",
            ToolbarItem::Text => "Text Block (Ctrl+Shift+6)",
            ToolbarItem::StepBadge => "Step Badge (Ctrl+Shift+7)",
            ToolbarItem::Laser => "Laser Pointer (Ctrl+Shift+8)",
            ToolbarItem::Spotlight => "Spotlight",
            ToolbarItem::BoardMode => "Board Mode (White / Black / Clear)",
            ToolbarItem::GridStyle => "Cycle Canvas Grid",
            ToolbarItem::FreezeZoom => "Freeze + Zoom (Ctrl+Shift+F)",
            ToolbarItem::ColorCycle => "Cycle Color (Ctrl+Shift+K)",
            ToolbarItem::Undo => "Undo (Ctrl+Shift+Z)",
            ToolbarItem::Redo => "Redo (Ctrl+Shift+Y)",
            ToolbarItem::ClearBoard => "Clear Board (Ctrl+Shift+X)",
            ToolbarItem::PrevPage => "Previous Page (Ctrl+Shift+PgUp)",
            ToolbarItem::NextPage => "Next Page (Ctrl+Shift+PgDn)",
            ToolbarItem::StealthCapture => "Hide from Capture (Ctrl+Shift+H)",
            ToolbarItem::ClickThrough => "Click-Through (Ctrl+Shift+Space)",
            ToolbarItem::HideOrQuit => "Hide to Tray (Shift+Click to Quit)",
        },
    }
}

struct CachedIconGeometries {
    pen_nib: Option<ID2D1PathGeometry>,
    highlighter_body: Option<ID2D1PathGeometry>,
    eraser_block: Option<ID2D1PathGeometry>,
    arrow_head: Option<ID2D1PathGeometry>,
    undo_arc: Option<ID2D1PathGeometry>,
    undo_head: Option<ID2D1PathGeometry>,
    redo_arc: Option<ID2D1PathGeometry>,
    redo_head: Option<ID2D1PathGeometry>,
    trash_handle: Option<ID2D1PathGeometry>,
    trash_body: Option<ID2D1PathGeometry>,
    eye_almond: Option<ID2D1PathGeometry>,
    cursor_arrow: Option<ID2D1PathGeometry>,
    chevron_expand: Option<ID2D1PathGeometry>,
    chevron_collapse: Option<ID2D1PathGeometry>,
}

impl CachedIconGeometries {
    fn build(factory: &ID2D1Factory) -> Self {
        let v = |x: f32, y: f32| Vector2 { X: x, Y: y };
        // SAFETY: Building unit-DIP path geometries centered at `(0, 0)` once per D2D1Factory.
        unsafe {
            Self {
                pen_nib: build_polygon_geometry(
                    factory,
                    &[
                        v(-6.0, 6.0),
                        v(-4.5, 1.5),
                        v(3.5, -6.5),
                        v(6.5, -3.5),
                        v(-1.5, 4.5),
                    ],
                    true,
                ),
                highlighter_body: build_polygon_geometry(
                    factory,
                    &[
                        v(-5.5, 4.0),
                        v(-3.5, 0.5),
                        v(3.0, -6.0),
                        v(6.5, -2.5),
                        v(0.0, 4.0),
                    ],
                    true,
                ),
                eraser_block: build_polygon_geometry(
                    factory,
                    &[v(-6.0, 2.2), v(-1.0, -5.0), v(6.0, -1.5), v(1.0, 5.7)],
                    true,
                ),
                arrow_head: build_polygon_geometry(
                    factory,
                    &[v(0.5, -5.5), v(5.5, -5.5), v(5.5, -0.5)],
                    false,
                ),
                undo_arc: build_undo_arc_geometry(factory, false),
                undo_head: build_polygon_geometry(
                    factory,
                    &[v(-6.2, -5.2), v(-6.0, -1.2), v(-2.0, -1.0)],
                    false,
                ),
                redo_arc: build_undo_arc_geometry(factory, true),
                redo_head: build_polygon_geometry(
                    factory,
                    &[v(6.2, -5.2), v(6.0, -1.2), v(2.0, -1.0)],
                    false,
                ),
                trash_handle: build_polygon_geometry(
                    factory,
                    &[v(-2.2, -4.0), v(-2.2, -6.2), v(2.2, -6.2), v(2.2, -4.0)],
                    false,
                ),
                trash_body: build_polygon_geometry(
                    factory,
                    &[v(-4.2, -4.0), v(-3.3, 6.0), v(3.3, 6.0), v(4.2, -4.0)],
                    false,
                ),
                eye_almond: build_eye_geometry(factory),
                cursor_arrow: build_polygon_geometry(
                    factory,
                    &[
                        v(-4.0, -6.2),
                        v(-4.0, 5.2),
                        v(-1.0, 2.4),
                        v(1.6, 6.4),
                        v(3.4, 5.5),
                        v(0.9, 1.5),
                        v(5.0, 1.1),
                    ],
                    true,
                ),
                chevron_expand: build_double_chevron_geometry(factory, false),
                chevron_collapse: build_double_chevron_geometry(factory, true),
            }
        }
    }
}

struct TooltipState {
    text: String,
}

struct ToolbarState {
    engine: Arc<Mutex<CapInkEngine>>,
    overlay_hwnd: HWND,
    monitor: MonitorRect,
    config: ToolbarConfig,
    config_path: Option<PathBuf>,
    slots: Vec<ToolbarSlot>,
    visibility: CaptureVisibility,
    palette: Vec<ColorRgba>,
    dpi: u32,
    anim: ToolbarAnimState,
    timer_active: bool,
    tracking_mouse_leave: bool,
    tracking_nc_mouse_leave: bool,
    press_anchor_idx: Option<usize>,
    tooltip_hwnd: Option<HWND>,
    tooltip_slot: Option<usize>,
    d2d_factory: Option<ID2D1Factory>,
    d2d_target: Option<ID2D1HwndRenderTarget>,
    d2d_brush: Option<ID2D1SolidColorBrush>,
    round_stroke: Option<ID2D1StrokeStyle>,
    cached_icons: Option<CachedIconGeometries>,
}

pub struct ToolbarWindow {
    pub hwnd: HWND,
}

#[inline]
fn effective_scale(dpi: u32, cfg_scale: f32) -> f32 {
    (dpi.max(96) as f32 / 96.0) * cfg_scale.clamp(0.6, 2.5)
}

#[inline]
fn scale_px_with(dip: i32, dpi: u32, cfg_scale: f32) -> i32 {
    ((dip as f32) * effective_scale(dpi, cfg_scale))
        .round()
        .max(1.0) as i32
}

#[inline]
pub(crate) fn toolbar_dimensions_for_scale(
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

/// Computes pixel-exact toolbar `(x, y)` inside `monitor` for explicit toolbar pixel dimensions `(tb_w, tb_h)`.
pub fn compute_toolbar_origin_for_dims(
    monitor: MonitorRect,
    pos: ToolbarPosition,
    tb_w: i32,
    tb_h: i32,
) -> (i32, i32) {
    let pw = monitor.physical_width() as i32;
    let ph = monitor.physical_height() as i32;
    let w = tb_w.max(1).min(pw.saturating_sub(16).max(1));
    let h = tb_h.max(1).min(ph.saturating_sub(16).max(1));
    let margin = (24.0 * monitor.dpi_scale).round() as i32;

    let (dx, dy) = match pos {
        ToolbarPosition::TopLeft => (margin.min((pw - w).max(0)), margin.min((ph - h).max(0))),
        ToolbarPosition::TopCenter => (((pw - w) / 2).max(0), margin.min((ph - h).max(0))),
        ToolbarPosition::TopRight => ((pw - w - margin).max(0), margin.min((ph - h).max(0))),
        ToolbarPosition::BottomLeft => (margin.min((pw - w).max(0)), (ph - h - margin).max(0)),
        ToolbarPosition::BottomCenter => (((pw - w) / 2).max(0), (ph - h - margin).max(0)),
        ToolbarPosition::BottomRight => ((pw - w - margin).max(0), (ph - h - margin).max(0)),
        ToolbarPosition::Custom { x_norm, y_norm } => (
            ((x_norm.clamp(0.0, 1.0) * pw as f32).round() as i32).min((pw - w).max(0)),
            ((y_norm.clamp(0.0, 1.0) * ph as f32).round() as i32).min((ph - h).max(0)),
        ),
    };
    (monitor.phys_x + dx, monitor.phys_y + dy)
}

#[inline]
fn slot_left_px(idx: usize, dpi: u32, cfg_scale: f32) -> f32 {
    let grip_w = scale_px_with(BASE_GRIP_W, dpi, cfg_scale);
    let btn_w = scale_px_with(BASE_BTN_W, dpi, cfg_scale);
    if idx == 0 {
        0.0
    } else {
        (grip_w + (idx as i32 - 1) * btn_w) as f32
    }
}

#[inline]
fn slot_bounds_px(idx: usize, grip_w: i32, btn_w: i32) -> (f32, f32) {
    if idx == 0 {
        (0.0, grip_w as f32)
    } else {
        let left = (grip_w + (idx as i32 - 1) * btn_w) as f32;
        (left, left + btn_w as f32)
    }
}

#[inline]
fn color_to_colorref(c: ColorRgba) -> COLORREF {
    COLORREF(u32::from(c.r) | (u32::from(c.g) << 8) | (u32::from(c.b) << 16))
}

#[inline]
fn d2d_color(c: ColorRgba, alpha_mul: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: f32::from(c.r) / 255.0,
        g: f32::from(c.g) / 255.0,
        b: f32::from(c.b) / 255.0,
        a: (f32::from(c.a) / 255.0) * alpha_mul.clamp(0.0, 1.0),
    }
}

fn apply_rounded_corners(hwnd: HWND) {
    let pref = DWMWCP_ROUND;
    // SAFETY: Enabling Windows 11 rounded corners when supported; safely ignored on Windows 10.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&pref as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
    }
}

fn create_d2d_factory_and_stroke() -> (Option<ID2D1Factory>, Option<ID2D1StrokeStyle>) {
    // SAFETY: Creating single-threaded Direct2D factory and round-cap/join stroke style.
    unsafe {
        let factory: Option<ID2D1Factory> = D2D1CreateFactory(
            D2D1_FACTORY_TYPE_SINGLE_THREADED,
            Some(&D2D1_FACTORY_OPTIONS::default()),
        )
        .ok();
        let stroke = factory.as_ref().and_then(|f| {
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 4.0,
                dashStyle: D2D1_DASH_STYLE_SOLID,
                dashOffset: 0.0,
            };
            f.CreateStrokeStyle(&props, None).ok()
        });
        (factory, stroke)
    }
}

fn create_tooltip_window(
    hinstance: HINSTANCE,
    owner: HWND,
    visibility: CaptureVisibility,
) -> Option<HWND> {
    // SAFETY: Creating owned floating non-activating tooltip HWND with click-through and capture affinity.
    unsafe {
        let class_name = w!("CapInkToolbarTooltip");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(tooltip_wnd_proc),
            hInstance: hinstance,
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let mut init_state = Some(Box::new(TooltipState {
            text: String::new(),
        }));

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            class_name,
            w!("CapInk Tooltip"),
            WS_POPUP,
            0,
            0,
            100,
            24,
            Some(owner),
            None,
            Some(hinstance),
            Some((&mut init_state as *mut Option<Box<TooltipState>>).cast()),
        )
        .ok()?;

        apply_rounded_corners(hwnd);
        apply_capture_visibility(hwnd, visibility);
        Some(hwnd)
    }
}

unsafe extern "system" fn tooltip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        // SAFETY: Moving boxed `TooltipState` from `CREATESTRUCTW.lpCreateParams` into `GWLP_USERDATA`.
        unsafe {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            let init_ptr = cs.lpCreateParams as *mut Option<Box<TooltipState>>;
            if !init_ptr.is_null()
                && let Some(boxed) = (*init_ptr).take()
            {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(boxed) as isize);
            }
        }
        return LRESULT(0);
    }

    if msg == WM_NCDESTROY {
        // SAFETY: Reclaiming and dropping `TooltipState` stored in `GWLP_USERDATA`.
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TooltipState;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }

    // SAFETY: Reading live `TooltipState` pointer stored in `GWLP_USERDATA`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TooltipState };
    if ptr.is_null() {
        // SAFETY: Forwarding messages before WM_CREATE / after WM_NCDESTROY to default Win32 proc.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` is uniquely owned by `hwnd` on the UI thread until `WM_NCDESTROY`.
    let st = unsafe { &mut *ptr };

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_PAINT => {
            // SAFETY: Double-buffered GDI paint for crisp tooltip pill.
            unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                if GetWindowRect(hwnd, &mut rc).is_ok() {
                    let w = (rc.right - rc.left).max(1);
                    let h = (rc.bottom - rc.top).max(1);
                    let mem_dc = CreateCompatibleDC(Some(hdc));
                    let mem_bmp = CreateCompatibleBitmap(hdc, w, h);
                    let prev_bmp = SelectObject(mem_dc, mem_bmp.into());

                    let bg_brush = CreateSolidBrush(color_to_colorref(COL_OBSIDIAN_BG));
                    let border_brush = CreateSolidBrush(color_to_colorref(COL_BORDER_SLATE));
                    let mut full = RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    };
                    FillRect(mem_dc, &full, bg_brush);
                    FrameRect(mem_dc, &full, border_brush);

                    let font = GetStockObject(DEFAULT_GUI_FONT);
                    let prev_font = SelectObject(mem_dc, font);
                    let _ = SetBkMode(mem_dc, TRANSPARENT);
                    let _ = SetTextColor(mem_dc, color_to_colorref(COL_FG_BRIGHT));
                    let mut wide: Vec<u16> = st.text.encode_utf16().collect();
                    let _ = DrawTextW(
                        mem_dc,
                        &mut wide,
                        &mut full,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );

                    let _ = BitBlt(hdc, 0, 0, w, h, Some(mem_dc), 0, 0, SRCCOPY);
                    let _ = SelectObject(mem_dc, prev_font);
                    let _ = SelectObject(mem_dc, prev_bmp);
                    let _ = DeleteObject(mem_bmp.into());
                    let _ = DeleteDC(mem_dc);
                    let _ = DeleteObject(bg_brush.into());
                    let _ = DeleteObject(border_brush.into());
                }
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        // SAFETY: Forwarding unhandled messages to default Win32 proc.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn show_tooltip_for_slot(toolbar_hwnd: HWND, st: &mut ToolbarState, idx: usize) {
    let Some(tip_hwnd) = st.tooltip_hwnd else {
        return;
    };
    let Some(&slot) = st.slots.get(idx) else {
        return;
    };
    let label = button_tooltip_for_slot(&slot, st.config.compact);
    if label.is_empty() {
        hide_tooltip(st);
        return;
    }

    let (grip_w, btn_w, _, _) =
        toolbar_dimensions_for_scale(st.slots.len(), st.dpi, st.config.scale);
    let (left_f, right_f) = slot_bounds_px(idx, grip_w, btn_w);
    let s = effective_scale(st.dpi, st.config.scale);

    // SAFETY: Querying text metrics, positioning tooltip above/below hovered slot within monitor bounds.
    unsafe {
        let mut tb_rc = RECT::default();
        if GetWindowRect(toolbar_hwnd, &mut tb_rc).is_err() {
            return;
        }

        let wide: Vec<u16> = label.encode_utf16().collect();
        let mut text_sz = SIZE { cx: 80, cy: 16 };
        let screen_dc = GetDC(None);
        if !screen_dc.is_invalid() {
            let font = GetStockObject(DEFAULT_GUI_FONT);
            let prev = SelectObject(screen_dc, font);
            let _ = GetTextExtentPoint32W(screen_dc, &wide, &mut text_sz);
            let _ = SelectObject(screen_dc, prev);
            ReleaseDC(None, screen_dc);
        }

        let pad_x = (12.0 * s).round() as i32;
        let pad_y = (8.0 * s).round() as i32;
        let tip_w = (text_sz.cx + pad_x * 2).max(40);
        let tip_h = (text_sz.cy + pad_y).max(20);
        let gap = (6.0 * s).round() as i32;

        let slot_cx = tb_rc.left + ((left_f + right_f) * 0.5).round() as i32;
        let mon_left = st.monitor.phys_x + 4;
        let mon_right = st.monitor.phys_x + (st.monitor.physical_width() as i32) - tip_w - 4;
        let tip_x = (slot_cx - tip_w / 2).clamp(mon_left, mon_right.max(mon_left));

        let mon_top = st.monitor.phys_y + 4;
        let mon_bottom = st.monitor.phys_y + (st.monitor.physical_height() as i32) - tip_h - 4;
        let above_y = tb_rc.top - tip_h - gap;
        let tip_y = if above_y >= mon_top {
            above_y
        } else {
            (tb_rc.bottom + gap).min(mon_bottom.max(mon_top))
        };

        let ptr = GetWindowLongPtrW(tip_hwnd, GWLP_USERDATA) as *mut TooltipState;
        if !ptr.is_null() {
            (*ptr).text.clear();
            (*ptr).text.push_str(label);
        }

        st.tooltip_slot = Some(idx);
        let _ = SetWindowPos(
            tip_hwnd,
            Some(HWND_TOPMOST),
            tip_x,
            tip_y,
            tip_w,
            tip_h,
            SWP_NOACTIVATE,
        );
        let _ = ShowWindow(tip_hwnd, SW_SHOWNOACTIVATE);
        let _ = InvalidateRect(Some(tip_hwnd), None, false);
    }
}

fn hide_tooltip(st: &mut ToolbarState) {
    if st.tooltip_slot.take().is_some()
        && let Some(tip_hwnd) = st.tooltip_hwnd
    {
        // SAFETY: Hiding tooltip window without activating it.
        unsafe {
            let _ = ShowWindow(tip_hwnd, SW_HIDE);
        }
    }
}

impl ToolbarWindow {
    pub fn create(
        hinstance: HINSTANCE,
        engine: Arc<Mutex<CapInkEngine>>,
        overlay_hwnd: HWND,
        visibility: CaptureVisibility,
    ) -> Result<Self, PlatformError> {
        let cfg = ToolbarConfig {
            excluded_from_capture: matches!(visibility, CaptureVisibility::ExcludedFromCapture),
            ..Default::default()
        };
        let fallback_mon = engine.lock().doc.monitor;
        Self::create_with_config(
            hinstance,
            engine,
            overlay_hwnd,
            fallback_mon,
            cfg,
            ColorRgba::default_palette().to_vec(),
            None,
        )
    }

    pub fn create_with_options(
        hinstance: HINSTANCE,
        engine: Arc<Mutex<CapInkEngine>>,
        overlay_hwnd: HWND,
        visibility: CaptureVisibility,
        palette: Vec<ColorRgba>,
        origin_x: i32,
        origin_y: i32,
    ) -> Result<Self, PlatformError> {
        let cfg = ToolbarConfig {
            excluded_from_capture: matches!(visibility, CaptureVisibility::ExcludedFromCapture),
            ..Default::default()
        };
        let fallback_mon = engine.lock().doc.monitor;
        let tb = Self::create_with_config(
            hinstance,
            engine,
            overlay_hwnd,
            fallback_mon,
            cfg,
            palette,
            None,
        )?;
        // SAFETY: Honoring explicit caller origin `(origin_x, origin_y)` without changing size/activation.
        unsafe {
            let _ = SetWindowPos(
                tb.hwnd,
                None,
                origin_x,
                origin_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        Ok(tb)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_with_config(
        hinstance: HINSTANCE,
        engine: Arc<Mutex<CapInkEngine>>,
        overlay_hwnd: HWND,
        monitor: MonitorRect,
        mut toolbar_config: ToolbarConfig,
        palette: Vec<ColorRgba>,
        config_path: Option<PathBuf>,
    ) -> Result<Self, PlatformError> {
        toolbar_config.sanitize();
        let palette = if palette.is_empty() {
            ColorRgba::default_palette().to_vec()
        } else {
            palette
        };
        let visibility = if toolbar_config.excluded_from_capture {
            CaptureVisibility::ExcludedFromCapture
        } else {
            CaptureVisibility::VisibleInCapture
        };
        let slots = build_slots(&toolbar_config);
        let initial_tool = engine.lock().active_tool;

        // SAFETY: Creating independent floating owned toolbar window (`WS_EX_NOACTIVATE`) with capture exclusion.
        unsafe {
            let class_name = w!("CapInkStealthToolbar");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(toolbar_wnd_proc),
                hInstance: hinstance,
                hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
                lpszClassName: class_name,
                ..Default::default()
            };
            RegisterClassW(&wc);

            let initial_dpi = GetDpiForWindow(overlay_hwnd).max(96);
            let (_, _, btn_h, total_w) =
                toolbar_dimensions_for_scale(slots.len(), initial_dpi, toolbar_config.scale);
            let (origin_x, origin_y) =
                compute_toolbar_origin_for_dims(monitor, toolbar_config.position, total_w, btn_h);
            let (d2d_factory, round_stroke) = create_d2d_factory_and_stroke();
            let cached_icons = d2d_factory.as_ref().map(CachedIconGeometries::build);
            let anim =
                ToolbarAnimState::new(&slots, initial_tool, initial_dpi, toolbar_config.scale);

            // Ownership (`Option<Box<ToolbarState>>`) guarantees zero leaks even if `CreateWindowExW` fails.
            let mut init_state = Some(Box::new(ToolbarState {
                engine,
                overlay_hwnd,
                monitor,
                config: toolbar_config,
                config_path,
                slots,
                visibility,
                palette,
                dpi: initial_dpi,
                anim,
                timer_active: false,
                tracking_mouse_leave: false,
                tracking_nc_mouse_leave: false,
                press_anchor_idx: None,
                tooltip_hwnd: None,
                tooltip_slot: None,
                d2d_factory,
                d2d_target: None,
                d2d_brush: None,
                round_stroke,
                cached_icons,
            }));

            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name,
                w!("CapInk Toolbar"),
                WS_POPUP,
                origin_x,
                origin_y,
                total_w,
                btn_h,
                Some(overlay_hwnd), // Owner HWND ensures toolbar always stays above overlay in Z-order
                None,
                Some(hinstance),
                Some((&mut init_state as *mut Option<Box<ToolbarState>>).cast()),
            )
            .map_err(|e| PlatformError::Os(e.to_string()))?;

            apply_rounded_corners(hwnd);
            apply_capture_visibility(hwnd, visibility);

            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ToolbarState;
            if !ptr.is_null() {
                let st = &mut *ptr;
                st.tooltip_hwnd = create_tooltip_window(hinstance, hwnd, visibility);
                let live_dpi = GetDpiForWindow(hwnd).max(96);
                if live_dpi != initial_dpi {
                    st.dpi = live_dpi;
                    let (_, _, h2, w2) =
                        toolbar_dimensions_for_scale(st.slots.len(), live_dpi, st.config.scale);
                    let (nx, ny) =
                        compute_toolbar_origin_for_dims(st.monitor, st.config.position, w2, h2);
                    st.anim.sync_layout(&st.slots, live_dpi, st.config.scale);
                    let _ = SetWindowPos(hwnd, None, nx, ny, w2, h2, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }

            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            Ok(Self { hwnd })
        }
    }
}

pub fn apply_capture_visibility(hwnd: HWND, visibility: CaptureVisibility) {
    let flag = match visibility {
        CaptureVisibility::ExcludedFromCapture => WDA_EXCLUDEFROMCAPTURE,
        CaptureVisibility::VisibleInCapture => WDA_NONE,
    };
    // SAFETY: `SetWindowDisplayAffinity` hides or shows the toolbar in OBS/Zoom/Teams captures.
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd, flag);
    }
}

/// Updates the toolbar's target monitor and repositions it cleanly within the new monitor bounds.
pub fn reposition_toolbar_to_monitor(toolbar_hwnd: HWND, monitor: MonitorRect) {
    let boxed = Box::new(monitor);
    let raw = Box::into_raw(boxed);
    // SAFETY: Posting heap-allocated `MonitorRect` across UI-thread HWND; `WM_APP_SET_TOOLBAR_MONITOR` reclaims and frees it.
    unsafe {
        if PostMessageW(
            Some(toolbar_hwnd),
            WM_APP_SET_TOOLBAR_MONITOR,
            WPARAM(0),
            LPARAM(raw as isize),
        )
        .is_err()
        {
            drop(Box::from_raw(raw));
        }
    }
}

pub(crate) fn hit_test_slot_index(x: i32, slot_count: usize, dpi: u32, cfg_scale: f32) -> usize {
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

fn sync_toolbar_timer(hwnd: HWND, st: &mut ToolbarState) {
    let animating = st.anim.is_animating();
    if animating && !st.timer_active {
        // SAFETY: Arming 60fps animation timer only while hover/press/slide transitions are active.
        unsafe {
            let _ = SetTimer(Some(hwnd), TIMER_TOOLBAR_ANIM, ANIM_TIMER_MS, None);
        }
        st.timer_active = true;
    } else if !animating && st.timer_active {
        // SAFETY: Killing animation timer immediately when settled for 0% idle CPU.
        unsafe {
            let _ = KillTimer(Some(hwnd), TIMER_TOOLBAR_ANIM);
        }
        st.timer_active = false;
    }
}

fn save_toolbar_config(st: &ToolbarState) {
    let Some(path) = st.config_path.as_ref() else {
        return;
    };
    let mut cfg = AppConfig::load_or_default(path);
    cfg.toolbar = st.config.clone();
    cfg.sanitize();
    let _ = cfg.save_atomic(path);
}

fn apply_toolbar_layout_change(hwnd: HWND, st: &mut ToolbarState) {
    st.config.sanitize();
    st.slots = build_slots(&st.config);
    st.visibility = if st.config.excluded_from_capture {
        CaptureVisibility::ExcludedFromCapture
    } else {
        CaptureVisibility::VisibleInCapture
    };
    {
        let mut eng = st.engine.lock();
        eng.toolbar_excluded_from_capture = st.config.excluded_from_capture;
        let active_tool = eng.active_tool;
        st.anim
            .reset_for_slots(&st.slots, active_tool, st.dpi, st.config.scale);
    }

    apply_capture_visibility(hwnd, st.visibility);
    if let Some(tip_hwnd) = st.tooltip_hwnd {
        apply_capture_visibility(tip_hwnd, st.visibility);
    }

    let (_, _, new_h, new_w) =
        toolbar_dimensions_for_scale(st.slots.len(), st.dpi, st.config.scale);
    let (nx, ny) = compute_toolbar_origin_for_dims(st.monitor, st.config.position, new_w, new_h);

    // SAFETY: Resizing and repositioning toolbar HWND and its Direct2D render target without activation.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            nx,
            ny,
            new_w,
            new_h,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        if let Some(rt) = st.d2d_target.as_ref() {
            let sz = D2D_SIZE_U {
                width: new_w.max(1) as u32,
                height: new_h.max(1) as u32,
            };
            if rt.Resize(&sz).is_err() {
                st.d2d_target = None;
                st.d2d_brush = None;
            }
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
    sync_toolbar_timer(hwnd, st);
}

fn execute_slot_action(hwnd: HWND, st: &mut ToolbarState, idx: usize) {
    let Some(&slot) = st.slots.get(idx) else {
        return;
    };

    if matches!(slot, ToolbarSlot::ToggleCompact) {
        hide_tooltip(st);
        st.config.compact = !st.config.compact;
        apply_toolbar_layout_change(hwnd, st);
        save_toolbar_config(st);
        return;
    }

    let ToolbarSlot::Item(item) = slot else {
        return;
    };

    // SAFETY: Querying instantaneous Shift state for Quit vs Hide toolbar action.
    let shift_held = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };
    let mut post_exec: Option<usize> = None;

    let active_tool_after = {
        let mut eng = st.engine.lock();
        match item {
            ToolbarItem::Pen => eng.active_tool = ToolKind::Pen,
            ToolbarItem::Highlighter => eng.active_tool = ToolKind::Highlighter,
            ToolbarItem::Eraser => eng.active_tool = ToolKind::EraserStroke,
            ToolbarItem::Arrow => eng.active_tool = ToolKind::Arrow,
            ToolbarItem::Rect => eng.active_tool = ToolKind::Rect,
            ToolbarItem::Ellipse => eng.active_tool = ToolKind::Ellipse,
            ToolbarItem::Line => eng.active_tool = ToolKind::Line,
            ToolbarItem::Text => eng.active_tool = ToolKind::TextBlock,
            ToolbarItem::StepBadge => eng.active_tool = ToolKind::StepBadge,
            ToolbarItem::Laser => eng.active_tool = ToolKind::Laser,
            ToolbarItem::Spotlight => eng.active_tool = ToolKind::Spotlight,
            ToolbarItem::BoardMode => {
                let next = match eng.doc.mode {
                    BoardMode::Transparent => BoardMode::Whiteboard,
                    BoardMode::Whiteboard => BoardMode::Blackboard,
                    BoardMode::Blackboard | BoardMode::FrozenScreen => BoardMode::Transparent,
                };
                eng.set_board_mode(next);
            }
            ToolbarItem::GridStyle => {
                use capink_core::GridStyle;
                let next = match eng.doc.grid {
                    GridStyle::Blank => GridStyle::Dots,
                    GridStyle::Dots => GridStyle::Ruled,
                    GridStyle::Ruled => GridStyle::Grid,
                    GridStyle::Grid => GridStyle::Blank,
                };
                eng.set_grid_style(next);
            }
            ToolbarItem::FreezeZoom => {
                post_exec = Some(EXEC_ACTION_TOGGLE_FREEZE_ZOOM);
            }
            ToolbarItem::ColorCycle => {
                let pos = st
                    .palette
                    .iter()
                    .position(|&c| c == eng.active_color)
                    .unwrap_or(0);
                eng.active_color = st.palette[(pos + 1) % st.palette.len()];
            }
            ToolbarItem::Undo => {
                let _ = eng.undo();
            }
            ToolbarItem::Redo => {
                let _ = eng.redo();
            }
            ToolbarItem::ClearBoard => {
                eng.clear();
            }
            ToolbarItem::PrevPage => {
                let _ = eng.prev_page();
            }
            ToolbarItem::NextPage => {
                let _ = eng.next_page();
            }
            ToolbarItem::StealthCapture => {
                st.config.excluded_from_capture = !st.config.excluded_from_capture;
                st.visibility = if st.config.excluded_from_capture {
                    CaptureVisibility::ExcludedFromCapture
                } else {
                    CaptureVisibility::VisibleInCapture
                };
                eng.toolbar_excluded_from_capture = st.config.excluded_from_capture;
                apply_capture_visibility(hwnd, st.visibility);
                if let Some(tip_hwnd) = st.tooltip_hwnd {
                    apply_capture_visibility(tip_hwnd, st.visibility);
                }
            }
            ToolbarItem::ClickThrough => {
                eng.click_through = !eng.click_through;
            }
            ToolbarItem::HideOrQuit => {
                post_exec = Some(if shift_held {
                    EXEC_ACTION_QUIT
                } else {
                    EXEC_ACTION_TOGGLE_OVERLAY
                });
            }
        }
        eng.active_tool
    };

    if matches!(item, ToolbarItem::StealthCapture) {
        save_toolbar_config(st);
    }

    st.anim
        .set_active_tool(&st.slots, active_tool_after, st.dpi, st.config.scale);
    sync_toolbar_timer(hwnd, st);

    // SAFETY: Posting sync/action messages to overlay and repainting toolbar without activation.
    unsafe {
        if let Some(action) = post_exec {
            let _ = PostMessageW(
                Some(st.overlay_hwnd),
                WM_APP_EXEC_ACTION,
                WPARAM(action),
                LPARAM(0),
            );
        } else {
            let _ = PostMessageW(
                Some(st.overlay_hwnd),
                WM_APP_SYNC_AND_RENDER,
                WPARAM(0),
                LPARAM(0),
            );
        }
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

fn show_toolbar_context_menu(hwnd: HWND, st: &mut ToolbarState) {
    hide_tooltip(st);
    // SAFETY: Creating, populating, tracking, and destroying a native Win32 toolbar customization menu.
    let selected = unsafe {
        let Ok(hmenu) = CreatePopupMenu() else {
            return;
        };
        let check_flag =
            |checked: bool| MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };

        let _ = AppendMenuW(
            hmenu,
            check_flag(st.config.compact),
            IDM_TB_COMPACT,
            w!("Compact Mode"),
        );
        let _ = AppendMenuW(
            hmenu,
            check_flag(st.config.excluded_from_capture),
            IDM_TB_STEALTH,
            w!("Hide from Capture (OBS/Zoom)"),
        );

        if let Ok(scale_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                scale_menu,
                check_flag((st.config.scale - 0.8).abs() < 0.05),
                IDM_TB_SCALE_80,
                w!("80%"),
            );
            let _ = AppendMenuW(
                scale_menu,
                check_flag((st.config.scale - 1.0).abs() < 0.05),
                IDM_TB_SCALE_100,
                w!("100%"),
            );
            let _ = AppendMenuW(
                scale_menu,
                check_flag((st.config.scale - 1.25).abs() < 0.05),
                IDM_TB_SCALE_125,
                w!("125%"),
            );
            let _ = AppendMenuW(
                scale_menu,
                check_flag((st.config.scale - 1.5).abs() < 0.05),
                IDM_TB_SCALE_150,
                w!("150%"),
            );
            let _ = AppendMenuW(hmenu, MF_POPUP, scale_menu.0 as usize, w!("Scale"));
        }

        if let Ok(pos_menu) = CreatePopupMenu() {
            let _ = AppendMenuW(
                pos_menu,
                check_flag(matches!(st.config.position, ToolbarPosition::BottomCenter)),
                IDM_TB_POS_BOTTOM_CENTER,
                w!("Bottom Center"),
            );
            let _ = AppendMenuW(
                pos_menu,
                check_flag(matches!(st.config.position, ToolbarPosition::TopCenter)),
                IDM_TB_POS_TOP_CENTER,
                w!("Top Center"),
            );
            let _ = AppendMenuW(
                pos_menu,
                check_flag(matches!(st.config.position, ToolbarPosition::TopRight)),
                IDM_TB_POS_TOP_RIGHT,
                w!("Top Right"),
            );
            let _ = AppendMenuW(
                pos_menu,
                check_flag(matches!(st.config.position, ToolbarPosition::BottomRight)),
                IDM_TB_POS_BOTTOM_RIGHT,
                w!("Bottom Right"),
            );
            let _ = AppendMenuW(hmenu, MF_POPUP, pos_menu.0 as usize, w!("Position"));
        }

        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(hmenu, MF_STRING, IDM_TB_RESET, w!("Reset Toolbar Defaults"));

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            hmenu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(hmenu);
        cmd.0 as usize
    };

    let changed = match selected {
        IDM_TB_COMPACT => {
            st.config.compact = !st.config.compact;
            true
        }
        IDM_TB_STEALTH => {
            st.config.excluded_from_capture = !st.config.excluded_from_capture;
            true
        }
        IDM_TB_SCALE_80 => {
            st.config.scale = 0.8;
            true
        }
        IDM_TB_SCALE_100 => {
            st.config.scale = 1.0;
            true
        }
        IDM_TB_SCALE_125 => {
            st.config.scale = 1.25;
            true
        }
        IDM_TB_SCALE_150 => {
            st.config.scale = 1.5;
            true
        }
        IDM_TB_POS_BOTTOM_CENTER => {
            st.config.position = ToolbarPosition::BottomCenter;
            true
        }
        IDM_TB_POS_TOP_CENTER => {
            st.config.position = ToolbarPosition::TopCenter;
            true
        }
        IDM_TB_POS_TOP_RIGHT => {
            st.config.position = ToolbarPosition::TopRight;
            true
        }
        IDM_TB_POS_BOTTOM_RIGHT => {
            st.config.position = ToolbarPosition::BottomRight;
            true
        }
        IDM_TB_RESET => {
            st.config = ToolbarConfig::default();
            true
        }
        _ => false,
    };

    if changed {
        apply_toolbar_layout_change(hwnd, st);
        save_toolbar_config(st);
        // SAFETY: Notifying overlay HWND to sync toolbar capture visibility/state.
        unsafe {
            let _ = PostMessageW(
                Some(st.overlay_hwnd),
                WM_APP_SYNC_AND_RENDER,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

unsafe extern "system" fn toolbar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_CREATE {
        // SAFETY: Moving boxed `ToolbarState` from `CREATESTRUCTW.lpCreateParams` into `GWLP_USERDATA`.
        unsafe {
            let cs = &*(lparam.0 as *const CREATESTRUCTW);
            let init_ptr = cs.lpCreateParams as *mut Option<Box<ToolbarState>>;
            if !init_ptr.is_null()
                && let Some(mut boxed) = (*init_ptr).take()
            {
                let live_dpi = GetDpiForWindow(hwnd);
                if live_dpi >= 96 {
                    boxed.dpi = live_dpi;
                    let cfg_scale = boxed.config.scale;
                    let slots = boxed.slots.clone();
                    boxed.anim.sync_layout(&slots, live_dpi, cfg_scale);
                }
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(boxed) as isize);
            }
        }
        return LRESULT(0);
    }

    if msg == WM_NCDESTROY {
        // SAFETY: Reclaiming and dropping `ToolbarState` stored in `GWLP_USERDATA`.
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ToolbarState;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                drop(Box::from_raw(ptr));
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }

    // SAFETY: Retrieving valid `ToolbarState` pointer stored in `GWLP_USERDATA`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ToolbarState };
    if ptr.is_null() {
        // SAFETY: Forwarding messages before WM_CREATE / after WM_NCDESTROY to default Win32 proc.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` is uniquely owned by `hwnd` on the UI thread until `WM_NCDESTROY`.
    let st = unsafe { &mut *ptr };

    match msg {
        WM_TABLET_QUERYSYSTEMGESTURESTATUS => {
            // Suppress press-and-hold / flicks so stylus taps on toolbar buttons fire instantaneously.
            LRESULT(0x0000_0001 | 0x0000_0100 | 0x0001_0000)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_SHOWWINDOW => {
            if wparam.0 == 0 {
                hide_tooltip(st);
            }
            // SAFETY: Forwarding show-window notification to default Win32 proc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_APP_SET_TOOLBAR_MONITOR => {
            if lparam.0 != 0 {
                // SAFETY: Reclaiming `MonitorRect` posted by `reposition_toolbar_to_monitor`.
                let new_mon = unsafe { *Box::from_raw(lparam.0 as *mut MonitorRect) };
                st.monitor = new_mon;
                apply_toolbar_layout_change(hwnd, st);
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let screen_x = (lparam.0 & 0xFFFF) as i16 as i32;
            let screen_y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let mut pt = POINT {
                x: screen_x,
                y: screen_y,
            };
            // SAFETY: Converting screen hit-test coordinates to toolbar client space.
            unsafe {
                let _ = ScreenToClient(hwnd, &mut pt);
            }
            let (grip_w, _, btn_h, _) =
                toolbar_dimensions_for_scale(st.slots.len(), st.dpi, st.config.scale);
            if pt.x >= 0 && pt.x < grip_w && pt.y >= 0 && pt.y < btn_h {
                return LRESULT(HTCAPTION as isize);
            }
            // SAFETY: Forwarding non-grip hit-testing to default Win32 proc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SETCURSOR => {
            let hit = (lparam.0 & 0xFFFF) as u32;
            if hit == HTCAPTION {
                // SAFETY: Setting four-way move cursor when hovering the toolbar drag grip.
                unsafe {
                    if let Ok(cur) = LoadCursorW(None, IDC_SIZEALL) {
                        SetCursor(Some(cur));
                    }
                }
                return LRESULT(1);
            }
            // SAFETY: Forwarding non-grip cursor queries to default Win32 proc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_EXITSIZEMOVE => {
            let mut rc = RECT::default();
            // SAFETY: Querying final toolbar window bounds after user drag-move to persist custom position.
            if unsafe { GetWindowRect(hwnd, &mut rc) }.is_ok() {
                let pw = st.monitor.physical_width().max(1) as f32;
                let ph = st.monitor.physical_height().max(1) as f32;
                let x_norm = ((rc.left - st.monitor.phys_x) as f32 / pw).clamp(0.0, 1.0);
                let y_norm = ((rc.top - st.monitor.phys_y) as f32 / ph).clamp(0.0, 1.0);
                st.config.position = ToolbarPosition::Custom { x_norm, y_norm };
                save_toolbar_config(st);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam.0 & 0xFFFF) as u32).max(96);
            st.dpi = new_dpi;
            st.anim.sync_layout(&st.slots, new_dpi, st.config.scale);
            let (_, _, h, w) =
                toolbar_dimensions_for_scale(st.slots.len(), new_dpi, st.config.scale);
            if let Some(rt) = st.d2d_target.as_ref() {
                let sz = D2D_SIZE_U {
                    width: w.max(1) as u32,
                    height: h.max(1) as u32,
                };
                // SAFETY: Resizing live HwndRenderTarget to match new monitor DPI.
                if unsafe { rt.Resize(&sz) }.is_err() {
                    st.d2d_target = None;
                    st.d2d_brush = None;
                }
            }
            // SAFETY: Resizing toolbar to match new monitor DPI without stealing activation.
            unsafe {
                let suggested = &*(lparam.0 as *const RECT);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    suggested.left,
                    suggested.top,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_NCMOUSEMOVE => {
            if wparam.0 == HTCAPTION as usize {
                if !st.tracking_nc_mouse_leave {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_NONCLIENT | TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    // SAFETY: Registering one-shot WM_NCMOUSELEAVE notification for grip slot 0.
                    if unsafe { TrackMouseEvent(&mut tme) }.is_ok() {
                        st.tracking_nc_mouse_leave = true;
                    }
                }
                if st.anim.hovered_btn != Some(0) {
                    st.anim.set_hover(Some(0));
                    sync_toolbar_timer(hwnd, st);
                    show_tooltip_for_slot(hwnd, st, 0);
                    // SAFETY: Repainting grip hover highlight.
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_NCMOUSELEAVE => {
            st.tracking_nc_mouse_leave = false;
            if st.anim.hovered_btn == Some(0) {
                st.anim.set_hover(None);
                hide_tooltip(st);
                sync_toolbar_timer(hwnd, st);
                // SAFETY: Repainting grip hover fade-out cleanly.
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if !st.tracking_mouse_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: Registering one-shot WM_MOUSELEAVE notification for `hwnd`.
                if unsafe { TrackMouseEvent(&mut tme) }.is_ok() {
                    st.tracking_mouse_leave = true;
                }
            }
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let idx = hit_test_slot_index(x, st.slots.len(), st.dpi, st.config.scale);
            if st.anim.hovered_btn != Some(idx) {
                st.anim.set_hover(Some(idx));
                sync_toolbar_timer(hwnd, st);
                show_tooltip_for_slot(hwnd, st, idx);
                // SAFETY: Repainting hovered slot transition without erasing background.
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            st.tracking_mouse_leave = false;
            st.anim.set_hover(None);
            hide_tooltip(st);
            sync_toolbar_timer(hwnd, st);
            // SAFETY: Repainting hover fade-out cleanly.
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let idx = hit_test_slot_index(x, st.slots.len(), st.dpi, st.config.scale);
            if idx > 0 && idx < st.slots.len() {
                st.press_anchor_idx = Some(idx);
                st.anim.set_pressed(Some(idx));
                hide_tooltip(st);
                // SAFETY: Capturing pointer until WM_LBUTTONUP/WM_CAPTURECHANGED so drag-off safely cancels destructive actions.
                unsafe {
                    let _ = SetCapture(hwnd);
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                sync_toolbar_timer(hwnd, st);
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            st.press_anchor_idx = None;
            st.anim.set_pressed(None);
            sync_toolbar_timer(hwnd, st);
            // SAFETY: Repainting press release state cleanly.
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let anchor = st.press_anchor_idx.take();
            st.anim.set_pressed(None);
            // SAFETY: Releasing mouse capture on button up.
            unsafe {
                let _ = ReleaseCapture();
            }
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (_, _, btn_h, total_w) =
                toolbar_dimensions_for_scale(st.slots.len(), st.dpi, st.config.scale);
            if let Some(anchor_idx) = anchor
                && x >= 0
                && x < total_w
                && y >= 0
                && y < btn_h
            {
                let release_idx = hit_test_slot_index(x, st.slots.len(), st.dpi, st.config.scale);
                if release_idx == anchor_idx {
                    execute_slot_action(hwnd, st, release_idx);
                }
            }
            sync_toolbar_timer(hwnd, st);
            // SAFETY: Repainting tactile release spring.
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            show_toolbar_context_menu(hwnd, st);
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_TOOLBAR_ANIM {
                if st.anim.step(0.016) {
                    // SAFETY: Requesting repaint only when animation state actually changed.
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                if !st.anim.is_animating() {
                    sync_toolbar_timer(hwnd, st);
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            paint_toolbar(hwnd, st);
            LRESULT(0)
        }
        WM_DESTROY => {
            hide_tooltip(st);
            if let Some(tip_hwnd) = st.tooltip_hwnd.take() {
                // SAFETY: Destroying owned tooltip window on toolbar teardown.
                unsafe {
                    let _ = DestroyWindow(tip_hwnd);
                }
            }
            if st.timer_active {
                // SAFETY: Killing active animation timer prior to toolbar window destruction.
                unsafe {
                    let _ = KillTimer(Some(hwnd), TIMER_TOOLBAR_ANIM);
                }
                st.timer_active = false;
            }
            LRESULT(0)
        }
        // SAFETY: Forwarding unhandled toolbar messages to default Win32 proc.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[derive(Clone, Copy)]
struct ToolbarPaintSnapshot {
    active_tool: ToolKind,
    active_color: ColorRgba,
    board_mode: BoardMode,
    click_through: bool,
    frozen: bool,
    excluded: bool,
    compact: bool,
}

fn ensure_d2d_resources(hwnd: HWND, st: &mut ToolbarState, width: u32, height: u32) -> bool {
    let Some(factory) = st.d2d_factory.as_ref() else {
        return false;
    };
    if st.cached_icons.is_none() {
        st.cached_icons = Some(CachedIconGeometries::build(factory));
    }

    if st.d2d_target.is_none() {
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_IGNORE,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U {
                width: width.max(1),
                height: height.max(1),
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        // SAFETY: Creating Direct2D HWND render target and cached brush for `hwnd`.
        unsafe {
            match factory.CreateHwndRenderTarget(&rt_props, &hwnd_props) {
                Ok(rt) => {
                    rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    let brush = rt
                        .CreateSolidColorBrush(&d2d_color(COL_FG_ICON, 1.0), None)
                        .ok();
                    if let Some(b) = brush {
                        st.d2d_target = Some(rt);
                        st.d2d_brush = Some(b);
                    } else {
                        return false;
                    }
                }
                Err(_) => return false,
            }
        }
    } else if let Some(rt) = st.d2d_target.as_ref() {
        // SAFETY: Verifying cached render target pixel dimensions match current size.
        unsafe {
            let cur = rt.GetPixelSize();
            if cur.width != width.max(1) || cur.height != height.max(1) {
                let next = D2D_SIZE_U {
                    width: width.max(1),
                    height: height.max(1),
                };
                if rt.Resize(&next).is_err() {
                    st.d2d_target = None;
                    st.d2d_brush = None;
                    return false;
                }
            }
        }
    }

    st.d2d_target.is_some() && st.d2d_brush.is_some()
}

fn paint_toolbar(hwnd: HWND, st: &mut ToolbarState) {
    let snap = {
        let eng = st.engine.lock();
        st.visibility = if eng.toolbar_excluded_from_capture {
            CaptureVisibility::ExcludedFromCapture
        } else {
            CaptureVisibility::VisibleInCapture
        };
        st.config.excluded_from_capture = eng.toolbar_excluded_from_capture;
        ToolbarPaintSnapshot {
            active_tool: eng.active_tool,
            active_color: eng.active_color,
            board_mode: eng.doc.mode,
            click_through: eng.click_through,
            frozen: eng.frozen_frame.is_some() || eng.zoom_scale > 1.05,
            excluded: eng.toolbar_excluded_from_capture,
            compact: st.config.compact,
        }
    };

    // Sync active tool pill smoothly even if changed via hotkey/OSC/tray, including re-entry from Line/Ellipse/Spotlight.
    let expected_idx = tool_slot_index(&st.slots, snap.active_tool);
    if expected_idx != st.anim.active_pill_idx {
        st.anim
            .set_active_tool(&st.slots, snap.active_tool, st.dpi, st.config.scale);
        sync_toolbar_timer(hwnd, st);
    }

    let (_, _, btn_h, total_w) =
        toolbar_dimensions_for_scale(st.slots.len(), st.dpi, st.config.scale);

    // SAFETY: Standard BeginPaint/EndPaint envelope; Direct2D renders directly to HWND or falls back to double-buffered GDI.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);

        let d2d_ok = if ensure_d2d_resources(hwnd, st, total_w as u32, btn_h as u32) {
            paint_toolbar_d2d(hwnd, st, snap)
        } else {
            false
        };

        if !d2d_ok {
            paint_toolbar_gdi_double_buffered(hdc, st, snap);
        }

        let _ = EndPaint(hwnd, &ps);
    }
}

fn paint_toolbar_d2d(hwnd: HWND, st: &mut ToolbarState, snap: ToolbarPaintSnapshot) -> bool {
    let Some(rt) = st.d2d_target.as_ref().cloned() else {
        return false;
    };
    let Some(brush) = st.d2d_brush.as_ref().cloned() else {
        return false;
    };
    let Some(icons) = st.cached_icons.as_ref() else {
        return false;
    };
    let stroke_style = st.round_stroke.as_ref();

    let (grip_w, btn_w, btn_h, total_w) =
        toolbar_dimensions_for_scale(st.slots.len(), st.dpi, st.config.scale);
    let s = effective_scale(st.dpi, st.config.scale);
    let w_f = total_w as f32;
    let h_f = btn_h as f32;

    // SAFETY: Executing Direct2D 1.1 draw commands within BeginDraw/EndDraw on live HwndRenderTarget.
    unsafe {
        rt.BeginDraw();
        rt.SetTransform(&Matrix3x2::identity());
        rt.Clear(Some(&d2d_color(COL_OBSIDIAN_BG, 1.0)));

        // Subtle outer rounded pill border
        let border_rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: 0.5 * s,
                top: 0.5 * s,
                right: w_f - 0.5 * s,
                bottom: h_f - 0.5 * s,
            },
            radiusX: 8.0 * s,
            radiusY: 8.0 * s,
        };
        brush.SetColor(&d2d_color(COL_BORDER_SLATE, 0.95));
        rt.DrawRoundedRectangle(&border_rr, &brush, 1.0 * s, None);

        // Group dividers separating grip, tools, board/color, utilities, and collapse/expand
        brush.SetColor(&d2d_color(COL_DIVIDER, 0.9));
        for div_slot in 1..st.slots.len() {
            if is_divider_before(&st.slots, div_slot) {
                let (left, _) = slot_bounds_px(div_slot, grip_w, btn_w);
                rt.DrawLine(
                    Vector2 {
                        X: left,
                        Y: 7.0 * s,
                    },
                    Vector2 {
                        X: left,
                        Y: h_f - 7.0 * s,
                    },
                    &brush,
                    1.0 * s,
                    None,
                );
            }
        }

        let inset = 3.0 * s;
        let pill_r = 6.0 * s;

        // Per-slot hover glass pills and status badges
        for (i, &slot) in st.slots.iter().enumerate() {
            let ht = st.anim.hover_t.get(i).copied().unwrap_or(0.0);
            let (left, right) = slot_bounds_px(i, grip_w, btn_w);
            let cell = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: left + inset,
                    top: inset,
                    right: right - inset,
                    bottom: h_f - inset,
                },
                radiusX: pill_r,
                radiusY: pill_r,
            };

            if matches!(slot, ToolbarSlot::Item(ToolbarItem::HideOrQuit)) {
                let tint_alpha = 0.14 + 0.72 * ht;
                brush.SetColor(&d2d_color(COL_CLOSE_ROSE, tint_alpha));
                rt.FillRoundedRectangle(&cell, &brush);
            } else if ht > 0.002 {
                brush.SetColor(&d2d_color(COL_HOVER_GLASS, 0.95 * ht));
                rt.FillRoundedRectangle(&cell, &brush);
            }

            match slot {
                ToolbarSlot::Item(ToolbarItem::FreezeZoom) if snap.frozen => {
                    brush.SetColor(&d2d_color(COL_FREEZE_AMBER, 0.18));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(COL_FREEZE_AMBER, 0.92));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.3 * s, None);
                }
                ToolbarSlot::Item(ToolbarItem::StealthCapture) if snap.excluded => {
                    brush.SetColor(&d2d_color(COL_STEALTH_EMERALD, 0.22));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(COL_STEALTH_EMERALD, 0.85));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.2 * s, None);
                }
                ToolbarSlot::Item(ToolbarItem::ClickThrough) if snap.click_through => {
                    brush.SetColor(&d2d_color(COL_CLICK_SKY, 0.22));
                    rt.FillRoundedRectangle(&cell, &brush);
                    brush.SetColor(&d2d_color(COL_CLICK_SKY, 0.85));
                    rt.DrawRoundedRectangle(&cell, &brush, 1.2 * s, None);
                }
                _ => {}
            }
        }

        // Sliding cobalt active tool pill
        if st.anim.active_pill_alpha > 0.002 {
            let px = st.anim.active_pill_x;
            let active_rr = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: px + inset,
                    top: inset,
                    right: px + btn_w as f32 - inset,
                    bottom: h_f - inset,
                },
                radiusX: pill_r,
                radiusY: pill_r,
            };
            brush.SetColor(&d2d_color(COL_ACTIVE_COBALT, st.anim.active_pill_alpha));
            rt.FillRoundedRectangle(&active_rr, &brush);
            brush.SetColor(&d2d_color(COL_WHITE, 0.22 * st.anim.active_pill_alpha));
            rt.DrawRoundedRectangle(&active_rr, &brush, 1.0 * s, None);
        }

        // Render pre-cached geometric Direct2D vector icons centered at `(cx, cy)` via transform
        for (i, &slot) in st.slots.iter().enumerate() {
            let (left, right) = slot_bounds_px(i, grip_w, btn_w);
            let cx = 0.5 * (left + right);
            let cy = 0.5 * h_f;
            let ht = st.anim.hover_t.get(i).copied().unwrap_or(0.0);
            let pt_press = st.anim.press_t.get(i).copied().unwrap_or(0.0);
            let k = s * (1.0 - 0.08 * pt_press);
            rt.SetTransform(&Matrix3x2 {
                M11: k,
                M12: 0.0,
                M21: 0.0,
                M22: k,
                M31: cx,
                M32: cy,
            });

            let is_active_tool = matches!(slot, ToolbarSlot::Item(item) if item_matches_tool(item, snap.active_tool))
                && is_tool_slot(slot);
            let base_fg = if matches!(slot, ToolbarSlot::Grip) {
                lerp_color(COL_FG_MUTED, COL_FG_ICON, ht)
            } else if is_active_tool {
                COL_WHITE
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::HideOrQuit)) {
                lerp_color(ColorRgba::new(0xFD, 0xA4, 0xAF, 0xFF), COL_WHITE, ht)
            } else if matches!(slot, ToolbarSlot::ToggleCompact) {
                lerp_color(COL_FG_MUTED, COL_FG_BRIGHT, ht)
            } else {
                lerp_color(COL_FG_ICON, COL_FG_BRIGHT, ht)
            };

            draw_slot_icon_d2d(&rt, &brush, stroke_style, icons, slot, base_fg, ht, snap);
        }

        rt.SetTransform(&Matrix3x2::identity());
        match rt.EndDraw(None, None) {
            Ok(()) => true,
            Err(err) => {
                if err.code() == D2DERR_RECREATE_TARGET {
                    st.d2d_target = None;
                    st.d2d_brush = None;
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                false
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_slot_icon_d2d(
    rt: &ID2D1HwndRenderTarget,
    brush: &ID2D1SolidColorBrush,
    stroke_style: Option<&ID2D1StrokeStyle>,
    icons: &CachedIconGeometries,
    slot: ToolbarSlot,
    fg: ColorRgba,
    hover_t: f32,
    snap: ToolbarPaintSnapshot,
) {
    let pt = |dx: f32, dy: f32| Vector2 { X: dx, Y: dy };

    // SAFETY: Caller holds an active BeginDraw/EndDraw frame on `rt` with unit-DIP transform centered at slot center.
    unsafe {
        brush.SetColor(&d2d_color(fg, 1.0));
        match slot {
            ToolbarSlot::Grip => {
                for col in [-2.5f32, 2.5] {
                    for row in [-4.5f32, 0.0, 4.5] {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: pt(col, row),
                                radiusX: 1.35,
                                radiusY: 1.35,
                            },
                            brush,
                        );
                    }
                }
            }
            ToolbarSlot::ToggleCompact => {
                let geom = if snap.compact {
                    icons.chevron_expand.as_ref()
                } else {
                    icons.chevron_collapse.as_ref()
                };
                if let Some(g) = geom {
                    rt.DrawGeometry(g, brush, 1.7, stroke_style);
                }
            }
            ToolbarSlot::Item(item) => match item {
                ToolbarItem::Pen => {
                    if let Some(geom) = icons.pen_nib.as_ref() {
                        rt.DrawGeometry(geom, brush, 1.6, stroke_style);
                    }
                    rt.DrawLine(pt(1.5, -4.5), pt(4.5, -1.5), brush, 1.4, stroke_style);
                    rt.DrawLine(pt(-6.0, 6.0), pt(-3.0, 3.0), brush, 1.6, stroke_style);
                }
                ToolbarItem::Highlighter => {
                    if let Some(geom) = icons.highlighter_body.as_ref() {
                        rt.DrawGeometry(geom, brush, 1.6, stroke_style);
                    }
                    rt.DrawLine(pt(-5.5, 4.5), pt(-1.5, 4.5), brush, 2.0, stroke_style);
                    brush.SetColor(&d2d_color(
                        lerp_color(snap.active_color, COL_WHITE, 0.25),
                        0.95,
                    ));
                    rt.DrawLine(pt(-5.0, 7.0), pt(5.5, 7.0), brush, 2.0, stroke_style);
                }
                ToolbarItem::Eraser => {
                    if let Some(geom) = icons.eraser_block.as_ref() {
                        rt.DrawGeometry(geom, brush, 1.6, stroke_style);
                    }
                    rt.DrawLine(pt(-2.5, -2.2), pt(3.6, 0.9), brush, 1.4, stroke_style);
                    rt.DrawLine(pt(-5.0, 6.8), pt(6.0, 6.8), brush, 1.5, stroke_style);
                }
                ToolbarItem::Arrow => {
                    rt.DrawLine(pt(-5.8, 5.8), pt(5.5, -5.5), brush, 1.8, stroke_style);
                    if let Some(head) = icons.arrow_head.as_ref() {
                        rt.DrawGeometry(head, brush, 1.8, stroke_style);
                    }
                }
                ToolbarItem::Rect => {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: -6.5,
                            top: -5.0,
                            right: 6.5,
                            bottom: 5.0,
                        },
                        radiusX: 2.2,
                        radiusY: 2.2,
                    };
                    rt.DrawRoundedRectangle(&rr, brush, 1.7, stroke_style);
                }
                ToolbarItem::Ellipse => {
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 6.5,
                            radiusY: 4.8,
                        },
                        brush,
                        1.7,
                        stroke_style,
                    );
                }
                ToolbarItem::Line => {
                    rt.DrawLine(pt(-5.8, 5.8), pt(5.8, -5.8), brush, 1.8, stroke_style);
                }
                ToolbarItem::Text => {
                    rt.DrawLine(pt(-5.8, -5.5), pt(4.2, -5.5), brush, 1.8, stroke_style);
                    rt.DrawLine(pt(-5.8, -5.5), pt(-5.8, -3.8), brush, 1.6, stroke_style);
                    rt.DrawLine(pt(4.2, -5.5), pt(4.2, -3.8), brush, 1.6, stroke_style);
                    rt.DrawLine(pt(-0.8, -5.5), pt(-0.8, 5.5), brush, 1.8, stroke_style);
                    rt.DrawLine(pt(-2.8, 5.5), pt(1.2, 5.5), brush, 1.6, stroke_style);
                    brush.SetColor(&d2d_color(fg, 0.7));
                    rt.DrawLine(pt(6.4, -4.0), pt(6.4, 5.5), brush, 1.2, stroke_style);
                }
                ToolbarItem::StepBadge => {
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 7.0,
                            radiusY: 7.0,
                        },
                        brush,
                        1.6,
                        stroke_style,
                    );
                    rt.DrawLine(pt(-1.8, -2.0), pt(0.3, -3.6), brush, 1.5, stroke_style);
                    rt.DrawLine(pt(0.3, -3.6), pt(0.3, 3.6), brush, 1.6, stroke_style);
                    rt.DrawLine(pt(-1.8, 3.6), pt(2.4, 3.6), brush, 1.5, stroke_style);
                }
                ToolbarItem::Laser => {
                    brush.SetColor(&d2d_color(fg, 0.28));
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 5.0,
                            radiusY: 5.0,
                        },
                        brush,
                    );
                    brush.SetColor(&d2d_color(fg, 1.0));
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 2.5,
                            radiusY: 2.5,
                        },
                        brush,
                    );
                    for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                        rt.DrawLine(
                            pt(sx * 4.3, sy * 4.3),
                            pt(sx * 6.8, sy * 6.8),
                            brush,
                            1.5,
                            stroke_style,
                        );
                    }
                }
                ToolbarItem::Spotlight => {
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 6.5,
                            radiusY: 6.5,
                        },
                        brush,
                        1.6,
                        stroke_style,
                    );
                    brush.SetColor(&d2d_color(fg, 0.35));
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 4.0,
                            radiusY: 4.0,
                        },
                        brush,
                    );
                }
                ToolbarItem::BoardMode => {
                    let back_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: -3.5,
                            top: -6.2,
                            right: 7.2,
                            bottom: 2.6,
                        },
                        radiusX: 1.8,
                        radiusY: 1.8,
                    };
                    brush.SetColor(&d2d_color(fg, 0.45));
                    rt.DrawRoundedRectangle(&back_rr, brush, 1.3, stroke_style);

                    let front_rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: -7.0,
                            top: -2.8,
                            right: 4.5,
                            bottom: 6.2,
                        },
                        radiusX: 1.8,
                        radiusY: 1.8,
                    };
                    match snap.board_mode {
                        BoardMode::Whiteboard => {
                            brush.SetColor(&d2d_color(COL_WHITEBOARD_BG, 1.0));
                            rt.FillRoundedRectangle(&front_rr, brush);
                            brush.SetColor(&d2d_color(COL_WHITE, 0.95));
                            rt.DrawRoundedRectangle(&front_rr, brush, 1.3, stroke_style);
                            brush.SetColor(&d2d_color(COL_OBSIDIAN_BG, 0.9));
                            rt.DrawLine(pt(-4.5, 1.7), pt(2.0, 1.7), brush, 1.4, stroke_style);
                        }
                        BoardMode::Blackboard => {
                            brush.SetColor(&d2d_color(COL_BLACKBOARD_BG, 1.0));
                            rt.FillRoundedRectangle(&front_rr, brush);
                            brush.SetColor(&d2d_color(COL_CLICK_SKY, 0.95));
                            rt.DrawRoundedRectangle(&front_rr, brush, 1.4, stroke_style);
                            brush.SetColor(&d2d_color(COL_FG_BRIGHT, 0.9));
                            rt.DrawLine(pt(-4.5, 1.7), pt(2.0, 1.7), brush, 1.4, stroke_style);
                        }
                        BoardMode::Transparent | BoardMode::FrozenScreen => {
                            brush.SetColor(&d2d_color(COL_OBSIDIAN_BG, 0.9));
                            rt.FillRoundedRectangle(&front_rr, brush);
                            brush.SetColor(&d2d_color(fg, 1.0));
                            rt.DrawRoundedRectangle(&front_rr, brush, 1.5, stroke_style);
                            rt.DrawLine(pt(-4.5, 4.0), pt(2.0, -0.5), brush, 1.2, stroke_style);
                        }
                    }
                }
                ToolbarItem::GridStyle => {
                    for x in [-4.5f32, 0.0, 4.5] {
                        for y in [-4.5f32, 0.0, 4.5] {
                            rt.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: pt(x, y),
                                    radiusX: 1.1,
                                    radiusY: 1.1,
                                },
                                brush,
                            );
                        }
                    }
                }
                ToolbarItem::FreezeZoom => {
                    let lens_col = if snap.frozen { COL_FREEZE_AMBER } else { fg };
                    brush.SetColor(&d2d_color(lens_col, 1.0));
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(-1.6, -1.6),
                            radiusX: 5.1,
                            radiusY: 5.1,
                        },
                        brush,
                        1.7,
                        stroke_style,
                    );
                    rt.DrawLine(pt(2.2, 2.2), pt(6.5, 6.5), brush, 2.1, stroke_style);
                    rt.DrawLine(pt(-4.0, -1.6), pt(0.8, -1.6), brush, 1.1, stroke_style);
                    rt.DrawLine(pt(-2.8, -3.7), pt(-0.4, 0.5), brush, 1.1, stroke_style);
                    rt.DrawLine(pt(-0.4, -3.7), pt(-2.8, 0.5), brush, 1.1, stroke_style);
                }
                ToolbarItem::ColorCycle => {
                    let swatch = D2D1_ELLIPSE {
                        point: pt(0.0, 0.0),
                        radiusX: 6.4,
                        radiusY: 6.4,
                    };
                    brush.SetColor(&d2d_color(snap.active_color, 1.0));
                    rt.FillEllipse(&swatch, brush);
                    let ring_alpha = 0.40 + 0.60 * hover_t;
                    brush.SetColor(&d2d_color(COL_WHITE, ring_alpha));
                    rt.DrawEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 7.2,
                            radiusY: 7.2,
                        },
                        brush,
                        1.4 + 0.5 * hover_t,
                        stroke_style,
                    );
                }
                ToolbarItem::Undo => {
                    if let Some(geom) = icons.undo_arc.as_ref() {
                        rt.DrawGeometry(geom, brush, 1.7, stroke_style);
                    }
                    if let Some(head) = icons.undo_head.as_ref() {
                        rt.DrawGeometry(head, brush, 1.7, stroke_style);
                    }
                }
                ToolbarItem::Redo => {
                    if let Some(geom) = icons.redo_arc.as_ref() {
                        rt.DrawGeometry(geom, brush, 1.7, stroke_style);
                    }
                    if let Some(head) = icons.redo_head.as_ref() {
                        rt.DrawGeometry(head, brush, 1.7, stroke_style);
                    }
                }
                ToolbarItem::ClearBoard => {
                    rt.DrawLine(pt(-5.6, -4.0), pt(5.6, -4.0), brush, 1.7, stroke_style);
                    if let Some(handle) = icons.trash_handle.as_ref() {
                        rt.DrawGeometry(handle, brush, 1.5, stroke_style);
                    }
                    if let Some(body) = icons.trash_body.as_ref() {
                        rt.DrawGeometry(body, brush, 1.6, stroke_style);
                    }
                    rt.DrawLine(pt(-1.4, -1.2), pt(-1.1, 3.6), brush, 1.3, stroke_style);
                    rt.DrawLine(pt(1.4, -1.2), pt(1.1, 3.6), brush, 1.3, stroke_style);
                }
                ToolbarItem::PrevPage => {
                    rt.DrawLine(pt(2.5, -5.0), pt(-3.0, 0.0), brush, 1.8, stroke_style);
                    rt.DrawLine(pt(-3.0, 0.0), pt(2.5, 5.0), brush, 1.8, stroke_style);
                }
                ToolbarItem::NextPage => {
                    rt.DrawLine(pt(-2.5, -5.0), pt(3.0, 0.0), brush, 1.8, stroke_style);
                    rt.DrawLine(pt(3.0, 0.0), pt(-2.5, 5.0), brush, 1.8, stroke_style);
                }
                ToolbarItem::StealthCapture => {
                    let eye_col = if snap.excluded {
                        COL_STEALTH_EMERALD
                    } else {
                        fg
                    };
                    brush.SetColor(&d2d_color(eye_col, 1.0));
                    if let Some(eye_geom) = icons.eye_almond.as_ref() {
                        rt.DrawGeometry(eye_geom, brush, 1.6, stroke_style);
                    }
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(0.0, 0.0),
                            radiusX: 2.2,
                            radiusY: 2.2,
                        },
                        brush,
                    );
                    if snap.excluded {
                        rt.DrawLine(pt(-6.0, 5.5), pt(6.0, -5.5), brush, 1.8, stroke_style);
                    }
                }
                ToolbarItem::ClickThrough => {
                    let cur_col = if snap.click_through {
                        COL_CLICK_SKY
                    } else {
                        fg
                    };
                    brush.SetColor(&d2d_color(cur_col, 1.0));
                    if let Some(cursor) = icons.cursor_arrow.as_ref() {
                        rt.DrawGeometry(cursor, brush, 1.5, stroke_style);
                    }
                }
                ToolbarItem::HideOrQuit => {
                    rt.DrawLine(pt(-4.6, -4.6), pt(4.6, 4.6), brush, 1.8, stroke_style);
                    rt.DrawLine(pt(-4.6, 4.6), pt(4.6, -4.6), brush, 1.8, stroke_style);
                }
            },
        }
    }
}

unsafe fn build_polygon_geometry(
    factory: &ID2D1Factory,
    pts: &[Vector2],
    closed: bool,
) -> Option<ID2D1PathGeometry> {
    if pts.is_empty() {
        return None;
    }
    // SAFETY: Caller supplies a valid D2D1Factory; PathGeometry and GeometrySink are opened and closed cleanly.
    unsafe {
        let geom = factory.CreatePathGeometry().ok()?;
        let sink = geom.Open().ok()?;
        sink.BeginFigure(
            pts[0],
            if closed {
                D2D1_FIGURE_BEGIN_FILLED
            } else {
                D2D1_FIGURE_BEGIN_HOLLOW
            },
        );
        if pts.len() > 1 {
            sink.AddLines(&pts[1..]);
        }
        sink.EndFigure(if closed {
            D2D1_FIGURE_END_CLOSED
        } else {
            D2D1_FIGURE_END_OPEN
        });
        sink.Close().ok()?;
        Some(geom)
    }
}

unsafe fn build_undo_arc_geometry(
    factory: &ID2D1Factory,
    mirror_x: bool,
) -> Option<ID2D1PathGeometry> {
    let sx = if mirror_x { -1.0 } else { 1.0 };
    let pt = |dx: f32, dy: f32| Vector2 { X: dx * sx, Y: dy };
    // SAFETY: Caller supplies a valid D2D1Factory; PathGeometry is populated with quadratic curves and closed.
    unsafe {
        let geom = factory.CreatePathGeometry().ok()?;
        let sink = geom.Open().ok()?;
        sink.BeginFigure(pt(-5.8, -1.4), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
            point1: pt(0.5, -6.2),
            point2: pt(5.5, -1.5),
        });
        sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
            point1: pt(6.5, 4.2),
            point2: pt(0.8, 5.2),
        });
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close().ok()?;
        Some(geom)
    }
}

unsafe fn build_eye_geometry(factory: &ID2D1Factory) -> Option<ID2D1PathGeometry> {
    let pt = |dx: f32, dy: f32| Vector2 { X: dx, Y: dy };
    // SAFETY: Caller supplies a valid D2D1Factory; PathGeometry builds an almond eye silhouette cleanly.
    unsafe {
        let geom = factory.CreatePathGeometry().ok()?;
        let sink = geom.Open().ok()?;
        sink.BeginFigure(pt(-7.2, 0.0), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
            point1: pt(0.0, -6.2),
            point2: pt(7.2, 0.0),
        });
        sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT {
            point1: pt(0.0, 6.2),
            point2: pt(-7.2, 0.0),
        });
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close().ok()?;
        Some(geom)
    }
}

unsafe fn build_double_chevron_geometry(
    factory: &ID2D1Factory,
    left_pointing: bool,
) -> Option<ID2D1PathGeometry> {
    let sx = if left_pointing { -1.0 } else { 1.0 };
    let pt = |dx: f32, dy: f32| Vector2 { X: dx * sx, Y: dy };
    // SAFETY: Caller supplies a valid D2D1Factory; PathGeometry builds crisp double chevron (`»` / `«`).
    unsafe {
        let geom = factory.CreatePathGeometry().ok()?;
        let sink = geom.Open().ok()?;
        sink.BeginFigure(pt(-4.5, -4.5), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLines(&[pt(-0.5, 0.0), pt(-4.5, 4.5)]);
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.BeginFigure(pt(0.5, -4.5), D2D1_FIGURE_BEGIN_HOLLOW);
        sink.AddLines(&[pt(4.5, 0.0), pt(0.5, 4.5)]);
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close().ok()?;
        Some(geom)
    }
}

fn slot_gdi_label(slot: ToolbarSlot, snap: ToolbarPaintSnapshot) -> &'static str {
    match slot {
        ToolbarSlot::Grip => "::",
        ToolbarSlot::ToggleCompact => {
            if snap.compact {
                ">>"
            } else {
                "<<"
            }
        }
        ToolbarSlot::Item(item) => match item {
            ToolbarItem::Pen => "Pen",
            ToolbarItem::Highlighter => "Hi",
            ToolbarItem::Eraser => "Ers",
            ToolbarItem::Arrow => "Arr",
            ToolbarItem::Rect => "Rect",
            ToolbarItem::Ellipse => "Elp",
            ToolbarItem::Line => "Lin",
            ToolbarItem::Text => "Txt",
            ToolbarItem::StepBadge => "123",
            ToolbarItem::Laser => "Las",
            ToolbarItem::Spotlight => "Spt",
            ToolbarItem::BoardMode => match snap.board_mode {
                BoardMode::Transparent | BoardMode::FrozenScreen => "Brd",
                BoardMode::Whiteboard => "Wht",
                BoardMode::Blackboard => "Blk",
            },
            ToolbarItem::GridStyle => "Grd",
            ToolbarItem::FreezeZoom => "Frz",
            ToolbarItem::ColorCycle => "Col",
            ToolbarItem::Undo => "Undo",
            ToolbarItem::Redo => "Redo",
            ToolbarItem::ClearBoard => "Clr",
            ToolbarItem::PrevPage => "<Pg",
            ToolbarItem::NextPage => "Pg>",
            ToolbarItem::StealthCapture => "Eye",
            ToolbarItem::ClickThrough => "Clk",
            ToolbarItem::HideOrQuit => "X",
        },
    }
}

fn paint_toolbar_gdi_double_buffered(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    st: &ToolbarState,
    snap: ToolbarPaintSnapshot,
) {
    let (grip_w, btn_w, btn_h, total_w) =
        toolbar_dimensions_for_scale(st.slots.len(), st.dpi, st.config.scale);

    // SAFETY: Double-buffered GDI fallback rendering into an off-screen compatible DC before blitting to `hdc`.
    unsafe {
        let mem_dc = CreateCompatibleDC(Some(hdc));
        let mem_bmp = CreateCompatibleBitmap(hdc, total_w, btn_h);
        let prev_bmp = SelectObject(mem_dc, mem_bmp.into());

        let bg_brush = CreateSolidBrush(color_to_colorref(COL_OBSIDIAN_BG));
        let active_brush = CreateSolidBrush(color_to_colorref(COL_ACTIVE_COBALT));
        let hover_brush = CreateSolidBrush(color_to_colorref(COL_HOVER_GLASS));
        let stealth_brush = CreateSolidBrush(color_to_colorref(COL_STEALTH_EMERALD));
        let freeze_brush = CreateSolidBrush(color_to_colorref(COL_FREEZE_AMBER));
        let white_board_brush = CreateSolidBrush(color_to_colorref(COL_WHITEBOARD_BG));
        let black_board_brush = CreateSolidBrush(color_to_colorref(COL_BLACKBOARD_BG));
        let border_brush = CreateSolidBrush(color_to_colorref(COL_BORDER_SLATE));
        let danger_brush = CreateSolidBrush(color_to_colorref(COL_CLOSE_ROSE));

        let full = RECT {
            left: 0,
            top: 0,
            right: total_w,
            bottom: btn_h,
        };
        FillRect(mem_dc, &full, bg_brush);

        let font = GetStockObject(DEFAULT_GUI_FONT);
        let prev_font = SelectObject(mem_dc, font);
        let _ = SetBkMode(mem_dc, TRANSPARENT);

        for (i, &slot) in st.slots.iter().enumerate() {
            let (left_f, right_f) = slot_bounds_px(i, grip_w, btn_w);
            let left = left_f as i32;
            let right = right_f as i32;

            let mut cell = RECT {
                left: left + 2,
                top: 2,
                right: right - 2,
                bottom: btn_h - 2,
            };

            let is_active_tool = matches!(slot, ToolbarSlot::Item(item) if item_matches_tool(item, snap.active_tool))
                && is_tool_slot(slot);
            let mut text_color = color_to_colorref(COL_FG_BRIGHT);
            let ht = st.anim.hover_t.get(i).copied().unwrap_or(0.0);

            if is_active_tool {
                FillRect(mem_dc, &cell, active_brush);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::BoardMode))
                && snap.board_mode == BoardMode::Whiteboard
            {
                FillRect(mem_dc, &cell, white_board_brush);
                text_color = color_to_colorref(COL_OBSIDIAN_BG);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::BoardMode))
                && snap.board_mode == BoardMode::Blackboard
            {
                FillRect(mem_dc, &cell, black_board_brush);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::FreezeZoom)) && snap.frozen {
                FillRect(mem_dc, &cell, freeze_brush);
                text_color = color_to_colorref(COL_OBSIDIAN_BG);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::StealthCapture))
                && snap.excluded
            {
                FillRect(mem_dc, &cell, stealth_brush);
                text_color = color_to_colorref(COL_OBSIDIAN_BG);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::ClickThrough))
                && snap.click_through
            {
                FillRect(mem_dc, &cell, active_brush);
            } else if matches!(slot, ToolbarSlot::Item(ToolbarItem::HideOrQuit)) {
                FillRect(mem_dc, &cell, danger_brush);
            } else if ht > 0.25 {
                FillRect(mem_dc, &cell, hover_brush);
            }

            if matches!(slot, ToolbarSlot::Item(ToolbarItem::ColorCycle)) {
                let swatch_h = scale_px_with(6, st.dpi, st.config.scale);
                let swatch_rect = RECT {
                    left: cell.left + 4,
                    top: cell.bottom - swatch_h - 2,
                    right: cell.right - 4,
                    bottom: cell.bottom - 2,
                };
                let swatch_brush = CreateSolidBrush(color_to_colorref(snap.active_color));
                FillRect(mem_dc, &swatch_rect, swatch_brush);
                let _ = DeleteObject(swatch_brush.into());
                FrameRect(mem_dc, &swatch_rect, border_brush);
                cell.bottom -= swatch_h + 2;
            }

            if i > 0 && is_divider_before(&st.slots, i) {
                let div = RECT {
                    left,
                    top: 5,
                    right: left + 1,
                    bottom: btn_h - 5,
                };
                FillRect(mem_dc, &div, border_brush);
            }

            let label = slot_gdi_label(slot, snap);
            let _ = SetTextColor(mem_dc, text_color);
            let mut wide: Vec<u16> = label.encode_utf16().collect();
            let _ = DrawTextW(
                mem_dc,
                &mut wide,
                &mut cell,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }

        FrameRect(mem_dc, &full, border_brush);
        let _ = BitBlt(hdc, 0, 0, total_w, btn_h, Some(mem_dc), 0, 0, SRCCOPY);

        let _ = SelectObject(mem_dc, prev_font);
        let _ = SelectObject(mem_dc, prev_bmp);
        let _ = DeleteObject(mem_bmp.into());
        let _ = DeleteDC(mem_dc);
        let _ = DeleteObject(bg_brush.into());
        let _ = DeleteObject(active_brush.into());
        let _ = DeleteObject(hover_brush.into());
        let _ = DeleteObject(stealth_brush.into());
        let _ = DeleteObject(freeze_brush.into());
        let _ = DeleteObject(white_board_brush.into());
        let _ = DeleteObject(black_board_brush.into());
        let _ = DeleteObject(border_brush.into());
        let _ = DeleteObject(danger_brush.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use capink_core::MonitorId;
    use std::collections::HashSet;

    #[test]
    fn color_to_colorref_packs_bgr_bytes() {
        assert_eq!(
            color_to_colorref(ColorRgba::new(0x12, 0x34, 0x56, 0xFF)),
            COLORREF(0x0056_3412)
        );
        assert_eq!(
            color_to_colorref(ColorRgba::new(0xFF, 0x00, 0x80, 0x40)),
            COLORREF(0x0080_00FF)
        );
    }

    #[test]
    fn compact_default_pill_is_328x36_dip_and_expands_cleanly() {
        let mut cfg = ToolbarConfig::default();
        assert!(cfg.compact);
        let compact_slots = build_slots(&cfg);
        assert_eq!(compact_slots.len(), 9);
        assert_eq!(compact_slots[0], ToolbarSlot::Grip);
        assert_eq!(compact_slots[8], ToolbarSlot::ToggleCompact);

        let (grip_w, btn_w, btn_h, total_w) = toolbar_dimensions_for(compact_slots.len(), 96);
        assert_eq!((grip_w, btn_w, btn_h, total_w), (24, 38, 36, 328));

        cfg.compact = false;
        let full_slots = build_slots(&cfg);
        assert_eq!(full_slots.len(), 18);
        let (_, _, full_h, full_w) = toolbar_dimensions_for(full_slots.len(), 96);
        assert_eq!((full_w, full_h), (24 + 17 * 38, 36));
    }

    #[test]
    fn toolbar_dpi_scaling_and_button_hit_testing_align() {
        let slots = build_slots(&ToolbarConfig::default());
        for dpi in [0u32, 72, 96, 120, 144, 192, 384] {
            let (grip_w, btn_w, btn_h, total_w) = toolbar_dimensions_for(slots.len(), dpi);
            assert!(grip_w > 0);
            assert!(btn_w > 0);
            assert!(btn_h > 0);
            assert_eq!(total_w, grip_w + (slots.len() - 1) as i32 * btn_w);

            for x in -5..=(total_w + 50) {
                let idx = hit_test_slot_index(x, slots.len(), dpi, 1.0);
                let expected = if x < grip_w {
                    0
                } else {
                    1 + ((x - grip_w) / btn_w).clamp(0, (slots.len() - 2) as i32) as usize
                };
                assert_eq!(idx, expected, "mismatch at x={x}, dpi={dpi}");
            }
        }
    }

    #[test]
    fn compute_toolbar_origin_for_dims_has_zero_right_alignment_drift_at_175_dpi() {
        let zenbook = MonitorRect::with_physical_bounds(
            MonitorId(1),
            0,
            0,
            1646,
            1029,
            0,
            0,
            2880,
            1800,
            1.75,
        )
        .unwrap();
        let dpi = (1.75_f32 * 96.0).round() as u32;
        let (_, _, tb_h, tb_w) = toolbar_dimensions_for(9, dpi);
        let margin = (24.0_f32 * 1.75_f32).round() as i32;

        let (rx, ry) =
            compute_toolbar_origin_for_dims(zenbook, ToolbarPosition::BottomRight, tb_w, tb_h);
        assert_eq!(rx + tb_w + margin, 2880);
        assert_eq!(ry + tb_h + margin, 1800);
    }

    #[test]
    fn toolbar_anim_state_hover_press_slide_and_alpha_reentry_work() {
        let cfg = ToolbarConfig {
            compact: false,
            ..Default::default()
        };
        let slots = build_slots(&cfg);
        let mut anim = ToolbarAnimState::new(&slots, ToolKind::Pen, 96, 1.0);
        assert!(!anim.is_animating());
        assert!(!anim.step(0.016));

        let pen_idx = tool_slot_index(&slots, ToolKind::Pen).unwrap();
        let laser_idx = tool_slot_index(&slots, ToolKind::Laser).unwrap();
        let slot_pen_x = slot_left_px(pen_idx, 96, 1.0);
        let slot_laser_x = slot_left_px(laser_idx, 96, 1.0);
        assert_eq!(anim.active_pill_idx, Some(pen_idx));
        assert!((anim.active_pill_x - slot_pen_x).abs() < 1e-5);
        assert!((anim.active_pill_alpha - 1.0).abs() < 1e-5);

        // Hover ramp up to 1.0 then decay back to 0.0
        anim.set_hover(Some(2));
        assert!(anim.is_animating());
        for _ in 0..120 {
            if !anim.step(0.016) {
                break;
            }
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.hover_t[2], 1.0);
        assert_eq!(anim.hover_t[0], 0.0);

        anim.set_hover(None);
        assert!(anim.is_animating());
        for _ in 0..120 {
            if !anim.step(0.016) {
                break;
            }
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.hover_t[2], 0.0);

        // Active pill slide from Pen to Laser without overshoot
        anim.set_active_tool(&slots, ToolKind::Laser, 96, 1.0);
        assert_eq!(anim.active_pill_idx, Some(laser_idx));
        assert_eq!(anim.target_pill_x, slot_laser_x);
        assert!(anim.is_animating());

        let mut prev_x = anim.active_pill_x;
        let mut steps = 0;
        while anim.step(0.016) {
            steps += 1;
            assert!(anim.active_pill_x >= prev_x - 1e-5);
            assert!(anim.active_pill_x <= slot_laser_x + 1e-5);
            prev_x = anim.active_pill_x;
            assert!(steps < 240);
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.active_pill_x, slot_laser_x);

        // Regression test: switching to Line/Ellipse/Spotlight fades pill alpha to 0,
        // and returning to Laser/Pen MUST restore active_pill_alpha back to 1.0!
        anim.set_active_tool(&slots, ToolKind::Spotlight, 96, 1.0);
        assert_eq!(anim.active_pill_idx, None);
        for _ in 0..120 {
            if !anim.step(0.016) {
                break;
            }
        }
        assert_eq!(anim.active_pill_alpha, 0.0);

        anim.set_active_tool(&slots, ToolKind::Laser, 96, 1.0);
        assert_eq!(anim.active_pill_idx, Some(laser_idx));
        assert_eq!(anim.active_pill_x, slot_laser_x);
        for _ in 0..120 {
            if !anim.step(0.016) {
                break;
            }
        }
        assert_eq!(anim.active_pill_alpha, 1.0);

        // Tactile press compression and release back to 0.0
        anim.set_pressed(Some(4));
        assert!(anim.is_animating());
        for _ in 0..120 {
            if !anim.step(0.016) {
                break;
            }
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.press_t[4], 1.0);

        anim.set_pressed(None);
        assert!(anim.is_animating());
        for _ in 0..120 {
            if !anim.step(0.016) {
                break;
            }
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.press_t[4], 0.0);
        assert!(!anim.step(0.016));
    }

    #[test]
    fn toolbar_color_interpolation_and_all_slot_tooltips_are_distinct_and_non_empty() {
        let a = ColorRgba::new(10, 20, 100, 0);
        let b = ColorRgba::new(110, 220, 200, 200);

        assert_eq!(lerp_color(a, b, 0.0), a);
        assert_eq!(lerp_color(a, b, 1.0), b);
        assert_eq!(lerp_color(a, b, 0.5), ColorRgba::new(60, 120, 150, 100));
        assert_eq!(lerp_color(a, b, -1.0), a);
        assert_eq!(lerp_color(a, b, 2.0), b);

        let all_items = [
            ToolbarItem::Pen,
            ToolbarItem::Highlighter,
            ToolbarItem::Eraser,
            ToolbarItem::Arrow,
            ToolbarItem::Rect,
            ToolbarItem::Ellipse,
            ToolbarItem::Line,
            ToolbarItem::Text,
            ToolbarItem::StepBadge,
            ToolbarItem::Laser,
            ToolbarItem::Spotlight,
            ToolbarItem::BoardMode,
            ToolbarItem::GridStyle,
            ToolbarItem::FreezeZoom,
            ToolbarItem::ColorCycle,
            ToolbarItem::Undo,
            ToolbarItem::Redo,
            ToolbarItem::ClearBoard,
            ToolbarItem::PrevPage,
            ToolbarItem::NextPage,
            ToolbarItem::StealthCapture,
            ToolbarItem::ClickThrough,
            ToolbarItem::HideOrQuit,
        ];

        let mut seen = HashSet::new();
        for tip in [
            button_tooltip_for_slot(&ToolbarSlot::Grip, true),
            button_tooltip_for_slot(&ToolbarSlot::ToggleCompact, true),
            button_tooltip_for_slot(&ToolbarSlot::ToggleCompact, false),
        ] {
            assert!(!tip.is_empty());
            assert!(seen.insert(tip));
        }
        for item in all_items {
            let tip = button_tooltip_for_slot(&ToolbarSlot::Item(item), true);
            assert!(!tip.is_empty(), "empty tooltip for {item:?}");
            assert!(seen.insert(tip), "duplicate tooltip {tip:?}");
        }
        assert_eq!(seen.len(), 26);
    }
}
