use super::monitors::work_rect_for_monitor;
use crate::PlatformError;
use capink_core::config::{CameraBubbleConfig, CameraCorner, CameraShape};
use capink_core::i18n::{Locale, UiKey, tr};
use capink_core::{ColorRgba, MonitorRect};
use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP,
    HDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaSource, IMFSourceReader,
    MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE,
    MF_MT_SUBTYPE, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
    MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromMediaSource,
    MFEnumDeviceSources, MFSTARTUP_LITE, MFShutdown, MFShutdownObject, MFStartup,
    MFVideoFormat_NV12, MFVideoFormat_RGB24, MFVideoFormat_RGB32, MFVideoFormat_YUY2,
};
use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CS_DBLCLKS, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, DestroyWindow, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW, GetWindowRect,
    HTCAPTION, IDC_SIZEALL, IsWindow, LoadCursorW, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, PostMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, ULW_ALPHA, UpdateLayeredWindow, WM_APP,
    WM_EXITSIZEMOVE, WM_LBUTTONDBLCLK, WM_MOUSEWHEEL, WM_NCCREATE, WM_NCDESTROY, WM_NCHITTEST,
    WM_NCLBUTTONDBLCLK, WM_NCRBUTTONUP, WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{GUID, PCWSTR, PWSTR, w};

/// Window message posted from capture worker to `CameraWindow` HWND when a new frame is ready.
const WM_APP_CAMERA_FRAME: u32 = WM_APP + 105;
/// Notification message posted from `CameraWindow` to owner overlay HWND (`wparam = 1` hide, `0` config updated).
pub const WM_APP_CAMERA_EVENT: u32 = WM_APP + 106;

const CAMERA_WINDOW_CLASS: PCWSTR = w!("CapInkCameraBubbleWindow");

const IDM_CAM_CIRCLE: usize = 5001;
const IDM_CAM_SQUARE: usize = 5002;
const IDM_CAM_WIDE: usize = 5003;
const IDM_CAM_MIRROR: usize = 5004;
const IDM_CAM_BORDER: usize = 5005;
const IDM_CAM_SIZE_S: usize = 5006;
const IDM_CAM_SIZE_M: usize = 5007;
const IDM_CAM_SIZE_L: usize = 5008;
const IDM_CAM_RESET_CORNER: usize = 5009;
const IDM_CAM_HIDE: usize = 5010;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawVideoFormat {
    Rgb32,
    Rgb24,
    Nv12,
    Yuy2,
}

#[derive(Debug, Clone)]
pub struct CameraFrameSlot {
    pub width: u32,
    pub height: u32,
    pub stride: i32,
    pub format: RawVideoFormat,
    pub data: Vec<u8>,
    pub seq: u64,
}

impl Default for CameraFrameSlot {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            stride: 0,
            format: RawVideoFormat::Rgb32,
            data: Vec::new(),
            seq: 0,
        }
    }
}

#[inline]
fn clamp_byte(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

/// Converts BT.601 studio-swing YUV `(y, u, v)` into RGBA `(r, g, b)`.
#[inline]
fn yuv_to_rgb_bt601(y: u8, u: u8, v: u8) -> (u8, u8, u8) {
    let c = (i32::from(y) - 16).max(0);
    let d = i32::from(u) - 128;
    let e = i32::from(v) - 128;
    let r = (298 * c + 409 * e + 128) >> 8;
    let g = (298 * c - 100 * d - 208 * e + 128) >> 8;
    let b = (298 * c + 516 * d + 128) >> 8;
    (clamp_byte(r), clamp_byte(g), clamp_byte(b))
}

#[inline]
fn center_crop_dims(src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> (u32, u32, u32, u32) {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return (0, 0, src_w, src_h);
    }
    let src_ar = (src_w as f32) / (src_h as f32);
    let dst_ar = (dst_w as f32) / (dst_h as f32);
    if src_ar > dst_ar {
        let crop_w = ((src_h as f32) * dst_ar).round().clamp(1.0, src_w as f32) as u32;
        let off_x = (src_w - crop_w) / 2;
        (off_x, 0, crop_w, src_h)
    } else {
        let crop_h = ((src_w as f32) / dst_ar).round().clamp(1.0, src_h as f32) as u32;
        let off_y = (src_h - crop_h) / 2;
        (0, off_y, src_w, crop_h)
    }
}

#[inline]
fn write_bgra_pixel(dst: &mut [u8], idx: usize, r: u8, g: u8, b: u8) {
    if idx + 3 < dst.len() {
        dst[idx] = b;
        dst[idx + 1] = g;
        dst[idx + 2] = r;
        dst[idx + 3] = 255;
    }
}

/// Scales, center-crops, and optionally mirrors Media Foundation `RGB32` (`BGRX`) into premultiplied BGRA8.
#[allow(clippy::too_many_arguments)]
pub fn rgb32_to_premul_bgra(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    stride: i32,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    mirror: bool,
) -> bool {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return false;
    }
    let row_abs = stride.unsigned_abs().max(src_w * 4) as usize;
    let needed = row_abs.saturating_mul(src_h as usize);
    let dst_needed = (dst_w as usize).saturating_mul(dst_h as usize) * 4;
    if src.len() < needed || dst.len() < dst_needed {
        return false;
    }
    let (ox, oy, cw, ch) = center_crop_dims(src_w, src_h, dst_w, dst_h);
    let bottom_up = stride < 0;
    for dy in 0..dst_h {
        let sy_logical = oy + (dy * ch) / dst_h;
        let sy = if bottom_up {
            (src_h - 1).saturating_sub(sy_logical)
        } else {
            sy_logical
        };
        let row_off = (sy as usize) * row_abs;
        for dx in 0..dst_w {
            let mapped_x = if mirror { dst_w - 1 - dx } else { dx };
            let sx = ox + (mapped_x * cw) / dst_w;
            let p = row_off + (sx as usize) * 4;
            let out_idx = ((dy * dst_w + dx) as usize) * 4;
            if p + 2 < src.len() {
                write_bgra_pixel(dst, out_idx, src[p + 2], src[p + 1], src[p]);
            }
        }
    }
    true
}

/// Scales, center-crops, and optionally mirrors 24-bit `RGB24` (`BGR`) into premultiplied BGRA8.
#[allow(clippy::too_many_arguments)]
pub fn rgb24_to_premul_bgra(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    stride: i32,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    mirror: bool,
) -> bool {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return false;
    }
    let row_abs = stride.unsigned_abs().max(src_w * 3) as usize;
    let needed = row_abs.saturating_mul(src_h as usize);
    let dst_needed = (dst_w as usize).saturating_mul(dst_h as usize) * 4;
    if src.len() < needed || dst.len() < dst_needed {
        return false;
    }
    let (ox, oy, cw, ch) = center_crop_dims(src_w, src_h, dst_w, dst_h);
    let bottom_up = stride < 0;
    for dy in 0..dst_h {
        let sy_logical = oy + (dy * ch) / dst_h;
        let sy = if bottom_up {
            (src_h - 1).saturating_sub(sy_logical)
        } else {
            sy_logical
        };
        let row_off = (sy as usize) * row_abs;
        for dx in 0..dst_w {
            let mapped_x = if mirror { dst_w - 1 - dx } else { dx };
            let sx = ox + (mapped_x * cw) / dst_w;
            let p = row_off + (sx as usize) * 3;
            let out_idx = ((dy * dst_w + dx) as usize) * 4;
            if p + 2 < src.len() {
                write_bgra_pixel(dst, out_idx, src[p + 2], src[p + 1], src[p]);
            }
        }
    }
    true
}

