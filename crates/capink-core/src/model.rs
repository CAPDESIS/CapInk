use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Maximum number of samples per spatial chunk in [`Stroke::chunks`].
pub const CHUNK_SIZE: usize = 64;

/// Widest stroke or shape width (DIP) any tool can create (per-tool and config clamps stop at
/// 128). Loaded documents and renderers clamp to it, so a corrupt width cannot flood every tile.
pub const MAX_STROKE_WIDTH_DIP: f32 = 128.0;
/// Smallest legitimate text font size (DIP), matching `ToolsConfig` sanitization.
pub const MIN_TEXT_FONT_SIZE_DIP: f32 = 8.0;
/// Largest legitimate text font size (DIP), matching `ToolsConfig` sanitization.
pub const MAX_TEXT_FONT_SIZE_DIP: f32 = 128.0;
/// Smallest legitimate step badge radius (DIP), matching `ToolsConfig` sanitization.
pub const MIN_STEP_RADIUS_DIP: f32 = 6.0;
/// Largest legitimate step badge radius (DIP), matching `ToolsConfig` sanitization.
pub const MAX_STEP_RADIUS_DIP: f32 = 64.0;

#[inline]
fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// Clamps `value` into `min..=max`, falling back when non-finite (NaN/Inf).
#[inline]
pub fn clamp_finite_range(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

/// Bounds a shape/stroke width in DIP so culling pads and arrowheads stay finite.
#[inline]
pub fn clamp_width_dip(width_dip: f32) -> f32 {
    clamp_finite_range(width_dip, 4.0, 0.0, MAX_STROKE_WIDTH_DIP)
}

/// Validation errors returned when constructing or parsing core geometry/color types.
#[derive(Debug, Error)]
pub enum ModelError {
    /// Hex color string was malformed or contained non-ASCII/non-hex characters.
    #[error("invalid hex color '{0}'")]
    InvalidHexColor(String),
    /// Monitor dimensions, DPI scale, or refresh rate fell outside supported bounds.
    #[error(
        "invalid monitor (width={width}, height={height}, dpi_scale={dpi_scale}, refresh_rate_hz={refresh_rate_hz})"
    )]
    InvalidMonitor {
        /// Rejected monitor width (logical DIP or physical pixels depending on constructor).
        width: u32,
        /// Rejected monitor height (logical DIP or physical pixels depending on constructor).
        height: u32,
        /// Rejected DPI scale factor.
        dpi_scale: f32,
        /// Rejected refresh rate in Hz.
        refresh_rate_hz: u16,
    },
}

/// Axis-aligned bounding box in normalized monitor coordinates `[0.0..1.0]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Aabb2D {
    /// Minimum X bound.
    pub min_x: f32,
    /// Minimum Y bound.
    pub min_y: f32,
    /// Maximum X bound.
    pub max_x: f32,
    /// Maximum Y bound.
    pub max_y: f32,
}

impl Default for Aabb2D {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Aabb2D {
    /// Finite inverted sentinel representing an empty/uninitialized bounding box.
    pub const EMPTY: Self = Self {
        min_x: 1.0,
        min_y: 1.0,
        max_x: 0.0,
        max_y: 0.0,
    };

    /// Creates a bounding box directly from explicit `(min_x, min_y, max_x, max_y)` bounds.
    pub const fn new(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self {
            min_x,
            min_y,
            max_x,
            max_y,
        }
    }

    /// Creates a normalized bounding box spanning two points, or [`Self::EMPTY`] if any coordinate is non-finite.
    pub fn from_points(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
            return Self::EMPTY;
        }
        Self {
            min_x: x0.min(x1),
            min_y: y0.min(y1),
            max_x: x0.max(x1),
            max_y: y0.max(y1),
        }
    }

    /// Returns `true` when all bounds are finite and non-inverted (`min <= max`).
    pub fn is_valid(&self) -> bool {
        self.min_x.is_finite()
            && self.min_y.is_finite()
            && self.max_x.is_finite()
            && self.max_y.is_finite()
            && self.min_x <= self.max_x
            && self.min_y <= self.max_y
    }

    /// Expands this box to include finite point `(x, y)`.
    pub fn expand_point(&mut self, x: f32, y: f32) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        if !self.is_valid() {
            self.min_x = x;
            self.min_y = y;
            self.max_x = x;
            self.max_y = y;
        } else {
            self.min_x = self.min_x.min(x);
            self.min_y = self.min_y.min(y);
            self.max_x = self.max_x.max(x);
            self.max_y = self.max_y.max(y);
        }
    }

    /// Expands this box to enclose `other` when `other` is valid.
    pub fn expand_aabb(&mut self, other: Aabb2D) {
        if !other.is_valid() {
            return;
        }
        self.expand_point(other.min_x, other.min_y);
        self.expand_point(other.max_x, other.max_y);
    }

    /// Returns `true` when both boxes are valid and overlap.
    pub fn intersects(&self, other: Aabb2D) -> bool {
        self.is_valid()
            && other.is_valid()
            && self.min_x <= other.max_x
            && self.max_x >= other.min_x
            && self.min_y <= other.max_y
            && self.max_y >= other.min_y
    }

    /// Returns `true` when finite point `(x, y)` lies within this box expanded by non-negative `pad`.
    pub fn contains_point(&self, x: f32, y: f32, pad: f32) -> bool {
        if !self.is_valid() || !x.is_finite() || !y.is_finite() || !pad.is_finite() {
            return false;
        }
        let p = pad.max(0.0);
        x >= self.min_x - p && x <= self.max_x + p && y >= self.min_y - p && y <= self.max_y + p
    }
}

/// Chunked spatial index for long strokes (`CHUNK_SIZE = 64`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SegmentChunk {
    /// Inclusive index of the first sample in this chunk.
    pub start_idx: u32,
    /// Exclusive index past the last sample in this chunk.
    pub end_idx: u32,
    /// Bounding box covering the samples in this chunk.
    pub bounds: Aabb2D,
}

/// Premultiplied-ready sRGBA color (`0..=255`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ColorRgba {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
    /// Alpha channel (`0..=255`).
    pub a: u8,
}

impl ColorRgba {
    /// Creates an sRGBA color from raw 8-bit channels.
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Primary blue accent ink preset (`#4F7CFF`).
    pub const BLUE_ACCENT: Self = Self::new(0x4F, 0x7C, 0xFF, 0xFF);
    /// Coral red ink preset (`#FF4B5C`).
    pub const CORAL_RED: Self = Self::new(0xFF, 0x4B, 0x5C, 0xFF);
    /// Emerald green ink preset (`#22C55E`).
    pub const EMERALD: Self = Self::new(0x22, 0xC5, 0x5E, 0xFF);
    /// Amber yellow ink preset (`#FBBF24`).
    pub const AMBER: Self = Self::new(0xFB, 0xBF, 0x24, 0xFF);
    /// Chalk white ink preset (`#F8FAFC`).
    pub const CHALK_WHITE: Self = Self::new(0xF8, 0xFA, 0xFC, 0xFF);
    /// Ink black preset (`#111827`).
    pub const INK_BLACK: Self = Self::new(0x11, 0x18, 0x27, 0xFF);
    /// Translucent yellow highlighter preset (`#FACC1588`).
    pub const HIGHLIGHT_YELLOW: Self = Self::new(0xFA, 0xCC, 0x15, 0x88);
    /// High-visibility crimson laser pointer preset (`#FF2D55`).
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

    /// Parses a 6-digit (`#RRGGBB`) or 8-digit (`#RRGGBBAA`) ASCII hex color string.
    pub fn from_hex(hex: &str) -> Result<Self, ModelError> {
        let raw = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
        if !raw.is_ascii() {
            return Err(ModelError::InvalidHexColor(hex.to_owned()));
        }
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

    /// Formats this color as uppercase `#RRGGBB` when opaque or `#RRGGBBAA` when translucent.
    pub fn to_hex(self) -> String {
        if self.a == 255 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
        }
    }

