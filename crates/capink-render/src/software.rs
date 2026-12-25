pub use crate::scene::RenderError;
use crate::scene::{
    ARROW_HEAD_RATIO, SurfaceRenderer, active_text_pill_colors, arrowhead_legs,
    contrast_text_color, keycast_palette, keycast_pill_width, spotlight_alpha,
};
use capink_core::config::CursorHighlightShape;
use capink_core::filter::pressure_radius_dip_with;
use capink_core::model::{
    Aabb2D, ActiveTextSession, BoardMode, ColorRgba, FrozenFrame, GridStyle, MarkdownLineRef,
    ShapeItem, ShapeKind, StepBadgeItem, Stroke, StrokeStyleKind, TextItem, ToolKind,
    iter_markdown_lines, rainbow_color_at_arc,
};
use capink_core::redact::paint_layers;
use capink_core::{
    CapInkEngine, DirtyRect, DirtyTile, KeyCapEntry, KeyCastPosition, QualityTier,
    format_keycast_token_ascii,
};
use std::io::{Cursor, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

const PARALLEL_TILE_THRESHOLD: usize = 4;
const MAX_SOFTWARE_WORKERS: usize = 64;

/// Bit-exact integer division by `255` with round-half-up for all `v in 0..=65025`.
#[inline]
pub(crate) const fn div255_round(v: u32) -> u8 {
    (((v + 128) * 257) >> 16) as u8
}

const fn build_unpremul_recip() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut a = 1u32;
    while a < 255 {
        table[a as usize] = ((255u32 << 16) + (a >> 1)) / a;
        a += 1;
    }
    table[255] = 1u32 << 16;
    table
}

static UNPREMUL_RECIP: [u32; 256] = build_unpremul_recip();

trait PixelSurface {
    fn width(&self) -> u32;
    fn height(&self) -> u32;
    fn fill_rect_zero(&mut self, rect: DirtyRect);
    fn fill_rect_solid(&mut self, rect: DirtyRect, rgba: [u8; 4]);
    fn copy_frozen_premul_rect(&mut self, rect: DirtyRect, frame: &FrozenFrame);
    fn write_pixel(&mut self, x: u32, y: u32, rgba: [u8; 4]);
    fn blend_pixel(&mut self, x: u32, y: u32, color: ColorRgba, coverage: f32);
    fn with_row_mut(&mut self, y: u32, x0: u32, x1_excl: u32, f: impl FnMut(&mut [u8]));
    fn with_row_pixels_mut(&mut self, y: u32, x0: u32, x1_excl: u32, f: impl FnMut(&mut [[u8; 4]]));
}

#[inline(always)]
fn blend_span_uniform_pixels(pixels: &mut [[u8; 4]], color: ColorRgba) {
    let sa = u32::from(color.a);
    if sa == 0 || pixels.is_empty() {
        return;
    }
    if sa == 255 {
        pixels.fill([color.r, color.g, color.b, 255]);
        return;
    }
    let sr = u32::from(div255_round(u32::from(color.r) * sa));
    let sg = u32::from(div255_round(u32::from(color.g) * sa));
    let sb = u32::from(div255_round(u32::from(color.b) * sa));
    let inv = 255 - sa;
    for px in pixels {
        px[0] = (sr + u32::from(div255_round(u32::from(px[0]) * inv))).min(255) as u8;
        px[1] = (sg + u32::from(div255_round(u32::from(px[1]) * inv))).min(255) as u8;
        px[2] = (sb + u32::from(div255_round(u32::from(px[2]) * inv))).min(255) as u8;
        px[3] = (sa + u32::from(div255_round(u32::from(px[3]) * inv))).min(255) as u8;
    }
}

#[inline(always)]
fn blend_over_rgba_pixel(px: &mut [u8; 4], color: ColorRgba, coverage: f32) {
    let cov_u32 = (coverage.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let sa = if color.a == 255 {
        cov_u32
    } else {
        u32::from(div255_round(u32::from(color.a) * cov_u32))
    };
    if sa == 0 {
        return;
    }
    if sa == 255 {
        *px = [color.r, color.g, color.b, 255];
        return;
    }
    let sr = u32::from(div255_round(u32::from(color.r) * sa));
    let sg = u32::from(div255_round(u32::from(color.g) * sa));
    let sb = u32::from(div255_round(u32::from(color.b) * sa));
    let inv = 255 - sa;
    px[0] = (sr + u32::from(div255_round(u32::from(px[0]) * inv))).min(255) as u8;
    px[1] = (sg + u32::from(div255_round(u32::from(px[1]) * inv))).min(255) as u8;
    px[2] = (sb + u32::from(div255_round(u32::from(px[2]) * inv))).min(255) as u8;
    px[3] = (sa + u32::from(div255_round(u32::from(px[3]) * inv))).min(255) as u8;
}

#[inline]
fn blend_span_uniform(row: &mut [u8], color: ColorRgba) {
    let sa = u32::from(color.a);
    if sa == 0 || row.len() < 4 {
        return;
    }
    if sa == 255 {
        row.as_chunks_mut::<4>()
            .0
            .fill([color.r, color.g, color.b, 255]);
        return;
    }
    let sr = u32::from(div255_round(u32::from(color.r) * sa));
    let sg = u32::from(div255_round(u32::from(color.g) * sa));
    let sb = u32::from(div255_round(u32::from(color.b) * sa));
    let inv = 255 - sa;
    for px in row.as_chunks_mut::<4>().0 {
        px[0] = (sr + u32::from(div255_round(u32::from(px[0]) * inv))).min(255) as u8;
        px[1] = (sg + u32::from(div255_round(u32::from(px[1]) * inv))).min(255) as u8;
        px[2] = (sb + u32::from(div255_round(u32::from(px[2]) * inv))).min(255) as u8;
        px[3] = (sa + u32::from(div255_round(u32::from(px[3]) * inv))).min(255) as u8;
    }
}

#[inline]
fn blend_over_rgba_bytes(buf: &mut [u8], idx: usize, color: ColorRgba, coverage: f32) {
    let cov_u32 = (coverage.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
    let sa = u32::from(div255_round(u32::from(color.a) * cov_u32));
    if sa == 0 {
        return;
    }
    if sa == 255 {
        buf[idx] = color.r;
        buf[idx + 1] = color.g;
        buf[idx + 2] = color.b;
        buf[idx + 3] = 255;
        return;
    }

    let sr = u32::from(div255_round(u32::from(color.r) * sa));
    let sg = u32::from(div255_round(u32::from(color.g) * sa));
    let sb = u32::from(div255_round(u32::from(color.b) * sa));

    let dr = u32::from(buf[idx]);
    let dg = u32::from(buf[idx + 1]);
    let db = u32::from(buf[idx + 2]);
    let da = u32::from(buf[idx + 3]);

    let inv = 255 - sa;
    buf[idx] = (sr + u32::from(div255_round(dr * inv))).min(255) as u8;
    buf[idx + 1] = (sg + u32::from(div255_round(dg * inv))).min(255) as u8;
    buf[idx + 2] = (sb + u32::from(div255_round(db * inv))).min(255) as u8;
    buf[idx + 3] = (sa + u32::from(div255_round(da * inv))).min(255) as u8;
}

struct SliceSurface<'a> {
    width: u32,
    height: u32,
    rgba_buf: &'a mut [u8],
}

impl PixelSurface for SliceSurface<'_> {
    #[inline]
    fn width(&self) -> u32 {
        self.width
    }

    #[inline]
    fn height(&self) -> u32 {
        self.height
    }

    fn fill_rect_zero(&mut self, rect: DirtyRect) {
        if rect.x == 0 && rect.width == self.width {
            let start = ((rect.y * self.width) as usize) * 4;
            let len = ((rect.height * self.width) as usize) * 4;
            self.rgba_buf[start..start + len].fill(0);
            return;
        }
        let row_bytes = (rect.width as usize) * 4;
        for py in rect.y..rect.y + rect.height {
            let row_start = ((py * self.width + rect.x) as usize) * 4;
            self.rgba_buf[row_start..row_start + row_bytes].fill(0);
        }
    }

    fn fill_rect_solid(&mut self, rect: DirtyRect, rgba: [u8; 4]) {
        if rect.x == 0 && rect.width == self.width {
            let start = ((rect.y * self.width) as usize) * 4;
            let len = ((rect.height * self.width) as usize) * 4;
            self.rgba_buf[start..start + len]
                .as_chunks_mut::<4>()
                .0
                .fill(rgba);
            return;
        }
        let row_bytes = (rect.width as usize) * 4;
        for py in rect.y..rect.y + rect.height {
            let row_start = ((py * self.width + rect.x) as usize) * 4;
            self.rgba_buf[row_start..row_start + row_bytes]
                .as_chunks_mut::<4>()
                .0
                .fill(rgba);
        }
    }

    fn copy_frozen_premul_rect(&mut self, rect: DirtyRect, frame: &FrozenFrame) {
        let row_bytes = (rect.width as usize) * 4;
        for py in rect.y..rect.y + rect.height {
            let offset = ((py * self.width + rect.x) as usize) * 4;
            let src_row = &frame.rgba[offset..offset + row_bytes];
            let dst_row = &mut self.rgba_buf[offset..offset + row_bytes];
            for (src, dst) in src_row
                .as_chunks::<4>()
                .0
                .iter()
                .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
            {
                *dst = premultiply_rgba(*src);
            }
        }
    }

    #[inline]
    fn write_pixel(&mut self, x: u32, y: u32, rgba: [u8; 4]) {
        let idx = ((y * self.width + x) as usize) * 4;
        self.rgba_buf[idx..idx + 4].copy_from_slice(&rgba);
    }

    #[inline]
    fn blend_pixel(&mut self, x: u32, y: u32, color: ColorRgba, coverage: f32) {
        let idx = ((y * self.width + x) as usize) * 4;
        blend_over_rgba_bytes(self.rgba_buf, idx, color, coverage);
    }

    #[inline]
    fn with_row_mut(&mut self, y: u32, x0: u32, x1_excl: u32, mut f: impl FnMut(&mut [u8])) {
        if y >= self.height || x0 >= x1_excl || x0 >= self.width {
            return;
        }
        let cx1 = x1_excl.min(self.width);
        let start = ((y * self.width + x0) as usize) * 4;
        let end = ((y * self.width + cx1) as usize) * 4;
        if end <= self.rgba_buf.len() {
            f(&mut self.rgba_buf[start..end]);
        }
    }

    #[inline]
    fn with_row_pixels_mut(
        &mut self,
        y: u32,
        x0: u32,
        x1_excl: u32,
        mut f: impl FnMut(&mut [[u8; 4]]),
    ) {
        if y >= self.height || x0 >= x1_excl || x0 >= self.width {
            return;
        }
        let cx1 = x1_excl.min(self.width);
        let start = ((y * self.width + x0) as usize) * 4;
        let end = ((y * self.width + cx1) as usize) * 4;
        if end <= self.rgba_buf.len() {
            f(self.rgba_buf[start..end].as_chunks_mut::<4>().0);
        }
    }
}

struct DisjointFramebuffer {
    ptr: *mut u8,
    len: usize,
    width: u32,
    height: u32,
}

// SAFETY: `DisjointFramebuffer` is only shared across `std::thread::scope` workers where each
// worker operates strictly inside unique, mutually disjoint 256×256 `DirtyRect` pixel bounds.
unsafe impl Sync for DisjointFramebuffer {}

impl DisjointFramebuffer {
    fn new(rgba_buf: &mut [u8], width: u32, height: u32) -> Self {
        Self {
            ptr: rgba_buf.as_mut_ptr(),
            len: rgba_buf.len(),
            width,
            height,
        }
    }

    #[inline]
    fn write_tile_row(&self, tile_rect: DirtyRect, py: u32, mut f: impl FnMut(&mut [u8])) {
        if py < tile_rect.y || py >= tile_rect.y + tile_rect.height || py >= self.height {
            return;
        }
        let start = ((py * self.width + tile_rect.x) as usize) * 4;
        let row_bytes = (tile_rect.width as usize) * 4;
        if start.saturating_add(row_bytes) > self.len {
            return;
        }
        // SAFETY: `tile_rect` belongs exclusively to this worker after tile-coordinate deduplication,
        // `py` is within `[tile_rect.y, tile_rect.y + tile_rect.height)`, and `start + row_bytes <= len`.
        let row = unsafe { std::slice::from_raw_parts_mut(self.ptr.add(start), row_bytes) };
        f(row);
    }
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn blend_capsule_px_in_pixel(
    slot: &mut [u8; 4],
    px: i32,
    py_c: f32,
    wy_vy: f32,
    x0: f32,
    y0: f32,
    vx: f32,
    vy: f32,
    inv_len_sq: f32,
    outer_r: f32,
    outer_r_sq: f32,
    inner_r_sq: f32,
    aa: bool,
    color: ColorRgba,
    solid_rgba: [u8; 4],
) {
    let px_c = (px as f32) + 0.5;
    let wx = px_c - x0;
    let t = ((wx * vx + wy_vy) * inv_len_sq).clamp(0.0, 1.0);
    let cx = x0 + t * vx;
    let cy = y0 + t * vy;
    let dx = px_c - cx;
    let dy = py_c - cy;
    let dist_sq = dx * dx + dy * dy;
    if dist_sq < outer_r_sq {
        if !aa || dist_sq <= inner_r_sq {
            if color.a == 255 {
                *slot = solid_rgba;
            } else {
                blend_over_rgba_pixel(slot, color, 1.0);
            }
        } else {
            let coverage = (outer_r - dist_sq.sqrt()).clamp(0.0, 1.0);
            if coverage > 0.01 {
                blend_over_rgba_pixel(slot, color, coverage);
            }
        }
    }
}

struct DisjointTileSurface<'a> {
    fb: &'a DisjointFramebuffer,
    rect: DirtyRect,
}

impl DisjointTileSurface<'_> {
    #[inline]
    fn contains(&self, x: u32, y: u32) -> bool {
        x >= self.rect.x
            && x < self.rect.x + self.rect.width
            && y >= self.rect.y
            && y < self.rect.y + self.rect.height
    }
}

impl PixelSurface for DisjointTileSurface<'_> {
    #[inline]
    fn width(&self) -> u32 {
        self.fb.width
    }

    #[inline]
    fn height(&self) -> u32 {
        self.fb.height
    }

    fn fill_rect_zero(&mut self, rect: DirtyRect) {
        let x0 = rect.x.max(self.rect.x);
        let x1 = rect
            .x
            .saturating_add(rect.width)
            .min(self.rect.x.saturating_add(self.rect.width));
        if x0 >= x1 {
            return;
        }
        let y0 = rect.y.max(self.rect.y);
        let y1 = rect
            .y
            .saturating_add(rect.height)
            .min(self.rect.y.saturating_add(self.rect.height));
        for py in y0..y1 {
            self.with_row_mut(py, x0, x1, |row| row.fill(0));
        }
    }

    fn fill_rect_solid(&mut self, rect: DirtyRect, rgba: [u8; 4]) {
        let x0 = rect.x.max(self.rect.x);
        let x1 = rect
            .x
            .saturating_add(rect.width)
            .min(self.rect.x.saturating_add(self.rect.width));
        if x0 >= x1 {
            return;
        }
        let y0 = rect.y.max(self.rect.y);
        let y1 = rect
            .y
            .saturating_add(rect.height)
            .min(self.rect.y.saturating_add(self.rect.height));
        for py in y0..y1 {
            self.with_row_pixels_mut(py, x0, x1, |pixels| pixels.fill(rgba));
        }
    }

    fn copy_frozen_premul_rect(&mut self, rect: DirtyRect, frame: &FrozenFrame) {
        let row_bytes = (self.rect.width as usize) * 4;
        let y0 = rect.y.max(self.rect.y);
        let y1 = (rect.y + rect.height).min(self.rect.y + self.rect.height);
        for py in y0..y1 {
            let offset = ((py * self.fb.width + self.rect.x) as usize) * 4;
            let src_row = &frame.rgba[offset..offset + row_bytes];
            self.fb.write_tile_row(self.rect, py, |dst_row| {
                for (src, dst) in src_row
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
                {
                    *dst = premultiply_rgba(*src);
                }
            });
        }
    }

    #[inline]
    fn write_pixel(&mut self, x: u32, y: u32, rgba: [u8; 4]) {
        if !self.contains(x, y) {
            return;
        }
        let idx = ((y * self.fb.width + x) as usize) * 4;
        if idx + 4 > self.fb.len {
            return;
        }
        // SAFETY: `(x, y)` is verified strictly within this worker's exclusive `self.rect`.
        let px = unsafe { std::slice::from_raw_parts_mut(self.fb.ptr.add(idx), 4) };
        px.copy_from_slice(&rgba);
    }

    #[inline]
    fn blend_pixel(&mut self, x: u32, y: u32, color: ColorRgba, coverage: f32) {
        if !self.contains(x, y) {
            return;
        }
        let idx = ((y * self.fb.width + x) as usize) * 4;
        if idx + 4 > self.fb.len {
            return;
        }
        // SAFETY: `(x, y)` is verified strictly within this worker's exclusive `self.rect`.
        let px = unsafe { std::slice::from_raw_parts_mut(self.fb.ptr.add(idx), 4) };
        blend_over_rgba_bytes(px, 0, color, coverage);
    }

    #[inline]
    fn with_row_mut(&mut self, y: u32, x0: u32, x1_excl: u32, mut f: impl FnMut(&mut [u8])) {
        if y < self.rect.y
            || y >= self.rect.y.saturating_add(self.rect.height)
            || y >= self.fb.height
        {
            return;
        }
        let cx0 = x0.max(self.rect.x);
        let cx1 = x1_excl.min(self.rect.x.saturating_add(self.rect.width));
        if cx0 >= cx1 {
            return;
        }
        let start = ((y * self.fb.width + cx0) as usize) * 4;
        let row_bytes = ((cx1 - cx0) as usize) * 4;
        if start.saturating_add(row_bytes) > self.fb.len {
            return;
        }
        // SAFETY: `[cx0, cx1)` at `y` is strictly inside this worker's disjoint `self.rect`.
        let row = unsafe { std::slice::from_raw_parts_mut(self.fb.ptr.add(start), row_bytes) };
        f(row);
    }

    #[inline]
    fn with_row_pixels_mut(
        &mut self,
        y: u32,
        x0: u32,
        x1_excl: u32,
        mut f: impl FnMut(&mut [[u8; 4]]),
    ) {
        if y < self.rect.y
            || y >= self.rect.y.saturating_add(self.rect.height)
            || y >= self.fb.height
        {
            return;
        }
        let cx0 = x0.max(self.rect.x);
        let cx1 = x1_excl.min(self.rect.x.saturating_add(self.rect.width));
        if cx0 >= cx1 {
            return;
        }
        let start = ((y * self.fb.width + cx0) as usize) * 4;
        let row_bytes = ((cx1 - cx0) as usize) * 4;
        if start.saturating_add(row_bytes) > self.fb.len {
            return;
        }
        // SAFETY: `[cx0, cx1)` at `y` is strictly inside this worker's disjoint `self.rect`.
        let row = unsafe { std::slice::from_raw_parts_mut(self.fb.ptr.add(start), row_bytes) };
        f(row.as_chunks_mut::<4>().0);
    }
}

struct SurfacePainter<S: PixelSurface> {
    surface: S,
}

/// Summary of work performed during an incremental software render pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RenderStats {
    /// Number of 256×256 tiles repainted in this pass.
    pub repainted_tiles: usize,
    /// Total number of dirty pixels covered by the repainted tiles.
    pub total_dirty_pixels: usize,
}

const MAX_RENDER_DIM: u32 = 16_384;
const MAX_DASH_STEPS: usize = 32_768;

#[derive(Debug, Clone, Copy)]
struct ZoomXform {
    scale: f32,
    cx_norm: f32,
    cy_norm: f32,
    width: f32,
    height: f32,
}

impl ZoomXform {
    #[inline]
    fn new(scale: f32, center_norm: (f32, f32), width: u32, height: u32) -> Self {
        let valid = scale.is_finite() && center_norm.0.is_finite() && center_norm.1.is_finite();
        let (safe_scale, safe_cx, safe_cy) = if valid {
            (
                scale.clamp(1.0, 8.0),
                center_norm.0.clamp(0.0, 1.0),
                center_norm.1.clamp(0.0, 1.0),
            )
        } else {
            (1.0, 0.5, 0.5)
        };
        Self {
            scale: safe_scale,
            cx_norm: safe_cx,
            cy_norm: safe_cy,
            width: width.clamp(1, MAX_RENDER_DIM) as f32,
            height: height.clamp(1, MAX_RENDER_DIM) as f32,
        }
    }

    #[inline]
    fn is_identity(self) -> bool {
        (self.scale - 1.0).abs() <= 1e-4
    }

    #[inline]
    fn map_norm_to_px(self, nx: f32, ny: f32) -> (f32, f32) {
        if self.is_identity() {
            (nx * self.width, ny * self.height)
        } else {
            let sx = (nx - self.cx_norm) * self.scale + self.cx_norm;
            let sy = (ny - self.cy_norm) * self.scale + self.cy_norm;
            (sx * self.width, sy * self.height)
        }
    }

    #[inline]
    fn screen_px_to_doc_norm(self, px: f32, py: f32) -> (f32, f32) {
        let sx = px / self.width;
        let sy = py / self.height;
        if self.is_identity() {
            (sx, sy)
        } else {
            (
                self.cx_norm + (sx - self.cx_norm) / self.scale,
                self.cy_norm + (sy - self.cy_norm) / self.scale,
            )
        }
    }

    #[inline]
    fn rect_to_doc_aabb(self, rect: DirtyRect) -> Aabb2D {
        let (min_x, min_y) = self.screen_px_to_doc_norm(rect.x as f32, rect.y as f32);
        let (max_x, max_y) =
            self.screen_px_to_doc_norm((rect.x + rect.width) as f32, (rect.y + rect.height) as f32);
        Aabb2D::new(min_x, min_y, max_x, max_y)
    }

    #[inline]
    fn pad_px_to_doc_norm(self, pad_px: f32) -> (f32, f32) {
        (
            pad_px / (self.width * self.scale),
            pad_px / (self.height * self.scale),
        )
    }
}

#[inline]
fn aabb_intersects_padded(a: Aabb2D, b: Aabb2D, pad_x: f32, pad_y: f32) -> bool {
    a.is_valid()
        && b.is_valid()
        && a.min_x <= b.max_x + pad_x
        && a.max_x >= b.min_x - pad_x
        && a.min_y <= b.max_y + pad_y
        && a.max_y >= b.min_y - pad_y
}

#[derive(Clone, Copy)]
struct FrameJob {
    run: fn(*const ()),
    ctx: *const (),
}

// SAFETY: `FrameJob` pointers point strictly to Sync stack state whose lifetime spans the
// synchronous `RenderWorkerPool::dispatch` call; the caller waits for `remaining == 0` before return.
unsafe impl Send for FrameJob {}

struct PoolState {
    job_seq: u64,
    active_workers: usize,
    remaining: usize,
    shutdown: bool,
    panicked: bool,
    job: Option<FrameJob>,
}

struct PoolShared {
    state: Mutex<PoolState>,
    work_cv: Condvar,
    done_cv: Condvar,
}

struct RenderWorkerPool {
    shared: Arc<PoolShared>,
    workers: Vec<JoinHandle<()>>,
}

impl RenderWorkerPool {
    fn new() -> Self {
        let shared = Arc::new(PoolShared {
            state: Mutex::new(PoolState {
                job_seq: 0,
                active_workers: 0,
                remaining: 0,
                shutdown: false,
                panicked: false,
                job: None,
            }),
            work_cv: Condvar::new(),
            done_cv: Condvar::new(),
        });
        // Eagerly initialize OS condvar storage (e.g. macOS pthread `OnceBox`) so
        // steady-state parallel frames perform strictly zero heap allocations.
        let guard = shared.state.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, _) = shared
            .done_cv
            .wait_timeout(guard, std::time::Duration::from_nanos(1))
            .unwrap_or_else(|e| e.into_inner());
        let (guard, _) = shared
            .work_cv
            .wait_timeout(guard, std::time::Duration::from_nanos(1))
            .unwrap_or_else(|e| e.into_inner());
        drop(guard);

        Self {
            shared,
            workers: Vec::new(),
        }
    }

    fn ensure_workers(&mut self, helper_count: usize) {
        if self.workers.len() >= helper_count {
            return;
        }
        let target = helper_count.min(MAX_SOFTWARE_WORKERS - 1);
        for worker_id in (self.workers.len() + 1)..=target {
            let shared = Arc::clone(&self.shared);
            let handle = thread::Builder::new()
                .name(format!("capink-tile-{worker_id}"))
                .spawn(move || {
                    let mut last_seq = 0u64;
                    loop {
                        let job = {
                            let mut guard = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                            while guard.job_seq == last_seq && !guard.shutdown {
                                guard = shared
                                    .work_cv
                                    .wait(guard)
                                    .unwrap_or_else(|e| e.into_inner());
                            }
                            if guard.shutdown {
                                break;
                            }
                            last_seq = guard.job_seq;
                            if worker_id < guard.active_workers {
                                guard.job
                            } else {
                                None
                            }
                        };
                        if let Some(j) = job {
                            let ok = catch_unwind(AssertUnwindSafe(|| (j.run)(j.ctx))).is_ok();
                            let mut guard = shared.state.lock().unwrap_or_else(|e| e.into_inner());
                            if !ok {
                                guard.panicked = true;
                            }
                            guard.remaining = guard.remaining.saturating_sub(1);
                            if guard.remaining == 0 {
                                shared.done_cv.notify_one();
                            }
                        }
                    }
                });
            match handle {
                Ok(h) => self.workers.push(h),
                Err(_) => break,
            }
        }
    }

    /// Runs `run_fn` on the pool. Returns `false` if any worker (or the caller) panicked, so the
    /// caller can fall back instead of aborting the whole frame.
    fn dispatch<T: Sync>(&mut self, total_workers: usize, ctx: &T, run_fn: fn(*const ())) -> bool {
        struct WaitGuard<'a>(&'a PoolShared);
        impl Drop for WaitGuard<'_> {
            fn drop(&mut self) {
                let mut guard = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
                while guard.remaining > 0 {
                    guard = self
                        .0
                        .done_cv
                        .wait(guard)
                        .unwrap_or_else(|e| e.into_inner());
                }
                guard.job = None;
            }
        }

        let desired_helpers = total_workers.saturating_sub(1);
        self.ensure_workers(desired_helpers);
        let active_helpers = self.workers.len().min(desired_helpers);
        let active_total = active_helpers + 1;

        let ctx_ptr: *const () = (ctx as *const T).cast();
        let frame_job = FrameJob {
            run: run_fn,
            ctx: ctx_ptr,
        };

        {
            let mut guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.job_seq = guard.job_seq.wrapping_add(1);
            guard.active_workers = active_total;
            guard.remaining = active_total;
            guard.panicked = false;
            guard.job = Some(frame_job);
            self.shared.work_cv.notify_all();
        }

        let _wait_guard = WaitGuard(&self.shared);
        let caller_ok = catch_unwind(AssertUnwindSafe(|| run_fn(ctx_ptr))).is_ok();
        let panicked = {
            let mut guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            if !caller_ok {
                guard.panicked = true;
            }
            guard.remaining = guard.remaining.saturating_sub(1);
            while guard.remaining > 0 {
                guard = self
                    .shared
                    .done_cv
                    .wait(guard)
                    .unwrap_or_else(|e| e.into_inner());
            }
            guard.job = None;
            guard.panicked
        };
        !panicked
    }
}

