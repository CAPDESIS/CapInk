use crate::{CaptureVisibility, PlatformError};
use capink_core::{BoardMode, CapInkEngine, ColorRgba, ToolKind};
use parking_lot::Mutex;
use std::mem::size_of;
use std::sync::Arc;
use windows::Win32::Foundation::{
    COLORREF, D2DERR_RECREATE_TARGET, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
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
    EndPaint, FillRect, FrameRect, GetStockObject, InvalidateRect, PAINTSTRUCT, SRCCOPY,
    ScreenToClient, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, GWLP_USERDATA, GetWindowLongPtrW, HTCAPTION,
    HWND_TOPMOST, IDC_HAND, KillTimer, LoadCursorW, MA_NOACTIVATE, PostMessageW, RegisterClassW,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetTimer,
    SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow, WDA_EXCLUDEFROMCAPTURE,
    WDA_NONE, WM_APP, WM_CREATE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_TIMER,
    WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;
use windows_numerics::{Matrix3x2, Vector2};

/// Window message sent from OS to suppress touch flicks/hold-right-click on toolbar.
const WM_TABLET_QUERYSYSTEMGESTURESTATUS: u32 = 0x02CC;

/// Shared custom messages posted from toolbar to `overlay_hwnd`.
pub(crate) const WM_APP_SYNC_AND_RENDER: u32 = WM_APP + 1;
pub(crate) const WM_APP_EXEC_ACTION: u32 = WM_APP + 2;

pub(crate) const EXEC_ACTION_TOGGLE_FREEZE_ZOOM: usize = 1;
pub(crate) const EXEC_ACTION_TOGGLE_OVERLAY: usize = 2;
pub(crate) const EXEC_ACTION_QUIT: usize = 3;

const BASE_GRIP_W: i32 = 24;
const BASE_BTN_W: i32 = 38;
const BASE_BTN_H: i32 = 36;
const ACTION_BUTTON_COUNT: i32 = 16;
const SLOT_COUNT: usize = 17;

const TIMER_TOOLBAR_ANIM: usize = 1;
const ANIM_TIMER_MS: u32 = 16;
const ANIM_SETTLE_EPS: f32 = 0.002;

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

/// Pure animation state machine for toolbar hover, press, and active-tool pill transitions.
#[derive(Debug, Clone)]
pub(crate) struct ToolbarAnimState {
    pub(crate) hovered_btn: Option<i32>,
    pub(crate) hover_t: [f32; SLOT_COUNT],
    pub(crate) pressed_btn: Option<i32>,
    pub(crate) press_t: [f32; SLOT_COUNT],
    pub(crate) active_tool_idx: i32,
    pub(crate) active_pill_x: f32,
    pub(crate) target_pill_x: f32,
    pub(crate) active_pill_alpha: f32,
    target_pill_alpha: f32,
    active_pill_vel: f32,
}

impl ToolbarAnimState {
    /// Creates a settled `ToolbarAnimState` for the given initial tool button index (`1..=8`) and DPI.
    pub(crate) fn new(initial_tool_idx: i32, dpi: u32) -> Self {
        let valid_tool = (1..=8).contains(&initial_tool_idx);
        let idx = if valid_tool { initial_tool_idx } else { 1 };
        let initial_x = slot_left_px(idx, dpi);
        let alpha = if valid_tool { 1.0 } else { 0.0 };
        Self {
            hovered_btn: None,
            hover_t: [0.0; SLOT_COUNT],
            pressed_btn: None,
            press_t: [0.0; SLOT_COUNT],
            active_tool_idx: idx,
            active_pill_x: initial_x,
            target_pill_x: initial_x,
            active_pill_alpha: alpha,
            target_pill_alpha: alpha,
            active_pill_vel: 0.0,
        }
    }

    pub(crate) fn set_hover(&mut self, idx: Option<i32>) {
        self.hovered_btn = idx.filter(|&i| (0..SLOT_COUNT as i32).contains(&i));
    }

    pub(crate) fn set_pressed(&mut self, idx: Option<i32>) {
        self.pressed_btn = idx.filter(|&i| (0..SLOT_COUNT as i32).contains(&i));
    }

    pub(crate) fn set_active_tool(&mut self, tool: ToolKind, dpi: u32) {
        if let Some(idx) = tool_to_button_idx(tool) {
            self.active_tool_idx = idx;
            self.target_pill_x = slot_left_px(idx, dpi);
            self.target_pill_alpha = 1.0;
        } else {
            self.target_pill_alpha = 0.0;
        }
    }

    pub(crate) fn sync_dpi(&mut self, dpi: u32) {
        let next_x = slot_left_px(self.active_tool_idx, dpi);
        self.target_pill_x = next_x;
        self.active_pill_x = next_x;
        self.active_pill_vel = 0.0;
    }

    pub(crate) fn is_animating(&self) -> bool {
        for i in 0..SLOT_COUNT {
            let h_target = if self.hovered_btn == Some(i as i32) {
                1.0
            } else {
                0.0
            };
            if (self.hover_t[i] - h_target).abs() > ANIM_SETTLE_EPS {
                return true;
            }
            let p_target = if self.pressed_btn == Some(i as i32) {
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

        for i in 0..SLOT_COUNT {
            let h_target = if self.hovered_btn == Some(i as i32) {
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

            let p_target = if self.pressed_btn == Some(i as i32) {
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

/// Returns a concise human-readable tooltip label for each of the 17 toolbar slots (`0..=16`).
#[allow(dead_code)]
pub(crate) fn button_tooltip(idx: i32) -> &'static str {
    match idx {
        0 => "Move Toolbar",
        1 => "Pen",
        2 => "Highlighter",
        3 => "Eraser",
        4 => "Arrow",
        5 => "Rectangle",
        6 => "Text",
        7 => "Step Badge",
        8 => "Laser Pointer",
        9 => "Board Mode",
        10 => "Freeze + Zoom",
        11 => "Cycle Color",
        12 => "Undo",
        13 => "Clear Board",
        14 => "Hide from Capture",
        15 => "Click-Through",
        16 => "Hide / Quit",
        _ => "",
    }
}

#[inline]
fn tool_to_button_idx(tool: ToolKind) -> Option<i32> {
    match tool {
        ToolKind::Pen => Some(1),
        ToolKind::Highlighter => Some(2),
        ToolKind::EraserStroke | ToolKind::EraserArea => Some(3),
        ToolKind::Arrow => Some(4),
        ToolKind::Rect => Some(5),
        ToolKind::TextBlock => Some(6),
        ToolKind::StepBadge => Some(7),
        ToolKind::Laser => Some(8),
        ToolKind::Line | ToolKind::Ellipse | ToolKind::Spotlight => None,
    }
}

struct ToolbarState {
    engine: Arc<Mutex<CapInkEngine>>,
    overlay_hwnd: HWND,
    visibility: CaptureVisibility,
    palette: Vec<ColorRgba>,
    dpi: u32,
    anim: ToolbarAnimState,
    timer_active: bool,
    tracking_mouse_leave: bool,
    d2d_factory: Option<ID2D1Factory>,
    d2d_target: Option<ID2D1HwndRenderTarget>,
    d2d_brush: Option<ID2D1SolidColorBrush>,
    round_stroke: Option<ID2D1StrokeStyle>,
}

pub struct ToolbarWindow {
    pub hwnd: HWND,
}

#[inline]
fn scale_px(dip: i32, dpi: u32) -> i32 {
    ((dip as f32) * (dpi.max(96) as f32 / 96.0))
        .round()
        .max(1.0) as i32
}

#[inline]
fn toolbar_dimensions(dpi: u32) -> (i32, i32, i32, i32) {
    let grip_w = scale_px(BASE_GRIP_W, dpi);
    let btn_w = scale_px(BASE_BTN_W, dpi);
    let btn_h = scale_px(BASE_BTN_H, dpi);
    let total_w = grip_w + ACTION_BUTTON_COUNT * btn_w;
    (grip_w, btn_w, btn_h, total_w)
}

#[inline]
fn slot_left_px(idx: i32, dpi: u32) -> f32 {
    let (grip_w, btn_w, _, _) = toolbar_dimensions(dpi);
    if idx <= 0 {
        0.0
    } else {
        (grip_w + (idx.clamp(1, ACTION_BUTTON_COUNT) - 1) * btn_w) as f32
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

impl ToolbarWindow {
    pub fn create(
        hinstance: HINSTANCE,
        engine: Arc<Mutex<CapInkEngine>>,
        overlay_hwnd: HWND,
        visibility: CaptureVisibility,
    ) -> Result<Self, PlatformError> {
        Self::create_with_options(
            hinstance,
            engine,
            overlay_hwnd,
            visibility,
            ColorRgba::default_palette().to_vec(),
            32,
            32,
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
        let palette = if palette.is_empty() {
            ColorRgba::default_palette().to_vec()
        } else {
            palette
        };

        let initial_tool = engine.lock().active_tool;
        let initial_tool_idx = tool_to_button_idx(initial_tool).unwrap_or(0);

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
            let (_, _, btn_h, total_w) = toolbar_dimensions(initial_dpi);
            let (d2d_factory, round_stroke) = create_d2d_factory_and_stroke();

            // Ownership (`Option<Box<ToolbarState>>`) guarantees zero leaks even if `CreateWindowExW` fails.
            let mut init_state = Some(Box::new(ToolbarState {
                engine,
                overlay_hwnd,
                visibility,
                palette,
                dpi: initial_dpi,
                anim: ToolbarAnimState::new(initial_tool_idx, initial_dpi),
                timer_active: false,
                tracking_mouse_leave: false,
                d2d_factory,
                d2d_target: None,
                d2d_brush: None,
                round_stroke,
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

            let live_dpi = GetDpiForWindow(hwnd).max(96);
            if live_dpi != initial_dpi {
                let (_, _, h2, w2) = toolbar_dimensions(live_dpi);
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    0,
                    0,
                    w2,
                    h2,
                    SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }

            apply_capture_visibility(hwnd, visibility);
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

pub(crate) fn hit_test_button_index(x: i32, dpi: u32) -> i32 {
    let (grip_w, btn_w, _, _) = toolbar_dimensions(dpi);
    if x < grip_w {
        0
    } else {
        1 + ((x - grip_w) / btn_w).clamp(0, ACTION_BUTTON_COUNT - 1)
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
                    boxed.anim.sync_dpi(live_dpi);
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
            let (grip_w, _, btn_h, _) = toolbar_dimensions(st.dpi);
            if pt.x >= 0 && pt.x < grip_w && pt.y >= 0 && pt.y < btn_h {
                return LRESULT(HTCAPTION as isize);
            }
            // SAFETY: Forwarding non-grip hit-testing to default Win32 proc.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_DPICHANGED => {
            let new_dpi = ((wparam.0 & 0xFFFF) as u32).max(96);
            st.dpi = new_dpi;
            st.anim.sync_dpi(new_dpi);
            let (_, _, h, w) = toolbar_dimensions(new_dpi);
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
            let idx = hit_test_button_index(x, st.dpi);
            if st.anim.hovered_btn != Some(idx) {
                st.anim.set_hover(Some(idx));
                sync_toolbar_timer(hwnd, st);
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
            st.anim.set_pressed(None);
            sync_toolbar_timer(hwnd, st);
            // SAFETY: Repainting hover/press fade-out cleanly.
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let idx = hit_test_button_index(x, st.dpi);
            st.anim.set_pressed(Some(idx));
            // SAFETY: Querying instantaneous Shift state for Quit vs Hide toolbar action.
            let shift_held = unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 };

            let mut post_exec: Option<usize> = None;
            let active_tool_after = {
                let mut eng = st.engine.lock();
                match idx {
                    1 => eng.active_tool = ToolKind::Pen,
                    2 => eng.active_tool = ToolKind::Highlighter,
                    3 => eng.active_tool = ToolKind::EraserStroke,
                    4 => eng.active_tool = ToolKind::Arrow,
                    5 => eng.active_tool = ToolKind::Rect,
                    6 => eng.active_tool = ToolKind::TextBlock,
                    7 => eng.active_tool = ToolKind::StepBadge,
                    8 => eng.active_tool = ToolKind::Laser,
                    9 => {
                        let next = match eng.doc.mode {
                            BoardMode::Transparent => BoardMode::Whiteboard,
                            BoardMode::Whiteboard => BoardMode::Blackboard,
                            BoardMode::Blackboard | BoardMode::FrozenScreen => {
                                BoardMode::Transparent
                            }
                        };
                        eng.set_board_mode(next);
                    }
                    10 => {
                        post_exec = Some(EXEC_ACTION_TOGGLE_FREEZE_ZOOM);
                    }
                    11 => {
                        let pos = st
                            .palette
                            .iter()
                            .position(|&c| c == eng.active_color)
                            .unwrap_or(0);
                        eng.active_color = st.palette[(pos + 1) % st.palette.len()];
                    }
                    12 => {
                        let _ = eng.undo();
                    }
                    13 => {
                        eng.clear();
                    }
                    14 => {
                        st.visibility = match st.visibility {
                            CaptureVisibility::ExcludedFromCapture => {
                                CaptureVisibility::VisibleInCapture
                            }
                            CaptureVisibility::VisibleInCapture => {
                                CaptureVisibility::ExcludedFromCapture
                            }
                        };
                        eng.toolbar_excluded_from_capture =
                            matches!(st.visibility, CaptureVisibility::ExcludedFromCapture);
                        apply_capture_visibility(hwnd, st.visibility);
                    }
                    15 => {
                        eng.click_through = !eng.click_through;
                    }
                    16 => {
                        post_exec = Some(if shift_held {
                            EXEC_ACTION_QUIT
                        } else {
                            EXEC_ACTION_TOGGLE_OVERLAY
                        });
                    }
                    _ => {}
                }
                eng.active_tool
            };

            st.anim.set_active_tool(active_tool_after, st.dpi);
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
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            st.anim.set_pressed(None);
            sync_toolbar_timer(hwnd, st);
            // SAFETY: Repainting tactile release spring.
            unsafe {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_TOOLBAR_ANIM {
                let _ = st.anim.step(0.016);
                // SAFETY: Requesting repaint for current animation frame.
                unsafe {
                    let _ = InvalidateRect(Some(hwnd), None, false);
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
}

fn ensure_d2d_resources(hwnd: HWND, st: &mut ToolbarState, width: u32, height: u32) -> bool {
    let Some(factory) = st.d2d_factory.as_ref() else {
        return false;
    };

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
        // SAFETY: Verifying cached render target pixel dimensions match current DPI size.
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
        ToolbarPaintSnapshot {
            active_tool: eng.active_tool,
            active_color: eng.active_color,
            board_mode: eng.doc.mode,
            click_through: eng.click_through,
            frozen: eng.frozen_frame.is_some() || eng.zoom_scale > 1.05,
            excluded: eng.toolbar_excluded_from_capture,
        }
    };

    // Sync active tool pill smoothly even if changed via hotkey/OSC/tray.
    let expected_idx = tool_to_button_idx(snap.active_tool);
    if expected_idx != Some(st.anim.active_tool_idx)
        || (expected_idx.is_none() && st.anim.active_pill_alpha > ANIM_SETTLE_EPS)
    {
        st.anim.set_active_tool(snap.active_tool, st.dpi);
        sync_toolbar_timer(hwnd, st);
    }

    let (_, _, btn_h, total_w) = toolbar_dimensions(st.dpi);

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
    let Some(factory) = st.d2d_factory.as_ref().cloned() else {
        return false;
    };
    let stroke_style = st.round_stroke.as_ref();

    let (grip_w, btn_w, btn_h, total_w) = toolbar_dimensions(st.dpi);
    let s = st.dpi.max(96) as f32 / 96.0;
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

        // Group dividers separating grip, drawing tools, board/color, utilities, and close
        brush.SetColor(&d2d_color(COL_DIVIDER, 0.9));
        for div_slot in [1usize, 9, 12, 16] {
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

        let inset = 3.0 * s;
        let pill_r = 6.0 * s;

        // Per-slot hover glass pills and status badges
        for (i, &ht) in st.anim.hover_t.iter().enumerate() {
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

            if i == 16 {
                let tint_alpha = 0.14 + 0.72 * ht;
                brush.SetColor(&d2d_color(COL_CLOSE_ROSE, tint_alpha));
                rt.FillRoundedRectangle(&cell, &brush);
            } else if ht > 0.002 {
                brush.SetColor(&d2d_color(COL_HOVER_GLASS, 0.95 * ht));
                rt.FillRoundedRectangle(&cell, &brush);
            }

            // Status rings / badges for toggleable slots
            if i == 10 && snap.frozen {
                brush.SetColor(&d2d_color(COL_FREEZE_AMBER, 0.18));
                rt.FillRoundedRectangle(&cell, &brush);
                brush.SetColor(&d2d_color(COL_FREEZE_AMBER, 0.92));
                rt.DrawRoundedRectangle(&cell, &brush, 1.3 * s, None);
            } else if i == 14 && snap.excluded {
                brush.SetColor(&d2d_color(COL_STEALTH_EMERALD, 0.22));
                rt.FillRoundedRectangle(&cell, &brush);
                brush.SetColor(&d2d_color(COL_STEALTH_EMERALD, 0.85));
                rt.DrawRoundedRectangle(&cell, &brush, 1.2 * s, None);
            } else if i == 15 && snap.click_through {
                brush.SetColor(&d2d_color(COL_CLICK_SKY, 0.22));
                rt.FillRoundedRectangle(&cell, &brush);
                brush.SetColor(&d2d_color(COL_CLICK_SKY, 0.85));
                rt.DrawRoundedRectangle(&cell, &brush, 1.2 * s, None);
            }
        }

        // Sliding cobalt active tool pill across slots 1..=8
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

        // Render geometric Direct2D vector icons for all 17 slots with tactile press scale
        for i in 0..SLOT_COUNT {
            let (left, right) = slot_bounds_px(i, grip_w, btn_w);
            let cx = 0.5 * (left + right);
            let cy = 0.5 * h_f;
            let press_scale = 1.0 - 0.08 * st.anim.press_t[i];
            if (press_scale - 1.0).abs() > 0.0005 {
                rt.SetTransform(&Matrix3x2::scale_around(
                    press_scale,
                    press_scale,
                    Vector2 { X: cx, Y: cy },
                ));
            } else {
                rt.SetTransform(&Matrix3x2::identity());
            }

            let is_active_tool =
                tool_to_button_idx(snap.active_tool) == Some(i as i32) && (1..=8).contains(&i);
            let base_fg = if i == 0 {
                lerp_color(COL_FG_MUTED, COL_FG_ICON, st.anim.hover_t[i])
            } else if is_active_tool {
                COL_WHITE
            } else if i == 16 {
                lerp_color(
                    ColorRgba::new(0xFD, 0xA4, 0xAF, 0xFF),
                    COL_WHITE,
                    st.anim.hover_t[i],
                )
            } else {
                lerp_color(COL_FG_ICON, COL_FG_BRIGHT, st.anim.hover_t[i])
            };

            draw_slot_icon_d2d(
                &rt,
                &factory,
                &brush,
                stroke_style,
                i,
                cx,
                cy,
                s,
                base_fg,
                st.anim.hover_t[i],
                snap,
            );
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
    factory: &ID2D1Factory,
    brush: &ID2D1SolidColorBrush,
    stroke_style: Option<&ID2D1StrokeStyle>,
    slot: usize,
    cx: f32,
    cy: f32,
    s: f32,
    fg: ColorRgba,
    hover_t: f32,
    snap: ToolbarPaintSnapshot,
) {
    let pt = |dx: f32, dy: f32| Vector2 {
        X: cx + dx * s,
        Y: cy + dy * s,
    };
    let sw = |w: f32| (w * s).max(1.0);

    // SAFETY: Caller holds an active BeginDraw/EndDraw frame on `rt` with live `factory`, `brush`, and `stroke_style`.
    unsafe {
        brush.SetColor(&d2d_color(fg, 1.0));
        match slot {
            0 => {
                // 2x3 6-dot drag grip
                for col in [-2.5f32, 2.5] {
                    for row in [-4.5f32, 0.0, 4.5] {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: pt(col, row),
                                radiusX: 1.35 * s,
                                radiusY: 1.35 * s,
                            },
                            brush,
                        );
                    }
                }
            }
            1 => {
                // Pen nib (angled diagonal nib)
                if let Some(geom) = build_polygon_geometry(
                    factory,
                    &[
                        pt(-6.0, 6.0),
                        pt(-4.5, 1.5),
                        pt(3.5, -6.5),
                        pt(6.5, -3.5),
                        pt(-1.5, 4.5),
                    ],
                    true,
                ) {
                    rt.DrawGeometry(&geom, brush, sw(1.6), stroke_style);
                }
                rt.DrawLine(pt(1.5, -4.5), pt(4.5, -1.5), brush, sw(1.4), stroke_style);
                rt.DrawLine(pt(-6.0, 6.0), pt(-3.0, 3.0), brush, sw(1.6), stroke_style);
            }
            2 => {
                // Highlighter chisel + highlight bar
                if let Some(geom) = build_polygon_geometry(
                    factory,
                    &[
                        pt(-5.5, 4.0),
                        pt(-3.5, 0.5),
                        pt(3.0, -6.0),
                        pt(6.5, -2.5),
                        pt(0.0, 4.0),
                    ],
                    true,
                ) {
                    rt.DrawGeometry(&geom, brush, sw(1.6), stroke_style);
                }
                rt.DrawLine(pt(-5.5, 4.5), pt(-1.5, 4.5), brush, sw(2.0), stroke_style);
                brush.SetColor(&d2d_color(
                    lerp_color(snap.active_color, COL_WHITE, 0.25),
                    0.95,
                ));
                rt.DrawLine(pt(-5.0, 7.0), pt(5.5, 7.0), brush, sw(2.0), stroke_style);
            }
            3 => {
                // Bevelled eraser block + wipe baseline
                if let Some(geom) = build_polygon_geometry(
                    factory,
                    &[pt(-6.0, 2.2), pt(-1.0, -5.0), pt(6.0, -1.5), pt(1.0, 5.7)],
                    true,
                ) {
                    rt.DrawGeometry(&geom, brush, sw(1.6), stroke_style);
                }
                rt.DrawLine(pt(-2.5, -2.2), pt(3.6, 0.9), brush, sw(1.4), stroke_style);
                rt.DrawLine(pt(-5.0, 6.8), pt(6.0, 6.8), brush, sw(1.5), stroke_style);
            }
            4 => {
                // Diagonal vector arrow
                rt.DrawLine(pt(-5.8, 5.8), pt(5.5, -5.5), brush, sw(1.8), stroke_style);
                if let Some(head) = build_polygon_geometry(
                    factory,
                    &[pt(0.5, -5.5), pt(5.5, -5.5), pt(5.5, -0.5)],
                    false,
                ) {
                    rt.DrawGeometry(&head, brush, sw(1.8), stroke_style);
                }
            }
            5 => {
                // Rounded rectangle tool
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cx - 6.5 * s,
                        top: cy - 5.0 * s,
                        right: cx + 6.5 * s,
                        bottom: cy + 5.0 * s,
                    },
                    radiusX: 2.2 * s,
                    radiusY: 2.2 * s,
                };
                rt.DrawRoundedRectangle(&rr, brush, sw(1.7), stroke_style);
            }
            6 => {
                // Text `T` vector lines + subtle cursor bar
                rt.DrawLine(pt(-5.8, -5.5), pt(4.2, -5.5), brush, sw(1.8), stroke_style);
                rt.DrawLine(pt(-5.8, -5.5), pt(-5.8, -3.8), brush, sw(1.6), stroke_style);
                rt.DrawLine(pt(4.2, -5.5), pt(4.2, -3.8), brush, sw(1.6), stroke_style);
                rt.DrawLine(pt(-0.8, -5.5), pt(-0.8, 5.5), brush, sw(1.8), stroke_style);
                rt.DrawLine(pt(-2.8, 5.5), pt(1.2, 5.5), brush, sw(1.6), stroke_style);
                brush.SetColor(&d2d_color(fg, 0.7));
                rt.DrawLine(pt(6.4, -4.0), pt(6.4, 5.5), brush, sw(1.2), stroke_style);
            }
            7 => {
                // Step badge: `1` inside circle
                rt.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(0.0, 0.0),
                        radiusX: 7.0 * s,
                        radiusY: 7.0 * s,
                    },
                    brush,
                    sw(1.6),
                    stroke_style,
                );
                rt.DrawLine(pt(-1.8, -2.0), pt(0.3, -3.6), brush, sw(1.5), stroke_style);
                rt.DrawLine(pt(0.3, -3.6), pt(0.3, 3.6), brush, sw(1.6), stroke_style);
                rt.DrawLine(pt(-1.8, 3.6), pt(2.4, 3.6), brush, sw(1.5), stroke_style);
            }
            8 => {
                // Laser: glowing core dot + 4 diagonal rays
                brush.SetColor(&d2d_color(fg, 0.28));
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(0.0, 0.0),
                        radiusX: 5.0 * s,
                        radiusY: 5.0 * s,
                    },
                    brush,
                );
                brush.SetColor(&d2d_color(fg, 1.0));
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(0.0, 0.0),
                        radiusX: 2.5 * s,
                        radiusY: 2.5 * s,
                    },
                    brush,
                );
                for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    rt.DrawLine(
                        pt(sx * 4.3, sy * 4.3),
                        pt(sx * 6.8, sy * 6.8),
                        brush,
                        sw(1.5),
                        stroke_style,
                    );
                }
            }
            9 => {
                // Board Mode: layered card morphing color for Transparent / Whiteboard / Blackboard
                let back_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cx - 3.5 * s,
                        top: cy - 6.2 * s,
                        right: cx + 7.2 * s,
                        bottom: cy + 2.6 * s,
                    },
                    radiusX: 1.8 * s,
                    radiusY: 1.8 * s,
                };
                brush.SetColor(&d2d_color(fg, 0.45));
                rt.DrawRoundedRectangle(&back_rr, brush, sw(1.3), stroke_style);

                let front_rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cx - 7.0 * s,
                        top: cy - 2.8 * s,
                        right: cx + 4.5 * s,
                        bottom: cy + 6.2 * s,
                    },
                    radiusX: 1.8 * s,
                    radiusY: 1.8 * s,
                };
                match snap.board_mode {
                    BoardMode::Whiteboard => {
                        brush.SetColor(&d2d_color(COL_WHITEBOARD_BG, 1.0));
                        rt.FillRoundedRectangle(&front_rr, brush);
                        brush.SetColor(&d2d_color(COL_WHITE, 0.95));
                        rt.DrawRoundedRectangle(&front_rr, brush, sw(1.3), stroke_style);
                        brush.SetColor(&d2d_color(COL_OBSIDIAN_BG, 0.9));
                        rt.DrawLine(pt(-4.5, 1.7), pt(2.0, 1.7), brush, sw(1.4), stroke_style);
                    }
                    BoardMode::Blackboard => {
                        brush.SetColor(&d2d_color(COL_BLACKBOARD_BG, 1.0));
                        rt.FillRoundedRectangle(&front_rr, brush);
                        brush.SetColor(&d2d_color(COL_CLICK_SKY, 0.95));
                        rt.DrawRoundedRectangle(&front_rr, brush, sw(1.4), stroke_style);
                        brush.SetColor(&d2d_color(COL_FG_BRIGHT, 0.9));
                        rt.DrawLine(pt(-4.5, 1.7), pt(2.0, 1.7), brush, sw(1.4), stroke_style);
                    }
                    BoardMode::Transparent | BoardMode::FrozenScreen => {
                        brush.SetColor(&d2d_color(COL_OBSIDIAN_BG, 0.9));
                        rt.FillRoundedRectangle(&front_rr, brush);
                        brush.SetColor(&d2d_color(fg, 1.0));
                        rt.DrawRoundedRectangle(&front_rr, brush, sw(1.5), stroke_style);
                        rt.DrawLine(pt(-4.5, 4.0), pt(2.0, -0.5), brush, sw(1.2), stroke_style);
                    }
                }
            }
            10 => {
                // Freeze + Zoom: magnifying lens + crystal star
                let lens_col = if snap.frozen { COL_FREEZE_AMBER } else { fg };
                brush.SetColor(&d2d_color(lens_col, 1.0));
                rt.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(-1.6, -1.6),
                        radiusX: 5.1 * s,
                        radiusY: 5.1 * s,
                    },
                    brush,
                    sw(1.7),
                    stroke_style,
                );
                rt.DrawLine(pt(2.2, 2.2), pt(6.5, 6.5), brush, sw(2.1), stroke_style);
                // 3-axis snowflake / crystal star inside lens
                rt.DrawLine(pt(-4.0, -1.6), pt(0.8, -1.6), brush, sw(1.1), stroke_style);
                rt.DrawLine(pt(-2.8, -3.7), pt(-0.4, 0.5), brush, sw(1.1), stroke_style);
                rt.DrawLine(pt(-0.4, -3.7), pt(-2.8, 0.5), brush, sw(1.1), stroke_style);
            }
            11 => {
                // Color Swatch: luminous filled circle in exact active_color + crisp white ring on hover
                let swatch = D2D1_ELLIPSE {
                    point: pt(0.0, 0.0),
                    radiusX: 6.4 * s,
                    radiusY: 6.4 * s,
                };
                brush.SetColor(&d2d_color(snap.active_color, 1.0));
                rt.FillEllipse(&swatch, brush);
                let ring_alpha = 0.40 + 0.60 * hover_t;
                brush.SetColor(&d2d_color(COL_WHITE, ring_alpha));
                rt.DrawEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(0.0, 0.0),
                        radiusX: 7.2 * s,
                        radiusY: 7.2 * s,
                    },
                    brush,
                    sw(1.4 + 0.5 * hover_t),
                    stroke_style,
                );
            }
            12 => {
                // Undo curved arrow
                if let Some(geom) = build_undo_arc_geometry(factory, cx, cy, s) {
                    rt.DrawGeometry(&geom, brush, sw(1.7), stroke_style);
                }
                if let Some(head) = build_polygon_geometry(
                    factory,
                    &[pt(-6.2, -5.2), pt(-6.0, -1.2), pt(-2.0, -1.0)],
                    false,
                ) {
                    rt.DrawGeometry(&head, brush, sw(1.7), stroke_style);
                }
            }
            13 => {
                // Clear trash glyph
                rt.DrawLine(pt(-5.6, -4.0), pt(5.6, -4.0), brush, sw(1.7), stroke_style);
                if let Some(handle) = build_polygon_geometry(
                    factory,
                    &[pt(-2.2, -4.0), pt(-2.2, -6.2), pt(2.2, -6.2), pt(2.2, -4.0)],
                    false,
                ) {
                    rt.DrawGeometry(&handle, brush, sw(1.5), stroke_style);
                }
                if let Some(body) = build_polygon_geometry(
                    factory,
                    &[pt(-4.2, -4.0), pt(-3.3, 6.0), pt(3.3, 6.0), pt(4.2, -4.0)],
                    false,
                ) {
                    rt.DrawGeometry(&body, brush, sw(1.6), stroke_style);
                }
                rt.DrawLine(pt(-1.4, -1.2), pt(-1.1, 3.6), brush, sw(1.3), stroke_style);
                rt.DrawLine(pt(1.4, -1.2), pt(1.1, 3.6), brush, sw(1.3), stroke_style);
            }
            14 => {
                // Stealth Eye (open eye vs slashed emerald stealth eye)
                let eye_col = if snap.excluded {
                    COL_STEALTH_EMERALD
                } else {
                    fg
                };
                brush.SetColor(&d2d_color(eye_col, 1.0));
                if let Some(eye_geom) = build_eye_geometry(factory, cx, cy, s) {
                    rt.DrawGeometry(&eye_geom, brush, sw(1.6), stroke_style);
                }
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(0.0, 0.0),
                        radiusX: 2.2 * s,
                        radiusY: 2.2 * s,
                    },
                    brush,
                );
                if snap.excluded {
                    rt.DrawLine(pt(-6.0, 5.5), pt(6.0, -5.5), brush, sw(1.8), stroke_style);
                }
            }
            15 => {
                // Click-Through cursor arrow
                let cur_col = if snap.click_through {
                    COL_CLICK_SKY
                } else {
                    fg
                };
                brush.SetColor(&d2d_color(cur_col, 1.0));
                if let Some(cursor) = build_polygon_geometry(
                    factory,
                    &[
                        pt(-4.0, -6.2),
                        pt(-4.0, 5.2),
                        pt(-1.0, 2.4),
                        pt(1.6, 6.4),
                        pt(3.4, 5.5),
                        pt(0.9, 1.5),
                        pt(5.0, 1.1),
                    ],
                    true,
                ) {
                    rt.DrawGeometry(&cursor, brush, sw(1.5), stroke_style);
                }
            }
            16 => {
                // Close X
                rt.DrawLine(pt(-4.6, -4.6), pt(4.6, 4.6), brush, sw(1.8), stroke_style);
                rt.DrawLine(pt(-4.6, 4.6), pt(4.6, -4.6), brush, sw(1.8), stroke_style);
            }
            _ => {}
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
    cx: f32,
    cy: f32,
    s: f32,
) -> Option<ID2D1PathGeometry> {
    let pt = |dx: f32, dy: f32| Vector2 {
        X: cx + dx * s,
        Y: cy + dy * s,
    };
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

unsafe fn build_eye_geometry(
    factory: &ID2D1Factory,
    cx: f32,
    cy: f32,
    s: f32,
) -> Option<ID2D1PathGeometry> {
    let pt = |dx: f32, dy: f32| Vector2 {
        X: cx + dx * s,
        Y: cy + dy * s,
    };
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

fn paint_toolbar_gdi_double_buffered(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    st: &ToolbarState,
    snap: ToolbarPaintSnapshot,
) {
    let brd_label = match snap.board_mode {
        BoardMode::Transparent | BoardMode::FrozenScreen => "Brd",
        BoardMode::Whiteboard => "Wht",
        BoardMode::Blackboard => "Blk",
    };

    let labels: [&str; SLOT_COUNT] = [
        "::", "Pen", "Hi", "Ers", "Arr", "Rect", "Txt", "123", "Las", brd_label, "Frz", "Col",
        "Undo", "Clr", "Eye", "Clk", "X",
    ];

    let (grip_w, btn_w, btn_h, total_w) = toolbar_dimensions(st.dpi);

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

        for (i, label) in labels.iter().enumerate() {
            let (left_f, right_f) = slot_bounds_px(i, grip_w, btn_w);
            let left = left_f as i32;
            let right = right_f as i32;

            let mut cell = RECT {
                left: left + 2,
                top: 2,
                right: right - 2,
                bottom: btn_h - 2,
            };

            let is_active_tool = tool_to_button_idx(snap.active_tool) == Some(i as i32);
            let mut text_color = color_to_colorref(COL_FG_BRIGHT);

            if is_active_tool {
                FillRect(mem_dc, &cell, active_brush);
            } else if i == 9 && snap.board_mode == BoardMode::Whiteboard {
                FillRect(mem_dc, &cell, white_board_brush);
                text_color = color_to_colorref(COL_OBSIDIAN_BG);
            } else if i == 9 && snap.board_mode == BoardMode::Blackboard {
                FillRect(mem_dc, &cell, black_board_brush);
            } else if i == 10 && snap.frozen {
                FillRect(mem_dc, &cell, freeze_brush);
                text_color = color_to_colorref(COL_OBSIDIAN_BG);
            } else if i == 14 && snap.excluded {
                FillRect(mem_dc, &cell, stealth_brush);
                text_color = color_to_colorref(COL_OBSIDIAN_BG);
            } else if i == 15 && snap.click_through {
                FillRect(mem_dc, &cell, active_brush);
            } else if i == 16 {
                FillRect(mem_dc, &cell, danger_brush);
            } else if st.anim.hover_t[i] > 0.25 {
                FillRect(mem_dc, &cell, hover_brush);
            }

            if i == 11 {
                let swatch_h = scale_px(6, st.dpi);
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

            if i > 0 {
                let div = RECT {
                    left,
                    top: 5,
                    right: left + 1,
                    bottom: btn_h - 5,
                };
                FillRect(mem_dc, &div, border_brush);
            }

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
    fn toolbar_dpi_scaling_and_button_hit_testing_align() {
        for dpi in [0u32, 72, 96, 120, 144, 192, 384] {
            let (grip_w, btn_w, btn_h, total_w) = toolbar_dimensions(dpi);
            assert!(grip_w > 0);
            assert!(btn_w > 0);
            assert!(btn_h > 0);
            assert_eq!(total_w, grip_w + ACTION_BUTTON_COUNT * btn_w);

            for x in -5..=(total_w + 50) {
                let idx = hit_test_button_index(x, dpi);
                let expected = if x < grip_w {
                    0
                } else {
                    1 + ((x - grip_w) / btn_w).clamp(0, ACTION_BUTTON_COUNT - 1)
                };
                assert_eq!(idx, expected, "mismatch at x={x}, dpi={dpi}");
            }
        }
    }

    #[test]
    fn toolbar_anim_state_hover_press_slide_and_strict_idle_stop() {
        let mut anim = ToolbarAnimState::new(1, 96);
        assert!(!anim.is_animating());
        assert!(!anim.step(0.016));

        let slot1_x = slot_left_px(1, 96);
        let slot8_x = slot_left_px(8, 96);
        assert!((anim.active_pill_x - slot1_x).abs() < 1e-5);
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

        // Active pill slide from slot 1 to slot 8 without overshoot
        anim.set_active_tool(ToolKind::Laser, 96);
        assert_eq!(anim.active_tool_idx, 8);
        assert_eq!(anim.target_pill_x, slot8_x);
        assert!(anim.is_animating());

        let mut prev_x = anim.active_pill_x;
        let mut steps = 0;
        while anim.step(0.016) {
            steps += 1;
            assert!(
                anim.active_pill_x >= prev_x - 1e-5,
                "pill regressed: prev={prev_x}, cur={}",
                anim.active_pill_x
            );
            assert!(
                anim.active_pill_x <= slot8_x + 1e-5,
                "pill overshot slot 8: cur={}, target={slot8_x}",
                anim.active_pill_x
            );
            prev_x = anim.active_pill_x;
            assert!(steps < 240, "slide failed to settle within 240 frames");
        }
        assert!(!anim.is_animating());
        assert_eq!(anim.active_pill_x, slot8_x);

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

        // Strictly zero work when idle
        assert!(!anim.step(0.016));
    }

    #[test]
    fn toolbar_color_interpolation_and_all_17_tooltips_valid() {
        let a = ColorRgba::new(10, 20, 100, 0);
        let b = ColorRgba::new(110, 220, 200, 200);

        assert_eq!(lerp_color(a, b, 0.0), a);
        assert_eq!(lerp_color(a, b, 1.0), b);
        assert_eq!(lerp_color(a, b, 0.5), ColorRgba::new(60, 120, 150, 100));
        assert_eq!(lerp_color(a, b, -1.0), a);
        assert_eq!(lerp_color(a, b, 2.0), b);

        let mut seen = HashSet::new();
        for idx in 0..=16 {
            let tip = button_tooltip(idx);
            assert!(!tip.is_empty(), "empty tooltip at index {idx}");
            assert!(seen.insert(tip), "duplicate tooltip {tip:?} at {idx}");
        }
        assert_eq!(seen.len(), 17);
        assert_eq!(button_tooltip(-1), "");
        assert_eq!(button_tooltip(17), "");
    }
}