    /// Converts 8-bit sRGBA channels to normalized `[0.0..=1.0]` floats.
    pub fn to_f32_rgba(self) -> [f32; 4] {
        [
            f32::from(self.r) / 255.0,
            f32::from(self.g) / 255.0,
            f32::from(self.b) / 255.0,
            f32::from(self.a) / 255.0,
        ]
    }
}

/// Canonical perceived-luma threshold (`0..=255`): colors with `luma > 160` are bright
/// (dark ink/text on them), colors at or below `160` are dark (light ink/text on them).
pub const BRIGHT_LUMA_THRESHOLD: f32 = 160.0;

/// Canonical perceived luma (`0.299*R + 0.587*G + 0.114*B`, alpha ignored) in `0..=255`.
/// Shared by renderers, PDF export, and toolbar chrome so contrast decisions stay identical.
#[inline]
pub fn perceived_luma(c: ColorRgba) -> f32 {
    0.299 * f32::from(c.r) + 0.587 * f32::from(c.g) + 0.114 * f32::from(c.b)
}

/// Returns `true` when the color is brighter than the canonical threshold (`luma > 160`).
#[inline]
pub fn is_bright_color(c: ColorRgba) -> bool {
    perceived_luma(c) > BRIGHT_LUMA_THRESHOLD
}

/// Chooses `INK_BLACK` on bright backgrounds (`luma > 160`) and `CHALK_WHITE` on dark ones.
#[inline]
pub fn contrast_text_color(bg: ColorRgba) -> ColorRgba {
    if is_bright_color(bg) {
        ColorRgba::INK_BLACK
    } else {
        ColorRgba::CHALK_WHITE
    }
}

/// Logical identifier for an attached display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MonitorId(pub u32);

/// Default monitor refresh rate when unspecified (`60 Hz`).
const DEFAULT_REFRESH_RATE_HZ: u16 = 60;
/// Minimum valid explicit monitor refresh rate (`30 Hz`).
const MIN_REFRESH_RATE_HZ: u16 = 30;
/// Maximum valid explicit monitor refresh rate (`1000 Hz`).
const MAX_REFRESH_RATE_HZ: u16 = 1_000;

fn default_refresh_rate_hz() -> u16 {
    DEFAULT_REFRESH_RATE_HZ
}

/// Fail-closed refresh-rate contract shared by deserialization and
/// `MonitorRect::with_refresh_rate_hz`.
///
/// - `0` / `1` are OS probe sentinels for "unknown / adapter default" -> `60 Hz`.
/// - `30..=1000` Hz is valid and preserved verbatim.
/// - Every other value (`2..=29`, `> 1000`) is rejected instead of silently clamped.
pub(crate) fn normalize_refresh_rate_hz(hz: u16) -> Result<u16, u16> {
    match hz {
        0 | 1 => Ok(DEFAULT_REFRESH_RATE_HZ),
        MIN_REFRESH_RATE_HZ..=MAX_REFRESH_RATE_HZ => Ok(hz),
        _ => Err(hz),
    }
}

/// Physical/DIP monitor rectangle with DPI scale (`1.0` = 96 DPI, `1.5` = 144 DPI).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RawMonitorRect")]
pub struct MonitorRect {
    /// Stable display identifier.
    pub id: MonitorId,
    /// Origin X in virtual-desktop DIPs.
    pub x: i32,
    /// Origin Y in virtual-desktop DIPs.
    pub y: i32,
    /// Exact virtual-desktop physical pixel X origin (avoids 1px rounding drift on mixed DPI).
    #[serde(default)]
    pub phys_x: i32,
    /// Exact virtual-desktop physical pixel Y origin (avoids 1px rounding drift on mixed DPI).
    #[serde(default)]
    pub phys_y: i32,
    /// Exact physical pixel width (`0` falls back to `(width * dpi_scale).round()`).
    #[serde(default)]
    pub phys_width: u32,
    /// Exact physical pixel height (`0` falls back to `(height * dpi_scale).round()`).
    #[serde(default)]
    pub phys_height: u32,
    /// Logical width in DIPs (`1..=16384`).
    pub width: u32,
    /// Logical height in DIPs (`1..=16384`).
    pub height: u32,
    /// Scale factor (`0.25..=8.0`), e.g. `1.0`, `1.25`, `1.5`, `2.0`.
    pub dpi_scale: f32,
    /// Native display refresh rate in Hz (`30..=1000`, default `60` when missing;
    /// explicit `0`/`1` OS probe sentinels normalize to `60`; other values are rejected).
    #[serde(default = "default_refresh_rate_hz")]
    pub refresh_rate_hz: u16,
}

#[derive(Deserialize)]
struct RawMonitorRect {
    id: MonitorId,
    x: i32,
    y: i32,
    #[serde(default)]
    phys_x: i32,
    #[serde(default)]
    phys_y: i32,
    #[serde(default)]
    phys_width: u32,
    #[serde(default)]
    phys_height: u32,
    width: u32,
    height: u32,
    dpi_scale: f32,
    #[serde(default = "default_refresh_rate_hz")]
    refresh_rate_hz: u16,
}

impl TryFrom<RawMonitorRect> for MonitorRect {
    type Error = String;

    fn try_from(raw: RawMonitorRect) -> Result<Self, Self::Error> {
        if raw.width == 0 || raw.width > 16_384 || raw.height == 0 || raw.height > 16_384 {
            return Err(format!(
                "invalid monitor logical dimensions {}x{} (must be in 1..=16384)",
                raw.width, raw.height
            ));
        }
        if !raw.dpi_scale.is_finite() || !(0.25..=8.0).contains(&raw.dpi_scale) {
            return Err(format!(
                "invalid monitor dpi_scale {} (must be finite in 0.25..=8.0)",
                raw.dpi_scale
            ));
        }
        if raw.phys_width > 16_384 || raw.phys_height > 16_384 {
            return Err(format!(
                "invalid monitor physical dimensions {}x{} (must be <= 16384)",
                raw.phys_width, raw.phys_height
            ));
        }
        let refresh_rate_hz = normalize_refresh_rate_hz(raw.refresh_rate_hz).map_err(|invalid| {
            format!(
                "invalid monitor refresh_rate_hz {invalid} (expected 0/1 for default 60 Hz or 30..=1000 Hz)"
            )
        })?;
        Ok(Self {
            id: raw.id,
            x: raw.x,
            y: raw.y,
            phys_x: raw.phys_x,
            phys_y: raw.phys_y,
            phys_width: raw.phys_width,
            phys_height: raw.phys_height,
            width: raw.width,
            height: raw.height,
            dpi_scale: raw.dpi_scale,
            refresh_rate_hz,
        })
    }
}

impl MonitorRect {
    /// Creates a validated monitor rectangle deriving physical origin from `dpi_scale`.
    pub fn new(
        id: MonitorId,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
        dpi_scale: f32,
    ) -> Result<Self, ModelError> {
        let phys_x = ((f64::from(x)) * f64::from(dpi_scale)).round() as i32;
        let phys_y = ((f64::from(y)) * f64::from(dpi_scale)).round() as i32;
        Self::with_physical_origin(id, x, y, phys_x, phys_y, width, height, dpi_scale)
    }

    /// Creates a validated monitor rectangle with an explicit physical pixel origin.
    #[allow(clippy::too_many_arguments)]
    pub fn with_physical_origin(
        id: MonitorId,
        x: i32,
        y: i32,
        phys_x: i32,
        phys_y: i32,
        width: u32,
        height: u32,
        dpi_scale: f32,
    ) -> Result<Self, ModelError> {
        if width == 0
            || height == 0
            || width > 16_384
            || height > 16_384
            || !dpi_scale.is_finite()
            || !(0.25..=8.0).contains(&dpi_scale)
        {
            return Err(ModelError::InvalidMonitor {
                width,
                height,
                dpi_scale,
                refresh_rate_hz: DEFAULT_REFRESH_RATE_HZ,
            });
        }
        Ok(Self {
            id,
            x,
            y,
            phys_x,
            phys_y,
            phys_width: 0,
            phys_height: 0,
            width,
            height,
            dpi_scale,
            refresh_rate_hz: DEFAULT_REFRESH_RATE_HZ,
        })
    }