/// Scales, center-crops, and optionally mirrors `NV12` (YUV 4:2:0) into premultiplied BGRA8.
#[allow(clippy::too_many_arguments)]
pub fn nv12_to_premul_bgra(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    stride: i32,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    mirror: bool,
) -> bool {
    if src_w < 2 || src_h < 2 || dst_w == 0 || dst_h == 0 {
        return false;
    }
    let row_abs = stride.unsigned_abs().max(src_w) as usize;
    let y_plane_bytes = row_abs.saturating_mul(src_h as usize);
    let uv_plane_bytes = row_abs.saturating_mul((src_h as usize).div_ceil(2));
    let dst_needed = (dst_w as usize).saturating_mul(dst_h as usize) * 4;
    if src.len() < y_plane_bytes.saturating_add(uv_plane_bytes) || dst.len() < dst_needed {
        return false;
    }
    let (ox, oy, cw, ch) = center_crop_dims(src_w, src_h, dst_w, dst_h);
    for dy in 0..dst_h {
        let sy = oy + (dy * ch) / dst_h;
        let y_row = (sy as usize) * row_abs;
        let uv_row = y_plane_bytes + ((sy as usize) / 2) * row_abs;
        for dx in 0..dst_w {
            let mapped_x = if mirror { dst_w - 1 - dx } else { dx };
            let sx = ox + (mapped_x * cw) / dst_w;
            let y_val = src[y_row + sx as usize];
            let uv_idx = uv_row + ((sx as usize) & !1);
            let u_val = src.get(uv_idx).copied().unwrap_or(128);
            let v_val = src.get(uv_idx + 1).copied().unwrap_or(128);
            let (r, g, b) = yuv_to_rgb_bt601(y_val, u_val, v_val);
            let out_idx = ((dy * dst_w + dx) as usize) * 4;
            write_bgra_pixel(dst, out_idx, r, g, b);
        }
    }
    true
}

/// Scales, center-crops, and optionally mirrors packed `YUY2` (`Y0 U0 Y1 V0`) into premultiplied BGRA8.
#[allow(clippy::too_many_arguments)]
pub fn yuy2_to_premul_bgra(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    stride: i32,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    mirror: bool,
) -> bool {
    if src_w < 2 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return false;
    }
    let row_abs = stride.unsigned_abs().max(src_w * 2) as usize;
    let needed = row_abs.saturating_mul(src_h as usize);
    let dst_needed = (dst_w as usize).saturating_mul(dst_h as usize) * 4;
    if src.len() < needed || dst.len() < dst_needed {
        return false;
    }
    let (ox, oy, cw, ch) = center_crop_dims(src_w, src_h, dst_w, dst_h);
    for dy in 0..dst_h {
        let sy = oy + (dy * ch) / dst_h;
        let row_off = (sy as usize) * row_abs;
        for dx in 0..dst_w {
            let mapped_x = if mirror { dst_w - 1 - dx } else { dx };
            let sx = ox + (mapped_x * cw) / dst_w;
            let macro_idx = row_off + ((sx as usize) / 2) * 4;
            let y_val = if (sx & 1) == 0 {
                src[macro_idx]
            } else {
                src[macro_idx + 2]
            };
            let u_val = src[macro_idx + 1];
            let v_val = src[macro_idx + 3];
            let (r, g, b) = yuv_to_rgb_bt601(y_val, u_val, v_val);
            let out_idx = ((dy * dst_w + dx) as usize) * 4;
            write_bgra_pixel(dst, out_idx, r, g, b);
        }
    }
    true
}

/// Computes physical `(x, y, width, height)` for the camera bubble, clamped inside `work_rect`.
pub fn compute_camera_window_rect(
    work_rect: (i32, i32, u32, u32),
    shape: CameraShape,
    size_dip: f32,
    dpi_scale: f32,
    corner: CameraCorner,
) -> (i32, i32, i32, i32) {
    let scale = if dpi_scale.is_finite() {
        dpi_scale.clamp(1.0, 4.0)
    } else {
        1.0
    };
    let clean_size = if size_dip.is_finite() {
        size_dip.clamp(120.0, 440.0)
    } else {
        220.0
    };
    let (wx, wy, ww, wh) = work_rect;
    let ww_i = (ww as i32).max(160);
    let wh_i = (wh as i32).max(120);
    let margin = (24.0 * scale).round() as i32;

    let (raw_w, raw_h) = match shape {
        CameraShape::Circle | CameraShape::RoundedSquare => {
            let s = (clean_size * scale).round() as i32;
            (s, s)
        }
        CameraShape::Wide16x9 => {
            let w = (clean_size * 1.45 * scale).round() as i32;
            let h = ((w as f32) * 9.0 / 16.0).round() as i32;
            (w, h)
        }
    };
    let max_w = (ww_i - margin).max(120);
    let max_h = (wh_i - margin).max(90);
    let win_w = raw_w.clamp(96, max_w);
    let win_h = raw_h.clamp(72, max_h);

    let min_x = wx;
    let max_x = (wx + ww_i - win_w).max(wx);
    let min_y = wy;
    let max_y = (wy + wh_i - win_h).max(wy);

    let (raw_x, raw_y) = match corner {
        CameraCorner::TopLeft => (wx + margin, wy + margin),
        CameraCorner::TopRight => (wx + ww_i - win_w - margin, wy + margin),
        CameraCorner::BottomLeft => (wx + margin, wy + wh_i - win_h - margin),
        CameraCorner::BottomRight => (wx + ww_i - win_w - margin, wy + wh_i - win_h - margin),
        CameraCorner::Custom { x_norm, y_norm } => {
            let nx = if x_norm.is_finite() {
                x_norm.clamp(0.0, 1.0)
            } else {
                0.85
            };
            let ny = if y_norm.is_finite() {
                y_norm.clamp(0.0, 1.0)
            } else {
                0.78
            };
            let px = wx + ((ww_i as f32) * nx).round() as i32;
            let py = wy + ((wh_i as f32) * ny).round() as i32;
            (px, py)
        }
    };

    (
        raw_x.clamp(min_x, max_x),
        raw_y.clamp(min_y, max_y),
        win_w,
        win_h,
    )
}

#[inline]
fn signed_dist_rounded_rect(px: f32, py: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = px.abs() - (hw - r);
    let qy = py.abs() - (hh - r);
    let out_len = (qx.max(0.0) * qx.max(0.0) + qy.max(0.0) * qy.max(0.0)).sqrt();
    let in_dist = qx.max(qy).min(0.0);
    out_len + in_dist - r
}