impl Drop for RenderWorkerPool {
    fn drop(&mut self) {
        {
            let mut guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.shutdown = true;
            self.shared.work_cv.notify_all();
        }
        for h in self.workers.drain(..) {
            let _ = h.join();
        }
    }
}

/// Incremental 256×256 dirty-tile software renderer storing premultiplied RGBA8 pixels.
/// Used for headless verification, screenshots, cross-OS fallback, and non-GPU VMs.
pub struct SoftwareTiledRenderer {
    width: u32,
    height: u32,
    /// Premultiplied RGBA8 framebuffer (`width * height * 4`).
    pub rgba_buf: Vec<u8>,
    dirty_buf: Vec<DirtyTile>,
    max_threads: usize,
    worker_pool: RenderWorkerPool,
    tile_panic_count: u64,
}

/// Upper bound for a stroke width used in render radii and culling pads: the widest width any tool
/// can create. Without it a corrupt width such as `f32::MAX` makes every culling pad cover the
/// whole surface and defeats per-tile culling (#119).
fn clamp_stroke_width_dip(width_dip: f32) -> f32 {
    capink_core::model::clamp_width_dip(width_dip)
}

/// Test hook: address of the one engine whose next parallel frame must panic in a tile worker.
#[cfg(test)]
static TEST_PANIC_ENGINE_ADDR: AtomicUsize = AtomicUsize::new(0);

impl SoftwareTiledRenderer {
    /// Creates a new software renderer clamped to safe physical dimensions.
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.clamp(1, MAX_RENDER_DIM);
        let h = height.clamp(1, MAX_RENDER_DIM);
        let default_threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .clamp(1, MAX_SOFTWARE_WORKERS);
        Self {
            width: w,
            height: h,
            rgba_buf: vec![0u8; (w as usize) * (h as usize) * 4],
            dirty_buf: Vec::with_capacity(64),
            max_threads: default_threads,
            worker_pool: RenderWorkerPool::new(),
            tile_panic_count: 0,
        }
    }

    /// Number of frames in which a parallel tile worker panicked and the frame was repainted serially.
    pub const fn tile_panic_count(&self) -> u64 {
        self.tile_panic_count
    }

    /// Maximum number of worker threads used for parallel tile painting.
    pub const fn max_threads(&self) -> usize {
        self.max_threads
    }

    /// Sets the worker thread cap, clamped to `[1, MAX_SOFTWARE_WORKERS]`.
    pub fn set_max_threads(&mut self, threads: usize) {
        self.max_threads = threads.clamp(1, MAX_SOFTWARE_WORKERS);
    }

    /// Resizes the RGBA framebuffer, clearing it when dimensions change.
    pub fn resize(&mut self, width: u32, height: u32) {
        let w = width.clamp(1, MAX_RENDER_DIM);
        let h = height.clamp(1, MAX_RENDER_DIM);
        if w != self.width || h != self.height {
            self.width = w;
            self.height = h;
            let new_bytes = (w as usize).saturating_mul(h as usize).saturating_mul(4);
            self.rgba_buf.resize(new_bytes, 0);
            if new_bytes < self.rgba_buf.capacity() / 2 {
                self.rgba_buf.shrink_to_fit();
            }
            self.rgba_buf.fill(0);
        }
    }

    /// Returns the current framebuffer dimensions `(width, height)` in pixels.
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Renders only dirty 256×256 tiles reported by `CapInkEngine`.
    /// When idle (`dirty.is_empty()`), returns immediately with `repainted_tiles == 0`.
    pub fn render_incremental(&mut self, engine: &mut CapInkEngine) -> RenderStats {
        let target_w = engine.doc.monitor.physical_width();
        let target_h = engine.doc.monitor.physical_height();
        self.resize(target_w, target_h);

        let mut dirty = std::mem::take(&mut self.dirty_buf);
        engine.take_dirty_tiles_into(&mut dirty);
        if dirty.is_empty() {
            self.dirty_buf = dirty;
            return RenderStats::default();
        }

        let tier = engine.quality_tier();
        let pressure_params = engine.pressure_params();
        let spotlight_radius_norm = engine.spotlight_radius_norm();
        let spotlight_dim_alpha = spotlight_alpha(engine.spotlight_dim_opacity());
        let dpi = if engine.doc.monitor.dpi_scale.is_finite() {
            engine.doc.monitor.dpi_scale.clamp(0.5, 8.0)
        } else {
            1.0
        };
        let xform = ZoomXform::new(
            engine.zoom_scale,
            engine.zoom_center,
            self.width,
            self.height,
        );
        let mon_w_dip = engine.doc.monitor.width as f32;
        let mon_h_dip = engine.doc.monitor.height as f32;

        let total_dirty_pixels = if dirty.len() < PARALLEL_TILE_THRESHOLD || self.max_threads <= 1 {
            let mut pixels = 0usize;
            let mut painter = SurfacePainter {
                surface: SliceSurface {
                    width: self.width,
                    height: self.height,
                    rgba_buf: &mut self.rgba_buf,
                },
            };
            for tile in &dirty {
                let rect = tile.to_pixel_rect(self.width, self.height);
                if rect.width == 0 || rect.height == 0 {
                    continue;
                }
                pixels += (rect.width as usize) * (rect.height as usize);
                painter.paint_tile(
                    rect,
                    engine,
                    tier,
                    pressure_params,
                    spotlight_radius_norm,
                    spotlight_dim_alpha,
                    dpi,
                    xform,
                    mon_w_dip,
                    mon_h_dip,
                );
            }
            pixels
        } else {
            // Ensure unique tile coordinates before sharing disjoint sub-rectangles across threads.
            dirty.sort_unstable_by_key(|t| (t.ty, t.tx));
            dirty.dedup();
            let workers = self
                .max_threads
                .min(dirty.len() / 2)
                .clamp(1, MAX_SOFTWARE_WORKERS);
            let fb = DisjointFramebuffer::new(&mut self.rgba_buf, self.width, self.height);
            let cursor = AtomicUsize::new(0);
            let pixels = AtomicUsize::new(0);

            struct TileJobCtx<'a> {
                fb: &'a DisjointFramebuffer,
                cursor: &'a AtomicUsize,
                pixels: &'a AtomicUsize,
                engine: &'a CapInkEngine,
                dirty_slice: &'a [DirtyTile],
                tier: QualityTier,
                pressure_params: (f32, f32, f32),
                spotlight_radius_norm: f32,
                spotlight_dim_alpha: u8,
                dpi: f32,
                xform: ZoomXform,
                mon_w_dip: f32,
                mon_h_dip: f32,
            }

            fn run_tile_worker_raw(raw: *const ()) {
                // SAFETY: `raw` is a valid `&TileJobCtx` pinned on the stack for the duration of `dispatch`.
                let ctx = unsafe { &*raw.cast::<TileJobCtx<'_>>() };
                #[cfg(test)]
                if TEST_PANIC_ENGINE_ADDR
                    .compare_exchange(
                        ctx.engine as *const CapInkEngine as usize,
                        0,
                        Ordering::SeqCst,
                        Ordering::SeqCst,
                    )
                    .is_ok()
                {
                    panic!("injected tile worker panic");
                }
                let mut local_px = 0usize;
                loop {
                    let idx = ctx.cursor.fetch_add(1, Ordering::Relaxed);
                    if idx >= ctx.dirty_slice.len() {
                        break;
                    }
                    let rect = ctx.dirty_slice[idx].to_pixel_rect(ctx.fb.width, ctx.fb.height);
                    if rect.width == 0 || rect.height == 0 {
                        continue;
                    }
                    local_px += (rect.width as usize) * (rect.height as usize);
                    let mut painter = SurfacePainter {
                        surface: DisjointTileSurface { fb: ctx.fb, rect },
                    };
                    painter.paint_tile(
                        rect,
                        ctx.engine,
                        ctx.tier,
                        ctx.pressure_params,
                        ctx.spotlight_radius_norm,
                        ctx.spotlight_dim_alpha,
                        ctx.dpi,
                        ctx.xform,
                        ctx.mon_w_dip,
                        ctx.mon_h_dip,
                    );
                }
                ctx.pixels.fetch_add(local_px, Ordering::Relaxed);
            }

            let ctx = TileJobCtx {
                fb: &fb,
                cursor: &cursor,
                pixels: &pixels,
                engine,
                dirty_slice: &dirty,
                tier,
                pressure_params,
                spotlight_radius_norm,
                spotlight_dim_alpha,
                dpi,
                xform,
                mon_w_dip,
                mon_h_dip,
            };
            let parallel_ok = self
                .worker_pool
                .dispatch(workers, &ctx, run_tile_worker_raw);
            if parallel_ok {
                pixels.load(Ordering::Relaxed)
            } else {
                // A tile worker panicked: repaint every dirty tile serially (each tile is cleared
                // before painting, so this is idempotent). A tile that still panics is dropped
                // (left cleared) instead of taking the whole render down.
                self.tile_panic_count += 1;
                let mut repainted_px = 0usize;
                for tile in &dirty {
                    let rect = tile.to_pixel_rect(self.width, self.height);
                    if rect.width == 0 || rect.height == 0 {
                        continue;
                    }
                    let mut painter = SurfacePainter {
                        surface: SliceSurface {
                            width: self.width,
                            height: self.height,
                            rgba_buf: &mut self.rgba_buf,
                        },
                    };
                    let ok = catch_unwind(AssertUnwindSafe(|| {
                        painter.paint_tile(
                            rect,
                            engine,
                            tier,
                            pressure_params,
                            spotlight_radius_norm,
                            spotlight_dim_alpha,
                            dpi,
                            xform,
                            mon_w_dip,
                            mon_h_dip,
                        );
                    }))
                    .is_ok();
                    if ok {
                        repainted_px += (rect.width as usize) * (rect.height as usize);
                    }
                }
                repainted_px
            }
        };

        let repainted_tiles = dirty.len();
        self.dirty_buf = dirty;

        RenderStats {
            repainted_tiles,
            total_dirty_pixels,
        }
    }

    /// Encodes the current RGBA framebuffer as PNG bytes.
    pub fn export_png_bytes(&self) -> Result<Vec<u8>, RenderError> {
        encode_rgba_png(self.width, self.height, &self.rgba_buf)
    }

    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    fn draw_styled_segment_clipped(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        r: f32,
        color: ColorRgba,
        style: StrokeStyleKind,
        dist_acc: &mut f32,
        clip: DirtyRect,
        aa: bool,
    ) {
        let mut painter = SurfacePainter {
            surface: SliceSurface {
                width: self.width,
                height: self.height,
                rgba_buf: &mut self.rgba_buf,
            },
        };
        painter.draw_styled_segment_clipped(x0, y0, x1, y1, r, color, style, dist_acc, clip, aa);
    }

    #[cfg(test)]
    fn draw_active_text_session_clipped(
        &mut self,
        session: &ActiveTextSession,
        clip: DirtyRect,
        dpi: f32,
        xform: ZoomXform,
    ) {
        let mut painter = SurfacePainter {
            surface: SliceSurface {
                width: self.width,
                height: self.height,
                rgba_buf: &mut self.rgba_buf,
            },
        };
        painter.draw_active_text_session_clipped(session, clip, dpi, xform);
    }
}

impl<S: PixelSurface> SurfacePainter<S> {
    #[allow(clippy::too_many_arguments)]
    fn paint_tile(
        &mut self,
        rect: DirtyRect,
        engine: &CapInkEngine,
        tier: QualityTier,
        pressure_params: (f32, f32, f32),
        spotlight_radius_norm: f32,
        spotlight_dim_alpha: u8,
        dpi: f32,
        xform: ZoomXform,
        mon_w_dip: f32,
        mon_h_dip: f32,
    ) {
        let doc_clip = xform.rect_to_doc_aabb(rect);

        self.clear_rect_for_mode(
            rect,
            engine.doc.mode,
            engine.doc.custom_board_color,
            engine.frozen_frame.as_ref(),
            xform,
        );
        self.draw_grid_clipped(
            rect,
            engine.doc.grid,
            engine.doc.mode,
            engine.doc.custom_board_color,
            dpi,
            xform,
        );

        // A Redact hides what was created before it; newer items and live input stay on top.
        let frozen = engine.frozen_frame.as_ref();
        let preview = engine.active_shape_preview();
        let redact_preview = preview.filter(|p| p.kind == ShapeKind::Redact);
        for layer in paint_layers(&engine.doc.shapes) {
            for stroke in &engine.doc.strokes {
                if layer.holds(stroke.id, stroke.created_at_us) {
                    self.draw_stroke_clipped(
                        stroke,
                        rect,
                        doc_clip,
                        dpi,
                        tier,
                        pressure_params,
                        xform,
                    );
                }
            }
            if layer.is_newest()
                && let Some(active) = engine.active_stroke()
            {
                self.draw_stroke_clipped(active, rect, doc_clip, dpi, tier, pressure_params, xform);
            }
            for shape in &engine.doc.shapes {
                if shape.kind != ShapeKind::Redact && layer.holds(shape.id, shape.created_at_us) {
                    self.draw_shape_clipped(shape, frozen, rect, doc_clip, dpi, xform);
                }
            }
            if layer.is_newest()
                && redact_preview.is_none()
                && let Some(preview) = preview
            {
                self.draw_shape_clipped(preview, frozen, rect, doc_clip, dpi, xform);
            }
            for text in &engine.doc.texts {
                if layer.holds(text.id, text.created_at_us) {
                    self.draw_text_clipped(text, rect, doc_clip, dpi, mon_w_dip, mon_h_dip, xform);
                }
            }
            if layer.is_newest()
                && let Some(session) = engine.active_text_session()
            {
                self.draw_active_text_session_clipped(session, rect, dpi, xform);
            }
            for step in &engine.doc.steps {
                if layer.holds(step.id, step.created_at_us) {
                    self.draw_step_badge_clipped(step, rect, doc_clip, dpi, xform);
                }
            }
            if let Some(redact) = layer.redact {
                self.draw_shape_clipped(redact, frozen, rect, doc_clip, dpi, xform);
            }
        }
        if let Some(preview) = redact_preview {
            self.draw_shape_clipped(preview, frozen, rect, doc_clip, dpi, xform);
        }
        if engine.loupe_enabled {
            self.draw_loupe_clipped(engine, rect, dpi, xform);
        }
        if engine.cursor_highlight.enabled && engine.cursor_highlight_pos.is_some() {
            self.draw_cursor_halo_clipped(engine, rect, dpi);
        }
        if engine.has_active_ripples() {
            self.draw_click_ripples_clipped(engine, rect, dpi);
        }
        if let Some((sx, sy)) = engine.spotlight_pos {
            self.apply_spotlight(
                rect,
                sx,
                sy,
                spotlight_radius_norm,
                spotlight_dim_alpha,
                dpi,
            );
        }
        if engine.timer.visible {
            self.draw_timer_hud_clipped(engine, rect, dpi);
        }
        if let Some(label) = engine.active_action_hud(engine.last_seen_us()) {
            self.draw_action_hud_clipped(label, rect, dpi);
        }
        if engine.keycast_config.enabled && !engine.keycast_hud.entries.is_empty() {
            self.draw_keycast_hud_clipped(engine, rect, dpi);
        }
    }

    fn clear_rect_for_mode(
        &mut self,
        rect: DirtyRect,
        mode: BoardMode,
        custom: ColorRgba,
        frozen: Option<&FrozenFrame>,
        xform: ZoomXform,
    ) {
        if mode == BoardMode::FrozenScreen {
            if let Some(frame) = frozen
                && frame.width > 0
                && frame.height > 0
                && (frame.width as usize)
                    .checked_mul(frame.height as usize)
                    .and_then(|n| n.checked_mul(4))
                    .is_some_and(|expected| frame.rgba.len() >= expected)
            {
                self.blit_frozen_frame_clipped(rect, frame, xform);
                return;
            }
            self.fill_rect_zero(rect);
            return;
        }

        if mode == BoardMode::Transparent {
            self.fill_rect_zero(rect);
            return;
        }

        let bg: [u8; 4] = match mode {
            BoardMode::Whiteboard => [250, 251, 254, 255],
            BoardMode::Blackboard => [18, 22, 29, 255],
            BoardMode::CustomColor => [custom.r, custom.g, custom.b, 255],
            BoardMode::Transparent | BoardMode::FrozenScreen => [0, 0, 0, 0],
        };
        self.surface.fill_rect_solid(rect, bg);
    }

    fn fill_rect_zero(&mut self, rect: DirtyRect) {
        self.surface.fill_rect_zero(rect);
    }

    fn blit_frozen_frame_clipped(
        &mut self,
        rect: DirtyRect,
        frame: &FrozenFrame,
        xform: ZoomXform,
    ) {
        let fw = frame.width;
        let fh = frame.height;
        if xform.is_identity() && fw == self.surface.width() && fh == self.surface.height() {
            self.surface.copy_frozen_premul_rect(rect, frame);
            return;
        }

        let fwf = fw as f32;
        let fhf = fh as f32;
        let max_sx = (fw - 1) as i32;
        let max_sy = (fh - 1) as i32;

        for py in rect.y..rect.y + rect.height {
            for dx in 0..rect.width {
                let px = rect.x + dx;
                let (nx, ny) = xform.screen_px_to_doc_norm(px as f32 + 0.5, py as f32 + 0.5);
                if !(0.0..1.0).contains(&nx) || !(0.0..1.0).contains(&ny) {
                    self.surface.write_pixel(px, py, [0, 0, 0, 0]);
                    continue;
                }
                let fx = (nx * fwf - 0.5).clamp(0.0, max_sx as f32);
                let fy = (ny * fhf - 0.5).clamp(0.0, max_sy as f32);
                let x0 = (fx.floor() as i32).clamp(0, max_sx) as u32;
                let y0 = (fy.floor() as i32).clamp(0, max_sy) as u32;
                let x1 = ((x0 + 1).min(fw - 1)) as usize;
                let y1 = ((y0 + 1).min(fh - 1)) as usize;
                let tx = fx - (x0 as f32);
                let ty = fy - (y0 as f32);
                let wx1 = (tx * 256.0).round() as u32;
                let wy1 = (ty * 256.0).round() as u32;
                let wx0 = 256 - wx1;
                let wy0 = 256 - wy1;

                let p00 = sample_frozen_premul(frame, x0 as usize, y0 as usize);
                let p10 = sample_frozen_premul(frame, x1, y0 as usize);
                let p01 = sample_frozen_premul(frame, x0 as usize, y1);
                let p11 = sample_frozen_premul(frame, x1, y1);

                let w00 = wx0 * wy0;
                let w10 = wx1 * wy0;
                let w01 = wx0 * wy1;
                let w11 = wx1 * wy1;

                let mut out_px = [0u8; 4];
                for ch in 0..4 {
                    let val = (u32::from(p00[ch]) * w00
                        + u32::from(p10[ch]) * w10
                        + u32::from(p01[ch]) * w01
                        + u32::from(p11[ch]) * w11
                        + 32_768)
                        >> 16;
                    out_px[ch] = val.min(255) as u8;
                }
                self.surface.write_pixel(px, py, out_px);
            }
        }
    }

