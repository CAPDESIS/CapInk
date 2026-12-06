use std::collections::BTreeSet;

/// Fixed 256×256 physical/logical pixel tile dimension for incremental invalidation.
pub const TILE_SIZE: u32 = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DirtyTile {
    pub tx: u32,
    pub ty: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirtyRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl DirtyTile {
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

/// Tracks 256×256 dirty tiles so idle frames perform 0 repaints and active strokes repaint only touched regions.
#[derive(Debug, Clone)]
pub struct TileGrid {
    surface_width: u32,
    surface_height: u32,
    cols: u32,
    rows: u32,
    dirty: BTreeSet<DirtyTile>,
}

impl TileGrid {
    pub fn new(surface_width: u32, surface_height: u32) -> Self {
        let w = surface_width.max(1);
        let h = surface_height.max(1);
        Self {
            surface_width: w,
            surface_height: h,
            cols: w.div_ceil(TILE_SIZE),
            rows: h.div_ceil(TILE_SIZE),
            dirty: BTreeSet::new(),
        }
    }

    pub fn resize(&mut self, surface_width: u32, surface_height: u32) {
        let w = surface_width.max(1);
        let h = surface_height.max(1);
        self.surface_width = w;
        self.surface_height = h;
        self.cols = w.div_ceil(TILE_SIZE);
        self.rows = h.div_ceil(TILE_SIZE);
        self.mark_all_dirty();
    }

    pub fn surface_size(&self) -> (u32, u32) {
        (self.surface_width, self.surface_height)
    }

    pub fn total_tiles(&self) -> u32 {
        self.cols.saturating_mul(self.rows)
    }

    pub fn has_dirty(&self) -> bool {
        !self.dirty.is_empty()
    }

    pub fn mark_all_dirty(&mut self) {
        for ty in 0..self.rows {
            for tx in 0..self.cols {
                self.dirty.insert(DirtyTile { tx, ty });
            }
        }
    }

    /// Marks all tiles intersecting a pixel-space AABB expanded by `pad_px`.
    pub fn mark_rect_f32(&mut self, min_x: f32, min_y: f32, max_x: f32, max_y: f32, pad_px: f32) {
        if self.cols == 0 || self.rows == 0 {
            return;
        }
        let x0 = (min_x.min(max_x) - pad_px).floor().max(0.0) as u32;
        let y0 = (min_y.min(max_y) - pad_px).floor().max(0.0) as u32;
        let x1 = (min_x.max(max_x) + pad_px)
            .ceil()
            .min((self.surface_width.saturating_sub(1)) as f32)
            .max(0.0) as u32;
        let y1 = (min_y.max(max_y) + pad_px)
            .ceil()
            .min((self.surface_height.saturating_sub(1)) as f32)
            .max(0.0) as u32;

        let tx0 = (x0 / TILE_SIZE).min(self.cols - 1);
        let ty0 = (y0 / TILE_SIZE).min(self.rows - 1);
        let tx1 = (x1 / TILE_SIZE).min(self.cols - 1);
        let ty1 = (y1 / TILE_SIZE).min(self.rows - 1);

        for ty in ty0..=ty1 {
            for tx in tx0..=tx1 {
                self.dirty.insert(DirtyTile { tx, ty });
            }
        }
    }

    /// Marks tiles touched by a single segment `(x0, y0) -> (x1, y1)` in surface pixel space.
    pub fn mark_segment_px(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, radius_px: f32) {
        self.mark_rect_f32(x0, y0, x1, y1, radius_px + 2.0);
    }

    /// Drains dirty tiles for rendering. Returns empty vec on idle frames (`0 repaints`).
    pub fn take_dirty_tiles(&mut self) -> Vec<DirtyTile> {
        let out: Vec<DirtyTile> = self.dirty.iter().copied().collect();
        self.dirty.clear();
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
}