    /// Creates a validated monitor rectangle with explicit physical pixel origin and dimensions.
    #[allow(clippy::too_many_arguments)]
    pub fn with_physical_bounds(
        id: MonitorId,
        x_dip: i32,
        y_dip: i32,
        width_dip: u32,
        height_dip: u32,
        phys_x: i32,
        phys_y: i32,
        phys_width: u32,
        phys_height: u32,
        dpi_scale: f32,
    ) -> Result<Self, ModelError> {
        if width_dip == 0
            || height_dip == 0
            || width_dip > 16_384
            || height_dip > 16_384
            || !dpi_scale.is_finite()
            || !(0.25..=8.0).contains(&dpi_scale)
        {
            return Err(ModelError::InvalidMonitor {
                width: width_dip,
                height: height_dip,
                dpi_scale,
                refresh_rate_hz: DEFAULT_REFRESH_RATE_HZ,
            });
        }
        if phys_width == 0 || phys_height == 0 || phys_width > 16_384 || phys_height > 16_384 {
            return Err(ModelError::InvalidMonitor {
                width: phys_width,
                height: phys_height,
                dpi_scale,
                refresh_rate_hz: DEFAULT_REFRESH_RATE_HZ,
            });
        }
        Ok(Self {
            id,
            x: x_dip,
            y: y_dip,
            phys_x,
            phys_y,
            phys_width,
            phys_height,
            width: width_dip,
            height: height_dip,
            dpi_scale,
            refresh_rate_hz: DEFAULT_REFRESH_RATE_HZ,
        })
    }

    /// Sets the detected native monitor refresh rate in Hz.
    ///
    /// `0` and `1` are OS "unknown / adapter default" sentinels normalized to `60 Hz`;
    /// values in `30..=1000` are preserved; any other value returns
    /// `ModelError::InvalidMonitor` instead of being silently clamped.
    pub fn with_refresh_rate_hz(mut self, hz: u16) -> Result<Self, ModelError> {
        let refresh_rate_hz =
            normalize_refresh_rate_hz(hz).map_err(|_| ModelError::InvalidMonitor {
                width: self.width,
                height: self.height,
                dpi_scale: self.dpi_scale,
                refresh_rate_hz: hz,
            })?;
        self.refresh_rate_hz = refresh_rate_hz;
        Ok(self)
    }

    /// Physical pixel width.
    pub fn physical_width(self) -> u32 {
        if self.phys_width > 0 {
            self.phys_width
        } else {
            ((self.width as f32) * self.dpi_scale).round().max(1.0) as u32
        }
    }

    /// Physical pixel height.
    pub fn physical_height(self) -> u32 {
        if self.phys_height > 0 {
            self.phys_height
        } else {
            ((self.height as f32) * self.dpi_scale).round().max(1.0) as u32
        }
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
        (
            nx * (self.physical_width() as f32),
            ny * (self.physical_height() as f32),
        )
    }

    /// Converts physical monitor pixel coordinates into normalized `[0.0..1.0]`.
    pub fn physical_to_normalized(self, px: f32, py: f32) -> (f32, f32) {
        (
            px / (self.physical_width() as f32).max(1.0),
            py / (self.physical_height() as f32).max(1.0),
        )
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
    /// Normalized X coordinate `[0.0..=1.0]`.
    pub x: f32,
    /// Normalized Y coordinate `[0.0..=1.0]`.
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
    /// Creates a sanitized pointer sample, replacing non-finite values and clamping pressure to `[0.05..=1.0]`.
    pub fn new(x: f32, y: f32, pressure: f32, timestamp_us: u64) -> Self {
        Self {
            x: finite_or(x, 0.0),
            y: finite_or(y, 0.0),
            pressure: finite_or(pressure, 0.5).clamp(0.05, 1.0),
            tilt_x: 0.0,
            tilt_y: 0.0,
            timestamp_us,
        }
    }

    /// Applies stylus tilt angles in degrees, clamping each axis to `[-90.0..=90.0]`.
    pub fn with_tilt(mut self, tilt_x: f32, tilt_y: f32) -> Self {
        self.tilt_x = finite_or(tilt_x, 0.0).clamp(-90.0, 90.0);
        self.tilt_y = finite_or(tilt_y, 0.0).clamp(-90.0, 90.0);
        self
    }
}

/// Converts a hue angle in degrees to a vivid neon sRGBA color with the given `alpha`.
#[inline]
pub fn hsv_to_rgba(hue_deg: f32, alpha: u8) -> ColorRgba {
    let h = if hue_deg.is_finite() {
        hue_deg.rem_euclid(360.0) / 60.0
    } else {
        0.0
    };
    let sector = (h.floor() as u8) % 6;
    let f = h - h.floor();
    // Vivid high-saturation neon Ink palette (S=0.88, V=0.98) for legible dark/light overlay ink.
    let v = 250.0f32;
    let p = 250.0 * 0.12;
    let q = 250.0 * (1.0 - 0.88 * f);
    let t = 250.0 * (1.0 - 0.88 * (1.0 - f));
    let (r, g, b) = match sector {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    ColorRgba::new(r.round() as u8, g.round() as u8, b.round() as u8, alpha)
}

#[inline]
const fn default_opacity_one() -> f32 {
    1.0
}

#[inline]
const fn default_custom_board_color_model() -> ColorRgba {
    ColorRgba::new(22, 48, 38, 255)
}

/// Evaluates a continuous rainbow gradient ink color at `arc_len_dip` along a stroke seeded at `seed_deg`.
#[inline]
pub fn rainbow_color_at_arc(seed_deg: f32, arc_len_dip: f32, alpha: u8) -> ColorRgba {
    let seed = if seed_deg.is_finite() { seed_deg } else { 0.0 };
    let arc = if arc_len_dip.is_finite() {
        arc_len_dip.max(0.0)
    } else {
        0.0
    };
    hsv_to_rgba(seed + arc * 0.45, alpha)
}

/// Active annotation or presentation tool mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ToolKind {
    /// Freehand opaque pen ink.
    Pen,
    /// Translucent marker highlighter.
    Highlighter,
    /// Whole-stroke eraser.
    EraserStroke,
    /// Area/region eraser.
    EraserArea,
    /// Straight line segment tool.
    Line,
    /// Directional arrow shape tool.
    Arrow,
    /// Rectangle shape tool.
    Rect,
    /// Ellipse/circle shape tool.
    Ellipse,
    /// Multi-line Markdown text block tool.
    TextBlock,
    /// Numbered step badge tool.
    StepBadge,
    /// Ephemeral laser pointer trail tool.
    Laser,
    /// Screen-dimming spotlight focus tool.
    Spotlight,
    /// Solid redaction rectangle tool.
    Redact,
}

/// Overlay canvas background mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum BoardMode {
    /// Transparent overlay showing the live desktop beneath annotations.
    #[default]
    Transparent,
    /// Opaque light whiteboard backdrop.
    Whiteboard,
    /// Opaque dark blackboard backdrop.
    Blackboard,
    /// Frozen screenshot backdrop captured when entering freeze mode.
    FrozenScreen,
    /// Solid custom-colored board backdrop.
    CustomColor,
}

/// Optional background guide pattern drawn on opaque board modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum GridStyle {
    /// No guide pattern.
    #[default]
    Blank,
    /// Regular dot-grid pattern.
    Dots,
    /// Horizontal ruled lines.
    Ruled,
    /// Orthogonal graph grid.
    Grid,
}

/// Stroke dash pattern for freehand strokes and vector shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum StrokeStyleKind {
    /// Continuous solid line.
    #[default]
    Solid,
    /// Repeating dashed line.
    Dashed,
    /// Repeating dotted line.
    Dotted,
}