    fn draw_grid_clipped(
        &mut self,
        clip: DirtyRect,
        grid: GridStyle,
        mode: BoardMode,
        custom: ColorRgba,
        dpi: f32,
        xform: ZoomXform,
    ) {
        if grid == GridStyle::Blank || !dpi.is_finite() || dpi <= 0.0 {
            return;
        }
        let spacing_px = 32.0 * dpi * xform.scale;
        if !spacing_px.is_finite() || spacing_px < 4.0 {
            return;
        }
        let (ox_px, oy_px) = xform.map_norm_to_px(0.0, 0.0);
        let is_dark_bg = match mode {
            BoardMode::Blackboard => true,
            BoardMode::CustomColor => {
                u32::from(custom.r) * 299 + u32::from(custom.g) * 587 + u32::from(custom.b) * 114
                    < 128_000
            }
            BoardMode::Whiteboard | BoardMode::Transparent | BoardMode::FrozenScreen => false,
        };
        let color = if is_dark_bg {
            ColorRgba::new(255, 255, 255, 34)
        } else {
            ColorRgba::new(100, 116, 139, 44)
        };

        let clip_x0 = clip.x as f32;
        let clip_y0 = clip.y as f32;
        let clip_x1 = (clip.x + clip.width) as f32;
        let clip_y1 = (clip.y + clip.height) as f32;

        let ix_start = (((clip_x0 - ox_px) / spacing_px).floor() as i32).max(1);
        let ix_end = ((clip_x1 - ox_px) / spacing_px).ceil() as i32;
        let iy_start = (((clip_y0 - oy_px) / spacing_px).floor() as i32).max(1);
        let iy_end = ((clip_y1 - oy_px) / spacing_px).ceil() as i32;
        let x_end_excl = clip.x.saturating_add(clip.width);

        match grid {
            GridStyle::Blank => {}
            GridStyle::Dots => {
                let dot_r = (1.1 * dpi * xform.scale.min(2.0)).clamp(0.9, 2.5);
                for iy in iy_start..=iy_end {
                    let y = oy_px + (iy as f32) * spacing_px;
                    if y < clip_y0 - dot_r || y > clip_y1 + dot_r {
                        continue;
                    }
                    for ix in ix_start..=ix_end {
                        let x = ox_px + (ix as f32) * spacing_px;
                        if x < clip_x0 - dot_r || x > clip_x1 + dot_r {
                            continue;
                        }
                        self.draw_capsule_clipped(x, y, x, y, dot_r, color, clip, true);
                    }
                }
            }
            GridStyle::Ruled => {
                for iy in iy_start..=iy_end {
                    let py = (oy_px + (iy as f32) * spacing_px).round() as i32;
                    if py >= clip.y as i32 && py < (clip.y + clip.height) as i32 {
                        let uy = py as u32;
                        self.surface.with_row_mut(uy, clip.x, x_end_excl, |row| {
                            blend_span_uniform(row, color)
                        });
                    }
                }
            }
            GridStyle::Grid => {
                for iy in iy_start..=iy_end {
                    let py = (oy_px + (iy as f32) * spacing_px).round() as i32;
                    if py >= clip.y as i32 && py < (clip.y + clip.height) as i32 {
                        let uy = py as u32;
                        self.surface.with_row_mut(uy, clip.x, x_end_excl, |row| {
                            blend_span_uniform(row, color)
                        });
                    }
                }
                for ix in ix_start..=ix_end {
                    let px = (ox_px + (ix as f32) * spacing_px).round() as i32;
                    if px >= clip.x as i32 && px < (clip.x + clip.width) as i32 {
                        let ux = px as u32;
                        for py in clip.y..clip.y + clip.height {
                            self.blend_pixel_unchecked(ux, py, color, 1.0);
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_stroke_clipped(
        &mut self,
        stroke: &Stroke,
        clip: DirtyRect,
        doc_clip: Aabb2D,
        dpi: f32,
        tier: QualityTier,
        pressure_params: (f32, f32, f32),
        xform: ZoomXform,
    ) {
        if stroke.points.is_empty()
            || !stroke.base_width_dip.is_finite()
            || !stroke.opacity.is_finite()
            || !dpi.is_finite()
            || dpi <= 0.0
        {
            return;
        }
        let mut color = stroke.color;
        if stroke.opacity < 0.999 {
            color.a = ((f32::from(color.a) * stroke.opacity.clamp(0.0, 1.0)).round()) as u8;
        }
        if color.a == 0 {
            return;
        }

        let max_pad_px = (clamp_stroke_width_dip(stroke.base_width_dip)
            * 0.5
            * 1.25
            * dpi
            * xform.scale
            * if stroke.tool == ToolKind::Laser {
                2.0
            } else {
                1.0
            })
            + 4.0;
        let (pad_nx, pad_ny) = xform.pad_px_to_doc_norm(max_pad_px);

        if stroke.bounds.is_valid()
            && !aabb_intersects_padded(stroke.bounds, doc_clip, pad_nx, pad_ny)
        {
            return;
        }

        let aa = !matches!(tier, QualityTier::Q0LowLatency);

        if stroke.points.len() == 1 {
            let p = &stroke.points[0];
            if !p.x.is_finite() || !p.y.is_finite() || !p.pressure.is_finite() {
                return;
            }
            let (px, py) = xform.map_norm_to_px(p.x, p.y);
            let r = if stroke.tool == ToolKind::Highlighter {
                (clamp_stroke_width_dip(stroke.base_width_dip) * 0.5 * dpi * xform.scale).max(1.0)
            } else {
                (pressure_radius_dip_with(
                    clamp_stroke_width_dip(stroke.base_width_dip),
                    p,
                    pressure_params.0,
                    pressure_params.1,
                    pressure_params.2,
                ) * dpi
                    * xform.scale)
                    .max(1.0)
            };
            if !px.is_finite() || !py.is_finite() || !r.is_finite() {
                return;
            }
            if stroke.tool == ToolKind::Laser
                && matches!(tier, QualityTier::Q3Ultra | QualityTier::Q2High)
            {
                let halo = ColorRgba::new(255, 160, 180, (f32::from(color.a) * 0.35) as u8);
                self.draw_capsule_clipped(px, py, px, py, r * 1.9, halo, clip, false);
            }
            let dot_color = if stroke.rainbow {
                rainbow_color_at_arc(stroke.rainbow_seed_deg, 0.0, color.a)
            } else {
                color
            };
            self.draw_capsule_clipped(px, py, px, py, r, dot_color, clip, aa);
            return;
        }

        let draw_laser_halo = stroke.tool == ToolKind::Laser
            && matches!(tier, QualityTier::Q3Ultra | QualityTier::Q2High);

        let is_highlighter = stroke.tool == ToolKind::Highlighter;
        let px_per_dip = (dpi * xform.scale).max(1.0);
        if !stroke.chunks.is_empty() {
            let mut halo_dist = 0.0f32;
            let mut main_dist = 0.0f32;
            let mut rainbow_arc_dip = 0.0f32;
            for chunk in &stroke.chunks {
                let start = chunk.start_idx as usize;
                let end = (chunk.end_idx as usize).min(stroke.points.len());
                if end.saturating_sub(start) < 2 {
                    continue;
                }
                let slice = &stroke.points[start..end];
                if !aabb_intersects_padded(chunk.bounds, doc_clip, pad_nx, pad_ny) {
                    if stroke.style != StrokeStyleKind::Solid || stroke.rainbow {
                        let chunk_len = polyline_arc_len_px(slice, xform);
                        if chunk_len.is_finite() {
                            if draw_laser_halo {
                                halo_dist += chunk_len;
                            }
                            if stroke.style != StrokeStyleKind::Solid {
                                main_dist += chunk_len;
                            }
                            if stroke.rainbow {
                                rainbow_arc_dip += chunk_len / px_per_dip;
                            }
                        }
                    }
                    continue;
                }
                if draw_laser_halo {
                    let halo = ColorRgba::new(255, 160, 180, (f32::from(color.a) * 0.35) as u8);
                    self.draw_polyline_slice(
                        slice,
                        stroke.base_width_dip,
                        halo,
                        1.9,
                        stroke.style,
                        clip,
                        dpi,
                        false,
                        is_highlighter,
                        pressure_params,
                        xform,
                        &mut halo_dist,
                        None,
                    );
                }
                self.draw_polyline_slice(
                    slice,
                    stroke.base_width_dip,
                    color,
                    1.0,
                    stroke.style,
                    clip,
                    dpi,
                    aa,
                    is_highlighter,
                    pressure_params,
                    xform,
                    &mut main_dist,
                    if stroke.rainbow {
                        Some((stroke.rainbow_seed_deg, &mut rainbow_arc_dip))
                    } else {
                        None
                    },
                );
            }
        } else {
            if draw_laser_halo {
                let mut halo_dist = 0.0f32;
                let halo = ColorRgba::new(255, 160, 180, (f32::from(color.a) * 0.35) as u8);
                self.draw_polyline_slice(
                    &stroke.points,
                    stroke.base_width_dip,
                    halo,
                    1.9,
                    stroke.style,
                    clip,
                    dpi,
                    false,
                    is_highlighter,
                    pressure_params,
                    xform,
                    &mut halo_dist,
                    None,
                );
            }
            let mut main_dist = 0.0f32;
            let mut rainbow_arc_dip = 0.0f32;
            self.draw_polyline_slice(
                &stroke.points,
                stroke.base_width_dip,
                color,
                1.0,
                stroke.style,
                clip,
                dpi,
                aa,
                is_highlighter,
                pressure_params,
                xform,
                &mut main_dist,
                if stroke.rainbow {
                    Some((stroke.rainbow_seed_deg, &mut rainbow_arc_dip))
                } else {
                    None
                },
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_polyline_slice(
        &mut self,
        points: &[capink_core::PointSample],
        base_width_dip: f32,
        color: ColorRgba,
        radius_mult: f32,
        style: StrokeStyleKind,
        clip: DirtyRect,
        dpi: f32,
        aa: bool,
        flat_width: bool,
        pressure_params: (f32, f32, f32),
        xform: ZoomXform,
        dist_acc: &mut f32,
        mut rainbow_state: Option<(f32, &mut f32)>,
    ) {
        if points.len() < 2 {
            return;
        }
        let clip_x0 = clip.x as f32;
        let clip_y0 = clip.y as f32;
        let clip_x1 = (clip.x + clip.width) as f32;
        let clip_y1 = (clip.y + clip.height) as f32;
        let fixed_r = if flat_width {
            (clamp_stroke_width_dip(base_width_dip) * 0.5 * dpi * xform.scale).max(1.0)
                * radius_mult
        } else {
            0.0
        };
        let is_identity = xform.is_identity();
        let is_solid = style == StrokeStyleKind::Solid;
        let p0 = &points[0];
        let mut prev_pt = if p0.x.is_finite() && p0.y.is_finite() {
            let (px, py) = if is_identity {
                (p0.x * xform.width, p0.y * xform.height)
            } else {
                xform.map_norm_to_px(p0.x, p0.y)
            };
            if px.is_finite() && py.is_finite() {
                Some((px, py))
            } else {
                None
            }
        } else {
            None
        };
        for p1 in &points[1..] {
            if !p1.x.is_finite() || !p1.y.is_finite() || !p1.pressure.is_finite() {
                prev_pt = None;
                continue;
            }
            let (x1, y1) = if is_identity {
                (p1.x * xform.width, p1.y * xform.height)
            } else {
                xform.map_norm_to_px(p1.x, p1.y)
            };
            if !x1.is_finite() || !y1.is_finite() {
                prev_pt = None;
                continue;
            }
            let Some((x0, y0)) = prev_pt else {
                prev_pt = Some((x1, y1));
                continue;
            };
            prev_pt = Some((x1, y1));
            let r = if flat_width {
                fixed_r
            } else {
                (pressure_radius_dip_with(
                    clamp_stroke_width_dip(base_width_dip),
                    p1,
                    pressure_params.0,
                    pressure_params.1,
                    pressure_params.2,
                ) * dpi
                    * xform.scale)
                    .max(1.0)
                    * radius_mult
            };
            if !r.is_finite() {
                continue;
            }
            let seg_len_px = if rainbow_state.is_some() {
                let dx = x1 - x0;
                let dy = y1 - y0;
                let l = (dx * dx + dy * dy).sqrt();
                if l.is_finite() { l } else { 0.0 }
            } else {
                0.0
            };
            let seg_col = if let Some((seed, ref mut arc_dip)) = rainbow_state {
                let px_per_dip = (dpi * xform.scale).max(1.0);
                **arc_dip += seg_len_px / px_per_dip;
                rainbow_color_at_arc(seed, **arc_dip, color.a)
            } else {
                color
            };
            let pad = r + 1.5;
            if x0.max(x1) + pad < clip_x0
                || x0.min(x1) - pad > clip_x1
                || y0.max(y1) + pad < clip_y0
                || y0.min(y1) - pad > clip_y1
            {
                if !is_solid {
                    let dx = x1 - x0;
                    let dy = y1 - y0;
                    let seg_len = (dx * dx + dy * dy).sqrt();
                    if seg_len.is_finite() {
                        let next_acc = *dist_acc + seg_len;
                        if next_acc.is_finite() {
                            *dist_acc = next_acc;
                        }
                    }
                }
                continue;
            }
            if is_solid {
                self.draw_capsule_clipped(x0, y0, x1, y1, r, seg_col, clip, aa);
            } else {
                self.draw_styled_segment_clipped(
                    x0, y0, x1, y1, r, seg_col, style, dist_acc, clip, aa,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_styled_segment_clipped(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        r: f32,
        color: ColorRgba,
        style: StrokeStyleKind,
        dist_acc: &mut f32,
        clip: DirtyRect,
        aa: bool,
    ) {
        if !x0.is_finite()
            || !y0.is_finite()
            || !x1.is_finite()
            || !y1.is_finite()
            || !r.is_finite()
            || r < 0.0
        {
            return;
        }
        if !dist_acc.is_finite() || *dist_acc < 0.0 {
            *dist_acc = 0.0;
        }

        let clip_x0 = clip.x as f32;
        let clip_y0 = clip.y as f32;
        let clip_x1 = (clip.x + clip.width) as f32;
        let clip_y1 = (clip.y + clip.height) as f32;
        let pad = r + 1.5;
        let overlaps = x0.max(x1) + pad >= clip_x0
            && x0.min(x1) - pad <= clip_x1
            && y0.max(y1) + pad >= clip_y0
            && y0.min(y1) - pad <= clip_y1;

        match style {
            StrokeStyleKind::Solid => {
                if overlaps {
                    self.draw_capsule_clipped(x0, y0, x1, y1, r, color, clip, aa);
                }
            }
            StrokeStyleKind::Dashed => {
                let dx = x1 - x0;
                let dy = y1 - y0;
                let seg_len = (dx * dx + dy * dy).sqrt();
                if !seg_len.is_finite() || seg_len <= 1e-4 {
                    return;
                }
                if !overlaps {
                    let next_acc = *dist_acc + seg_len;
                    if next_acc.is_finite() {
                        *dist_acc = next_acc;
                    }
                    return;
                }
                let dash = (r * 6.0).max(10.0);
                let gap = (r * 4.0).max(7.0);
                let period = dash + gap;
                if !period.is_finite() || period <= 0.0 {
                    return;
                }
                let inv_len = 1.0 / seg_len;
                let ux = dx * inv_len;
                let uy = dy * inv_len;
                let mut s = 0.0f32;
                let mut steps = 0usize;
                while s < seg_len && steps < MAX_DASH_STEPS {
                    steps += 1;
                    let phase = (*dist_acc + s) % period;
                    if !phase.is_finite() {
                        break;
                    }
                    let next_s = if phase < dash {
                        let run = (dash - phase).min(seg_len - s);
                        let ax = x0 + ux * s;
                        let ay = y0 + uy * s;
                        let bx = x0 + ux * (s + run);
                        let by = y0 + uy * (s + run);
                        self.draw_capsule_clipped(ax, ay, bx, by, r, color, clip, aa);
                        s + run
                    } else {
                        let skip = (period - phase).min(seg_len - s);
                        s + skip.max(1e-3)
                    };
                    if !next_s.is_finite() || next_s <= s {
                        break;
                    }
                    s = next_s;
                }
                let next_acc = *dist_acc + seg_len;
                if next_acc.is_finite() {
                    *dist_acc = next_acc;
                }
            }
            StrokeStyleKind::Dotted => {
                let dx = x1 - x0;
                let dy = y1 - y0;
                let seg_len = (dx * dx + dy * dy).sqrt();
                let step = (r * 3.4).max(5.0);
                if !seg_len.is_finite() || !step.is_finite() || step <= 0.0 {
                    return;
                }
                if seg_len <= 1e-4 {
                    if overlaps && *dist_acc == 0.0 {
                        self.draw_capsule_clipped(x0, y0, x0, y0, r, color, clip, aa);
                    }
                    return;
                }
                if !overlaps {
                    let next_acc = *dist_acc + seg_len;
                    if next_acc.is_finite() {
                        *dist_acc = next_acc;
                    }
                    return;
                }
                let inv_len = 1.0 / seg_len;
                let ux = dx * inv_len;
                let uy = dy * inv_len;
                let first_f = if *dist_acc == 0.0 {
                    0.0
                } else {
                    ((*dist_acc + 1e-4) / step).ceil()
                };
                let last_f = ((*dist_acc + seg_len) / step).floor();
                if first_f.is_finite() && last_f.is_finite() {
                    let first_k = first_f.clamp(0.0, (i64::MAX / 2) as f32) as i64;
                    let last_k = last_f.clamp(0.0, (i64::MAX / 2) as f32) as i64;
                    for (steps, k) in (first_k..=last_k).enumerate() {
                        if steps >= MAX_DASH_STEPS {
                            break;
                        }
                        let d = (k as f32) * step - *dist_acc;
                        if !d.is_finite() {
                            break;
                        }
                        if d >= 0.0 && d <= seg_len {
                            let px = x0 + ux * d;
                            let py = y0 + uy * d;
                            self.draw_capsule_clipped(px, py, px, py, r, color, clip, aa);
                        }
                    }
                }
                let next_acc = *dist_acc + seg_len;
                if next_acc.is_finite() {
                    *dist_acc = next_acc;
                }
            }
        }
    }

    fn draw_shape_clipped(
        &mut self,
        shape: &ShapeItem,
        frozen: Option<&FrozenFrame>,
        clip: DirtyRect,
        doc_clip: Aabb2D,
        dpi: f32,
        xform: ZoomXform,
    ) {
        if shape.color.a == 0
            || !shape.opacity.is_finite()
            || shape.opacity <= 0.01
            || !shape.start.0.is_finite()
            || !shape.start.1.is_finite()
            || !shape.end.0.is_finite()
            || !shape.end.1.is_finite()
            || !shape.width_dip.is_finite()
            || !dpi.is_finite()
            || dpi <= 0.0
        {
            return;
        }
        let op = shape.opacity.clamp(0.0, 1.0);
        let eff_col = ColorRgba {
            a: ((f32::from(shape.color.a) * op).round()).clamp(0.0, 255.0) as u8,
            ..shape.color
        };
        if eff_col.a == 0 {
            return;
        }
        let width_dip = clamp_stroke_width_dip(shape.width_dip);
        let bounds = if shape.bounds.is_valid() {
            shape.bounds
        } else {
            Aabb2D::from_points(shape.start.0, shape.start.1, shape.end.0, shape.end.1)
        };
        let arrow_pad = if shape.kind == ShapeKind::Arrow {
            (width_dip * ARROW_HEAD_RATIO * dpi).max(12.0) * xform.scale
        } else {
            0.0
        };
        let pad_px = (width_dip * 0.5 * dpi * xform.scale) + arrow_pad + 4.0;
        let (pad_nx, pad_ny) = xform.pad_px_to_doc_norm(pad_px);
        if !aabb_intersects_padded(bounds, doc_clip, pad_nx, pad_ny) {
            return;
        }

        let (x0, y0) = xform.map_norm_to_px(shape.start.0, shape.start.1);
        let (x1, y1) = xform.map_norm_to_px(shape.end.0, shape.end.1);
        let r = (width_dip * 0.5 * dpi * xform.scale).max(1.2);
        if !x0.is_finite()
            || !y0.is_finite()
            || !x1.is_finite()
            || !y1.is_finite()
            || !r.is_finite()
        {
            return;
        }
        let mut dist_acc = 0.0f32;

        match shape.kind {
            ShapeKind::Line => {
                self.draw_styled_segment_clipped(
                    x0,
                    y0,
                    x1,
                    y1,
                    r,
                    eff_col,
                    shape.style,
                    &mut dist_acc,
                    clip,
                    true,
                );
            }
            ShapeKind::Arrow => {
                self.draw_styled_segment_clipped(
                    x0,
                    y0,
                    x1,
                    y1,
                    r,
                    eff_col,
                    shape.style,
                    &mut dist_acc,
                    clip,
                    true,
                );
                let head = (width_dip * ARROW_HEAD_RATIO * dpi).max(12.0) * xform.scale;
                let Some([a, b]) = arrowhead_legs((x1, y1), x1 - x0, y1 - y0, head) else {
                    return;
                };
                self.draw_capsule_clipped(x1, y1, a.0, a.1, r, eff_col, clip, true);
                self.draw_capsule_clipped(x1, y1, b.0, b.1, r, eff_col, clip, true);
            }
            ShapeKind::Rect => {
                let left = x0.min(x1);
                let right = x0.max(x1);
                let top = y0.min(y1);
                let bottom = y0.max(y1);
                let corner_r = 4.0 * dpi * xform.scale;
                if shape.filled {
                    self.fill_rounded_rect_clipped(
                        left, top, right, bottom, corner_r, eff_col, clip,
                    );
                } else if shape.style == StrokeStyleKind::Solid {
                    self.stroke_rounded_rect_clipped(
                        left,
                        top,
                        right,
                        bottom,
                        corner_r,
                        r * 2.0,
                        eff_col,
                        clip,
                    );
                } else {
                    self.draw_styled_segment_clipped(
                        left,
                        top,
                        right,
                        top,
                        r,
                        eff_col,
                        shape.style,
                        &mut dist_acc,
                        clip,
                        true,
                    );
                    self.draw_styled_segment_clipped(
                        right,
                        top,
                        right,
                        bottom,
                        r,
                        eff_col,
                        shape.style,
                        &mut dist_acc,
                        clip,
                        true,
                    );
                    self.draw_styled_segment_clipped(
                        right,
                        bottom,
                        left,
                        bottom,
                        r,
                        eff_col,
                        shape.style,
                        &mut dist_acc,
                        clip,
                        true,
                    );
                    self.draw_styled_segment_clipped(
                        left,
                        bottom,
                        left,
                        top,
                        r,
                        eff_col,
                        shape.style,
                        &mut dist_acc,
                        clip,
                        true,
                    );
                }
            }
            ShapeKind::Ellipse => {
                let cx = (x0 + x1) * 0.5;
                let cy = (y0 + y1) * 0.5;
                let rx = (x1 - x0).abs() * 0.5;
                let ry = (y1 - y0).abs() * 0.5;
                if shape.filled {
                    self.fill_ellipse_clipped(cx, cy, rx, ry, eff_col, clip);
                } else {
                    let steps = 48usize;
                    for i in 0..steps {
                        let a0 = (i as f32) * std::f32::consts::TAU / (steps as f32);
                        let a1 = ((i + 1) as f32) * std::f32::consts::TAU / (steps as f32);
                        self.draw_styled_segment_clipped(
                            cx + a0.cos() * rx,
                            cy + a0.sin() * ry,
                            cx + a1.cos() * rx,
                            cy + a1.sin() * ry,
                            r,
                            eff_col,
                            shape.style,
                            &mut dist_acc,
                            clip,
                            true,
                        );
                    }
                }
            }
            ShapeKind::Redact => {
                let left = x0.min(x1);
                let right = x0.max(x1);
                let top = y0.min(y1);
                let bottom = y0.max(y1);
                self.draw_redact_mosaic_clipped(
                    left, top, right, bottom, width_dip, eff_col.a, frozen, clip, dpi, xform,
                );
            }
        }
    }

    #[cold]
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    fn draw_redact_mosaic_clipped(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        block_dip: f32,
        opacity_alpha: u8,
        frozen: Option<&FrozenFrame>,
        clip: DirtyRect,
        dpi: f32,
        xform: ZoomXform,
    ) {
        if !left.is_finite() || !top.is_finite() || !right.is_finite() || !bottom.is_finite() {
            return;
        }
        let min_x = left.floor().max(clip.x as f32) as i32;
        let min_y = top.floor().max(clip.y as f32) as i32;
        let max_x = right
            .ceil()
            .min((clip.x + clip.width).saturating_sub(1) as f32) as i32;
        let max_y = bottom
            .ceil()
            .min((clip.y + clip.height).saturating_sub(1) as f32) as i32;
        if min_x > max_x || min_y > max_y {
            return;
        }
        let rw = (right - left).max(1.0);
        let rh = (bottom - top).max(1.0);
        let base_block = if block_dip.is_finite() && block_dip >= 6.0 {
            block_dip.clamp(6.0, 48.0)
        } else {
            12.0
        };
        let block = (base_block * dpi * xform.scale)
            .round()
            .max(6.0)
            .max(rw / 64.0)
            .max(rh / 64.0) as i32;
        let valid_frozen = frozen.filter(|f| {
            f.width > 0
                && f.height > 0
                && (f.width as usize)
                    .checked_mul(f.height as usize)
                    .and_then(|n| n.checked_mul(4))
                    .is_some_and(|n| f.rgba.len() >= n)
        });
        let sw_f = self.surface.width().max(1) as f32;
        let sh_f = self.surface.height().max(1) as f32;

        let grid_y0 = (min_y / block) * block;
        let grid_x0 = (min_x / block) * block;
        let mut by = grid_y0;
        while by <= max_y {
            let cy0 = by.max(min_y);
            let cy1 = (by + block).min(max_y + 1);
            if cy0 < cy1 {
                let sample_y_px = (by + block / 2) as f32 + 0.5;
                let mut bx = grid_x0;
                while bx <= max_x {
                    let cx0 = bx.max(min_x);
                    let cx1 = (bx + block).min(max_x + 1);
                    if cx0 < cx1 {
                        let col = if let Some(frame) = valid_frozen {
                            let sample_x_px = (bx + block / 2) as f32 + 0.5;
                            let (dx_n, dy_n) =
                                xform.screen_px_to_doc_norm(sample_x_px, sample_y_px);
                            let sx = ((dx_n.clamp(0.0, 1.0) * (frame.width as f32 - 1.0)).round()
                                as i32)
                                .clamp(0, frame.width as i32 - 1)
                                as usize;
                            let sy = ((dy_n.clamp(0.0, 1.0) * (frame.height as f32 - 1.0)).round()
                                as i32)
                                .clamp(0, frame.height as i32 - 1)
                                as usize;
                            let off = (sy * frame.width as usize + sx) * 4;
                            ColorRgba::new(
                                frame.rgba[off],
                                frame.rgba[off + 1],
                                frame.rgba[off + 2],
                                opacity_alpha,
                            )
                        } else {
                            let checker = ((bx.div_euclid(block)) + (by.div_euclid(block))) & 1;
                            if checker == 0 {
                                ColorRgba::new(0x1E, 0x29, 0x3B, opacity_alpha)
                            } else {
                                ColorRgba::new(0x33, 0x41, 0x55, opacity_alpha)
                            }
                        };
                        for py in cy0..cy1 {
                            self.surface
                                .with_row_mut(py as u32, cx0 as u32, cx1 as u32, |row| {
                                    blend_span_uniform(row, col)
                                });
                        }
                    }
                    bx += block;
                }
            }
            by += block;
        }
        // Crisp border when screen ratio is valid
        let _ = (sw_f, sh_f);
        let border = ColorRgba::new(0x0F, 0x17, 0x2A, opacity_alpha);
        let mut d = 0.0f32;
        self.draw_styled_segment_clipped(
            left,
            top,
            right,
            top,
            1.2,
            border,
            StrokeStyleKind::Solid,
            &mut d,
            clip,
            false,
        );
        self.draw_styled_segment_clipped(
            right,
            top,
            right,
            bottom,
            1.2,
            border,
            StrokeStyleKind::Solid,
            &mut d,
            clip,
            false,
        );
        self.draw_styled_segment_clipped(
            right,
            bottom,
            left,
            bottom,
            1.2,
            border,
            StrokeStyleKind::Solid,
            &mut d,
            clip,
            false,
        );
        self.draw_styled_segment_clipped(
            left,
            bottom,
            left,
            top,
            1.2,
            border,
            StrokeStyleKind::Solid,
            &mut d,
            clip,
            false,
        );
    }

    fn draw_loupe_clipped(
        &mut self,
        engine: &CapInkEngine,
        clip: DirtyRect,
        dpi: f32,
        xform: ZoomXform,
    ) {
        let w = self.surface.width().max(1) as f32;
        let h = self.surface.height().max(1) as f32;
        let cx = engine.loupe_pos.0.clamp(0.0, 1.0) * w;
        let cy = engine.loupe_pos.1.clamp(0.0, 1.0) * h;
        let radius = (engine.loupe_radius_dip * dpi.max(1.0)).clamp(36.0, 260.0);
        let min_x = (cx - radius - 3.0).floor().max(clip.x as f32) as i32;
        let min_y = (cy - radius - 3.0).floor().max(clip.y as f32) as i32;
        let max_x = (cx + radius + 3.0)
            .ceil()
            .min((clip.x + clip.width).saturating_sub(1) as f32) as i32;
        let max_y = (cy + radius + 3.0)
            .ceil()
            .min((clip.y + clip.height).saturating_sub(1) as f32) as i32;
        if min_x > max_x || min_y > max_y {
            return;
        }
        let loupe_zoom = engine.loupe_scale.clamp(1.5, 6.0);
        let r_inner_sq = radius * radius;
        let r_outer = radius + 2.5;
        let r_outer_sq = r_outer * r_outer;
        let rim = ColorRgba::new(0x4F, 0x7C, 0xFF, 0xFF);
        let lens_tint = ColorRgba::new(0x16, 0x1E, 0x2E, 0xEB);
        let valid_frozen = engine.frozen_frame.as_ref().filter(|f| {
            f.width > 0
                && f.height > 0
                && (f.width as usize)
                    .checked_mul(f.height as usize)
                    .and_then(|n| n.checked_mul(4))
                    .is_some_and(|n| f.rgba.len() >= n)
        });

        for py in min_y..=max_y {
            let py_c = py as f32 + 0.5;
            let dy = py_c - cy;
            let dy_sq = dy * dy;
            if dy_sq > r_outer_sq {
                continue;
            }
            let src_screen_y = cy + dy / loupe_zoom;
            let (_, doc_y) = xform.screen_px_to_doc_norm(cx, src_screen_y);
            self.surface
                .with_row_mut(py as u32, min_x as u32, (max_x + 1) as u32, |row| {
                    for (k, slot) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let px = min_x + k as i32;
                        let px_c = px as f32 + 0.5;
                        let dx = px_c - cx;
                        let d2 = dx * dx + dy_sq;
                        if d2 <= r_inner_sq {
                            if let Some(frame) = valid_frozen {
                                let src_screen_x = cx + dx / loupe_zoom;
                                let (doc_x, _) =
                                    xform.screen_px_to_doc_norm(src_screen_x, src_screen_y);
                                let fx = ((doc_x.clamp(0.0, 1.0) * (frame.width as f32 - 1.0))
                                    .round() as i32)
                                    .clamp(0, frame.width as i32 - 1)
                                    as usize;
                                let fy = ((doc_y.clamp(0.0, 1.0) * (frame.height as f32 - 1.0))
                                    .round() as i32)
                                    .clamp(0, frame.height as i32 - 1)
                                    as usize;
                                let off = (fy * frame.width as usize + fx) * 4;
                                slot.copy_from_slice(&[
                                    frame.rgba[off],
                                    frame.rgba[off + 1],
                                    frame.rgba[off + 2],
                                    255,
                                ]);
                            } else {
                                blend_over_rgba_bytes(slot, 0, lens_tint, 1.0);
                            }
                            if (dx.abs() < 1.0 && dy.abs() < 8.0 * dpi)
                                || (dy.abs() < 1.0 && dx.abs() < 8.0 * dpi)
                            {
                                blend_over_rgba_bytes(
                                    slot,
                                    0,
                                    ColorRgba::new(0x93, 0xB4, 0xFF, 220),
                                    1.0,
                                );
                            }
                        } else if d2 <= r_outer_sq {
                            blend_over_rgba_bytes(slot, 0, rim, 1.0);
                        }
                    }
                });
        }
    }

    #[cold]
    #[inline(never)]
    fn draw_click_ripples_clipped(&mut self, engine: &CapInkEngine, clip: DirtyRect, dpi: f32) {
        let now_us = engine.last_seen_us();
        let sw = self.surface.width().max(1) as f32;
        let sh = self.surface.height().max(1) as f32;
        let dpi_s = dpi.max(1.0);
        for r in engine.active_click_ripples(now_us) {
            let t = (now_us.saturating_sub(r.started_us) as f32 / r.duration_us.max(1) as f32)
                .clamp(0.0, 1.0);
            let rad = (8.0 + 30.0 * t) * dpi_s;
            let ring_w = (2.4 * dpi_s).max(1.5);
            let alpha = ((1.0 - t) * 230.0).round().clamp(0.0, 255.0) as u8;
            if alpha == 0 {
                continue;
            }
            let cx = r.x * sw;
            let cy = r.y * sh;
            let outer = rad + ring_w * 0.5;
            let inner = (rad - ring_w * 0.5).max(0.0);
            let min_x = (cx - outer - 1.0).floor().max(clip.x as f32) as i32;
            let min_y = (cy - outer - 1.0).floor().max(clip.y as f32) as i32;
            let max_x = (cx + outer + 1.0)
                .ceil()
                .min((clip.x + clip.width).saturating_sub(1) as f32) as i32;
            let max_y = (cy + outer + 1.0)
                .ceil()
                .min((clip.y + clip.height).saturating_sub(1) as f32)
                as i32;
            if min_x > max_x || min_y > max_y {
                continue;
            }
            let col = ColorRgba::new(r.color.r, r.color.g, r.color.b, alpha);
            let outer_sq = (outer + 0.5) * (outer + 0.5);
            let inner_sq = (inner - 0.5).max(0.0) * (inner - 0.5).max(0.0);
            for py in min_y..=max_y {
                let dy = (py as f32 + 0.5) - cy;
                let dy_sq = dy * dy;
                self.surface
                    .with_row_mut(py as u32, min_x as u32, (max_x + 1) as u32, |row| {
                        for (k, slot) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                            let dx = (min_x + k as i32) as f32 + 0.5 - cx;
                            let d2 = dx * dx + dy_sq;
                            if d2 <= outer_sq && d2 >= inner_sq {
                                blend_over_rgba_bytes(slot, 0, col, 1.0);
                            }
                        }
                    });
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn draw_timer_hud_clipped(&mut self, engine: &CapInkEngine, clip: DirtyRect, dpi: f32) {
        let aabb = engine.timer_hud_aabb();
        let sw = self.surface.width().max(1) as f32;
        let sh = self.surface.height().max(1) as f32;
        let left = aabb.min_x * sw;
        let right = aabb.max_x * sw;
        let top = aabb.min_y * sh;
        let bottom = aabb.max_y * sh;
        if right < clip.x as f32
            || left > (clip.x + clip.width) as f32
            || bottom < clip.y as f32
            || top > (clip.y + clip.height) as f32
        {
            return;
        }
        let secs = engine.timer.remaining_ms.div_ceil(1_000);
        let mins = (secs / 60).min(99) as u8;
        let rem_s = (secs % 60) as u8;
        let buf = [
            b'0' + (mins / 10),
            b'0' + (mins % 10),
            b':',
            b'0' + (rem_s / 10),
            b'0' + (rem_s % 10),
        ];
        let text = core::str::from_utf8(&buf).unwrap_or("00:00");
        let accent = if secs == 0 {
            ColorRgba::LASER_CRIMSON
        } else if secs < 60 {
            ColorRgba::AMBER
        } else {
            ColorRgba::BLUE_ACCENT
        };
        let bg = ColorRgba::new(0x0F, 0x17, 0x2A, 0xEA);
        self.fill_rect_clipped(left, top, right, bottom, bg, clip);
        let bar_h = (4.0 * dpi.max(1.0)).max(3.0);
        let total_ms = (engine.timer.duration_secs.max(1) as f32) * 1_000.0;
        let frac = (engine.timer.remaining_ms as f32 / total_ms).clamp(0.0, 1.0);
        let prog_r = left + (right - left) * frac;
        self.fill_rect_clipped(left, bottom - bar_h, prog_r, bottom, accent, clip);

        let scale = (2.5 * dpi.max(1.0)).round().clamp(2.0, 12.0) as i32;
        let text_w = 5 * scale * 6 - scale;
        let text_h = 7 * scale;
        let tx = ((left + right) * 0.5 - (text_w as f32) * 0.5).round() as i32;
        let ty = ((top + bottom - bar_h) * 0.5 - (text_h as f32) * 0.5).round() as i32;
        self.draw_string_5x7(text, tx, ty, scale, ColorRgba::CHALK_WHITE, clip);
    }

    #[cold]
    #[inline(never)]
    fn draw_action_hud_clipped(&mut self, label: &str, clip: DirtyRect, dpi: f32) {
        let sw = self.surface.width().max(1) as f32;
        let sh = self.surface.height().max(1) as f32;
        let left = 0.34 * sw;
        let right = 0.66 * sw;
        let top = 0.85 * sh;
        let bottom = 0.94 * sh;
        if right < clip.x as f32
            || left > (clip.x + clip.width) as f32
            || bottom < clip.y as f32
            || top > (clip.y + clip.height) as f32
        {
            return;
        }
        let bg = ColorRgba::new(0x0B, 0x11, 0x20, 0xEA);
        self.fill_rect_clipped(left, top, right, bottom, bg, clip);
        let accent = ColorRgba::BLUE_ACCENT;
        self.fill_rect_clipped(left, top, left + (4.0 * dpi.max(1.0)), bottom, accent, clip);
        let scale = (1.8 * dpi.max(1.0)).round().clamp(1.0, 8.0) as i32;
        let char_count = label.chars().count().min(32) as i32;
        let text_w = (char_count * scale * 6 - scale).max(0);
        let text_h = 7 * scale;
        let tx = ((left + right) * 0.5 - (text_w as f32) * 0.5)
            .max(left + 10.0)
            .round() as i32;
        let ty = ((top + bottom) * 0.5 - (text_h as f32) * 0.5).round() as i32;
        self.draw_string_5x7(label, tx, ty, scale, ColorRgba::CHALK_WHITE, clip);
    }

    #[inline(never)]
    fn draw_cursor_halo_clipped(&mut self, engine: &CapInkEngine, clip: DirtyRect, dpi: f32) {
        let Some((nx, ny)) = engine.cursor_highlight_pos else {
            return;
        };
        if !nx.is_finite() || !ny.is_finite() {
            return;
        }
        let scale = dpi.max(1.0);
        let cx = nx.clamp(0.0, 1.0) * (self.surface.width().max(1) as f32);
        let cy = ny.clamp(0.0, 1.0) * (self.surface.height().max(1) as f32);
        let radius = engine.cursor_highlight.radius_dip.clamp(12.0, 96.0) * scale;
        let ring_w = (engine.cursor_highlight.ring_width_dip.clamp(1.0, 6.0) * scale).max(1.5);
        let ring_half = ring_w * 0.5;
        let outer = radius + ring_half;
        let min_x = (cx - outer - 1.5).floor().max(clip.x as f32) as i32;
        let max_x = (cx + outer + 1.5)
            .ceil()
            .min((clip.x + clip.width).saturating_sub(1) as f32) as i32;
        let min_y = (cy - outer - 1.5).floor().max(clip.y as f32) as i32;
        let max_y = (cy + outer + 1.5)
            .ceil()
            .min((clip.y + clip.height).saturating_sub(1) as f32) as i32;
        if min_x > max_x || min_y > max_y {
            return;
        }
        let col = engine.cursor_highlight.color;
        let fill_alpha = (engine.cursor_highlight.fill_opacity.clamp(0.0, 0.6) * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8;
        let fill_col = ColorRgba::new(col.r, col.g, col.b, fill_alpha);
        let ring_col = ColorRgba::new(col.r, col.g, col.b, 236);
        let contrast = contrast_text_color(col);
        let hair_col = ColorRgba::new(contrast.r, contrast.g, contrast.b, 128);
        let squircle = engine.cursor_highlight.shape == CursorHighlightShape::Squircle;
        let corner_r = (radius * 0.42).max(4.0);
        let dashed = engine.cursor_highlight.dashed;
        let inner_hair_r = -(ring_w * 0.65);

        for py in min_y..=max_y {
            let py_c = py as f32 + 0.5;
            let dy = py_c - cy;
            self.surface
                .with_row_mut(py as u32, min_x as u32, (max_x + 1) as u32, |row| {
                    for (k, slot) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let px_c = (min_x + k as i32) as f32 + 0.5;
                        let dx = px_c - cx;
                        let dist = if squircle {
                            rounded_rect_sdf(dx, dy, 0.0, 0.0, radius, radius, corner_r)
                        } else {
                            (dx * dx + dy * dy).sqrt() - radius
                        };
                        if dist > ring_half + 0.5 {
                            continue;
                        }
                        if fill_alpha > 0 && dist < 0.0 {
                            let cov = (-dist).clamp(0.0, 1.0);
                            if cov > 0.01 {
                                blend_over_rgba_bytes(slot, 0, fill_col, cov);
                            }
                        }
                        let dash_on = if dashed {
                            let theta = dy.atan2(dx) + std::f32::consts::PI;
                            let phase = (theta / (std::f32::consts::TAU / 12.0)).rem_euclid(1.0);
                            phase < 0.62
                        } else {
                            true
                        };
                        if dash_on {
                            let ring_cov = ((ring_half + 0.5) - dist.abs()).clamp(0.0, 1.0);
                            if ring_cov > 0.01 {
                                blend_over_rgba_bytes(slot, 0, ring_col, ring_cov);
                            }
                            let hair_cov = (1.0 - (dist - inner_hair_r).abs()).clamp(0.0, 1.0);
                            if hair_cov > 0.01 {
                                blend_over_rgba_bytes(slot, 0, hair_col, hair_cov);
                            }
                        }
                    }
                });
        }
    }

    #[cold]
    #[inline(never)]
    fn draw_keycast_hud_clipped(&mut self, engine: &CapInkEngine, clip: DirtyRect, dpi: f32) {
        let now_us = engine.last_seen_us();
        let max_vis = usize::from(engine.keycast_config.max_visible.clamp(1, 5));
        let mut active: [Option<&KeyCapEntry>; 5] = [None; 5];
        let mut count = 0usize;
        for entry in engine.active_keycaps(now_us) {
            if count < max_vis {
                active[count] = Some(entry);
                count += 1;
            }
        }
        if count == 0 {
            return;
        }
        let pal = keycast_palette(engine.keycast_config.style);
        let sc = engine.keycast_config.scale_factor();
        let base_opacity = engine.keycast_config.opacity_factor();
        let d = dpi.max(1.0) * sc;
        let sw = self.surface.width().max(1) as f32;
        let sh = self.surface.height().max(1) as f32;
        let gscale = (1.6 * d).round().clamp(1.0, 6.0) as i32;
        let char_adv = gscale * 6;
        let row_h = ((pal.row_height_base - 2.0).max(26.0) * d).round();
        let row_gap = (6.0 * d).round();
        let margin_x = (24.0 * dpi.max(1.0)).round();
        let bottom_margin = match engine.keycast_config.position {
            KeyCastPosition::BottomCenter => (52.0 * dpi.max(1.0)).round(),
            _ => (24.0 * dpi.max(1.0)).round(),
        };
        let top_margin = (24.0 * dpi.max(1.0)).round();
        let chip_gap = if pal.inline_plus_sep {
            12.0 * d
        } else {
            5.0 * d
        };
        let accent_extra = if pal.accent_bar.is_some() {
            7.0 * d
        } else {
            0.0
        };

        for (idx, maybe_entry) in active.iter().take(count).enumerate() {
            let Some(entry) = maybe_entry else {
                continue;
            };
            let rem_us = entry.expires_at_us.saturating_sub(now_us);
            let fade = ((rem_us as f32 / 350_000.0).clamp(0.0, 1.0)) * base_opacity;
            if fade <= 0.01 {
                continue;
            }
            let enter_offset_y = if engine.reduced_motion {
                0.0
            } else {
                let age_t =
                    (now_us.saturating_sub(entry.started_us) as f32 / 120_000.0).clamp(0.0, 1.0);
                let ease = 1.0 - age_t;
                (ease * ease * 5.0 * d).round()
            };
            let mut content_w = 0.0f32;
            let mut chip_count = 0usize;
            for tok in entry.keys.split('+').filter(|t| !t.trim().is_empty()) {
                let clean = format_keycast_token_ascii(tok, engine.keycast_config.compact_symbols);
                let n = clean.chars().count().min(16) as i32;
                let cw = ((n * char_adv) as f32 + 14.0 * d).max(24.0 * d);
                if chip_count > 0 {
                    content_w += chip_gap;
                }
                content_w += cw;
                chip_count += 1;
            }
            if chip_count == 0 {
                continue;
            }
            let label_chars = if engine.keycast_config.show_action_label {
                entry.label.chars().count().min(28) as i32
            } else {
                0
            };
            if label_chars > 0 {
                content_w += 10.0 * d + (label_chars * char_adv) as f32;
            }
            let repeat_meta = if entry.repeat_count > 1 {
                let mut buf = *b"x000";
                let v = entry.repeat_count.min(999);
                let len = if v >= 100 {
                    buf[1] = b'0' + ((v / 100) as u8);
                    buf[2] = b'0' + (((v / 10) % 10) as u8);
                    buf[3] = b'0' + ((v % 10) as u8);
                    4usize
                } else if v >= 10 {
                    buf[1] = b'0' + ((v / 10) as u8);
                    buf[2] = b'0' + ((v % 10) as u8);
                    3usize
                } else {
                    buf[1] = b'0' + (v as u8);
                    2usize
                };
                let rep_w = (len as f32 * char_adv as f32) + 10.0 * d;
                content_w += 8.0 * d + rep_w;
                Some((buf, len, rep_w))
            } else {
                None
            };
            let pill_w = keycast_pill_width(content_w, d, accent_extra, sw, margin_x);
            let rev_slot = (count - 1 - idx) as f32;
            let top = match engine.keycast_config.position {
                KeyCastPosition::TopCenter
                | KeyCastPosition::TopLeft
                | KeyCastPosition::TopRight => {
                    top_margin + (idx as f32) * (row_h + row_gap) + enter_offset_y
                }
                KeyCastPosition::BottomCenter
                | KeyCastPosition::BottomLeft
                | KeyCastPosition::BottomRight => {
                    sh - bottom_margin - row_h - rev_slot * (row_h + row_gap) + enter_offset_y
                }
            };
            let left = match engine.keycast_config.position {
                KeyCastPosition::BottomCenter | KeyCastPosition::TopCenter => {
                    ((sw - pill_w) * 0.5).max(margin_x)
                }
                KeyCastPosition::BottomLeft | KeyCastPosition::TopLeft => margin_x,
                KeyCastPosition::BottomRight | KeyCastPosition::TopRight => {
                    (sw - margin_x - pill_w).max(margin_x)
                }
            };
            let right = left + pill_w;
            let bottom = top + row_h;
            if right < clip.x as f32 - 6.0 * d
                || left > (clip.x + clip.width) as f32 + 6.0 * d
                || bottom < clip.y as f32 - 6.0 * d
                || top > (clip.y + clip.height) as f32 + 6.0 * d
            {
                continue;
            }
            let with_fade = |c: ColorRgba| {
                ColorRgba::new(
                    c.r,
                    c.g,
                    c.b,
                    ((f32::from(c.a) * fade).round()).clamp(0.0, 255.0) as u8,
                )
            };
            let outer_r = pal.outer_radius * d;
            self.fill_rounded_rect_clipped(
                left,
                top,
                right,
                bottom,
                outer_r,
                with_fade(pal.outer_bg),
                clip,
            );
            let border_c = with_fade(pal.outer_border);
            let bw = pal.outer_border_width.max(1.0);
            self.stroke_rounded_rect_clipped(left, top, right, bottom, outer_r, bw, border_c, clip);
            if let Some(ac) = pal.accent_bar {
                self.fill_rounded_rect_clipped(
                    left + 5.0 * d,
                    top + 5.0 * d,
                    left + 5.0 * d + (3.2 * d).max(2.0),
                    bottom - 5.0 * d,
                    1.6 * d,
                    with_fade(ac),
                    clip,
                );
            }
            if pal.bubble_tail && idx + 1 == count {
                let pip_x = match engine.keycast_config.position {
                    KeyCastPosition::BottomRight | KeyCastPosition::TopRight => right - 14.0 * d,
                    _ => left + 14.0 * d,
                };
                let pip_y = match engine.keycast_config.position {
                    KeyCastPosition::TopCenter
                    | KeyCastPosition::TopLeft
                    | KeyCastPosition::TopRight => top - 3.0 * d,
                    _ => bottom + 3.0 * d,
                };
                self.draw_capsule_clipped(
                    pip_x,
                    pip_y,
                    pip_x,
                    pip_y,
                    3.2 * d,
                    border_c,
                    clip,
                    true,
                );
            }

            let mut cur_x = left + 10.0 * d + accent_extra;
            let chip_top = top + 5.0 * d - if pal.chip_lip.is_some() { 1.0 * d } else { 0.0 };
            let chip_bot = bottom - 5.0 * d - if pal.chip_lip.is_some() { 1.0 * d } else { 0.0 };
            let chip_r = pal.chip_radius * d;
            let text_y =
                (chip_top + ((chip_bot - chip_top) - (7 * gscale) as f32) * 0.5).round() as i32;
            for (chip_i, tok) in entry
                .keys
                .split('+')
                .filter(|t| !t.trim().is_empty())
                .enumerate()
            {
                let clean = format_keycast_token_ascii(tok, engine.keycast_config.compact_symbols);
                let n = clean.chars().count().min(16) as i32;
                let cw = ((n * char_adv) as f32 + 14.0 * d).max(24.0 * d);
                if chip_i > 0 && pal.inline_plus_sep {
                    let plus_x =
                        (cur_x - chip_gap * 0.5 - (5 * gscale) as f32 * 0.5).round() as i32;
                    self.draw_string_5x7(
                        "+",
                        plus_x,
                        text_y,
                        gscale,
                        with_fade(pal.label_text),
                        clip,
                    );
                }
                if let Some(lip) = pal.chip_lip {
                    self.fill_rounded_rect_clipped(
                        cur_x,
                        chip_top + 2.0 * d,
                        cur_x + cw,
                        chip_bot + 2.0 * d,
                        chip_r,
                        with_fade(lip),
                        clip,
                    );
                }
                self.fill_rounded_rect_clipped(
                    cur_x,
                    chip_top,
                    cur_x + cw,
                    chip_bot,
                    chip_r,
                    with_fade(pal.chip_bg),
                    clip,
                );
                if let Some(hi) = pal.chip_top_highlight {
                    self.fill_rect_clipped(
                        cur_x + 3.0 * d,
                        chip_top + 0.8 * d,
                        cur_x + cw - 3.0 * d,
                        chip_top + 1.8 * d,
                        with_fade(hi),
                        clip,
                    );
                }
                self.stroke_rounded_rect_clipped(
                    cur_x,
                    chip_top,
                    cur_x + cw,
                    chip_bot,
                    chip_r,
                    1.0 * dpi.max(1.0),
                    with_fade(pal.chip_border),
                    clip,
                );
                let tx =
                    (cur_x + (cw - (n * char_adv - gscale).max(0) as f32) * 0.5).round() as i32;
                self.draw_string_5x7(clean, tx, text_y, gscale, with_fade(pal.chip_text), clip);
                cur_x += cw + chip_gap;
            }
            cur_x -= chip_gap;
            if label_chars > 0 {
                cur_x += 10.0 * d;
                self.draw_string_5x7(
                    &entry.label,
                    cur_x.round() as i32,
                    text_y,
                    gscale,
                    with_fade(pal.label_text),
                    clip,
                );
                cur_x += (label_chars * char_adv) as f32;
            }
            if let Some((ref buf, len, rep_w)) = repeat_meta
                && let Ok(rep_s) = core::str::from_utf8(&buf[..len])
            {
                let rx_box = (cur_x + 8.0 * d).min(right - rep_w - 6.0 * d);
                self.fill_rounded_rect_clipped(
                    rx_box,
                    chip_top + 1.0 * d,
                    rx_box + rep_w,
                    chip_bot - 1.0 * d,
                    5.0 * d,
                    with_fade(pal.repeat_bg),
                    clip,
                );
                self.draw_string_5x7(
                    rep_s,
                    (rx_box + 5.0 * d).round() as i32,
                    text_y,
                    gscale,
                    with_fade(pal.repeat_text),
                    clip,
                );
            }
        }
    }

    #[inline(never)]
    fn fill_rect_clipped(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        color: ColorRgba,
        clip: DirtyRect,
    ) {
        if !left.is_finite() || !top.is_finite() || !right.is_finite() || !bottom.is_finite() {
            return;
        }
        let min_x = left.floor().max(clip.x as f32) as i32;
        let min_y = top.floor().max(clip.y as f32) as i32;
        let max_x = right
            .ceil()
            .min((clip.x + clip.width).saturating_sub(1) as f32) as i32;
        let max_y = bottom
            .ceil()
            .min((clip.y + clip.height).saturating_sub(1) as f32) as i32;
        if min_x > max_x || min_y > max_y {
            return;
        }
        let ux0 = min_x as u32;
        let ux1 = (max_x + 1) as u32;
        for py in min_y..=max_y {
            self.surface
                .with_row_mut(py as u32, ux0, ux1, |row| blend_span_uniform(row, color));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fill_rounded_rect_clipped(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        radius: f32,
        color: ColorRgba,
        clip: DirtyRect,
    ) {
        if !left.is_finite()
            || !top.is_finite()
            || !right.is_finite()
            || !bottom.is_finite()
            || color.a == 0
        {
            return;
        }
        let min_x = (left - 0.5).floor().max(clip.x as f32) as i32;
        let min_y = (top - 0.5).floor().max(clip.y as f32) as i32;
        let max_x = (right + 0.5)
            .ceil()
            .min((clip.x + clip.width).saturating_sub(1) as f32) as i32;
        let max_y = (bottom + 0.5)
            .ceil()
            .min((clip.y + clip.height).saturating_sub(1) as f32) as i32;
        if min_x > max_x || min_y > max_y {
            return;
        }
        let cx = (left + right) * 0.5;
        let cy = (top + bottom) * 0.5;
        let hx = ((right - left) * 0.5).max(0.5);
        let hy = ((bottom - top) * 0.5).max(0.5);
        let r = radius.clamp(0.0, hx.min(hy));
        let ux0 = min_x as u32;
        let ux1 = (max_x + 1) as u32;
        for py in min_y..=max_y {
            let py_c = py as f32 + 0.5;
            self.surface.with_row_mut(py as u32, ux0, ux1, |row| {
                for (k, slot) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let px_c = (min_x + k as i32) as f32 + 0.5;
                    let sdf = rounded_rect_sdf(px_c, py_c, cx, cy, hx, hy, r);
                    let cov = (0.5 - sdf).clamp(0.0, 1.0);
                    if cov > 0.01 {
                        blend_over_rgba_bytes(slot, 0, color, cov);
                    }
                }
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stroke_rounded_rect_clipped(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        radius: f32,
        stroke_width: f32,
        color: ColorRgba,
        clip: DirtyRect,
    ) {
        if !left.is_finite()
            || !top.is_finite()
            || !right.is_finite()
            || !bottom.is_finite()
            || !stroke_width.is_finite()
            || color.a == 0
        {
            return;
        }
        let half_w = (stroke_width.max(1.0)) * 0.5;
        let min_x = (left - half_w - 0.5).floor().max(clip.x as f32) as i32;
        let min_y = (top - half_w - 0.5).floor().max(clip.y as f32) as i32;
        let max_x = (right + half_w + 0.5)
            .ceil()
            .min((clip.x + clip.width).saturating_sub(1) as f32) as i32;
        let max_y = (bottom + half_w + 0.5)
            .ceil()
            .min((clip.y + clip.height).saturating_sub(1) as f32) as i32;
        if min_x > max_x || min_y > max_y {
            return;
        }
        let cx = (left + right) * 0.5;
        let cy = (top + bottom) * 0.5;
        let hx = ((right - left) * 0.5).max(0.5);
        let hy = ((bottom - top) * 0.5).max(0.5);
        let r = radius.clamp(0.0, hx.min(hy));
        let ux0 = min_x as u32;
        let ux1 = (max_x + 1) as u32;
        for py in min_y..=max_y {
            let py_c = py as f32 + 0.5;
            self.surface.with_row_mut(py as u32, ux0, ux1, |row| {
                for (k, slot) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let px_c = (min_x + k as i32) as f32 + 0.5;
                    let d = rounded_rect_sdf(px_c, py_c, cx, cy, hx, hy, r).abs();
                    let cov = ((half_w + 0.5) - d).clamp(0.0, 1.0);
                    if cov > 0.01 {
                        blend_over_rgba_bytes(slot, 0, color, cov);
                    }
                }
            });
        }
    }

    fn fill_ellipse_clipped(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        color: ColorRgba,
        clip: DirtyRect,
    ) {
        if !cx.is_finite()
            || !cy.is_finite()
            || !rx.is_finite()
            || !ry.is_finite()
            || rx <= 0.5
            || ry <= 0.5
        {
            return;
        }
        let min_x = (cx - rx - 1.0).floor().max(clip.x as f32) as i32;
        let min_y = (cy - ry - 1.0).floor().max(clip.y as f32) as i32;
        let max_x = (cx + rx + 1.0)
            .ceil()
            .min((clip.x + clip.width).saturating_sub(1) as f32) as i32;
        let max_y = (cy + ry + 1.0)
            .ceil()
            .min((clip.y + clip.height).saturating_sub(1) as f32) as i32;
        if min_x > max_x || min_y > max_y {
            return;
        }
        let inv_rx = 1.0 / rx;
        let inv_ry = 1.0 / ry;
        let min_r = rx.min(ry);
        for py in min_y..=max_y {
            let ny = ((py as f32 + 0.5) - cy) * inv_ry;
            let ny_sq = ny * ny;
            for px in min_x..=max_x {
                let nx = ((px as f32 + 0.5) - cx) * inv_rx;
                let d2 = nx * nx + ny_sq;
                if d2 >= 1.25 {
                    continue;
                }
                let d = d2.sqrt();
                let edge_px = (1.0 - d) * min_r;
                let cov = (edge_px + 0.5).clamp(0.0, 1.0);
                if cov > 0.01 {
                    self.blend_pixel_unchecked(px as u32, py as u32, color, cov);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text_clipped(
        &mut self,
        text: &TextItem,
        clip: DirtyRect,
        doc_clip: Aabb2D,
        dpi: f32,
        mon_w_dip: f32,
        mon_h_dip: f32,
        xform: ZoomXform,
    ) {
        if text.color.a == 0
            || !text.opacity.is_finite()
            || text.opacity <= 0.01
            || text.markdown.is_empty()
            || !text.pos.0.is_finite()
            || !text.pos.1.is_finite()
            || !text.font_size_dip.is_finite()
            || !dpi.is_finite()
            || dpi <= 0.0
        {
            return;
        }
        let op = text.opacity.clamp(0.0, 1.0);
        let eff_text_color = ColorRgba {
            a: ((f32::from(text.color.a) * op).round()).clamp(0.0, 255.0) as u8,
            ..text.color
        };
        if eff_text_color.a == 0 {
            return;
        }
        let safe_font_dip = text.font_size_dip.clamp(1.0, 4096.0);
        let bounds = if text.bounds.is_valid() {
            text.bounds
        } else {
            TextItem::estimate_bounds(
                text.pos,
                safe_font_dip,
                &text.markdown,
                mon_w_dip,
                mon_h_dip,
            )
        };
        // Bitmap 5x7 glyphs can extend ~0.86*font_size per char vs 0.62 in estimate_bounds.
        let est_w = (bounds.max_x - bounds.min_x).max(0.05);
        let pad_nx = est_w * 0.6 + 0.04;
        let pad_ny = 0.04;
        if !aabb_intersects_padded(bounds, doc_clip, pad_nx, pad_ny) {
            return;
        }

        let base_scale = (((safe_font_dip * dpi * xform.scale) / 7.0)
            .round()
            .clamp(1.0, 64.0)) as i32;
        let (bx_f, by_f) = xform.map_norm_to_px(text.pos.0, text.pos.1);
        if !bx_f.is_finite() || !by_f.is_finite() {
            return;
        }
        let base_x = bx_f.round() as i32;
        let mut cur_y = by_f.round() as i32;

        let code_bg = ColorRgba::new(
            22,
            27,
            34,
            ((f32::from(((f32::from(text.color.a) * 0.90) as u8).max(180)) * op).round())
                .clamp(0.0, 255.0) as u8,
        );
        let code_fg = ColorRgba::new(230, 237, 243, eff_text_color.a);

        if text.background_pill {
            let line_cnt = iter_markdown_lines(&text.markdown).count().max(1) as i32;
            let max_chars = iter_markdown_lines(&text.markdown)
                .map(|l| match l {
                    MarkdownLineRef::Heading { text: b, .. }
                    | MarkdownLineRef::Bullet { text: b }
                    | MarkdownLineRef::CodeLine { text: b } => b.chars().count(),
                    MarkdownLineRef::Paragraph { text: b } => b.chars().count(),
                })
                .max()
                .unwrap_or(1)
                .max(1) as i32;
            let pad = base_scale.saturating_mul(3) as f32;
            let card_w =
                (max_chars.saturating_mul(base_scale).saturating_mul(6)) as f32 + pad * 2.0;
            let card_h = (line_cnt.saturating_mul(base_scale).saturating_mul(9)) as f32 + pad * 2.0;
            let (mut pill_fill, _) = active_text_pill_colors(eff_text_color);
            pill_fill.a = ((f32::from(pill_fill.a) * op).round()).clamp(0.0, 255.0) as u8;
            self.fill_rect_clipped(
                (base_x as f32) - pad,
                (cur_y as f32) - pad,
                (base_x as f32) + card_w,
                (cur_y as f32) + card_h,
                pill_fill,
                clip,
            );
        }

        let bold_dx = if text.bold { base_scale.max(1) / 2 } else { 0 };
        for line in iter_markdown_lines(&text.markdown) {
            match line {
                MarkdownLineRef::Heading { level, text: body } => {
                    let mul = match level {
                        1 => 1.35,
                        2 => 1.2,
                        _ => 1.1,
                    };
                    let sc = (((safe_font_dip * mul * dpi * xform.scale) / 7.0)
                        .round()
                        .clamp(1.0, 64.0)) as i32;
                    self.draw_string_5x7(body, base_x, cur_y, sc, eff_text_color, clip);
                    if bold_dx > 0 {
                        self.draw_string_5x7(
                            body,
                            base_x.saturating_add(bold_dx),
                            cur_y,
                            sc,
                            eff_text_color,
                            clip,
                        );
                    }
                    cur_y = cur_y.saturating_add(sc.saturating_mul(9));
                }
                MarkdownLineRef::Bullet { text: body } => {
                    self.draw_glyph_5x7('*', base_x, cur_y, base_scale, eff_text_color, clip);
                    let bx_text = base_x.saturating_add(base_scale.saturating_mul(10));
                    self.draw_string_5x7(body, bx_text, cur_y, base_scale, eff_text_color, clip);
                    if bold_dx > 0 {
                        self.draw_string_5x7(
                            body,
                            bx_text.saturating_add(bold_dx),
                            cur_y,
                            base_scale,
                            eff_text_color,
                            clip,
                        );
                    }
                    cur_y = cur_y.saturating_add(base_scale.saturating_mul(9));
                }
                MarkdownLineRef::CodeLine { text: body } => {
                    let char_w = (body.chars().count().clamp(8, 4096) as i32)
                        .saturating_mul(base_scale)
                        .saturating_mul(6);
                    let card_w = char_w.saturating_add(base_scale.saturating_mul(4)) as f32;
                    let card_h = base_scale.saturating_mul(9) as f32;
                    let pad = base_scale.saturating_mul(2) as f32;
                    self.fill_rect_clipped(
                        (base_x as f32) - pad,
                        (cur_y as f32) - (base_scale as f32),
                        (base_x as f32) + card_w,
                        (cur_y as f32) + card_h - (base_scale as f32),
                        code_bg,
                        clip,
                    );
                    self.draw_string_5x7(body, base_x, cur_y, base_scale, code_fg, clip);
                    cur_y = cur_y.saturating_add(base_scale.saturating_mul(9));
                }
                MarkdownLineRef::Paragraph { text: ref body } => {
                    self.draw_string_5x7(body, base_x, cur_y, base_scale, eff_text_color, clip);
                    if bold_dx > 0 {
                        self.draw_string_5x7(
                            body,
                            base_x.saturating_add(bold_dx),
                            cur_y,
                            base_scale,
                            eff_text_color,
                            clip,
                        );
                    }
                    cur_y = cur_y.saturating_add(base_scale.saturating_mul(9));
                }
            }
        }
    }

    fn draw_active_text_session_clipped(
        &mut self,
        session: &ActiveTextSession,
        clip: DirtyRect,
        dpi: f32,
        xform: ZoomXform,
    ) {
        if !session.pos.0.is_finite()
            || !session.pos.1.is_finite()
            || !session.font_size_dip.is_finite()
            || !dpi.is_finite()
            || dpi <= 0.0
        {
            return;
        }
        let safe_font_dip = session.font_size_dip.clamp(1.0, 4096.0);
        let scale = (((safe_font_dip * dpi * xform.scale) / 7.0)
            .round()
            .clamp(1.0, 64.0)) as i32;
        let (bx_f, by_f) = xform.map_norm_to_px(session.pos.0, session.pos.1);
        if !bx_f.is_finite() || !by_f.is_finite() {
            return;
        }
        let base_x = bx_f.round() as i32;
        let base_y = by_f.round() as i32;

        let mut line_idx = 0i32;
        let mut col_idx = 0i32;
        let mut caret_line = 0i32;
        let mut caret_col = 0i32;
        let mut caret_placed = false;

        for (char_idx, ch) in session.buffer.chars().enumerate() {
            if char_idx == session.cursor_char_idx {
                caret_line = line_idx;
                caret_col = col_idx;
                caret_placed = true;
            }
            if ch == '\n' {
                line_idx = line_idx.saturating_add(1);
                col_idx = 0;
            } else {
                let lx = base_x.saturating_add(col_idx.saturating_mul(scale).saturating_mul(6));
                let ly = base_y.saturating_add(line_idx.saturating_mul(scale).saturating_mul(9));
                self.draw_glyph_5x7(ch, lx, ly, scale, session.color, clip);
                col_idx = col_idx.saturating_add(1);
            }
        }
        if !caret_placed {
            caret_line = line_idx;
            caret_col = col_idx;
        }

        let caret_x = base_x.saturating_add(caret_col.saturating_mul(scale).saturating_mul(6));
        let caret_y = base_y.saturating_add(caret_line.saturating_mul(scale).saturating_mul(9));
        let caret_w = (scale.max(2) / 2).max(2);
        let caret_h = scale.saturating_mul(7);
        self.fill_rect_clipped(
            caret_x as f32,
            caret_y as f32,
            caret_x.saturating_add(caret_w) as f32,
            caret_y.saturating_add(caret_h) as f32,
            session.color,
            clip,
        );
    }

    fn draw_step_badge_clipped(
        &mut self,
        step: &StepBadgeItem,
        clip: DirtyRect,
        doc_clip: Aabb2D,
        dpi: f32,
        xform: ZoomXform,
    ) {
        if step.color.a == 0
            || !step.opacity.is_finite()
            || step.opacity <= 0.01
            || !step.pos.0.is_finite()
            || !step.pos.1.is_finite()
            || !step.radius_dip.is_finite()
            || !dpi.is_finite()
            || dpi <= 0.0
        {
            return;
        }
        let eff_fill = ColorRgba {
            a: ((f32::from(step.color.a) * step.opacity.clamp(0.0, 1.0)).round()).clamp(0.0, 255.0)
                as u8,
            ..step.color
        };
        if eff_fill.a == 0 {
            return;
        }
        let r = (step.radius_dip.max(0.0) * dpi * xform.scale).clamp(4.0, 2048.0);
        let (pad_nx, pad_ny) = xform.pad_px_to_doc_norm(r + 4.0);
        let center_aabb = Aabb2D::new(step.pos.0, step.pos.1, step.pos.0, step.pos.1);
        if !aabb_intersects_padded(center_aabb, doc_clip, pad_nx, pad_ny) {
            return;
        }

        let (cx, cy) = xform.map_norm_to_px(step.pos.0, step.pos.1);
        if !cx.is_finite() || !cy.is_finite() {
            return;
        }
        self.draw_capsule_clipped(cx, cy, cx, cy, r, eff_fill, clip, true);

        let mut num_buf = [0u8; 12];
        let label = format_u32_stack(step.number, &mut num_buf);
        let char_count = label.len() as i32;
        let max_scale_h = ((r * 1.15) / 7.0).floor().clamp(1.0, 64.0) as i32;
        let max_scale_w = ((r * 1.65) / ((char_count * 6 - 1).max(5) as f32))
            .floor()
            .clamp(1.0, 64.0) as i32;
        let scale = max_scale_h.min(max_scale_w).clamp(1, 64);
        let text_w = char_count
            .saturating_mul(scale)
            .saturating_mul(6)
            .saturating_sub(scale);
        let text_h = scale.saturating_mul(7);
        let tx = (cx - (text_w as f32) * 0.5).round() as i32;
        let ty = (cy - (text_h as f32) * 0.5).round() as i32;
        let mut fg = contrast_text_color(eff_fill);
        fg.a = eff_fill.a;
        self.draw_string_5x7(label, tx, ty, scale, fg, clip);
    }

    #[inline(never)]
    fn draw_string_5x7(
        &mut self,
        text: &str,
        x0: i32,
        y0: i32,
        scale: i32,
        color: ColorRgba,
        clip: DirtyRect,
    ) {
        let scale = scale.clamp(1, 64);
        let step_x = scale.saturating_mul(6);
        let clip_right = (clip.x + clip.width) as i32;
        for (ch_idx, ch) in text.chars().enumerate() {
            let idx_i32 = ch_idx.min(i32::MAX as usize) as i32;
            let lx = x0.saturating_add(idx_i32.saturating_mul(step_x));
            if lx >= clip_right {
                break;
            }
            self.draw_glyph_5x7(ch, lx, y0, scale, color, clip);
        }
    }

    fn draw_glyph_5x7(
        &mut self,
        ch: char,
        x0: i32,
        y0: i32,
        scale: i32,
        color: ColorRgba,
        clip: DirtyRect,
    ) {
        let scale = scale.clamp(1, 64);
        let gw = 5i32.saturating_mul(scale);
        let gh = 7i32.saturating_mul(scale);
        if x0.saturating_add(gw) <= clip.x as i32
            || y0.saturating_add(gh) <= clip.y as i32
            || x0 >= (clip.x + clip.width) as i32
            || y0 >= (clip.y + clip.height) as i32
        {
            return;
        }
        let clip_x0 = clip.x as i32;
        let clip_y0 = clip.y as i32;
        let clip_x1 = (clip.x + clip.width) as i32;
        let clip_y1 = (clip.y + clip.height) as i32;
        let glyph = glyph_5x7(ch);
        for (row, &bits) in glyph.iter().enumerate() {
            if bits == 0 {
                continue;
            }
            let py0 = y0.saturating_add((row as i32).saturating_mul(scale));
            let ry0 = py0.max(clip_y0);
            let ry1 = py0.saturating_add(scale).min(clip_y1);
            if ry0 >= ry1 {
                continue;
            }
            for col in 0_i32..5 {
                if (bits >> (4 - col)) & 1 == 1 {
                    let px0 = x0.saturating_add(col.saturating_mul(scale));
                    let rx0 = px0.max(clip_x0);
                    let rx1 = px0.saturating_add(scale).min(clip_x1);
                    if rx0 < rx1 {
                        for py in ry0..ry1 {
                            self.surface
                                .with_row_mut(py as u32, rx0 as u32, rx1 as u32, |slice| {
                                    blend_span_uniform(slice, color)
                                });
                        }
                    }
                }
            }
        }
    }

    fn apply_spotlight(
        &mut self,
        clip: DirtyRect,
        norm_x: f32,
        norm_y: f32,
        radius_norm: f32,
        dim_alpha: u8,
        dpi: f32,
    ) {
        if dim_alpha == 0 || !norm_x.is_finite() || !norm_y.is_finite() || !radius_norm.is_finite()
        {
            return;
        }
        let cx = norm_x * self.surface.width() as f32;
        let cy = norm_y * self.surface.height() as f32;
        let radius =
            (self.surface.height() as f32 * radius_norm.clamp(0.0, 4.0)).max(72.0 * dpi.max(1.0));
        let r2 = radius * radius;
        let vignette = ColorRgba::new(0, 0, 0, dim_alpha);
        let x_start = clip.x;
        let x_end = clip.x.saturating_add(clip.width);

        for py in clip.y..clip.y + clip.height {
            let dy = (py as f32) - cy;
            let dy_sq = dy * dy;
            if dy_sq >= r2 {
                self.surface
                    .with_row_mut(py, x_start, x_end, |row| blend_span_uniform(row, vignette));
            } else {
                let dx_limit = (r2 - dy_sq).sqrt();
                // Dim pixels where (px - cx)^2 > dx_limit^2, matching `dx * dx + dy_sq > r2`.
                let inner_lo = ((cx - dx_limit).ceil() as i32).max(x_start as i32) as u32;
                let inner_hi =
                    (((cx + dx_limit).floor() as i32 + 1).max(x_start as i32) as u32).min(x_end);
                // Re-check boundary pixels cleanly for exact `dx*dx + dy_sq > r2` equality.
                let mut left_end = inner_lo.min(x_end);
                while left_end < x_end && ((left_end as f32) - cx).powi(2) + dy_sq > r2 {
                    left_end += 1;
                }
                while left_end > x_start && (((left_end - 1) as f32) - cx).powi(2) + dy_sq <= r2 {
                    left_end -= 1;
                }
                let mut right_start = inner_hi.max(left_end);
                while right_start > left_end
                    && (((right_start - 1) as f32) - cx).powi(2) + dy_sq > r2
                {
                    right_start -= 1;
                }
                while right_start < x_end && ((right_start as f32) - cx).powi(2) + dy_sq <= r2 {
                    right_start += 1;
                }
                if left_end > x_start {
                    self.surface.with_row_mut(py, x_start, left_end, |row| {
                        blend_span_uniform(row, vignette)
                    });
                }
                if right_start < x_end {
                    self.surface.with_row_mut(py, right_start, x_end, |row| {
                        blend_span_uniform(row, vignette)
                    });
                }
            }
        }

        // Spotlight border ring (#4F7CFFCC, 3.5 DIP) matching D2D
        let ring_half = 1.75 * dpi.max(1.0);
        let ring_col = ColorRgba::new(0x4F, 0x7C, 0xFF, 0xCC);
        let r_min_x = (cx - radius - ring_half - 1.0).floor().max(x_start as f32) as i32;
        let r_max_x = (cx + radius + ring_half + 1.0)
            .ceil()
            .min(x_end.saturating_sub(1) as f32) as i32;
        let r_min_y = (cy - radius - ring_half - 1.0).floor().max(clip.y as f32) as i32;
        let r_max_y = (cy + radius + ring_half + 1.0)
            .ceil()
            .min((clip.y + clip.height).saturating_sub(1) as f32) as i32;
        if r_min_x <= r_max_x && r_min_y <= r_max_y {
            for py in r_min_y..=r_max_y {
                let dy = (py as f32 + 0.5) - cy;
                let dy_sq = dy * dy;
                self.surface
                    .with_row_mut(py as u32, r_min_x as u32, (r_max_x + 1) as u32, |row| {
                        for (k, slot) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                            let dx = (r_min_x + k as i32) as f32 + 0.5 - cx;
                            let d = (dx * dx + dy_sq).sqrt();
                            let cov = ((ring_half + 0.5) - (d - radius).abs()).clamp(0.0, 1.0);
                            if cov > 0.01 {
                                blend_over_rgba_bytes(slot, 0, ring_col, cov);
                            }
                        }
                    });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_disc_clipped(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        color: ColorRgba,
        clip: DirtyRect,
        aa: bool,
    ) {
        let outer_r = if aa { radius + 0.75 } else { radius };
        let outer_r_sq = outer_r * outer_r;
        let inner_r = (radius - 0.75).max(0.0);
        let inner_r_sq = inner_r * inner_r;
        let pad = outer_r + 0.5;

        let min_x = (cx - pad).floor().max(clip.x as f32) as i32;
        let min_y = (cy - pad).floor().max(clip.y as f32) as i32;
        let max_x = (cx + pad)
            .ceil()
            .min((clip.x + clip.width).saturating_sub(1) as f32) as i32;
        let max_y = (cy + pad)
            .ceil()
            .min((clip.y + clip.height).saturating_sub(1) as f32) as i32;
        if min_x > max_x || min_y > max_y {
            return;
        }

        for py in min_y..=max_y {
            let py_c = (py as f32) + 0.5;
            let dy = py_c - cy;
            let dy_sq = dy * dy;
            if dy_sq >= outer_r_sq {
                continue;
            }
            let dx_out = (outer_r_sq - dy_sq).sqrt();
            let rx0 = ((cx - dx_out - 0.5).floor() as i32).max(min_x);
            let rx1 = ((cx + dx_out - 0.5).ceil() as i32).min(max_x);
            if rx0 > rx1 {
                continue;
            }
            let uy = py as u32;
            if !aa {
                let mut sx0 = rx0;
                while sx0 <= rx1 && ((sx0 as f32 + 0.5) - cx).powi(2) + dy_sq >= outer_r_sq {
                    sx0 += 1;
                }
                let mut sx1 = rx1;
                while sx1 >= sx0 && ((sx1 as f32 + 0.5) - cx).powi(2) + dy_sq >= outer_r_sq {
                    sx1 -= 1;
                }
                if sx0 <= sx1 {
                    self.surface
                        .with_row_mut(uy, sx0 as u32, (sx1 + 1) as u32, |row| {
                            blend_span_uniform(row, color)
                        });
                }
                continue;
            }

            if dy_sq < inner_r_sq {
                let dx_in = (inner_r_sq - dy_sq).sqrt();
                let ix0 = ((cx - dx_in - 0.5).ceil() as i32).max(rx0);
                let ix1 = ((cx + dx_in - 0.5).floor() as i32).min(rx1);
                if ix0 <= ix1 {
                    for px in rx0..ix0 {
                        let dx = (px as f32 + 0.5) - cx;
                        let d2 = dx * dx + dy_sq;
                        if d2 < outer_r_sq {
                            let cov = (outer_r - d2.sqrt()).clamp(0.0, 1.0);
                            if cov > 0.01 {
                                self.blend_pixel_unchecked(px as u32, uy, color, cov);
                            }
                        }
                    }
                    self.surface
                        .with_row_mut(uy, ix0 as u32, (ix1 + 1) as u32, |row| {
                            blend_span_uniform(row, color)
                        });
                    for px in (ix1 + 1)..=rx1 {
                        let dx = (px as f32 + 0.5) - cx;
                        let d2 = dx * dx + dy_sq;
                        if d2 < outer_r_sq {
                            let cov = (outer_r - d2.sqrt()).clamp(0.0, 1.0);
                            if cov > 0.01 {
                                self.blend_pixel_unchecked(px as u32, uy, color, cov);
                            }
                        }
                    }
                    continue;
                }
            }
            for px in rx0..=rx1 {
                let dx = (px as f32 + 0.5) - cx;
                let d2 = dx * dx + dy_sq;
                if d2 < outer_r_sq {
                    let cov = if d2 <= inner_r_sq {
                        1.0
                    } else {
                        (outer_r - d2.sqrt()).clamp(0.0, 1.0)
                    };
                    if cov > 0.01 {
                        self.blend_pixel_unchecked(px as u32, uy, color, cov);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_capsule_clipped(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        radius: f32,
        color: ColorRgba,
        clip: DirtyRect,
        aa: bool,
    ) {
        if color.a == 0
            || !x0.is_finite()
            || !y0.is_finite()
            || !x1.is_finite()
            || !y1.is_finite()
            || !radius.is_finite()
            || radius < 0.0
        {
            return;
        }
        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = vx * vx + vy * vy;
        if len_sq <= 1e-5 {
            self.draw_disc_clipped(x0, y0, radius, color, clip, aa);
            return;
        }

        let outer_r = if aa { radius + 0.75 } else { radius };
        let outer_r_sq = outer_r * outer_r;
        let inner_r = (radius - 0.75).max(0.0);
        let inner_r_sq = inner_r * inner_r;
        let pad = outer_r + 0.5;

        let min_x = (x0.min(x1) - pad).floor().max(clip.x as f32) as i32;
        let min_y = (y0.min(y1) - pad).floor().max(clip.y as f32) as i32;
        let max_x = (x0.max(x1) + pad)
            .ceil()
            .min((clip.x + clip.width).saturating_sub(1) as f32) as i32;
        let max_y = (y0.max(y1) + pad)
            .ceil()
            .min((clip.y + clip.height).saturating_sub(1) as f32) as i32;

        if min_x > max_x || min_y > max_y {
            return;
        }

        let inv_len_sq = 1.0 / len_sq;
        let seg_len = len_sq.sqrt();
        let solid_r = if aa {
            inner_r
        } else {
            (outer_r - 1e-3).max(0.0)
        };
        let solve_solid = (max_x - min_x) >= 10 && solid_r > 0.5;
        let vy_abs_gt = vy.abs() > 1e-3;
        let vx_abs_gt = vx.abs() > 1e-3;
        let narrow_outer = (max_x - min_x) >= 16 && vy_abs_gt;
        let inv_vy_abs = if vy_abs_gt && (solve_solid || narrow_outer) {
            seg_len / vy.abs()
        } else {
            0.0
        };
        let half_band = solid_r * inv_vy_abs;
        let outer_half_band = if narrow_outer {
            outer_r * inv_vy_abs + 1.0
        } else {
            f32::INFINITY
        };
        let vx_over_vy = if vy_abs_gt { vx / vy } else { 0.0 };
        let inv_vx = if vx_abs_gt { 1.0 / vx } else { 0.0 };
        let t_lo_horiz = x0.min(x1);
        let t_hi_horiz = x0.max(x1);
        let solid_r_sq = solid_r * solid_r;
        let solid_rgba = [color.r, color.g, color.b, 255];

        for py in min_y..=max_y {
            let py_c = (py as f32) + 0.5;
            let wy = py_c - y0;
            let wy_vy = wy * vy;
            let (row_min_x, row_max_x) = if narrow_outer && outer_half_band.is_finite() {
                let mid_outer = x0 + wy * vx_over_vy;
                (
                    ((mid_outer - outer_half_band - 0.5).floor() as i32).max(min_x),
                    ((mid_outer + outer_half_band - 0.5).ceil() as i32).min(max_x),
                )
            } else {
                (min_x, max_x)
            };
            if row_min_x > row_max_x {
                continue;
            }

            let (mut s_lo_f, mut s_hi_f) = (f32::INFINITY, f32::NEG_INFINITY);
            if solve_solid && (row_max_x - row_min_x) >= 4 {
                if vy_abs_gt {
                    let mid = x0 + wy * vx_over_vy;
                    let b_lo = mid - half_band;
                    let b_hi = mid + half_band;
                    if vx_abs_gt {
                        let a = x0 - wy_vy * inv_vx;
                        let b = x0 + (len_sq - wy_vy) * inv_vx;
                        let t_lo = a.min(b);
                        let t_hi = a.max(b);
                        let ilo = b_lo.max(t_lo);
                        let ihi = b_hi.min(t_hi);
                        if ilo <= ihi {
                            s_lo_f = ilo;
                            s_hi_f = ihi;
                        }
                    } else if wy_vy >= 0.0 && wy_vy <= len_sq {
                        s_lo_f = b_lo;
                        s_hi_f = b_hi;
                    }
                } else if wy.abs() < solid_r {
                    let dx0 = (solid_r_sq - wy * wy).sqrt();
                    s_lo_f = (x0 - dx0).min(t_lo_horiz);
                    s_hi_f = (x0 + dx0).max(t_hi_horiz);
                    let dy1 = py_c - y1;
                    if dy1.abs() < solid_r {
                        let dx1 = (solid_r_sq - dy1 * dy1).sqrt();
                        s_lo_f = s_lo_f.min(x1 - dx1);
                        s_hi_f = s_hi_f.max(x1 + dx1);
                    }
                }
            }

            let uy = py as u32;
            let (ix0, ix1) = if s_lo_f <= s_hi_f && s_lo_f.is_finite() && s_hi_f.is_finite() {
                let lo_c = ((s_lo_f - 0.5).ceil() as i32)
                    .saturating_add(1)
                    .max(row_min_x);
                let hi_c = ((s_hi_f - 0.5).floor() as i32)
                    .saturating_sub(1)
                    .min(row_max_x);
                (lo_c, hi_c)
            } else {
                (1, 0)
            };

            self.surface.with_row_pixels_mut(
                uy,
                row_min_x as u32,
                (row_max_x + 1) as u32,
                |pixels| {
                    if ix0 <= ix1 && ix0 >= row_min_x {
                        let left_px = (ix0 - row_min_x) as usize;
                        let mid_end = (ix1 - row_min_x + 1) as usize;
                        if mid_end <= pixels.len() {
                            for (k, slot) in pixels[..left_px].iter_mut().enumerate() {
                                blend_capsule_px_in_pixel(
                                    slot,
                                    row_min_x + k as i32,
                                    py_c,
                                    wy_vy,
                                    x0,
                                    y0,
                                    vx,
                                    vy,
                                    inv_len_sq,
                                    outer_r,
                                    outer_r_sq,
                                    inner_r_sq,
                                    aa,
                                    color,
                                    solid_rgba,
                                );
                            }
                            blend_span_uniform_pixels(&mut pixels[left_px..mid_end], color);
                            for (k, slot) in pixels[mid_end..].iter_mut().enumerate() {
                                blend_capsule_px_in_pixel(
                                    slot,
                                    (ix1 + 1) + k as i32,
                                    py_c,
                                    wy_vy,
                                    x0,
                                    y0,
                                    vx,
                                    vy,
                                    inv_len_sq,
                                    outer_r,
                                    outer_r_sq,
                                    inner_r_sq,
                                    aa,
                                    color,
                                    solid_rgba,
                                );
                            }
                            return;
                        }
                    }
                    for (k, slot) in pixels.iter_mut().enumerate() {
                        blend_capsule_px_in_pixel(
                            slot,
                            row_min_x + k as i32,
                            py_c,
                            wy_vy,
                            x0,
                            y0,
                            vx,
                            vy,
                            inv_len_sq,
                            outer_r,
                            outer_r_sq,
                            inner_r_sq,
                            aa,
                            color,
                            solid_rgba,
                        );
                    }
                },
            );
        }
    }

    #[inline]
    fn blend_pixel_unchecked(&mut self, x: u32, y: u32, color: ColorRgba, coverage: f32) {
        self.surface.blend_pixel(x, y, color, coverage);
    }
}

impl SurfaceRenderer for SoftwareTiledRenderer {
    fn resize(&mut self, width: u32, height: u32, _dpi_scale: f32) -> Result<(), RenderError> {
        self.resize(width, height);
        Ok(())
    }

    fn render_if_dirty(&mut self, engine: &mut CapInkEngine) -> Result<bool, RenderError> {
        Ok(self.render_incremental(engine).repainted_tiles > 0)
    }
}

#[inline]
fn rounded_rect_sdf(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let eff_r = r.clamp(0.0, hx.min(hy).max(0.0));
    let qx = (px - cx).abs() - (hx - eff_r);
    let qy = (py - cy).abs() - (hy - eff_r);
    let out_x = qx.max(0.0);
    let out_y = qy.max(0.0);
    (out_x * out_x + out_y * out_y).sqrt() + qx.max(qy).min(0.0) - eff_r
}

#[inline]
fn premultiply_rgba(px: [u8; 4]) -> [u8; 4] {
    let a = px[3];
    if a == 255 {
        px
    } else if a == 0 {
        [0, 0, 0, 0]
    } else {
        let au = u32::from(a);
        [
            div255_round(u32::from(px[0]) * au),
            div255_round(u32::from(px[1]) * au),
            div255_round(u32::from(px[2]) * au),
            a,
        ]
    }
}

#[inline]
fn sample_frozen_premul(frame: &FrozenFrame, x: usize, y: usize) -> [u8; 4] {
    let idx = (y * (frame.width as usize) + x) * 4;
    premultiply_rgba([
        frame.rgba[idx],
        frame.rgba[idx + 1],
        frame.rgba[idx + 2],
        frame.rgba[idx + 3],
    ])
}

#[inline]
fn format_u32_stack(mut n: u32, buf: &mut [u8; 12]) -> &str {
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    std::str::from_utf8(&buf[i..]).unwrap_or("0")
}

/// Encodes a premultiplied RGBA8 framebuffer to PNG bytes (unpremultiplied for crisp standard PNG viewers).
pub fn encode_rgba_png(
    width: u32,
    height: u32,
    premul_rgba: &[u8],
) -> Result<Vec<u8>, RenderError> {
    if width == 0 || height == 0 {
        return Err(RenderError::Png(
            "image dimensions must be non-zero".to_owned(),
        ));
    }
    let stride = (width as usize)
        .checked_mul(4)
        .ok_or_else(|| RenderError::Png("image stride overflow".to_owned()))?;
    let expected_bytes = stride
        .checked_mul(height as usize)
        .ok_or_else(|| RenderError::Png("image byte size overflow".to_owned()))?;
    if premul_rgba.len() < expected_bytes {
        return Err(RenderError::Png(format!(
            "RGBA buffer too small: expected {expected_bytes} bytes, got {}",
            premul_rgba.len()
        )));
    }

    let mut row_buf = vec![0u8; stride];
    let mut out = Cursor::new(Vec::with_capacity(
        (width as usize).saturating_mul(height as usize) / 2,
    ));
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| RenderError::Png(e.to_string()))?;
        let mut stream = writer
            .stream_writer()
            .map_err(|e| RenderError::Png(e.to_string()))?;

        for y in 0..height as usize {
            let src_row = &premul_rgba[y * stride..(y + 1) * stride];
            for (src, dst) in src_row
                .as_chunks::<4>()
                .0
                .iter()
                .zip(row_buf.as_chunks_mut::<4>().0.iter_mut())
            {
                let a = src[3];
                if a == 0 {
                    *dst = [0, 0, 0, 0];
                } else if a == 255 {
                    *dst = *src;
                } else {
                    let recip = UNPREMUL_RECIP[a as usize];
                    dst[0] = ((u32::from(src[0]) * recip + 32_768) >> 16).min(255) as u8;
                    dst[1] = ((u32::from(src[1]) * recip + 32_768) >> 16).min(255) as u8;
                    dst[2] = ((u32::from(src[2]) * recip + 32_768) >> 16).min(255) as u8;
                    dst[3] = a;
                }
            }
            stream
                .write_all(&row_buf)
                .map_err(|e| RenderError::Png(e.to_string()))?;
        }
        stream
            .finish()
            .map_err(|e| RenderError::Png(e.to_string()))?;
        writer
            .finish()
            .map_err(|e| RenderError::Png(e.to_string()))?;
    }
    Ok(out.into_inner())
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        // Uppercase A-Z
        'A' => [
            0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'B' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110,
        ],
        'C' => [
            0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110,
        ],
        'D' => [
            0b11100, 0b10010, 0b10001, 0b10001, 0b10001, 0b10010, 0b11100,
        ],
        'E' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'F' => [
            0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'G' => [
            0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111,
        ],
        'H' => [
            0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'I' => [
            0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'J' => [
            0b00111, 0b00010, 0b00010, 0b00010, 0b10010, 0b10010, 0b01100,
        ],
        'K' => [
            0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001,
        ],
        'L' => [
            0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111,
        ],
        'M' => [
            0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001,
        ],
        'N' => [
            0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001,
        ],
        'O' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
        ],
        'Q' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
        ],
        'R' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
        ],
        'S' => [
            0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        'T' => [
            0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'U' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'V' => [
            0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'W' => [
            0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001,
        ],
        'X' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001,
        ],
        'Y' => [
            0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],

        // Lowercase a-z
        'a' => [
            0b00000, 0b00000, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111,
        ],
        'b' => [
            0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b11110,
        ],
        'c' => [
            0b00000, 0b00000, 0b01110, 0b10001, 0b10000, 0b10001, 0b01110,
        ],
        'd' => [
            0b00001, 0b00001, 0b01111, 0b10001, 0b10001, 0b10001, 0b01111,
        ],
        'e' => [
            0b00000, 0b00000, 0b01110, 0b10001, 0b11111, 0b10000, 0b01110,
        ],
        'f' => [
            0b00110, 0b01001, 0b01000, 0b11100, 0b01000, 0b01000, 0b01000,
        ],
        'g' => [
            0b00000, 0b01111, 0b10001, 0b10001, 0b01111, 0b00001, 0b01110,
        ],
        'h' => [
            0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b10001,
        ],
        'i' => [
            0b00100, 0b00000, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'j' => [
            0b00010, 0b00000, 0b00110, 0b00010, 0b00010, 0b10010, 0b01100,
        ],
        'k' => [
            0b10000, 0b10000, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010,
        ],
        'l' => [
            0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'm' => [
            0b00000, 0b00000, 0b11010, 0b10101, 0b10101, 0b10001, 0b10001,
        ],
        'n' => [
            0b00000, 0b00000, 0b11110, 0b10001, 0b10001, 0b10001, 0b10001,
        ],
        'o' => [
            0b00000, 0b00000, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'p' => [
            0b00000, 0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000,
        ],
        'q' => [
            0b00000, 0b01111, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001,
        ],
        'r' => [
            0b00000, 0b00000, 0b10110, 0b11001, 0b10000, 0b10000, 0b10000,
        ],
        's' => [
            0b00000, 0b00000, 0b01111, 0b10000, 0b01110, 0b00001, 0b11110,
        ],
        't' => [
            0b01000, 0b01000, 0b11100, 0b01000, 0b01000, 0b01001, 0b00110,
        ],
        'u' => [
            0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b10011, 0b01101,
        ],
        'v' => [
            0b00000, 0b00000, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100,
        ],
        'w' => [
            0b00000, 0b00000, 0b10001, 0b10001, 0b10101, 0b10101, 0b01010,
        ],
        'x' => [
            0b00000, 0b00000, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001,
        ],
        'y' => [
            0b00000, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
        'z' => [
            0b00000, 0b00000, 0b11111, 0b00010, 0b00100, 0b01000, 0b11111,
        ],

        // Digits 0-9
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],

        // Printable ASCII punctuation & symbols
        ' ' => [0, 0, 0, 0, 0, 0, 0],
        '.' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100,
        ],
        ':' => [
            0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000,
        ],
        ',' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00100, 0b00100, 0b01000,
        ],
        ';' => [
            0b00000, 0b00100, 0b00100, 0b00000, 0b00100, 0b00100, 0b01000,
        ],
        '!' => [
            0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100,
        ],
        '?' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b00100, 0b00000, 0b00100,
        ],
        '/' => [
            0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000,
        ],
        '\\' => [
            0b10000, 0b01000, 0b01000, 0b00100, 0b00010, 0b00010, 0b00001,
        ],
        '+' => [
            0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000,
        ],
        '-' => [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
        '=' => [
            0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000,
        ],
        '_' => [
            0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111,
        ],
        '(' => [
            0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010,
        ],
        ')' => [
            0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000,
        ],
        '[' => [
            0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110,
        ],
        ']' => [
            0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110,
        ],
        '{' => [
            0b00010, 0b00100, 0b00100, 0b01000, 0b00100, 0b00100, 0b00010,
        ],
        '}' => [
            0b01000, 0b00100, 0b00100, 0b00010, 0b00100, 0b00100, 0b01000,
        ],
        '<' => [
            0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010,
        ],
        '>' => [
            0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000,
        ],
        '@' => [
            0b01110, 0b10001, 0b10111, 0b10101, 0b10110, 0b10000, 0b01110,
        ],
        '#' => [
            0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010,
        ],
        '$' => [
            0b00100, 0b01111, 0b10100, 0b01110, 0b00101, 0b11110, 0b00100,
        ],
        '%' => [
            0b11001, 0b11010, 0b00010, 0b00100, 0b01000, 0b01011, 0b10011,
        ],
        '^' => [
            0b00100, 0b01010, 0b10001, 0b00000, 0b00000, 0b00000, 0b00000,
        ],
        '&' => [
            0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101,
        ],
        '*' => [
            0b00000, 0b10101, 0b01110, 0b11111, 0b01110, 0b10101, 0b00000,
        ],
        '\'' => [
            0b00100, 0b00100, 0b01000, 0b00000, 0b00000, 0b00000, 0b00000,
        ],
        '"' => [
            0b01010, 0b01010, 0b01010, 0b00000, 0b00000, 0b00000, 0b00000,
        ],
        '`' => [
            0b01000, 0b00100, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000,
        ],
        '|' => [
            0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],
        '~' => [
            0b00000, 0b00000, 0b01001, 0b10110, 0b00000, 0b00000, 0b00000,
        ],

        // Spanish characters
        'á' => [
            0b00010, 0b00100, 0b01110, 0b00001, 0b01111, 0b10001, 0b01111,
        ],
        'é' => [
            0b00010, 0b00100, 0b01110, 0b10001, 0b11111, 0b10000, 0b01110,
        ],
        'í' => [
            0b00010, 0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'ó' => [
            0b00010, 0b00100, 0b01110, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'ú' => [
            0b00010, 0b00100, 0b10001, 0b10001, 0b10001, 0b10011, 0b01101,
        ],
        'ü' => [
            0b01010, 0b00000, 0b10001, 0b10001, 0b10001, 0b10011, 0b01101,
        ],
        'Á' => [
            0b00010, 0b01100, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
        ],
        'É' => [
            0b00010, 0b11111, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111,
        ],
        'Í' => [
            0b00010, 0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        'Ó' => [
            0b00010, 0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'Ú' => [
            0b00010, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'Ü' => [
            0b01010, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'ñ' => [
            0b01101, 0b10010, 0b00000, 0b11110, 0b10001, 0b10001, 0b10001,
        ],
        'Ñ' => [
            0b01101, 0b10010, 0b10001, 0b11001, 0b10101, 0b10011, 0b10001,
        ],
        '¿' => [
            0b00100, 0b00000, 0b00100, 0b01100, 0b10000, 0b10001, 0b01110,
        ],
        '¡' => [
            0b00100, 0b00000, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100,
        ],

        _ => [
            0b00000, 0b01110, 0b01010, 0b01110, 0b00000, 0b00000, 0b00000,
        ],
    }
}

fn polyline_arc_len_px(points: &[capink_core::PointSample], xform: ZoomXform) -> f32 {
    if points.len() < 2 {
        return 0.0;
    }
    let is_identity = xform.is_identity();
    let mut sum = 0.0f32;
    let mut prev: Option<(f32, f32)> = None;
    for p in points {
        if !p.x.is_finite() || !p.y.is_finite() {
            prev = None;
            continue;
        }
        let (x, y) = if is_identity {
            (p.x * xform.width, p.y * xform.height)
        } else {
            xform.map_norm_to_px(p.x, p.y)
        };
        if !x.is_finite() || !y.is_finite() {
            prev = None;
            continue;
        }
        if let Some((px, py)) = prev {
            let d = (x - px).hypot(y - py);
            if d.is_finite() {
                sum += d;
            }
        }
        prev = Some((x, y));
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;
    use capink_core::{
        EngineConfig, MonitorId, MonitorRect, PenButton, PointSample, PointerPhase, PointerSource,
    };

    fn decode_png_rgba(png_bytes: &[u8]) -> (u32, u32, Vec<u8>) {
        let decoder = png::Decoder::new(Cursor::new(png_bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0u8; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        buf.truncate(info.buffer_size());
        (info.width, info.height, buf)
    }

    fn count_nonzero_pixels_in_rect(
        rgba: &[u8],
        img_w: u32,
        x0: u32,
        y0: u32,
        x1: u32,
        y1: u32,
    ) -> usize {
        let mut count = 0usize;
        for py in y0..y1 {
            for px in x0..x1 {
                let idx = ((py * img_w + px) as usize) * 4;
                if rgba[idx + 3] > 0 {
                    count += 1;
                }
            }
        }
        count
    }

    #[test]
    fn incremental_renderer_zero_idle_repaints_localized_tiles_and_decodes_ink() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut renderer = SoftwareTiledRenderer::new(1920, 1080);

        // Initial render clears dirty tiles once, then idle frame does 0 repaints
        let _ = renderer.render_incremental(&mut engine);
        let idle = renderer.render_incremental(&mut engine);
        assert_eq!(idle.repainted_tiles, 0);

        // 1. Draw localized pen stroke around (0.15, 0.15) -> (0.16, 0.16)
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.15, 0.15, 0.7, 1_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.16, 0.16, 0.8, 9_000),
        );
        let stats = renderer.render_incremental(&mut engine);
        assert!((1..=4).contains(&stats.repainted_tiles));
        assert_eq!(renderer.render_incremental(&mut engine).repainted_tiles, 0);

        // 2. Filled dashed Rect around (0.40..0.48, 0.20..0.30)
        // Advance timestamp past the 100ms post-pen mouse jitter guard.
        engine.active_tool = ToolKind::Rect;
        engine.shape_filled = true;
        engine.stroke_style = StrokeStyleKind::Dashed;
        engine.active_color = ColorRgba::EMERALD;
        assert_eq!(
            engine.handle_pointer(
                PointerSource::Mouse,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.40, 0.20, 0.5, 200_000),
            ),
            capink_core::PointerResolution::Applied
        );
        assert_eq!(
            engine.handle_pointer(
                PointerSource::Mouse,
                PenButton::Primary,
                PointerPhase::Up,
                PointSample::new(0.48, 0.30, 0.5, 210_000),
            ),
            capink_core::PointerResolution::Applied
        );
        assert!(renderer.render_incremental(&mut engine).repainted_tiles > 0);

        // 3. Text block with Spanish + lowercase + punctuation around (0.60, 0.20)
        engine.active_color = ColorRgba::CORAL_RED;
        engine.add_text_block((0.60, 0.20), 20.0, "¡Hola, ñandú!".to_owned());
        assert!(renderer.render_incremental(&mut engine).repainted_tiles > 0);

        // 4. Step badge around (0.80, 0.75)
        engine.active_tool = ToolKind::StepBadge;
        engine.active_color = ColorRgba::AMBER;
        assert_eq!(
            engine.handle_pointer(
                PointerSource::Mouse,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.80, 0.75, 0.5, 250_000),
            ),
            capink_core::PointerResolution::Applied
        );
        assert!(renderer.render_incremental(&mut engine).repainted_tiles > 0);

        let png_bytes = renderer.export_png_bytes().unwrap();
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        let (w, h, pixels) = decode_png_rgba(&png_bytes);
        assert_eq!(w, 1920);
        assert_eq!(h, 1080);

        // Verify actual non-zero decoded PNG ink pixels in each region
        let stroke_ink = count_nonzero_pixels_in_rect(&pixels, w, 275, 150, 320, 190);
        assert!(
            stroke_ink > 20,
            "expected stroke ink pixels, got {stroke_ink}"
        );

        let shape_ink = count_nonzero_pixels_in_rect(&pixels, w, 770, 220, 920, 320);
        assert!(
            shape_ink > 1000,
            "expected filled rect pixels, got {shape_ink}"
        );

        let text_ink = count_nonzero_pixels_in_rect(&pixels, w, 1145, 205, 1450, 260);
        assert!(text_ink > 40, "expected text glyph pixels, got {text_ink}");

        let badge_ink = count_nonzero_pixels_in_rect(&pixels, w, 1515, 790, 1560, 835);
        assert!(
            badge_ink > 150,
            "expected step badge pixels, got {badge_ink}"
        );

        // Untouched corner must remain completely transparent
        let empty_ink = count_nonzero_pixels_in_rect(&pixels, w, 0, 800, 200, 1080);
        assert_eq!(empty_ink, 0);
    }

    #[test]
    fn frozen_frame_zoom_grid_active_text_and_chunked_stroke_render() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        engine.set_board_mode(BoardMode::FrozenScreen);
        engine.set_grid_style(GridStyle::Grid);

        // 4x4 4-quadrant frozen frame: TL Red, TR Green, BL Blue, BR White
        let mut frozen_rgba = Vec::with_capacity(4 * 4 * 4);
        for y in 0..4 {
            for x in 0..4 {
                let px = match (x < 2, y < 2) {
                    (true, true) => [240, 20, 20, 255],     // TL Red
                    (false, true) => [20, 240, 20, 255],    // TR Green
                    (true, false) => [20, 20, 240, 255],    // BL Blue
                    (false, false) => [240, 240, 240, 255], // BR White
                };
                frozen_rgba.extend_from_slice(&px);
            }
        }
        engine.set_frozen_frame(Some(FrozenFrame {
            width: 4,
            height: 4,
            rgba: frozen_rgba,
        }));
        // Zoom 2.0x around (0.25, 0.25): screen center (0.5, 0.5) maps to doc (0.375, 0.375) -> TL Red
        engine.set_zoom(2.0, (0.25, 0.25));

        // Active text session with cursor
        engine.begin_text_edit((0.25, 0.25));
        engine.text_insert_char('A');
        engine.text_insert_char('b');

        // Long chunked stroke (> 64 points)
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.5, 0.5, 1_000),
        );
        for i in 1..90 {
            let t = i as f32 / 100.0;
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Move,
                PointSample::new(
                    0.1 + t * 0.7,
                    0.5 + (t * 6.0).sin() * 0.05,
                    0.7,
                    1_000 + (i as u64) * 5_000,
                ),
            );
        }
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.8, 0.5, 0.7, 500_000),
        );
        assert!(!engine.doc.strokes[0].chunks.is_empty());

        let mut renderer = SoftwareTiledRenderer::new(640, 360);
        let stats = renderer.render_incremental(&mut engine);
        assert!(stats.repainted_tiles > 0);

        let (_, _, pixels) = decode_png_rgba(&renderer.export_png_bytes().unwrap());
        // Screen center (320, 180) must sample TL Red quadrant (NOT Green/Blue/White)
        let center_idx = ((180 * 640 + 320) as usize) * 4;
        assert!(
            pixels[center_idx] >= 230,
            "expected red R >= 230, got {}",
            pixels[center_idx]
        );
        assert!(
            pixels[center_idx + 1] <= 30,
            "expected red G <= 30, got {}",
            pixels[center_idx + 1]
        );
        assert!(
            pixels[center_idx + 2] <= 30,
            "expected red B <= 30, got {}",
            pixels[center_idx + 2]
        );
        assert_eq!(pixels[center_idx + 3], 255);

        // Near right edge (638, 20) maps to doc (0.624, 0.153) -> TR Green quadrant
        let tr_idx = ((20 * 640 + 638) as usize) * 4;
        assert!(
            pixels[tr_idx + 1] >= 230,
            "expected green G >= 230, got {}",
            pixels[tr_idx + 1]
        );
        assert!(
            pixels[tr_idx] <= 30,
            "expected green R <= 30, got {}",
            pixels[tr_idx]
        );
    }

    #[test]
    fn glyph_5x7_covers_all_printable_ascii_and_spanish() {
        let blank = glyph_5x7(' ');
        assert_eq!(blank, [0; 7]);
        let fallback = glyph_5x7('\u{2603}'); // snowman not in table -> fallback box
        for byte in 0x21u8..=0x7Eu8 {
            let ch = byte as char;
            assert_ne!(
                glyph_5x7(ch),
                fallback,
                "missing glyph for ASCII '{ch}' (0x{byte:02x})"
            );
        }
        for ch in [
            'á', 'é', 'í', 'ó', 'ú', 'Á', 'É', 'Í', 'Ó', 'Ú', 'ñ', 'Ñ', '¿', '¡',
        ] {
            assert_ne!(glyph_5x7(ch), fallback, "missing Spanish glyph '{ch}'");
        }
    }

    #[test]
    fn render_board_modes_and_grids_verify_exact_rgb() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 256, 256, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut renderer = SoftwareTiledRenderer::new(256, 256);

        let pixel_at = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
            let i = ((y * 256 + x) as usize) * 4;
            [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
        };

        // Transparent + Blank -> [0, 0, 0, 0]
        engine.mark_all_dirty();
        renderer.render_incremental(&mut engine);
        assert_eq!(pixel_at(&renderer.rgba_buf, 16, 16), [0, 0, 0, 0]);

        // Whiteboard + Blank -> [250, 251, 254, 255]
        engine.set_board_mode(BoardMode::Whiteboard);
        renderer.render_incremental(&mut engine);
        assert_eq!(pixel_at(&renderer.rgba_buf, 16, 16), [250, 251, 254, 255]);

        // Whiteboard + Ruled -> horizontal line at y=32, vertical x=32 remains background
        engine.set_grid_style(GridStyle::Ruled);
        renderer.render_incremental(&mut engine);
        assert_ne!(pixel_at(&renderer.rgba_buf, 16, 32), [250, 251, 254, 255]);
        assert_eq!(pixel_at(&renderer.rgba_buf, 32, 16), [250, 251, 254, 255]);

        // Whiteboard + Grid -> both horizontal (16, 32) and vertical (32, 16) drawn
        engine.set_grid_style(GridStyle::Grid);
        renderer.render_incremental(&mut engine);
        assert_ne!(pixel_at(&renderer.rgba_buf, 16, 32), [250, 251, 254, 255]);
        assert_ne!(pixel_at(&renderer.rgba_buf, 32, 16), [250, 251, 254, 255]);

        // Blackboard + Dots -> bg [18, 22, 29, 255], dot at (32, 32), empty at (16, 32)
        engine.set_board_mode(BoardMode::Blackboard);
        engine.set_grid_style(GridStyle::Dots);
        renderer.render_incremental(&mut engine);
        assert_eq!(pixel_at(&renderer.rgba_buf, 16, 16), [18, 22, 29, 255]);
        assert_eq!(pixel_at(&renderer.rgba_buf, 16, 32), [18, 22, 29, 255]);
        assert_ne!(pixel_at(&renderer.rgba_buf, 32, 32), [18, 22, 29, 255]);
    }

    #[test]
    fn render_shapes_dashed_dotted_arrow_unfilled_rect_and_ellipse() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut renderer = SoftwareTiledRenderer::new(640, 360);

        // Dashed Line at y=0.15 (py=54)
        engine.doc.shapes.push(ShapeItem {
            id: 1,
            kind: ShapeKind::Line,
            color: ColorRgba::CORAL_RED,
            width_dip: 8.0,
            start: (0.1, 0.15),
            end: (0.8, 0.15),
            filled: false,
            style: StrokeStyleKind::Dashed,
            bounds: Aabb2D::from_points(0.1, 0.15, 0.8, 0.15),
            ..Default::default()
        });
        // Dotted Line at y=0.30 (py=108)
        engine.doc.shapes.push(ShapeItem {
            id: 2,
            kind: ShapeKind::Line,
            color: ColorRgba::BLUE_ACCENT,
            width_dip: 8.0,
            start: (0.1, 0.30),
            end: (0.8, 0.30),
            filled: false,
            style: StrokeStyleKind::Dotted,
            bounds: Aabb2D::from_points(0.1, 0.30, 0.8, 0.30),
            ..Default::default()
        });
        // Arrow from (0.1, 0.5) to (0.4, 0.5) -> (64, 180) to (256, 180)
        engine.doc.shapes.push(ShapeItem {
            id: 3,
            kind: ShapeKind::Arrow,
            color: ColorRgba::EMERALD,
            width_dip: 4.0,
            start: (0.1, 0.5),
            end: (0.4, 0.5),
            filled: false,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.1, 0.5, 0.4, 0.5),
            ..Default::default()
        });
        // Unfilled Rect (0.55, 0.45) to (0.75, 0.70)
        engine.doc.shapes.push(ShapeItem {
            id: 4,
            kind: ShapeKind::Rect,
            color: ColorRgba::AMBER,
            width_dip: 4.0,
            start: (0.55, 0.45),
            end: (0.75, 0.70),
            filled: false,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.55, 0.45, 0.75, 0.70),
            ..Default::default()
        });
        // Unfilled Ellipse (0.78, 0.45) to (0.95, 0.70)
        engine.doc.shapes.push(ShapeItem {
            id: 5,
            kind: ShapeKind::Ellipse,
            color: ColorRgba::CHALK_WHITE,
            width_dip: 4.0,
            start: (0.78, 0.45),
            end: (0.95, 0.70),
            filled: false,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.78, 0.45, 0.95, 0.70),
            ..Default::default()
        });

        engine.mark_all_dirty();
        renderer.render_incremental(&mut engine);
        let (_, _, pixels) = decode_png_rgba(&renderer.export_png_bytes().unwrap());
        let alpha_at = |x: u32, y: u32| -> u8 { pixels[((y * 640 + x) as usize) * 4 + 3] };

        // Dashed line has both ink and alpha == 0 gaps
        let dashed_ink = (70..500).filter(|&x| alpha_at(x, 54) > 0).count();
        let dashed_gaps = (70..500).filter(|&x| alpha_at(x, 54) == 0).count();
        assert!(dashed_ink > 50 && dashed_gaps > 50);

        // Dotted line has both dots and alpha == 0 gaps
        let dotted_ink = (70..500).filter(|&x| alpha_at(x, 108) > 0).count();
        let dotted_gaps = (70..500).filter(|&x| alpha_at(x, 108) == 0).count();
        assert!(dotted_ink > 20 && dotted_gaps > 100);

        // Arrow shaft + arrowhead wings
        assert!(alpha_at(160, 180) > 200);
        let wing_ink = count_nonzero_pixels_in_rect(&pixels, 640, 240, 170, 258, 190);
        assert!(wing_ink > 20);

        // Unfilled Rect: edge inked, center transparent (alpha == 0)
        assert!(alpha_at((0.55 * 640.0) as u32, (0.575 * 360.0) as u32) > 200);
        assert_eq!(alpha_at((0.65 * 640.0) as u32, (0.575 * 360.0) as u32), 0);

        // Unfilled Ellipse: perimeter inked, center transparent (alpha == 0)
        assert!(alpha_at((0.95 * 640.0) as u32, (0.575 * 360.0) as u32) > 200);
        assert_eq!(alpha_at((0.865 * 640.0) as u32, (0.575 * 360.0) as u32), 0);
    }

    #[test]
    fn render_laser_halo_quality_tiers_highlighter_and_spotlight() {
        assert!(matches!(
            encode_rgba_png(0, 10, &[]),
            Err(RenderError::Png(_))
        ));

        // Laser halo wider at Q3Ultra than Q0LowLatency
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 256, 256, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        engine.active_tool = ToolKind::Laser;
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.5, 0.8, 1_000),
        );
        for i in 1..20 {
            let x = 0.2 + (i as f32) * 0.03;
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Move,
                PointSample::new(x, 0.5, 0.8, 1_000 + (i as u64) * 10_000),
            );
        }
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.8, 0.5, 0.8, 220_000),
        );

        let mut r_q3 = SoftwareTiledRenderer::new(256, 256);
        engine.mark_all_dirty();
        r_q3.render_incremental(&mut engine);
        let q3_col = count_nonzero_pixels_in_rect(&r_q3.rgba_buf, 256, 128, 0, 129, 256);

        engine.set_on_battery(true); // forces Q0LowLatency
        assert_eq!(engine.quality_tier(), QualityTier::Q0LowLatency);
        let mut r_q0 = SoftwareTiledRenderer::new(256, 256);
        r_q0.render_incremental(&mut engine);
        let q0_col = count_nonzero_pixels_in_rect(&r_q0.rgba_buf, 256, 128, 0, 129, 256);
        assert!(q0_col > 0, "expected core laser stroke pixels at x=128");
        assert!(
            q3_col > q0_col,
            "expected Q3Ultra laser halo ({q3_col}) wider than Q0LowLatency ({q0_col})"
        );

        // Highlighter PNG unpremultiplied RGB + alpha check
        let mut hl_engine = CapInkEngine::new(mon, EngineConfig::default());
        hl_engine.doc.strokes.push(Stroke {
            id: 1,
            tool: ToolKind::Highlighter,
            color: ColorRgba::HIGHLIGHT_YELLOW, // 0xFA, 0xCC, 0x15, 0x88
            base_width_dip: 20.0,
            points: vec![
                PointSample::new(0.2, 0.5, 1.0, 0),
                PointSample::new(0.8, 0.5, 1.0, 1_000),
            ],
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.2, 0.5, 0.8, 0.5),
            chunks: Vec::new(),
            ..Default::default()
        });
        let mut hl_renderer = SoftwareTiledRenderer::new(256, 256);
        hl_engine.mark_all_dirty();
        hl_renderer.render_incremental(&mut hl_engine);
        let (_, _, hl_px) = decode_png_rgba(&hl_renderer.export_png_bytes().unwrap());
        let c = ((128 * 256 + 128) as usize) * 4;
        assert!((i16::from(hl_px[c]) - 0xFA).abs() <= 3);
        assert!((i16::from(hl_px[c + 1]) - 0xCC).abs() <= 3);
        assert!((i16::from(hl_px[c + 2]) - 0x15).abs() <= 3);
        assert!((i16::from(hl_px[c + 3]) - 0x88).abs() <= 2);

        // Spotlight center un-darkened vs corner darkened by vignette
        let mut sp_engine = CapInkEngine::new(mon, EngineConfig::default());
        sp_engine.set_board_mode(BoardMode::Whiteboard);
        sp_engine.spotlight_pos = Some((0.5, 0.5));
        let mut sp_renderer = SoftwareTiledRenderer::new(256, 256);
        sp_renderer.render_incremental(&mut sp_engine);
        let center = ((128 * 256 + 128) as usize) * 4;
        let corner = ((5 * 256 + 5) as usize) * 4;
        assert_eq!(
            &sp_renderer.rgba_buf[center..center + 4],
            &[250, 251, 254, 255]
        );
        assert!(sp_renderer.rgba_buf[corner] < 130);
    }

    #[test]
    fn render_markdown_code_card_headings_bullets_and_zoomed_quadrant_frozen_frame() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 480, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        engine.active_color = ColorRgba::CHALK_WHITE;
        engine.add_text_block(
            (0.1, 0.1),
            14.0,
            "# H1\n## H2\n### H3\n- Item\n```\nlet x = 1;\n```".to_owned(),
        );
        let mut renderer = SoftwareTiledRenderer::new(640, 480);
        renderer.render_incremental(&mut engine);

        // Headings + bullets produce ink pixels near (64..200, 48..140)
        let head_ink = count_nonzero_pixels_in_rect(&renderer.rgba_buf, 640, 60, 45, 200, 145);
        assert!(
            head_ink > 50,
            "expected heading/bullet pixels, got {head_ink}"
        );

        // Fenced code block renders dark card background (RGB 22, 27, 34)
        let mut dark_card_pixels = 0usize;
        for py in 120..220 {
            for px in 60..240 {
                let i = ((py * 640 + px) as usize) * 4;
                let a = renderer.rgba_buf[i + 3];
                if a >= 180
                    && renderer.rgba_buf[i] <= 30
                    && renderer.rgba_buf[i + 1] <= 35
                    && renderer.rgba_buf[i + 2] <= 45
                {
                    dark_card_pixels += 1;
                }
            }
        }
        assert!(
            dark_card_pixels > 200,
            "expected markdown code card background pixels, got {dark_card_pixels}"
        );

        // Zoomed 4-quadrant frozen frame centered at (0.75, 0.75) -> center samples BR White
        let mut z_engine = CapInkEngine::new(mon, EngineConfig::default());
        z_engine.set_board_mode(BoardMode::FrozenScreen);
        let mut frozen_rgba = Vec::with_capacity(4 * 4 * 4);
        for y in 0..4 {
            for x in 0..4 {
                let px = match (x < 2, y < 2) {
                    (true, true) => [240, 20, 20, 255],
                    (false, true) => [20, 240, 20, 255],
                    (true, false) => [20, 20, 240, 255],
                    (false, false) => [240, 240, 240, 255],
                };
                frozen_rgba.extend_from_slice(&px);
            }
        }
        z_engine.set_frozen_frame(Some(FrozenFrame {
            width: 4,
            height: 4,
            rgba: frozen_rgba,
        }));
        z_engine.set_zoom(2.0, (0.75, 0.75));
        let mut z_renderer = SoftwareTiledRenderer::new(640, 480);
        z_renderer.render_incremental(&mut z_engine);

        // Center (320, 240) maps to doc (0.625, 0.625) -> BR White
        let c = ((240 * 640 + 320) as usize) * 4;
        assert!(z_renderer.rgba_buf[c] >= 230);
        assert!(z_renderer.rgba_buf[c + 1] >= 230);
        assert!(z_renderer.rgba_buf[c + 2] >= 230);

        // Top-left (2, 2) maps to doc (0.376, 0.377) -> TL Red
        let tl = ((2 * 640 + 2) as usize) * 4;
        assert!(z_renderer.rgba_buf[tl] >= 230);
        assert!(z_renderer.rgba_buf[tl + 1] <= 30);
        assert!(z_renderer.rgba_buf[tl + 2] <= 30);
    }

    #[test]
    fn resize_shrink_reclaims_buffer_and_streaming_png_roundtrips_and_stack_digits() {
        let mut buf = [0u8; 12];
        assert_eq!(format_u32_stack(0, &mut buf), "0");
        assert_eq!(format_u32_stack(7, &mut buf), "7");
        assert_eq!(format_u32_stack(42, &mut buf), "42");
        assert_eq!(format_u32_stack(u32::MAX, &mut buf), "4294967295");

        let mut renderer = SoftwareTiledRenderer::new(1920, 1080);
        let large_cap = renderer.rgba_buf.capacity();
        assert!(large_cap >= 1920 * 1080 * 4);
        renderer.resize(320, 180);
        let small_cap = renderer.rgba_buf.capacity();
        assert!(
            small_cap < large_cap / 2,
            "expected shrink_to_fit to reclaim capacity: {small_cap} vs {large_cap}"
        );

        // Multi-row streaming PNG decode check (transparent, semi-transparent, opaque)
        let premul = vec![
            0, 0, 0, 0, // (0,0) transparent
            100, 50, 25, 128, // (1,0) semi-transparent
            200, 150, 100, 255, // (0,1) opaque
            64, 0, 128, 128, // (1,1) semi-transparent
        ];
        let png_bytes = encode_rgba_png(2, 2, &premul).unwrap();
        let (w, h, decoded) = decode_png_rgba(&png_bytes);
        assert_eq!((w, h), (2, 2));
        assert_eq!(&decoded[0..4], &[0, 0, 0, 0]);
        assert!((i16::from(decoded[4]) - 199).abs() <= 2);
        assert!((i16::from(decoded[5]) - 100).abs() <= 2);
        assert!((i16::from(decoded[6]) - 50).abs() <= 2);
        assert_eq!(decoded[7], 128);
        assert_eq!(&decoded[8..12], &[200, 150, 100, 255]);
        assert!((i16::from(decoded[12]) - 127).abs() <= 2);
        assert_eq!(decoded[13], 0);
        assert!((i16::from(decoded[14]) - 255).abs() <= 2);
        assert_eq!(decoded[15], 128);

        assert!(matches!(
            encode_rgba_png(2, 2, &[0u8; 8]),
            Err(RenderError::Png(_))
        ));
    }

    #[test]
    fn surface_renderer_trait_bright_badge_contrast_and_configured_spotlight() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 256, 256, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut app_cfg = capink_core::config::AppConfig::default();
        app_cfg.canvas.spotlight.radius_norm = 0.25;
        app_cfg.canvas.spotlight.dim_opacity = 0.8;
        engine.apply_app_config(&app_cfg);

        // Bright CHALK_WHITE step badge must render dark INK_BLACK digits inside its circle.
        engine.active_color = ColorRgba::CHALK_WHITE;
        engine.active_tool = ToolKind::StepBadge;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.5, 0.5, 0.5, 1_000),
        );

        let mut renderer = SoftwareTiledRenderer::new(256, 256);
        let surface: &mut dyn SurfaceRenderer = &mut renderer;
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        assert!(!surface.render_if_dirty(&mut engine).unwrap());
        surface.resize(256, 256, 1.0).unwrap();
        surface.trim_memory();

        // Expect dark INK_BLACK pixels near center (128, 128) for digit "1" on CHALK_WHITE badge.
        let mut dark_digit_pixels = 0usize;
        for py in 118..=138 {
            for px in 118..=138 {
                let i = ((py * 256 + px) as usize) * 4;
                if renderer.rgba_buf[i + 3] == 255 && renderer.rgba_buf[i] < 60 {
                    dark_digit_pixels += 1;
                }
            }
        }
        assert!(
            dark_digit_pixels > 5,
            "expected dark INK_BLACK digit pixels on bright badge, got {dark_digit_pixels}"
        );

        // Configured spotlight dim_opacity = 0.8 -> alpha ~= 204 at corner (5, 5) on transparent canvas.
        engine.spotlight_pos = Some((0.5, 0.5));
        engine.mark_all_dirty();
        assert!(SurfaceRenderer::render_if_dirty(&mut renderer, &mut engine).unwrap());
        let corner = ((5 * 256 + 5) as usize) * 4;
        assert!(
            (i16::from(renderer.rgba_buf[corner + 3]) - 204).abs() <= 2,
            "expected corner alpha ~204, got {}",
            renderer.rgba_buf[corner + 3]
        );
    }

    #[test]
    fn overflow_nan_and_extreme_coords_terminate_without_panic_or_oom() {
        // 1. Dimension clamping in new() and resize() to 1..=16_384
        let mut r_clamped = SoftwareTiledRenderer::new(0, 0);
        assert_eq!(r_clamped.dimensions(), (1, 1));
        r_clamped.resize(16_385, 1);
        assert_eq!(r_clamped.dimensions(), (16_384, 1));
        r_clamped.resize(1, 16_385);
        assert_eq!(r_clamped.dimensions(), (1, 16_384));

        // 2. ZoomXform non-finite inputs fall back cleanly to identity (1.0, (0.5, 0.5))
        for bad in [
            ZoomXform::new(f32::NAN, (0.2, 0.3), 640, 360),
            ZoomXform::new(f32::INFINITY, (0.2, 0.3), 640, 360),
            ZoomXform::new(2.0, (f32::NAN, 0.5), 640, 360),
            ZoomXform::new(2.0, (0.5, f32::NEG_INFINITY), 640, 360),
        ] {
            assert!(bad.is_identity());
            assert_eq!(bad.scale.to_bits(), 1.0f32.to_bits());
            assert_eq!(bad.cx_norm.to_bits(), 0.5f32.to_bits());
            assert_eq!(bad.cy_norm.to_bits(), 0.5f32.to_bits());
        }

        // 3. u32::MAX frozen frame overflow in clear_rect_for_mode must not panic or OOB read
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 128, 128, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        engine.set_board_mode(BoardMode::FrozenScreen);
        engine.set_frozen_frame(Some(FrozenFrame {
            width: u32::MAX,
            height: 2,
            rgba: vec![255; 16],
        }));
        let mut renderer = SoftwareTiledRenderer::new(128, 128);
        let stats = renderer.render_incremental(&mut engine);
        assert!(stats.repainted_tiles > 0);
        assert!(renderer.rgba_buf.iter().all(|&b| b == 0));

        // 4. 1e36, 1e18, NaN, and Infinity Dashed and Dotted segments terminate cleanly
        let clip = DirtyRect {
            x: 0,
            y: 0,
            width: 128,
            height: 128,
        };
        for style in [StrokeStyleKind::Dashed, StrokeStyleKind::Dotted] {
            let mut acc = 0.0f32;
            renderer.draw_styled_segment_clipped(
                0.0,
                64.0,
                1e36,
                64.0,
                2.0,
                ColorRgba::CORAL_RED,
                style,
                &mut acc,
                clip,
                true,
            );
            renderer.draw_styled_segment_clipped(
                0.0,
                64.0,
                1e18,
                64.0,
                2.0,
                ColorRgba::CORAL_RED,
                style,
                &mut acc,
                clip,
                true,
            );
            renderer.draw_styled_segment_clipped(
                f32::NAN,
                64.0,
                64.0,
                64.0,
                2.0,
                ColorRgba::CORAL_RED,
                style,
                &mut acc,
                clip,
                true,
            );
            renderer.draw_styled_segment_clipped(
                0.0,
                64.0,
                64.0,
                64.0,
                f32::NAN,
                ColorRgba::CORAL_RED,
                style,
                &mut acc,
                clip,
                true,
            );
            // Huge dist_acc triggers next_s <= s float precision stall guard
            let mut huge_acc = 1e12f32;
            renderer.draw_styled_segment_clipped(
                0.0,
                64.0,
                100.0,
                64.0,
                2.0,
                ColorRgba::CORAL_RED,
                style,
                &mut huge_acc,
                clip,
                true,
            );
        }

        // 5. Huge font_size_dip, huge coords, and NaN shapes/strokes/text/badges/zoom without panic/OOM
        engine.set_board_mode(BoardMode::Transparent);
        engine.set_zoom(f32::NAN, (f32::NAN, 0.5));
        engine.doc.strokes.push(Stroke {
            id: 10,
            tool: ToolKind::Pen,
            color: ColorRgba::BLUE_ACCENT,
            base_width_dip: f32::NAN,
            points: vec![
                PointSample::new(f32::NAN, 0.5, 0.5, 0),
                PointSample::new(1e36, 0.5, 0.5, 1),
            ],
            fading: false,
            opacity: f32::NAN,
            created_at_us: 0,
            style: StrokeStyleKind::Dashed,
            bounds: Aabb2D::EMPTY,
            chunks: Vec::new(),
            ..Default::default()
        });
        engine.doc.shapes.push(ShapeItem {
            id: 11,
            kind: ShapeKind::Rect,
            color: ColorRgba::EMERALD,
            width_dip: f32::NAN,
            start: (f32::NAN, 0.1),
            end: (0.9, 0.9),
            filled: true,
            style: StrokeStyleKind::Dotted,
            bounds: Aabb2D::EMPTY,
            ..Default::default()
        });
        engine.doc.texts.push(TextItem {
            id: 12,
            pos: (0.1, 0.1),
            font_size_dip: 1e30,
            color: ColorRgba::CHALK_WHITE,
            markdown: "# Huge\n- Bullet\n```\ncode\n```".to_owned(),
            bounds: Aabb2D::EMPTY,
            ..Default::default()
        });
        engine.doc.texts.push(TextItem {
            id: 13,
            pos: (1e20, 1e20),
            font_size_dip: f32::MAX,
            color: ColorRgba::CHALK_WHITE,
            markdown: "Far away text".to_owned(),
            bounds: Aabb2D::EMPTY,
            ..Default::default()
        });
        engine.doc.texts.push(TextItem {
            id: 14,
            pos: (f32::NAN, 0.2),
            font_size_dip: f32::NAN,
            color: ColorRgba::CHALK_WHITE,
            markdown: "NaN text".to_owned(),
            bounds: Aabb2D::EMPTY,
            ..Default::default()
        });
        engine.doc.steps.push(StepBadgeItem {
            id: 15,
            number: 99,
            pos: (0.5, 0.5),
            radius_dip: 1e30,
            color: ColorRgba::BLUE_ACCENT,
            ..Default::default()
        });
        engine.doc.steps.push(StepBadgeItem {
            id: 16,
            number: 1,
            pos: (f32::NAN, 0.5),
            radius_dip: f32::NAN,
            color: ColorRgba::BLUE_ACCENT,
            ..Default::default()
        });
        engine.mark_all_dirty();
        let _ = renderer.render_incremental(&mut engine);

        let xform = ZoomXform::new(1.0, (0.5, 0.5), 128, 128);
        for (pos, font_size) in [
            ((0.2, 0.2), 1e30f32),
            ((1e20, 1e20), f32::MAX),
            ((f32::NAN, 0.2), f32::NAN),
        ] {
            let session = ActiveTextSession {
                pos,
                buffer: "Hi\nNext".to_owned(),
                font_size_dip: font_size,
                color: ColorRgba::CHALK_WHITE,
                cursor_char_idx: 2,
                ..Default::default()
            };
            renderer.draw_active_text_session_clipped(&session, clip, 1.0, xform);
        }
    }

    #[test]
    fn parallel_multi_core_tile_rasterizer_matches_single_threaded_byte_for_byte() {
        use capink_core::{
            BoardMode, MonitorId, MonitorRect, PenButton, PointerPhase, PointerSource,
        };

        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let make_scene = || {
            let mut eng = CapInkEngine::new(mon, capink_core::EngineConfig::default());
            eng.doc.mode = BoardMode::Blackboard;
            eng.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Down,
                capink_core::PointSample::new(0.1, 0.2, 0.4, 0),
            );
            eng.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Move,
                capink_core::PointSample::new(0.85, 0.78, 0.9, 10_000),
            );
            eng.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Up,
                capink_core::PointSample::new(0.92, 0.84, 0.6, 20_000),
            );
            eng.doc.shapes.push(ShapeItem {
                id: 90,
                kind: ShapeKind::Arrow,
                color: ColorRgba::EMERALD,
                width_dip: 4.0,
                start: (0.2, 0.8),
                end: (0.75, 0.2),
                filled: false,
                style: StrokeStyleKind::Solid,
                bounds: Aabb2D::from_points(0.2, 0.2, 0.75, 0.8),
                ..Default::default()
            });
            eng.doc.texts.push(TextItem {
                id: 91,
                pos: (0.3, 0.3),
                font_size_dip: 18.0,
                color: ColorRgba::CHALK_WHITE,
                markdown: "# Multi-Core\n- Exact tile parity".to_owned(),
                bounds: Aabb2D::from_points(0.3, 0.3, 0.7, 0.5),
                ..Default::default()
            });
            eng.doc.steps.push(StepBadgeItem {
                id: 92,
                number: 1,
                pos: (0.5, 0.5),
                radius_dip: 16.0,
                color: ColorRgba::BLUE_ACCENT,
                ..Default::default()
            });
            eng.spotlight_pos = Some((0.5, 0.5));
            eng.mark_all_dirty();
            eng
        };

        let mut e1 = make_scene();
        let mut r1 = SoftwareTiledRenderer::new(1280, 720);
        r1.set_max_threads(1);
        let s1 = r1.render_incremental(&mut e1);

        let mut e4 = make_scene();
        let mut r4 = SoftwareTiledRenderer::new(1280, 720);
        r4.set_max_threads(4);
        let s4 = r4.render_incremental(&mut e4);

        let mut e32 = make_scene();
        let mut r32 = SoftwareTiledRenderer::new(1280, 720);
        r32.set_max_threads(32);
        let s32 = r32.render_incremental(&mut e32);

        assert!(s1.repainted_tiles >= 15);
        assert_eq!(s1, s4);
        assert_eq!(s1, s32);
        assert_eq!(r1.rgba_buf, r4.rgba_buf);
        assert_eq!(r1.rgba_buf, r32.rgba_buf);
    }

    #[test]
    fn stroke_width_is_clamped_so_culling_pads_stay_finite() {
        assert_eq!(
            clamp_stroke_width_dip(f32::MAX),
            capink_core::model::MAX_STROKE_WIDTH_DIP
        );
        assert_eq!(clamp_stroke_width_dip(-3.0), 0.0);
        assert_eq!(clamp_stroke_width_dip(f32::INFINITY), 4.0);
        assert_eq!(clamp_stroke_width_dip(f32::NAN), 4.0);
        assert_eq!(clamp_stroke_width_dip(12.0), 12.0);
        // The pad derived from an absurd width is bounded and finite.
        let pad = clamp_stroke_width_dip(f32::MAX) * 0.5 * 1.25 * 2.0 * 8.0 + 4.0;
        assert!(pad.is_finite() && pad < 100_000.0);
    }

    /// #119 through the real render path: a corner highlighter/pen pile with `f32::MAX` width must
    /// paint exactly like the widest width a user can create, not flood every tile.
    #[test]
    fn huge_stroke_width_renders_like_max_legit_width_through_render_path() {
        use capink_core::{BoardMode, MonitorId, MonitorRect};

        let mon = MonitorRect::new(MonitorId(1), 0, 0, 512, 512, 1.0).unwrap();
        let render_with = |width: f32| {
            let mut eng = CapInkEngine::new(mon, EngineConfig::default());
            eng.doc.mode = BoardMode::Transparent;
            for i in 0..200u64 {
                let tool = if i % 2 == 0 {
                    ToolKind::Highlighter
                } else {
                    ToolKind::Pen
                };
                let mut stroke = Stroke {
                    id: i + 1,
                    tool,
                    color: ColorRgba::BLUE_ACCENT,
                    base_width_dip: width,
                    points: vec![
                        PointSample::new(0.0, 0.0, 1.0, 0),
                        PointSample::new(0.01, 0.01, 1.0, 1_000),
                    ],
                    fading: false,
                    opacity: 1.0,
                    created_at_us: 0,
                    ..Default::default()
                };
                stroke.recompute_bounds();
                eng.doc.strokes.push(stroke);
            }
            eng.mark_all_dirty();
            let mut renderer = SoftwareTiledRenderer::new(512, 512);
            renderer.set_max_threads(1);
            renderer.render_incremental(&mut eng);
            renderer.rgba_buf
        };

        let legit = render_with(capink_core::model::MAX_STROKE_WIDTH_DIP);
        let huge = render_with(f32::MAX);
        let painted = huge.iter().skip(3).step_by(4).filter(|a| **a > 0).count();
        assert!(
            painted < 512 * 512 / 8,
            "f32::MAX width flooded {painted} px of a 512x512 surface"
        );
        assert_eq!(huge, legit);
    }

    /// #186 through the real render path: a corner shape with `2e38`/`f32::MAX` width must paint
    /// exactly like the widest width a user can create and stay inside its corner tiles.
    #[test]
    fn huge_shape_width_renders_like_max_legit_width_and_stays_in_corner() {
        use capink_core::{BoardMode, MonitorId, MonitorRect};

        let mon = MonitorRect::new(MonitorId(1), 0, 0, 512, 512, 1.0).unwrap();
        let render_with = |width: f32, kind: ShapeKind| {
            let mut eng = CapInkEngine::new(mon, EngineConfig::default());
            eng.doc.mode = BoardMode::Transparent;
            eng.doc.shapes.push(ShapeItem {
                id: 1,
                kind,
                color: ColorRgba::CORAL_RED,
                width_dip: width,
                start: (0.02, 0.02),
                end: (0.12, 0.10),
                filled: false,
                style: StrokeStyleKind::Solid,
                opacity: 1.0,
                bounds: Aabb2D::from_points(0.02, 0.02, 0.12, 0.10),
                ..Default::default()
            });
            eng.mark_all_dirty();
            let mut renderer = SoftwareTiledRenderer::new(512, 512);
            renderer.set_max_threads(1);
            renderer.render_incremental(&mut eng);
            renderer.rgba_buf
        };

        for kind in [ShapeKind::Ellipse, ShapeKind::Arrow, ShapeKind::Rect] {
            let legit = render_with(capink_core::model::MAX_STROKE_WIDTH_DIP, kind);
            assert_eq!(render_with(2e38, kind), legit);
            assert_eq!(render_with(f32::MAX, kind), legit);
            let painted = legit.iter().skip(3).step_by(4).filter(|a| **a > 0).count();
            assert!(
                painted > 0 && painted < 512 * 512 / 4,
                "kind={kind:?} painted {painted} px"
            );
            let far_tile_ink = (0..512u32)
                .flat_map(|y| (0..512u32).map(move |x| (x, y)))
                .filter(|&(x, y)| {
                    (x >= 256 || y >= 256) && legit[((y * 512 + x) * 4 + 3) as usize] > 0
                })
                .count();
            assert_eq!(far_tile_ink, 0, "kind={kind:?} touched far tile");
        }
    }

    #[test]
    fn loaded_json_extremes_render_like_clamped_legit_board() {
        use capink_core::{BoardMode, MonitorId, MonitorRect};

        let mon = MonitorRect::new(MonitorId(1), 0, 0, 512, 512, 1.0).unwrap();
        let render_raw = |shape_w: &str, font: &str, radius: &str| {
            let raw = format!(
                r#"{{"schema_version":1,"monitor":{{"id":1,"x":0,"y":0,"width":512,"height":512,"dpi_scale":1.0}},"shapes":[{{"id":1,"kind":"Ellipse","color":{{"r":255,"g":90,"b":90,"a":255}},"width_dip":{shape_w},"start":[0.02,0.02],"end":[0.12,0.10],"filled":false}}],"texts":[{{"id":2,"color":{{"r":255,"g":255,"b":255,"a":255}},"pos":[0.5,0.5],"font_size_dip":{font},"markdown":"Hi"}}],"steps":[{{"id":3,"number":1,"pos":[0.8,0.8],"color":{{"r":79,"g":124,"b":255,"a":255}},"radius_dip":{radius}}}]}}"#
            );
            let mut eng = CapInkEngine::new(mon, EngineConfig::default());
            eng.doc.mode = BoardMode::Transparent;
            eng.load_json(&raw).unwrap();
            let mut renderer = SoftwareTiledRenderer::new(512, 512);
            renderer.set_max_threads(1);
            let stats = renderer.render_incremental(&mut eng);
            assert!(stats.repainted_tiles > 0);
            renderer.rgba_buf
        };
        let legit = render_raw("128.0", "128.0", "64.0");
        assert_eq!(render_raw("1e30", "1e30", "1e30"), legit);
        assert_eq!(render_raw("2e38", "2e38", "2e38"), legit);
    }

    #[test]
    fn tile_worker_panic_falls_back_to_serial_repaint_instead_of_aborting() {
        use capink_core::{
            BoardMode, MonitorId, MonitorRect, PenButton, PointerPhase, PointerSource,
        };

        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let make_scene = || {
            let mut eng = CapInkEngine::new(mon, capink_core::EngineConfig::default());
            eng.doc.mode = BoardMode::Blackboard;
            for (phase, x, y, t) in [
                (PointerPhase::Down, 0.1, 0.2, 0),
                (PointerPhase::Move, 0.85, 0.78, 10_000),
                (PointerPhase::Up, 0.92, 0.84, 20_000),
            ] {
                eng.handle_pointer(
                    PointerSource::Pen,
                    PenButton::Primary,
                    phase,
                    capink_core::PointSample::new(x, y, 0.7, t),
                );
            }
            eng.mark_all_dirty();
            eng
        };

        let mut reference_engine = make_scene();
        let mut reference = SoftwareTiledRenderer::new(1280, 720);
        reference.set_max_threads(1);
        reference.render_incremental(&mut reference_engine);

        let mut engine = make_scene();
        let mut renderer = SoftwareTiledRenderer::new(1280, 720);
        renderer.set_max_threads(4);
        TEST_PANIC_ENGINE_ADDR.store(&engine as *const CapInkEngine as usize, Ordering::SeqCst);
        let stats = renderer.render_incremental(&mut engine);

        assert_eq!(renderer.tile_panic_count(), 1);
        assert!(stats.repainted_tiles >= 15);
        assert_eq!(renderer.rgba_buf, reference.rgba_buf);
    }

    #[test]
    fn exhaustive_div255_round_and_incremental_vs_full_prng_parity() {
        use capink_core::{
            BoardMode, MonitorId, MonitorRect, PenButton, PointerPhase, PointerSource,
        };

        // 1. Exhaustive verification over all 0..=65025 inputs
        for v in 0..=65_025u32 {
            assert_eq!(u32::from(div255_round(v)), (v + 127) / 255, "v={v}");
        }

        // 2. Deterministic PRNG multi-stroke incremental vs cold full-frame parity
        let mut seed = 0x9E37_79B9_7F4A_7C15u64;
        let mut next_f32 = || -> f32 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            ((seed >> 40) as f32) / ((1u64 << 24) as f32)
        };

        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut eng = CapInkEngine::new(mon, EngineConfig::default());
        eng.set_board_mode(BoardMode::Blackboard);
        let mut inc_r = SoftwareTiledRenderer::new(640, 360);
        let palette = ColorRgba::default_palette();

        let _ = inc_r.render_incremental(&mut eng);
        for s in 0..16u64 {
            eng.active_color = palette[(s as usize) % palette.len()];
            eng.active_tool = if s % 4 == 0 {
                ToolKind::Highlighter
            } else {
                ToolKind::Pen
            };
            let t0 = s * 100_000 + 1_000;
            let x0 = 0.08 + next_f32() * 0.84;
            let y0 = 0.08 + next_f32() * 0.84;
            eng.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Down,
                capink_core::PointSample::new(x0, y0, 0.5, t0),
            );
            for m in 1..=3 {
                let x = (x0 + (next_f32() - 0.5) * 0.2).clamp(0.05, 0.95);
                let y = (y0 + (next_f32() - 0.5) * 0.2).clamp(0.05, 0.95);
                eng.handle_pointer(
                    PointerSource::Pen,
                    PenButton::Primary,
                    PointerPhase::Move,
                    capink_core::PointSample::new(x, y, 0.7, t0 + m * 5_000),
                );
            }
            let xe = (x0 + (next_f32() - 0.5) * 0.2).clamp(0.05, 0.95);
            let ye = (y0 + (next_f32() - 0.5) * 0.2).clamp(0.05, 0.95);
            eng.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Up,
                capink_core::PointSample::new(xe, ye, 0.8, t0 + 25_000),
            );
            let _ = inc_r.render_incremental(&mut eng);
        }

        let mut full_r = SoftwareTiledRenderer::new(640, 360);
        eng.mark_all_dirty();
        let _ = full_r.render_incremental(&mut eng);
        assert_eq!(inc_r.rgba_buf, full_r.rgba_buf);
    }

    #[test]
    fn render_redact_timer_ripples_loupe_rainbow_and_action_hud_pixels() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut eng = CapInkEngine::new(mon, EngineConfig::default());
        eng.set_board_mode(BoardMode::Blackboard);
        eng.active_tool = ToolKind::Redact;
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            capink_core::PointSample::new(0.1, 0.1, 0.5, 10_000),
        );
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            capink_core::PointSample::new(0.3, 0.3, 0.5, 20_000),
        );
        eng.toggle_timer(20_000);
        eng.click_ripples_enabled = true;
        eng.emit_click_ripple(0.5, 0.5, PenButton::Primary, 20_000);
        eng.toggle_loupe();
        eng.set_loupe_pos(0.2, 0.7);
        eng.push_action_hud("Break Timer", 20_000);

        let mut r = SoftwareTiledRenderer::new(640, 360);
        eng.mark_all_dirty();
        let stats = r.render_incremental(&mut eng);
        assert!(stats.repainted_tiles >= 4);

        // Redact box center at (128, 72) painted slate mosaic over blackboard [18,22,29]
        let ridx = ((72 * 640 + 128) as usize) * 4;
        assert_ne!(&r.rgba_buf[ridx..ridx + 4], &[18, 22, 29, 255]);

        // Timer HUD center at (0.86*640=550, 0.08*360=28) is painted
        let tidx = ((28 * 640 + 550) as usize) * 4;
        assert_ne!(&r.rgba_buf[tidx..tidx + 4], &[18, 22, 29, 255]);

        // Loupe center at (0.2*640=128, 0.7*360=252) shows crosshair/lens tint
        let lidx = ((252 * 640 + 128) as usize) * 4;
        assert_ne!(&r.rgba_buf[lidx..lidx + 4], &[18, 22, 29, 255]);
    }

    #[test]
    fn render_showcase_scene_png() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1440, 810, 1.0).unwrap();
        let mut eng = CapInkEngine::new(mon, EngineConfig::default());
        eng.set_board_mode(BoardMode::Blackboard);
        eng.set_grid_style(GridStyle::Dots);

        // 1. Markdown / Code Architecture Card (top-left, safely within x < 0.45)
        eng.active_color = ColorRgba::CHALK_WHITE;
        eng.add_text_block(
            (0.055, 0.08),
            18.0,
            "# CapInk Native Rust Overlay\n- 256x256 Dirty Tiles (0% Idle)\n- Direct2D + AVX2 Multi-Core\n```rust\nfn take_dirty(g: &mut TileGrid) {\n    blit_dirty(g.take_tiles());\n}\n```"
                .to_owned(),
        );

        // 2. Highlighter sweep across bullet text
        eng.active_tool = ToolKind::Highlighter;
        eng.active_color = ColorRgba::HIGHLIGHT_YELLOW;
        for i in 0..=8 {
            let t = i as f32 / 8.0;
            let x = 0.07 + t * 0.25;
            let y = 0.142;
            let phase = match i {
                0 => PointerPhase::Down,
                8 => PointerPhase::Up,
                _ => PointerPhase::Move,
            };
            eng.handle_pointer(
                PointerSource::Mouse,
                PenButton::Primary,
                phase,
                capink_core::PointSample::new(x, y, 0.75, 10_000 + i as u64 * 8_000),
            );
        }

        // 3. Rainbow Ink multi-hue wave (7 touching Rainbow arcs across lower-left)
        eng.active_tool = ToolKind::Pen;
        eng.toggle_rainbow_ink();
        eng.rainbow_hue_deg = 0.0;
        eng.config.base_pen_width_dip = 6.0;
        let mut ts = 100_000u64;
        for seg_idx in 0..7usize {
            let t0 = seg_idx as f32 / 7.0;
            let t1 = (seg_idx + 1) as f32 / 7.0;
            for step in 0..=10usize {
                let s = step as f32 / 10.0;
                let t = t0 + (t1 - t0) * s;
                let x = 0.05 + t * 0.40;
                let y = 0.56 + (t * std::f32::consts::TAU * 1.4).sin() * 0.055;
                let phase = match step {
                    0 => PointerPhase::Down,
                    10 => PointerPhase::Up,
                    _ => PointerPhase::Move,
                };
                eng.handle_pointer(
                    PointerSource::Mouse,
                    PenButton::Primary,
                    phase,
                    capink_core::PointSample::new(x, y, 0.65 + 0.25 * s, ts),
                );
                ts += 16_000;
            }
            ts += 20_000;
        }
        eng.toggle_rainbow_ink();

        // 4. Translucent Filled + Dashed Cobalt Rectangle + Arrow pointer (top-right quadrant)
        eng.active_tool = ToolKind::Rect;
        eng.shape_filled = true;
        eng.stroke_style = StrokeStyleKind::Dashed;
        eng.active_color = ColorRgba::new(79, 124, 255, 58);
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            capink_core::PointSample::new(0.55, 0.14, 0.5, 450_000),
        );
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            capink_core::PointSample::new(0.92, 0.43, 0.5, 460_000),
        );
        eng.shape_filled = false;
        eng.stroke_style = StrokeStyleKind::Solid;

