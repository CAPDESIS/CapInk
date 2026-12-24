/// Fixed 256×256 physical/logical pixel tile dimension for incremental invalidation.
pub const TILE_SIZE: u32 = 256;

/// Grid coordinates of a single 256×256 tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DirtyTile {
    /// Horizontal tile column index.
    pub tx: u32,
    /// Vertical tile row index.
    pub ty: u32,
}

/// Clamped pixel-space rectangle covered by a dirty tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyRect {
    /// Left pixel coordinate.
    pub x: u32,
    /// Top pixel coordinate.
    pub y: u32,
    /// Rectangle width in pixels.
    pub width: u32,
    /// Rectangle height in pixels.
    pub height: u32,
}

impl DirtyTile {
    /// Converts this tile coordinate into a pixel rectangle clamped to the surface dimensions.
    pub fn to_pixel_rect(self, surface_width: u32, surface_height: u32) -> DirtyRect {
        let x = self.tx.saturating_mul(TILE_SIZE).min(surface_width);
        let y = self.ty.saturating_mul(TILE_SIZE).min(surface_height);
        let max_x = self
            .tx
            .saturating_add(1)
            .saturating_mul(TILE_SIZE)
            .min(surface_width);
        let max_y = self
            .ty
            .saturating_add(1)
            .saturating_mul(TILE_SIZE)
            .min(surface_height);
        DirtyRect {
            x,
            y,
            width: max_x.saturating_sub(x),
            height: max_y.saturating_sub(y),
        }
    }
}

/// Tracks 256×256 dirty tiles using a zero-allocation compact bitset so idle frames
/// perform 0 repaints and active strokes repaint only touched regions.
#[derive(Debug, Clone)]
pub struct TileGrid {
    surface_width: u32,
    surface_height: u32,
    cols: u32,
    rows: u32,
    bits: Vec<u64>,
}

impl TileGrid {
    /// Allocates a clean tile grid sized for a surface of `surface_width` × `surface_height` pixels.
    pub fn new(surface_width: u32, surface_height: u32) -> Self {
        let w = surface_width.clamp(1, 131_072);
        let h = surface_height.clamp(1, 131_072);
        let cols = w.div_ceil(TILE_SIZE);
        let rows = h.div_ceil(TILE_SIZE);
        let total = (cols as usize).saturating_mul(rows as usize);
        Self {
            surface_width: w,
            surface_height: h,
            cols,
            rows,
            bits: vec![0; total.div_ceil(64)],
        }
    }

    /// Resizes the tracked surface and marks every tile dirty.
    pub fn resize(&mut self, surface_width: u32, surface_height: u32) {
        let w = surface_width.clamp(1, 131_072);
        let h = surface_height.clamp(1, 131_072);
        self.surface_width = w;
        self.surface_height = h;
        self.cols = w.div_ceil(TILE_SIZE);
        self.rows = h.div_ceil(TILE_SIZE);
        let total = (self.cols as usize).saturating_mul(self.rows as usize);
        self.bits.resize(total.div_ceil(64), 0);
        self.mark_all_dirty();
    }

    /// Returns the clamped `(width, height)` of the tracked surface in pixels.
    pub fn surface_size(&self) -> (u32, u32) {
        (self.surface_width, self.surface_height)
    }

    /// Returns the total number of tiles covering the surface.
    pub fn total_tiles(&self) -> u32 {
        self.cols.saturating_mul(self.rows)
    }

    /// Returns `true` if at least one tile is currently marked dirty.
    pub fn has_dirty(&self) -> bool {
        self.bits.iter().any(|&w| w != 0)
    }

    /// Marks every tile on the surface as dirty.
    pub fn mark_all_dirty(&mut self) {
        let total = (self.cols as usize).saturating_mul(self.rows as usize);
        if total == 0 {
            return;
        }
        let full_words = total / 64;
        let rem = total % 64;
        for w in &mut self.bits[..full_words] {
            *w = u64::MAX;
        }
        if rem > 0 {
            self.bits[full_words] = (1u64 << rem) - 1;
        }
    }

    /// Marks all tiles intersecting a pixel-space AABB expanded by `pad_px`.
    pub fn mark_rect_f32(&mut self, min_x: f32, min_y: f32, max_x: f32, max_y: f32, pad_px: f32) {
        if self.cols == 0
            || self.rows == 0
            || !min_x.is_finite()
            || !min_y.is_finite()
            || !max_x.is_finite()
            || !max_y.is_finite()
            || !pad_px.is_finite()
        {
            return;
        }
        let pad = pad_px.max(0.0);
        let lo_x = min_x.min(max_x) - pad;
        let hi_x = min_x.max(max_x) + pad;
        let lo_y = min_y.min(max_y) - pad;
        let hi_y = min_y.max(max_y) + pad;
        if hi_x < 0.0
            || hi_y < 0.0
            || lo_x >= self.surface_width as f32
            || lo_y >= self.surface_height as f32
        {
            return;
        }
        let x0 = lo_x.floor().max(0.0) as u32;
        let y0 = lo_y.floor().max(0.0) as u32;
        let x1 = hi_x
            .ceil()
            .min((self.surface_width.saturating_sub(1)) as f32)
            .max(0.0) as u32;
        let y1 = hi_y
            .ceil()
            .min((self.surface_height.saturating_sub(1)) as f32)
            .max(0.0) as u32;

        let tx0 = (x0 / TILE_SIZE).min(self.cols - 1);
        let ty0 = (y0 / TILE_SIZE).min(self.rows - 1);
        let tx1 = (x1 / TILE_SIZE).min(self.cols - 1);
        let ty1 = (y1 / TILE_SIZE).min(self.rows - 1);
        let cols = self.cols as usize;

        for ty in ty0..=ty1 {
            let row_base = (ty as usize) * cols;
            for tx in tx0..=tx1 {
                let idx = row_base + (tx as usize);
                self.bits[idx / 64] |= 1u64 << (idx % 64);
            }
        }
    }

