use crate::PlatformError;
use capink_render::encode_rgba_png;
use std::mem::size_of;
use std::path::Path;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow;

/// Captured RGBA screen region snapshot.
pub struct ScreenSnapshot {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Tightly packed RGBA8 pixel data.
    pub rgba: Vec<u8>,
}

/// Top-down 32bpp BGRA8 desktop snapshot with opaque alpha (`255`), matching Direct2D memory layout.
pub struct BgraScreenSnapshot {
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
    /// Tightly packed BGRA8 pixel data.
    pub bgra: Vec<u8>,
}

/// Captures a desktop region `(x, y, width, height)` in physical pixels as top-down opaque BGRA8.
pub fn capture_screen_region_bgra(
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Result<BgraScreenSnapshot, PlatformError> {
    if width == 0 || height == 0 || width > i32::MAX as u32 || height > i32::MAX as u32 {
        return Err(PlatformError::Os(
            "capture dimensions must be in 1..=i32::MAX".into(),
        ));
    }
    let w = width;
    let h = height;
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

        // Ensure opaque alpha (GDI screen BitBlt can leave alpha byte undefined on 32bpp desktops).
        for px in bgra.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
        Ok(BgraScreenSnapshot {
            width: w,
            height: h,
            bgra,
        })
    }
}