/// Applies smooth anti-aliased SDF alpha masking, optional accent ring border, and premultiplied global opacity.
#[allow(clippy::too_many_arguments)]
pub fn apply_camera_shape_alpha(
    bgra: &mut [u8],
    width: u32,
    height: u32,
    shape: CameraShape,
    border_enabled: bool,
    border_color: ColorRgba,
    border_px: f32,
    opacity: f32,
) {
    if width == 0 || height == 0 {
        return;
    }
    let expected = (width as usize).saturating_mul(height as usize) * 4;
    if bgra.len() < expected {
        return;
    }
    let op = if opacity.is_finite() {
        opacity.clamp(0.35, 1.0)
    } else {
        1.0
    };
    let cx = (width as f32) * 0.5;
    let cy = (height as f32) * 0.5;
    let half_w = cx - 1.0;
    let half_h = cy - 1.0;
    let corner_r = match shape {
        CameraShape::Circle => half_w.min(half_h),
        CameraShape::RoundedSquare => (half_w.min(half_h) * 0.28).max(12.0),
        CameraShape::Wide16x9 => (half_h * 0.24).max(10.0),
    };
    let b_thick = if border_enabled {
        border_px.clamp(2.0, 10.0)
    } else {
        0.0
    };

    for y in 0..height {
        let py = (y as f32 + 0.5) - cy;
        for x in 0..width {
            let px = (x as f32 + 0.5) - cx;
            let sd = match shape {
                CameraShape::Circle => (px * px + py * py).sqrt() - corner_r,
                CameraShape::RoundedSquare | CameraShape::Wide16x9 => {
                    signed_dist_rounded_rect(px, py, half_w, half_h, corner_r)
                }
            };
            let idx = ((y * width + x) as usize) * 4;
            if sd >= 0.75 {
                bgra[idx] = 0;
                bgra[idx + 1] = 0;
                bgra[idx + 2] = 0;
                bgra[idx + 3] = 0;
                continue;
            }
            let cov = (0.75 - sd).clamp(0.0, 1.0) * op;
            if b_thick > 0.0 && sd > -b_thick {
                let inner_cov = ((-b_thick - sd) + 0.75).clamp(0.0, 1.0);
                let ring_cov = (cov - inner_cov * op).max(0.0);
                let br = border_color.r as f32;
                let bg = border_color.g as f32;
                let bb = border_color.b as f32;
                let src_b = bgra[idx] as f32;
                let src_g = bgra[idx + 1] as f32;
                let src_r = bgra[idx + 2] as f32;
                bgra[idx] = (src_b * inner_cov * op + bb * ring_cov)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                bgra[idx + 1] = (src_g * inner_cov * op + bg * ring_cov)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                bgra[idx + 2] = (src_r * inner_cov * op + br * ring_cov)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                bgra[idx + 3] = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
            } else {
                bgra[idx] = ((bgra[idx] as f32) * cov).round().clamp(0.0, 255.0) as u8;
                bgra[idx + 1] = ((bgra[idx + 1] as f32) * cov).round().clamp(0.0, 255.0) as u8;
                bgra[idx + 2] = ((bgra[idx + 2] as f32) * cov).round().clamp(0.0, 255.0) as u8;
                bgra[idx + 3] = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Renders a crisp dark frosted avatar silhouette when no physical webcam is attached or available.
pub fn render_camera_placeholder(
    bgra: &mut [u8],
    width: u32,
    height: u32,
    shape: CameraShape,
    border_enabled: bool,
    border_color: ColorRgba,
    opacity: f32,
) {
    if width == 0 || height == 0 {
        return;
    }
    let expected = (width as usize).saturating_mul(height as usize) * 4;
    if bgra.len() < expected {
        return;
    }
    let wf = width as f32;
    let hf = height as f32;
    let head_cx = wf * 0.5;
    let head_cy = hf * 0.37;
    let head_r = wf.min(hf) * 0.165;
    let body_cx = wf * 0.5;
    let body_cy = hf * 0.80;
    let body_rx = wf.min(hf) * 0.32;
    let body_ry = hf * 0.25;

    for y in 0..height {
        let py = y as f32 + 0.5;
        let grad_t = py / hf;
        let base_r = (16.0 + grad_t * 14.0) as u8;
        let base_g = (22.0 + grad_t * 18.0) as u8;
        let base_b = (38.0 + grad_t * 28.0) as u8;
        for x in 0..width {
            let px = x as f32 + 0.5;
            let d_head = ((px - head_cx) * (px - head_cx) + (py - head_cy) * (py - head_cy)).sqrt();
            let bx = (px - body_cx) / body_rx.max(1.0);
            let by = (py - body_cy) / body_ry.max(1.0);
            let in_silhouette = d_head <= head_r || (bx * bx + by * by <= 1.0 && py >= hf * 0.55);
            let idx = ((y * width + x) as usize) * 4;
            if in_silhouette {
                write_bgra_pixel(bgra, idx, 148, 163, 184);
            } else {
                write_bgra_pixel(bgra, idx, base_r, base_g, base_b);
            }
        }
    }
    apply_camera_shape_alpha(
        bgra,
        width,
        height,
        shape,
        border_enabled,
        border_color,
        3.5,
        opacity,
    );
}

const MF_VERSION_WIN7: u32 = (0x0002u32 << 16) | 0x0070;

#[inline]
fn to_wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Enumerates attached Windows video capture devices (webcams) via Media Foundation.
/// Returns an empty `Vec` gracefully on headless CI or when no cameras exist.
pub fn enumerate_video_devices() -> Vec<String> {
    let mut names = Vec::new();
    // SAFETY: Balanced COM initialization and Media Foundation device enumeration with deterministic cleanup.
    unsafe {
        let com_hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let did_com = com_hr.is_ok();
        if MFStartup(MF_VERSION_WIN7, MFSTARTUP_LITE).is_err() {
            if did_com {
                CoUninitialize();
            }
            return names;
        }
        let mut attrs: Option<IMFAttributes> = None;
        if MFCreateAttributes(&mut attrs, 1).is_ok()
            && let Some(attr) = attrs
            && attr
                .SetGUID(
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
                )
                .is_ok()
        {
            let mut devs_ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut count: u32 = 0;
            if MFEnumDeviceSources(&attr, &mut devs_ptr, &mut count).is_ok() && !devs_ptr.is_null()
            {
                for idx in 0..(count as usize) {
                    let slot = devs_ptr.add(idx);
                    if let Some(act) = &*slot {
                        let mut pw = PWSTR::null();
                        let mut cch = 0u32;
                        let label = if act
                            .GetAllocatedString(
                                &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
                                &mut pw,
                                &mut cch,
                            )
                            .is_ok()
                            && !pw.0.is_null()
                        {
                            let slice = std::slice::from_raw_parts(pw.0, cch as usize);
                            let s = String::from_utf16_lossy(slice)
                                .trim_end_matches('\0')
                                .trim()
                                .to_owned();
                            CoTaskMemFree(Some(pw.0 as *const c_void));
                            if s.is_empty() {
                                format!("Camera {}", idx + 1)
                            } else {
                                s
                            }
                        } else {
                            format!("Camera {}", idx + 1)
                        };
                        names.push(label);
                    }
                    std::ptr::drop_in_place(slot);
                }
                CoTaskMemFree(Some(devs_ptr as *const c_void));
            }
        }
        let _ = MFShutdown();
        if did_com {
            CoUninitialize();
        }
    }
    names
}

struct MediaFoundationCapture {
    stop_flag: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl MediaFoundationCapture {
    fn start(
        hwnd: HWND,
        device_index: u32,
        target_fps: u16,
        frame_slot: Arc<Mutex<CameraFrameSlot>>,
    ) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop_flag);
        let hwnd_raw = hwnd.0 as isize;
        let fps = target_fps.clamp(15, 60);
        let join = thread::Builder::new()
            .name("capink-cam".to_owned())
            .spawn(move || {
                capture_worker_loop(
                    HWND(hwnd_raw as *mut c_void),
                    device_index,
                    fps,
                    stop_worker,
                    frame_slot,
                );
            })
            .ok();
        Self { stop_flag, join }
    }
}

impl Drop for MediaFoundationCapture {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(h) = self.join.take() {
            let _ = h.join();
        }
    }
}

fn negotiate_reader_format(reader: &IMFSourceReader) -> (u32, u32, i32, RawVideoFormat) {
    let first_stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
    // Try requesting RGB32 first via MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING.
    // SAFETY: Constructing a temporary IMFMediaType and setting GUID subtype.
    if let Ok(req_mt) = unsafe { MFCreateMediaType() } {
        // SAFETY: Valid IMFMediaType calls.
        let set_ok = unsafe {
            req_mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).is_ok()
                && reader
                    .SetCurrentMediaType(first_stream, None, &req_mt)
                    .is_ok()
        };
        if !set_ok {
            // Try NV12 if RGB32 conversion is unsupported on a specific driver.
            // SAFETY: Valid IMFMediaType call.
            let _ = unsafe { req_mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12) };
            // SAFETY: Valid IMFSourceReader call.
            let _ = unsafe { reader.SetCurrentMediaType(first_stream, None, &req_mt) };
        }
    }

    // Read back negotiated subtype, frame dimensions, and default stride.
    // SAFETY: Valid IMFSourceReader::GetCurrentMediaType query on active video stream.
    let Ok(cur_mt) = (unsafe { reader.GetCurrentMediaType(first_stream) }) else {
        return (0, 0, 0, RawVideoFormat::Rgb32);
    };
    // SAFETY: Valid attribute queries on returned IMFMediaType.
    let packed_size = unsafe { cur_mt.GetUINT64(&MF_MT_FRAME_SIZE) }.unwrap_or(0);
    let w = (packed_size >> 32) as u32;
    let h = (packed_size & 0xFFFF_FFFF) as u32;
    // SAFETY: Valid GUID subtype attribute query.
    let subtype: GUID = unsafe { cur_mt.GetGUID(&MF_MT_SUBTYPE) }.unwrap_or(MFVideoFormat_RGB32);
    let fmt = if subtype == MFVideoFormat_RGB32 {
        RawVideoFormat::Rgb32
    } else if subtype == MFVideoFormat_RGB24 {
        RawVideoFormat::Rgb24
    } else if subtype == MFVideoFormat_NV12 {
        RawVideoFormat::Nv12
    } else if subtype == MFVideoFormat_YUY2 {
        RawVideoFormat::Yuy2
    } else {
        RawVideoFormat::Rgb32
    };
    // SAFETY: Valid UINT32 stride query (stored in two's complement i32 per MF docs).
    let raw_stride = unsafe { cur_mt.GetUINT32(&MF_MT_DEFAULT_STRIDE) }.unwrap_or(0) as i32;
    let stride = if raw_stride != 0 {
        raw_stride
    } else {
        match fmt {
            RawVideoFormat::Rgb32 => (w * 4) as i32,
            RawVideoFormat::Rgb24 => (w * 3) as i32,
            RawVideoFormat::Nv12 => w as i32,
            RawVideoFormat::Yuy2 => (w * 2) as i32,
        }
    };
    (w, h, stride, fmt)
}