        eng.active_color = ColorRgba::CHALK_WHITE;
        eng.add_text_block(
            (0.58, 0.18),
            18.0,
            "# Real-Time Telemetry\n- 256x256 Dirty Tiles\n- Direct2D 60-480Hz+\n- Release: < 2.5 MiB"
                .to_owned(),
        );

        eng.active_tool = ToolKind::Arrow;
        eng.active_color = ColorRgba::CORAL_RED;
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            capink_core::PointSample::new(0.45, 0.28, 0.5, 470_000),
        );
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            capink_core::PointSample::new(0.54, 0.28, 0.5, 480_000),
        );

        // 5. Privacy Redact Mosaic block (bottom-right)
        eng.active_tool = ToolKind::Redact;
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            capink_core::PointSample::new(0.56, 0.54, 0.5, 490_000),
        );
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            capink_core::PointSample::new(0.92, 0.72, 0.5, 500_000),
        );

        // 6. Numbered Step Callouts (1, 2, 3) placed cleanly outside boxes
        eng.active_tool = ToolKind::StepBadge;
        for (idx, ((sx, sy), col)) in [
            ((0.03, 0.08), ColorRgba::EMERALD),
            ((0.55, 0.14), ColorRgba::AMBER),
            ((0.56, 0.54), ColorRgba::new(0x06, 0xB6, 0xD4, 0xFF)),
        ]
        .into_iter()
        .enumerate()
        {
            eng.active_color = col;
            eng.handle_pointer(
                PointerSource::Mouse,
                PenButton::Primary,
                PointerPhase::Down,
                capink_core::PointSample::new(sx, sy, 0.5, 520_000 + idx as u64 * 250_000),
            );
        }

        // 7. Timer HUD (04:42), Loupe lens, Click Ripple & Keylogger-Free Action HUD
        eng.toggle_timer(1_500_000);
        eng.tick(19_500_000);
        eng.toggle_loupe();
        eng.set_loupe_pos(0.22, 0.77);
        eng.click_ripples_enabled = true;
        eng.emit_click_ripple(0.49, 0.63, PenButton::Primary, 19_500_000);
        eng.tick(19_620_000);
        eng.keycast_config.enabled = true;
        eng.set_keycast_style(capink_core::KeyCastStyle::Keycap3D);
        eng.push_keycap("Ctrl+Alt+D", "Draw Mode", 19_620_000);

        let mut r = SoftwareTiledRenderer::new(1440, 810);
        eng.mark_all_dirty();
        let stats = r.render_incremental(&mut eng);
        assert!(stats.repainted_tiles >= 12);

        let png = r.export_png_bytes().expect("showcase PNG encode succeeds");
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

        if let Ok(out_path) = std::env::var("CAPINK_WRITE_SHOWCASE_PNG") {
            let path = std::path::Path::new(&out_path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(path, &png).unwrap();
        }
    }

    #[test]
    fn chunked_dashed_stroke_preserves_phase_across_chunks_and_large_timer_bar() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1000, 500, 1.0).unwrap();
        let mut eng_chunked = CapInkEngine::new(mon, EngineConfig::default());
        let mut eng_single = CapInkEngine::new(mon, EngineConfig::default());
        eng_chunked.stroke_style = StrokeStyleKind::Dashed;
        eng_single.stroke_style = StrokeStyleKind::Dashed;

        let mut pts = Vec::with_capacity(80);
        for i in 0..80 {
            let x = 0.05 + 0.9 * (i as f32 / 79.0);
            pts.push(PointSample::new(x, 0.5, 0.5, i as u64 * 1_000));
        }
        let s_chunked = Stroke {
            id: 1,
            tool: ToolKind::Pen,
            color: ColorRgba::INK_BLACK,
            base_width_dip: 4.0,
            points: pts.clone(),
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
            style: StrokeStyleKind::Dashed,
            bounds: Aabb2D::from_points(0.05, 0.49, 0.95, 0.51),
            chunks: vec![
                capink_core::SegmentChunk {
                    start_idx: 0,
                    end_idx: 40,
                    bounds: Aabb2D::from_points(0.05, 0.49, pts[39].x, 0.51),
                },
                capink_core::SegmentChunk {
                    start_idx: 39,
                    end_idx: 80,
                    bounds: Aabb2D::from_points(pts[39].x, 0.49, 0.95, 0.51),
                },
            ],
            ..Default::default()
        };
        let s_single = Stroke {
            chunks: Vec::new(),
            ..s_chunked.clone()
        };
        eng_chunked.doc.strokes.push(s_chunked);
        eng_single.doc.strokes.push(s_single);

        let mut r_c = SoftwareTiledRenderer::new(1000, 500);
        let mut r_s = SoftwareTiledRenderer::new(1000, 500);
        eng_chunked.mark_all_dirty();
        eng_single.mark_all_dirty();
        r_c.render_incremental(&mut eng_chunked);
        r_s.render_incremental(&mut eng_single);
        assert_eq!(r_c.rgba_buf, r_s.rgba_buf);
    }

    #[test]
    fn render_cursor_halo_and_keycast_hud_pixels_and_expiry() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut eng = CapInkEngine::new(mon, EngineConfig::default());
        eng.set_board_mode(BoardMode::Blackboard);
        eng.toggle_cursor_highlight();
        assert!(eng.set_cursor_highlight_pos(Some((0.5, 0.5))));
        eng.push_keycap("Ctrl+Shift+P", "Pluma", 100_000);
        eng.push_keycap("Ctrl+Shift+P", "Pluma", 200_000);

        let mut r = SoftwareTiledRenderer::new(640, 360);
        eng.mark_all_dirty();
        let stats = r.render_incremental(&mut eng);
        assert!(stats.repainted_tiles > 0);
        let halo_center = ((180 * 640 + 320) as usize) * 4;
        assert_ne!(
            &r.rgba_buf[halo_center..halo_center + 4],
            &[18, 22, 29, 255]
        );

        // KeyCast pill near bottom center (around y=298, x=320)
        let kc_center = ((298 * 640 + 320) as usize) * 4;
        assert_ne!(&r.rgba_buf[kc_center..kc_center + 4], &[18, 22, 29, 255]);

        // Every KeyCastStyle format must produce a distinct rendered frame buffer
        let mut prev_bufs: Vec<Vec<u8>> = Vec::new();
        for style in capink_core::KeyCastStyle::ALL {
            eng.set_keycast_style(style);
            eng.mark_all_dirty();
            r.render_incremental(&mut eng);
            assert_ne!(&r.rgba_buf[kc_center..kc_center + 4], &[18, 22, 29, 255]);
            assert!(
                !prev_bufs.contains(&r.rgba_buf),
                "style {style:?} must differ visually"
            );
            prev_bufs.push(r.rgba_buf.clone());
        }

        // After KeyCast expires and Halo disables, blackboard clears back cleanly and goes 0 idle
        assert!(eng.tick(3_000_000));
        assert!(!eng.toggle_cursor_highlight());
        assert!(r.render_incremental(&mut eng).repainted_tiles > 0);
        assert_eq!(r.render_incremental(&mut eng).repainted_tiles, 0);
    }

    #[test]
    fn keycast_hud_survives_inverted_pill_clamp_on_narrow_and_high_dpi_surfaces() {
        for (w, h, dpi, scale_pct) in [
            (128u32, 128u32, 1.0f32, 120u16),
            (128, 128, 1.25, 100),
            (1200, 800, 8.0, 160),
        ] {
            let mon = MonitorRect::with_physical_bounds(MonitorId(1), 0, 0, w, h, 0, 0, w, h, dpi)
                .unwrap();
            let mut eng = CapInkEngine::new(mon, EngineConfig::default());
            eng.set_board_mode(BoardMode::Blackboard);
            eng.keycast_config.scale_pct = scale_pct;
            eng.push_keycap("Ctrl+Alt+D", "Draw Mode", 19_620_000);
            eng.mark_all_dirty();
            let mut r = SoftwareTiledRenderer::new(w, h);
            let stats = r.render_incremental(&mut eng);
            assert!(
                stats.repainted_tiles > 0,
                "expected dirty tiles for {w}x{h} dpi={dpi} scale={scale_pct}"
            );
            let bg = [18u8, 22, 29, 255];
            let painted = r
                .rgba_buf
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| **px != bg)
                .count();
            assert!(
                painted > 0,
                "KeyCast HUD must paint pixels for {w}x{h} dpi={dpi} scale={scale_pct}"
            );
        }
    }

    #[test]
    fn capsule_band_narrowing_renders_diagonal_steep_axis_and_short_endcaps() {
        let mut r = SoftwareTiledRenderer::new(256, 256);
        let clip = DirtyRect {
            x: 0,
            y: 0,
            width: 256,
            height: 256,
        };
        for &(x0, y0, x1, y1, radius, aa) in &[
            (24.0, 24.0, 220.0, 220.0, 9.0, true),   // 45 deg diagonal AA
            (40.0, 20.0, 62.0, 230.0, 7.5, true),    // steep diagonal AA
            (20.0, 128.0, 230.0, 128.0, 6.0, false), // horizontal aliased
            (128.0, 20.0, 128.0, 230.0, 6.0, true),  // vertical AA
            (90.0, 90.0, 93.0, 94.0, 8.0, true),     // short segment endcaps
        ] {
            r.rgba_buf.fill(0);
            let mut painter = SurfacePainter {
                surface: SliceSurface {
                    width: 256,
                    height: 256,
                    rgba_buf: &mut r.rgba_buf,
                },
            };
            painter.draw_capsule_clipped(x0, y0, x1, y1, radius, ColorRgba::CORAL_RED, clip, aa);
            // Both endpoints must have solid interior alpha == 255
            let idx0 = (((y0 as u32) * 256 + (x0 as u32)) as usize) * 4;
            let idx1 = (((y1 as u32) * 256 + (x1 as u32)) as usize) * 4;
            assert_eq!(r.rgba_buf[idx0 + 3], 255);
            assert_eq!(r.rgba_buf[idx1 + 3], 255);
            // Midpoint must also have solid alpha == 255
            let mx = (((x0 + x1) * 0.5) as u32) as usize;
            let my = (((y0 + y1) * 0.5) as u32) as usize;
            assert_eq!(r.rgba_buf[(my * 256 + mx) * 4 + 3], 255);
        }
    }

    #[test]
    fn fading_text_backdrop_card_scales_alpha_with_opacity() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 256, 256, 1.0).unwrap();
        let make_text = |opacity: f32| TextItem {
            id: 1,
            pos: (0.1, 0.2),
            bounds: Aabb2D::from_points(0.05, 0.15, 0.5, 0.4),
            color: ColorRgba::CHALK_WHITE,
            font_size_dip: 18.0,
            font_family: "Segoe UI".to_owned(),
            bold: false,
            italic: false,
            background_pill: true,
            markdown: "Test".to_owned(),
            fading: true,
            created_at_us: 1_000,
            opacity,
        };

        let mut eng1 = CapInkEngine::new(mon, EngineConfig::default());
        eng1.doc.texts.push(make_text(1.0));
        eng1.mark_all_dirty();
        let mut r1 = SoftwareTiledRenderer::new(256, 256);
        r1.render_incremental(&mut eng1);
        let max_a_full = r1
            .rgba_buf
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| px[3])
            .max()
            .unwrap_or(0);

        let mut eng2 = CapInkEngine::new(mon, EngineConfig::default());
        eng2.doc.texts.push(make_text(0.25));
        eng2.mark_all_dirty();
        let mut r2 = SoftwareTiledRenderer::new(256, 256);
        r2.render_incremental(&mut eng2);
        let max_a_faded = r2
            .rgba_buf
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| px[3])
            .max()
            .unwrap_or(0);

        assert!(max_a_full >= 240);
        // Backdrop alpha (~53) composited under faded glyph (~64) yields ~104 (vs >=210 if backdrop did not fade).
        assert!(
            max_a_faded <= 115,
            "backdrop card alpha must fade alongside text (got {max_a_faded})"
        );
    }
}
