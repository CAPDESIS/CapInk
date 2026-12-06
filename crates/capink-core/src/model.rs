use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ModelError {
    #[error("invalid hex color '{0}'")]
    InvalidHexColor(String),
    #[error("invalid monitor dimensions ({width}x{height}) or dpi_scale ({dpi_scale})")]
    InvalidMonitor {
        width: u32,
        height: u32,
        dpi_scale: f32,
    },
}

/// Premultiplied-ready sRGBA color (`0..=255`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ColorRgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl ColorRgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const BLUE_ACCENT: Self = Self::new(0x4F, 0x7C, 0xFF, 0xFF);
    pub const CORAL_RED: Self = Self::new(0xFF, 0x4B, 0x5C, 0xFF);
    pub const EMERALD: Self = Self::new(0x22, 0xC5, 0x5E, 0xFF);
    pub const AMBER: Self = Self::new(0xFB, 0xBF, 0x24, 0xFF);
    pub const CHALK_WHITE: Self = Self::new(0xF8, 0xFA, 0xFC, 0xFF);
    pub const INK_BLACK: Self = Self::new(0x11, 0x18, 0x27, 0xFF);
    pub const HIGHLIGHT_YELLOW: Self = Self::new(0xFA, 0xCC, 0x15, 0x88);
    pub const LASER_CRIMSON: Self = Self::new(0xFF, 0x2D, 0x55, 0xFF);

    /// High-contrast preset palette tuned for dark IDEs, light slides, and terminals.
    pub fn default_palette() -> [Self; 6] {
        [
            Self::BLUE_ACCENT,
            Self::CORAL_RED,
            Self::EMERALD,
            Self::AMBER,
            Self::CHALK_WHITE,
            Self::INK_BLACK,
        ]
    }

    pub fn from_hex(hex: &str) -> Result<Self, ModelError> {
        let raw = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
        match raw.len() {
            6 => {
                let r = u8::from_str_radix(&raw[0..2], 16)
                    .map_err(|_| ModelError::InvalidHexColor(hex.to_owned()))?;
                let g = u8::from_str_radix(&raw[2..4], 16)
                    .map_err(|_| ModelError::InvalidHexColor(hex.to_owned()))?;
                let b = u8::from_str_radix(&raw[4..6], 16)
                    .map_err(|_| ModelError::InvalidHexColor(hex.to_owned()))?;
                Ok(Self::new(r, g, b, 255))
            }
            8 => {
                let r = u8::from_str_radix(&raw[0..2], 16)
                    .map_err(|_| ModelError::InvalidHexColor(hex.to_owned()))?;
                let g = u8::from_str_radix(&raw[2..4], 16)
                    .map_err(|_| ModelError::InvalidHexColor(hex.to_owned()))?;
                let b = u8::from_str_radix(&raw[4..6], 16)
                    .map_err(|_| ModelError::InvalidHexColor(hex.to_owned()))?;
                let a = u8::from_str_radix(&raw[6..8], 16)
                    .map_err(|_| ModelError::InvalidHexColor(hex.to_owned()))?;
                Ok(Self::new(r, g, b, a))
            }
            _ => Err(ModelError::InvalidHexColor(hex.to_owned())),
        }
    }

    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    pub fn to_f32_rgba(self) -> [f32; 4] {
        [
            f32::from(self.r) / 255.0,
            f32::from(self.g) / 255.0,
            f32::from(self.b) / 255.0,
            f32::from(self.a) / 255.0,
        ]
    }
}

/// Logical identifier for an attached display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MonitorId(pub u32);

/// Physical/DIP monitor rectangle with DPI scale (`1.0` = 96 DPI, `1.5` = 144 DPI).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MonitorRect {
    pub id: MonitorId,
    /// Origin X in virtual-desktop DIPs.
    pub x: i32,
    /// Origin Y in virtual-desktop DIPs.
    pub y: i32,
    /// Logical width in DIPs (`>= 1`).
    pub width: u32,
    /// Logical height in DIPs (`>= 1`).
    pub height: u32,
    /// Scale factor (`> 0.0`), e.g. `1.0`, `1.25`, `1.5`, `2.0`.
    pub dpi_scale: f32,
}

impl MonitorRect {
    pub fn new(
        id: MonitorId,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        dpi_scale: f32,
    ) -> Result<Self, ModelError> {
        if width == 0 || height == 0 || !dpi_scale.is_finite() || dpi_scale <= 0.0 {
            return Err(ModelError::InvalidMonitor {
                width,
                height,
                dpi_scale,
            });
        }
        Ok(Self {
            id,
            x,
            y,
            width,
            height,
            dpi_scale,
        })
    }