/// Captures a desktop region `(x, y, width, height)` in physical pixels for Freeze+Zoom or PNG export.
pub fn capture_screen_region(
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> Result<ScreenSnapshot, PlatformError> {
    let mut snap = capture_screen_region_bgra(x, y, width, height)?;
    for px in snap.bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    Ok(ScreenSnapshot {
        width: snap.width,
        height: snap.height,
        rgba: snap.bgra,
    })
}

/// Writes a captured `ScreenSnapshot` to `path` as a PNG file.
pub fn save_snapshot_png(snapshot: &ScreenSnapshot, path: &Path) -> Result<(), PlatformError> {
    let png_bytes = encode_rgba_png(snapshot.width, snapshot.height, &snapshot.rgba)
        .map_err(|e| PlatformError::Os(e.to_string()))?;
    // Temp file + rename only: a failed rename is an error, never an in-place partial overwrite.
    // Tag "snap" keeps the temp name `.capink-snap-<pid>-<nonce>-<seq>.tmp` (stale-temp sweep pattern).
    crate::export_io::write_file_atomic(path, &png_bytes, "snap")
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
pub fn validate_clipboard_image(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(usize, usize), PlatformError> {
    if width == 0 || height == 0 {
        return Err(PlatformError::Os(
            "clipboard image has zero dimensions".into(),
        ));
    }
    if width > i32::MAX as u32 || height > i32::MAX as u32 {
        return Err(PlatformError::Os(
            "clipboard image dimensions exceed i32::MAX".into(),
        ));
    }
    let header_len = size_of::<BITMAPINFOHEADER>();
    let pixel_bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| PlatformError::Os("clipboard image dimensions overflow".into()))?;
    if pixel_bytes > u32::MAX as usize {
        return Err(PlatformError::Os(
            "clipboard image byte size exceeds u32::MAX".into(),
        ));
    }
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

/// Builds an unlocked `GMEM_MOVEABLE` `HGLOBAL` containing a standard bottom-up `CF_DIB`
/// (`BITMAPINFOHEADER` + BGRA pixels). Caller owns the returned `HGLOBAL` until transferred
/// to `SetClipboardData` or freed via `GlobalFree`.
pub(crate) fn build_cf_dib_hglobal(
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<HGLOBAL, PlatformError> {
    let header_len = size_of::<BITMAPINFOHEADER>();
    let (pixel_bytes, total_bytes) = validate_clipboard_image(width, height, rgba)?;

    // SAFETY: Standard Win32 GMEM_MOVEABLE CF_DIB allocation, freeing `hmem` if `GlobalLock` fails.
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
        Ok(hmem)
    }
}

/// Copies an RGBA8 image to the Windows clipboard as standard bottom-up `CF_DIB` (`BITMAPINFOHEADER` + BGRA pixels).
pub fn copy_rgba_to_clipboard(width: u32, height: u32, rgba: &[u8]) -> Result<(), PlatformError> {
    // SAFETY: `GetDesktopWindow` returns the desktop window handle, a valid
    // non-null clipboard owner for callers without a window of their own.
    copy_rgba_to_clipboard_with_owner(width, height, rgba, unsafe { GetDesktopWindow() })
}

/// Copies an RGBA8 image to the clipboard with `owner` as the clipboard
/// owner window. The owner must be a valid (non-null) `HWND`: opening the
/// clipboard with a null owner leaves `EmptyClipboard` with a null owner,
/// and `SetClipboardData` then fails even when the clipboard was free.
pub fn copy_rgba_to_clipboard_with_owner(
    width: u32,
    height: u32,
    rgba: &[u8],
    owner: HWND,
) -> Result<(), PlatformError> {
    let hmem = build_cf_dib_hglobal(width, height, rgba)?;

    // SAFETY: `hmem` is a valid unlocked GMEM_MOVEABLE CF_DIB block; `GlobalFree` is called on every
    // failure path before `SetClipboardData` takes ownership.
    unsafe {
        if let Err(e) = OpenClipboard(Some(owner)) {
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

/// Reads plain UTF-16 (`CF_UNICODETEXT`) text from the Windows clipboard cleanly (bounded at 16k UTF-16 units).
pub(crate) fn read_clipboard_unicode_text() -> Option<String> {
    // SAFETY: Reading read-only shared clipboard `CF_UNICODETEXT` handle and closing clipboard on every branch.
    unsafe {
        if OpenClipboard(None).is_err() {
            return None;
        }
        let Ok(handle) = GetClipboardData(13) else {
            let _ = CloseClipboard();
            return None;
        };
        if handle.0.is_null() {
            let _ = CloseClipboard();
            return None;
        }
        let hglobal = HGLOBAL(handle.0);
        let byte_len = GlobalSize(hglobal);
        if byte_len < 2 {
            let _ = CloseClipboard();
            return None;
        }
        let ptr = GlobalLock(hglobal) as *const u16;
        if ptr.is_null() {
            let _ = CloseClipboard();
            return None;
        }
        let max_units = (byte_len / 2).min(16_384);
        let slice = std::slice::from_raw_parts(ptr, max_units);
        let nul_len = slice.iter().position(|&u| u == 0).unwrap_or(max_units);
        let text = String::from_utf16_lossy(&slice[..nul_len]);
        let _ = GlobalUnlock(hglobal);
        let _ = CloseClipboard();
        if text.is_empty() { None } else { Some(text) }
    }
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
    fn bottom_up_bgra_conversion_handles_1x1_and_odd_3x3_height() {
        let mut bgra_1x1 = [0u8; 4];
        write_rgba_as_bottom_up_bgra(1, 1, &[10, 20, 30, 255], &mut bgra_1x1);
        assert_eq!(bgra_1x1, [30, 20, 10, 255]);

        // 3x3 odd-height top-down RGBA:
        // Row 0 (top):    [1,2,3,255],   [4,5,6,255],   [7,8,9,255]
        // Row 1 (middle): [11,12,13,255],[14,15,16,255],[17,18,19,255]
        // Row 2 (bottom): [21,22,23,255],[24,25,26,255],[27,28,29,255]
        let rgba_3x3: [u8; 36] = [
            1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, // row 0
            11, 12, 13, 255, 14, 15, 16, 255, 17, 18, 19, 255, // row 1
            21, 22, 23, 255, 24, 25, 26, 255, 27, 28, 29, 255, // row 2
        ];
        let mut bgra_3x3 = [0u8; 36];
        write_rgba_as_bottom_up_bgra(3, 3, &rgba_3x3, &mut bgra_3x3);
        assert_eq!(
            bgra_3x3,
            [
                23, 22, 21, 255, 26, 25, 24, 255, 29, 28, 27, 255, // row 2 -> dst 0
                13, 12, 11, 255, 16, 15, 14, 255, 19, 18, 17, 255, // row 1 -> dst 1
                3, 2, 1, 255, 6, 5, 4, 255, 9, 8, 7, 255, // row 0 -> dst 2
            ]
        );
    }

    #[test]
    fn validate_clipboard_image_rejects_zero_overflow_and_undersized_buffer() {
        let err_w0 = validate_clipboard_image(0, 10, &[0u8; 40]).unwrap_err();
        assert!(err_w0.to_string().contains("zero dimensions"));

        let err_h0 = validate_clipboard_image(10, 0, &[0u8; 40]).unwrap_err();
        assert!(err_h0.to_string().contains("zero dimensions"));

        let err_w_i32 = validate_clipboard_image(i32::MAX as u32 + 1, 1, &[0u8; 16]).unwrap_err();
        assert!(err_w_i32.to_string().contains("i32::MAX"));

        let err_h_i32 = validate_clipboard_image(1, i32::MAX as u32 + 1, &[0u8; 16]).unwrap_err();
        assert!(err_h_i32.to_string().contains("i32::MAX"));

        let err_u32max_dim = validate_clipboard_image(u32::MAX, 2, &[0u8; 16]).unwrap_err();
        assert!(err_u32max_dim.to_string().contains("i32::MAX"));

        // Valid i32 dimensions whose byte size (32768 * 32768 * 4 = 4 GiB) exceeds u32::MAX
        let err_bytes_u32 = validate_clipboard_image(32_768, 32_768, &[0u8; 16]).unwrap_err();
        assert!(err_bytes_u32.to_string().contains("u32::MAX"));

        // Valid dimensions under u32::MAX bytes but undersized buffer
        let err_small = validate_clipboard_image(10, 10, &[0u8; 16]).unwrap_err();
        assert!(err_small.to_string().contains("smaller than dimensions"));

        let err_large_small_buf = validate_clipboard_image(32_768, 32_767, &[0u8; 16]).unwrap_err();
        assert!(
            err_large_small_buf
                .to_string()
                .contains("smaller than dimensions")
        );

        let (px, total) = validate_clipboard_image(2, 2, &[0u8; 16]).unwrap();
        assert_eq!(px, 16);
        assert_eq!(total, size_of::<BITMAPINFOHEADER>() + 16);
    }

    struct BitReader<'a> {
        data: &'a [u8],
        byte_pos: usize,
        bit_pos: u8,
    }

    impl<'a> BitReader<'a> {
        fn new(data: &'a [u8]) -> Self {
            Self {
                data,
                byte_pos: 0,
                bit_pos: 0,
            }
        }

        fn read_bit(&mut self) -> u32 {
            let b = (self.data[self.byte_pos] >> self.bit_pos) & 1;
            self.bit_pos += 1;
            if self.bit_pos == 8 {
                self.bit_pos = 0;
                self.byte_pos += 1;
            }
            u32::from(b)
        }

        fn read_bits(&mut self, count: u8) -> u32 {
            let mut val = 0u32;
            for i in 0..count {
                val |= self.read_bit() << i;
            }
            val
        }

        fn align_to_byte(&mut self) {
            if self.bit_pos != 0 {
                self.bit_pos = 0;
                self.byte_pos += 1;
            }
        }

        fn read_u16_le(&mut self) -> u16 {
            self.align_to_byte();
            let v = u16::from_le_bytes([self.data[self.byte_pos], self.data[self.byte_pos + 1]]);
            self.byte_pos += 2;
            v
        }
    }

    fn build_huffman(lengths: &[u8]) -> Vec<(u8, u16, u16)> {
        let mut bl_count = [0u16; 16];
        for &len in lengths {
            if len > 0 {
                bl_count[usize::from(len)] += 1;
            }
        }
        let mut next_code = [0u16; 16];
        let mut code = 0u16;
        for bits in 1..=15 {
            code = (code + bl_count[bits - 1]) << 1;
            next_code[bits] = code;
        }
        let mut table = Vec::new();
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let c = next_code[usize::from(len)];
                next_code[usize::from(len)] += 1;
                table.push((len, c, sym as u16));
            }
        }
        table
    }

    fn decode_symbol(reader: &mut BitReader<'_>, table: &[(u8, u16, u16)]) -> u16 {
        let mut code = 0u16;
        for len in 1..=15u8 {
            code = (code << 1) | (reader.read_bit() as u16);
            if let Some(&(_, _, sym)) = table.iter().find(|&&(l, c, _)| l == len && c == code) {
                return sym;
            }
        }
        panic!("invalid huffman code in PNG IDAT stream");
    }

    fn inflate_zlib_stream(zlib: &[u8]) -> Vec<u8> {
        assert!(zlib.len() >= 6);
        let mut reader = BitReader::new(&zlib[2..]);
        let mut out = Vec::new();
        const LEN_BASE: [usize; 29] = [
            3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
            115, 131, 163, 195, 227, 258,
        ];
        const LEN_EXTRA: [u8; 29] = [
            0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
        ];
        const DIST_BASE: [usize; 30] = [
            1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025,
            1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
        ];
        const DIST_EXTRA: [u8; 30] = [
            0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12,
            12, 13, 13,
        ];

        loop {
            let bfinal = reader.read_bit();
            let btype = reader.read_bits(2);
            if btype == 0 {
                let len = reader.read_u16_le() as usize;
                let nlen = reader.read_u16_le();
                assert_eq!(len as u16 ^ 0xFFFF, nlen);
                out.extend_from_slice(&reader.data[reader.byte_pos..reader.byte_pos + len]);
                reader.byte_pos += len;
            } else {
                let (lit_table, dist_table) = if btype == 1 {
                    let mut lit_lens = vec![0u8; 288];
                    lit_lens[..=143].fill(8);
                    lit_lens[144..=255].fill(9);
                    lit_lens[256..=279].fill(7);
                    lit_lens[280..=287].fill(8);
                    let dist_lens = vec![5u8; 32];
                    (build_huffman(&lit_lens), build_huffman(&dist_lens))
                } else {
                    assert_eq!(btype, 2);
                    let hlit = reader.read_bits(5) as usize + 257;
                    let hdist = reader.read_bits(5) as usize + 1;
                    let hclen = reader.read_bits(4) as usize + 4;
                    const ORDER: [usize; 19] = [
                        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                    ];
                    let mut cl_lens = [0u8; 19];
                    for i in 0..hclen {
                        cl_lens[ORDER[i]] = reader.read_bits(3) as u8;
                    }
                    let cl_table = build_huffman(&cl_lens);
                    let mut all_lens = Vec::with_capacity(hlit + hdist);
                    while all_lens.len() < hlit + hdist {
                        let sym = decode_symbol(&mut reader, &cl_table);
                        match sym {
                            0..=15 => all_lens.push(sym as u8),
                            16 => {
                                let rep = reader.read_bits(2) as usize + 3;
                                let prev = *all_lens.last().unwrap();
                                all_lens.resize(all_lens.len() + rep, prev);
                            }
                            17 => {
                                let rep = reader.read_bits(3) as usize + 3;
                                all_lens.resize(all_lens.len() + rep, 0);
                            }
                            18 => {
                                let rep = reader.read_bits(7) as usize + 11;
                                all_lens.resize(all_lens.len() + rep, 0);
                            }
                            _ => unreachable!(),
                        }
                    }
                    (
                        build_huffman(&all_lens[..hlit]),
                        build_huffman(&all_lens[hlit..]),
                    )
                };

                loop {
                    let sym = decode_symbol(&mut reader, &lit_table);
                    if sym < 256 {
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let idx = usize::from(sym - 257);
                        let length = LEN_BASE[idx] + reader.read_bits(LEN_EXTRA[idx]) as usize;
                        let dist_sym = decode_symbol(&mut reader, &dist_table) as usize;
                        let dist =
                            DIST_BASE[dist_sym] + reader.read_bits(DIST_EXTRA[dist_sym]) as usize;
                        for _ in 0..length {
                            let b = out[out.len() - dist];
                            out.push(b);
                        }
                    }
                }
            }
            if bfinal == 1 {
                break;
            }
        }
        out
    }

    fn decode_rgba_png_for_test(png: &[u8]) -> (u32, u32, Vec<u8>) {
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        let mut pos = 8usize;
        let mut width = 0u32;
        let mut height = 0u32;
        let mut idat = Vec::new();
        while pos + 12 <= png.len() {
            let len = u32::from_be_bytes(png[pos..pos + 4].try_into().unwrap()) as usize;
            let ctype = &png[pos + 4..pos + 8];
            let data = &png[pos + 8..pos + 8 + len];
            match ctype {
                b"IHDR" => {
                    width = u32::from_be_bytes(data[0..4].try_into().unwrap());
                    height = u32::from_be_bytes(data[4..8].try_into().unwrap());
                    assert_eq!(data[8], 8); // 8-bit
                    assert_eq!(data[9], 6); // RGBA
                }
                b"IDAT" => idat.extend_from_slice(data),
                b"IEND" => break,
                _ => {}
            }
            pos += 12 + len;
        }
        let raw = inflate_zlib_stream(&idat);
        let stride = width as usize * 4;
        assert_eq!(raw.len(), height as usize * (1 + stride));
        let mut rgba = vec![0u8; height as usize * stride];
        for y in 0..height as usize {
            let filter = raw[y * (1 + stride)];
            let src = &raw[y * (1 + stride) + 1..(y + 1) * (1 + stride)];
            for x in 0..stride {
                let a = if x >= 4 { rgba[y * stride + x - 4] } else { 0 };
                let b = if y > 0 { rgba[(y - 1) * stride + x] } else { 0 };
                let c = if x >= 4 && y > 0 {
                    rgba[(y - 1) * stride + x - 4]
                } else {
                    0
                };
                let recon = match filter {
                    0 => 0u8,
                    1 => a,
                    2 => b,
                    3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                    4 => {
                        let p = i32::from(a) + i32::from(b) - i32::from(c);
                        let pa = (p - i32::from(a)).abs();
                        let pb = (p - i32::from(b)).abs();
                        let pc = (p - i32::from(c)).abs();
                        if pa <= pb && pa <= pc {
                            a
                        } else if pb <= pc {
                            b
                        } else {
                            c
                        }
                    }
                    other => panic!("unexpected PNG filter {other}"),
                };
                rgba[y * stride + x] = src[x].wrapping_add(recon);
            }
        }
        (width, height, rgba)
    }

    #[test]
    fn save_snapshot_png_roundtrip_and_bad_buffer_error() {
        let pixels = vec![
            255, 0, 0, 255, // red
            0, 255, 0, 255, // green
            0, 0, 255, 255, // blue
            12, 34, 56, 255, // custom opaque
        ];
        let snap = ScreenSnapshot {
            width: 2,
            height: 2,
            rgba: pixels.clone(),
        };
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let test_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(std::env::temp_dir);
        let out_path = test_dir.join(format!(
            "capink_snap_test_{}_{unique}.png",
            std::process::id()
        ));
        save_snapshot_png(&snap, &out_path).unwrap();
        let encoded = std::fs::read(&out_path).unwrap();
        let _ = std::fs::remove_file(&out_path);

        let (dw, dh, decoded_rgba) = decode_rgba_png_for_test(&encoded);
        assert_eq!((dw, dh), (2, 2));
        assert_eq!(decoded_rgba, pixels);

        // Bad buffer size and zero dimensions must return Err without writing file
        let bad_path = test_dir.join(format!(
            "capink_snap_bad_{}_{unique}.png",
            std::process::id()
        ));
        let bad_buf_snap = ScreenSnapshot {
            width: 4,
            height: 4,
            rgba: vec![0u8; 4],
        };
        assert!(save_snapshot_png(&bad_buf_snap, &bad_path).is_err());
        assert!(!bad_path.exists());

        let zero_snap = ScreenSnapshot {
            width: 0,
            height: 2,
            rgba: Vec::new(),
        };
        assert!(save_snapshot_png(&zero_snap, &bad_path).is_err());
    }

    #[test]
    fn capture_screen_region_rejects_zero_and_oversized_dimensions() {
        assert!(capture_screen_region(0, 0, 0, 100).is_err());
        assert!(capture_screen_region(0, 0, 100, 0).is_err());
        assert!(capture_screen_region(0, 0, (i32::MAX as u32) + 1, 10).is_err());
        assert!(capture_screen_region(0, 0, 10, u32::MAX).is_err());
        assert!(capture_screen_region_bgra(0, 0, 0, 100).is_err());
        assert!(capture_screen_region_bgra(0, 0, 100, 0).is_err());
    }

    #[test]
    fn live_capture_screen_region_bgra_16x16_sets_opaque_alpha() {
        match capture_screen_region_bgra(0, 0, 16, 16) {
            Ok(snap) => {
                assert_eq!((snap.width, snap.height), (16, 16));
                assert_eq!(snap.bgra.len(), 1024);
                assert!(snap.bgra.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
            }
            Err(PlatformError::Os(msg)) if msg.contains("BitBlt/GetDIBits") => {}
            Err(other) => panic!("unexpected capture_screen_region_bgra error: {other}"),
        }
    }

    #[test]
    fn live_capture_screen_region_16x16_produces_opaque_rgba_and_png_roundtrips() {
        let snap = match capture_screen_region(0, 0, 16, 16) {
            Ok(snap) => {
                assert_eq!(snap.width, 16);
                assert_eq!(snap.height, 16);
                assert_eq!(snap.rgba.len(), 1024);
                assert!(
                    snap.rgba.as_chunks::<4>().0.iter().all(|px| px[3] == 255),
                    "every captured pixel must have opaque alpha 255"
                );
                snap
            }
            // Restricted Low-IL / headless Windows stations block GetDC(None) screen BitBlt;
            // still exercise exact 16x16 opaque PNG roundtrip cleanly.
            Err(PlatformError::Os(msg)) if msg.contains("BitBlt/GetDIBits") => ScreenSnapshot {
                width: 16,
                height: 16,
                rgba: vec![255; 16 * 16 * 4],
            },
            Err(other) => panic!("unexpected capture_screen_region error: {other}"),
        };

        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let test_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(std::env::temp_dir);
        let out_path = test_dir.join(format!(
            "capink_live_cap_{}_{unique}.png",
            std::process::id()
        ));
        save_snapshot_png(&snap, &out_path).unwrap();
        let encoded = std::fs::read(&out_path).unwrap();
        let _ = std::fs::remove_file(&out_path);

        let (dw, dh, decoded) = decode_rgba_png_for_test(&encoded);
        assert_eq!((dw, dh), (16, 16));
        assert_eq!(decoded, snap.rgba);
    }

    #[test]
    fn build_cf_dib_hglobal_encodes_header_and_bottom_up_bgra_without_touching_clipboard() {
        assert!(build_cf_dib_hglobal(0, 2, &[0u8; 16]).is_err());
        assert!(build_cf_dib_hglobal(2, 2, &[0u8; 8]).is_err());

        // 2x2 top-down RGBA:
        // Row 0 (top):    Red(255,0,0,255), Green(0,255,0,255)
        // Row 1 (bottom): Blue(0,0,255,255), White(255,255,255,128)
        let rgba = [
            255, 0, 0, 255, 0, 255, 0, 255, // top
            0, 0, 255, 255, 255, 255, 255, 128, // bottom
        ];
        let hmem = build_cf_dib_hglobal(2, 2, &rgba).expect("valid 2x2 CF_DIB HGLOBAL");

        let (hdr, pixels) = {
            struct HGlobalGuard(HGLOBAL, bool);
            impl Drop for HGlobalGuard {
                fn drop(&mut self) {
                    // SAFETY: Unlocking (if locked) and freeing test-owned HGLOBAL on every exit path.
                    unsafe {
                        if self.1 {
                            let _ = GlobalUnlock(self.0);
                        }
                        let _ = GlobalFree(Some(self.0));
                    }
                }
            }

            let mut guard = HGlobalGuard(hmem, false);
            // SAFETY: Locking test-owned `HGLOBAL` allocated by `build_cf_dib_hglobal` (40 + 16 bytes).
            unsafe {
                let ptr = GlobalLock(guard.0) as *const u8;
                assert!(!ptr.is_null(), "GlobalLock on test CF_DIB HGLOBAL failed");
                guard.1 = true;
                let hdr = std::ptr::read_unaligned(ptr.cast::<BITMAPINFOHEADER>());
                let px_ptr = ptr.add(size_of::<BITMAPINFOHEADER>());
                let pixels = std::slice::from_raw_parts(px_ptr, 16).to_vec();
                (hdr, pixels)
            }
        };

        assert_eq!(size_of::<BITMAPINFOHEADER>(), 40);
        assert_eq!(hdr.biSize, 40);
        assert_eq!(hdr.biWidth, 2);
        assert_eq!(hdr.biHeight, 2);
        assert_eq!(hdr.biPlanes, 1);
        assert_eq!(hdr.biBitCount, 32);
        assert_eq!(hdr.biCompression, BI_RGB.0);
        assert_eq!(hdr.biSizeImage, 16);
        assert_eq!(
            pixels,
            vec![
                255, 0, 0, 255, 255, 255, 255, 128, // bottom row first (BGRA)
                0, 0, 255, 255, 0, 255, 0, 255, // top row second (BGRA)
            ]
        );
    }

    static CLIPBOARD_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn copy_rgba_to_clipboard_places_real_cf_dib() {
        let _serial = CLIPBOARD_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // 1x1 opaque red RGBA: exercises the real owner/open/set path.
        copy_rgba_to_clipboard(1, 1, &[255, 0, 0, 255]).expect("real clipboard copy must succeed");
        // SAFETY: Reading back the CF_DIB just placed; clipboard closed on all paths.
        unsafe {
            assert!(
                OpenClipboard(None).is_ok(),
                "clipboard must reopen for readback"
            );
            let handle = GetClipboardData(8);
            assert!(handle.is_ok(), "CF_DIB must be present after copy");
            let handle = handle.unwrap();
            assert!(!handle.0.is_null());
            let size = GlobalSize(HGLOBAL(handle.0));
            let _ = CloseClipboard();
            assert_eq!(size, size_of::<BITMAPINFOHEADER>() + 4);
        }
    }

    #[test]
    fn copy_rgba_to_clipboard_errors_while_clipboard_is_held() {
        let _serial = CLIPBOARD_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let (held_tx, held_rx) = std::sync::mpsc::channel::<()>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let holder = std::thread::spawn(move || {
            // SAFETY: Holding the clipboard open so the copy must fail.
            unsafe {
                if OpenClipboard(None).is_ok() {
                    let _ = held_tx.send(());
                    let _ = release_rx.recv_timeout(std::time::Duration::from_secs(10));
                    let _ = CloseClipboard();
                }
            }
        });
        assert!(
            held_rx
                .recv_timeout(std::time::Duration::from_secs(10))
                .is_ok(),
            "holder thread must open the clipboard"
        );
        let result = copy_rgba_to_clipboard(1, 1, &[0, 0, 0, 255]);
        let _ = release_tx.send(());
        let _ = holder.join();
        assert!(
            result.is_err(),
            "copy must report an error while the clipboard is held"
        );
    }
}
