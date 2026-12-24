use super::monitors::work_rect_for_monitor;
use crate::PlatformError;
use crate::panic_log::catch_panic;
use crate::wide::to_wide_z;
use capink_core::config::{
    CameraBubbleConfig, CameraCorner, CameraFilter, CameraRingLight, CameraShape,
};
use capink_core::i18n::{
    CAMERA_BUBBLE_SIZE_PRESETS_DIP, Locale, UiKey, camera_bubble_size_menu_labels,
    camera_bubble_size_preset_index, camera_window_title, clamp_camera_bubble_size_dip, tr,
};
use capink_core::{ColorRgba, MonitorRect};
use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW,
    DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER, DT_SINGLELINE, DT_VCENTER, DeleteDC,
    DeleteObject, DrawTextW, FF_SWISS, FW_SEMIBOLD, GetDC, HBITMAP, HDC, HFONT, HGDIOBJ,
    OUT_DEFAULT_PRECIS, ReleaseDC, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaBuffer, IMFMediaSource, IMFSourceReader,
    MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE,
    MF_MT_SUBTYPE, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MFCreateAttributes, MFCreateMediaType,
    MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources, MFSTARTUP_LITE, MFShutdown,
    MFStartup, MFVideoFormat_MJPG, MFVideoFormat_NV12, MFVideoFormat_RGB24, MFVideoFormat_RGB32,
    MFVideoFormat_YUY2,
};
use windows::Win32::System::Com::{
    COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CS_DBLCLKS, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyMenu, DestroyWindow, GWLP_USERDATA, GetCursorPos, GetWindowLongPtrW, GetWindowRect,
    HTCAPTION, IDC_SIZEALL, IsWindow, LoadCursorW, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MF_UNCHECKED, PostMessageW, RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow, SetWindowDisplayAffinity, SetWindowLongPtrW,
    SetWindowPos, SetWindowTextW, ShowWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenu, ULW_ALPHA, UpdateLayeredWindow, WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WM_APP,
    WM_DPICHANGED, WM_EXITSIZEMOVE, WM_LBUTTONDBLCLK, WM_MOUSEWHEEL, WM_MOVE, WM_NCCREATE,
    WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCRBUTTONUP, WM_RBUTTONUP, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{GUID, PCWSTR, PWSTR, w};

/// Window message posted from capture worker to `CameraWindow` HWND when a new frame is ready.
const WM_APP_CAMERA_FRAME: u32 = WM_APP + 105;
/// Notification message posted from `CameraWindow` to owner overlay HWND (`wparam = 1` hide, `0` config updated).
pub const WM_APP_CAMERA_EVENT: u32 = WM_APP + 106;

const CAMERA_WINDOW_CLASS: PCWSTR = w!("CapInkCameraBubbleWindow");

const IDM_CAM_CIRCLE: usize = 5001;
const IDM_CAM_SQUARE: usize = 5002;
const IDM_CAM_SQUIRCLE: usize = 5003;
const IDM_CAM_OVAL: usize = 5004;
const IDM_CAM_PORTRAIT: usize = 5005;
const IDM_CAM_WIDE: usize = 5006;

const IDM_CAM_FILTER_NONE: usize = 5010;
const IDM_CAM_FILTER_WARM: usize = 5011;
const IDM_CAM_FILTER_COOL: usize = 5012;
const IDM_CAM_FILTER_STUDIO: usize = 5013;
const IDM_CAM_FILTER_BW: usize = 5014;

const IDM_CAM_RING_OFF: usize = 5020;
const IDM_CAM_RING_DAYLIGHT: usize = 5021;
const IDM_CAM_RING_WARM: usize = 5022;
const IDM_CAM_RING_SOFT: usize = 5023;

const IDM_CAM_ZOOM_100: usize = 5030;
const IDM_CAM_ZOOM_150: usize = 5031;
const IDM_CAM_ZOOM_200: usize = 5032;
const IDM_CAM_ZOOM_250: usize = 5033;

const IDM_CAM_MIRROR: usize = 5040;
const IDM_CAM_BORDER: usize = 5041;
const IDM_CAM_SHADOW: usize = 5042;
const IDM_CAM_LABEL: usize = 5043;
const IDM_CAM_EXCLUDE_CAPTURE: usize = 5044;
const IDM_CAM_SIZE_S: usize = 5045;
const IDM_CAM_SIZE_M: usize = 5046;
const IDM_CAM_SIZE_L: usize = 5047;
const IDM_CAM_CYCLE_CORNER: usize = 5048;
const IDM_CAM_HIDE: usize = 5049;

const IDM_CAM_DEVICE_BASE: usize = 5050;
const MAX_CAM_MENU_DEVICES: usize = 8;
const IDM_CAM_SIZE_XL: usize = IDM_CAM_DEVICE_BASE + MAX_CAM_MENU_DEVICES;

/// Pixel format of a captured raw camera frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawVideoFormat {
    /// 32-bit RGB (BGRX) packed frame.
    Rgb32,
    /// 24-bit RGB packed frame.
    Rgb24,
    /// Planar YUV 4:2:0 semi-planar (NV12) frame.
    Nv12,
    /// Packed YUV 4:2:2 (YUY2) frame.
    Yuy2,
}

/// Latest raw video frame shared between the capture thread and renderer.
#[derive(Debug, Clone)]
pub struct CameraFrameSlot {
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Row stride in bytes (negative for bottom-up buffers).
    pub stride: i32,
    /// Pixel encoding of `data`.
    pub format: RawVideoFormat,
    /// Raw pixel bytes.
    pub data: Vec<u8>,
    /// Monotonically increasing frame sequence number.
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

/// Computes centered source crop rectangle `(x, y, w, h)` for a target aspect ratio and zoom factor.
#[inline]
pub fn center_crop_dims_zoomed(
    src_w: u32,
    src_h: u32,
    dst_w: u32,
    dst_h: u32,
    zoom: f32,
) -> (u32, u32, u32, u32) {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return (0, 0, src_w, src_h);
    }
    let src_ar = (src_w as f32) / (src_h as f32);
    let dst_ar = (dst_w as f32) / (dst_h as f32);
    let (ox, oy, cw, ch) = if src_ar > dst_ar {
        let crop_w = ((src_h as f32) * dst_ar).round().clamp(1.0, src_w as f32) as u32;
        let off_x = (src_w - crop_w) / 2;
        (off_x, 0, crop_w, src_h)
    } else {
        let crop_h = ((src_w as f32) / dst_ar).round().clamp(1.0, src_h as f32) as u32;
        let off_y = (src_h - crop_h) / 2;
        (0, off_y, src_w, crop_h)
    };
    let z = if zoom.is_finite() {
        zoom.clamp(1.0, 3.0)
    } else {
        1.0
    };
    if z <= 1.005 {
        return (ox, oy, cw, ch);
    }
    let zw = ((cw as f32) / z).round().clamp(1.0, cw as f32) as u32;
    let zh = ((ch as f32) / z).round().clamp(1.0, ch as f32) as u32;
    (ox + (cw - zw) / 2, oy + (ch - zh) / 2, zw, zh)
}

const fn build_channel_lut(scale_pct: i32, bias_pct: i32) -> [u8; 256] {
    let mut lut = [0u8; 256];
    let mut i = 0usize;
    while i < 256 {
        let val = scale_pct * (i as i32) + bias_pct;
        let rounded = if val >= 0 {
            (val + 50) / 100
        } else {
            (val - 50) / 100
        };
        lut[i] = if rounded <= 0 {
            0
        } else if rounded >= 255 {
            255
        } else {
            rounded as u8
        };
        i += 1;
    }
    lut
}

const WARM_R_LUT: [u8; 256] = build_channel_lut(110, 800);
const WARM_G_LUT: [u8; 256] = build_channel_lut(102, 200);
const WARM_B_LUT: [u8; 256] = build_channel_lut(88, 0);

const COOL_R_LUT: [u8; 256] = build_channel_lut(90, 0);
const COOL_G_LUT: [u8; 256] = build_channel_lut(102, 200);
const COOL_B_LUT: [u8; 256] = build_channel_lut(112, 800);

// 128.0 + (f - 128.0) * 1.20 + 6.0 == (120 * f - 1960) / 100
const STUDIO_LUT: [u8; 256] = build_channel_lut(120, -1960);

#[inline]
fn apply_rgb_luts_bgra(bgra: &mut [u8], b_lut: &[u8; 256], g_lut: &[u8; 256], r_lut: &[u8; 256]) {
    for px in bgra.as_chunks_mut::<4>().0 {
        px[0] = b_lut[px[0] as usize];
        px[1] = g_lut[px[1] as usize];
        px[2] = r_lut[px[2] as usize];
    }
}

