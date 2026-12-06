use crate::PlatformError;
use capink_render::encode_rgba_png;
use std::mem::size_of;
use std::path::Path;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND};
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
    // SAFETY: Standard Win32 GDI BitBlt screen capture with deterministic cleanup of HDC/HBITMAP.
    unsafe {
        let hdc_screen = GetDC(Some(HWND::default()));
        if hdc_screen.is_invalid() {
            return Err(PlatformError::Os("GetDC failed".into()));
        }
        let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
        let hbm = CreateCompatibleBitmap(hdc_screen, w as i32, h as i32);
        let old = SelectObject(hdc_mem, hbm.into());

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

        let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
        let lines = GetDIBits(
            hdc_mem,
            hbm,
            0,
            h,
            Some(bgra.as_mut_ptr().cast()),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbm.into());
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(Some(HWND::default()), hdc_screen);

        if blt_ok.is_err() || lines == 0 {
            return Err(PlatformError::Os("BitBlt/GetDIBits capture failed".into()));
        }

        // Convert BGRA -> premultiplied RGBA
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

/// Copies an RGBA8 image to the Windows clipboard as CF_DIB (`BITMAPINFOHEADER` + BGRA pixels).
pub fn copy_rgba_to_clipboard(width: u32, height: u32, rgba: &[u8]) -> Result<(), PlatformError> {
    let header_len = size_of::<BITMAPINFOHEADER>();
    let pixel_bytes = (width as usize) * (height as usize) * 4;
    if rgba.len() < pixel_bytes {
        return Err(PlatformError::Os(
            "RGBA buffer smaller than dimensions".into(),
        ));
    }

    // SAFETY: Standard Win32 clipboard CF_DIB transfer using GMEM_MOVEABLE allocation.
    unsafe {
        let hmem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE, header_len + pixel_bytes)
            .map_err(|e| PlatformError::Os(e.to_string()))?;
        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            return Err(PlatformError::Os("GlobalLock failed".into()));
        }

        let header = BITMAPINFOHEADER {
            biSize: header_len as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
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
        for (src, dst) in rgba[..pixel_bytes]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst_pixels.as_chunks_mut::<4>().0.iter_mut())
        {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }
        let _ = GlobalUnlock(hmem);

        OpenClipboard(None).map_err(|e| PlatformError::Os(e.to_string()))?;
        let _ = EmptyClipboard();
        let res = SetClipboardData(8, Some(HANDLE(hmem.0))); // 8 = CF_DIB
        let _ = CloseClipboard();
        res.map_err(|e| PlatformError::Os(e.to_string()))?;
    }
    Ok(())
}