    /// Physical pixel width.
    pub fn physical_width(self) -> u32 {
        ((self.width as f32) * self.dpi_scale).round().max(1.0) as u32
    }

    /// Physical pixel height.
    pub fn physical_height(self) -> u32 {
        ((self.height as f32) * self.dpi_scale).round().max(1.0) as u32
    }

    /// Converts local monitor DIP coordinates `(lx, ly)` to normalized `[0.0..1.0]` coordinates.
    pub fn dip_to_normalized(self, local_x: f32, local_y: f32) -> (f32, f32) {
        (
            local_x / (self.width as f32),
            local_y / (self.height as f32),
        )
    }

    /// Converts normalized `[0.0..1.0]` coordinates back into local monitor DIPs.
    pub fn normalized_to_dip(self, nx: f32, ny: f32) -> (f32, f32) {
        (nx * (self.width as f32), ny * (self.height as f32))
    }

    /// Converts normalized `[0.0..1.0]` coordinates directly into physical pixels.
    pub fn normalized_to_physical(self, nx: f32, ny: f32) -> (f32, f32) {
        let (dx, dy) = self.normalized_to_dip(nx, ny);
        (dx * self.dpi_scale, dy * self.dpi_scale)
    }

    /// Converts physical monitor pixel coordinates into normalized `[0.0..1.0]`.
    pub fn physical_to_normalized(self, px: f32, py: f32) -> (f32, f32) {
        let dx = px / self.dpi_scale;
        let dy = py / self.dpi_scale;
        self.dip_to_normalized(dx, dy)
    }

    /// Converts virtual-desktop DIP point `(vx, vy)` into normalized monitor coordinates.
    pub fn virtual_dip_to_normalized(self, vx: f32, vy: f32) -> (f32, f32) {
        self.dip_to_normalized(vx - (self.x as f32), vy - (self.y as f32))
    }

    /// True if `(vx, vy)` in virtual-desktop DIPs lies within this monitor's bounds.
    pub fn contains_virtual_dip(self, vx: f32, vy: f32) -> bool {
        let rx = self.x as f32;
        let ry = self.y as f32;
        vx >= rx && vy >= ry && vx < rx + (self.width as f32) && vy < ry + (self.height as f32)
    }
}

/// A single captured pointer/stylus sample in normalized monitor coordinates `[0.0..1.0]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PointSample {
    pub x: f32,
    pub y: f32,
    /// Normalized pen pressure `[0.0..=1.0]`. Mouse/fallback defaults to `0.5`.
    pub pressure: f32,
    /// Pen tilt X in degrees `[-90.0..=90.0]`.
    pub tilt_x: f32,
    /// Pen tilt Y in degrees `[-90.0..=90.0]`.
    pub tilt_y: f32,
    /// Monotonic timestamp in microseconds.
    pub timestamp_us: u64,
}

impl PointSample {
    pub fn new(x: f32, y: f32, pressure: f32, timestamp_us: u64) -> Self {
        Self {
            x,
            y,
            pressure: pressure.clamp(0.05, 1.0),
            tilt_x: 0.0,
            tilt_y: 0.0,
            timestamp_us,
        }
    }