/// Applies zero-allocation compile-time 256-entry RGB LUT filters in-place on unmasked BGRA pixels (`A == 255`).
pub fn apply_camera_filter_bgra(bgra: &mut [u8], filter: CameraFilter) {
    match filter {
        CameraFilter::None => {}
        CameraFilter::Warm => apply_rgb_luts_bgra(bgra, &WARM_B_LUT, &WARM_G_LUT, &WARM_R_LUT),
        CameraFilter::Cool => apply_rgb_luts_bgra(bgra, &COOL_B_LUT, &COOL_G_LUT, &COOL_R_LUT),
        CameraFilter::StudioContrast => {
            apply_rgb_luts_bgra(bgra, &STUDIO_LUT, &STUDIO_LUT, &STUDIO_LUT)
        }
        CameraFilter::BlackAndWhite => {
            for px in bgra.as_chunks_mut::<4>().0 {
                let luma =
                    ((77 * u32::from(px[2]) + 150 * u32::from(px[1]) + 29 * u32::from(px[0])) >> 8)
                        as u8;
                px[0] = luma;
                px[1] = luma;
                px[2] = luma;
            }
        }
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

/// Scales, center-crops (with optional zoom), and optionally mirrors `RGB32` (`BGRX`) into premultiplied BGRA8.
#[allow(clippy::too_many_arguments)]
pub fn rgb32_to_premul_bgra_zoomed(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    stride: i32,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    mirror: bool,
    zoom: f32,
) -> bool {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return false;
    }
    let row_abs = stride.unsigned_abs().max(src_w * 4) as usize;
    let needed = row_abs.saturating_mul(src_h as usize);
    let dst_row_bytes = (dst_w as usize).saturating_mul(4);
    let dst_needed = dst_row_bytes.saturating_mul(dst_h as usize);
    if src.len() < needed || dst.len() < dst_needed {
        return false;
    }
    let (ox, oy, cw, ch) = center_crop_dims_zoomed(src_w, src_h, dst_w, dst_h, zoom);
    let bottom_up = stride < 0;
    let x_step_q = (cw / dst_w) as usize;
    let x_step_r = cw % dst_w;
    let y_step_q = ch / dst_h;
    let y_step_r = ch % dst_h;
    let mut sy_logical = oy;
    let mut y_rem = 0u32;

    for dy in 0..dst_h {
        let sy = if bottom_up {
            (src_h - 1).saturating_sub(sy_logical)
        } else {
            sy_logical
        };
        let row_off = (sy as usize) * row_abs;
        let src_row = &src[row_off..row_off + (src_w as usize) * 4];
        let out_off = (dy as usize) * dst_row_bytes;
        let dst_pixels = dst[out_off..out_off + dst_row_bytes].as_chunks_mut::<4>().0;

        let mut sx = ox as usize;
        let mut x_rem = 0u32;
        if mirror {
            for out_px in dst_pixels.iter_mut().rev() {
                let p = sx * 4;
                *out_px = [src_row[p], src_row[p + 1], src_row[p + 2], 255];
                sx += x_step_q;
                x_rem += x_step_r;
                if x_rem >= dst_w {
                    x_rem -= dst_w;
                    sx += 1;
                }
            }
        } else {
            for out_px in dst_pixels.iter_mut() {
                let p = sx * 4;
                *out_px = [src_row[p], src_row[p + 1], src_row[p + 2], 255];
                sx += x_step_q;
                x_rem += x_step_r;
                if x_rem >= dst_w {
                    x_rem -= dst_w;
                    sx += 1;
                }
            }
        }

        sy_logical += y_step_q;
        y_rem += y_step_r;
        if y_rem >= dst_h {
            y_rem -= dst_h;
            sy_logical += 1;
        }
    }
    true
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
    rgb32_to_premul_bgra_zoomed(src, src_w, src_h, stride, dst, dst_w, dst_h, mirror, 1.0)
}

/// Scales, center-crops (with optional zoom), and optionally mirrors 24-bit `RGB24` (`BGR`).
#[allow(clippy::too_many_arguments)]
pub fn rgb24_to_premul_bgra_zoomed(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    stride: i32,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    mirror: bool,
    zoom: f32,
) -> bool {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return false;
    }
    let row_abs = stride.unsigned_abs().max(src_w * 3) as usize;
    let needed = row_abs.saturating_mul(src_h as usize);
    let dst_row_bytes = (dst_w as usize).saturating_mul(4);
    let dst_needed = dst_row_bytes.saturating_mul(dst_h as usize);
    if src.len() < needed || dst.len() < dst_needed {
        return false;
    }
    let (ox, oy, cw, ch) = center_crop_dims_zoomed(src_w, src_h, dst_w, dst_h, zoom);
    let bottom_up = stride < 0;
    let x_step_q = (cw / dst_w) as usize;
    let x_step_r = cw % dst_w;
    let y_step_q = ch / dst_h;
    let y_step_r = ch % dst_h;
    let mut sy_logical = oy;
    let mut y_rem = 0u32;

    for dy in 0..dst_h {
        let sy = if bottom_up {
            (src_h - 1).saturating_sub(sy_logical)
        } else {
            sy_logical
        };
        let row_off = (sy as usize) * row_abs;
        let src_row = &src[row_off..row_off + (src_w as usize) * 3];
        let out_off = (dy as usize) * dst_row_bytes;
        let dst_pixels = dst[out_off..out_off + dst_row_bytes].as_chunks_mut::<4>().0;

        let mut sx = ox as usize;
        let mut x_rem = 0u32;
        if mirror {
            for out_px in dst_pixels.iter_mut().rev() {
                let p = sx * 3;
                *out_px = [src_row[p], src_row[p + 1], src_row[p + 2], 255];
                sx += x_step_q;
                x_rem += x_step_r;
                if x_rem >= dst_w {
                    x_rem -= dst_w;
                    sx += 1;
                }
            }
        } else {
            for out_px in dst_pixels.iter_mut() {
                let p = sx * 3;
                *out_px = [src_row[p], src_row[p + 1], src_row[p + 2], 255];
                sx += x_step_q;
                x_rem += x_step_r;
                if x_rem >= dst_w {
                    x_rem -= dst_w;
                    sx += 1;
                }
            }
        }

        sy_logical += y_step_q;
        y_rem += y_step_r;
        if y_rem >= dst_h {
            y_rem -= dst_h;
            sy_logical += 1;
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
    rgb24_to_premul_bgra_zoomed(src, src_w, src_h, stride, dst, dst_w, dst_h, mirror, 1.0)
}

/// Scales, center-crops (with optional zoom), and optionally mirrors `NV12` (YUV 4:2:0).
#[allow(clippy::too_many_arguments)]
pub fn nv12_to_premul_bgra_zoomed(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    stride: i32,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    mirror: bool,
    zoom: f32,
) -> bool {
    if src_w < 2 || src_h < 2 || dst_w == 0 || dst_h == 0 {
        return false;
    }
    let row_abs = stride.unsigned_abs().max(src_w) as usize;
    let y_plane_bytes = row_abs.saturating_mul(src_h as usize);
    let uv_plane_bytes = row_abs.saturating_mul((src_h as usize).div_ceil(2));
    let dst_row_bytes = (dst_w as usize).saturating_mul(4);
    let dst_needed = dst_row_bytes.saturating_mul(dst_h as usize);
    if src.len() < y_plane_bytes.saturating_add(uv_plane_bytes) || dst.len() < dst_needed {
        return false;
    }
    let (ox, oy, cw, ch) = center_crop_dims_zoomed(src_w, src_h, dst_w, dst_h, zoom);
    let x_step_q = (cw / dst_w) as usize;
    let x_step_r = cw % dst_w;
    let y_step_q = ch / dst_h;
    let y_step_r = ch % dst_h;
    let mut sy = oy;
    let mut y_rem = 0u32;

    for dy in 0..dst_h {
        let y_row = (sy as usize) * row_abs;
        let uv_row = y_plane_bytes + ((sy as usize) / 2) * row_abs;
        let y_src = &src[y_row..y_row + row_abs];
        let uv_src = &src[uv_row..uv_row + row_abs];
        let out_off = (dy as usize) * dst_row_bytes;
        let dst_pixels = dst[out_off..out_off + dst_row_bytes].as_chunks_mut::<4>().0;

        let mut sx = ox as usize;
        let mut x_rem = 0u32;
        if mirror {
            for out_px in dst_pixels.iter_mut().rev() {
                let y_val = y_src[sx];
                let uv_idx = sx & !1;
                let u_val = uv_src.get(uv_idx).copied().unwrap_or(128);
                let v_val = uv_src.get(uv_idx + 1).copied().unwrap_or(128);
                let (r, g, b) = yuv_to_rgb_bt601(y_val, u_val, v_val);
                *out_px = [b, g, r, 255];
                sx += x_step_q;
                x_rem += x_step_r;
                if x_rem >= dst_w {
                    x_rem -= dst_w;
                    sx += 1;
                }
            }
        } else {
            for out_px in dst_pixels.iter_mut() {
                let y_val = y_src[sx];
                let uv_idx = sx & !1;
                let u_val = uv_src.get(uv_idx).copied().unwrap_or(128);
                let v_val = uv_src.get(uv_idx + 1).copied().unwrap_or(128);
                let (r, g, b) = yuv_to_rgb_bt601(y_val, u_val, v_val);
                *out_px = [b, g, r, 255];
                sx += x_step_q;
                x_rem += x_step_r;
                if x_rem >= dst_w {
                    x_rem -= dst_w;
                    sx += 1;
                }
            }
        }

        sy += y_step_q;
        y_rem += y_step_r;
        if y_rem >= dst_h {
            y_rem -= dst_h;
            sy += 1;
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
    nv12_to_premul_bgra_zoomed(src, src_w, src_h, stride, dst, dst_w, dst_h, mirror, 1.0)
}

/// Scales, center-crops (with optional zoom), and optionally mirrors packed `YUY2` (`Y0 U0 Y1 V0`).
#[allow(clippy::too_many_arguments)]
pub fn yuy2_to_premul_bgra_zoomed(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    stride: i32,
    dst: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    mirror: bool,
    zoom: f32,
) -> bool {
    if src_w < 2 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return false;
    }
    let row_abs = stride.unsigned_abs().max(src_w * 2) as usize;
    let needed = row_abs.saturating_mul(src_h as usize);
    let dst_row_bytes = (dst_w as usize).saturating_mul(4);
    let dst_needed = dst_row_bytes.saturating_mul(dst_h as usize);
    if src.len() < needed || dst.len() < dst_needed {
        return false;
    }
    let (ox, oy, cw, ch) = center_crop_dims_zoomed(src_w, src_h, dst_w, dst_h, zoom);
    let x_step_q = (cw / dst_w) as usize;
    let x_step_r = cw % dst_w;
    let y_step_q = ch / dst_h;
    let y_step_r = ch % dst_h;
    let mut sy = oy;
    let mut y_rem = 0u32;

    for dy in 0..dst_h {
        let row_off = (sy as usize) * row_abs;
        let src_row = &src[row_off..row_off + row_abs];
        let out_off = (dy as usize) * dst_row_bytes;
        let dst_pixels = dst[out_off..out_off + dst_row_bytes].as_chunks_mut::<4>().0;

        let mut sx = ox as usize;
        let mut x_rem = 0u32;
        if mirror {
            for out_px in dst_pixels.iter_mut().rev() {
                let macro_idx = (sx / 2) * 4;
                let y_val = if (sx & 1) == 0 {
                    src_row[macro_idx]
                } else {
                    src_row[macro_idx + 2]
                };
                let (r, g, b) =
                    yuv_to_rgb_bt601(y_val, src_row[macro_idx + 1], src_row[macro_idx + 3]);
                *out_px = [b, g, r, 255];
                sx += x_step_q;
                x_rem += x_step_r;
                if x_rem >= dst_w {
                    x_rem -= dst_w;
                    sx += 1;
                }
            }
        } else {
            for out_px in dst_pixels.iter_mut() {
                let macro_idx = (sx / 2) * 4;
                let y_val = if (sx & 1) == 0 {
                    src_row[macro_idx]
                } else {
                    src_row[macro_idx + 2]
                };
                let (r, g, b) =
                    yuv_to_rgb_bt601(y_val, src_row[macro_idx + 1], src_row[macro_idx + 3]);
                *out_px = [b, g, r, 255];
                sx += x_step_q;
                x_rem += x_step_r;
                if x_rem >= dst_w {
                    x_rem -= dst_w;
                    sx += 1;
                }
            }
        }

        sy += y_step_q;
        y_rem += y_step_r;
        if y_rem >= dst_h {
            y_rem -= dst_h;
            sy += 1;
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
    yuy2_to_premul_bgra_zoomed(src, src_w, src_h, stride, dst, dst_w, dst_h, mirror, 1.0)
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
    let clean_size = clamp_camera_bubble_size_dip(size_dip);
    let (wx, wy, ww, wh) = work_rect;
    let ww_i = (ww as i32).max(160);
    let wh_i = (wh as i32).max(120);
    let margin = (24.0 * scale).round() as i32;

    let (raw_w, raw_h) = match shape {
        CameraShape::Circle | CameraShape::RoundedSquare | CameraShape::Squircle => {
            let s = (clean_size * scale).round() as i32;
            (s, s)
        }
        CameraShape::Oval => {
            let h = (clean_size * scale).round() as i32;
            let w = ((h as f32) * 0.84).round() as i32;
            (w, h)
        }
        CameraShape::Portrait => {
            let w = (clean_size * 0.78 * scale).round() as i32;
            let h = ((w as f32) * 4.0 / 3.0).round() as i32;
            (w, h)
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
    let eff_r = r.clamp(0.0, hw.min(hh).max(0.0));
    let qx = px.abs() - (hw - eff_r);
    let qy = py.abs() - (hh - eff_r);
    let out_len = (qx.max(0.0) * qx.max(0.0) + qy.max(0.0) * qy.max(0.0)).sqrt();
    let in_dist = qx.max(qy).min(0.0);
    out_len + in_dist - eff_r
}

#[inline]
fn camera_shape_sdf(
    px: f32,
    py: f32,
    half_w: f32,
    half_h: f32,
    shape: CameraShape,
    corner_r: f32,
) -> f32 {
    match shape {
        CameraShape::Circle => (px * px + py * py).sqrt() - corner_r,
        CameraShape::Oval => {
            let nx = px / half_w.max(1.0);
            let ny = py / half_h.max(1.0);
            ((nx * nx + ny * ny).sqrt() - 1.0) * half_w.min(half_h)
        }
        CameraShape::RoundedSquare
        | CameraShape::Squircle
        | CameraShape::Portrait
        | CameraShape::Wide16x9 => signed_dist_rounded_rect(px, py, half_w, half_h, corner_r),
    }
}

#[inline]
fn div255(v: u32) -> u8 {
    (((v + 128) * 257) >> 16).min(255) as u8
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CameraMaskKey {
    width: u32,
    height: u32,
    shape: CameraShape,
    border_enabled: bool,
    border_px_q: u16,
    ring_light: CameraRingLight,
    shadow_enabled: bool,
    opacity_q: u16,
}

#[derive(Debug, Clone, Copy, Default)]
struct CameraMaskPixel {
    inner_a: u8,
    border_a: u8,
    ring_a: u8,
    shadow_a: u8,
}

/// Cached alpha/border/shadow mask applied to camera bubble frames.
pub struct CameraMaskCache {
    key: Option<CameraMaskKey>,
    pixels: Vec<CameraMaskPixel>,
}

impl Default for CameraMaskCache {
    fn default() -> Self {
        Self::new()
    }
}

impl CameraMaskCache {
    /// Creates an empty camera mask cache.
    pub fn new() -> Self {
        Self {
            key: None,
            pixels: Vec::new(),
        }
    }

    /// Applies the cached bubble shape, border, ring light, shadow, and opacity mask to `bgra`.
    #[allow(clippy::too_many_arguments)]
    pub fn apply(
        &mut self,
        bgra: &mut [u8],
        width: u32,
        height: u32,
        shape: CameraShape,
        border_enabled: bool,
        border_color: ColorRgba,
        border_px: f32,
        ring_light: CameraRingLight,
        shadow_enabled: bool,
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
        let b_px = if border_enabled && border_px.is_finite() {
            border_px.clamp(0.0, 18.0)
        } else {
            0.0
        };
        let next_key = CameraMaskKey {
            width,
            height,
            shape,
            border_enabled: b_px > 0.01,
            border_px_q: (b_px * 4.0).round() as u16,
            ring_light,
            shadow_enabled,
            opacity_q: (op * 1000.0).round() as u16,
        };
        if self.key != Some(next_key) {
            self.rebuild(next_key);
        }

        let (ring_r, ring_g, ring_b) = match ring_light {
            CameraRingLight::Off => (0u32, 0, 0),
            CameraRingLight::Daylight => (240u32, 248, 255),
            CameraRingLight::Warm => (255u32, 224, 178),
            CameraRingLight::SoftGlow => (255u32, 246, 250),
        };
        let br = u32::from(border_color.r);
        let bg = u32::from(border_color.g);
        let bb = u32::from(border_color.b);

        for (px, mp) in bgra[..expected]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.pixels.iter())
        {
            if mp.inner_a == 255 && mp.border_a == 0 && mp.ring_a == 0 {
                px[3] = 255;
                continue;
            }
            let cov = u32::from(mp.inner_a) + u32::from(mp.border_a);
            if cov == 0 && mp.shadow_a == 0 {
                *px = [0, 0, 0, 0];
                continue;
            }
            if cov == 0 {
                *px = [0, 0, 0, mp.shadow_a];
                continue;
            }
            let mut sb = u32::from(px[0]);
            let mut sg = u32::from(px[1]);
            let mut sr = u32::from(px[2]);
            if mp.ring_a > 0 {
                let ra = u32::from(mp.ring_a);
                let inv = 255 - ra;
                sb = u32::from(div255(sb * inv + ring_b * ra));
                sg = u32::from(div255(sg * inv + ring_g * ra));
                sr = u32::from(div255(sr * inv + ring_r * ra));
            }
            let ia = u32::from(mp.inner_a);
            let ba = u32::from(mp.border_a);
            let clamped_cov = cov.min(255);
            let total_a = clamped_cov
                + if mp.shadow_a > 0 {
                    u32::from(div255((255 - clamped_cov) * u32::from(mp.shadow_a)))
                } else {
                    0
                };
            px[0] = div255(sb * ia + bb * ba);
            px[1] = div255(sg * ia + bg * ba);
            px[2] = div255(sr * ia + br * ba);
            px[3] = total_a.min(255) as u8;
        }
    }

    fn rebuild(&mut self, key: CameraMaskKey) {
        let len = (key.width as usize).saturating_mul(key.height as usize);
        self.pixels.resize(len, CameraMaskPixel::default());
        let w = key.width;
        let h = key.height;
        let op = f32::from(key.opacity_q) / 1000.0;
        let b_thick = f32::from(key.border_px_q) * 0.25;
        let inset = if key.shadow_enabled { 4.0 } else { 1.0 };
        let cx = (w as f32) * 0.5;
        let cy = (h as f32) * 0.5;
        let half_w = (cx - inset).max(4.0);
        let half_h = (cy - inset).max(4.0);
        let corner_r = match key.shape {
            CameraShape::Circle => half_w.min(half_h),
            CameraShape::Oval => half_w.min(half_h),
            CameraShape::RoundedSquare => (half_w.min(half_h) * 0.28).max(12.0),
            CameraShape::Squircle => (half_w.min(half_h) * 0.44).max(16.0),
            CameraShape::Portrait => (half_w.min(half_h) * 0.22).max(10.0),
            CameraShape::Wide16x9 => (half_h * 0.24).max(10.0),
        };
        let ring_band = if !matches!(key.ring_light, CameraRingLight::Off) {
            (half_w.min(half_h) * 0.16).clamp(8.0, 26.0)
        } else {
            0.0
        };
        let ring_peak = match key.ring_light {
            CameraRingLight::Off => 0.0,
            CameraRingLight::Daylight => 0.34,
            CameraRingLight::Warm => 0.36,
            CameraRingLight::SoftGlow => 0.28,
        };

        for y in 0..h {
            let py = (y as f32 + 0.5) - cy;
            for x in 0..w {
                let px = (x as f32 + 0.5) - cx;
                let sd = camera_shape_sdf(px, py, half_w, half_h, key.shape, corner_r);
                let cov = (0.75 - sd).clamp(0.0, 1.0) * op;
                let inner_cov = if b_thick > 0.0 {
                    ((-b_thick - sd) + 0.75).clamp(0.0, 1.0) * op
                } else {
                    cov
                };
                let ring_a = if ring_band > 0.0 && sd < -b_thick && sd > -(b_thick + ring_band) {
                    let t = 1.0 - ((-sd - b_thick) / ring_band).clamp(0.0, 1.0);
                    (t * t * ring_peak * 255.0).round().clamp(0.0, 255.0) as u8
                } else {
                    0
                };
                let shadow_a = if key.shadow_enabled && sd > 0.0 {
                    let sd_s = camera_shape_sdf(
                        px,
                        py - 2.0,
                        half_w + 1.0,
                        half_h + 1.0,
                        key.shape,
                        corner_r + 1.0,
                    );
                    if sd_s < 5.5 {
                        let s = (1.0 - (sd_s.max(0.0) / 5.5)).clamp(0.0, 1.0);
                        (s * s * 0.32 * op * 255.0).round().clamp(0.0, 255.0) as u8
                    } else {
                        0
                    }
                } else {
                    0
                };
                let cov_a = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
                let inner_a = ((inner_cov * 255.0).round().clamp(0.0, 255.0) as u8).min(cov_a);
                let border_a = cov_a.saturating_sub(inner_a);
                self.pixels[(y * w + x) as usize] = CameraMaskPixel {
                    inner_a,
                    border_a,
                    ring_a,
                    shadow_a,
                };
            }
        }
        self.key = Some(key);
    }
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
    let mut cache = CameraMaskCache::new();
    cache.apply(
        bgra,
        width,
        height,
        shape,
        border_enabled,
        border_color,
        border_px,
        CameraRingLight::Off,
        false,
        opacity,
    );
}

/// Renders a crisp dark frosted avatar silhouette when no physical webcam is attached or available.
#[allow(clippy::too_many_arguments)]
pub fn render_camera_placeholder_with(
    bgra: &mut [u8],
    width: u32,
    height: u32,
    shape: CameraShape,
    border_enabled: bool,
    border_color: ColorRgba,
    border_px: f32,
    ring_light: CameraRingLight,
    shadow_enabled: bool,
    opacity: f32,
    mask_cache: Option<&mut CameraMaskCache>,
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
    if let Some(cache) = mask_cache {
        cache.apply(
            bgra,
            width,
            height,
            shape,
            border_enabled,
            border_color,
            border_px,
            ring_light,
            shadow_enabled,
            opacity,
        );
    } else {
        let mut local = CameraMaskCache::new();
        local.apply(
            bgra,
            width,
            height,
            shape,
            border_enabled,
            border_color,
            border_px,
            ring_light,
            shadow_enabled,
            opacity,
        );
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
    render_camera_placeholder_with(
        bgra,
        width,
        height,
        shape,
        border_enabled,
        border_color,
        3.5,
        CameraRingLight::Off,
        false,
        opacity,
        None,
    );
}

const MF_VERSION_WIN7: u32 = (0x0002u32 << 16) | 0x0070;

/// Cached list of video capture device names refreshed asynchronously so Tray/Settings never block.
struct CameraDeviceCacheState {
    devices: Vec<String>,
    last_refresh: Option<Instant>,
    refreshing: bool,
}

static CAMERA_DEVICE_CACHE: OnceLock<Mutex<CameraDeviceCacheState>> = OnceLock::new();

fn device_cache_mutex() -> &'static Mutex<CameraDeviceCacheState> {
    CAMERA_DEVICE_CACHE.get_or_init(|| {
        Mutex::new(CameraDeviceCacheState {
            devices: Vec::new(),
            last_refresh: None,
            refreshing: false,
        })
    })
}

/// Triggers a non-blocking background refresh of the webcam device cache if stale (> 5s).
pub fn warm_video_devices_async() {
    let should_spawn = {
        let Ok(mut g) = device_cache_mutex().lock() else {
            return;
        };
        let stale = g
            .last_refresh
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(5));
        if stale && !g.refreshing {
            g.refreshing = true;
            true
        } else {
            false
        }
    };
    if should_spawn {
        let _ = thread::Builder::new()
            .name("capink-cam-enum".to_owned())
            .spawn(|| {
                let devs = enumerate_video_devices();
                if let Ok(mut g) = device_cache_mutex().lock() {
                    g.devices = devs;
                    g.last_refresh = Some(Instant::now());
                    g.refreshing = false;
                }
            });
    }
}

/// Returns cached webcam names immediately (0ms UI wait) while refreshing stale cache asynchronously.
pub fn enumerate_video_devices_cached() -> Vec<String> {
    let (cached, never_loaded) = if let Ok(g) = device_cache_mutex().lock() {
        (g.devices.clone(), g.last_refresh.is_none())
    } else {
        return Vec::new();
    };
    warm_video_devices_async();
    if never_loaded && cached.is_empty() {
        let devs = enumerate_video_devices();
        if let Ok(mut g) = device_cache_mutex().lock() {
            g.devices = devs.clone();
            g.last_refresh = Some(Instant::now());
            g.refreshing = false;
        }
        return devs;
    }
    cached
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

/// Number of MediaFoundation capture workers currently alive. Tests use it
/// to prove Drop/restart never overlap two workers on the same device (#125).
static ACTIVE_CAPTURE_WORKERS: AtomicUsize = AtomicUsize::new(0);

struct CaptureWorkerGuard {
    done: Arc<AtomicBool>,
}

impl CaptureWorkerGuard {
    /// Counts this worker only if no other worker is alive (atomic 0 to 1), so two workers can
    /// never overlap on the same device (#125).
    fn try_acquire(done: Arc<AtomicBool>) -> Option<Self> {
        ACTIVE_CAPTURE_WORKERS
            .compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst)
            .ok()
            .map(|_| Self { done })
    }
}

impl Drop for CaptureWorkerGuard {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
        ACTIVE_CAPTURE_WORKERS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Worker handles detached after a bounded stop timed out. Kept joinable so
/// they can be reaped later; while any is alive the device stays excluded
/// because a replacement worker waits for the old one before opening it.
static PENDING_WORKER_JOINS: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

fn reap_pending_worker_joins() {
    if let Ok(mut pending) = PENDING_WORKER_JOINS.lock() {
        let mut idx = 0;
        while idx < pending.len() {
            if pending[idx].is_finished() {
                let handle = pending.remove(idx);
                let _ = handle.join();
            } else {
                idx += 1;
            }
        }
    }
}

/// Waits at most `timeout` for the worker marked by `done`, joining it when
/// finished. Returns false on timeout with the handle left in `join` so the
/// caller can park it as pending instead of blocking the UI thread forever.
fn wait_worker_done(
    done: &AtomicBool,
    join: &mut Option<JoinHandle<()>>,
    timeout: Duration,
) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if done.load(Ordering::SeqCst) || join.is_none() {
            if let Some(handle) = join.take() {
                let _ = handle.join();
            }
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

/// `IMFMediaSource` handle shared between the capture worker and the
/// control thread solely to publish the live source for shutdown.
///
/// SAFETY: Media Foundation objects are free-threaded; the only cross-thread
/// operations performed through this wrapper are COM reference counting
/// (`Clone`) and `IMFMediaSource::Shutdown` from `stop_and_join`. The interface
/// does not opt into `Send` itself (raw vtable pointer field), hence the
/// explicit assertion, scoped to this shutdown-only use.
struct SharedMediaSource(IMFMediaSource);

impl Clone for SharedMediaSource {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

// SAFETY: see `SharedMediaSource` doc comment.
unsafe impl Send for SharedMediaSource {}

struct MediaFoundationCapture {
    stop_flag: Arc<AtomicBool>,
    done_flag: Arc<AtomicBool>,
    /// Live media source published by the worker so `stop_and_join` can shut
    /// it down from the control thread, unblocking a pending `ReadSample`.
    source_slot: Arc<Mutex<Option<SharedMediaSource>>>,
    join: Option<JoinHandle<()>>,
}

/// Upper bound for the control-thread stop wait in `Drop`. A cooperative
/// worker exits in milliseconds once stopped/shut down; a wedged one is
/// parked as pending instead of freezing the UI indefinitely.
const CAPTURE_STOP_TIMEOUT: Duration = Duration::from_secs(1);

impl MediaFoundationCapture {
    fn start(
        hwnd: HWND,
        device_index: u32,
        target_fps: u16,
        frame_slot: Arc<Mutex<CameraFrameSlot>>,
    ) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let source_slot: Arc<Mutex<Option<SharedMediaSource>>> = Arc::new(Mutex::new(None));
        reap_pending_worker_joins();
        // A previous worker may still be stopping (bounded stop timed out). The new worker is
        // always spawned: it waits inside `capture_worker_loop` until the old one has exited
        // before opening the device, so the camera is never left without a capture (#125).
        let done_flag = Arc::new(AtomicBool::new(false));
        let stop_worker = Arc::clone(&stop_flag);
        let source_worker = Arc::clone(&source_slot);
        let done_worker = Arc::clone(&done_flag);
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
                    source_worker,
                    done_worker,
                );
            })
            .ok();
        Self {
            stop_flag,
            done_flag,
            source_slot,
            join,
        }
    }

    /// Signals stop and shuts the published media source down so a worker
    /// blocked in `ReadSample` (or still creating its reader) wakes up.
    /// `Shutdown` errors are logged, not swallowed.
    fn request_stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        let published = self.source_slot.lock().ok().and_then(|slot| slot.clone());
        if let Some(src) = published {
            // SAFETY: `src` is a live IMFMediaSource published by the worker;
            // `IMFMediaSource::Shutdown` is what interrupts its blocking reads
            // (`MFShutdownObject` only queries `IMFShutdown`). The worker may
            // race to shut it down too; a repeated Shutdown is harmless.
            unsafe {
                if let Err(e) = src.0.Shutdown() {
                    eprintln!("[capink] camera media source Shutdown failed: {e}");
                }
            }
        }
    }

    /// Requests stop, then waits at most `timeout` for the worker to exit
    /// and joins it. Returns false on timeout (handle retained by caller).
    fn stop_and_join_bounded(&mut self, timeout: Duration) -> bool {
        self.request_stop();
        wait_worker_done(&self.done_flag, &mut self.join, timeout)
    }

    /// Bounded stop used by `Drop`: joins the worker when it exits within
    /// `CAPTURE_STOP_TIMEOUT`; otherwise parks the handle as pending so the
    /// UI thread stays responsive. While parked, a replacement worker waits
    /// without opening the device until the old one exits (#125).
    fn stop_and_join(&mut self) {
        if self.stop_and_join_bounded(CAPTURE_STOP_TIMEOUT) {
            return;
        }
        eprintln!("[capink] camera worker still stopping after timeout; parking handle");
        if let Some(handle) = self.join.take()
            && let Ok(mut pending) = PENDING_WORKER_JOINS.lock()
        {
            pending.push(handle);
        }
    }
}

impl Drop for MediaFoundationCapture {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

struct BufferLockGuard<'a>(&'a IMFMediaBuffer);

impl Drop for BufferLockGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: Guard is constructed only after a successful `IMFMediaBuffer::Lock`.
        unsafe {
            let _ = self.0.Unlock();
        }
    }
}

fn subtype_to_raw_format(subtype: GUID) -> Option<RawVideoFormat> {
    if subtype == MFVideoFormat_RGB32 {
        Some(RawVideoFormat::Rgb32)
    } else if subtype == MFVideoFormat_RGB24 {
        Some(RawVideoFormat::Rgb24)
    } else if subtype == MFVideoFormat_NV12 {
        Some(RawVideoFormat::Nv12)
    } else if subtype == MFVideoFormat_YUY2 {
        Some(RawVideoFormat::Yuy2)
    } else {
        None
    }
}

fn negotiate_reader_format(reader: &IMFSourceReader) -> (u32, u32, i32, RawVideoFormat) {
    let first_stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

    // Pick compact >= 640px mode (<= 1280px) so 4K cameras don't choke bubble bandwidth.
    let mut best_size: Option<(i64, u32, u32)> = None;
    for idx in 0..32u32 {
        // SAFETY: Valid GetNativeMediaType index probe on stream 0.
        let Ok(mt) = (unsafe { reader.GetNativeMediaType(first_stream, idx) }) else {
            break;
        };
        // SAFETY: Valid GUID/UINT64 queries on native media type.
        let sub = unsafe { mt.GetGUID(&MF_MT_SUBTYPE) }.unwrap_or(GUID::zeroed());
        let supported = subtype_to_raw_format(sub).is_some() || sub == MFVideoFormat_MJPG;
        if !supported {
            continue;
        }
        // SAFETY: Valid MF_MT_FRAME_SIZE attribute read.
        let packed = unsafe { mt.GetUINT64(&MF_MT_FRAME_SIZE) }.unwrap_or(0);
        let w = (packed >> 32) as u32;
        let h = (packed & 0xFFFF_FFFF) as u32;
        if w < 160 || h < 120 {
            continue;
        }
        let pixels = i64::from(w) * i64::from(h);
        let score = if (640..=1280).contains(&w) {
            pixels
        } else if w > 1280 {
            100_000_000 + pixels
        } else {
            200_000_000 - pixels
        };
        if best_size.is_none_or(|(best_sc, _, _)| score < best_sc) {
            best_size = Some((score, w, h));
        }
    }

    // SAFETY: Constructing a temporary IMFMediaType and negotiating RGB32 / NV12.
    if let Ok(req_mt) = unsafe { MFCreateMediaType() } {
        if let Some((_, bw, bh)) = best_size {
            let packed = (u64::from(bw) << 32) | u64::from(bh);
            // SAFETY: Valid MF_MT_FRAME_SIZE write.
            let _ = unsafe { req_mt.SetUINT64(&MF_MT_FRAME_SIZE, packed) };
        }
        // SAFETY: Valid IMFMediaType subtype & reader negotiation calls.
        let mut set_ok = unsafe {
            req_mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).is_ok()
                && reader
                    .SetCurrentMediaType(first_stream, None, &req_mt)
                    .is_ok()
        };
        if !set_ok {
            // SAFETY: Valid fallback subtype write without forced size.
            if let Ok(fb_mt) = unsafe { MFCreateMediaType() } {
                // SAFETY: Valid RGB32 / NV12 fallback negotiation.
                unsafe {
                    set_ok = fb_mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).is_ok()
                        && reader
                            .SetCurrentMediaType(first_stream, None, &fb_mt)
                            .is_ok();
                    if !set_ok {
                        let _ = fb_mt.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12);
                        let _ = reader.SetCurrentMediaType(first_stream, None, &fb_mt);
                    }
                }
            }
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
    // SAFETY: Valid GUID subtype attribute query; guard against unknown pixel formats.
    let subtype: GUID = unsafe { cur_mt.GetGUID(&MF_MT_SUBTYPE) }.unwrap_or(GUID::zeroed());
    let Some(fmt) = subtype_to_raw_format(subtype) else {
        return (0, 0, 0, RawVideoFormat::Rgb32);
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

/// Resolves the requested camera index against the enumerated device
/// count. An out-of-range request (e.g. the selected camera was just
/// disconnected) yields `None`, so the caller must treat the camera as
/// unavailable instead of silently clamping to a different physical
/// device (#202).
fn resolve_requested_device_index(device_index: u32, enumerated_count: u32) -> Option<usize> {
    let requested = device_index as usize;
    if requested < enumerated_count as usize {
        Some(requested)
    } else {
        None
    }
}

fn clear_camera_slot_on_disconnect(hwnd: HWND, slot: &Arc<Mutex<CameraFrameSlot>>) {
    if let Ok(mut guard) = slot.lock() {
        guard.width = 0;
        guard.height = 0;
        guard.data.clear();
        guard.seq = 0;
    }
    // SAFETY: Posting frame refresh so CameraWindow switches cleanly to placeholder.
    unsafe {
        let _ = PostMessageW(Some(hwnd), WM_APP_CAMERA_FRAME, WPARAM(1), LPARAM(0));
    }
}

fn sleep_stop_responsive(stop: &AtomicBool, dur: Duration) {
    let start = Instant::now();
    while !stop.load(Ordering::Relaxed) && start.elapsed() < dur {
        thread::sleep(Duration::from_millis(40));
    }
}

fn capture_worker_loop(
    hwnd: HWND,
    device_index: u32,
    target_fps: u16,
    stop: Arc<AtomicBool>,
    slot: Arc<Mutex<CameraFrameSlot>>,
    source_slot: Arc<Mutex<Option<SharedMediaSource>>>,
    done: Arc<AtomicBool>,
) {
    // Wait for any previous worker to exit before touching the device; a stop requested while
    // waiting ends this worker without ever opening it.
    let _worker_guard = loop {
        if stop.load(Ordering::SeqCst) {
            done.store(true, Ordering::SeqCst);
            return;
        }
        if let Some(guard) = CaptureWorkerGuard::try_acquire(Arc::clone(&done)) {
            break guard;
        }
        thread::sleep(Duration::from_millis(50));
    };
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

        let mut backoff_ms = 500u64;
        let mut seq = 0u64;
        let min_interval = Duration::from_millis((1_000 / u64::from(target_fps)).max(16));
        let first_stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let err_mask = (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32;

        while !stop.load(Ordering::Relaxed) {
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
                if MFEnumDeviceSources(&attr, &mut devs_ptr, &mut count).is_ok()
                    && !devs_ptr.is_null()
                {
                    if let Some(chosen) = resolve_requested_device_index(device_index, count)
                        && let Some(act) = &*devs_ptr.add(chosen)
                        && let Ok(src) = act.ActivateObject::<IMFMediaSource>()
                    {
                        // Publish immediately, before reader creation:
                        // a stop requested during activation/reader
                        // creation can then shut the source down instead
                        // of waiting with an empty slot (#125).
                        if let Ok(mut published) = source_slot.lock() {
                            *published = Some(SharedMediaSource(src.clone()));
                        }
                        let mut reader_attrs: Option<IMFAttributes> = None;
                        if MFCreateAttributes(&mut reader_attrs, 1).is_ok()
                            && let Some(ra) = reader_attrs
                        {
                            let _ = ra.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);
                            if let Ok(r) = MFCreateSourceReaderFromMediaSource(&src, &ra) {
                                reader = Some(r);
                                media_source = Some(src);
                            } else {
                                let _ = src.Shutdown();
                            }
                        } else {
                            let _ = src.Shutdown();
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
                            || (flags & err_mask) != 0
                        {
                            break;
                        }
                        if let Some(samp) = sample
                            && let Ok(buf) = samp.ConvertToContiguousBuffer()
                        {
                            let mut raw_ptr: *mut u8 = std::ptr::null_mut();
                            let mut cur_len: u32 = 0;
                            if buf.Lock(&mut raw_ptr, None, Some(&mut cur_len)).is_ok() {
                                let _lock_guard = BufferLockGuard(&buf);
                                if !raw_ptr.is_null() && cur_len > 0 {
                                    let bytes =
                                        std::slice::from_raw_parts(raw_ptr, cur_len as usize);
                                    if let Ok(mut guard) = slot.lock() {
                                        guard.width = fw;
                                        guard.height = fh;
                                        guard.stride = stride;
                                        guard.format = fmt;
                                        guard.data.clear();
                                        guard.data.extend_from_slice(bytes);
                                        seq = seq.saturating_add(1);
                                        guard.seq = seq;
                                        backoff_ms = 500;
                                    }
                                    drop(_lock_guard);
                                    let _ = PostMessageW(
                                        Some(hwnd),
                                        WM_APP_CAMERA_FRAME,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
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
            if let Ok(mut published) = source_slot.lock() {
                let _ = published.take();
            }
            if let Some(src) = media_source {
                let _ = src.Shutdown();
                drop(src);
            }
            if stop.load(Ordering::Relaxed) {
                break;
            }
            // Always clear on the retry path (#202): a failed device
            // open must not leave the previous camera's last frame frozen
            // in the shared slot while the bubble should show the
            // camera-unavailable placeholder.
            clear_camera_slot_on_disconnect(hwnd, &slot);
            sleep_stop_responsive(&stop, Duration::from_millis(backoff_ms));
            backoff_ms = (backoff_ms * 2).min(8_000);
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

/// Computes normalized `[0.0, 1.0]` custom corner offsets for a dragged window within `work_rect`.
pub fn clamp_custom_corner_to_work_rect(
    win_left: i32,
    win_top: i32,
    win_w: i32,
    win_h: i32,
    work_rect: (i32, i32, u32, u32),
) -> (f32, f32) {
    let (wx, wy, ww, wh) = work_rect;
    let max_x = (wx + ww as i32 - win_w.max(1)).max(wx);
    let max_y = (wy + wh as i32 - win_h.max(1)).max(wy);
    let cx = win_left.clamp(wx, max_x);
    let cy = win_top.clamp(wy, max_y);
    (
        ((cx - wx) as f32 / (ww.max(1) as f32)).clamp(0.0, 1.0),
        ((cy - wy) as f32 / (wh.max(1) as f32)).clamp(0.0, 1.0),
    )
}

/// Keeps a window of `w` x `h` fully inside `work` (x, y, width, height), preferring the given
/// origin so a dragged bubble stays where the user left it across a DPI change.
fn clamp_window_origin_to_work_rect(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    work: (i32, i32, u32, u32),
) -> (i32, i32) {
    let max_x = work
        .0
        .saturating_add(work.2 as i32)
        .saturating_sub(w)
        .max(work.0);
    let max_y = work
        .1
        .saturating_add(work.3 as i32)
        .saturating_sub(h)
        .max(work.1);
    (x.clamp(work.0, max_x), y.clamp(work.1, max_y))
}

fn apply_camera_capture_visibility(hwnd: HWND, excluded: bool) {
    if hwnd.is_invalid() {
        return;
    }
    let affinity = if excluded {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    // SAFETY: Updating Win32 display affinity on live CameraWindow HWND.
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd, affinity);
    }
}

unsafe fn draw_camera_name_tag(dib: &mut DibBuffer, label: &str, dpi_scale: f32) {
    let trimmed = label.trim();
    if trimmed.is_empty() || dib.width < 110 || dib.height < 80 {
        return;
    }
    let w = dib.width;
    let h = dib.height;
    let sc = dpi_scale.clamp(1.0, 4.0);
    let pill_h = (22.0 * sc).round() as i32;
    let pill_w = ((trimmed.chars().count().min(22) as f32 * 7.5 + 18.0) * sc)
        .round()
        .clamp(56.0 * sc, (w as f32) - 20.0 * sc) as i32;
    let px0 = ((w as i32 - pill_w) / 2).max(4);
    let py1 = (h as i32 - (10.0 * sc).round() as i32).max(pill_h + 4);
    let py0 = (py1 - pill_h).max(4);
    let px1 = (px0 + pill_w).min(w as i32 - 4);
    if px1 <= px0 + 8 || py1 <= py0 + 8 {
        return;
    }

    let rad = ((py1 - py0) as f32) * 0.48;
    let cx = ((px0 + px1) as f32) * 0.5;
    let cy = ((py0 + py1) as f32) * 0.5;
    let hw = ((px1 - px0) as f32) * 0.5;
    let hh = ((py1 - py0) as f32) * 0.5;
    let buf = dib.as_slice_mut();
    for y in py0..py1 {
        let py_f = y as f32 + 0.5 - cy;
        for x in px0..px1 {
            let px_f = x as f32 + 0.5 - cx;
            if signed_dist_rounded_rect(px_f, py_f, hw, hh, rad) <= 0.5 {
                let idx = ((y as u32 * w + x as u32) as usize) * 4;
                buf[idx] = div255(u32::from(buf[idx]) * 45 + 42 * 210);
                buf[idx + 1] = div255(u32::from(buf[idx + 1]) * 45 + 23 * 210);
                buf[idx + 2] = div255(u32::from(buf[idx + 2]) * 45 + 15 * 210);
                buf[idx + 3] = 232;
            }
        }
    }

    let font_h = -((12.0 * sc).round().clamp(10.0, 28.0) as i32);
    let mut wide_text: Vec<u16> = trimmed
        .chars()
        .take(24)
        .collect::<String>()
        .encode_utf16()
        .collect();
    // SAFETY: Valid GDI font selection and DrawTextW into active memory DIB DC.
    unsafe {
        let hfont: HFONT = CreateFontW(
            font_h,
            0,
            0,
            0,
            FW_SEMIBOLD.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
            w!("Segoe UI"),
        );
        let prev_font = if !hfont.is_invalid() {
            Some(SelectObject(dib.hdc_mem, hfont.into()))
        } else {
            None
        };
        let _ = SetBkMode(dib.hdc_mem, TRANSPARENT);
        let _ = SetTextColor(dib.hdc_mem, COLORREF(0x00F8_FAFC));
        let mut rc_txt = RECT {
            left: px0 + 4,
            top: py0,
            right: px1 - 4,
            bottom: py1,
        };
        let _ = DrawTextW(
            dib.hdc_mem,
            &mut wide_text,
            &mut rc_txt,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        if let Some(pf) = prev_font {
            let _ = SelectObject(dib.hdc_mem, pf);
        }
        if !hfont.is_invalid() {
            let _ = DeleteObject(hfont.into());
        }
    }

    // Restore valid premultiplied alpha where GDI DrawTextW zeroed the alpha channel inside the pill.
    let buf = dib.as_slice_mut();
    for y in py0..py1 {
        let py_f = y as f32 + 0.5 - cy;
        for x in px0..px1 {
            let px_f = x as f32 + 0.5 - cx;
            if signed_dist_rounded_rect(px_f, py_f, hw, hh, rad) <= 0.0 {
                let idx = ((y as u32 * w + x as u32) as usize) * 4;
                if buf[idx + 3] < 232 {
                    buf[idx + 3] = 240;
                    buf[idx] = buf[idx].min(240);
                    buf[idx + 1] = buf[idx + 1].min(240);
                    buf[idx + 2] = buf[idx + 2].min(240);
                }
            }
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
    frame_scratch: Vec<u8>,
    mask_cache: CameraMaskCache,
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

    fn present_to_hwnd(&mut self, hwnd: HWND, force_redraw: bool, move_pos: bool) {
        let w = self.win_w.max(64);
        let h = self.win_h.max(48);

        let copied_frame = if let Ok(guard) = self.frame_slot.lock() {
            if !force_redraw && guard.seq > 0 && guard.seq == self.last_seq {
                return;
            }
            if guard.seq > 0 && !guard.data.is_empty() {
                self.frame_scratch.clear();
                self.frame_scratch.extend_from_slice(&guard.data);
                Some((
                    guard.width,
                    guard.height,
                    guard.stride,
                    guard.format,
                    guard.seq,
                ))
            } else {
                self.last_seq = 0;
                None
            }
        } else {
            None
        };

        if !self.ensure_dib(w, h) {
            return;
        }
        let shape = self.config.shape;
        let mirror = self.config.mirror;
        let zoom = self.config.zoom;
        let filter = self.config.filter;
        let ring_light = self.config.ring_light;
        let shadow_enabled = self.config.shadow_enabled;
        let border_on = self.config.border_enabled;
        let border_col = self.config.border_color;
        let border_px = self.config.border_width_dip * self.monitor.dpi_scale.max(1.0);
        let opacity = self.config.opacity;
        let label_on = self.config.label_enabled && !self.config.label_text.trim().is_empty();
        let dpi_scale = self.monitor.dpi_scale;
        let mut rendered_camera = false;

        if let Some(dib) = self.dib.as_mut() {
            let dst = dib.as_slice_mut();
            if let Some((fw, fh, stride, fmt, seq)) = copied_frame {
                let converted = match fmt {
                    RawVideoFormat::Rgb32 => rgb32_to_premul_bgra_zoomed(
                        &self.frame_scratch,
                        fw,
                        fh,
                        stride,
                        dst,
                        w,
                        h,
                        mirror,
                        zoom,
                    ),
                    RawVideoFormat::Rgb24 => rgb24_to_premul_bgra_zoomed(
                        &self.frame_scratch,
                        fw,
                        fh,
                        stride,
                        dst,
                        w,
                        h,
                        mirror,
                        zoom,
                    ),
                    RawVideoFormat::Nv12 => nv12_to_premul_bgra_zoomed(
                        &self.frame_scratch,
                        fw,
                        fh,
                        stride,
                        dst,
                        w,
                        h,
                        mirror,
                        zoom,
                    ),
                    RawVideoFormat::Yuy2 => yuy2_to_premul_bgra_zoomed(
                        &self.frame_scratch,
                        fw,
                        fh,
                        stride,
                        dst,
                        w,
                        h,
                        mirror,
                        zoom,
                    ),
                };
                if converted {
                    apply_camera_filter_bgra(dst, filter);
                    self.mask_cache.apply(
                        dst,
                        w,
                        h,
                        shape,
                        border_on,
                        border_col,
                        border_px,
                        ring_light,
                        shadow_enabled,
                        opacity,
                    );
                    self.last_seq = seq;
                    rendered_camera = true;
                }
            }
            if !rendered_camera {
                render_camera_placeholder_with(
                    dst,
                    w,
                    h,
                    shape,
                    border_on,
                    border_col,
                    border_px,
                    ring_light,
                    shadow_enabled,
                    opacity,
                    Some(&mut self.mask_cache),
                );
            }
            if label_on {
                // SAFETY: `dib` contains valid top-down 32bpp DIB bytes and GDI HDC.
                unsafe { draw_camera_name_tag(dib, &self.config.label_text, dpi_scale) };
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
                    if move_pos { Some(&pt_dst) } else { None },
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

    fn camera_window_rect(&self) -> (i32, i32, i32, i32) {
        let wr = work_rect_for_monitor(&self.monitor);
        compute_camera_window_rect(
            wr,
            self.config.shape,
            self.config.size_dip,
            self.monitor.dpi_scale,
            self.config.corner,
        )
    }

    fn apply_rect_and_redraw(&mut self, hwnd: HWND) {
        let (x, y, w, h) = self.camera_window_rect();
        self.win_x = x;
        self.win_y = y;
        self.win_w = w as u32;
        self.win_h = h as u32;
        // SAFETY: Repositioning owned layered window cleanly without activation.
        unsafe {
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        self.present_to_hwnd(hwnd, true, true);
    }

    fn notify_owner(&self, hide_requested: bool) {
        self.notify_owner_code(usize::from(hide_requested));
    }

    fn notify_owner_code(&self, code: usize) {
        if !self.owner_hwnd.is_invalid() {
            // SAFETY: Posting WM_APP_CAMERA_EVENT to live owner overlay HWND.
            unsafe {
                let _ = PostMessageW(
                    Some(self.owner_hwnd),
                    WM_APP_CAMERA_EVENT,
                    WPARAM(code),
                    LPARAM(0),
                );
            }
        }
    }
}

/// Native Win32 floating presenter camera bubble (FaceScreen parity).
pub struct CameraWindow {
    /// Underlying Win32 window handle.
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

    /// Creates and optionally starts capture for the presenter camera bubble window.
    pub fn create(
        hinstance: HINSTANCE,
        owner_hwnd: HWND,
        monitor: MonitorRect,
        mut config: CameraBubbleConfig,
        locale: Locale,
        start_capture: bool,
    ) -> Result<Self, PlatformError> {
        config.sanitize();
        warm_video_devices_async();
        Self::register_class(hinstance);
        let wr = work_rect_for_monitor(&monitor);
        let (x, y, w, h) = compute_camera_window_rect(
            wr,
            config.shape,
            config.size_dip,
            monitor.dpi_scale,
            config.corner,
        );
        let dev_idx = config.device_index;
        let fps = config.target_fps;
        let excluded = config.excluded_from_capture;
        let frame_slot = Arc::new(Mutex::new(CameraFrameSlot::default()));
        let state = Rc::new(RefCell::new(CameraWindowState {
            owner_hwnd,
            monitor,
            config,
            locale,
            last_seq: 0,
            frame_slot: Arc::clone(&frame_slot),
            frame_scratch: Vec::new(),
            mask_cache: CameraMaskCache::new(),
            dib: None,
            win_x: x,
            win_y: y,
            win_w: w as u32,
            win_h: h as u32,
        }));
        let title = to_wide_z(camera_window_title(locale));
        let mut init_state = Some(Rc::clone(&state));
        let raw_ptr = (&raw mut init_state).cast::<c_void>();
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
            return Err(PlatformError::Os(
                "CreateWindowExW failed for CameraWindow".into(),
            ));
        };

        apply_camera_capture_visibility(hwnd, excluded);
        state.borrow_mut().present_to_hwnd(hwnd, true, true);
        if start_capture {
            // SAFETY: Revealing floating camera without activating/focusing it.
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
        let capture = if start_capture {
            Some(MediaFoundationCapture::start(
                hwnd, dev_idx, fps, frame_slot,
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

    /// Returns a clone of the current camera bubble configuration.
    pub fn config(&self) -> CameraBubbleConfig {
        self.state.borrow().config.clone()
    }

    /// Updates camera bubble configuration, optionally restarting video capture.
    pub fn update_config(
        &mut self,
        mut next: CameraBubbleConfig,
        locale: Locale,
        restart_capture: bool,
    ) {
        next.sanitize();
        let (
            dev_changed,
            fps_changed,
            excl_changed,
            excl_val,
            dev_idx,
            fps_val,
            locale_changed,
            slot,
        ) = {
            let mut st = self.state.borrow_mut();
            if st.config == next && st.locale == locale {
                return;
            }
            let locale_changed = st.locale != locale;
            let dev_changed = st.config.device_index != next.device_index;
            let fps_changed = st.config.target_fps != next.target_fps;
            let excl_changed = st.config.excluded_from_capture != next.excluded_from_capture;
            let excl_val = next.excluded_from_capture;
            let dev_idx = next.device_index;
            let fps_val = next.target_fps;
            st.config = next;
            st.locale = locale;
            st.apply_rect_and_redraw(self.hwnd);
            (
                dev_changed,
                fps_changed,
                excl_changed,
                excl_val,
                dev_idx,
                fps_val,
                locale_changed,
                Arc::clone(&st.frame_slot),
            )
        };
        if locale_changed {
            let title = to_wide_z(camera_window_title(locale));
            // SAFETY: Updating title of live owned camera window HWND after releasing state borrow.
            unsafe {
                let _ = SetWindowTextW(self.hwnd, PCWSTR(title.as_ptr()));
            }
        }
        if excl_changed {
            apply_camera_capture_visibility(self.hwnd, excl_val);
        }
        if restart_capture && self.capture.is_some() && (dev_changed || fps_changed) {
            self.capture = None;
            if dev_changed {
                // Never leave the previous camera's frame frozen in the
                // shared slot while the new device opens (#202).
                clear_camera_slot_on_disconnect(self.hwnd, &slot);
            }
            self.capture = Some(MediaFoundationCapture::start(
                self.hwnd, dev_idx, fps_val, slot,
            ));
        }
    }

    /// Repositions the camera bubble onto `monitor` and redraws it.
    pub fn reposition_to_monitor(&mut self, monitor: MonitorRect) {
        let mut st = self.state.borrow_mut();
        st.monitor = monitor;
        st.apply_rect_and_redraw(self.hwnd);
    }

    /// Restarts active Media Foundation video capture using the current configuration.
    pub fn restart_capture(&mut self) {
        if self.capture.is_some() {
            let (dev_idx, fps_val, slot) = {
                let st = self.state.borrow();
                (
                    st.config.device_index,
                    st.config.target_fps,
                    Arc::clone(&st.frame_slot),
                )
            };
            self.capture = None;
            clear_camera_slot_on_disconnect(self.hwnd, &slot);
            self.capture = Some(MediaFoundationCapture::start(
                self.hwnd, dev_idx, fps_val, slot,
            ));
        }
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
    let cfg_snap = st_rc.borrow().config.clone();
    let locale = st_rc.borrow().locale;
    let devices = enumerate_video_devices_cached();
    let mut pt = POINT::default();
    // SAFETY: Querying cursor coordinates and constructing popup menu.
    unsafe {
        if GetCursorPos(&mut pt).is_err() {
            return;
        }
        let Ok(hmenu) = CreatePopupMenu() else {
            return;
        };
        let append_to = |menu: _, checked: bool, id: usize, label: &str| {
            let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
            let wide = to_wide_z(label);
            let _ = AppendMenuW(menu, flags, id, PCWSTR(wide.as_ptr()));
        };

        if let Ok(sub_shape) = CreatePopupMenu() {
            append_to(
                sub_shape,
                cfg_snap.shape == CameraShape::Circle,
                IDM_CAM_CIRCLE,
                tr(locale, UiKey::MenuCameraShapeCircle),
            );
            append_to(
                sub_shape,
                cfg_snap.shape == CameraShape::RoundedSquare,
                IDM_CAM_SQUARE,
                tr(locale, UiKey::MenuCameraShapeSquare),
            );
            append_to(
                sub_shape,
                cfg_snap.shape == CameraShape::Squircle,
                IDM_CAM_SQUIRCLE,
                tr(locale, UiKey::MenuCameraShapeSquircle),
            );
            append_to(
                sub_shape,
                cfg_snap.shape == CameraShape::Oval,
                IDM_CAM_OVAL,
                tr(locale, UiKey::MenuCameraShapeOval),
            );
            append_to(
                sub_shape,
                cfg_snap.shape == CameraShape::Portrait,
                IDM_CAM_PORTRAIT,
                tr(locale, UiKey::MenuCameraShapePortrait),
            );
            append_to(
                sub_shape,
                cfg_snap.shape == CameraShape::Wide16x9,
                IDM_CAM_WIDE,
                tr(locale, UiKey::MenuCameraShapeWide),
            );
            let w_lbl = to_wide_z(tr(locale, UiKey::MenuCameraFrameShape));
            if AppendMenuW(
                hmenu,
                MF_POPUP,
                sub_shape.0 as usize,
                PCWSTR(w_lbl.as_ptr()),
            )
            .is_err()
            {
                let _ = DestroyMenu(sub_shape);
            }
        }
        if let Ok(sub_size) = CreatePopupMenu() {
            let cam_size_idx = camera_bubble_size_preset_index(cfg_snap.size_dip);
            let cam_size_labels = camera_bubble_size_menu_labels(locale);
            append_to(
                sub_size,
                cam_size_idx == 0,
                IDM_CAM_SIZE_S,
                cam_size_labels[0],
            );
            append_to(
                sub_size,
                cam_size_idx == 1,
                IDM_CAM_SIZE_M,
                cam_size_labels[1],
            );
            append_to(
                sub_size,
                cam_size_idx == 2,
                IDM_CAM_SIZE_L,
                cam_size_labels[2],
            );
            append_to(
                sub_size,
                cam_size_idx == 3,
                IDM_CAM_SIZE_XL,
                cam_size_labels[3],
            );
            let w_lbl = to_wide_z(tr(locale, UiKey::MenuCameraSize));
            if AppendMenuW(hmenu, MF_POPUP, sub_size.0 as usize, PCWSTR(w_lbl.as_ptr())).is_err() {
                let _ = DestroyMenu(sub_size);
            }
        }
        if let Ok(sub_zoom) = CreatePopupMenu() {
            append_to(
                sub_zoom,
                (cfg_snap.zoom - 1.0).abs() < 0.12,
                IDM_CAM_ZOOM_100,
                "1.0x",
            );
            append_to(
                sub_zoom,
                (cfg_snap.zoom - 1.5).abs() < 0.15,
                IDM_CAM_ZOOM_150,
                "1.5x",
            );
            append_to(
                sub_zoom,
                (cfg_snap.zoom - 2.0).abs() < 0.15,
                IDM_CAM_ZOOM_200,
                "2.0x",
            );
            append_to(sub_zoom, cfg_snap.zoom >= 2.35, IDM_CAM_ZOOM_250, "2.5x");
            let w_lbl = to_wide_z(tr(locale, UiKey::MenuCameraZoom));
            if AppendMenuW(hmenu, MF_POPUP, sub_zoom.0 as usize, PCWSTR(w_lbl.as_ptr())).is_err() {
                let _ = DestroyMenu(sub_zoom);
            }
        }
        if let Ok(sub_filter) = CreatePopupMenu() {
            append_to(
                sub_filter,
                cfg_snap.filter == CameraFilter::None,
                IDM_CAM_FILTER_NONE,
                tr(locale, UiKey::CameraFilterNone),
            );
            append_to(
                sub_filter,
                cfg_snap.filter == CameraFilter::Warm,
                IDM_CAM_FILTER_WARM,
                tr(locale, UiKey::CameraFilterWarm),
            );
            append_to(
                sub_filter,
                cfg_snap.filter == CameraFilter::Cool,
                IDM_CAM_FILTER_COOL,
                tr(locale, UiKey::CameraFilterCool),
            );
            append_to(
                sub_filter,
                cfg_snap.filter == CameraFilter::StudioContrast,
                IDM_CAM_FILTER_STUDIO,
                tr(locale, UiKey::CameraFilterStudio),
            );
            append_to(
                sub_filter,
                cfg_snap.filter == CameraFilter::BlackAndWhite,
                IDM_CAM_FILTER_BW,
                tr(locale, UiKey::CameraFilterBw),
            );
            let w_lbl = to_wide_z(tr(locale, UiKey::MenuCameraFilter));
            if AppendMenuW(
                hmenu,
                MF_POPUP,
                sub_filter.0 as usize,
                PCWSTR(w_lbl.as_ptr()),
            )
            .is_err()
            {
                let _ = DestroyMenu(sub_filter);
            }
        }
        if let Ok(sub_ring) = CreatePopupMenu() {
            append_to(
                sub_ring,
                cfg_snap.ring_light == CameraRingLight::Off,
                IDM_CAM_RING_OFF,
                tr(locale, UiKey::CameraRingOff),
            );
            append_to(
                sub_ring,
                cfg_snap.ring_light == CameraRingLight::Daylight,
                IDM_CAM_RING_DAYLIGHT,
                tr(locale, UiKey::CameraRingDaylight),
            );
            append_to(
                sub_ring,
                cfg_snap.ring_light == CameraRingLight::Warm,
                IDM_CAM_RING_WARM,
                tr(locale, UiKey::CameraRingWarm),
            );
            append_to(
                sub_ring,
                cfg_snap.ring_light == CameraRingLight::SoftGlow,
                IDM_CAM_RING_SOFT,
                tr(locale, UiKey::CameraRingSoft),
            );
            let w_lbl = to_wide_z(tr(locale, UiKey::MenuCameraRingLight));
            if AppendMenuW(hmenu, MF_POPUP, sub_ring.0 as usize, PCWSTR(w_lbl.as_ptr())).is_err() {
                let _ = DestroyMenu(sub_ring);
            }
        }

        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        append_to(
            hmenu,
            cfg_snap.mirror,
            IDM_CAM_MIRROR,
            tr(locale, UiKey::MenuCameraMirror),
        );
        append_to(
            hmenu,
            cfg_snap.border_enabled,
            IDM_CAM_BORDER,
            tr(locale, UiKey::MenuCameraBorder),
        );
        append_to(
            hmenu,
            cfg_snap.shadow_enabled,
            IDM_CAM_SHADOW,
            tr(locale, UiKey::MenuCameraShadow),
        );
        append_to(
            hmenu,
            cfg_snap.label_enabled,
            IDM_CAM_LABEL,
            tr(locale, UiKey::MenuCameraLabel),
        );
        append_to(
            hmenu,
            cfg_snap.excluded_from_capture,
            IDM_CAM_EXCLUDE_CAPTURE,
            tr(locale, UiKey::MenuCameraExcludeCapture),
        );
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        if !devices.is_empty()
            && let Ok(sub_dev) = CreatePopupMenu()
        {
            for (di, name) in devices.iter().take(MAX_CAM_MENU_DEVICES).enumerate() {
                append_to(
                    sub_dev,
                    cfg_snap.device_index as usize == di,
                    IDM_CAM_DEVICE_BASE + di,
                    name,
                );
            }
            let w_lbl = to_wide_z(tr(locale, UiKey::MenuCameraDevice));
            if AppendMenuW(hmenu, MF_POPUP, sub_dev.0 as usize, PCWSTR(w_lbl.as_ptr())).is_err() {
                let _ = DestroyMenu(sub_dev);
            }
        }
        append_to(
            hmenu,
            false,
            IDM_CAM_CYCLE_CORNER,
            tr(locale, UiKey::MenuCameraCycleCorner),
        );
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, None);
        append_to(hmenu, false, IDM_CAM_HIDE, tr(locale, UiKey::HudCameraOff));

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
        let mut excl_changed: Option<bool> = None;
        {
            let mut st = st_rc.borrow_mut();
            let id = cmd.0 as usize;
            let mut dev_changed = false;
            match id {
                IDM_CAM_CIRCLE => st.config.shape = CameraShape::Circle,
                IDM_CAM_SQUARE => st.config.shape = CameraShape::RoundedSquare,
                IDM_CAM_SQUIRCLE => st.config.shape = CameraShape::Squircle,
                IDM_CAM_OVAL => st.config.shape = CameraShape::Oval,
                IDM_CAM_PORTRAIT => st.config.shape = CameraShape::Portrait,
                IDM_CAM_WIDE => st.config.shape = CameraShape::Wide16x9,
                IDM_CAM_FILTER_NONE => st.config.filter = CameraFilter::None,
                IDM_CAM_FILTER_WARM => st.config.filter = CameraFilter::Warm,
                IDM_CAM_FILTER_COOL => st.config.filter = CameraFilter::Cool,
                IDM_CAM_FILTER_STUDIO => st.config.filter = CameraFilter::StudioContrast,
                IDM_CAM_FILTER_BW => st.config.filter = CameraFilter::BlackAndWhite,
                IDM_CAM_RING_OFF => st.config.ring_light = CameraRingLight::Off,
                IDM_CAM_RING_DAYLIGHT => st.config.ring_light = CameraRingLight::Daylight,
                IDM_CAM_RING_WARM => st.config.ring_light = CameraRingLight::Warm,
                IDM_CAM_RING_SOFT => st.config.ring_light = CameraRingLight::SoftGlow,
                IDM_CAM_ZOOM_100 => st.config.zoom = 1.0,
                IDM_CAM_ZOOM_150 => st.config.zoom = 1.5,
                IDM_CAM_ZOOM_200 => st.config.zoom = 2.0,
                IDM_CAM_ZOOM_250 => st.config.zoom = 2.5,
                IDM_CAM_MIRROR => st.config.mirror = !st.config.mirror,
                IDM_CAM_BORDER => st.config.border_enabled = !st.config.border_enabled,
                IDM_CAM_SHADOW => st.config.shadow_enabled = !st.config.shadow_enabled,
                IDM_CAM_LABEL => {
                    st.config.label_enabled = !st.config.label_enabled;
                    if st.config.label_enabled && st.config.label_text.trim().is_empty() {
                        st.config.label_text = if st.locale == Locale::Es {
                            "Presentador".to_owned()
                        } else {
                            "Presenter".to_owned()
                        };
                    }
                }
                IDM_CAM_EXCLUDE_CAPTURE => {
                    st.config.excluded_from_capture = !st.config.excluded_from_capture;
                    excl_changed = Some(st.config.excluded_from_capture);
                }
                IDM_CAM_SIZE_S => st.config.size_dip = CAMERA_BUBBLE_SIZE_PRESETS_DIP[0],
                IDM_CAM_SIZE_M => st.config.size_dip = CAMERA_BUBBLE_SIZE_PRESETS_DIP[1],
                IDM_CAM_SIZE_L => st.config.size_dip = CAMERA_BUBBLE_SIZE_PRESETS_DIP[2],
                IDM_CAM_SIZE_XL => st.config.size_dip = CAMERA_BUBBLE_SIZE_PRESETS_DIP[3],
                IDM_CAM_CYCLE_CORNER => {
                    st.config.corner = match st.config.corner {
                        CameraCorner::BottomRight => CameraCorner::BottomLeft,
                        CameraCorner::BottomLeft => CameraCorner::TopLeft,
                        CameraCorner::TopLeft => CameraCorner::TopRight,
                        CameraCorner::TopRight | CameraCorner::Custom { .. } => {
                            CameraCorner::BottomRight
                        }
                    };
                }
                IDM_CAM_HIDE => hide_req = true,
                d if (IDM_CAM_DEVICE_BASE..IDM_CAM_DEVICE_BASE + MAX_CAM_MENU_DEVICES)
                    .contains(&d) =>
                {
                    let next_idx = (d - IDM_CAM_DEVICE_BASE) as u32;
                    if st.config.device_index != next_idx {
                        st.config.device_index = next_idx;
                        dev_changed = true;
                    }
                }
                _ => return,
            }
            if !hide_req {
                st.config.sanitize();
                st.apply_rect_and_redraw(hwnd);
            }
            let event_code = if hide_req {
                1
            } else if dev_changed {
                2
            } else {
                0
            };
            st.notify_owner_code(event_code);
        }
        if let Some(ex) = excl_changed {
            apply_camera_capture_visibility(hwnd, ex);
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
        // SAFETY: Extracting &mut Option<Rc<RefCell<CameraWindowState>>> lpCreateParams stored during CreateWindowExW.
        let cs = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        if !cs.lpCreateParams.is_null() {
            // SAFETY: lpCreateParams points to live Option on CameraWindow::create stack during CreateWindowExW.
            let slot = unsafe {
                &mut *cs
                    .lpCreateParams
                    .cast::<Option<Rc<RefCell<CameraWindowState>>>>()
            };
            if let Some(rc) = slot.take() {
                // SAFETY: Storing Rc raw pointer inside GWLP_USERDATA; WM_NCDESTROY reclaims it once.
                unsafe {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::into_raw(rc) as isize);
                }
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

    let handled = catch_panic(
        "camera",
        || {
            match msg {
                WM_APP_CAMERA_FRAME => {
                    let force = wparam.0 != 0;
                    if let Ok(mut st) = st_rc.try_borrow_mut() {
                        st.present_to_hwnd(hwnd, force, false);
                    }
                    Some(LRESULT(0))
                }
                WM_NCHITTEST => Some(LRESULT(HTCAPTION as isize)),
                WM_MOVE => {
                    let mut rect = RECT::default();
                    // SAFETY: Keeping live dragged window position synchronized so frame paints never rubber-band.
                    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok()
                        && let Ok(mut st) = st_rc.try_borrow_mut()
                    {
                        st.win_x = rect.left;
                        st.win_y = rect.top;
                    }
                    Some(LRESULT(0))
                }
                WM_EXITSIZEMOVE => {
                    let mut rect = RECT::default();
                    // SAFETY: Querying window bounds & actual target monitor after drag-move completion.
                    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok()
                        && let Ok(mut st) = st_rc.try_borrow_mut()
                    {
                        let mon = super::monitors::monitor_for_hwnd(hwnd, st.monitor);
                        st.monitor = mon;
                        let wr = work_rect_for_monitor(&mon);
                        let w_px = rect.right.saturating_sub(rect.left).max(st.win_w as i32);
                        let h_px = rect.bottom.saturating_sub(rect.top).max(st.win_h as i32);
                        let (x_norm, y_norm) =
                            clamp_custom_corner_to_work_rect(rect.left, rect.top, w_px, h_px, wr);
                        st.config.corner = CameraCorner::Custom { x_norm, y_norm };
                        st.win_x = rect.left;
                        st.win_y = rect.top;
                        st.notify_owner(false);
                    }
                    Some(LRESULT(0))
                }
                WM_DPICHANGED => {
                    if lparam.0 != 0 {
                        // For WM_DPICHANGED, `lparam` points to the suggested RECT, valid for
                        // the duration of this message (#196).
                        // SAFETY: Windows guarantees a readable RECT behind a non-null lparam.
                        let suggested = unsafe { *(lparam.0 as *const RECT) };
                        // Resolve the bubble geometry against the monitor the window is on NOW
                        // (drags across monitors fire this mid-drag), keep the dragged position,
                        // then drop the borrow before SetWindowPos: the synchronous
                        // WM_MOVE/WM_DPICHANGED reentry must be able to re-borrow and resync.
                        let rect = {
                            let Ok(mut st) = st_rc.try_borrow_mut() else {
                                return Some(LRESULT(0));
                            };
                            let dpi = ((wparam.0 >> 16) as u32).max(96);
                            st.monitor = super::monitors::monitor_for_hwnd(hwnd, st.monitor);
                            st.monitor.dpi_scale = (dpi as f32 / 96.0).clamp(0.5, 8.0);
                            let (_, _, w, h) = st.camera_window_rect();
                            let (x, y) = clamp_window_origin_to_work_rect(
                                suggested.left,
                                suggested.top,
                                w,
                                h,
                                work_rect_for_monitor(&st.monitor),
                            );
                            st.win_x = x;
                            st.win_y = y;
                            st.win_w = w as u32;
                            st.win_h = h as u32;
                            (x, y, w, h)
                        };
                        // SAFETY: Repositioning owned layered window cleanly without activation.
                        unsafe {
                            let _ = SetWindowPos(
                                hwnd,
                                None,
                                rect.0,
                                rect.1,
                                rect.2,
                                rect.3,
                                SWP_NOZORDER | SWP_NOACTIVATE,
                            );
                        }
                        // SAFETY: `hwnd` is the live camera window owned by this handler.
                        if unsafe { IsWindow(Some(hwnd)).as_bool() }
                            && let Ok(mut st) = st_rc.try_borrow_mut()
                        {
                            st.present_to_hwnd(hwnd, true, true);
                            st.notify_owner(false);
                        }
                    }
                    Some(LRESULT(0))
                }
                WM_MOUSEWHEEL => {
                    let delta = ((wparam.0 >> 16) as i16) as f32 / 120.0;
                    let ctrl_held = (wparam.0 & 0x0008) != 0;
                    if delta.abs() > 0.01
                        && let Ok(mut st) = st_rc.try_borrow_mut()
                    {
                        if ctrl_held {
                            st.config.zoom = (st.config.zoom + delta * 0.15).clamp(1.0, 3.0);
                            st.present_to_hwnd(hwnd, true, false);
                        } else {
                            st.config.size_dip =
                                clamp_camera_bubble_size_dip(st.config.size_dip + delta * 18.0);
                            st.apply_rect_and_redraw(hwnd);
                        }
                        st.notify_owner(false);
                    }
                    Some(LRESULT(0))
                }
                WM_LBUTTONDBLCLK | WM_NCLBUTTONDBLCLK => {
                    if let Ok(mut st) = st_rc.try_borrow_mut() {
                        st.config.shape = st.config.shape.next();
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
        },
        || None,
    );

    match handled {
        Some(res) => res,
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
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, GetWindowTextW, SendMessageW};

    fn wait_for_active_workers(want: usize) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while ACTIVE_CAPTURE_WORKERS.load(Ordering::SeqCst) != want {
            assert!(
                std::time::Instant::now() < deadline,
                "active capture workers did not reach {want}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    static CAPTURE_WORKER_TEST_LOCK: Mutex<()> = Mutex::new(());

    // Drop must stop/join the worker within a bounded wait, so a restart can
    // never run two workers on the same device at once (#125). Runs without
    // a camera: the worker loops on device enumeration until stopped, which
    // also covers a stop requested during initialization (empty slot).
    #[test]
    fn capture_drop_joins_worker_before_restart_no_overlap() {
        let _serial = CAPTURE_WORKER_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let slot = Arc::new(Mutex::new(CameraFrameSlot::default()));
        let first = MediaFoundationCapture::start(HWND::default(), 0, 30, Arc::clone(&slot));
        wait_for_active_workers(1);
        let started = Instant::now();
        drop(first);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "bounded stop must not hang the control thread"
        );
        wait_for_active_workers(0);

        let second = MediaFoundationCapture::start(HWND::default(), 0, 30, slot);
        wait_for_active_workers(1);
        drop(second);
        wait_for_active_workers(0);
    }

    // A worker that never responds to stop (parked thread, done never set)
    // must time out bounded, keep its handle for pending reap, and join once
    // released (#125 review).
    // A replacement started while the previous worker lingers must not be inert: it waits for
    // the old worker to exit and then captures for real (#125).
    #[test]
    fn start_while_previous_worker_lingers_waits_then_runs() {
        let _serial = CAPTURE_WORKER_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let old = CaptureWorkerGuard::try_acquire(Arc::new(AtomicBool::new(false)))
            .expect("no other capture worker may be active");
        let slot = Arc::new(Mutex::new(CameraFrameSlot::default()));
        let cap = MediaFoundationCapture::start(HWND::default(), 0, 30, slot);
        assert!(cap.join.is_some(), "replacement worker must really start");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            ACTIVE_CAPTURE_WORKERS.load(Ordering::SeqCst),
            1,
            "replacement must not overlap the lingering worker"
        );
        drop(old);
        wait_for_active_workers(1);
        drop(cap);
        wait_for_active_workers(0);
    }

    // Stopping a replacement that is still waiting ends it without it ever being counted.
    #[test]
    fn stop_while_waiting_for_previous_worker_exits_without_overlap() {
        let _serial = CAPTURE_WORKER_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let old = CaptureWorkerGuard::try_acquire(Arc::new(AtomicBool::new(false)))
            .expect("no other capture worker may be active");
        let slot = Arc::new(Mutex::new(CameraFrameSlot::default()));
        let cap = MediaFoundationCapture::start(HWND::default(), 0, 30, slot);
        let started = Instant::now();
        drop(cap);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(ACTIVE_CAPTURE_WORKERS.load(Ordering::SeqCst), 1);
        drop(old);
        wait_for_active_workers(0);
    }

    #[test]
    fn wait_worker_done_times_out_without_hanging() {
        let _serial = CAPTURE_WORKER_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let done = Arc::new(AtomicBool::new(false));
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let done_worker = Arc::clone(&done);
        let mut handle = Some(thread::spawn(move || {
            let _guard = CaptureWorkerGuard::try_acquire(done_worker)
                .expect("no other capture worker may be active");
            let _ = release_rx.recv_timeout(Duration::from_secs(10));
        }));
        wait_for_active_workers(1);

        let started = Instant::now();
        assert!(!wait_worker_done(
            &done,
            &mut handle,
            Duration::from_millis(150)
        ));
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "bounded wait must not hang"
        );
        assert!(handle.is_some(), "handle retained for pending reap");

        let _ = release_tx.send(());
        assert!(wait_worker_done(&done, &mut handle, Duration::from_secs(5)));
        wait_for_active_workers(0);
    }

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
    fn dpi_change_keeps_dragged_origin_inside_the_new_work_rect() {
        let work = (1920, 0, 2560u32, 1400u32);
        // A dragged origin inside the new monitor is preserved, not snapped to a corner.
        assert_eq!(
            clamp_window_origin_to_work_rect(2500, 600, 300, 300, work),
            (2500, 600)
        );
        // Overshooting the right/bottom edge is pulled back so the whole bubble fits.
        assert_eq!(
            clamp_window_origin_to_work_rect(4400, 1390, 300, 300, work),
            (1920 + 2560 - 300, 1400 - 300)
        );
        // An origin left of the monitor is pulled to its left/top edge.
        assert_eq!(
            clamp_window_origin_to_work_rect(-50, -9, 300, 300, work),
            (1920, 0)
        );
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
        let read_title = |hwnd| {
            let mut buf = [0u16; 64];
            // SAFETY: Querying the window title of a live hidden test HWND into a stack buffer.
            let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
            String::from_utf16_lossy(&buf[..len.clamp(0, buf.len() as i32) as usize])
        };
        assert_eq!(read_title(cam.hwnd), camera_window_title(Locale::Es));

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

            // Ctrl+Wheel zooms camera without changing bubble size
            let prev_size = cam.config().size_dip;
            let _ = SendMessageW(
                cam.hwnd,
                WM_MOUSEWHEEL,
                Some(WPARAM(wheel_up | 0x0008)),
                Some(LPARAM(0)),
            );
            assert!(cam.config().zoom > 1.0);
            assert_eq!(cam.config().size_dip, prev_size);
        }

        let mon2 = MonitorRect::new(MonitorId(1), 0, 0, 2560, 1440, 1.25).unwrap();
        cam.reposition_to_monitor(mon2);
        let mut next_cfg = cam.config();
        next_cfg.mirror = false;
        next_cfg.border_enabled = false;
        next_cfg.label_enabled = true;
        next_cfg.label_text = "Presenter".to_owned();
        next_cfg.filter = CameraFilter::Warm;
        next_cfg.ring_light = CameraRingLight::Daylight;
        cam.update_config(next_cfg, Locale::En, false);
        assert!(!cam.config().mirror);
        assert_eq!(read_title(cam.hwnd), camera_window_title(Locale::En));

        drop(cam);
        // SAFETY: Cleaning up hidden owner window.
        unsafe {
            let _ = DestroyWindow(owner);
        }
    }

    fn with_hidden_camera(start_capture: bool, body: impl FnOnce(&mut CameraWindow)) {
        let _lock = super::super::WIN32_HWND_TEST_LOCK.lock();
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
            Locale::En,
            start_capture,
        )
        .unwrap();
        body(&mut cam);
        drop(cam);
        // SAFETY: Cleaning up hidden owner window.
        unsafe {
            let _ = DestroyWindow(owner);
        }
    }

    // Switching the camera device must clear the previous camera's last frame from the shared
    // slot instead of leaving it frozen while the new device opens (#202).
    #[test]
    fn update_config_with_new_device_index_clears_the_frame_slot() {
        let _serial = CAPTURE_WORKER_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        with_hidden_camera(true, |cam| {
            let slot = Arc::clone(&cam.state.borrow().frame_slot);
            {
                let mut g = slot.lock().unwrap();
                g.width = 4;
                g.height = 4;
                g.stride = 16;
                g.format = RawVideoFormat::Rgb32;
                g.data = vec![200u8; 4 * 4 * 4];
                g.seq = 42;
            }
            let mut next = cam.config();
            next.device_index = next.device_index.wrapping_add(7);
            cam.update_config(next, Locale::En, true);
            let g = slot.lock().unwrap();
            assert_eq!(g.seq, 0, "slot sequence must be reset on device change");
            assert!(g.data.is_empty(), "stale frame must be cleared");
        });
    }

    // A DPI change mid-drag keeps the dragged position (suggested RECT clamped to the monitor
    // work area) instead of snapping the bubble back to its configured corner (#196).
    #[test]
    fn dpi_changed_keeps_suggested_position_instead_of_corner() {
        with_hidden_camera(false, |cam| {
            let work = {
                let st = cam.state.borrow();
                work_rect_for_monitor(&st.monitor)
            };
            let suggested = RECT {
                left: work.0 + 120,
                top: work.1 + 90,
                right: work.0 + 420,
                bottom: work.1 + 390,
            };
            let wparam = WPARAM(((144u32 << 16) | 144u32) as usize);
            // SAFETY: Synchronous Win32 message; lparam points to a RECT that outlives the call.
            unsafe {
                let _ = SendMessageW(
                    cam.hwnd,
                    WM_DPICHANGED,
                    Some(wparam),
                    Some(LPARAM(&suggested as *const RECT as isize)),
                );
            }
            let st = cam.state.borrow();
            let (_, _, w, h) = st.camera_window_rect();
            let expected = clamp_window_origin_to_work_rect(
                suggested.left,
                suggested.top,
                w,
                h,
                work_rect_for_monitor(&st.monitor),
            );
            assert_eq!((st.win_x, st.win_y), expected);
        });
    }

    #[test]
    fn camera_mask_cache_all_shapes_filters_zoom_and_clamp_math_work() {
        // 1. All 6 CameraShape variants + RingLight + Shadow in CameraMaskCache
        let mut cache = CameraMaskCache::new();
        for shape in CameraShape::ALL {
            let (w, h) = match shape {
                CameraShape::Portrait => (72, 96),
                CameraShape::Wide16x9 => (128, 72),
                CameraShape::Oval => (80, 96),
                _ => (96, 96),
            };
            let mut px = vec![120u8; (w * h * 4) as usize];
            for ch in px.as_chunks_mut::<4>().0 {
                ch[3] = 255;
            }
            cache.apply(
                &mut px,
                w,
                h,
                shape,
                true,
                ColorRgba::BLUE_ACCENT,
                3.5,
                CameraRingLight::Daylight,
                true,
                1.0,
            );
            let center_idx = (((h / 2) * w + (w / 2)) as usize) * 4;
            assert!(px[center_idx + 3] >= 250, "center opaque for {shape:?}");
        }

        // 2. Zero-alloc LUT filters transform pixel values deterministically
        let mut warm = [100u8, 120, 140, 255];
        apply_camera_filter_bgra(&mut warm, CameraFilter::Warm);
        assert!(warm[2] > 140 && warm[0] < 100);

        let mut cool = [100u8, 120, 140, 255];
        apply_camera_filter_bgra(&mut cool, CameraFilter::Cool);
        assert!(cool[0] > 100 && cool[2] < 140);

        let mut bw = [40u8, 180, 90, 255];
        apply_camera_filter_bgra(&mut bw, CameraFilter::BlackAndWhite);
        assert_eq!(bw[0], bw[1]);
        assert_eq!(bw[1], bw[2]);

        // 3. Zoom center crop halves crop box at 2.0x zoom
        let (ox, oy, cw, ch) = center_crop_dims_zoomed(1920, 1080, 200, 200, 2.0);
        assert_eq!((cw, ch), (540, 540));
        assert!(ox > 400 && oy > 200);

        // 4. Multi-monitor custom corner clamp keeps dragged window inside second monitor work area
        let second_mon_work = (1920, 0, 1920, 1040);
        let (xn, yn) = clamp_custom_corner_to_work_rect(3900, 1100, 220, 220, second_mon_work);
        assert!((0.0..=1.0).contains(&xn));
        assert!((0.0..=1.0).contains(&yn));
    }

    #[test]
    fn const_filter_luts_and_dda_converters_match_exact_reference() {
        for i in 0..=255u8 {
            let f = i as f32;
            assert_eq!(
                WARM_R_LUT[i as usize],
                (f * 1.10 + 8.0).round().clamp(0.0, 255.0) as u8
            );
            assert_eq!(
                WARM_G_LUT[i as usize],
                (f * 1.02 + 2.0).round().clamp(0.0, 255.0) as u8
            );
            assert_eq!(
                WARM_B_LUT[i as usize],
                (f * 0.88).round().clamp(0.0, 255.0) as u8
            );

            assert_eq!(
                COOL_R_LUT[i as usize],
                (f * 0.90).round().clamp(0.0, 255.0) as u8
            );
            assert_eq!(
                COOL_G_LUT[i as usize],
                (f * 1.02 + 2.0).round().clamp(0.0, 255.0) as u8
            );
            assert_eq!(
                COOL_B_LUT[i as usize],
                (f * 1.12 + 8.0).round().clamp(0.0, 255.0) as u8
            );

            assert_eq!(
                STUDIO_LUT[i as usize],
                (128.0 + (f - 128.0) * 1.20 + 6.0).round().clamp(0.0, 255.0) as u8
            );
        }

        // Verify zoomed non-divisible mirrored DDA resampling for RGB32/RGB24/NV12/YUY2
        let (sw, sh, dw, dh) = (7u32, 5u32, 11u32, 9u32);
        let rgb32: Vec<u8> = (0..(sw * sh * 4)).map(|v| (v % 251) as u8).collect();
        let mut out32 = vec![0u8; (dw * dh * 4) as usize];
        assert!(rgb32_to_premul_bgra_zoomed(
            &rgb32,
            sw,
            sh,
            -((sw * 4) as i32),
            &mut out32,
            dw,
            dh,
            true,
            1.5
        ));
        let (ox, oy, cw, ch) = center_crop_dims_zoomed(sw, sh, dw, dh, 1.5);
        for dy in 0..dh {
            let sy = (sh - 1) - (oy + (dy * ch) / dh);
            for dx in 0..dw {
                let mx = dw - 1 - dx;
                let sx = ox + (mx * cw) / dw;
                let p = ((sy * sw + sx) * 4) as usize;
                let o = ((dy * dw + dx) * 4) as usize;
                assert_eq!(
                    &out32[o..o + 4],
                    &[rgb32[p], rgb32[p + 1], rgb32[p + 2], 255]
                );
            }
        }

        let rgb24: Vec<u8> = (0..(sw * sh * 3)).map(|v| ((v * 3) % 251) as u8).collect();
        let mut out24 = vec![0u8; (dw * dh * 4) as usize];
        assert!(rgb24_to_premul_bgra_zoomed(
            &rgb24,
            sw,
            sh,
            (sw * 3) as i32,
            &mut out24,
            dw,
            dh,
            false,
            1.5
        ));
        for dy in 0..dh {
            let sy = oy + (dy * ch) / dh;
            for dx in 0..dw {
                let sx = ox + (dx * cw) / dw;
                let p = ((sy * sw + sx) * 3) as usize;
                let o = ((dy * dw + dx) * 4) as usize;
                assert_eq!(
                    &out24[o..o + 4],
                    &[rgb24[p], rgb24[p + 1], rgb24[p + 2], 255]
                );
            }
        }
    }

    #[test]
    fn camera_mask_cache_inner_border_aa_never_overflows_channels() {
        let mut cache = CameraMaskCache::new();
        let w = 220u32;
        let h = 220u32;
        let mut bgra = vec![255u8; (w * h * 4) as usize];
        cache.apply(
            &mut bgra,
            w,
            h,
            CameraShape::RoundedSquare,
            true,
            ColorRgba::BLUE_ACCENT,
            3.75,
            CameraRingLight::Off,
            true,
            1.0,
        );
        for (i, px) in bgra.as_chunks::<4>().0.iter().enumerate() {
            if px[3] > 200 {
                assert!(
                    px[0] >= 120,
                    "pixel {i} wrapped blue channel near border seam: {px:?}"
                );
            }
        }
    }
    #[test]
    fn resolve_requested_device_index_never_clamps_to_another_camera() {
        // Requested camera still present.
        assert_eq!(resolve_requested_device_index(0, 1), Some(0));
        assert_eq!(resolve_requested_device_index(1, 2), Some(1));
        assert_eq!(resolve_requested_device_index(2, 3), Some(2));
        // Selected camera disconnected: unavailable, not a silent
        // redirect to a different physical device (#202).
        assert_eq!(resolve_requested_device_index(1, 1), None);
        assert_eq!(resolve_requested_device_index(3, 2), None);
        // No devices enumerated at all.
        assert_eq!(resolve_requested_device_index(0, 0), None);
    }

    #[test]
    fn clear_camera_slot_on_disconnect_empties_the_stale_frame() {
        // A slot preloaded with a valid frame from the previous camera
        // must be emptied so the bubble renders the unavailable
        // placeholder instead of freezing that frame (#202). The null
        // HWND makes the refresh PostMessage a no-op in the test.
        let slot = Arc::new(Mutex::new(CameraFrameSlot {
            width: 640,
            height: 480,
            stride: 640 * 4,
            format: CameraFrameSlot::default().format,
            data: vec![7u8; 640 * 480 * 4],
            seq: 42,
        }));
        clear_camera_slot_on_disconnect(HWND(std::ptr::null_mut()), &slot);
        let guard = slot.lock().expect("slot lock");
        assert_eq!(guard.seq, 0);
        assert_eq!(guard.width, 0);
        assert_eq!(guard.height, 0);
        assert!(guard.data.is_empty());
    }
}