    /// Marks tiles touched by a single segment `(x0, y0) -> (x1, y1)` in surface pixel space.
    pub fn mark_segment_px(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, radius_px: f32) {
        self.mark_rect_f32(x0, y0, x1, y1, radius_px + 2.0);
    }

    /// Drains dirty tiles into `out` without allocating if `out` already has capacity.
    pub fn take_dirty_tiles_into(&mut self, out: &mut Vec<DirtyTile>) {
        out.clear();
        let total = (self.cols as usize).saturating_mul(self.rows as usize);
        let cols = self.cols as usize;
        if cols == 0 || total == 0 {
            self.bits.fill(0);
            return;
        }
        for (word_idx, word) in self.bits.iter_mut().enumerate() {
            let mut w = *word;
            if w == 0 {
                continue;
            }
            *word = 0;
            let base = word_idx * 64;
            while w != 0 {
                let bit = w.trailing_zeros() as usize;
                w &= w - 1;
                let idx = base + bit;
                if idx < total {
                    out.push(DirtyTile {
                        tx: (idx % cols) as u32,
                        ty: (idx / cols) as u32,
                    });
                }
            }
        }
    }

    /// Drains dirty tiles for rendering. Returns empty vec on idle frames (`0 repaints`).
    pub fn take_dirty_tiles(&mut self) -> Vec<DirtyTile> {
        let mut out = Vec::new();
        self.take_dirty_tiles_into(&mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirty_tiles_idle_is_zero_and_segment_is_localized() {
        let mut grid = TileGrid::new(1920, 1080);
        assert!(grid.take_dirty_tiles().is_empty());

        // Small stroke inside tile (1, 1)
        grid.mark_segment_px(300.0, 300.0, 340.0, 340.0, 4.0);
        let dirty = grid.take_dirty_tiles();
        assert_eq!(dirty, vec![DirtyTile { tx: 1, ty: 1 }]);

        // Subsequent idle frame must return 0 tiles
        assert!(grid.take_dirty_tiles().is_empty());
    }

    #[test]
    fn mark_all_dirty_and_reuse_buffer_zero_extra_bits() {
        let mut grid = TileGrid::new(1920, 1080);
        grid.mark_all_dirty();
        let mut buf = Vec::with_capacity(64);
        grid.take_dirty_tiles_into(&mut buf);
        assert_eq!(buf.len(), grid.total_tiles() as usize);
        assert!(!grid.has_dirty());

        // Non-finite coords are safely ignored
        grid.mark_rect_f32(f32::NAN, 0.0, 10.0, 10.0, 2.0);
        assert!(!grid.has_dirty());
    }

    #[test]
    fn dirty_tile_pixel_rect_clamping_multiword_bitset_and_resize() {
        // 1920x1080 tile rect clamping
        assert_eq!(
            DirtyTile { tx: 1, ty: 1 }.to_pixel_rect(1920, 1080),
            DirtyRect {
                x: 256,
                y: 256,
                width: 256,
                height: 256,
            }
        );
        assert_eq!(
            DirtyTile { tx: 7, ty: 4 }.to_pixel_rect(1920, 1080),
            DirtyRect {
                x: 1792,
                y: 1024,
                width: 128,
                height: 56,
            }
        );
        assert_eq!(
            DirtyTile { tx: 20, ty: 20 }.to_pixel_rect(1920, 1080),
            DirtyRect {
                x: 1920,
                y: 1080,
                width: 0,
                height: 0,
            }
        );

        // Exact 64-tile boundary (2048x2048 = 8x8 = 64 tiles, 1 u64 word)
        let mut grid64 = TileGrid::new(2048, 2048);
        assert_eq!(grid64.total_tiles(), 64);
        grid64.mark_all_dirty();
        let tiles64 = grid64.take_dirty_tiles();
        assert_eq!(tiles64.len(), 64);
        assert!(!grid64.has_dirty());

        // >64 tiles 4K (3840x2160 = 15x9 = 135 tiles, 3 u64 words)
        let mut grid4k = TileGrid::new(3840, 2160);
        assert_eq!(grid4k.total_tiles(), 135);
        grid4k.mark_all_dirty();
        let tiles4k = grid4k.take_dirty_tiles();
        assert_eq!(tiles4k.len(), 135);
        assert!(tiles4k.contains(&DirtyTile { tx: 0, ty: 0 }));
        assert!(tiles4k.contains(&DirtyTile { tx: 14, ty: 8 }));
        assert!(!grid4k.has_dirty());

        // Resize down and up marks all new tiles dirty
        grid4k.resize(640, 480);
        assert_eq!(grid4k.surface_size(), (640, 480));
        assert_eq!(grid4k.total_tiles(), 6);
        assert_eq!(grid4k.take_dirty_tiles().len(), 6);

        grid4k.resize(2560, 1440);
        assert_eq!(grid4k.surface_size(), (2560, 1440));
        assert_eq!(grid4k.total_tiles(), 60);
        assert_eq!(grid4k.take_dirty_tiles().len(), 60);
    }

    #[test]
    fn tile_grid_clamps_new_and_resize_dimensions() {
        let mut zero_grid = TileGrid::new(0, 0);
        assert_eq!(zero_grid.surface_size(), (1, 1));
        assert_eq!(zero_grid.total_tiles(), 1);

        let huge_grid = TileGrid::new(500_000, 131_073);
        assert_eq!(huge_grid.surface_size(), (131_072, 131_072));

        zero_grid.resize(0, 200_000);
        assert_eq!(zero_grid.surface_size(), (1, 131_072));
    }
}