fn capture_worker_loop(
    hwnd: HWND,
    device_index: u32,
    target_fps: u16,
    stop: Arc<AtomicBool>,
    slot: Arc<Mutex<CameraFrameSlot>>,
) {
    // SAFETY: Worker-thread COM + Media Foundation initialization and deterministic shutdown on exit.
    unsafe {
        let com_hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let did_com = com_hr.is_ok();
        if MFStartup(MF_VERSION_WIN7, MFSTARTUP_LITE).is_err() {
            if did_com {
                CoUninitialize();
            }
            return;
        }

        let mut media_source: Option<IMFMediaSource> = None;
        let mut reader: Option<IMFSourceReader> = None;

        let mut attrs: Option<IMFAttributes> = None;
        if MFCreateAttributes(&mut attrs, 1).is_ok()
            && let Some(attr) = attrs
            && attr
                .SetGUID(
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
                )
                .is_ok()
        {
            let mut devs_ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
            let mut count: u32 = 0;
            if MFEnumDeviceSources(&attr, &mut devs_ptr, &mut count).is_ok() && !devs_ptr.is_null()
            {
                if count > 0 {
                    let chosen = (device_index as usize).min((count as usize) - 1);
                    if let Some(act) = &*devs_ptr.add(chosen)
                        && let Ok(src) = act.ActivateObject::<IMFMediaSource>()
                    {
                        let mut reader_attrs: Option<IMFAttributes> = None;
                        if MFCreateAttributes(&mut reader_attrs, 1).is_ok()
                            && let Some(ra) = reader_attrs
                        {
                            let _ = ra.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
                            if let Ok(r) = MFCreateSourceReaderFromMediaSource(&src, &ra) {
                                reader = Some(r);
                                media_source = Some(src);
                            } else {
                                let _ = MFShutdownObject(&src);
                            }
                        } else {
                            let _ = MFShutdownObject(&src);
                        }
                    }
                }
                for idx in 0..(count as usize) {
                    std::ptr::drop_in_place(devs_ptr.add(idx));
                }
                CoTaskMemFree(Some(devs_ptr as *const c_void));
            }
        }

        if let Some(r) = &reader {
            let (fw, fh, stride, fmt) = negotiate_reader_format(r);
            if fw > 0 && fh > 0 {
                let min_interval = Duration::from_millis((1_000 / u64::from(target_fps)).max(16));
                let first_stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
                let mut seq = 0u64;
                while !stop.load(Ordering::Relaxed) {
                    let t0 = Instant::now();
                    let mut flags = 0u32;
                    let mut sample = None;
                    if r.ReadSample(
                        first_stream,
                        0,
                        None,
                        Some(&mut flags),
                        None,
                        Some(&mut sample),
                    )
                    .is_err()
                    {
                        break;
                    }
                    if let Some(samp) = sample
                        && let Ok(buf) = samp.ConvertToContiguousBuffer()
                    {
                        let mut raw_ptr: *mut u8 = std::ptr::null_mut();
                        let mut cur_len: u32 = 0;
                        if buf.Lock(&mut raw_ptr, None, Some(&mut cur_len)).is_ok()
                            && !raw_ptr.is_null()
                            && cur_len > 0
                        {
                            let bytes = std::slice::from_raw_parts(raw_ptr, cur_len as usize);
                            if let Ok(mut guard) = slot.lock() {
                                guard.width = fw;
                                guard.height = fh;
                                guard.stride = stride;
                                guard.format = fmt;
                                guard.data.clear();
                                guard.data.extend_from_slice(bytes);
                                seq = seq.saturating_add(1);
                                guard.seq = seq;
                            }
                            let _ = buf.Unlock();
                            let _ =
                                PostMessageW(Some(hwnd), WM_APP_CAMERA_FRAME, WPARAM(0), LPARAM(0));
                        } else {
                            let _ = buf.Unlock();
                        }
                    }
                    let elapsed = t0.elapsed();
                    if elapsed < min_interval && !stop.load(Ordering::Relaxed) {
                        thread::sleep(min_interval - elapsed);
                    }
                }
            }
        }

        drop(reader);
        if let Some(src) = media_source {
            let _ = MFShutdownObject(&src);
            drop(src);
        }
        let _ = MFShutdown();
        if did_com {
            CoUninitialize();
        }
    }
}