/// Freehand ink or laser stroke recorded on a board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    /// Unique monotonic item identifier.
    pub id: u64,
    /// Tool that produced this stroke.
    pub tool: ToolKind,
    /// Base stroke color (ignored when `rainbow` is `true`).
    pub color: ColorRgba,
    /// Base stroke width in DIPs at `pressure = 1.0`.
    pub base_width_dip: f32,
    /// Ordered normalized pointer samples along the stroke.
    pub points: Vec<PointSample>,
    /// Whether the stroke automatically fades out after creation.
    pub fading: bool,
    /// Remaining opacity multiplier `[0.0..=1.0]` for fading ink / laser.
    pub opacity: f32,
    /// Monotonic creation timestamp in microseconds.
    pub created_at_us: u64,
    /// Line dash style.
    #[serde(default)]
    pub style: StrokeStyleKind,
    /// Whether the stroke renders with a continuous rainbow gradient.
    #[serde(default)]
    pub rainbow: bool,
    /// Starting hue angle in degrees for rainbow ink strokes.
    #[serde(default)]
    pub rainbow_seed_deg: f32,
    /// Cached normalized bounding box across all samples.
    #[serde(skip)]
    pub bounds: Aabb2D,
    /// Cached spatial chunks for fast hit-testing and culling.
    #[serde(skip)]
    pub chunks: Vec<SegmentChunk>,
}

impl Default for Stroke {
    fn default() -> Self {
        Self {
            id: 0,
            tool: ToolKind::Pen,
            color: ColorRgba::BLUE_ACCENT,
            base_width_dip: 4.0,
            points: Vec::new(),
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
            style: StrokeStyleKind::Solid,
            rainbow: false,
            rainbow_seed_deg: 0.0,
            bounds: Aabb2D::EMPTY,
            chunks: Vec::new(),
        }
    }
}

impl Stroke {
    /// Recomputes normalized bounding box and `CHUNK_SIZE`-point spatial chunks.
    pub fn recompute_bounds(&mut self) {
        self.bounds = Aabb2D::EMPTY;
        self.chunks.clear();
        let len = self.points.len();
        if len == 0 {
            return;
        }
        if len == 1 {
            let p = &self.points[0];
            self.bounds.expand_point(p.x, p.y);
            self.chunks.push(SegmentChunk {
                start_idx: 0,
                end_idx: 1,
                bounds: self.bounds,
            });
            return;
        }

        let step = CHUNK_SIZE.saturating_sub(1).max(1);
        let mut start = 0usize;
        while start + 1 < len {
            let end = (start + CHUNK_SIZE).min(len);
            let mut chunk_bounds = Aabb2D::EMPTY;
            for p in &self.points[start..end] {
                chunk_bounds.expand_point(p.x, p.y);
                self.bounds.expand_point(p.x, p.y);
            }
            self.chunks.push(SegmentChunk {
                start_idx: start as u32,
                end_idx: end as u32,
                bounds: chunk_bounds,
            });
            if end == len {
                break;
            }
            start += step;
        }
    }
}

/// Geometric vector shape primitive stored on a board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ShapeKind {
    /// Straight line segment.
    Line,
    /// Line with arrowhead at the end point.
    Arrow,
    /// Axis-aligned rectangle.
    Rect,
    /// Axis-aligned ellipse.
    Ellipse,
    /// Solid redaction block.
    Redact,
}

/// Vector shape annotation recorded on a board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapeItem {
    /// Unique monotonic item identifier.
    pub id: u64,
    /// Geometric shape primitive.
    pub kind: ShapeKind,
    /// Stroke/fill color.
    pub color: ColorRgba,
    /// Outline width in DIPs.
    pub width_dip: f32,
    /// Start point in normalized monitor coordinates.
    pub start: (f32, f32),
    /// End point in normalized monitor coordinates.
    pub end: (f32, f32),
    /// Whether closed shapes render filled.
    pub filled: bool,
    /// Outline dash style.
    #[serde(default)]
    pub style: StrokeStyleKind,
    /// Whether the shape automatically fades out after creation.
    #[serde(default)]
    pub fading: bool,
    /// Remaining opacity multiplier `[0.0..=1.0]`.
    #[serde(default = "default_opacity_one")]
    pub opacity: f32,
    /// Monotonic creation timestamp in microseconds.
    #[serde(default)]
    pub created_at_us: u64,
    /// Cached normalized bounding box enclosing `start` and `end`.
    #[serde(default)]
    pub bounds: Aabb2D,
}

impl Default for ShapeItem {
    fn default() -> Self {
        Self {
            id: 0,
            kind: ShapeKind::Rect,
            color: ColorRgba::BLUE_ACCENT,
            width_dip: 4.0,
            start: (0.0, 0.0),
            end: (0.0, 0.0),
            filled: false,
            style: StrokeStyleKind::Solid,
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
            bounds: Aabb2D::EMPTY,
        }
    }
}

impl ShapeItem {
    /// Recomputes the cached normalized bounding box from `start` and `end`.
    pub fn recompute_bounds(&mut self) {
        self.bounds = Aabb2D::from_points(self.start.0, self.start.1, self.end.0, self.end.1);
    }
}

/// Owned parsed Markdown line inside a [`MarkdownBlock`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownLine {
    /// ATX heading line (`#`, `##`, `###`).
    Heading {
        /// Heading level (`1..=3`).
        level: u8,
        /// Heading text without leading `#` markers.
        text: String,
    },
    /// Bullet list item (`- ` or `* `).
    Bullet {
        /// Bullet text without the list marker.
        text: String,
    },
    /// Line inside a fenced code block.
    CodeLine {
        /// Raw verbatim code line text.
        text: String,
    },
    /// Plain paragraph text line with inline backticks stripped.
    Paragraph {
        /// Rendered paragraph text.
        text: String,
    },
}

/// Sequence of owned parsed Markdown lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkdownBlock {
    /// Ordered parsed lines.
    pub lines: Vec<MarkdownLine>,
}

/// Zero-copy borrowed Markdown line emitted by [`iter_markdown_lines`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownLineRef<'a> {
    /// ATX heading line (`#`, `##`, `###`).
    Heading {
        /// Heading level (`1..=3`).
        level: u8,
        /// Borrowed heading text without leading `#` markers.
        text: &'a str,
    },
    /// Bullet list item (`- ` or `* `).
    Bullet {
        /// Borrowed bullet text without the list marker.
        text: &'a str,
    },
    /// Line inside a fenced code block.
    CodeLine {
        /// Borrowed verbatim code line text.
        text: &'a str,
    },
    /// Plain paragraph text line with inline backticks stripped when present.
    Paragraph {
        /// Borrowed or owned paragraph text.
        text: std::borrow::Cow<'a, str>,
    },
}

/// Zero-allocation Markdown line iterator supporting headings, bullets, and fenced code blocks.
pub fn iter_markdown_lines<'a>(source: &'a str) -> impl Iterator<Item = MarkdownLineRef<'a>> {
    let mut in_code_fence = false;
    source.lines().filter_map(move |raw| {
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            return None;
        }
        if in_code_fence {
            return Some(MarkdownLineRef::CodeLine { text: raw });
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            Some(MarkdownLineRef::Heading {
                level: 3,
                text: rest,
            })
        } else if let Some(rest) = trimmed.strip_prefix("## ") {
            Some(MarkdownLineRef::Heading {
                level: 2,
                text: rest,
            })
        } else if let Some(rest) = trimmed.strip_prefix("# ") {
            Some(MarkdownLineRef::Heading {
                level: 1,
                text: rest,
            })
        } else if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            Some(MarkdownLineRef::Bullet { text: rest })
        } else if raw.as_bytes().contains(&b'`') {
            Some(MarkdownLineRef::Paragraph {
                text: std::borrow::Cow::Owned(raw.replace('`', "")),
            })
        } else {
            Some(MarkdownLineRef::Paragraph {
                text: std::borrow::Cow::Borrowed(raw),
            })
        }
    })
}

