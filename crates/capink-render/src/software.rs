use capink_core::filter::pressure_radius_dip;
use capink_core::model::{BoardMode, ColorRgba, ShapeItem, ShapeKind, Stroke, TextItem, ToolKind};
use capink_core::{CapInkEngine, DirtyRect, QualityTier};
use std::io::Cursor;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("PNG encoding error: {0}")]
    Png(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RenderStats {
    pub repainted_tiles: usize,
    pub total_dirty_pixels: usize,
}

/// Incremental 256×256 dirty-tile software renderer storing premultiplied RGBA8 pixels.
/// Used for headless verification, screenshots, cross-OS fallback, and non-GPU VMs.
pub struct SoftwareTiledRenderer {
    width: u32,
    height: u32,
    /// Premultiplied RGBA8 framebuffer (`width * height * 4`).
    pub rgba_buf: Vec<u8>,
}

impl SoftwareTiledRenderer {
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        Self {
            width: w,
            height: h,
            rgba_buf: vec![0u8; (w as usize) * (h as usize) * 4],
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        let w = width.max(1);
        let h = height.max(1);
        if w != self.width || h != self.height {
            self.width = w;
            self.height = h;
            self.rgba_buf.resize((w as usize) * (h as usize) * 4, 0);
            self.rgba_buf.fill(0);
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Renders only dirty 256×256 tiles reported by `CapInkEngine`.
    /// When idle (`dirty.is_empty()`), returns immediately with `repainted_tiles == 0`.
    pub fn render_incremental(&mut self, engine: &mut CapInkEngine) -> RenderStats {
        let target_w = engine.doc.monitor.physical_width();
        let target_h = engine.doc.monitor.physical_height();
        self.resize(target_w, target_h);

        let dirty = engine.take_dirty_tiles();
        if dirty.is_empty() {
            return RenderStats::default();
        }

        let tier = engine.quality_tier();
        let dpi = engine.doc.monitor.dpi_scale;
        let mut total_dirty_pixels = 0usize;

        for tile in &dirty {
            let rect = tile.to_pixel_rect(self.width, self.height);
            if rect.width == 0 || rect.height == 0 {
                continue;
            }
            total_dirty_pixels += (rect.width as usize) * (rect.height as usize);
            self.clear_rect_for_mode(rect, engine.doc.mode);

            for stroke in &engine.doc.strokes {
                self.draw_stroke_clipped(stroke, rect, dpi, tier);
            }
            if let Some(active) = engine.active_stroke() {
                self.draw_stroke_clipped(active, rect, dpi, tier);
            }
            for shape in &engine.doc.shapes {
                self.draw_shape_clipped(shape, rect, dpi);
            }
            if let Some(preview) = engine.active_shape_preview() {
                self.draw_shape_clipped(preview, rect, dpi);
            }
            for text in &engine.doc.texts {
                self.draw_text_clipped(text, rect, dpi);
            }
            if let Some((sx, sy)) = engine.spotlight_pos {
                self.apply_spotlight(rect, sx, sy);
            }
        }

        RenderStats {
            repainted_tiles: dirty.len(),
            total_dirty_pixels,
        }
    }

    fn clear_rect_for_mode(&mut self, rect: DirtyRect, mode: BoardMode) {
        let bg: [u8; 4] = match mode {
            BoardMode::Transparent | BoardMode::FrozenScreen => [0, 0, 0, 0],
            BoardMode::Whiteboard => [250, 251, 254, 255],
            BoardMode::Blackboard => [18, 22, 29, 255],
        };
        for py in rect.y..rect.y + rect.height {
            let row_start = ((py * self.width + rect.x) as usize) * 4;
            for px in 0..rect.width as usize {
                let idx = row_start + px * 4;
                self.rgba_buf[idx..idx + 4].copy_from_slice(&bg);
            }
        }
    }

    fn draw_stroke_clipped(
        &mut self,
        stroke: &Stroke,
        clip: DirtyRect,
        dpi: f32,
        tier: QualityTier,
    ) {
        if stroke.points.is_empty() {
            return;
        }
        let mut color = stroke.color;
        if stroke.opacity < 0.999 {
            color.a = ((f32::from(color.a) * stroke.opacity.clamp(0.0, 1.0)).round()) as u8;
        }
        if color.a == 0 {
            return;
        }

        let aa = !matches!(tier, QualityTier::Q0LowLatency);
        let wf = self.width as f32;
        let hf = self.height as f32;

        if stroke.points.len() == 1 {
            let p = &stroke.points[0];
            let r = (pressure_radius_dip(stroke.base_width_dip, p) * dpi).max(1.0);
            self.draw_capsule_clipped(p.x * wf, p.y * hf, p.x * wf, p.y * hf, r, color, clip, aa);
            return;
        }

        for pair in stroke.points.windows(2) {
            let p0 = &pair[0];
            let p1 = &pair[1];
            let r = (pressure_radius_dip(stroke.base_width_dip, p1) * dpi).max(1.0);
            self.draw_capsule_clipped(
                p0.x * wf,
                p0.y * hf,
                p1.x * wf,
                p1.y * hf,
                r,
                color,
                clip,
                aa,
            );
            if stroke.tool == ToolKind::Laser
                && matches!(tier, QualityTier::Q3Ultra | QualityTier::Q2High)
            {
                let halo = ColorRgba::new(255, 160, 180, (f32::from(color.a) * 0.35) as u8);
                self.draw_capsule_clipped(
                    p0.x * wf,
                    p0.y * hf,
                    p1.x * wf,
                    p1.y * hf,
                    r * 1.9,
                    halo,
                    clip,
                    false,
                );
            }
        }
    }

    fn draw_shape_clipped(&mut self, shape: &ShapeItem, clip: DirtyRect, dpi: f32) {
        let wf = self.width as f32;
        let hf = self.height as f32;
        let x0 = shape.start.0 * wf;
        let y0 = shape.start.1 * hf;
        let x1 = shape.end.0 * wf;
        let y1 = shape.end.1 * hf;
        let r = (shape.width_dip * 0.5 * dpi).max(1.2);

        match shape.kind {
            ShapeKind::Line => {
                self.draw_capsule_clipped(x0, y0, x1, y1, r, shape.color, clip, true);
            }
            ShapeKind::Arrow => {
                self.draw_capsule_clipped(x0, y0, x1, y1, r, shape.color, clip, true);
                let dx = x1 - x0;
                let dy = y1 - y0;
                let len = (dx * dx + dy * dy).sqrt().max(1.0);
                let ux = dx / len;
                let uy = dy / len;
                let head = (shape.width_dip * 3.5 * dpi).max(12.0);
                let px = -uy;
                let py = ux;
                self.draw_capsule_clipped(
                    x1,
                    y1,
                    x1 - ux * head + px * (head * 0.45),
                    y1 - uy * head + py * (head * 0.45),
                    r,
                    shape.color,
                    clip,
                    true,
                );
                self.draw_capsule_clipped(
                    x1,
                    y1,
                    x1 - ux * head - px * (head * 0.45),
                    y1 - uy * head - py * (head * 0.45),
                    r,
                    shape.color,
                    clip,
                    true,
                );
            }
            ShapeKind::Rect => {
                self.draw_capsule_clipped(x0, y0, x1, y0, r, shape.color, clip, true);
                self.draw_capsule_clipped(x1, y0, x1, y1, r, shape.color, clip, true);
                self.draw_capsule_clipped(x1, y1, x0, y1, r, shape.color, clip, true);
                self.draw_capsule_clipped(x0, y1, x0, y0, r, shape.color, clip, true);
            }
            ShapeKind::Ellipse => {
                let cx = (x0 + x1) * 0.5;
                let cy = (y0 + y1) * 0.5;
                let rx = (x1 - x0).abs() * 0.5;
                let ry = (y1 - y0).abs() * 0.5;
                let steps = 48usize;
                for i in 0..steps {
                    let a0 = (i as f32) * std::f32::consts::TAU / (steps as f32);
                    let a1 = ((i + 1) as f32) * std::f32::consts::TAU / (steps as f32);
                    self.draw_capsule_clipped(
                        cx + a0.cos() * rx,
                        cy + a0.sin() * ry,
                        cx + a1.cos() * rx,
                        cy + a1.sin() * ry,
                        r,
                        shape.color,
                        clip,
                        true,
                    );
                }
            }
        }
    }

    fn draw_text_clipped(&mut self, text: &TextItem, clip: DirtyRect, dpi: f32) {
        let scale = ((text.font_size_dip * dpi) / 7.0).round().max(1.0) as i32;
        let base_x = (text.pos.0 * self.width as f32).round() as i32;
        let base_y = (text.pos.1 * self.height as f32).round() as i32;

        for (line_idx, line) in text.markdown.lines().enumerate() {
            let ly = base_y + (line_idx as i32) * scale * 9;
            for (ch_idx, ch) in line.chars().enumerate() {
                let lx = base_x + (ch_idx as i32) * scale * 6;
                self.draw_glyph_5x7(ch, lx, ly, scale, text.color, clip);
            }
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
        let glyph = glyph_5x7(ch);
        for (row, &bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 == 1 {
                    let px0 = x0 + col * scale;
                    let py0 = y0 + (row as i32) * scale;
                    for dy in 0..scale {
                        for dx in 0..scale {
                            self.blend_pixel_checked(px0 + dx, py0 + dy, color, clip, 1.0);
                        }
                    }
                }
            }
        }
    }

    fn apply_spotlight(&mut self, clip: DirtyRect, norm_x: f32, norm_y: f32) {
        let cx = norm_x * self.width as f32;
        let cy = norm_y * self.height as f32;
        let radius = (self.height as f32 * 0.16).max(80.0);
        let r2 = radius * radius;
        let vignette = ColorRgba::new(0, 0, 0, 150);

        for py in clip.y..clip.y + clip.height {
            let dy = (py as f32) - cy;
            for px in clip.x..clip.x + clip.width {
                let dx = (px as f32) - cx;
                if dx * dx + dy * dy > r2 {
                    self.blend_pixel_unchecked(px, py, vignette, 1.0);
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
        let pad = radius + 1.5;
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

        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = vx * vx + vy * vy;

        for py in min_y..=max_y {
            for px in min_x..=max_x {
                let wx = (px as f32) + 0.5 - x0;
                let wy = (py as f32) + 0.5 - y0;
                let t = if len_sq > 1e-5 {
                    ((wx * vx + wy * vy) / len_sq).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let cx = x0 + t * vx;
                let cy = y0 + t * vy;
                let dist =
                    (((px as f32) + 0.5 - cx).powi(2) + ((py as f32) + 0.5 - cy).powi(2)).sqrt();
                let coverage = if aa {
                    (radius + 0.75 - dist).clamp(0.0, 1.0)
                } else if dist <= radius {
                    1.0
                } else {
                    0.0
                };
                if coverage > 0.01 {
                    self.blend_pixel_unchecked(px as u32, py as u32, color, coverage);
                }
            }
        }
    }

    fn blend_pixel_checked(
        &mut self,
        x: i32,
        y: i32,
        color: ColorRgba,
        clip: DirtyRect,
        coverage: f32,
    ) {
        if x < clip.x as i32
            || y < clip.y as i32
            || x >= (clip.x + clip.width) as i32
            || y >= (clip.y + clip.height) as i32
        {
            return;
        }
        self.blend_pixel_unchecked(x as u32, y as u32, color, coverage);
    }

    #[inline]
    fn blend_pixel_unchecked(&mut self, x: u32, y: u32, color: ColorRgba, coverage: f32) {
        let idx = ((y * self.width + x) as usize) * 4;
        let sa = (f32::from(color.a) / 255.0) * coverage;
        let sr = (f32::from(color.r) / 255.0) * sa;
        let sg = (f32::from(color.g) / 255.0) * sa;
        let sb = (f32::from(color.b) / 255.0) * sa;

        let dr = f32::from(self.rgba_buf[idx]) / 255.0;
        let dg = f32::from(self.rgba_buf[idx + 1]) / 255.0;
        let db = f32::from(self.rgba_buf[idx + 2]) / 255.0;
        let da = f32::from(self.rgba_buf[idx + 3]) / 255.0;

        let inv = 1.0 - sa;
        self.rgba_buf[idx] = ((sr + dr * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
        self.rgba_buf[idx + 1] = ((sg + dg * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
        self.rgba_buf[idx + 2] = ((sb + db * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
        self.rgba_buf[idx + 3] = ((sa + da * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
    }

    pub fn export_png_bytes(&self) -> Result<Vec<u8>, RenderError> {
        encode_rgba_png(self.width, self.height, &self.rgba_buf)
    }
}

/// Encodes a premultiplied RGBA8 framebuffer to PNG bytes (unpremultiplied for crisp standard PNG viewers).
pub fn encode_rgba_png(
    width: u32,
    height: u32,
    premul_rgba: &[u8],
) -> Result<Vec<u8>, RenderError> {
    let mut unpremul = vec![0u8; premul_rgba.len()];
    for (src, dst) in premul_rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(unpremul.as_chunks_mut::<4>().0.iter_mut())
    {
        let a = src[3];
        if a == 0 {
            *dst = [0, 0, 0, 0];
        } else if a == 255 {
            *dst = *src;
        } else {
            let af = f32::from(a) / 255.0;
            dst[0] = (f32::from(src[0]) / af).min(255.0) as u8;
            dst[1] = (f32::from(src[1]) / af).min(255.0) as u8;
            dst[2] = (f32::from(src[2]) / af).min(255.0) as u8;
            dst[3] = a;
        }
    }

    let mut out = Cursor::new(Vec::with_capacity(width as usize * height as usize / 2));
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|e| RenderError::Png(e.to_string()))?;
        writer
            .write_image_data(&unpremul)
            .map_err(|e| RenderError::Png(e.to_string()))?;
    }
    Ok(out.into_inner())
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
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
        'O' | '0' => [
            0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        'P' => [
            0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000,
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
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '(' => [
            0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010,
        ],
        ')' => [
            0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000,
        ],
        '-' => [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
        ' ' => [0, 0, 0, 0, 0, 0, 0],
        _ => [
            0b00000, 0b01110, 0b01010, 0b01110, 0b00000, 0b00000, 0b00000,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use capink_core::{
        EngineConfig, MonitorId, MonitorRect, PenButton, PointSample, PointerPhase, PointerSource,
    };

    #[test]
    fn incremental_renderer_zero_idle_repaints_localized_tiles_and_valid_png() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut renderer = SoftwareTiledRenderer::new(1920, 1080);

        // Initial render clears dirty tiles once, then idle frame does 0 repaints
        let _ = renderer.render_incremental(&mut engine);
        let idle = renderer.render_incremental(&mut engine);
        assert_eq!(idle.repainted_tiles, 0);

        // Draw short localized stroke -> repaints <= 2 tiles instead of all 40 tiles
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

        let png_bytes = renderer.export_png_bytes().unwrap();
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));

        let decoder = png::Decoder::new(Cursor::new(&png_bytes));
        let reader = decoder.read_info().unwrap();
        assert_eq!(reader.info().width, 1920);
        assert_eq!(reader.info().height, 1080);
    }
}