struct DibBuffer {
    hdc_mem: HDC,
    hbmp: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u8,
    width: u32,
    height: u32,
}

impl DibBuffer {
    fn new(width: u32, height: u32) -> Result<Self, PlatformError> {
        let w = width.max(64);
        let h = height.max(48);
        // SAFETY: Allocating a top-down 32bpp DIB section for UpdateLayeredWindow with clean error teardown.
        unsafe {
            let hdc_screen = GetDC(None);
            if hdc_screen.is_invalid() {
                return Err(PlatformError::Os("GetDC failed for camera bubble".into()));
            }
            let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
            if hdc_mem.is_invalid() {
                ReleaseDC(None, hdc_screen);
                return Err(PlatformError::Os(
                    "CreateCompatibleDC failed for camera bubble".into(),
                ));
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w as i32,
                    biHeight: -(h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let hbmp = CreateDIBSection(Some(hdc_screen), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
                .map_err(|e| {
                    let _ = DeleteDC(hdc_mem);
                    ReleaseDC(None, hdc_screen);
                    PlatformError::Os(format!("CreateDIBSection failed: {e}"))
                })?;
            ReleaseDC(None, hdc_screen);
            if bits.is_null() {
                let _ = DeleteObject(hbmp.into());
                let _ = DeleteDC(hdc_mem);
                return Err(PlatformError::Os("CreateDIBSection returned null".into()));
            }
            let old_obj = SelectObject(hdc_mem, hbmp.into());
            Ok(Self {
                hdc_mem,
                hbmp,
                old_obj,
                bits: bits.cast::<u8>(),
                width: w,
                height: h,
            })
        }
    }

    fn as_slice_mut(&mut self) -> &mut [u8] {
        let len = (self.width as usize).saturating_mul(self.height as usize) * 4;
        // SAFETY: `bits` points to `width * height * 4` valid mutable bytes owned by `hbmp` until Drop.
        unsafe { std::slice::from_raw_parts_mut(self.bits, len) }
    }
}

impl Drop for DibBuffer {
    fn drop(&mut self) {
        // SAFETY: Restoring prior selected GDI object and deleting owned HBITMAP/HDC cleanly.
        unsafe {
            if !self.old_obj.is_invalid() {
                let _ = SelectObject(self.hdc_mem, self.old_obj);
            }
            let _ = DeleteObject(self.hbmp.into());
            let _ = DeleteDC(self.hdc_mem);
        }
    }
}

struct CameraWindowState {
    owner_hwnd: HWND,
    monitor: MonitorRect,
    config: CameraBubbleConfig,
    locale: Locale,
    last_seq: u64,
    frame_slot: Arc<Mutex<CameraFrameSlot>>,
    dib: Option<DibBuffer>,
    win_x: i32,
    win_y: i32,
    win_w: u32,
    win_h: u32,
}

impl CameraWindowState {
    fn ensure_dib(&mut self, w: u32, h: u32) -> bool {
        if let Some(d) = &self.dib
            && d.width == w
            && d.height == h
        {
            return true;
        }
        match DibBuffer::new(w, h) {
            Ok(d) => {
                self.dib = Some(d);
                true
            }
            Err(_) => false,
        }
    }

    fn present_to_hwnd(&mut self, hwnd: HWND) {
        let w = self.win_w.max(64);
        let h = self.win_h.max(48);
        if !self.ensure_dib(w, h) {
            return;
        }
        let shape = self.config.shape;
        let mirror = self.config.mirror;
        let border_on = self.config.border_enabled;
        let border_col = self.config.border_color;
        let opacity = self.config.opacity;
        let mut rendered_camera = false;

        if let Some(dib) = self.dib.as_mut() {
            let dst = dib.as_slice_mut();
            if let Ok(guard) = self.frame_slot.lock()
                && guard.seq > 0
                && !guard.data.is_empty()
            {
                let converted = match guard.format {
                    RawVideoFormat::Rgb32 => rgb32_to_premul_bgra(
                        &guard.data,
                        guard.width,
                        guard.height,
                        guard.stride,
                        dst,
                        w,
                        h,
                        mirror,
                    ),
                    RawVideoFormat::Rgb24 => rgb24_to_premul_bgra(
                        &guard.data,
                        guard.width,
                        guard.height,
                        guard.stride,
                        dst,
                        w,
                        h,
                        mirror,
                    ),
                    RawVideoFormat::Nv12 => nv12_to_premul_bgra(
                        &guard.data,
                        guard.width,
                        guard.height,
                        guard.stride,
                        dst,
                        w,
                        h,
                        mirror,
                    ),
                    RawVideoFormat::Yuy2 => yuy2_to_premul_bgra(
                        &guard.data,
                        guard.width,
                        guard.height,
                        guard.stride,
                        dst,
                        w,
                        h,
                        mirror,
                    ),
                };
                if converted {
                    apply_camera_shape_alpha(
                        dst,
                        w,
                        h,
                        shape,
                        border_on,
                        border_col,
                        3.5 * self.monitor.dpi_scale.max(1.0),
                        opacity,
                    );
                    self.last_seq = guard.seq;
                    rendered_camera = true;
                }
            }
            if !rendered_camera {
                render_camera_placeholder(dst, w, h, shape, border_on, border_col, opacity);
            }
        }

        if let Some(dib) = &self.dib {
            let pt_dst = POINT {
                x: self.win_x,
                y: self.win_y,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let sz = SIZE {
                cx: w as i32,
                cy: h as i32,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            // SAFETY: Presenting valid top-down premultiplied 32bpp DIB via UpdateLayeredWindow.
            unsafe {
                let _ = UpdateLayeredWindow(
                    hwnd,
                    None,
                    Some(&pt_dst),
                    Some(&sz),
                    Some(dib.hdc_mem),
                    Some(&pt_src),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
            }
        }
    }

    fn apply_rect_and_redraw(&mut self, hwnd: HWND) {
        let wr = work_rect_for_monitor(&self.monitor);
        let (x, y, w, h) = compute_camera_window_rect(
            wr,
            self.config.shape,
            self.config.size_dip,
            self.monitor.dpi_scale,
            self.config.corner,
        );
        self.win_x = x;
        self.win_y = y;
        self.win_w = w as u32;
        self.win_h = h as u32;
        // SAFETY: Repositioning owned layered window cleanly without activation.
        unsafe {
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        self.present_to_hwnd(hwnd);
    }

    fn notify_owner(&self, hide_requested: bool) {
        if !self.owner_hwnd.is_invalid() {
            // SAFETY: Posting WM_APP_CAMERA_EVENT to live owner overlay HWND.
            unsafe {
                let _ = PostMessageW(
                    Some(self.owner_hwnd),
                    WM_APP_CAMERA_EVENT,
                    WPARAM(usize::from(hide_requested)),
                    LPARAM(0),
                );
            }
        }
    }
}

/// Native Win32 floating presenter camera bubble (FaceScreen parity).
pub struct CameraWindow {
    pub hwnd: HWND,
    state: Rc<RefCell<CameraWindowState>>,
    capture: Option<MediaFoundationCapture>,
}

impl CameraWindow {
    fn register_class(hinstance: HINSTANCE) {
        // SAFETY: Registering process-local Win32 window class with CS_DBLCLKS and size-all cursor.
        unsafe {
            let wc = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(camera_wnd_proc),
                hInstance: hinstance,
                hCursor: LoadCursorW(None, IDC_SIZEALL).unwrap_or_default(),
                lpszClassName: CAMERA_WINDOW_CLASS,
                ..Default::default()
            };
            RegisterClassW(&wc);
        }
    }

    pub fn create(
        hinstance: HINSTANCE,
        owner_hwnd: HWND,
        monitor: MonitorRect,
        mut config: CameraBubbleConfig,
        locale: Locale,
        start_capture: bool,
    ) -> Result<Self, PlatformError> {
        config.sanitize();
        Self::register_class(hinstance);
        let wr = work_rect_for_monitor(&monitor);
        let (x, y, w, h) = compute_camera_window_rect(
            wr,
            config.shape,
            config.size_dip,
            monitor.dpi_scale,
            config.corner,
        );
        let frame_slot = Arc::new(Mutex::new(CameraFrameSlot::default()));
        let state = Rc::new(RefCell::new(CameraWindowState {
            owner_hwnd,
            monitor,
            config,
            locale,
            last_seq: 0,
            frame_slot: Arc::clone(&frame_slot),
            dib: None,
            win_x: x,
            win_y: y,
            win_w: w as u32,
            win_h: h as u32,
        }));
        let title = to_wide_z("CapInk Camera");
        let raw_ptr = Rc::into_raw(Rc::clone(&state)) as *const c_void;
        // SAFETY: Creating layered topmost tool window without stealing keyboard focus.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                CAMERA_WINDOW_CLASS,
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                x,
                y,
                w,
                h,
                Some(owner_hwnd),
                None,
                Some(hinstance),
                Some(raw_ptr),
            )
        };
        let Ok(hwnd) = hwnd else {
            // Reclaim raw Rc clone on creation failure to avoid leak.
            // SAFETY: Balanced reclaim for Rc::into_raw above when CreateWindowExW fails.
            unsafe { drop(Rc::from_raw(raw_ptr.cast::<RefCell<CameraWindowState>>())) };
            return Err(PlatformError::Os(
                "CreateWindowExW failed for CameraWindow".into(),
            ));
        };

        state.borrow_mut().present_to_hwnd(hwnd);
        if start_capture {
            // SAFETY: Revealing floating camera without activating/focusing it.
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
        let capture = if start_capture {
            Some(MediaFoundationCapture::start(
                hwnd,
                config.device_index,
                config.target_fps,
                frame_slot,
            ))
        } else {
            None
        };
        Ok(Self {
            hwnd,
            state,
            capture,
        })
    }

    pub fn config(&self) -> CameraBubbleConfig {
        self.state.borrow().config
    }

    pub fn update_config(
        &mut self,
        mut next: CameraBubbleConfig,
        locale: Locale,
        restart_capture: bool,
    ) {
        next.sanitize();
        let (dev_changed, fps_changed, slot) = {
            let mut st = self.state.borrow_mut();
            let dev_changed = st.config.device_index != next.device_index;
            let fps_changed = st.config.target_fps != next.target_fps;
            st.config = next;
            st.locale = locale;
            st.apply_rect_and_redraw(self.hwnd);
            (dev_changed, fps_changed, Arc::clone(&st.frame_slot))
        };
        if restart_capture && self.capture.is_some() && (dev_changed || fps_changed) {
            self.capture = None;
            self.capture = Some(MediaFoundationCapture::start(
                self.hwnd,
                next.device_index,
                next.target_fps,
                slot,
            ));
        }
    }

    pub fn reposition_to_monitor(&mut self, monitor: MonitorRect) {
        let mut st = self.state.borrow_mut();
        st.monitor = monitor;
        st.apply_rect_and_redraw(self.hwnd);
    }
}

impl Drop for CameraWindow {
    fn drop(&mut self) {
        // Stop Media Foundation worker FIRST so camera LED turns off before window destruction.
        self.capture = None;
        // SAFETY: Validating live HWND before hiding/destroying in case owner already tore it down.
        unsafe {
            if !self.hwnd.is_invalid() && IsWindow(Some(self.hwnd)).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe fn show_camera_context_menu(hwnd: HWND, st_rc: &Rc<RefCell<CameraWindowState>>) {
    let (shape, mirror, border, size_dip, locale) = {
        let st = st_rc.borrow();
        (
            st.config.shape,
            st.config.mirror,
            st.config.border_enabled,
            st.config.size_dip,
            st.locale,
        )
    };
    let mut pt = POINT::default();
    // SAFETY: Querying cursor coordinates and constructing popup menu.
    unsafe {
        if GetCursorPos(&mut pt).is_err() {
            return;
        }
        let Ok(hmenu) = CreatePopupMenu() else {
            return;
        };
        let append = |checked: bool, id: usize, label: &str| {
            let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
            let wide = to_wide_z(label);
            let _ = AppendMenuW(hmenu, flags, id, PCWSTR(wide.as_ptr()));
        };
        append(
            shape == CameraShape::Circle,
            IDM_CAM_CIRCLE,
            tr(locale, UiKey::MenuCameraShapeCircle),
        );
        append(
            shape == CameraShape::RoundedSquare,
            IDM_CAM_SQUARE,
            tr(locale, UiKey::MenuCameraShapeSquare),
        );
        append(
            shape == CameraShape::Wide16x9,
            IDM_CAM_WIDE,
            tr(locale, UiKey::MenuCameraShapeWide),
        );
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        append(mirror, IDM_CAM_MIRROR, tr(locale, UiKey::MenuCameraMirror));
        append(border, IDM_CAM_BORDER, tr(locale, UiKey::MenuCameraBorder));
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        append(
            (size_dip - 160.0).abs() < 20.0,
            IDM_CAM_SIZE_S,
            tr(locale, UiKey::MenuCameraSizeSmall),
        );
        append(
            (size_dip - 220.0).abs() < 25.0,
            IDM_CAM_SIZE_M,
            tr(locale, UiKey::MenuCameraSizeMedium),
        );
        append(
            size_dip >= 280.0,
            IDM_CAM_SIZE_L,
            tr(locale, UiKey::MenuCameraSizeLarge),
        );
        append(
            false,
            IDM_CAM_RESET_CORNER,
            tr(locale, UiKey::MenuCameraCorner),
        );
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        append(false, IDM_CAM_HIDE, tr(locale, UiKey::HudCameraOff));

        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            hmenu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(hmenu);
        if cmd.0 <= 0 {
            return;
        }
        let mut hide_req = false;
        {
            let mut st = st_rc.borrow_mut();
            match cmd.0 as usize {
                IDM_CAM_CIRCLE => st.config.shape = CameraShape::Circle,
                IDM_CAM_SQUARE => st.config.shape = CameraShape::RoundedSquare,
                IDM_CAM_WIDE => st.config.shape = CameraShape::Wide16x9,
                IDM_CAM_MIRROR => st.config.mirror = !st.config.mirror,
                IDM_CAM_BORDER => st.config.border_enabled = !st.config.border_enabled,
                IDM_CAM_SIZE_S => st.config.size_dip = 160.0,
                IDM_CAM_SIZE_M => st.config.size_dip = 220.0,
                IDM_CAM_SIZE_L => st.config.size_dip = 300.0,
                IDM_CAM_RESET_CORNER => st.config.corner = CameraCorner::BottomRight,
                IDM_CAM_HIDE => hide_req = true,
                _ => return,
            }
            if !hide_req {
                st.config.sanitize();
                st.apply_rect_and_redraw(hwnd);
            }
            st.notify_owner(hide_req);
        }
    }
}

unsafe extern "system" fn camera_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        // SAFETY: Extracting CREATESTRUCTW lpCreateParams stored during CreateWindowExW.
        let cs = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        if !cs.lpCreateParams.is_null() {
            // SAFETY: Storing Rc raw pointer inside GWLP_USERDATA for window lifetime.
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
            }
        }
        // SAFETY: Forwarding WM_NCCREATE to default proc.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    // SAFETY: Reading state raw pointer from GWLP_USERDATA (non-owning increment via Rc::increment_strong_count).
    let ptr =
        unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const RefCell<CameraWindowState>;
    if ptr.is_null() {
        // SAFETY: No attached state yet.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    if msg == WM_NCDESTROY {
        // SAFETY: Zeroing user pointer and dropping owning Rc reference cleanly on WM_NCDESTROY.
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Rc::from_raw(ptr));
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
    }

    // SAFETY: Retaining valid Rc temporarily across this message dispatch; dropped before return.
    let st_rc = unsafe {
        Rc::increment_strong_count(ptr);
        Rc::from_raw(ptr)
    };

    let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        match msg {
            WM_APP_CAMERA_FRAME => {
                if let Ok(mut st) = st_rc.try_borrow_mut() {
                    st.present_to_hwnd(hwnd);
                }
                Some(LRESULT(0))
            }
            WM_NCHITTEST => Some(LRESULT(HTCAPTION as isize)),
            WM_EXITSIZEMOVE => {
                let mut rect = RECT::default();
                // SAFETY: Querying window bounds after drag-move completion.
                if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok()
                    && let Ok(mut st) = st_rc.try_borrow_mut()
                {
                    let (wx, wy, ww, wh) = work_rect_for_monitor(&st.monitor);
                    let x_norm = ((rect.left - wx) as f32 / (ww.max(1) as f32)).clamp(0.0, 1.0);
                    let y_norm = ((rect.top - wy) as f32 / (wh.max(1) as f32)).clamp(0.0, 1.0);
                    st.config.corner = CameraCorner::Custom { x_norm, y_norm };
                    st.win_x = rect.left;
                    st.win_y = rect.top;
                    st.notify_owner(false);
                }
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
                if delta.abs() > 0.01
                    && let Ok(mut st) = st_rc.try_borrow_mut()
                {
                    st.config.size_dip = (st.config.size_dip + delta * 18.0).clamp(120.0, 440.0);
                    st.apply_rect_and_redraw(hwnd);
                    st.notify_owner(false);
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONDBLCLK | WM_NCLBUTTONDBLCLK => {
                if let Ok(mut st) = st_rc.try_borrow_mut() {
                    st.config.shape = match st.config.shape {
                        CameraShape::Circle => CameraShape::RoundedSquare,
                        CameraShape::RoundedSquare => CameraShape::Wide16x9,
                        CameraShape::Wide16x9 => CameraShape::Circle,
                    };
                    st.apply_rect_and_redraw(hwnd);
                    st.notify_owner(false);
                }
                Some(LRESULT(0))
            }
            WM_RBUTTONUP | WM_NCRBUTTONUP => {
                // SAFETY: Running Win32 context menu on live HWND UI thread.
                unsafe { show_camera_context_menu(hwnd, &st_rc) };
                Some(LRESULT(0))
            }
            _ => None,
        }
    }));

    match handled {
        Ok(Some(res)) => res,
        // SAFETY: Forwarding unhandled messages or safe fallback if panic caught.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Ensures `MF_GRAYED` is referenced cleanly across builds if no camera devices exist in submenus.
#[allow(dead_code)]
pub(crate) fn _menu_disabled_flag() -> u32 {
    MF_GRAYED.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use capink_core::MonitorId;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, SendMessageW};

    #[test]
    fn pixel_converters_cover_rgb32_rgb24_nv12_yuy2_mirror_and_bounds() {
        let mut dst = vec![0u8; 4 * 4 * 4];

        // 1. Invalid zero sizes return false cleanly
        assert!(!rgb32_to_premul_bgra(&[], 0, 2, 0, &mut dst, 4, 4, false));
        assert!(!rgb24_to_premul_bgra(&[], 2, 0, 0, &mut dst, 4, 4, false));
        assert!(!nv12_to_premul_bgra(&[], 1, 2, 0, &mut dst, 4, 4, false));
        assert!(!yuy2_to_premul_bgra(&[], 1, 2, 0, &mut dst, 4, 4, false));

        // 2. RGB32 bottom-up (negative stride) + mirror check (left=Blue, right=Red -> mirrored right=Blue)
        let rgb32 = [
            0, 0, 255, 255, 255, 0, 0, 255, // bottom row if bottom-up
            0, 0, 255, 255, 255, 0, 0, 255, // top row
        ];
        assert!(rgb32_to_premul_bgra(&rgb32, 2, 2, -8, &mut dst, 2, 2, true));
        // Mirrored pixel (0,0) gets source right pixel (255,0,0 -> B=255,G=0,R=0)
        assert_eq!(&dst[0..4], &[255, 0, 0, 255]);
        assert_eq!(&dst[4..8], &[0, 0, 255, 255]);

        // 3. RGB24 check (2x2 green top-left, magenta top-right)
        let rgb24 = [
            0, 255, 0, 255, 0, 255, // row 0 (BGR)
            0, 255, 0, 255, 0, 255, // row 1
        ];
        assert!(rgb24_to_premul_bgra(
            &rgb24,
            2,
            2,
            6,
            &mut dst[..16],
            2,
            2,
            false
        ));
        assert_eq!(&dst[0..4], &[0, 255, 0, 255]);
        assert_eq!(&dst[4..8], &[255, 0, 255, 255]);

        // 4. NV12 white/gray neutral (Y=235, U=128, V=128 -> ~255 RGB)
        let nv12 = [
            235, 235, 235, 235, // Y 2x2
            128, 128, // UV interleaved
        ];
        assert!(nv12_to_premul_bgra(
            &nv12,
            2,
            2,
            2,
            &mut dst[..16],
            2,
            2,
            false
        ));
        assert_eq!(dst[3], 255);
        assert!(dst[0] > 245 && dst[1] > 245 && dst[2] > 245);

        // 5. YUY2 dark frame (Y=16, U=128, V=128 -> 0 RGB, alpha 255)
        let yuy2 = [16, 128, 16, 128, 16, 128, 16, 128];
        assert!(yuy2_to_premul_bgra(
            &yuy2,
            2,
            2,
            4,
            &mut dst[..16],
            2,
            2,
            true
        ));
        assert_eq!(&dst[0..4], &[0, 0, 0, 255]);
    }

    #[test]
    fn camera_window_rect_shape_sdf_mask_and_placeholder_render_cleanly() {
        let wr = (100, 50, 1920, 1030);
        let c = compute_camera_window_rect(
            wr,
            CameraShape::Circle,
            220.0,
            1.5,
            CameraCorner::BottomRight,
        );
        assert_eq!(c.2, 330);
        assert_eq!(c.3, 330);
        assert!(c.0 >= 100 && c.0 + c.2 <= 100 + 1920);
        assert!(c.1 >= 50 && c.1 + c.3 <= 50 + 1030);

        let wide = compute_camera_window_rect(
            wr,
            CameraShape::Wide16x9,
            220.0,
            1.0,
            CameraCorner::Custom {
                x_norm: 2.0,
                y_norm: f32::NAN,
            },
        );
        assert!(wide.2 > wide.3);
        assert!(wide.0 + wide.2 <= 100 + 1920);
        assert!(wide.1 + wide.3 <= 50 + 1030);

        // Placeholder + SDF Circle alpha mask: corner is transparent (a=0), center is opaque
        let (w, h) = (96u32, 96u32);
        let mut buf = vec![0u8; (w * h * 4) as usize];
        render_camera_placeholder(
            &mut buf,
            w,
            h,
            CameraShape::Circle,
            true,
            ColorRgba::BLUE_ACCENT,
            1.0,
        );
        assert_eq!(buf[3], 0, "Circle corner (0,0) must have alpha == 0");
        let center_idx = (((h / 2) * w + (w / 2)) as usize) * 4;
        assert_eq!(buf[center_idx + 3], 255, "Circle center must be opaque");

        // RoundedSquare border & opacity < 1.0 check
        render_camera_placeholder(
            &mut buf,
            w,
            h,
            CameraShape::RoundedSquare,
            true,
            ColorRgba::AMBER,
            0.5,
        );
        assert_eq!(buf[3], 0, "RoundedSquare extreme corner must be alpha == 0");
        assert!(
            buf[center_idx + 3] > 100 && buf[center_idx + 3] < 160,
            "0.5 opacity should scale alpha around 128"
        );
    }

    #[test]
    fn hidden_camera_window_lifecycle_messages_and_device_enum_succeed() {
        let _lock = super::super::WIN32_HWND_TEST_LOCK.lock();
        // Enumerate devices gracefully even on headless / no-webcam environments
        let _devices = enumerate_video_devices();

        // SAFETY: Creating hidden Win32 owner HWND on test UI thread.
        let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None) }.unwrap().into();
        // SAFETY: Creating standard hidden static owner window.
        let owner = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("Static"),
                w!("CamOwner"),
                WS_POPUP,
                0,
                0,
                64,
                64,
                None,
                None,
                Some(hinstance),
                None,
            )
        }
        .unwrap();
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut cam = CameraWindow::create(
            hinstance,
            owner,
            mon,
            CameraBubbleConfig::default(),
            Locale::Es,
            false,
        )
        .unwrap();

        // Populate a synthetic frame & trigger WM_APP_CAMERA_FRAME, WM_LBUTTONDBLCLK, WM_MOUSEWHEEL, WM_NCHITTEST
        {
            let st = cam.state.borrow();
            let mut g = st.frame_slot.lock().unwrap();
            g.width = 4;
            g.height = 4;
            g.stride = 16;
            g.format = RawVideoFormat::Rgb32;
            g.data = vec![200u8; 4 * 4 * 4];
            g.seq = 1;
        }
        // SAFETY: Synchronous Win32 test messages on live hidden camera HWND.
        unsafe {
            assert_eq!(
                SendMessageW(cam.hwnd, WM_NCHITTEST, Some(WPARAM(0)), Some(LPARAM(0))).0,
                HTCAPTION as isize
            );
            let _ = SendMessageW(
                cam.hwnd,
                WM_APP_CAMERA_FRAME,
                Some(WPARAM(0)),
                Some(LPARAM(0)),
            );
            let _ = SendMessageW(cam.hwnd, WM_LBUTTONDBLCLK, Some(WPARAM(0)), Some(LPARAM(0)));
            assert_eq!(cam.config().shape, CameraShape::RoundedSquare);

            let wheel_up = ((120i16 as u16) as usize) << 16;
            let _ = SendMessageW(
                cam.hwnd,
                WM_MOUSEWHEEL,
                Some(WPARAM(wheel_up)),
                Some(LPARAM(0)),
            );
            assert!(cam.config().size_dip > 220.0);

            let _ = SendMessageW(cam.hwnd, WM_EXITSIZEMOVE, Some(WPARAM(0)), Some(LPARAM(0)));
            assert!(matches!(cam.config().corner, CameraCorner::Custom { .. }));
        }

        let mon2 = MonitorRect::new(MonitorId(1), 0, 0, 2560, 1440, 1.25).unwrap();
        cam.reposition_to_monitor(mon2);
        let mut next_cfg = cam.config();
        next_cfg.mirror = false;
        next_cfg.border_enabled = false;
        cam.update_config(next_cfg, Locale::En, false);
        assert!(!cam.config().mirror);

        drop(cam);
        // SAFETY: Cleaning up hidden owner window.
        unsafe {
            let _ = DestroyWindow(owner);
        }
    }
}
