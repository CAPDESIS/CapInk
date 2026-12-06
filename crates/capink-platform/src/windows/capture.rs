use crate::PlatformError;
use capink_render::encode_rgba_png;
use std::mem::size_of;
use std::path::Path;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

pub struct ScreenSnapshot {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Captures a desktop region `(x, y, width, height)` in physical pixels for Freeze+Zoom or PNG export.
pub fn capture_screen_region(
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Result<ScreenSnapshot, PlatformError> {
    let w = width.max(1);
    let h = height.max(1);
    let byte_len = (w as usize)
        .checked_mul(h as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| PlatformError::Os("capture dimensions overflow".into()))?;

    // SAFETY: Standard Win32 GDI BitBlt screen capture with deterministic cleanup of HDC/HBITMAP.
    unsafe {
        let hdc_screen = GetDC(None);
        if hdc_screen.is_invalid() {
            return Err(PlatformError::Os("GetDC failed".into()));
        }
        let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
        if hdc_mem.is_invalid() {
            ReleaseDC(None, hdc_screen);
            return Err(PlatformError::Os("CreateCompatibleDC failed".into()));
        }
        let hbm = CreateCompatibleBitmap(hdc_screen, w as i32, h as i32);
        if hbm.is_invalid() {
            let _ = DeleteDC(hdc_mem);
            ReleaseDC(None, hdc_screen);
            return Err(PlatformError::Os("CreateCompatibleBitmap failed".into()));
        }
        let old = SelectObject(hdc_mem, hbm.into());
        if old.is_invalid() {
            let _ = DeleteObject(hbm.into());
            let _ = DeleteDC(hdc_mem);
            ReleaseDC(None, hdc_screen);
            return Err(PlatformError::Os("SelectObject failed".into()));
        }

        let blt_ok = BitBlt(
            hdc_mem,
            0,
            0,
            w as i32,
            h as i32,
            Some(hdc_screen),
            x,
            y,
            SRCCOPY,
        );
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bgra = vec![0u8; byte_len];
        let lines = if blt_ok.is_ok() {
            GetDIBits(
                hdc_mem,
                hbm,
                0,
                h,
                Some(bgra.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        let _ = SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbm.into());
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(None, hdc_screen);

        if blt_ok.is_err() || lines == 0 {
            return Err(PlatformError::Os("BitBlt/GetDIBits capture failed".into()));
        }

        // Convert BGRA -> opaque RGBA
        for px in bgra.as_chunks_mut::<4>().0 {
            px.swap(0, 2);
            px[3] = 255;
        }
        Ok(ScreenSnapshot {
            width: w,
            height: h,
            rgba: bgra,
        })
    }
}

pub fn save_snapshot_png(snapshot: &ScreenSnapshot, path: &Path) -> Result<(), PlatformError> {
    let png_bytes = encode_rgba_png(snapshot.width, snapshot.height, &snapshot.rgba)
        .map_err(|e| PlatformError::Os(e.to_string()))?;
    std::fs::write(path, png_bytes).map_err(|e| PlatformError::Os(e.to_string()))
}

/// Converts top-down RGBA8 pixels into bottom-up BGRA8 rows required by standard Windows `CF_DIB`.
pub(crate) fn write_rgba_as_bottom_up_bgra(
    width: usize,
    height: usize,
    rgba: &[u8],
    dst_bgra: &mut [u8],
) {
    let row_bytes = width * 4;
    for dst_row in 0..height {
        let src_row = height - 1 - dst_row;
        let src_slice = &rgba[src_row * row_bytes..(src_row + 1) * row_bytes];
        let dst_slice = &mut dst_bgra[dst_row * row_bytes..(dst_row + 1) * row_bytes];
        for (src, dst) in src_slice
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst_slice.as_chunks_mut::<4>().0.iter_mut())
        {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }
    }
}

/// Validates dimensions and RGBA buffer length before allocating a `CF_DIB` clipboard block.
pub(crate) fn validate_clipboard_image(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(usize, usize), PlatformError> {
    if width == 0 || height == 0 {
        return Err(PlatformError::Os(
            "clipboard image has zero dimensions".into(),
        ));
    }
    let header_len = size_of::<BITMAPINFOHEADER>();
    let pixel_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| PlatformError::Os("clipboard image dimensions overflow".into()))?;
    let total_bytes = header_len
        .checked_add(pixel_bytes)
        .ok_or_else(|| PlatformError::Os("clipboard DIB size overflow".into()))?;
    if rgba.len() < pixel_bytes {
        return Err(PlatformError::Os(
            "RGBA buffer smaller than dimensions".into(),
        ));
    }
    Ok((pixel_bytes, total_bytes))
}

/// Copies an RGBA8 image to the Windows clipboard as standard bottom-up `CF_DIB` (`BITMAPINFOHEADER` + BGRA pixels).
pub fn copy_rgba_to_clipboard(width: u32, height: u32, rgba: &[u8]) -> Result<(), PlatformError> {
    let header_len = size_of::<BITMAPINFOHEADER>();
    let (pixel_bytes, total_bytes) = validate_clipboard_image(width, height, rgba)?;

    // SAFETY: Standard Win32 clipboard bottom-up CF_DIB transfer using GMEM_MOVEABLE allocation,
    // calling GlobalFree on every failure path before SetClipboardData takes ownership.
    unsafe {
        let hmem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, total_bytes)
            .map_err(|e| PlatformError::Os(e.to_string()))?;
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(Some(hmem));
            return Err(PlatformError::Os("GlobalLock failed".into()));
        }

        let header = BITMAPINFOHEADER {
            biSize: header_len as u32,
            biWidth: width as i32,
            biHeight: height as i32, // Positive = standard bottom-up CF_DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            biSizeImage: pixel_bytes as u32,
            ..Default::default()
        };
        std::ptr::copy_nonoverlapping(
            (&header as *const BITMAPINFOHEADER).cast::<u8>(),
            ptr,
            header_len,
        );

        let dst_pixels = std::slice::from_raw_parts_mut(ptr.add(header_len), pixel_bytes);
        write_rgba_as_bottom_up_bgra(
            width as usize,
            height as usize,
            &rgba[..pixel_bytes],
            dst_pixels,
        );
        let _ = GlobalUnlock(hmem);

        if let Err(e) = OpenClipboard(None) {
            let _ = GlobalFree(Some(hmem));
            return Err(PlatformError::Os(e.to_string()));
        }
        if let Err(e) = EmptyClipboard() {
            let _ = CloseClipboard();
            let _ = GlobalFree(Some(hmem));
            return Err(PlatformError::Os(e.to_string()));
        }
        let res = SetClipboardData(8, Some(HANDLE(hmem.0))); // 8 = CF_DIB
        let _ = CloseClipboard();
        if let Err(e) = res {
            let _ = GlobalFree(Some(hmem));
            return Err(PlatformError::Os(e.to_string()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bottom_up_bgra_conversion_flips_rows_and_swaps_rb() {
        // 2x2 top-down RGBA:
        // Row 0 (top):    Red(255,0,0,255), Green(0,255,0,255)
        // Row 1 (bottom): Blue(0,0,255,255), White(255,255,255,128)
        let rgba = [
            255, 0, 0, 255, 0, 255, 0, 255, // top
            0, 0, 255, 255, 255, 255, 255, 128, // bottom
        ];
        let mut bgra = [0u8; 16];
        write_rgba_as_bottom_up_bgra(2, 2, &rgba, &mut bgra);

        // Expected bottom-up BGRA:
        // Dst row 0 = Src row 1 (Blue -> [255,0,0,255], White -> [255,255,255,128])
        // Dst row 1 = Src row 0 (Red -> [0,0,255,255], Green -> [0,255,0,255])
        assert_eq!(
            bgra,
            [
                255, 0, 0, 255, 255, 255, 255, 128, // bottom row first
                0, 0, 255, 255, 0, 255, 0, 255, // top row second
            ]
        );
    }

    #[test]
    fn validate_clipboard_image_rejects_zero_overflow_and_undersized_buffer() {
        assert!(validate_clipboard_image(0, 10, &[0u8; 40]).is_err());
        assert!(validate_clipboard_image(10, 0, &[0u8; 40]).is_err());
        assert!(validate_clipboard_image(10, 10, &[0u8; 16]).is_err());
        assert!(validate_clipboard_image(u32::MAX, 2, &[0u8; 16]).is_err());
        let (px, total) = validate_clipboard_image(2, 2, &[0u8; 16]).unwrap();
        assert_eq!(px, 16);
        assert_eq!(total, size_of::<BITMAPINFOHEADER>() + 16);
    }
}