/// Lightweight deterministic Markdown parser supporting headings, bullets, and fenced code blocks.
pub fn parse_markdown_lines(source: &str) -> MarkdownBlock {
    let lines = iter_markdown_lines(source)
        .map(|item| match item {
            MarkdownLineRef::Heading { level, text } => MarkdownLine::Heading {
                level,
                text: text.to_owned(),
            },
            MarkdownLineRef::Bullet { text } => MarkdownLine::Bullet {
                text: text.to_owned(),
            },
            MarkdownLineRef::CodeLine { text } => MarkdownLine::CodeLine {
                text: text.to_owned(),
            },
            MarkdownLineRef::Paragraph { text } => MarkdownLine::Paragraph {
                text: text.into_owned(),
            },
        })
        .collect();
    MarkdownBlock { lines }
}

/// Default cross-platform UI font family name for text annotations.
pub const DEFAULT_TEXT_FONT_FAMILY: &str = "Segoe UI";
/// Curated cross-platform font families surfaced across Settings, Tray, and Web demo.
pub const PRESET_FONT_FAMILIES: &[&str] = &[
    "Segoe UI",
    "Consolas",
    "Cascadia Code",
    "Georgia",
    "Calibri",
    "Arial",
    "Times New Roman",
    "Segoe Print",
    "Comic Sans MS",
    "Impact",
];

/// Returns an owned copy of [`DEFAULT_TEXT_FONT_FAMILY`].
pub fn default_text_font_family() -> String {
    DEFAULT_TEXT_FONT_FAMILY.to_owned()
}

/// Sanitizes an arbitrary font family name (strips control chars, trims, collapses spaces, caps at 64 chars).
pub fn sanitize_font_family(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len().min(64));
    let mut last_was_space = false;
    let mut char_count = 0usize;
    for ch in raw.chars() {
        if ch.is_control() {
            if !last_was_space && !out.is_empty() {
                out.push(' ');
                last_was_space = true;
                char_count += 1;
            }
            continue;
        }
        if ch.is_whitespace() {
            if !last_was_space && !out.is_empty() {
                out.push(' ');
                last_was_space = true;
                char_count += 1;
            }
            continue;
        }
        if char_count >= 64 {
            break;
        }
        out.push(ch);
        last_was_space = false;
        char_count += 1;
    }
    while out.ends_with(' ') {
        out.pop();
    }
    if out.is_empty() {
        default_text_font_family()
    } else {
        out
    }
}

/// Broad typographic family category used for cross-platform fallback and PDF Base-14 font mapping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontGenericCategory {
    /// Sans-serif typeface family.
    Sans,
    /// Serif typeface family.
    Serif,
    /// Fixed-width monospace typeface family.
    Monospace,
    /// Handwritten/script typeface family.
    Handwritten,
}

/// Classifies a font family name into a generic fallback bucket (`Sans`, `Serif`, `Monospace`, `Handwritten`).
pub fn classify_font_family(family: &str) -> FontGenericCategory {
    let lower = family.to_ascii_lowercase();
    if [
        "mono",
        "consolas",
        "cascadia",
        "courier",
        "fira",
        "jetbrains",
        "code",
        "hack",
        "inconsolata",
        "menlo",
        "lucide console",
        "lucida console",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        FontGenericCategory::Monospace
    } else if [
        "serif",
        "georgia",
        "times",
        "garamond",
        "palatino",
        "cambria",
        "baskerville",
        "book",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        FontGenericCategory::Serif
    } else if [
        "comic", "print", "script", "hand", "brush", "mv boli", "bradley", "ink free",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        FontGenericCategory::Handwritten
    } else {
        FontGenericCategory::Sans
    }
}

/// Committed Markdown text annotation placed on a board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextItem {
    /// Unique monotonic item identifier.
    pub id: u64,
    /// Text foreground color.
    pub color: ColorRgba,
    /// Anchor position in normalized monitor coordinates.
    pub pos: (f32, f32),
    /// Font size in DIPs.
    pub font_size_dip: f32,
    /// Sanitized font family name.
    #[serde(default = "default_text_font_family")]
    pub font_family: String,
    /// Whether text renders bold.
    #[serde(default)]
    pub bold: bool,
    /// Whether text renders italic.
    #[serde(default)]
    pub italic: bool,
    /// Whether text renders on a contrasting pill backdrop.
    #[serde(default)]
    pub background_pill: bool,
    /// Raw Markdown source text.
    pub markdown: String,
    /// Whether the text block automatically fades out.
    #[serde(default)]
    pub fading: bool,
    /// Remaining opacity multiplier `[0.0..=1.0]`.
    #[serde(default = "default_opacity_one")]
    pub opacity: f32,
    /// Monotonic creation timestamp in microseconds.
    #[serde(default)]
    pub created_at_us: u64,
    /// Cached normalized bounding box estimated for the viewport.
    #[serde(default)]
    pub bounds: Aabb2D,
}

impl Default for TextItem {
    fn default() -> Self {
        Self {
            id: 0,
            color: ColorRgba::CHALK_WHITE,
            pos: (0.0, 0.0),
            font_size_dip: 18.0,
            font_family: default_text_font_family(),
            bold: false,
            italic: false,
            background_pill: false,
            markdown: String::new(),
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
            bounds: Aabb2D::EMPTY,
        }
    }
}

impl TextItem {
    /// Computes an approximate normalized bounding box using monitor DIP dimensions.
    pub fn estimate_bounds(
        pos: (f32, f32),
        font_size_dip: f32,
        text: &str,
        viewport_width_dip: f32,
        viewport_height_dip: f32,
    ) -> Aabb2D {
        let w = viewport_width_dip.max(1.0);
        let h = viewport_height_dip.max(1.0);
        let size = font_size_dip.max(8.0);
        let line_count = text.lines().count().max(1);
        let max_chars = text
            .lines()
            .map(|l| l.chars().count())
            .max()
            .unwrap_or(1)
            .max(1);
        let width_norm = ((max_chars as f32) * size * 0.62 + size * 0.6) / w;
        let height_norm = ((line_count as f32) * size * 1.35 + size * 0.4) / h;
        let x0 = finite_or(pos.0, 0.0);
        let y0 = finite_or(pos.1, 0.0) - (size / h);
        Aabb2D::new(
            x0.clamp(0.0, 1.0),
            y0.clamp(0.0, 1.0),
            (x0 + width_norm).clamp(0.0, 1.0),
            (y0 + height_norm + (size / h)).clamp(0.0, 1.0),
        )
    }

    /// Updates `self.bounds` using [`Self::estimate_bounds`] for the given viewport DIP size.
    pub fn recompute_bounds(&mut self, viewport_width_dip: f32, viewport_height_dip: f32) {
        self.bounds = Self::estimate_bounds(
            self.pos,
            self.font_size_dip,
            &self.markdown,
            viewport_width_dip,
            viewport_height_dip,
        );
    }
}

/// Numbered circular step badge annotation placed on a board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StepBadgeItem {
    /// Unique monotonic item identifier.
    pub id: u64,
    /// Displayed step number.
    pub number: u32,
    /// Badge center in normalized monitor coordinates.
    pub pos: (f32, f32),
    /// Badge fill color.
    pub color: ColorRgba,
    /// Badge radius in DIPs.
    pub radius_dip: f32,
    /// Whether the badge automatically fades out.
    #[serde(default)]
    pub fading: bool,
    /// Remaining opacity multiplier `[0.0..=1.0]`.
    #[serde(default = "default_opacity_one")]
    pub opacity: f32,
    /// Monotonic creation timestamp in microseconds.
    #[serde(default)]
    pub created_at_us: u64,
}

impl Default for StepBadgeItem {
    fn default() -> Self {
        Self {
            id: 0,
            number: 1,
            pos: (0.0, 0.0),
            color: ColorRgba::BLUE_ACCENT,
            radius_dip: 14.0,
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
        }
    }
}