    pub fn with_tilt(mut self, tilt_x: f32, tilt_y: f32) -> Self {
        self.tilt_x = tilt_x.clamp(-90.0, 90.0);
        self.tilt_y = tilt_y.clamp(-90.0, 90.0);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ToolKind {
    Pen,
    Highlighter,
    EraserStroke,
    EraserArea,
    Line,
    Arrow,
    Rect,
    Ellipse,
    TextBlock,
    Laser,
    Spotlight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BoardMode {
    Transparent,
    Whiteboard,
    Blackboard,
    FrozenScreen,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub id: u64,
    pub tool: ToolKind,
    pub color: ColorRgba,
    /// Base stroke width in DIPs at `pressure = 1.0`.
    pub base_width_dip: f32,
    pub points: Vec<PointSample>,
    pub fading: bool,
    /// Remaining opacity multiplier `[0.0..=1.0]` for fading ink / laser.
    pub opacity: f32,
    pub created_at_us: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShapeKind {
    Line,
    Arrow,
    Rect,
    Ellipse,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapeItem {
    pub id: u64,
    pub kind: ShapeKind,
    pub color: ColorRgba,
    pub width_dip: f32,
    /// Start point in normalized monitor coordinates.
    pub start: (f32, f32),
    /// End point in normalized monitor coordinates.
    pub end: (f32, f32),
    pub filled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownLine {
    Heading { level: u8, text: String },
    Bullet { text: String },
    CodeLine { text: String },
    Paragraph { text: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownBlock {
    pub lines: Vec<MarkdownLine>,
}

/// Lightweight deterministic Markdown parser supporting headings, bullets, and fenced code blocks.
pub fn parse_markdown_lines(source: &str) -> MarkdownBlock {
    let mut lines = Vec::new();
    let mut in_code_fence = false;

    for raw in source.lines() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence {
            lines.push(MarkdownLine::CodeLine {
                text: raw.to_owned(),
            });
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            lines.push(MarkdownLine::Heading {
                level: 3,
                text: rest.to_owned(),
            });
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            lines.push(MarkdownLine::Heading {
                level: 2,
                text: rest.to_owned(),
            });
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            lines.push(MarkdownLine::Heading {
                level: 1,
                text: rest.to_owned(),
            });
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            lines.push(MarkdownLine::Bullet {
                text: rest.to_owned(),
            });
        } else {
            let cleaned = raw.replace('`', "");
            lines.push(MarkdownLine::Paragraph { text: cleaned });
        }
    }

    MarkdownBlock { lines }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextItem {
    pub id: u64,
    pub color: ColorRgba,
    /// Anchor position in normalized monitor coordinates.
    pub pos: (f32, f32),
    pub font_size_dip: f32,
    pub markdown: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardDocument {
    pub schema_version: u32,
    pub monitor: MonitorRect,
    pub mode: BoardMode,
    pub strokes: Vec<Stroke>,
    pub shapes: Vec<ShapeItem>,
    pub texts: Vec<TextItem>,
}

impl BoardDocument {
    pub const CURRENT_SCHEMA_VERSION: u32 = 1;

    pub fn new(monitor: MonitorRect) -> Self {
        Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            monitor,
            mode: BoardMode::Transparent,
            strokes: Vec::new(),
            shapes: Vec::new(),
            texts: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_dpi_normalized_roundtrip_subpixel_accuracy() {
        let mon_150 = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1200, 1.5).unwrap();
        let mon_100 = MonitorRect::new(MonitorId(2), 1920, 0, 1920, 1080, 1.0).unwrap();

        let (nx, ny) = mon_150.virtual_dip_to_normalized(960.25, 600.5);
        let (rx, ry) = mon_150.normalized_to_dip(nx, ny);
        assert!((rx - 960.25).abs() < 0.01);
        assert!((ry - 600.5).abs() < 0.01);

        // Live DPI change from 150% to 200%: physical position matches logical proportions <0.5px
        let mon_200 = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1200, 2.0).unwrap();
        let (px, py) = mon_200.normalized_to_physical(nx, ny);
        let (nx2, ny2) = mon_200.physical_to_normalized(px, py);
        let (dx2, dy2) = mon_200.normalized_to_dip(nx2, ny2);
        assert!((dx2 - 960.25).abs() < 0.5);
        assert!((dy2 - 600.5).abs() < 0.5);

        assert!(mon_100.contains_virtual_dip(2500.0, 500.0));
        assert!(!mon_100.contains_virtual_dip(100.0, 500.0));
    }

    #[test]
    fn color_hex_roundtrip() {
        let c = ColorRgba::from_hex("#4F7CFF").unwrap();
        assert_eq!(c, ColorRgba::BLUE_ACCENT);
        assert_eq!(c.to_hex(), "#4F7CFF");

        let semi = ColorRgba::from_hex("#FACC1588").unwrap();
        assert_eq!(semi, ColorRgba::HIGHLIGHT_YELLOW);
        assert_eq!(semi.to_hex(), "#FACC1588");
        assert!(ColorRgba::from_hex("#12345").is_err());
    }

    #[test]
    fn markdown_block_parses_headings_bullets_and_code() {
        let md = "# Big O\n- Lookup `O(1)`\n```rust\nlet x = 42;\n```";
        let parsed = parse_markdown_lines(md);
        assert_eq!(
            parsed.lines,
            vec![
                MarkdownLine::Heading {
                    level: 1,
                    text: "Big O".into()
                },
                MarkdownLine::Bullet {
                    text: "Lookup `O(1)`".into()
                },
                MarkdownLine::CodeLine {
                    text: "let x = 42;".into()
                },
            ]
        );
    }
}