/// In-progress text editing buffer before committing a [`TextItem`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveTextSession {
    /// Anchor position in normalized monitor coordinates.
    pub pos: (f32, f32),
    /// Editable UTF-8 text buffer.
    pub buffer: String,
    /// Active font size in DIPs.
    pub font_size_dip: f32,
    /// Active font family name.
    #[serde(default = "default_text_font_family")]
    pub font_family: String,
    /// Bold flag for the active text session.
    #[serde(default)]
    pub bold: bool,
    /// Italic flag for the active text session.
    #[serde(default)]
    pub italic: bool,
    /// Background-pill flag for the active text session.
    #[serde(default)]
    pub background_pill: bool,
    /// Active text color.
    pub color: ColorRgba,
    /// Caret position measured in Unicode scalar values.
    pub cursor_char_idx: usize,
    /// Original `(index, item)` snapshot when editing an existing text block.
    #[serde(skip)]
    pub editing_original: Option<(usize, TextItem)>,
}

impl Default for ActiveTextSession {
    fn default() -> Self {
        Self {
            pos: (0.0, 0.0),
            buffer: String::new(),
            font_size_dip: 18.0,
            font_family: default_text_font_family(),
            bold: false,
            italic: false,
            background_pill: false,
            color: ColorRgba::CHALK_WHITE,
            cursor_char_idx: 0,
            editing_original: None,
        }
    }
}

/// Captured RGBA frame buffer backing freeze-screen mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrozenFrame {
    /// Frame width in physical pixels.
    pub width: u32,
    /// Frame height in physical pixels.
    pub height: u32,
    /// Tightly packed RGBA8 pixel data (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

/// Serializable annotation document for a single monitor page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardDocument {
    /// Document format schema version.
    #[serde(default = "BoardDocument::current_schema_version")]
    pub schema_version: u32,
    /// Monitor geometry associated with this board.
    pub monitor: MonitorRect,
    /// Board backdrop mode.
    #[serde(default)]
    pub mode: BoardMode,
    /// Custom backdrop color used when `mode` is [`BoardMode::CustomColor`].
    #[serde(default = "default_custom_board_color_model")]
    pub custom_board_color: ColorRgba,
    /// Background guide grid style.
    #[serde(default)]
    pub grid: GridStyle,
    /// Recorded freehand strokes.
    #[serde(default)]
    pub strokes: Vec<Stroke>,
    /// Recorded geometric shapes.
    #[serde(default)]
    pub shapes: Vec<ShapeItem>,
    /// Recorded Markdown text blocks.
    #[serde(default)]
    pub texts: Vec<TextItem>,
    /// Recorded numbered step badges.
    #[serde(default)]
    pub steps: Vec<StepBadgeItem>,
}

impl BoardDocument {
    /// Current serialized schema version for [`BoardDocument`].
    pub const CURRENT_SCHEMA_VERSION: u32 = 1;

    const fn current_schema_version() -> u32 {
        Self::CURRENT_SCHEMA_VERSION
    }

    /// Creates an empty transparent board document bound to `monitor`.
    pub fn new(monitor: MonitorRect) -> Self {
        Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            monitor,
            mode: BoardMode::Transparent,
            custom_board_color: default_custom_board_color_model(),
            grid: GridStyle::Blank,
            strokes: Vec::new(),
            shapes: Vec::new(),
            texts: Vec::new(),
            steps: Vec::new(),
        }
    }

    /// Recomputes cached spatial bounds across strokes, shapes, and text items.
    pub fn recompute_all_bounds(&mut self) {
        let w = self.monitor.width as f32;
        let h = self.monitor.height as f32;
        for stroke in &mut self.strokes {
            stroke.recompute_bounds();
        }
        for shape in &mut self.shapes {
            shape.recompute_bounds();
        }
        for text in &mut self.texts {
            text.recompute_bounds(w, h);
        }
    }
}

/// Multi-page deck of boards with metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoardDeck {
    /// Deck format schema version.
    #[serde(default = "BoardDeck::current_schema_version")]
    pub schema_version: u32,
    /// Human-readable deck title.
    #[serde(default)]
    pub title: String,
    /// Zero-based index of the currently active page.
    #[serde(default)]
    pub active_page_index: usize,
    /// Ordered board pages belonging to this deck.
    #[serde(default)]
    pub pages: Vec<BoardDocument>,
}

impl BoardDeck {
    /// Current serialized schema version for [`BoardDeck`].
    pub const CURRENT_SCHEMA_VERSION: u32 = 1;

    const fn current_schema_version() -> u32 {
        Self::CURRENT_SCHEMA_VERSION
    }

    /// Creates a new deck starting on page `0` with the provided `title` and `pages`.
    pub fn new(title: impl Into<String>, pages: Vec<BoardDocument>) -> Self {
        Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            title: title.into(),
            active_page_index: 0,
            pages,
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
    fn monitor_rect_validation_and_physical_origin() {
        assert!(MonitorRect::new(MonitorId(1), 0, 0, 0, 1080, 1.0).is_err());
        assert!(MonitorRect::new(MonitorId(1), 0, 0, 20000, 1080, 1.0).is_err());
        assert!(MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, f32::NAN).is_err());
        assert!(MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 0.1).is_err());
        assert!(MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 9.0).is_err());

        let m = MonitorRect::with_physical_origin(MonitorId(2), 1280, 0, 1920, 0, 1920, 1080, 1.5)
            .unwrap();
        assert_eq!(m.phys_x, 1920);
        assert_eq!(m.phys_y, 0);
        assert_eq!(m.phys_width, 0);
        assert_eq!(m.phys_height, 0);
        assert_eq!(m.physical_width(), 2880);
        assert_eq!(m.physical_height(), 1620);

        // ASUS Zenbook S 14: 2880x1800 @ 1.75x (1646x1029 DIP) without phys bounds would round to 2881x1801
        let fallback_zenbook =
            MonitorRect::with_physical_origin(MonitorId(3), 0, 0, 0, 0, 1646, 1029, 1.75).unwrap();
        assert_eq!(fallback_zenbook.physical_width(), 2881);
        assert_eq!(fallback_zenbook.physical_height(), 1801);

        let exact_zenbook = MonitorRect::with_physical_bounds(
            MonitorId(3),
            0,
            0,
            1646,
            1029,
            0,
            0,
            2880,
            1800,
            1.75,
        )
        .unwrap();
        assert_eq!(exact_zenbook.physical_width(), 2880);
        assert_eq!(exact_zenbook.physical_height(), 1800);

        assert!(
            MonitorRect::with_physical_bounds(MonitorId(3), 0, 0, 1646, 1029, 0, 0, 0, 1800, 1.75)
                .is_err()
        );
        assert!(
            MonitorRect::with_physical_bounds(
                MonitorId(3),
                0,
                0,
                1646,
                1029,
                0,
                0,
                2880,
                16_385,
                1.75
            )
            .is_err()
        );
    }

    #[test]
    fn point_sample_sanitizes_nan_and_inf() {
        let p = PointSample::new(f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 42)
            .with_tilt(f32::NAN, 150.0);
        assert_eq!(p.x, 0.0);
        assert_eq!(p.y, 0.0);
        assert_eq!(p.pressure, 0.5);
        assert_eq!(p.tilt_x, 0.0);
        assert_eq!(p.tilt_y, 90.0);
    }

    #[test]
    fn aabb_and_stroke_chunk_recompute_bounds() {
        let mut a = Aabb2D::default();
        assert!(!a.is_valid());
        a.expand_point(0.2, 0.3);
        a.expand_point(0.6, 0.8);
        assert!(a.is_valid());
        assert!(a.intersects(Aabb2D::new(0.5, 0.5, 0.9, 0.9)));
        assert!(!a.intersects(Aabb2D::new(0.7, 0.5, 0.9, 0.9)));

        let pts: Vec<PointSample> = (0..130)
            .map(|i| {
                let t = (i as f32) / 130.0;
                PointSample::new(t, t * 0.5, 0.5, i as u64 * 1000)
            })
            .collect();
        let mut s = Stroke {
            id: 1,
            tool: ToolKind::Pen,
            color: ColorRgba::BLUE_ACCENT,
            base_width_dip: 4.0,
            points: pts,
            ..Default::default()
        };
        s.recompute_bounds();
        assert!(s.bounds.is_valid());
        assert!(s.chunks.len() >= 2);
        assert_eq!(s.chunks[0].start_idx, 0);
        assert_eq!(s.chunks[0].end_idx, CHUNK_SIZE as u32);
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

    #[test]
    fn aabb_color_monitor_chunks_and_markdown_edge_cases() {
        // Aabb2D NaN / contains_point edge cases
        assert!(!Aabb2D::from_points(f32::NAN, 0.0, 1.0, 1.0).is_valid());
        let aabb = Aabb2D::from_points(0.8, 0.7, 0.2, 0.3);
        assert_eq!(aabb, Aabb2D::new(0.2, 0.3, 0.8, 0.7));
        assert!(!aabb.contains_point(f32::NAN, 0.5, 0.1));
        assert!(!aabb.contains_point(0.5, 0.5, f32::INFINITY));
        assert!(aabb.contains_point(0.5, 0.5, -0.5)); // negative pad clamped to 0.0
        assert!(!aabb.contains_point(0.15, 0.5, 0.01));

        // ColorRgba::from_hex whitespace trim & invalid hex
        assert_eq!(
            ColorRgba::from_hex("  #22c55e  ").unwrap(),
            ColorRgba::EMERALD
        );
        assert!(ColorRgba::from_hex("#ZZZZZZ").is_err());
        assert!(ColorRgba::from_hex("#1234567G").is_err());

        // Negative monitor coords
        let neg_mon = MonitorRect::new(MonitorId(3), -1920, -1080, 1920, 1080, 1.0).unwrap();
        assert!(neg_mon.contains_virtual_dip(-1920.0, -1080.0));
        assert!(neg_mon.contains_virtual_dip(-1.0, -1.0));
        assert!(!neg_mon.contains_virtual_dip(0.0, 0.0));
        assert_eq!(
            neg_mon.virtual_dip_to_normalized(-960.0, -540.0),
            (0.5, 0.5)
        );

        // Stroke chunking for 0, 1, 64, 65, 130 points
        let make_stroke = |n: usize| -> Stroke {
            let pts = (0..n)
                .map(|i| PointSample::new((i as f32) / (n.max(1) as f32), 0.5, 0.5, i as u64))
                .collect();
            let mut s = Stroke {
                id: 1,
                tool: ToolKind::Pen,
                color: ColorRgba::BLUE_ACCENT,
                base_width_dip: 4.0,
                points: pts,
                ..Default::default()
            };
            s.recompute_bounds();
            s
        };
        let s0 = make_stroke(0);
        assert!(!s0.bounds.is_valid());
        assert!(s0.chunks.is_empty());

        let s1 = make_stroke(1);
        assert!(s1.bounds.is_valid());
        assert_eq!(s1.chunks.len(), 1);
        assert_eq!((s1.chunks[0].start_idx, s1.chunks[0].end_idx), (0, 1));

        let s64 = make_stroke(64);
        assert_eq!(s64.chunks.len(), 1);
        assert_eq!((s64.chunks[0].start_idx, s64.chunks[0].end_idx), (0, 64));

        let s65 = make_stroke(65);
        assert_eq!(s65.chunks.len(), 2);
        assert_eq!((s65.chunks[0].start_idx, s65.chunks[0].end_idx), (0, 64));
        assert_eq!((s65.chunks[1].start_idx, s65.chunks[1].end_idx), (63, 65));

        let s130 = make_stroke(130);
        assert_eq!(s130.chunks.len(), 3);
        assert_eq!((s130.chunks[0].start_idx, s130.chunks[0].end_idx), (0, 64));
        assert_eq!(
            (s130.chunks[1].start_idx, s130.chunks[1].end_idx),
            (63, 127)
        );
        assert_eq!(
            (s130.chunks[2].start_idx, s130.chunks[2].end_idx),
            (126, 130)
        );

        // Markdown H2, H3, * bullet, inline backtick stripping, fenced code block
        let md = "## Sub\n### Sub3\n* Star item\nUse `foo()` now\n```\n## literal\n* literal\n```";
        let parsed = parse_markdown_lines(md);
        assert_eq!(
            parsed.lines,
            vec![
                MarkdownLine::Heading {
                    level: 2,
                    text: "Sub".into()
                },
                MarkdownLine::Heading {
                    level: 3,
                    text: "Sub3".into()
                },
                MarkdownLine::Bullet {
                    text: "Star item".into()
                },
                MarkdownLine::Paragraph {
                    text: "Use foo() now".into()
                },
                MarkdownLine::CodeLine {
                    text: "## literal".into()
                },
                MarkdownLine::CodeLine {
                    text: "* literal".into()
                },
            ]
        );

        // BoardDocument::recompute_all_bounds
        let mut doc = BoardDocument::new(neg_mon);
        doc.strokes.push(Stroke {
            bounds: Aabb2D::EMPTY,
            chunks: Vec::new(),
            ..s1
        });
        doc.shapes.push(ShapeItem {
            id: 1,
            kind: ShapeKind::Rect,
            color: ColorRgba::BLUE_ACCENT,
            width_dip: 2.0,
            start: (0.1, 0.2),
            end: (0.4, 0.5),
            filled: false,
            style: StrokeStyleKind::Solid,
            ..Default::default()
        });
        doc.texts.push(TextItem {
            id: 2,
            color: ColorRgba::CHALK_WHITE,
            pos: (0.2, 0.2),
            font_size_dip: 16.0,
            markdown: "Hi".into(),
            bounds: Aabb2D::EMPTY,
            ..Default::default()
        });
        doc.recompute_all_bounds();
        assert!(doc.strokes[0].bounds.is_valid());
        assert!(doc.shapes[0].bounds.is_valid());
        assert!(doc.texts[0].bounds.is_valid());
    }

    #[test]
    fn monitor_rect_deserialize_validation_and_175_dpi_physical_exactness() {
        // Exact 1.75x monitor (2880x1800 physical, 1646x1029 DIP) has zero drift at normalized 1.0
        let zenbook = MonitorRect::with_physical_bounds(
            MonitorId(1),
            0,
            0,
            1646,
            1029,
            0,
            0,
            2880,
            1800,
            1.75,
        )
        .unwrap();
        assert_eq!(zenbook.normalized_to_physical(1.0, 1.0), (2880.0, 1800.0));

        // Roundtrip serialized BoardDocument JSON including legacy JSON omitting phys_* fields
        let doc = BoardDocument::new(zenbook);
        let json = serde_json::to_string(&doc).unwrap();
        let parsed: BoardDocument = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.monitor, zenbook);

        let legacy_json = r#"{
            "id": 1,
            "x": 0,
            "y": 0,
            "width": 1920,
            "height": 1080,
            "dpi_scale": 1.5
        }"#;
        let legacy: MonitorRect = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(legacy.phys_width, 0);
        assert_eq!(legacy.physical_width(), 2880);
        assert_eq!(legacy.physical_height(), 1620);

        // Out-of-range dimensions / dpi_scale / phys_width are rejected cleanly
        let zero_w = r#"{"id":1,"x":0,"y":0,"width":0,"height":1080,"dpi_scale":1.0}"#;
        assert!(serde_json::from_str::<MonitorRect>(zero_w).is_err());

        let huge_h = r#"{"id":1,"x":0,"y":0,"width":1920,"height":16385,"dpi_scale":1.0}"#;
        assert!(serde_json::from_str::<MonitorRect>(huge_h).is_err());

        let bad_dpi = r#"{"id":1,"x":0,"y":0,"width":1920,"height":1080,"dpi_scale":0.1}"#;
        assert!(serde_json::from_str::<MonitorRect>(bad_dpi).is_err());

        let huge_phys = r#"{"id":1,"x":0,"y":0,"phys_width":131073,"phys_height":1800,"width":1920,"height":1080,"dpi_scale":1.0}"#;
        assert!(serde_json::from_str::<MonitorRect>(huge_phys).is_err());

        let over_phys_w = r#"{"id":1,"x":0,"y":0,"phys_width":16385,"phys_height":1800,"width":1920,"height":1080,"dpi_scale":1.0}"#;
        assert!(serde_json::from_str::<MonitorRect>(over_phys_w).is_err());

        let over_phys_h = r#"{"id":1,"x":0,"y":0,"phys_width":2880,"phys_height":16385,"width":1920,"height":1080,"dpi_scale":1.0}"#;
        assert!(serde_json::from_str::<MonitorRect>(over_phys_h).is_err());

        let max_phys = r#"{"id":1,"x":0,"y":0,"phys_width":16384,"phys_height":16384,"width":1920,"height":1080,"dpi_scale":1.0}"#;
        assert!(serde_json::from_str::<MonitorRect>(max_phys).is_ok());
    }

    #[test]
    fn color_hex_rejects_non_ascii_without_utf8_slice_panic() {
        // 4-byte emoji + "ab" has byte length 6, and + "abcd" has byte length 8.
        assert!(matches!(
            ColorRgba::from_hex("#😀ab"),
            Err(ModelError::InvalidHexColor(_))
        ));
        assert!(matches!(
            ColorRgba::from_hex("#😀abcd"),
            Err(ModelError::InvalidHexColor(_))
        ));
        assert!(matches!(
            ColorRgba::from_hex("ééé"),
            Err(ModelError::InvalidHexColor(_))
        ));
    }

    #[test]
    fn monitor_rect_preserves_and_normalizes_refresh_rate_hz() {
        let base = MonitorRect::new(MonitorId(1), 0, 0, 2560, 1440, 1.0).unwrap();
        assert_eq!(base.with_refresh_rate_hz(240).unwrap().refresh_rate_hz, 240);

        // Explicit 0/1 OS probe sentinels normalize to the default 60 Hz.
        assert_eq!(base.with_refresh_rate_hz(0).unwrap().refresh_rate_hz, 60);
        assert_eq!(base.with_refresh_rate_hz(1).unwrap().refresh_rate_hz, 60);

        // The valid 30..=1000 range is preserved verbatim.
        for hz in [30, 60, 144, 240, 1000] {
            assert_eq!(
                base.with_refresh_rate_hz(hz).unwrap().refresh_rate_hz,
                hz,
                "hz={hz}"
            );
        }

        // 2..=29 and >1000 are rejected fail-closed instead of silently clamped.
        for hz in [2, 29, 1001, 2500, u16::MAX] {
            assert!(
                matches!(
                    base.with_refresh_rate_hz(hz),
                    Err(ModelError::InvalidMonitor { refresh_rate_hz, .. }) if refresh_rate_hz == hz
                ),
                "hz={hz} must be rejected with InvalidMonitor"
            );
        }

        let legacy: MonitorRect = serde_json::from_str(
            r#"{"id":1,"x":0,"y":0,"width":1920,"height":1080,"dpi_scale":1.0}"#,
        )
        .unwrap();
        assert_eq!(legacy.refresh_rate_hz, 60);
    }

    #[test]
    fn monitor_rect_deserialize_refresh_rate_hz_matches_builder_contract() {
        let json_for = |hz: u16| {
            format!(
                r#"{{"id":1,"x":0,"y":0,"width":1920,"height":1080,"dpi_scale":1.0,"refresh_rate_hz":{hz}}}"#
            )
        };

        for (hz, expected) in [
            (0u16, 60u16),
            (1, 60),
            (30, 30),
            (60, 60),
            (240, 240),
            (1000, 1000),
        ] {
            let parsed: MonitorRect = serde_json::from_str(&json_for(hz))
                .unwrap_or_else(|err| panic!("hz={hz} should deserialize: {err}"));
            assert_eq!(parsed.refresh_rate_hz, expected, "hz={hz}");
        }

        for hz in [2u16, 29, 1001, u16::MAX] {
            let err = serde_json::from_str::<MonitorRect>(&json_for(hz))
                .expect_err("invalid refresh_rate_hz must be rejected");
            assert!(
                err.to_string().contains("refresh_rate_hz"),
                "hz={hz} error must mention refresh_rate_hz: {err}"
            );
        }
    }

    #[test]
    fn sanitize_and_classify_font_family_handles_control_chars_and_categories() {
        assert_eq!(sanitize_font_family("   "), DEFAULT_TEXT_FONT_FAMILY);
        assert_eq!(
            sanitize_font_family("  Cascadia\n\t Code  "),
            "Cascadia Code"
        );
        let long_name = "A".repeat(120);
        assert_eq!(sanitize_font_family(&long_name).chars().count(), 64);

        assert_eq!(
            classify_font_family("Cascadia Code"),
            FontGenericCategory::Monospace
        );
        assert_eq!(classify_font_family("Georgia"), FontGenericCategory::Serif);
        assert_eq!(
            classify_font_family("Segoe Print"),
            FontGenericCategory::Handwritten
        );
        assert_eq!(classify_font_family("Segoe UI"), FontGenericCategory::Sans);
    }

    #[test]
    fn rainbow_color_at_arc_and_legacy_defaults_work_cleanly() {
        let c0 = rainbow_color_at_arc(0.0, 0.0, 255);
        let c1 = rainbow_color_at_arc(0.0, 400.0, 255);
        let c_nan = rainbow_color_at_arc(f32::NAN, -50.0, 200);
        assert_ne!(c0, c1);
        assert_eq!(c_nan, hsv_to_rgba(0.0, 200));

        // Legacy ShapeItem JSON omitting fading/opacity/created_at_us must default opacity to 1.0.
        let legacy_shape: ShapeItem = serde_json::from_str(
            r#"{"id":1,"kind":"Rect","color":{"r":79,"g":124,"b":255,"a":255},"width_dip":4.0,"start":[0.1,0.1],"end":[0.3,0.3],"filled":false}"#,
        )
        .unwrap();
        assert!(!legacy_shape.fading);
        assert!((legacy_shape.opacity - 1.0).abs() < 1e-6);
        assert_eq!(legacy_shape.created_at_us, 0);

        let step = StepBadgeItem::default();
        assert!((step.opacity - 1.0).abs() < 1e-6);
        assert_ne!(BoardMode::CustomColor, BoardMode::Transparent);
    }

    #[test]
    fn perceived_luma_canonical_values_and_bright_threshold_boundaries() {
        assert_eq!(BRIGHT_LUMA_THRESHOLD, 160.0);
        // Primary channels use the canonical 0.299/0.587/0.114 BT.601 weights.
        assert!((perceived_luma(ColorRgba::new(255, 0, 0, 255)) - 76.245).abs() < 1e-4);
        assert!((perceived_luma(ColorRgba::new(0, 255, 0, 255)) - 149.685).abs() < 1e-4);
        assert!((perceived_luma(ColorRgba::new(0, 0, 255, 255)) - 29.07).abs() < 1e-4);
        // Alpha is ignored; opaque and translucent grays share the same luma.
        assert_eq!(perceived_luma(ColorRgba::new(163, 163, 163, 255)), 163.0);
        assert_eq!(perceived_luma(ColorRgba::new(163, 163, 163, 0)), 163.0);
        // Boundary: luma == 160 is dark, 161 and gray 163 are bright.
        assert_eq!(perceived_luma(ColorRgba::new(160, 160, 160, 255)), 160.0);
        assert!(!is_bright_color(ColorRgba::new(160, 160, 160, 255)));
        assert!(is_bright_color(ColorRgba::new(161, 161, 161, 255)));
        assert!(is_bright_color(ColorRgba::new(163, 163, 163, 255)));
        assert_eq!(
            contrast_text_color(ColorRgba::new(160, 160, 160, 255)),
            ColorRgba::CHALK_WHITE
        );
        assert_eq!(
            contrast_text_color(ColorRgba::new(163, 163, 163, 255)),
            ColorRgba::INK_BLACK
        );
    }
}
