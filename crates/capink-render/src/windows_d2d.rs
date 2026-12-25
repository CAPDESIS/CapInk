//! Windows GPU Renderer: Direct3D 11 + Direct2D 1.1 + DirectWrite + DirectComposition
//! (`DXGI_ALPHA_MODE_PREMULTIPLIED`, `DXGI_SWAP_EFFECT_FLIP_DISCARD`, `SetMaximumFrameLatency(1)`).
//! Never mixes `DwmEnableBlurBehindWindow` or `SetLayeredWindowAttributes` with flip-model DirectComposition.

use crate::scene::{
    ARROW_HEAD_RATIO, DrawGuard, DrawSession, RenderError, SurfaceRenderer,
    active_text_pill_colors, arrowhead_legs, contrast_text_color, keycast_palette,
    keycast_pill_width, spotlight_alpha,
};
use capink_core::config::{CursorHighlightShape, RendererBackend};
use capink_core::filter::pressure_radius_dip_with;
use capink_core::hardware::{GpuAdapterInfo, GpuVendor};
use capink_core::model::{
    ActiveTextSession, BoardMode, ColorRgba, FrozenFrame, GridStyle, MarkdownLineRef,
    PRESET_FONT_FAMILIES, PointSample, ShapeItem, ShapeKind, StepBadgeItem, Stroke,
    StrokeStyleKind, TextItem, ToolKind, iter_markdown_lines, rainbow_color_at_arc,
    sanitize_font_family,
};
use capink_core::redact::{paint_layers, redact_hides_fading};
use capink_core::{
    CapInkEngine, DirtyTile, KeyCapEntry, KeyCastPosition, QualityTier, format_keycast_token,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use windows::Win32::Foundation::{D2DERR_RECREATE_TARGET, HWND};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_HOLLOW,
    D2D1_FIGURE_END_OPEN, D2D1_FILL_MODE_ALTERNATE, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_NONE, D2D1_BITMAP_OPTIONS_TARGET,
    D2D1_BITMAP_PROPERTIES1, D2D1_BRUSH_PROPERTIES, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_DASH,
    D2D1_DASH_STYLE_DOT, D2D1_DASH_STYLE_SOLID, D2D1_DEVICE_CONTEXT_OPTIONS_NONE,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_EXTEND_MODE_WRAP,
    D2D1_FACTORY_OPTIONS, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_INTERPOLATION_MODE_LINEAR,
    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_LINE_JOIN_ROUND, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1CreateFactory, ID2D1Bitmap1, ID2D1BitmapBrush, ID2D1Device,
    ID2D1DeviceContext, ID2D1Factory, ID2D1Factory1, ID2D1Geometry, ID2D1PathGeometry,
    ID2D1RectangleGeometry, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_HIT_TEST_METRICS, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_METRICS, DWRITE_TEXT_RANGE, DWriteCreateFactory, IDWriteFactory,
    IDWriteFontCollection, IDWriteTextFormat, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ERROR_DEVICE_HUNG,
    DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_DRIVER_INTERNAL_ERROR,
    DXGI_ERROR_NOT_FOUND, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, DXGI_GPU_PREFERENCE_MINIMUM_POWER,
    DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_DISCARD,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIDevice1,
    IDXGIDevice3, IDXGIFactory1, IDXGIFactory2, IDXGIFactory6, IDXGISurface, IDXGISwapChain1,
};
use windows::core::{HRESULT, HSTRING, Interface, Result as WinResult};
use windows_numerics::{Matrix3x2, Vector2};

impl From<windows::core::Error> for RenderError {
    fn from(err: windows::core::Error) -> Self {
        Self::Backend(err.to_string())
    }
}

impl DrawSession for ID2D1DeviceContext {
    type Error = windows::core::Error;

    fn end_draw(&self) -> WinResult<()> {
        // SAFETY: DrawGuard invokes this exactly once to pair an active BeginDraw on this context.
        unsafe { self.EndDraw(None, None) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CommittedCounts {
    append_only_revision: u64,
    strokes: usize,
    shapes: usize,
    texts: usize,
    steps: usize,
}

impl CommittedCounts {
    #[inline]
    fn from_engine(engine: &CapInkEngine) -> Self {
        Self {
            append_only_revision: engine.append_only_revision(),
            strokes: engine.doc.strokes.len(),
            shapes: engine.doc.shapes.len(),
            texts: engine.doc.texts.len(),
            steps: engine.doc.steps.len(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CommittedCacheKey {
    committed_revision: u64,
    width: u32,
    height: u32,
    dpi_bits: u32,
    zoom_scale_bits: u32,
    zoom_center_bits: (u32, u32),
    mode: BoardMode,
    custom_board_color: ColorRgba,
    grid: GridStyle,
    qtier: QualityTier,
    frozen_key: Option<u64>,
}

impl CommittedCacheKey {
    #[inline]
    fn same_surface_params(self, other: Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.dpi_bits == other.dpi_bits
            && self.zoom_scale_bits == other.zoom_scale_bits
            && self.zoom_center_bits == other.zoom_center_bits
            && self.mode == other.mode
            && self.custom_board_color == other.custom_board_color
            && self.grid == other.grid
            && self.qtier == other.qtier
            && self.frozen_key == other.frozen_key
    }
    #[inline]
    fn from_state(
        engine: &CapInkEngine,
        width: u32,
        height: u32,
        dpi: f32,
        qtier: QualityTier,
        frozen_key: Option<u64>,
    ) -> Self {
        Self {
            committed_revision: engine.committed_revision(),
            width,
            height,
            dpi_bits: dpi.to_bits(),
            zoom_scale_bits: engine.zoom_scale.to_bits(),
            zoom_center_bits: (
                engine.zoom_center.0.to_bits(),
                engine.zoom_center.1.to_bits(),
            ),
            mode: engine.doc.mode,
            custom_board_color: engine.doc.custom_board_color,
            grid: engine.doc.grid,
            qtier,
            frozen_key,
        }
    }
}

struct DWriteResources {
    factory: IDWriteFactory,
    locale_tag: String,
    text_format_sans: IDWriteTextFormat,
    text_format_mono: IDWriteTextFormat,
    text_format_badge: IDWriteTextFormat,
    family_formats: RefCell<HashMap<String, IDWriteTextFormat>>,
}

impl DWriteResources {
    fn create(locale_tag: &str) -> WinResult<Self> {
        // SAFETY: Creating shared DirectWrite factory and cached text formats.
        let factory: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        let clean_tag = if locale_tag.trim().is_empty() {
            "en-US"
        } else {
            locale_tag.trim()
        };
        let locale = HSTRING::from(clean_tag);
        let sans_family = HSTRING::from("Segoe UI");
        let mono_family = HSTRING::from("Consolas");

        // SAFETY: Valid DirectWrite CreateTextFormat calls with null-terminated HSTRINGs.
        let text_format_sans = unsafe {
            factory.CreateTextFormat(
                &sans_family,
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                18.0,
                &locale,
            )?
        };
        // SAFETY: Creating monospace DirectWrite text format with system fallback.
        let text_format_mono = unsafe {
            factory.CreateTextFormat(
                &mono_family,
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                16.0,
                &locale,
            )?
        };
        // SAFETY: Creating bold centered badge DirectWrite text format for Step callouts.
        let text_format_badge = unsafe {
            let fmt = factory.CreateTextFormat(
                &sans_family,
                None,
                DWRITE_FONT_WEIGHT_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                14.0,
                &locale,
            )?;
            fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            fmt
        };

        Ok(Self {
            factory,
            locale_tag: clean_tag.to_owned(),
            text_format_sans,
            text_format_mono,
            text_format_badge,
            family_formats: RefCell::new(HashMap::new()),
        })
    }

    fn format_for_family(&self, family: &str) -> IDWriteTextFormat {
        let clean = sanitize_font_family(family);
        if clean.eq_ignore_ascii_case("Segoe UI") {
            return self.text_format_sans.clone();
        }
        if clean.eq_ignore_ascii_case("Consolas") {
            return self.text_format_mono.clone();
        }
        let key = clean.to_ascii_lowercase();
        if let Some(existing) = self.family_formats.borrow().get(&key) {
            return existing.clone();
        }
        let family_h = HSTRING::from(clean.as_str());
        let locale_h = HSTRING::from(self.locale_tag.as_str());
        // SAFETY: Valid DirectWrite CreateTextFormat call with NUL-terminated HSTRINGs.
        let created = unsafe {
            self.factory.CreateTextFormat(
                &family_h,
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                18.0,
                &locale_h,
            )
        };
        match created {
            Ok(fmt) => {
                let mut map = self.family_formats.borrow_mut();
                if map.len() >= 32 {
                    map.clear();
                }
                map.insert(key, fmt.clone());
                fmt
            }
            Err(_) => self.text_format_sans.clone(),
        }
    }
}

/// Enumerates curated presets followed by all installed Windows DirectWrite font families.
pub fn enumerate_system_font_families(locale_tag: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for &preset in PRESET_FONT_FAMILIES {
        seen.insert(preset.to_ascii_lowercase());
        result.push(preset.to_owned());
    }

    let clean_tag = if locale_tag.trim().is_empty() {
        "en-US"
    } else {
        locale_tag.trim()
    };
    let pref_locale = HSTRING::from(clean_tag);
    let en_locale = HSTRING::from("en-US");

    // SAFETY: Querying system DirectWrite font collection and localized family names.
    let mut installed = unsafe {
        let Ok(factory) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) else {
            return result;
        };
        let mut coll: Option<IDWriteFontCollection> = None;
        if factory.GetSystemFontCollection(&mut coll, false).is_err() {
            return result;
        }
        let Some(coll) = coll else {
            return result;
        };
        let count = coll.GetFontFamilyCount();
        let mut names_vec = Vec::with_capacity(count as usize);
        for i in 0..count {
            let Ok(family) = coll.GetFontFamily(i) else {
                continue;
            };
            let Ok(names) = family.GetFamilyNames() else {
                continue;
            };
            let mut idx = 0u32;
            let mut exists = Default::default();
            if names
                .FindLocaleName(&pref_locale, &mut idx, &mut exists)
                .is_err()
                || !exists.as_bool()
            {
                let _ = names.FindLocaleName(&en_locale, &mut idx, &mut exists);
                if !exists.as_bool() {
                    if names.GetCount() == 0 {
                        continue;
                    }
                    idx = 0;
                }
            }
            let Ok(len) = names.GetStringLength(idx) else {
                continue;
            };
            if len == 0 || len > 128 {
                continue;
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            if names.GetString(idx, &mut buf).is_ok() {
                let text = String::from_utf16_lossy(&buf[..len as usize]);
                let clean = sanitize_font_family(&text);
                let lower = clean.to_ascii_lowercase();
                if seen.insert(lower) {
                    names_vec.push(clean);
                }
            }
        }
        names_vec
    };

    installed.sort_by_key(|a| a.to_ascii_lowercase());
    let remaining = 512usize.saturating_sub(result.len());
    installed.truncate(remaining);
    result.extend(installed);
    result
}

struct DeviceResources {
    d3d_device: ID3D11Device,
    d2d_factory: ID2D1Factory1,
    _d2d_device: ID2D1Device,
    d2d_ctx: ID2D1DeviceContext,
    swap_chain: IDXGISwapChain1,
    dcomp_device: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    solid_brush: ID2D1SolidColorBrush,
    round_stroke_style: ID2D1StrokeStyle,
    dashed_stroke_style: ID2D1StrokeStyle,
    dotted_stroke_style: ID2D1StrokeStyle,
    dwrite: Option<DWriteResources>,
    dwrite_locale: String,
    backbuffer_target: Option<ID2D1Bitmap1>,
    frozen_bitmap: Option<ID2D1Bitmap1>,
    frozen_dims: (u32, u32),
    frozen_key: Option<u64>,
    committed_cache: Option<ID2D1Bitmap1>,
    committed_cache_key: Option<CommittedCacheKey>,
    committed_counts: Option<CommittedCounts>,
    grid_brush: Option<ID2D1BitmapBrush>,
    grid_brush_v: Option<ID2D1BitmapBrush>,
    grid_brush_key: Option<(GridStyle, bool)>,
    spotlight_rect_geom: Option<(u32, u32, ID2D1RectangleGeometry)>,
}

impl DeviceResources {
    fn create(
        hwnd: HWND,
        width: u32,
        height: u32,
        dpi: f32,
        preferred_backend: RendererBackend,
        prefer_high_perf_gpu: bool,
        locale_tag: &str,
    ) -> WinResult<Self> {
        let d3d_device =
            create_d3d_device_with_preference(preferred_backend, prefer_high_perf_gpu)?;
        let dxgi_device: IDXGIDevice = d3d_device.cast()?;
        if let Ok(dev1) = dxgi_device.cast::<IDXGIDevice1>() {
            // SAFETY: Valid IDXGIDevice1 limiting queued frames to 1 for lowest ink latency.
            let _ = unsafe { dev1.SetMaximumFrameLatency(1) };
        }

        // SAFETY: Valid D2D1 factory creation with single-threaded options.
        let d2d_factory: ID2D1Factory1 = unsafe {
            D2D1CreateFactory(
                D2D1_FACTORY_TYPE_SINGLE_THREADED,
                Some(&D2D1_FACTORY_OPTIONS::default()),
            )?
        };
        // SAFETY: Valid DXGI device cast passed to D2D1CreateDevice.
        let d2d_device = unsafe { d2d_factory.CreateDevice(&dxgi_device)? };
        // SAFETY: Valid D2D1Device used to create context.
        let d2d_ctx = unsafe { d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)? };

        // SAFETY: Obtaining DXGI adapter and factory from live DXGI device.
        let dxgi_factory: IDXGIFactory2 = unsafe {
            let adapter = dxgi_device.GetAdapter()?;
            adapter.GetParent()?
        };

        let swap_desc = DXGI_SWAP_CHAIN_DESC1 {
            Width: width,
            Height: height,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: windows::Win32::Graphics::Dxgi::DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };

        // SAFETY: Creating composition swapchain for DirectComposition visual.
        let swap_chain =
            unsafe { dxgi_factory.CreateSwapChainForComposition(&dxgi_device, &swap_desc, None)? };

        // SAFETY: Creating DirectComposition device on valid DXGI device.
        let dcomp_device: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_device)? };
        // SAFETY: Creating DirectComposition target bound to valid top-level overlay HWND.
        let dcomp_target = unsafe { dcomp_device.CreateTargetForHwnd(hwnd, true)? };
        // SAFETY: Creating root DirectComposition visual for composition tree.
        let dcomp_visual = unsafe { dcomp_device.CreateVisual()? };
        // SAFETY: Binding swap chain to root visual and committing composition tree on live device.
        unsafe {
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;
        }

        let initial_color = D2D1_COLOR_F {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        };
        // SAFETY: Creating cached solid brush and stroke styles on live D2D1 context and factory.
        let solid_brush = unsafe { d2d_ctx.CreateSolidColorBrush(&initial_color, None)? };

        let round_props = D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND,
            endCap: D2D1_CAP_STYLE_ROUND,
            dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND,
            miterLimit: 10.0,
            dashStyle: D2D1_DASH_STYLE_SOLID,
            dashOffset: 0.0,
        };
        let dashed_props = D2D1_STROKE_STYLE_PROPERTIES {
            dashStyle: D2D1_DASH_STYLE_DASH,
            ..round_props
        };
        let dotted_props = D2D1_STROKE_STYLE_PROPERTIES {
            dashStyle: D2D1_DASH_STYLE_DOT,
            ..round_props
        };
        // SAFETY: Valid D2D1_STROKE_STYLE_PROPERTIES struct passed to ID2D1Factory::CreateStrokeStyle.
        let round_stroke_style =
            unsafe { ID2D1Factory::CreateStrokeStyle(&d2d_factory, &round_props, None)? };
        // SAFETY: Valid D2D1_STROKE_STYLE_PROPERTIES struct passed to ID2D1Factory::CreateStrokeStyle.
        let dashed_stroke_style =
            unsafe { ID2D1Factory::CreateStrokeStyle(&d2d_factory, &dashed_props, None)? };
        // SAFETY: Valid `D2D1_STROKE_STYLE_PROPERTIES` struct passed to `ID2D1Factory::CreateStrokeStyle`.
        let dotted_stroke_style =
            unsafe { ID2D1Factory::CreateStrokeStyle(&d2d_factory, &dotted_props, None)? };

        let mut res = Self {
            d3d_device,
            d2d_factory,
            _d2d_device: d2d_device,
            d2d_ctx,
            swap_chain,
            dcomp_device,
            _dcomp_target: dcomp_target,
            _dcomp_visual: dcomp_visual,
            solid_brush,
            round_stroke_style,
            dashed_stroke_style,
            dotted_stroke_style,
            dwrite: None,
            dwrite_locale: locale_tag.to_owned(),
            backbuffer_target: None,
            frozen_bitmap: None,
            frozen_dims: (0, 0),
            frozen_key: None,
            committed_cache: None,
            committed_cache_key: None,
            committed_counts: None,
            grid_brush: None,
            grid_brush_v: None,
            grid_brush_key: None,
            spotlight_rect_geom: None,
        };
        res.bind_target_bitmap(dpi)?;
        Ok(res)
    }

    fn bind_target_bitmap(&mut self, dpi: f32) -> WinResult<()> {
        // SAFETY: Binding DXGI backbuffer surface 0 as a premultiplied D2D1 target bitmap.
        unsafe {
            let back_buf: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bitmap = self
                .d2d_ctx
                .CreateBitmapFromDxgiSurface(&back_buf, Some(&props))?;
            self.d2d_ctx.SetTarget(&bitmap);
            self.d2d_ctx.SetDpi(dpi, dpi);
            self.backbuffer_target = Some(bitmap);
        }
        Ok(())
    }

    fn ensure_dwrite(&mut self) -> WinResult<()> {
        if self.dwrite.is_none() {
            self.dwrite = Some(DWriteResources::create(&self.dwrite_locale)?);
        }
        Ok(())
    }

    fn ensure_committed_cache(&mut self, width: u32, height: u32, dpi: f32) -> WinResult<()> {
        if self.committed_cache.is_some() {
            return Ok(());
        }
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
            ..Default::default()
        };
        let size = D2D_SIZE_U { width, height };
        // SAFETY: Valid D2D1 CreateBitmap with D2D1_BITMAP_OPTIONS_TARGET and matching size/format.
        let bmp = unsafe { self.d2d_ctx.CreateBitmap(size, None, 0, &props)? };
        self.committed_cache = Some(bmp);
        self.committed_cache_key = None;
        self.committed_counts = None;
        Ok(())
    }

    fn ensure_grid_brush(
        &mut self,
        grid: GridStyle,
        mode: BoardMode,
        custom: ColorRgba,
    ) -> WinResult<()> {
        if grid == GridStyle::Blank {
            return Ok(());
        }
        let is_dark_bg = is_dark_board(mode, custom);
        let key = (grid, is_dark_bg);
        if self.grid_brush_key == Some(key)
            && self.grid_brush.is_some()
            && (grid != GridStyle::Grid || self.grid_brush_v.is_some())
        {
            return Ok(());
        }
        const TILE: u32 = 32;
        let color = if is_dark_bg {
            ColorRgba::new(255, 255, 255, 34)
        } else {
            ColorRgba::new(100, 116, 139, 44)
        };
        let au = u32::from(color.a);
        let premul = [
            crate::software::div255_round(u32::from(color.b) * au),
            crate::software::div255_round(u32::from(color.g) * au),
            crate::software::div255_round(u32::from(color.r) * au),
            color.a,
        ];
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };

        let make_brush =
            |w: u32, h: u32, px: &[u8], tx: f32, ty: f32| -> WinResult<ID2D1BitmapBrush> {
                let size = D2D_SIZE_U {
                    width: w,
                    height: h,
                };
                // SAFETY: Valid D2D1 CreateBitmap + CreateBitmapBrush over premultiplied BGRA tile.
                unsafe {
                    let bmp =
                        self.d2d_ctx
                            .CreateBitmap(size, Some(px.as_ptr().cast()), w * 4, &props)?;
                    let base_props = D2D1_BRUSH_PROPERTIES {
                        opacity: 1.0,
                        transform: Matrix3x2::translation(tx, ty),
                    };
                    let b1 =
                        self.d2d_ctx
                            .CreateBitmapBrush(Some(&*bmp), None, Some(&base_props))?;
                    b1.SetExtendModeX(D2D1_EXTEND_MODE_WRAP);
                    b1.SetExtendModeY(D2D1_EXTEND_MODE_WRAP);
                    b1.SetInterpolationMode1(D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR);
                    Ok(b1.into())
                }
            };

        match grid {
            GridStyle::Blank => {}
            GridStyle::Dots => {
                let mut pixels = vec![0u8; (TILE * TILE * 4) as usize];
                for y in 0..2u32 {
                    for x in 0..2u32 {
                        let i = ((y * TILE + x) as usize) * 4;
                        pixels[i..i + 4].copy_from_slice(&premul);
                    }
                }
                self.grid_brush = Some(make_brush(TILE, TILE, &pixels, 31.0, 31.0)?);
                self.grid_brush_v = None;
            }
            GridStyle::Ruled => {
                let mut h_pixels = vec![0u8; (TILE * 4) as usize];
                h_pixels[0..4].copy_from_slice(&premul);
                self.grid_brush = Some(make_brush(1, TILE, &h_pixels, 0.0, 0.0)?);
                self.grid_brush_v = None;
            }
            GridStyle::Grid => {
                let mut h_pixels = vec![0u8; (TILE * 4) as usize];
                h_pixels[0..4].copy_from_slice(&premul);
                let mut v_pixels = vec![0u8; (TILE * 4) as usize];
                v_pixels[0..4].copy_from_slice(&premul);
                self.grid_brush = Some(make_brush(1, TILE, &h_pixels, 0.0, 0.0)?);
                self.grid_brush_v = Some(make_brush(TILE, 1, &v_pixels, 0.0, 0.0)?);
            }
        }
        self.grid_brush_key = Some(key);
        Ok(())
    }

    fn ensure_spotlight_rect_geom(
        &mut self,
        mon_w: f32,
        mon_h: f32,
    ) -> WinResult<ID2D1RectangleGeometry> {
        let key = (mon_w.to_bits(), mon_h.to_bits());
        if let Some((kw, kh, geom)) = &self.spotlight_rect_geom
            && *kw == key.0
            && *kh == key.1
        {
            return Ok(geom.clone());
        }
        let screen_rect = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: mon_w,
            bottom: mon_h,
        };
        // SAFETY: Creating cached full-surface ID2D1RectangleGeometry from finite dims.
        let geom = unsafe { self.d2d_factory.CreateRectangleGeometry(&screen_rect)? };
        self.spotlight_rect_geom = Some((key.0, key.1, geom.clone()));
        Ok(geom)
    }

    #[inline]
    fn stroke_style(&self, kind: StrokeStyleKind) -> &ID2D1StrokeStyle {
        match kind {
            StrokeStyleKind::Solid => &self.round_stroke_style,
            StrokeStyleKind::Dashed => &self.dashed_stroke_style,
            StrokeStyleKind::Dotted => &self.dotted_stroke_style,
        }
    }

    #[inline]
    unsafe fn set_brush_color(&self, color: ColorRgba) {
        let col = d2d_color(color);
        // SAFETY: `self.solid_brush` is a live cached ID2D1SolidColorBrush.
        unsafe {
            self.solid_brush.SetColor(&col);
        }
    }
}

#[derive(Default)]
struct StrokeDrawScratch {
    poly: Vec<Vector2>,
    widths: Vec<f32>,
    runs: Vec<(usize, usize, f32)>,
}

impl StrokeDrawScratch {
    fn with_default_capacities() -> Self {
        Self {
            poly: Vec::with_capacity(256),
            widths: Vec::with_capacity(256),
            runs: Vec::with_capacity(32),
        }
    }
}

#[inline]
fn can_incremental_append_committed(
    prev_key: CommittedCacheKey,
    cur_key: CommittedCacheKey,
    prev_counts: CommittedCounts,
    cur_counts: CommittedCounts,
    engine: &CapInkEngine,
) -> bool {
    if !prev_key.same_surface_params(cur_key)
        || prev_key.committed_revision.wrapping_add(1) != cur_key.committed_revision
        || prev_counts.append_only_revision.wrapping_add(1) != cur_counts.append_only_revision
    {
        return false;
    }
    let Some(ds) = cur_counts.strokes.checked_sub(prev_counts.strokes) else {
        return false;
    };
    let Some(dsh) = cur_counts.shapes.checked_sub(prev_counts.shapes) else {
        return false;
    };
    let Some(dt) = cur_counts.texts.checked_sub(prev_counts.texts) else {
        return false;
    };
    let Some(dst) = cur_counts.steps.checked_sub(prev_counts.steps) else {
        return false;
    };
    if ds + dsh + dt + dst != 1 {
        return false;
    }
    if ds == 1 {
        !engine.doc.strokes[prev_counts.strokes].fading
            && !engine.doc.shapes.iter().any(|s| !s.fading)
            && !engine.doc.texts.iter().any(|t| !t.fading)
            && !engine.doc.steps.iter().any(|s| !s.fading)
    } else if dsh == 1 {
        !engine.doc.shapes[prev_counts.shapes].fading
            && !engine.doc.texts.iter().any(|t| !t.fading)
            && !engine.doc.steps.iter().any(|s| !s.fading)
    } else if dt == 1 {
        !engine.doc.texts[prev_counts.texts].fading && !engine.doc.steps.iter().any(|s| !s.fading)
    } else {
        !engine.doc.steps[prev_counts.steps].fading
    }
}

/// Windows Direct2D 1.1 + Direct3D 11 + DirectComposition rendering surface.
pub struct WindowsD2dSurface {
    hwnd: HWND,
    preferred_backend: RendererBackend,
    prefer_high_perf_gpu: bool,
    locale_tag: String,
    res: Option<DeviceResources>,
    width: u32,
    height: u32,
    dpi: f32,
    dirty_buf: Vec<DirtyTile>,
    bgra_scratch: Vec<u8>,
    utf16_scratch: Vec<u16>,
    stroke_scratch: StrokeDrawScratch,
    cursor_ring: Option<(f32, f32, f32, ColorRgba)>,
}

impl WindowsD2dSurface {
    /// Checks whether Direct3D11 + Direct2D1 + DirectComposition can initialize on this machine.
    pub fn probe_available() -> bool {
        create_d3d_device(RendererBackend::Auto).is_ok()
    }

    /// Enumerates DXGI GPU adapters sorted by `prefer_high_perf` (`NVIDIA/AMD` dGPU vs iGPU vs WARP).
    pub fn enumerate_adapters(prefer_high_perf: bool) -> Vec<GpuAdapterInfo> {
        enumerate_dxgi_adapters_inner(prefer_high_perf)
            .into_iter()
            .map(|(info, _)| info)
            .collect()
    }

    /// Probes hardware Direct3D availability + primary adapter + truthful backend label.
    pub fn probe_gpu_summary() -> (bool, Option<GpuAdapterInfo>, usize, String) {
        let adapters = Self::enumerate_adapters(true);
        let hardware_adapters: Vec<&GpuAdapterInfo> =
            adapters.iter().filter(|a| !a.is_software).collect();
        let count = hardware_adapters.len();
        let primary = hardware_adapters
            .first()
            .copied()
            .cloned()
            .or_else(|| adapters.first().cloned());

        if let Some(hw) = primary.as_ref().filter(|a| !a.is_software)
            && create_d3d_device_with_preference(RendererBackend::Direct2D, true).is_ok()
        {
            return (
                true,
                primary.clone(),
                count,
                format!(
                    "Direct2D1 + DirectComposition ({} / {} - {} MB VRAM)",
                    hw.vendor.as_str(),
                    hw.name,
                    hw.dedicated_vram_mb
                ),
            );
        }
        if create_d3d_device(RendererBackend::Software).is_ok() {
            return (
                false,
                primary,
                count,
                "Direct2D1 + DirectComposition (WARP Software Fallback)".to_owned(),
            );
        }
        (false, primary, count, "SoftwareTiledRenderer".to_owned())
    }

    /// Creates a Direct2D surface bound to `hwnd` with explicit backend, GPU preference, and locale options.
    pub fn new_with_options(
        hwnd: isize,
        width: u32,
        height: u32,
        dpi_scale: f32,
        backend: RendererBackend,
        prefer_high_perf_gpu: bool,
        locale_tag: &str,
    ) -> Result<Self, RenderError> {
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        let w = width.clamp(1, 16_384);
        let h = height.clamp(1, 16_384);
        let dpi = if dpi_scale.is_finite() {
            (dpi_scale * 96.0).max(96.0)
        } else {
            96.0
        };
        let clean_locale = if locale_tag.trim().is_empty() {
            "en-US".to_owned()
        } else {
            locale_tag.trim().to_owned()
        };
        let res = DeviceResources::create(
            hwnd,
            w,
            h,
            dpi,
            backend,
            prefer_high_perf_gpu,
            &clean_locale,
        )?;

        Ok(Self {
            hwnd,
            preferred_backend: backend,
            prefer_high_perf_gpu,
            locale_tag: clean_locale,
            res: Some(res),
            width: w,
            height: h,
            dpi,
            dirty_buf: Vec::with_capacity(64),
            bgra_scratch: Vec::new(),
            utf16_scratch: Vec::with_capacity(256),
            stroke_scratch: StrokeDrawScratch::with_default_capacities(),
            cursor_ring: None,
        })
    }

    /// Updates live DirectWrite text locale when OS or user language switches.
    pub fn set_locale(&mut self, locale_tag: &str) {
        let clean_locale = if locale_tag.trim().is_empty() {
            "en-US"
        } else {
            locale_tag.trim()
        };
        if self.locale_tag != clean_locale {
            self.locale_tag = clean_locale.to_owned();
            if let Some(res) = self.res.as_mut() {
                res.dwrite_locale = clean_locale.to_owned();
                res.dwrite = None;
                res.committed_cache_key = None;
                res.committed_counts = None;
            }
        }
    }

    /// Configures or clears the optional GPU cursor brush size preview ring in normalized coords.
    #[inline]
    pub fn cursor_ring_pos(&self) -> Option<(f32, f32)> {
        self.cursor_ring.map(|(nx, ny, _, _)| (nx, ny))
    }

    /// Updates the optional cursor brush preview ring rendered on the surface.
    pub fn set_cursor_ring(
        &mut self,
        pos_norm: Option<(f32, f32)>,
        radius_dip: f32,
        color: ColorRgba,
    ) {
        self.cursor_ring = match pos_norm {
            Some((nx, ny))
                if nx.is_finite() && ny.is_finite() && radius_dip.is_finite() && color.a > 0 =>
            {
                Some((
                    nx.clamp(0.0, 1.0),
                    ny.clamp(0.0, 1.0),
                    radius_dip.clamp(2.0, 2048.0),
                    color,
                ))
            }
            _ => None,
        };
    }

    /// Creates a Direct2D surface using the requested backend with default GPU preference and `en-US` locale.
    pub fn new_with_backend(
        hwnd: isize,
        width: u32,
        height: u32,
        dpi_scale: f32,
        backend: RendererBackend,
    ) -> Result<Self, RenderError> {
        Self::new_with_options(hwnd, width, height, dpi_scale, backend, true, "en-US")
    }

    /// Creates a Direct2D surface using [`RendererBackend::Auto`] and default options.
    pub fn new(hwnd: HWND, width: u32, height: u32, dpi_scale: f32) -> Result<Self, RenderError> {
        Self::new_with_options(
            hwnd.0 as isize,
            width,
            height,
            dpi_scale,
            RendererBackend::Auto,
            true,
            "en-US",
        )
    }

    fn recreate_resources(&mut self) -> WinResult<()> {
        // Release old DComp/DXGI/D2D COM objects first so CreateTargetForHwnd succeeds cleanly.
        self.res = None;
        let res = DeviceResources::create(
            self.hwnd,
            self.width,
            self.height,
            self.dpi,
            self.preferred_backend,
            self.prefer_high_perf_gpu,
            &self.locale_tag,
        )?;
        self.res = Some(res);
        Ok(())
    }

    /// Hints DXGI to trim unused GPU/driver staging memory while idle or minimized.
    pub fn trim_gpu_memory(&self) {
        let Some(res) = self.res.as_ref() else {
            return;
        };
        if let Ok(dev3) = res.d3d_device.cast::<IDXGIDevice3>() {
            // SAFETY: `dev3` is a valid IDXGIDevice3 queried from the live ID3D11Device.
            unsafe {
                dev3.Trim();
            }
        }
    }

    #[cfg(test)]
    fn new_headless_for_test() -> Self {
        Self {
            hwnd: HWND::default(),
            preferred_backend: RendererBackend::Auto,
            prefer_high_perf_gpu: false,
            locale_tag: "en-US".to_owned(),
            res: None,
            width: 1920,
            height: 1080,
            dpi: 96.0,
            dirty_buf: Vec::new(),
            bgra_scratch: Vec::new(),
            utf16_scratch: Vec::new(),
            stroke_scratch: StrokeDrawScratch::default(),
            cursor_ring: None,
        }
    }

    /// Resizes the Direct2D swapchain and updates DPI scaling for this surface.
    pub fn resize(&mut self, width: u32, height: u32, dpi_scale: f32) -> Result<(), RenderError> {
        self.resize_inner(width, height, dpi_scale)
            .map_err(RenderError::from)
    }

    fn resize_inner(&mut self, width: u32, height: u32, dpi_scale: f32) -> WinResult<()> {
        let w = width.clamp(1, 16_384);
        let h = height.clamp(1, 16_384);
        let dpi = if dpi_scale.is_finite() {
            (dpi_scale * 96.0).max(96.0)
        } else {
            96.0
        };
        let dpi_changed = (dpi - self.dpi).abs() > 1e-3;
        self.dpi = dpi;

        if self.res.is_none() {
            self.recreate_resources()?;
        }
        let res = self
            .res
            .as_mut()
            .ok_or_else(|| windows::core::Error::from_hresult(HRESULT(-1)))?;

        if w != self.width || h != self.height {
            self.width = w;
            self.height = h;
            res.backbuffer_target = None;
            res.committed_cache = None;
            res.committed_cache_key = None;
            res.committed_counts = None;
            res.spotlight_rect_geom = None;
            let resize_res = (|| -> WinResult<()> {
                // SAFETY: Unbinding previous target before resizing swapchain buffers.
                unsafe {
                    res.d2d_ctx.SetTarget(None);
                    res.swap_chain.ResizeBuffers(
                        2,
                        w,
                        h,
                        DXGI_FORMAT_B8G8R8A8_UNORM,
                        Default::default(),
                    )?;
                }
                res.bind_target_bitmap(dpi)
            })();
            if let Err(err) = resize_res {
                // Drop wedged device resources so the next frame cleanly recreates them.
                self.res = None;
                return Err(err);
            }
        } else {
            if dpi_changed {
                res.committed_cache = None;
                res.committed_cache_key = None;
                res.committed_counts = None;
            }
            // SAFETY: Always update D2D1 context DPI even if physical pixel dimensions are unchanged.
            unsafe {
                res.d2d_ctx.SetDpi(dpi, dpi);
            }
        }
        Ok(())
    }

    /// Uploads or clears the cached `ID2D1Bitmap1` used by `BoardMode::FrozenScreen`.
    pub fn sync_frozen_frame(&mut self, frame: Option<&FrozenFrame>) -> WinResult<()> {
        self.sync_frozen_frame_with_gen(frame, None)
    }

    fn sync_frozen_frame_with_gen(
        &mut self,
        frame: Option<&FrozenFrame>,
        generation: Option<u64>,
    ) -> WinResult<()> {
        let Some(frame) = frame else {
            if let Some(res) = self.res.as_mut() {
                res.frozen_bitmap = None;
                res.frozen_dims = (0, 0);
                res.frozen_key = None;
            }
            self.bgra_scratch = Vec::new();
            return Ok(());
        };
        if frame.width == 0 || frame.height == 0 {
            return Ok(());
        }
        let Some(pitch) = frame.width.checked_mul(4) else {
            return Ok(());
        };
        let Some(expected_len) = (frame.width as usize)
            .checked_mul(frame.height as usize)
            .and_then(|px| px.checked_mul(4))
        else {
            return Ok(());
        };
        if frame.rgba.len() < expected_len {
            return Ok(());
        }

        rgba_to_premul_bgra(&frame.rgba[..expected_len], &mut self.bgra_scratch);
        self.upload_premul_bgra_frozen(frame.width, frame.height, pitch, true, generation)
    }

    /// Uploads already-premultiplied BGRA8 pixels directly to the GPU bitmap with zero CPU pixel conversion.
    pub fn sync_frozen_premul_bgra(
        &mut self,
        width: u32,
        height: u32,
        premul_bgra: &[u8],
        generation: Option<u64>,
    ) -> WinResult<()> {
        let Some(pitch) = width.checked_mul(4) else {
            return Ok(());
        };
        let Some(expected_len) = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
        else {
            return Ok(());
        };
        if width == 0 || height == 0 || premul_bgra.len() < expected_len {
            return Ok(());
        }
        if self.res.is_none() {
            self.recreate_resources()?;
        }
        self.upload_premul_bgra_bytes(width, height, pitch, premul_bgra.as_ptr(), generation)
    }

    fn upload_premul_bgra_frozen(
        &mut self,
        width: u32,
        height: u32,
        pitch: u32,
        _from_scratch: bool,
        generation: Option<u64>,
    ) -> WinResult<()> {
        if self.res.is_none() {
            self.recreate_resources()?;
        }
        let bgra_ptr = self.bgra_scratch.as_ptr();
        self.upload_premul_bgra_bytes(width, height, pitch, bgra_ptr, generation)?;
        self.bgra_scratch = Vec::new();
        Ok(())
    }

    fn upload_premul_bgra_bytes(
        &mut self,
        width: u32,
        height: u32,
        pitch: u32,
        bgra_ptr: *const u8,
        generation: Option<u64>,
    ) -> WinResult<()> {
        let res = self
            .res
            .as_mut()
            .ok_or_else(|| windows::core::Error::from_hresult(HRESULT(-1)))?;
        let reuse_existing = res.frozen_bitmap.is_some() && res.frozen_dims == (width, height);

        if reuse_existing && let Some(bmp) = res.frozen_bitmap.as_ref() {
            // SAFETY: `bgra_ptr` points to `width * height * 4` premultiplied BGRA bytes matching `bmp`.
            unsafe {
                bmp.CopyFromMemory(None, bgra_ptr.cast(), pitch)?;
            }
            res.frozen_key = generation;
            return Ok(());
        }

        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        let size = D2D_SIZE_U { width, height };
        // SAFETY: `bgra_ptr` is valid for `height * pitch` bytes and matches `D2D1_BITMAP_PROPERTIES1`.
        let bmp = unsafe {
            res.d2d_ctx
                .CreateBitmap(size, Some(bgra_ptr.cast()), pitch, &props)?
        };
        res.frozen_bitmap = Some(bmp);
        res.frozen_dims = (width, height);
        res.frozen_key = generation;
        Ok(())
    }

    fn sync_frozen_frame_if_needed(
        &mut self,
        frame: Option<&FrozenFrame>,
        generation: Option<u64>,
    ) -> WinResult<()> {
        let current_key = self.res.as_ref().and_then(|r| r.frozen_key);
        if generation != current_key
            || (frame.is_some() && self.res.as_ref().is_none_or(|r| r.frozen_bitmap.is_none()))
        {
            self.sync_frozen_frame_with_gen(frame, generation)?;
        } else if frame.is_none() && self.bgra_scratch.capacity() > 0 {
            self.bgra_scratch = Vec::new();
        }
        Ok(())
    }

    /// Renders the engine state on GPU via Direct2D + DirectWrite + DirectComposition if dirty tiles exist.
    /// Returns `true` when a frame was presented, `false` when idle (`0` GPU work).
    pub fn render_if_dirty(&mut self, engine: &mut CapInkEngine) -> Result<bool, RenderError> {
        self.render_if_dirty_inner(engine)
            .map_err(RenderError::from)
    }

    fn render_if_dirty_inner(&mut self, engine: &mut CapInkEngine) -> WinResult<bool> {
        let mut dirty = std::mem::take(&mut self.dirty_buf);
        engine.take_dirty_tiles_into(&mut dirty);
        let has_dirty = !dirty.is_empty();
        self.dirty_buf = dirty;
        if !has_dirty {
            return Ok(false);
        }

        let res = (|| -> WinResult<bool> {
            for attempt in 0..2 {
                if self.res.is_none() {
                    self.recreate_resources()?;
                }
                let frame_res = self
                    .sync_frozen_frame_if_needed(
                        engine.frozen_frame.as_ref(),
                        engine.frozen_frame_generation(),
                    )
                    .and_then(|()| self.draw_frame_once(engine));

                match frame_res {
                    Ok(()) => return Ok(true),
                    Err(err) if is_device_lost_hr(err.code()) => {
                        if attempt == 0 {
                            self.recreate_resources()?;
                        } else {
                            self.res = None;
                            return Err(err);
                        }
                    }
                    Err(err) => return Err(err),
                }
            }
            Ok(false)
        })();

        if res.is_err() {
            engine.mark_all_dirty();
        }
        res
    }

    // Keep the guarded draw path out of the render-loop closure to bound unwind metadata/code size.
    #[inline(never)]
    fn draw_frame_once(&mut self, engine: &CapInkEngine) -> WinResult<()> {
        let surf_w = self.width as f32 * 96.0 / self.dpi;
        let surf_h = self.height as f32 * 96.0 / self.dpi;
        let zoom_mat = matrix_for_zoom(engine.zoom_scale, engine.zoom_center, surf_w, surf_h);
        let qtier = engine.quality_tier();
        let pressure_params = engine.pressure_params();
        let aa_mode = if qtier == QualityTier::Q0LowLatency {
            D2D1_ANTIALIAS_MODE_ALIASED
        } else {
            D2D1_ANTIALIAS_MODE_PER_PRIMITIVE
        };

        let cache_key = CommittedCacheKey::from_state(
            engine,
            self.width,
            self.height,
            self.dpi,
            qtier,
            engine.frozen_frame_generation(),
        );
        let cur_counts = CommittedCounts::from_engine(engine);
        // Fading ink older than a Redact must stay under it, so it is drawn with the committed
        // layers (repainted every frame) instead of on top of the cache.
        let fading_under_redact = redact_hides_fading(&engine.doc);
        let cache_hit = !fading_under_redact
            && self.res.as_ref().is_some_and(|r| {
                r.committed_cache.is_some() && r.committed_cache_key == Some(cache_key)
            });
        let incremental_base = if !cache_hit && !fading_under_redact {
            self.res.as_ref().and_then(|r| {
                let _ = r.committed_cache.as_ref()?;
                let pk = r.committed_cache_key?;
                let pc = r.committed_counts?;
                can_incremental_append_committed(pk, cache_key, pc, cur_counts, engine)
                    .then_some(pc)
            })
        } else {
            None
        };

        let needs_committed_dwrite = !cache_hit
            && (engine.doc.texts.iter().any(|t| !t.fading)
                || engine.doc.steps.iter().any(|s| !s.fading));
        let needs_active_dwrite = engine.active_text_session().is_some()
            || engine.timer.visible
            || engine.active_action_hud(engine.last_seen_us()).is_some()
            || engine
                .active_keycaps(engine.last_seen_us())
                .next()
                .is_some()
            || engine.doc.texts.iter().any(|t| t.fading)
            || engine.doc.steps.iter().any(|s| s.fading);

        {
            let res = self
                .res
                .as_mut()
                .ok_or_else(|| windows::core::Error::from_hresult(HRESULT(-1)))?;
            if !cache_hit {
                res.ensure_committed_cache(self.width, self.height, self.dpi)?;
            }
            if needs_committed_dwrite || needs_active_dwrite {
                res.ensure_dwrite()?;
            }
            if !cache_hit && incremental_base.is_none() && engine.doc.grid != GridStyle::Blank {
                res.ensure_grid_brush(
                    engine.doc.grid,
                    engine.doc.mode,
                    engine.doc.custom_board_color,
                )?;
            }
            if engine.spotlight_pos.is_some() {
                let _ = res.ensure_spotlight_rect_geom(surf_w, surf_h)?;
            }
        }

        let res = self
            .res
            .as_mut()
            .ok_or_else(|| windows::core::Error::from_hresult(HRESULT(-1)))?;
        let utf16_scratch = &mut self.utf16_scratch;
        let stroke_scratch = &mut self.stroke_scratch;

        if !cache_hit {
            let cache_bmp = res
                .committed_cache
                .as_ref()
                .ok_or_else(|| windows::core::Error::from_hresult(HRESULT(-1)))?;
            let clear_col = clear_color_for_mode(engine.doc.mode, engine.doc.custom_board_color);

            // SAFETY: Valid SetTarget + BeginDraw targeting offscreen `committed_cache`.
            let draw_guard = unsafe {
                res.d2d_ctx.SetTarget(cache_bmp);
                res.d2d_ctx.BeginDraw();
                DrawGuard::new(&res.d2d_ctx)
            };
            let draw_res = if let Some(prev) = incremental_base {
                (|| -> WinResult<()> {
                    // SAFETY: Incremental O(1) append of single newly committed item onto existing `committed_cache`.
                    unsafe {
                        res.d2d_ctx.SetAntialiasMode(aa_mode);
                        res.d2d_ctx.SetTransform(&zoom_mat);
                        for stroke in &engine.doc.strokes[prev.strokes..] {
                            draw_d2d_stroke(
                                res,
                                stroke,
                                surf_w,
                                surf_h,
                                qtier,
                                pressure_params,
                                stroke_scratch,
                            )?;
                        }
                        for shape in &engine.doc.shapes[prev.shapes..] {
                            draw_d2d_shape_with_frozen(
                                res,
                                shape,
                                engine.frozen_frame.as_ref(),
                                surf_w,
                                surf_h,
                            );
                        }
                        if prev.texts < engine.doc.texts.len()
                            && let Some(dw) = res.dwrite.as_ref()
                        {
                            for text in &engine.doc.texts[prev.texts..] {
                                draw_d2d_text(res, dw, text, surf_w, surf_h, utf16_scratch)?;
                            }
                        }
                        if prev.steps < engine.doc.steps.len()
                            && let Some(dw) = res.dwrite.as_ref()
                        {
                            for step in &engine.doc.steps[prev.steps..] {
                                draw_d2d_step_badge(res, dw, step, surf_w, surf_h, utf16_scratch)?;
                            }
                        }
                    }
                    Ok(())
                })()
            } else {
                (|| -> WinResult<()> {
                    // SAFETY: Valid D2D1 draw calls inside paired BeginDraw/EndDraw.
                    unsafe {
                        res.d2d_ctx.SetAntialiasMode(aa_mode);
                        res.d2d_ctx.SetTransform(&Matrix3x2::identity());
                        res.d2d_ctx.Clear(Some(&clear_col));
                        res.d2d_ctx.SetTransform(&zoom_mat);

                        if engine.doc.mode == BoardMode::FrozenScreen
                            && let Some(bmp) = res.frozen_bitmap.as_ref()
                        {
                            let dest = D2D_RECT_F {
                                left: 0.0,
                                top: 0.0,
                                right: surf_w,
                                bottom: surf_h,
                            };
                            res.d2d_ctx.DrawBitmap(
                                bmp,
                                Some(&dest),
                                1.0,
                                D2D1_INTERPOLATION_MODE_LINEAR,
                                None,
                                None,
                            );
                        }

                        draw_d2d_grid(
                            res,
                            engine.doc.grid,
                            engine.doc.mode,
                            engine.doc.custom_board_color,
                            surf_w,
                            surf_h,
                        );

                        for layer in paint_layers(&engine.doc.shapes) {
                            for stroke in &engine.doc.strokes {
                                if (!stroke.fading || fading_under_redact)
                                    && layer.holds(stroke.id, stroke.created_at_us)
                                {
                                    draw_d2d_stroke(
                                        res,
                                        stroke,
                                        surf_w,
                                        surf_h,
                                        qtier,
                                        pressure_params,
                                        stroke_scratch,
                                    )?;
                                }
                            }
                            for shape in &engine.doc.shapes {
                                if (!shape.fading || fading_under_redact)
                                    && shape.kind != ShapeKind::Redact
                                    && layer.holds(shape.id, shape.created_at_us)
                                {
                                    draw_d2d_shape_with_frozen(
                                        res,
                                        shape,
                                        engine.frozen_frame.as_ref(),
                                        surf_w,
                                        surf_h,
                                    );
                                }
                            }
                            if !engine.doc.texts.is_empty()
                                && let Some(dw) = res.dwrite.as_ref()
                            {
                                for text in &engine.doc.texts {
                                    if (!text.fading || fading_under_redact)
                                        && layer.holds(text.id, text.created_at_us)
                                    {
                                        draw_d2d_text(
                                            res,
                                            dw,
                                            text,
                                            surf_w,
                                            surf_h,
                                            utf16_scratch,
                                        )?;
                                    }
                                }
                            }
                            if !engine.doc.steps.is_empty()
                                && let Some(dw) = res.dwrite.as_ref()
                            {
                                for step in &engine.doc.steps {
                                    if (!step.fading || fading_under_redact)
                                        && layer.holds(step.id, step.created_at_us)
                                    {
                                        draw_d2d_step_badge(
                                            res,
                                            dw,
                                            step,
                                            surf_w,
                                            surf_h,
                                            utf16_scratch,
                                        )?;
                                    }
                                }
                            }
                            if let Some(redact) = layer.redact {
                                draw_d2d_shape_with_frozen(
                                    res,
                                    redact,
                                    engine.frozen_frame.as_ref(),
                                    surf_w,
                                    surf_h,
                                );
                            }
                        }
                    }
                    Ok(())
                })()
            };
            // EndDraw always runs (guard Drop covers panic unwind) even if draw helpers returned Err.
            let end_res = draw_guard.end();
            draw_res?;
            end_res?;

            // Fading ink baked above expires without bumping `committed_revision`, so this cache
            // must not be reused or appended to.
            res.committed_cache_key = (!fading_under_redact).then_some(cache_key);
            res.committed_counts = (!fading_under_redact).then_some(cur_counts);
        }

        let backbuffer = res
            .backbuffer_target
            .as_ref()
            .ok_or_else(|| windows::core::Error::from_hresult(HRESULT(-1)))?;
        let cache_bmp = res
            .committed_cache
            .as_ref()
            .ok_or_else(|| windows::core::Error::from_hresult(HRESULT(-1)))?;
        let transparent = D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        };

        // SAFETY: Valid SetTarget(&backbuffer) + paired BeginDraw/EndDraw.
        let draw_guard = unsafe {
            res.d2d_ctx.SetTarget(backbuffer);
            res.d2d_ctx.BeginDraw();
            DrawGuard::new(&res.d2d_ctx)
        };
        let draw_res = (|| -> WinResult<()> {
            // SAFETY: Valid D2D1 draw calls inside paired BeginDraw/EndDraw.
            unsafe {
                res.d2d_ctx.SetAntialiasMode(aa_mode);
                res.d2d_ctx.SetTransform(&Matrix3x2::identity());
                res.d2d_ctx.Clear(Some(&transparent));
                res.d2d_ctx.DrawBitmap(
                    cache_bmp,
                    None,
                    1.0,
                    D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    None,
                    None,
                );

                res.d2d_ctx.SetTransform(&zoom_mat);
                for stroke in &engine.doc.strokes {
                    if stroke.fading && !fading_under_redact {
                        draw_d2d_stroke(
                            res,
                            stroke,
                            surf_w,
                            surf_h,
                            qtier,
                            pressure_params,
                            stroke_scratch,
                        )?;
                    }
                }
                for shape in &engine.doc.shapes {
                    if shape.fading && !fading_under_redact && shape.kind != ShapeKind::Redact {
                        draw_d2d_shape_with_frozen(
                            res,
                            shape,
                            engine.frozen_frame.as_ref(),
                            surf_w,
                            surf_h,
                        );
                    }
                }
                if let Some(dw) = res.dwrite.as_ref() {
                    for text in &engine.doc.texts {
                        if text.fading && !fading_under_redact {
                            draw_d2d_text(res, dw, text, surf_w, surf_h, utf16_scratch)?;
                        }
                    }
                    for step in &engine.doc.steps {
                        if step.fading && !fading_under_redact {
                            draw_d2d_step_badge(res, dw, step, surf_w, surf_h, utf16_scratch)?;
                        }
                    }
                }
                if let Some(active) = engine.active_stroke() {
                    draw_d2d_stroke(
                        res,
                        active,
                        surf_w,
                        surf_h,
                        qtier,
                        pressure_params,
                        stroke_scratch,
                    )?;
                }
                if let Some(preview) = engine.active_shape_preview() {
                    draw_d2d_shape_with_frozen(
                        res,
                        preview,
                        engine.frozen_frame.as_ref(),
                        surf_w,
                        surf_h,
                    );
                }
                if let Some(session) = engine.active_text_session()
                    && let Some(dw) = res.dwrite.as_ref()
                {
                    draw_d2d_active_text_session(res, dw, session, surf_w, surf_h, utf16_scratch)?;
                }

                // Viewport-space Loupe, Cursor Halo, Click Ripples, Spotlight, Timers, KeyCast HUD & Cursor Ring
                res.d2d_ctx.SetTransform(&Matrix3x2::identity());
                if engine.loupe_enabled {
                    draw_d2d_loupe(res, engine, surf_w, surf_h)?;
                }
                draw_d2d_cursor_halo(res, engine, surf_w, surf_h);
                draw_d2d_click_ripples(res, engine, surf_w, surf_h);
                if let Some((sx, sy)) = engine.spotlight_pos {
                    let dim_alpha = spotlight_alpha(engine.spotlight_dim_opacity());
                    draw_d2d_spotlight(
                        res,
                        sx,
                        sy,
                        surf_w,
                        surf_h,
                        engine.spotlight_radius_norm(),
                        dim_alpha,
                    )?;
                }
                if engine.timer.visible
                    && let Some(dw) = res.dwrite.as_ref()
                {
                    draw_d2d_timer_hud(res, dw, engine, surf_w, surf_h, utf16_scratch)?;
                }
                if let Some(hud_label) = engine.active_action_hud(engine.last_seen_us())
                    && let Some(dw) = res.dwrite.as_ref()
                {
                    draw_d2d_action_hud(res, dw, hud_label, surf_w, surf_h, utf16_scratch)?;
                }
                if engine.keycast_config.enabled
                    && let Some(dw) = res.dwrite.as_ref()
                {
                    draw_d2d_keycast_hud(res, dw, engine, surf_w, surf_h, utf16_scratch)?;
                }
                if let Some((cx_n, cy_n, rad_dip, col)) = self.cursor_ring {
                    let ring = D2D1_ELLIPSE {
                        point: Vector2 {
                            x: cx_n * surf_w,
                            y: cy_n * surf_h,
                        },
                        radiusX: rad_dip,
                        radiusY: rad_dip,
                    };
                    res.set_brush_color(ColorRgba::new(col.r, col.g, col.b, 200));
                    res.d2d_ctx.DrawEllipse(&ring, &res.solid_brush, 1.5, None);
                }
            }
            Ok(())
        })();
        // EndDraw always runs (guard Drop covers panic unwind) even if draw helpers returned Err.
        let end_res = draw_guard.end();
        draw_res?;
        end_res?;

        // SAFETY: Present and DirectComposition commit after EndDraw succeeded.
        unsafe {
            let present_hr = res.swap_chain.Present(0, DXGI_PRESENT(0));
            if present_hr.is_err() {
                return Err(windows::core::Error::from_hresult(present_hr));
            }
            res.dcomp_device.Commit()?;
        }

        Ok(())
    }
}

impl SurfaceRenderer for WindowsD2dSurface {
    fn resize(&mut self, width: u32, height: u32, dpi_scale: f32) -> Result<(), RenderError> {
        self.resize_inner(width, height, dpi_scale)
            .map_err(RenderError::from)
    }

    fn render_if_dirty(&mut self, engine: &mut CapInkEngine) -> Result<bool, RenderError> {
        self.render_if_dirty_inner(engine)
            .map_err(RenderError::from)
    }

    fn trim_memory(&mut self) {
        self.trim_gpu_memory();
    }
}

#[inline]
fn is_dark_board(mode: BoardMode, custom: ColorRgba) -> bool {
    match mode {
        BoardMode::Blackboard => true,
        BoardMode::CustomColor => {
            u32::from(custom.r) * 299 + u32::from(custom.g) * 587 + u32::from(custom.b) * 114
                < 128_000
        }
        BoardMode::Whiteboard | BoardMode::Transparent | BoardMode::FrozenScreen => false,
    }
}

#[inline]
fn clear_color_for_mode(mode: BoardMode, custom: ColorRgba) -> D2D1_COLOR_F {
    match mode {
        BoardMode::Transparent | BoardMode::FrozenScreen => D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        },
        BoardMode::Whiteboard => D2D1_COLOR_F {
            r: 0.98,
            g: 0.985,
            b: 0.995,
            a: 1.0,
        },
        BoardMode::Blackboard => D2D1_COLOR_F {
            r: 0.07,
            g: 0.085,
            b: 0.115,
            a: 1.0,
        },
        BoardMode::CustomColor => d2d_color(ColorRgba::new(custom.r, custom.g, custom.b, 255)),
    }
}

#[inline]
fn is_device_lost_hr(hr: HRESULT) -> bool {
    hr == D2DERR_RECREATE_TARGET
        || hr == DXGI_ERROR_DEVICE_REMOVED
        || hr == DXGI_ERROR_DEVICE_RESET
        || hr == DXGI_ERROR_DEVICE_HUNG
        || hr == DXGI_ERROR_DRIVER_INTERNAL_ERROR
}

#[inline]
fn d2d_color(color: ColorRgba) -> D2D1_COLOR_F {
    let [r, g, b, a] = color.to_f32_rgba();
    D2D1_COLOR_F { r, g, b, a }
}

#[inline]
fn matrix_for_zoom(scale: f32, center_norm: (f32, f32), mon_w: f32, mon_h: f32) -> Matrix3x2 {
    if !scale.is_finite() || (scale - 1.0).abs() <= 1e-4 {
        Matrix3x2::identity()
    } else {
        let s = scale.clamp(1.0, 8.0);
        let center = Vector2 {
            x: center_norm.0.clamp(0.0, 1.0) * mon_w,
            y: center_norm.1.clamp(0.0, 1.0) * mon_h,
        };
        Matrix3x2::scale_around(s, s, center)
    }
}

fn rgba_to_premul_bgra(rgba: &[u8], out: &mut Vec<u8>) {
    out.resize(rgba.len(), 0);
    for (src, dst) in rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<4>().0.iter_mut())
    {
        let a = src[3];
        if a == 255 {
            *dst = [src[2], src[1], src[0], 255];
        } else if a == 0 {
            *dst = [0, 0, 0, 0];
        } else {
            let au = u32::from(a);
            dst[0] = crate::software::div255_round(u32::from(src[2]) * au);
            dst[1] = crate::software::div255_round(u32::from(src[1]) * au);
            dst[2] = crate::software::div255_round(u32::from(src[0]) * au);
            dst[3] = a;
        }
    }
}

fn encode_utf16_into(s: &str, buf: &mut Vec<u16>) {
    buf.clear();
    buf.extend(s.encode_utf16());
}

fn utf16_offset_for_char_idx(s: &str, char_idx: usize) -> u32 {
    let mut utf16_units = 0u32;
    for (i, ch) in s.chars().enumerate() {
        if i >= char_idx {
            break;
        }
        utf16_units = utf16_units.saturating_add(ch.len_utf16() as u32);
    }
    utf16_units
}

unsafe fn draw_d2d_grid(
    res: &DeviceResources,
    grid: GridStyle,
    mode: BoardMode,
    custom: ColorRgba,
    mon_w: f32,
    mon_h: f32,
) {
    if grid == GridStyle::Blank {
        return;
    }
    let is_dark_bg = is_dark_board(mode, custom);
    if res.grid_brush_key == Some((grid, is_dark_bg))
        && let Some(brush) = res.grid_brush.as_ref()
    {
        // SAFETY: Valid FillRectangle with cached wrapped ID2D1BitmapBrush inside BeginDraw/EndDraw.
        unsafe {
            match grid {
                GridStyle::Blank => {}
                GridStyle::Dots => {
                    let rect = D2D_RECT_F {
                        left: 31.0,
                        top: 31.0,
                        right: mon_w,
                        bottom: mon_h,
                    };
                    res.d2d_ctx.FillRectangle(&rect, brush);
                }
                GridStyle::Ruled => {
                    let rect = D2D_RECT_F {
                        left: 0.0,
                        top: 32.0,
                        right: mon_w,
                        bottom: mon_h,
                    };
                    res.d2d_ctx.FillRectangle(&rect, brush);
                }
                GridStyle::Grid => {
                    let h_rect = D2D_RECT_F {
                        left: 0.0,
                        top: 32.0,
                        right: mon_w,
                        bottom: mon_h,
                    };
                    res.d2d_ctx.FillRectangle(&h_rect, brush);
                    if let Some(v_brush) = res.grid_brush_v.as_ref() {
                        let v_rect = D2D_RECT_F {
                            left: 32.0,
                            top: 0.0,
                            right: mon_w,
                            bottom: mon_h,
                        };
                        res.d2d_ctx.FillRectangle(&v_rect, v_brush);
                    }
                }
            }
        }
        return;
    }
    let spacing = 32.0f32;
    let color = if is_dark_bg {
        ColorRgba::new(255, 255, 255, 34)
    } else {
        ColorRgba::new(100, 116, 139, 44)
    };
    // SAFETY: Valid brush color update and DrawLine/FillRectangle calls inside BeginDraw/EndDraw.
    unsafe {
        res.set_brush_color(color);
        match grid {
            GridStyle::Blank => {}
            GridStyle::Dots => {
                let mut y = spacing;
                while y < mon_h {
                    let mut x = spacing;
                    while x < mon_w {
                        let dot = D2D_RECT_F {
                            left: x - 1.0,
                            top: y - 1.0,
                            right: x + 1.0,
                            bottom: y + 1.0,
                        };
                        res.d2d_ctx.FillRectangle(&dot, &res.solid_brush);
                        x += spacing;
                    }
                    y += spacing;
                }
            }
            GridStyle::Ruled => {
                let mut y = spacing;
                while y < mon_h {
                    res.d2d_ctx.DrawLine(
                        Vector2 { x: 0.0, y },
                        Vector2 { x: mon_w, y },
                        &res.solid_brush,
                        1.0,
                        None,
                    );
                    y += spacing;
                }
            }
            GridStyle::Grid => {
                let mut y = spacing;
                while y < mon_h {
                    res.d2d_ctx.DrawLine(
                        Vector2 { x: 0.0, y },
                        Vector2 { x: mon_w, y },
                        &res.solid_brush,
                        1.0,
                        None,
                    );
                    y += spacing;
                }
                let mut x = spacing;
                while x < mon_w {
                    res.d2d_ctx.DrawLine(
                        Vector2 { x, y: 0.0 },
                        Vector2 { x, y: mon_h },
                        &res.solid_brush,
                        1.0,
                        None,
                    );
                    x += spacing;
                }
            }
        }
    }
}

fn create_polyline_geometry(
    factory: &ID2D1Factory1,
    points: &[PointSample],
    mon_w: f32,
    mon_h: f32,
    poly_scratch: &mut Vec<Vector2>,
) -> WinResult<ID2D1PathGeometry> {
    // SAFETY: Creating and populating an open hollow ID2D1PathGeometry from non-empty points.
    unsafe {
        let geom = factory.CreatePathGeometry()?;
        let sink = geom.Open()?;
        let first = Vector2 {
            x: points[0].x * mon_w,
            y: points[0].y * mon_h,
        };
        sink.BeginFigure(first, D2D1_FIGURE_BEGIN_HOLLOW);
        poly_scratch.clear();
        poly_scratch.extend(points[1..].iter().map(|p| Vector2 {
            x: p.x * mon_w,
            y: p.y * mon_h,
        }));
        sink.AddLines(poly_scratch);
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
        sink.Close()?;
        Ok(geom.into())
    }
}

unsafe fn draw_d2d_stroke(
    res: &DeviceResources,
    stroke: &Stroke,
    mon_w: f32,
    mon_h: f32,
    qtier: QualityTier,
    pressure_params: (f32, f32, f32),
    scratch: &mut StrokeDrawScratch,
) -> WinResult<()> {
    if stroke.points.is_empty()
        || !stroke.base_width_dip.is_finite()
        || !stroke.opacity.is_finite()
        || !mon_w.is_finite()
        || !mon_h.is_finite()
    {
        return Ok(());
    }
    let mut color = stroke.color;
    if stroke.opacity < 0.999 {
        color.a = ((f32::from(color.a) * stroke.opacity.clamp(0.0, 1.0)).round()) as u8;
    }
    if color.a == 0 {
        return Ok(());
    }

    let style = res.stroke_style(stroke.style);
    let draw_laser_halo = stroke.tool == ToolKind::Laser
        && !matches!(qtier, QualityTier::Q0LowLatency | QualityTier::Q1Balanced);

    // SAFETY: Drawing vector primitives inside BeginDraw/EndDraw using cached brush and stroke styles.
    unsafe {
        if stroke.points.len() == 1 {
            let p = &stroke.points[0];
            if !p.x.is_finite() || !p.y.is_finite() || !p.pressure.is_finite() {
                return Ok(());
            }
            let r = pressure_radius_dip_with(
                stroke.base_width_dip,
                p,
                pressure_params.0,
                pressure_params.1,
                pressure_params.2,
            );
            if !r.is_finite() {
                return Ok(());
            }
            if draw_laser_halo {
                res.set_brush_color(ColorRgba::new(255, 160, 180, color.a / 3));
                let halo_dot = D2D1_ELLIPSE {
                    point: Vector2 {
                        x: p.x * mon_w,
                        y: p.y * mon_h,
                    },
                    radiusX: r * 2.0,
                    radiusY: r * 2.0,
                };
                res.d2d_ctx.FillEllipse(&halo_dot, &res.solid_brush);
            }
            res.set_brush_color(color);
            let dot = D2D1_ELLIPSE {
                point: Vector2 {
                    x: p.x * mon_w,
                    y: p.y * mon_h,
                },
                radiusX: r,
                radiusY: r,
            };
            res.d2d_ctx.FillEllipse(&dot, &res.solid_brush);
            return Ok(());
        }

        if stroke
            .points
            .iter()
            .any(|p| !p.x.is_finite() || !p.y.is_finite() || !p.pressure.is_finite())
        {
            return Ok(());
        }

        if stroke.rainbow && stroke.points.len() >= 2 {
            let mut arc_len_dip = 0.0f32;
            for pair in stroke.points.windows(2) {
                let (p0, p1) = (&pair[0], &pair[1]);
                let x0 = p0.x * mon_w;
                let y0 = p0.y * mon_h;
                let x1 = p1.x * mon_w;
                let y1 = p1.y * mon_h;
                let dx = x1 - x0;
                let dy = y1 - y0;
                arc_len_dip += (dx * dx + dy * dy).sqrt();
                let seg_col = rainbow_color_at_arc(stroke.rainbow_seed_deg, arc_len_dip, color.a);
                let seg_w = (pressure_radius_dip_with(
                    stroke.base_width_dip,
                    p1,
                    pressure_params.0,
                    pressure_params.1,
                    pressure_params.2,
                ) * 2.0)
                    .max(1.0);
                res.set_brush_color(seg_col);
                res.d2d_ctx.DrawLine(
                    Vector2 { x: x0, y: y0 },
                    Vector2 { x: x1, y: y1 },
                    &res.solid_brush,
                    seg_w,
                    Some(style),
                );
            }
            return Ok(());
        }

        if stroke.tool == ToolKind::Highlighter {
            // Render entire highlighter stroke as a single ID2D1PathGeometry so joints never double-blend.
            let geom = create_polyline_geometry(
                &res.d2d_factory,
                &stroke.points,
                mon_w,
                mon_h,
                &mut scratch.poly,
            )?;
            res.set_brush_color(color);
            res.d2d_ctx.DrawGeometry(
                &geom,
                &res.solid_brush,
                stroke.base_width_dip.max(1.0),
                Some(style),
            );
            return Ok(());
        }

        // Laser: draw wide soft halo pass as a single ID2D1PathGeometry BEFORE bright core stroke pass.
        if draw_laser_halo {
            let halo_geom = create_polyline_geometry(
                &res.d2d_factory,
                &stroke.points,
                mon_w,
                mon_h,
                &mut scratch.poly,
            )?;
            res.set_brush_color(ColorRgba::new(255, 160, 180, color.a / 3));
            res.d2d_ctx.DrawGeometry(
                &halo_geom,
                &res.solid_brush,
                (stroke.base_width_dip * 2.0).max(2.0),
                Some(&res.round_stroke_style),
            );
        }

        if stroke.style != StrokeStyleKind::Solid {
            // Render non-solid freehand strokes as a single ID2D1PathGeometry so dash phase continues across vertices.
            let geom = create_polyline_geometry(
                &res.d2d_factory,
                &stroke.points,
                mon_w,
                mon_h,
                &mut scratch.poly,
            )?;
            let avg_w = stroke.base_width_dip.max(1.0);
            res.set_brush_color(color);
            res.d2d_ctx
                .DrawGeometry(&geom, &res.solid_brush, avg_w, Some(style));
            return Ok(());
        }

        res.set_brush_color(color);
        scratch.widths.clear();
        scratch.widths.extend(stroke.points.iter().map(|p| {
            (pressure_radius_dip_with(
                stroke.base_width_dip,
                p,
                pressure_params.0,
                pressure_params.1,
                pressure_params.2,
            ) * 2.0)
                .max(1.0)
        }));
        partition_stroke_width_runs_into(&scratch.widths, 0.35, &mut scratch.runs);
        for &(start, end, width) in &scratch.runs {
            if end - start == 2 {
                let p0 = &stroke.points[start];
                let p1 = &stroke.points[start + 1];
                res.d2d_ctx.DrawLine(
                    Vector2 {
                        x: p0.x * mon_w,
                        y: p0.y * mon_h,
                    },
                    Vector2 {
                        x: p1.x * mon_w,
                        y: p1.y * mon_h,
                    },
                    &res.solid_brush,
                    width,
                    Some(style),
                );
            } else {
                let geom = create_polyline_geometry(
                    &res.d2d_factory,
                    &stroke.points[start..end],
                    mon_w,
                    mon_h,
                    &mut scratch.poly,
                )?;
                res.d2d_ctx
                    .DrawGeometry(&geom, &res.solid_brush, width, Some(style));
            }
        }
    }
    Ok(())
}

/// Groups consecutive stroke vertices with nearly uniform width into `(start, end, width)` polyline runs
/// inside `out` (with 1-vertex overlap so segments remain continuous without heap allocations).
fn partition_stroke_width_runs_into(
    widths: &[f32],
    max_delta_dip: f32,
    out: &mut Vec<(usize, usize, f32)>,
) {
    out.clear();
    if widths.len() < 2 {
        return;
    }
    let tol = max_delta_dip.max(0.05);
    let mut min_w = f32::INFINITY;
    let mut max_w = 0.0_f32;
    let mut sum_all = 0.0_f32;
    for &w in &widths[1..] {
        min_w = min_w.min(w);
        max_w = max_w.max(w);
        sum_all += w;
    }
    if max_w - min_w <= 0.25 {
        let avg = (sum_all / (widths.len() - 1) as f32).max(1.0);
        out.push((0, widths.len(), avg));
        return;
    }

    let mut seg_start = 0usize;
    while seg_start + 1 < widths.len() {
        let anchor_w = widths[seg_start + 1];
        let mut seg_end = seg_start + 1;
        let mut sum_w = anchor_w;
        while seg_end + 1 < widths.len() && (widths[seg_end + 1] - anchor_w).abs() <= tol {
            seg_end += 1;
            sum_w += widths[seg_end];
        }
        let seg_count = (seg_end - seg_start) as f32;
        out.push((seg_start, seg_end + 1, (sum_w / seg_count).max(1.0)));
        seg_start = seg_end;
    }
}

#[cfg(test)]
fn partition_stroke_width_runs(widths: &[f32], max_delta_dip: f32) -> Vec<(usize, usize, f32)> {
    let mut runs = Vec::new();
    partition_stroke_width_runs_into(widths, max_delta_dip, &mut runs);
    runs
}

unsafe fn draw_d2d_shape_with_frozen(
    res: &DeviceResources,
    shape: &ShapeItem,
    frozen: Option<&FrozenFrame>,
    mon_w: f32,
    mon_h: f32,
) {
    if shape.color.a == 0
        || !shape.opacity.is_finite()
        || shape.opacity <= 0.01
        || !shape.start.0.is_finite()
        || !shape.start.1.is_finite()
        || !shape.end.0.is_finite()
        || !shape.end.1.is_finite()
        || !shape.width_dip.is_finite()
        || !mon_w.is_finite()
        || !mon_h.is_finite()
    {
        return;
    }
    let x0 = shape.start.0 * mon_w;
    let y0 = shape.start.1 * mon_h;
    let x1 = shape.end.0 * mon_w;
    let y1 = shape.end.1 * mon_h;
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return;
    }
    let width_dip = capink_core::model::clamp_width_dip(shape.width_dip);
    let w = width_dip.max(1.5);
    let style = res.stroke_style(shape.style);
    let eff_col = ColorRgba {
        a: scale_alpha(shape.color.a, shape.opacity.clamp(0.0, 1.0)),
        ..shape.color
    };

    // SAFETY: Valid D2D1 draw calls inside BeginDraw/EndDraw using cached brush and stroke styles.
    unsafe {
        res.set_brush_color(eff_col);
        match shape.kind {
            ShapeKind::Line => {
                res.d2d_ctx.DrawLine(
                    Vector2 { x: x0, y: y0 },
                    Vector2 { x: x1, y: y1 },
                    &res.solid_brush,
                    w,
                    Some(style),
                );
            }
            ShapeKind::Arrow => {
                res.d2d_ctx.DrawLine(
                    Vector2 { x: x0, y: y0 },
                    Vector2 { x: x1, y: y1 },
                    &res.solid_brush,
                    w,
                    Some(style),
                );
                let head = (w * ARROW_HEAD_RATIO).max(12.0);
                if let Some([a, b]) = arrowhead_legs((x1, y1), x1 - x0, y1 - y0, head) {
                    res.d2d_ctx.DrawLine(
                        Vector2 { x: x1, y: y1 },
                        Vector2 { x: a.0, y: a.1 },
                        &res.solid_brush,
                        w,
                        Some(&res.round_stroke_style),
                    );
                    res.d2d_ctx.DrawLine(
                        Vector2 { x: x1, y: y1 },
                        Vector2 { x: b.0, y: b.1 },
                        &res.solid_brush,
                        w,
                        Some(&res.round_stroke_style),
                    );
                }
            }
            ShapeKind::Rect => {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x0.min(x1),
                        top: y0.min(y1),
                        right: x0.max(x1),
                        bottom: y0.max(y1),
                    },
                    radiusX: 4.0,
                    radiusY: 4.0,
                };
                if shape.filled {
                    res.d2d_ctx.FillRoundedRectangle(&rr, &res.solid_brush);
                } else {
                    res.d2d_ctx
                        .DrawRoundedRectangle(&rr, &res.solid_brush, w, Some(style));
                }
            }
            ShapeKind::Ellipse => {
                let el = D2D1_ELLIPSE {
                    point: Vector2 {
                        x: (x0 + x1) * 0.5,
                        y: (y0 + y1) * 0.5,
                    },
                    radiusX: (x1 - x0).abs() * 0.5,
                    radiusY: (y1 - y0).abs() * 0.5,
                };
                if shape.filled {
                    res.d2d_ctx.FillEllipse(&el, &res.solid_brush);
                } else {
                    res.d2d_ctx
                        .DrawEllipse(&el, &res.solid_brush, w, Some(style));
                }
            }
            ShapeKind::Redact => {
                let left = x0.min(x1);
                let top = y0.min(y1);
                let right = x0.max(x1);
                let bottom = y0.max(y1);
                let rw = (right - left).max(1.0);
                let rh = (bottom - top).max(1.0);
                let base_block = if width_dip >= 6.0 { width_dip } else { 12.0 };
                let block = base_block.clamp(6.0, 48.0).max(rw / 64.0).max(rh / 64.0);
                let valid_frozen = frozen.filter(|f| {
                    f.width > 0
                        && f.height > 0
                        && (f.width as usize)
                            .checked_mul(f.height as usize)
                            .and_then(|n| n.checked_mul(4))
                            .is_some_and(|n| f.rgba.len() >= n)
                });
                let mut row_idx = 0usize;
                let mut y = top;
                while y < bottom {
                    let y2 = (y + block).min(bottom);
                    let mut col_idx = 0usize;
                    let mut x = left;
                    while x < right {
                        let x2 = (x + block).min(right);
                        let col = if let Some(frame) = valid_frozen {
                            let sx = ((((x + x2) * 0.5) / mon_w.max(1.0)).clamp(0.0, 1.0)
                                * (frame.width as f32 - 1.0))
                                .round() as usize;
                            let sy = ((((y + y2) * 0.5) / mon_h.max(1.0)).clamp(0.0, 1.0)
                                * (frame.height as f32 - 1.0))
                                .round() as usize;
                            let off = (sy.min(frame.height as usize - 1) * frame.width as usize
                                + sx.min(frame.width as usize - 1))
                                * 4;
                            ColorRgba::new(
                                frame.rgba[off],
                                frame.rgba[off + 1],
                                frame.rgba[off + 2],
                                255,
                            )
                        } else if (row_idx + col_idx) & 1 == 0 {
                            ColorRgba::new(0x1E, 0x29, 0x3B, 0xFF)
                        } else {
                            ColorRgba::new(0x33, 0x41, 0x55, 0xFF)
                        };
                        res.set_brush_color(col);
                        res.d2d_ctx.FillRectangle(
                            &D2D_RECT_F {
                                left: x,
                                top: y,
                                right: x2,
                                bottom: y2,
                            },
                            &res.solid_brush,
                        );
                        x = x2;
                        col_idx += 1;
                    }
                    y = y2;
                    row_idx += 1;
                }
                res.set_brush_color(ColorRgba::new(0x0F, 0x17, 0x2A, 0xFF));
                res.d2d_ctx.DrawRectangle(
                    &D2D_RECT_F {
                        left,
                        top,
                        right,
                        bottom,
                    },
                    &res.solid_brush,
                    1.5,
                    None,
                );
            }
        }
    }
}

unsafe fn draw_d2d_loupe(
    res: &DeviceResources,
    engine: &CapInkEngine,
    mon_w: f32,
    mon_h: f32,
) -> WinResult<()> {
    let cx = engine.loupe_pos.0.clamp(0.0, 1.0) * mon_w;
    let cy = engine.loupe_pos.1.clamp(0.0, 1.0) * mon_h;
    let radius = engine.loupe_radius_dip.clamp(36.0, 260.0);
    let lens = D2D1_ELLIPSE {
        point: Vector2 { x: cx, y: cy },
        radiusX: radius,
        radiusY: radius,
    };
    let zoom = engine.loupe_scale.clamp(1.5, 6.0);
    // SAFETY: Valid Direct2D draw calls inside paired BeginDraw/EndDraw.
    unsafe {
        if let Some(bmp) = res.frozen_bitmap.as_ref() {
            let bmp_w = (res.frozen_dims.0.max(1)) as f32;
            let bmp_h = (res.frozen_dims.1.max(1)) as f32;
            let (doc_cx, doc_cy) = if engine.zoom_scale > 1.001 {
                let zs = engine.zoom_scale.clamp(1.0, 8.0);
                let zpx = engine.zoom_center.0.clamp(0.0, 1.0) * mon_w;
                let zpy = engine.zoom_center.1.clamp(0.0, 1.0) * mon_h;
                (zpx + (cx - zpx) / zs, zpy + (cy - zpy) / zs)
            } else {
                (cx, cy)
            };
            let sx = zoom * (mon_w / bmp_w);
            let sy = zoom * (mon_h / bmp_h);
            let tx = cx - doc_cx * zoom;
            let ty = cy - doc_cy * zoom;
            let mat = Matrix3x2 {
                m11: sx,
                m12: 0.0,
                m21: 0.0,
                m22: sy,
                m31: tx,
                m32: ty,
            };
            let props = D2D1_BRUSH_PROPERTIES {
                opacity: 1.0,
                transform: mat,
            };
            let brush = res
                .d2d_ctx
                .CreateBitmapBrush(Some(&**bmp), None, Some(&props))?;
            brush.SetInterpolationMode1(D2D1_INTERPOLATION_MODE_LINEAR);
            res.d2d_ctx.FillEllipse(&lens, &brush);
        } else {
            res.set_brush_color(ColorRgba::new(0x16, 0x1E, 0x2E, 0xEB));
            res.d2d_ctx.FillEllipse(&lens, &res.solid_brush);
        }
        res.set_brush_color(ColorRgba::new(0x4F, 0x7C, 0xFF, 0xFF));
        res.d2d_ctx.DrawEllipse(&lens, &res.solid_brush, 2.5, None);
        res.set_brush_color(ColorRgba::new(0x93, 0xB4, 0xFF, 0xDD));
        res.d2d_ctx.DrawLine(
            Vector2 { x: cx - 8.0, y: cy },
            Vector2 { x: cx + 8.0, y: cy },
            &res.solid_brush,
            1.2,
            None,
        );
        res.d2d_ctx.DrawLine(
            Vector2 { x: cx, y: cy - 8.0 },
            Vector2 { x: cx, y: cy + 8.0 },
            &res.solid_brush,
            1.2,
            None,
        );
    }
    Ok(())
}

unsafe fn draw_d2d_click_ripples(
    res: &DeviceResources,
    engine: &CapInkEngine,
    mon_w: f32,
    mon_h: f32,
) {
    let now_us = engine.last_seen_us();
    for r in engine.active_click_ripples(now_us) {
        let t = (now_us.saturating_sub(r.started_us) as f32 / r.duration_us.max(1) as f32)
            .clamp(0.0, 1.0);
        let rad = 8.0 + 30.0 * t;
        let alpha = ((1.0 - t) * 230.0).round().clamp(0.0, 255.0) as u8;
        if alpha == 0 {
            continue;
        }
        let ring = D2D1_ELLIPSE {
            point: Vector2 {
                x: r.x * mon_w,
                y: r.y * mon_h,
            },
            radiusX: rad,
            radiusY: rad,
        };
        // SAFETY: Valid D2D1 DrawEllipse inside BeginDraw/EndDraw.
        unsafe {
            res.set_brush_color(ColorRgba::new(r.color.r, r.color.g, r.color.b, alpha));
            res.d2d_ctx.DrawEllipse(&ring, &res.solid_brush, 2.2, None);
        }
    }
}

unsafe fn draw_d2d_timer_hud(
    res: &DeviceResources,
    dw: &DWriteResources,
    engine: &CapInkEngine,
    mon_w: f32,
    mon_h: f32,
    utf16_scratch: &mut Vec<u16>,
) -> WinResult<()> {
    let aabb = engine.timer_hud_aabb();
    let left = aabb.min_x * mon_w;
    let right = aabb.max_x * mon_w;
    let top = aabb.min_y * mon_h;
    let bottom = aabb.max_y * mon_h;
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
    let pill = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        },
        radiusX: 10.0,
        radiusY: 10.0,
    };
    let bar_h = 4.0f32;
    let total_ms = f32::from(engine.timer.duration_secs.max(1) as u16) * 1_000.0;
    let frac = (engine.timer.remaining_ms as f32 / total_ms).clamp(0.0, 1.0);
    let layout = create_text_layout(
        dw,
        text,
        &dw.text_format_badge,
        ((bottom - top) * 0.45).clamp(14.0, 32.0),
        true,
        false,
        (right - left).max(40.0),
        (bottom - top - bar_h).max(20.0),
        utf16_scratch,
    )?;
    // SAFETY: Valid D2D1 rounded rect & text layout draw inside BeginDraw/EndDraw.
    unsafe {
        res.set_brush_color(ColorRgba::new(0x0F, 0x17, 0x2A, 0xEA));
        res.d2d_ctx.FillRoundedRectangle(&pill, &res.solid_brush);
        res.set_brush_color(ColorRgba::new(0x33, 0x41, 0x55, 0xFF));
        res.d2d_ctx
            .DrawRoundedRectangle(&pill, &res.solid_brush, 1.2, None);
        res.set_brush_color(accent);
        res.d2d_ctx.FillRectangle(
            &D2D_RECT_F {
                left: left + 6.0,
                top: bottom - bar_h - 3.0,
                right: left + 6.0 + ((right - left - 12.0).max(0.0) * frac),
                bottom: bottom - 3.0,
            },
            &res.solid_brush,
        );
        res.set_brush_color(ColorRgba::CHALK_WHITE);
        res.d2d_ctx.DrawTextLayout(
            Vector2 { x: left, y: top },
            &layout,
            &res.solid_brush,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
        );
    }
    Ok(())
}

unsafe fn draw_d2d_action_hud(
    res: &DeviceResources,
    dw: &DWriteResources,
    label: &str,
    mon_w: f32,
    mon_h: f32,
    utf16_scratch: &mut Vec<u16>,
) -> WinResult<()> {
    let left = 0.34 * mon_w;
    let right = 0.66 * mon_w;
    let top = 0.85 * mon_h;
    let bottom = 0.94 * mon_h;
    let pill = D2D1_ROUNDED_RECT {
        rect: D2D_RECT_F {
            left,
            top,
            right,
            bottom,
        },
        radiusX: 10.0,
        radiusY: 10.0,
    };
    let layout = create_text_layout(
        dw,
        label,
        &dw.text_format_badge,
        15.0,
        true,
        false,
        (right - left).max(40.0),
        (bottom - top).max(20.0),
        utf16_scratch,
    )?;
    // SAFETY: Valid D2D1 rounded rect & text layout draw inside BeginDraw/EndDraw.
    unsafe {
        res.set_brush_color(ColorRgba::new(0x0B, 0x11, 0x20, 0xEA));
        res.d2d_ctx.FillRoundedRectangle(&pill, &res.solid_brush);
        res.set_brush_color(ColorRgba::BLUE_ACCENT);
        res.d2d_ctx
            .DrawRoundedRectangle(&pill, &res.solid_brush, 1.2, None);
        res.set_brush_color(ColorRgba::CHALK_WHITE);
        res.d2d_ctx.DrawTextLayout(
            Vector2 { x: left, y: top },
            &layout,
            &res.solid_brush,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
        );
    }
    Ok(())
}

unsafe fn draw_d2d_cursor_halo(
    res: &DeviceResources,
    engine: &CapInkEngine,
    mon_w: f32,
    mon_h: f32,
) {
    if !engine.cursor_highlight.enabled {
        return;
    }
    let Some((nx, ny)) = engine.cursor_highlight_pos else {
        return;
    };
    if !nx.is_finite() || !ny.is_finite() || !mon_w.is_finite() || !mon_h.is_finite() {
        return;
    }
    let cx = nx.clamp(0.0, 1.0) * mon_w;
    let cy = ny.clamp(0.0, 1.0) * mon_h;
    let rad = engine.cursor_highlight.radius_dip.clamp(12.0, 96.0);
    let ring_w = engine.cursor_highlight.ring_width_dip.clamp(1.0, 6.0);
    let c = engine.cursor_highlight.color;
    let fill_alpha = (engine.cursor_highlight.fill_opacity.clamp(0.0, 0.6) * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    let ring_style = if engine.cursor_highlight.dashed {
        Some(&res.dashed_stroke_style)
    } else {
        None
    };
    let contrast = contrast_text_color(c);
    // SAFETY: Drawing valid D2D1 ellipses or squircles inside paired BeginDraw/EndDraw.
    unsafe {
        if engine.cursor_highlight.shape == CursorHighlightShape::Squircle {
            let corner_r = (rad * 0.42).max(4.0);
            let outer_sq = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - rad,
                    top: cy - rad,
                    right: cx + rad,
                    bottom: cy + rad,
                },
                radiusX: corner_r,
                radiusY: corner_r,
            };
            let inner_rad = (rad - ring_w * 0.65).max(4.0);
            let inner_r = (inner_rad * 0.42).max(2.0);
            let inner_sq = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: cx - inner_rad,
                    top: cy - inner_rad,
                    right: cx + inner_rad,
                    bottom: cy + inner_rad,
                },
                radiusX: inner_r,
                radiusY: inner_r,
            };
            if fill_alpha > 0 {
                res.set_brush_color(ColorRgba::new(c.r, c.g, c.b, fill_alpha));
                res.d2d_ctx
                    .FillRoundedRectangle(&outer_sq, &res.solid_brush);
            }
            res.set_brush_color(ColorRgba::new(c.r, c.g, c.b, 236));
            res.d2d_ctx
                .DrawRoundedRectangle(&outer_sq, &res.solid_brush, ring_w, ring_style);
            res.set_brush_color(ColorRgba::new(contrast.r, contrast.g, contrast.b, 128));
            res.d2d_ctx
                .DrawRoundedRectangle(&inner_sq, &res.solid_brush, 1.0, ring_style);
        } else {
            let halo = D2D1_ELLIPSE {
                point: Vector2 { x: cx, y: cy },
                radiusX: rad,
                radiusY: rad,
            };
            let inner_hair = D2D1_ELLIPSE {
                point: Vector2 { x: cx, y: cy },
                radiusX: (rad - ring_w * 0.65).max(4.0),
                radiusY: (rad - ring_w * 0.65).max(4.0),
            };
            if fill_alpha > 0 {
                res.set_brush_color(ColorRgba::new(c.r, c.g, c.b, fill_alpha));
                res.d2d_ctx.FillEllipse(&halo, &res.solid_brush);
            }
            res.set_brush_color(ColorRgba::new(c.r, c.g, c.b, 236));
            res.d2d_ctx
                .DrawEllipse(&halo, &res.solid_brush, ring_w, ring_style);
            res.set_brush_color(ColorRgba::new(contrast.r, contrast.g, contrast.b, 128));
            res.d2d_ctx
                .DrawEllipse(&inner_hair, &res.solid_brush, 1.0, ring_style);
        }
    }
}

#[inline]
fn scale_alpha(a: u8, fade: f32) -> u8 {
    ((f32::from(a) * fade).round()).clamp(0.0, 255.0) as u8
}

#[cold]
#[inline(never)]
unsafe fn draw_d2d_keycast_hud(
    res: &DeviceResources,
    dw: &DWriteResources,
    engine: &CapInkEngine,
    mon_w: f32,
    mon_h: f32,
    utf16_scratch: &mut Vec<u16>,
) -> WinResult<()> {
    if !engine.keycast_config.enabled {
        return Ok(());
    }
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
        return Ok(());
    }

    let pal = keycast_palette(engine.keycast_config.style);
    let sc = engine.keycast_config.scale_factor();
    let base_opacity = engine.keycast_config.opacity_factor();
    let row_h = pal.row_height_base * sc;
    let row_gap = 6.0 * sc;
    let margin_x = 24.0f32;
    let bottom_margin = match engine.keycast_config.position {
        KeyCastPosition::BottomCenter => 52.0,
        _ => 24.0,
    };
    let chip_font_sz = (if pal.inline_plus_sep { 11.5 } else { 12.5 }) * sc;
    let label_font_sz = (if pal.inline_plus_sep { 11.5 } else { 12.0 }) * sc;
    let chip_vpad = if pal.inline_plus_sep {
        4.0 * sc
    } else {
        6.0 * sc
    };
    let chip_h = (row_h - chip_vpad * 2.0).max(16.0);
    let chip_gap = if pal.inline_plus_sep {
        12.0 * sc
    } else {
        5.0 * sc
    };
    let left_accent_extra = if pal.accent_bar.is_some() {
        8.0 * sc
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
            ease * ease * 5.0 * sc
        };

        let mut chip_layouts: Vec<(IDWriteTextLayout, f32)> = Vec::new();
        let mut content_w = 0.0f32;
        for token in entry.keys.split('+').filter(|t| !t.trim().is_empty()) {
            let clean = format_keycast_token(token, engine.keycast_config.compact_symbols);
            let layout = create_text_layout(
                dw,
                clean,
                &dw.text_format_badge,
                chip_font_sz,
                true,
                false,
                220.0 * sc,
                chip_h,
                utf16_scratch,
            )?;
            let mut m = DWRITE_TEXT_METRICS::default();
            // SAFETY: Valid DirectWrite layout initialized above.
            unsafe {
                let _ = layout.GetMetrics(&mut m);
            }
            let chip_w =
                (m.widthIncludingTrailingWhitespace + 14.0 * sc).clamp(24.0 * sc, 210.0 * sc);
            // SAFETY: `layout` is a valid IDWriteTextLayout whose centered box must match `chip_w`.
            unsafe {
                let _ = layout.SetMaxWidth(chip_w);
            }
            if !chip_layouts.is_empty() {
                content_w += chip_gap;
            }
            content_w += chip_w;
            chip_layouts.push((layout, chip_w));
        }
        if chip_layouts.is_empty() {
            continue;
        }

        let plus_layout = if pal.inline_plus_sep && chip_layouts.len() > 1 {
            Some(create_text_layout(
                dw,
                "+",
                &dw.text_format_badge,
                chip_font_sz,
                true,
                false,
                chip_gap,
                chip_h,
                utf16_scratch,
            )?)
        } else {
            None
        };

        let label_layout = if engine.keycast_config.show_action_label && !entry.label.is_empty() {
            let layout = create_text_layout(
                dw,
                &entry.label,
                &dw.text_format_sans,
                label_font_sz,
                false,
                false,
                220.0 * sc,
                row_h,
                utf16_scratch,
            )?;
            let mut m = DWRITE_TEXT_METRICS::default();
            // SAFETY: Valid DirectWrite layout initialized above.
            unsafe {
                let _ = layout.GetMetrics(&mut m);
            }
            let lw = m.widthIncludingTrailingWhitespace.clamp(8.0, 220.0 * sc);
            content_w += 10.0 * sc + lw;
            Some((layout, lw))
        } else {
            None
        };

        let repeat_h = 20.0 * sc;
        let repeat_layout = if entry.repeat_count > 1 {
            let rep_str = format!("x{}", entry.repeat_count);
            let layout = create_text_layout(
                dw,
                &rep_str,
                &dw.text_format_badge,
                11.0 * sc,
                true,
                false,
                56.0 * sc,
                repeat_h,
                utf16_scratch,
            )?;
            let mut m = DWRITE_TEXT_METRICS::default();
            // SAFETY: Valid DirectWrite layout initialized above.
            unsafe {
                let _ = layout.GetMetrics(&mut m);
            }
            let rw = (m.widthIncludingTrailingWhitespace + 10.0 * sc).clamp(22.0 * sc, 56.0 * sc);
            // SAFETY: `layout` is a valid IDWriteTextLayout whose centered box must match `rw`.
            unsafe {
                let _ = layout.SetMaxWidth(rw);
            }
            content_w += 8.0 * sc + rw;
            Some((layout, rw))
        } else {
            None
        };

        let pill_w = keycast_pill_width(content_w, sc, left_accent_extra, mon_w, margin_x);
        let rev_slot = (count - 1 - idx) as f32;
        let top = match engine.keycast_config.position {
            KeyCastPosition::TopCenter | KeyCastPosition::TopLeft | KeyCastPosition::TopRight => {
                24.0 + (idx as f32) * (row_h + row_gap) + enter_offset_y
            }
            KeyCastPosition::BottomCenter
            | KeyCastPosition::BottomLeft
            | KeyCastPosition::BottomRight => {
                mon_h - bottom_margin - row_h - rev_slot * (row_h + row_gap) + enter_offset_y
            }
        };
        let left = match engine.keycast_config.position {
            KeyCastPosition::BottomCenter | KeyCastPosition::TopCenter => {
                ((mon_w - pill_w) * 0.5).max(margin_x)
            }
            KeyCastPosition::BottomLeft | KeyCastPosition::TopLeft => margin_x,
            KeyCastPosition::BottomRight | KeyCastPosition::TopRight => {
                (mon_w - margin_x - pill_w).max(margin_x)
            }
        };

        let outer = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left,
                top,
                right: left + pill_w,
                bottom: top + row_h,
            },
            radiusX: pal.outer_radius * sc,
            radiusY: pal.outer_radius * sc,
        };
        let with_fade = |c: ColorRgba| ColorRgba::new(c.r, c.g, c.b, scale_alpha(c.a, fade));
        // SAFETY: Valid Direct2D draw commands inside paired BeginDraw/EndDraw.
        unsafe {
            res.set_brush_color(with_fade(pal.outer_bg));
            res.d2d_ctx.FillRoundedRectangle(&outer, &res.solid_brush);
            res.set_brush_color(with_fade(pal.outer_border));
            res.d2d_ctx.DrawRoundedRectangle(
                &outer,
                &res.solid_brush,
                pal.outer_border_width,
                None,
            );

            if let Some(ac) = pal.accent_bar {
                let bar = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: left + 6.0 * sc,
                        top: top + 6.0 * sc,
                        right: left + 9.5 * sc,
                        bottom: top + row_h - 6.0 * sc,
                    },
                    radiusX: 1.8 * sc,
                    radiusY: 1.8 * sc,
                };
                res.set_brush_color(with_fade(ac));
                res.d2d_ctx.FillRoundedRectangle(&bar, &res.solid_brush);
            }

            if pal.bubble_tail && idx + 1 == count {
                let pip_x = match engine.keycast_config.position {
                    KeyCastPosition::BottomRight | KeyCastPosition::TopRight => {
                        left + pill_w - 14.0 * sc
                    }
                    _ => left + 14.0 * sc,
                };
                let pip_y = match engine.keycast_config.position {
                    KeyCastPosition::TopCenter
                    | KeyCastPosition::TopLeft
                    | KeyCastPosition::TopRight => top - 3.0 * sc,
                    _ => top + row_h + 3.0 * sc,
                };
                let pip = D2D1_ELLIPSE {
                    point: Vector2 { x: pip_x, y: pip_y },
                    radiusX: 3.2 * sc,
                    radiusY: 3.2 * sc,
                };
                res.set_brush_color(with_fade(pal.outer_border));
                res.d2d_ctx.FillEllipse(&pip, &res.solid_brush);
            }

            let mut cur_x = left + 11.0 * sc + left_accent_extra;
            let chip_top = top + chip_vpad
                - if pal.chip_lip.is_some() {
                    1.0 * sc
                } else {
                    0.0
                };
            let chip_r = pal.chip_radius * sc;
            for (cidx, (layout, chip_w)) in chip_layouts.iter().enumerate() {
                if cidx > 0
                    && let Some(pl) = &plus_layout
                {
                    res.set_brush_color(with_fade(pal.label_text));
                    res.d2d_ctx.DrawTextLayout(
                        Vector2 {
                            x: cur_x - chip_gap,
                            y: chip_top,
                        },
                        pl,
                        &res.solid_brush,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    );
                }
                if let Some(lip) = pal.chip_lip {
                    let lip_rect = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: cur_x,
                            top: chip_top + 2.2 * sc,
                            right: cur_x + *chip_w,
                            bottom: chip_top + chip_h + 2.2 * sc,
                        },
                        radiusX: chip_r,
                        radiusY: chip_r,
                    };
                    res.set_brush_color(with_fade(lip));
                    res.d2d_ctx
                        .FillRoundedRectangle(&lip_rect, &res.solid_brush);
                }
                let chip = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cur_x,
                        top: chip_top,
                        right: cur_x + *chip_w,
                        bottom: chip_top + chip_h,
                    },
                    radiusX: chip_r,
                    radiusY: chip_r,
                };
                res.set_brush_color(with_fade(pal.chip_bg));
                res.d2d_ctx.FillRoundedRectangle(&chip, &res.solid_brush);
                if let Some(hi) = pal.chip_top_highlight {
                    res.set_brush_color(with_fade(hi));
                    res.d2d_ctx.DrawLine(
                        Vector2 {
                            x: cur_x + 3.0 * sc,
                            y: chip_top + 1.0,
                        },
                        Vector2 {
                            x: cur_x + *chip_w - 3.0 * sc,
                            y: chip_top + 1.0,
                        },
                        &res.solid_brush,
                        1.0,
                        None,
                    );
                }
                res.set_brush_color(with_fade(pal.chip_border));
                res.d2d_ctx
                    .DrawRoundedRectangle(&chip, &res.solid_brush, 1.0, None);
                res.set_brush_color(with_fade(pal.chip_text));
                res.d2d_ctx.DrawTextLayout(
                    Vector2 {
                        x: cur_x,
                        y: chip_top,
                    },
                    layout,
                    &res.solid_brush,
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
                cur_x += *chip_w + chip_gap;
            }
            cur_x -= chip_gap;
            if let Some((layout, lw)) = &label_layout {
                cur_x += 10.0 * sc;
                res.set_brush_color(with_fade(pal.label_text));
                res.d2d_ctx.DrawTextLayout(
                    Vector2 {
                        x: cur_x,
                        y: top + (row_h - label_font_sz * 1.25) * 0.5,
                    },
                    layout,
                    &res.solid_brush,
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
                cur_x += *lw;
            }
            if let Some((layout, rw)) = &repeat_layout {
                cur_x += 8.0 * sc;
                let rep_top = top + (row_h - repeat_h) * 0.5;
                let rep_rect = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: cur_x,
                        top: rep_top,
                        right: cur_x + *rw,
                        bottom: rep_top + repeat_h,
                    },
                    radiusX: 6.0 * sc,
                    radiusY: 6.0 * sc,
                };
                res.set_brush_color(with_fade(pal.repeat_bg));
                res.d2d_ctx
                    .FillRoundedRectangle(&rep_rect, &res.solid_brush);
                res.set_brush_color(with_fade(pal.repeat_text));
                res.d2d_ctx.DrawTextLayout(
                    Vector2 {
                        x: cur_x,
                        y: rep_top,
                    },
                    layout,
                    &res.solid_brush,
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
            }
        }
    }
    Ok(())
}

unsafe fn draw_d2d_text(
    res: &DeviceResources,
    dw: &DWriteResources,
    text: &TextItem,
    mon_w: f32,
    mon_h: f32,
    utf16: &mut Vec<u16>,
) -> WinResult<()> {
    if text.color.a == 0
        || !text.opacity.is_finite()
        || text.opacity <= 0.01
        || text.markdown.is_empty()
        || !text.pos.0.is_finite()
        || !text.pos.1.is_finite()
        || !text.font_size_dip.is_finite()
        || !mon_w.is_finite()
        || !mon_h.is_finite()
    {
        return Ok(());
    }
    let fade_op = text.opacity.clamp(0.0, 1.0);
    let base_text_color = ColorRgba {
        a: scale_alpha(text.color.a, fade_op),
        ..text.color
    };
    let origin_x = text.pos.0 * mon_w;
    let mut cur_y = text.pos.1 * mon_h;
    if !origin_x.is_finite() || !cur_y.is_finite() {
        return Ok(());
    }
    let base_size = text.font_size_dip.clamp(6.0, 256.0);
    let max_w = (mon_w - origin_x).max(200.0).clamp(16.0, 16_384.0);
    let body_format = dw.format_for_family(&text.font_family);
    let mut iter = iter_markdown_lines(&text.markdown).peekable();

    struct PreparedTextRun {
        x: f32,
        y: f32,
        layout: IDWriteTextLayout,
        color: ColorRgba,
        code_card: Option<D2D1_ROUNDED_RECT>,
    }

    let mut prepared: Vec<PreparedTextRun> = Vec::new();
    let mut min_x = origin_x;
    let min_y = cur_y;
    let mut max_x = origin_x;
    let mut max_y = cur_y;

    while let Some(line) = iter.next() {
        if let MarkdownLineRef::CodeLine { text: first_code } = line {
            // Group consecutive code lines onto a single rounded dark card.
            let mut code_buf = String::from(first_code);
            while let Some(MarkdownLineRef::CodeLine { .. }) = iter.peek() {
                if let Some(MarkdownLineRef::CodeLine { text: body }) = iter.next() {
                    code_buf.push('\n');
                    code_buf.push_str(body);
                }
            }
            if code_buf.is_empty() {
                code_buf.push(' ');
            }
            let layout = create_text_layout(
                dw,
                &code_buf,
                &dw.text_format_mono,
                (base_size * 0.92).clamp(6.0, 256.0),
                text.bold,
                text.italic,
                max_w,
                mon_h,
                utf16,
            )?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            // SAFETY: Valid IDWriteTextLayout::GetMetrics call.
            unsafe {
                layout.GetMetrics(&mut metrics)?;
            }
            let pad_x = 10.0;
            let pad_y = 6.0;
            let card_w = metrics.widthIncludingTrailingWhitespace.max(120.0) + pad_x * 2.0;
            let card_h = metrics.height.max(base_size * 1.2) + pad_y * 2.0;
            let card = D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F {
                    left: origin_x - 2.0,
                    top: cur_y,
                    right: origin_x - 2.0 + card_w,
                    bottom: cur_y + card_h,
                },
                radiusX: 6.0,
                radiusY: 6.0,
            };
            min_x = min_x.min(card.rect.left);
            max_x = max_x.max(card.rect.right);
            max_y = max_y.max(card.rect.bottom);
            let run = PreparedTextRun {
                x: origin_x - 2.0 + pad_x,
                y: cur_y + pad_y,
                layout,
                color: ColorRgba::new(230, 237, 243, base_text_color.a),
                code_card: Some(card),
            };
            if text.background_pill {
                prepared.push(run);
            } else {
                // SAFETY: Valid D2D1 fill/draw calls inside BeginDraw/EndDraw.
                unsafe {
                    res.set_brush_color(ColorRgba::new(22, 27, 34, scale_alpha(232, fade_op)));
                    res.d2d_ctx.FillRoundedRectangle(&card, &res.solid_brush);
                    res.set_brush_color(ColorRgba::new(79, 124, 255, scale_alpha(110, fade_op)));
                    res.d2d_ctx
                        .DrawRoundedRectangle(&card, &res.solid_brush, 1.0, None);
                    res.set_brush_color(run.color);
                    res.d2d_ctx.DrawTextLayout(
                        Vector2 { x: run.x, y: run.y },
                        &run.layout,
                        &res.solid_brush,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    );
                }
            }
            cur_y += card_h + 6.0;
            continue;
        }

        let (line_text, font_size, bold): (std::borrow::Cow<'_, str>, f32, bool) = match line {
            MarkdownLineRef::Heading { level, text: body } => {
                let mul = match level {
                    1 => 1.35,
                    2 => 1.2,
                    _ => 1.1,
                };
                (
                    std::borrow::Cow::Borrowed(body),
                    (base_size * mul).clamp(6.0, 256.0),
                    true,
                )
            }
            MarkdownLineRef::Bullet { text: body } => (
                std::borrow::Cow::Owned(format!("• {body}")),
                base_size,
                false,
            ),
            MarkdownLineRef::Paragraph { text: body } => (body, base_size, false),
            MarkdownLineRef::CodeLine { .. } => unreachable!(),
        };

        if line_text.is_empty() {
            cur_y += base_size * 0.9;
            max_y = max_y.max(cur_y);
        } else {
            let layout = create_text_layout(
                dw,
                &line_text,
                &body_format,
                font_size,
                bold || text.bold,
                text.italic,
                max_w,
                mon_h,
                utf16,
            )?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            // SAFETY: Valid IDWriteTextLayout::GetMetrics call.
            unsafe {
                layout.GetMetrics(&mut metrics)?;
            }
            let line_h = metrics.height.max(font_size * 1.25);
            max_x = max_x.max(origin_x + metrics.widthIncludingTrailingWhitespace);
            max_y = max_y.max(cur_y + line_h);
            if text.background_pill {
                prepared.push(PreparedTextRun {
                    x: origin_x,
                    y: cur_y,
                    layout,
                    color: base_text_color,
                    code_card: None,
                });
            } else {
                // SAFETY: Valid D2D1 DrawTextLayout call inside BeginDraw/EndDraw.
                unsafe {
                    res.set_brush_color(base_text_color);
                    res.d2d_ctx.DrawTextLayout(
                        Vector2 {
                            x: origin_x,
                            y: cur_y,
                        },
                        &layout,
                        &res.solid_brush,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    );
                }
            }
            cur_y += line_h + 2.0;
        }
    }

    if text.background_pill && !prepared.is_empty() {
        let pad_x = 10.0;
        let pad_y = 6.0;
        let pill = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: min_x - pad_x,
                top: min_y - pad_y,
                right: (max_x + pad_x).max(min_x + 48.0),
                bottom: max_y + pad_y,
            },
            radiusX: 6.0,
            radiusY: 6.0,
        };
        let (mut pill_fill, mut pill_border) = active_text_pill_colors(base_text_color);
        pill_fill.a = scale_alpha(pill_fill.a, fade_op);
        pill_border.a = scale_alpha(pill_border.a, fade_op);
        // SAFETY: Valid D2D1 fill/draw calls for optional contrast backdrop card and queued layouts.
        unsafe {
            res.set_brush_color(pill_fill);
            res.d2d_ctx.FillRoundedRectangle(&pill, &res.solid_brush);
            res.set_brush_color(pill_border);
            res.d2d_ctx
                .DrawRoundedRectangle(&pill, &res.solid_brush, 1.0, None);
            for run in prepared {
                if let Some(card) = run.code_card {
                    res.set_brush_color(ColorRgba::new(22, 27, 34, scale_alpha(232, fade_op)));
                    res.d2d_ctx.FillRoundedRectangle(&card, &res.solid_brush);
                    res.set_brush_color(ColorRgba::new(79, 124, 255, scale_alpha(110, fade_op)));
                    res.d2d_ctx
                        .DrawRoundedRectangle(&card, &res.solid_brush, 1.0, None);
                }
                res.set_brush_color(run.color);
                res.d2d_ctx.DrawTextLayout(
                    Vector2 { x: run.x, y: run.y },
                    &run.layout,
                    &res.solid_brush,
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
            }
        }
    }

    Ok(())
}

unsafe fn draw_d2d_active_text_session(
    res: &DeviceResources,
    dw: &DWriteResources,
    session: &ActiveTextSession,
    mon_w: f32,
    mon_h: f32,
    utf16: &mut Vec<u16>,
) -> WinResult<()> {
    if !session.pos.0.is_finite()
        || !session.pos.1.is_finite()
        || !session.font_size_dip.is_finite()
        || !mon_w.is_finite()
        || !mon_h.is_finite()
    {
        return Ok(());
    }
    let origin_x = session.pos.0 * mon_w;
    let origin_y = session.pos.1 * mon_h;
    if !origin_x.is_finite() || !origin_y.is_finite() {
        return Ok(());
    }
    let font_size = session.font_size_dip.clamp(6.0, 256.0);
    let max_w = (mon_w - origin_x).max(200.0).clamp(16.0, 16_384.0);
    let session_format = dw.format_for_family(&session.font_family);

    let layout = create_text_layout(
        dw,
        &session.buffer,
        &session_format,
        font_size,
        session.bold,
        session.italic,
        max_w,
        mon_h,
        utf16,
    )?;

    let utf16_pos = utf16_offset_for_char_idx(&session.buffer, session.cursor_char_idx);
    let mut metrics = DWRITE_TEXT_METRICS::default();
    let mut caret_x = 0.0f32;
    let mut caret_y = 0.0f32;
    let mut hit = DWRITE_HIT_TEST_METRICS::default();

    // SAFETY: Valid DirectWrite GetMetrics, HitTestTextPosition, and D2D1 drawing inside BeginDraw/EndDraw.
    unsafe {
        layout.GetMetrics(&mut metrics)?;
        layout.HitTestTextPosition(utf16_pos, false, &mut caret_x, &mut caret_y, &mut hit)?;

        let pad_x = 10.0;
        let pad_y = 6.0;
        let pill_w = (metrics.widthIncludingTrailingWhitespace + pad_x * 2.0).max(140.0);
        let pill_h = metrics.height.max(font_size * 1.25) + pad_y * 2.0;
        let pill = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: origin_x - pad_x,
                top: origin_y - pad_y,
                right: origin_x - pad_x + pill_w,
                bottom: origin_y - pad_y + pill_h,
            },
            radiusX: 6.0,
            radiusY: 6.0,
        };
        let (pill_fill, pill_border) = active_text_pill_colors(session.color);
        res.set_brush_color(pill_fill);
        res.d2d_ctx.FillRoundedRectangle(&pill, &res.solid_brush);
        res.set_brush_color(pill_border);
        res.d2d_ctx
            .DrawRoundedRectangle(&pill, &res.solid_brush, 1.0, None);

        res.set_brush_color(session.color);
        if !session.buffer.is_empty() {
            res.d2d_ctx.DrawTextLayout(
                Vector2 {
                    x: origin_x,
                    y: origin_y,
                },
                &layout,
                &res.solid_brush,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
        let caret_h = hit.height.max(font_size * 1.2);
        let caret_rect = D2D_RECT_F {
            left: origin_x + caret_x,
            top: origin_y + caret_y,
            right: origin_x + caret_x + 2.0,
            bottom: origin_y + caret_y + caret_h,
        };
        res.d2d_ctx.FillRectangle(&caret_rect, &res.solid_brush);
    }
    Ok(())
}

#[inline]
fn format_u32_stack(mut n: u32, buf: &mut [u8; 16]) -> &str {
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

unsafe fn draw_d2d_step_badge(
    res: &DeviceResources,
    dw: &DWriteResources,
    step: &StepBadgeItem,
    mon_w: f32,
    mon_h: f32,
    utf16: &mut Vec<u16>,
) -> WinResult<()> {
    if step.color.a == 0
        || !step.opacity.is_finite()
        || step.opacity <= 0.01
        || !step.pos.0.is_finite()
        || !step.pos.1.is_finite()
        || !step.radius_dip.is_finite()
        || !mon_w.is_finite()
        || !mon_h.is_finite()
    {
        return Ok(());
    }
    let cx = step.pos.0 * mon_w;
    let cy = step.pos.1 * mon_h;
    if !cx.is_finite() || !cy.is_finite() {
        return Ok(());
    }
    let r = step.radius_dip.clamp(6.0, 512.0);
    let circle = D2D1_ELLIPSE {
        point: Vector2 { x: cx, y: cy },
        radiusX: r,
        radiusY: r,
    };

    let mut num_buf = [0u8; 16];
    let label = format_u32_stack(step.number, &mut num_buf);
    let digit_count = label.len().max(1) as f32;
    let font_size = ((r * 1.15) / (1.0 + (digit_count - 1.0) * 0.28)).clamp(6.0, 256.0);
    encode_utf16_into(label, utf16);

    let step_fill = ColorRgba {
        a: scale_alpha(step.color.a, step.opacity.clamp(0.0, 1.0)),
        ..step.color
    };
    let mut fg = contrast_text_color(step_fill);
    fg.a = step_fill.a;

    // SAFETY: Valid DirectWrite CreateTextLayout and D2D1 ellipse/text calls inside BeginDraw/EndDraw.
    unsafe {
        res.set_brush_color(step_fill);
        res.d2d_ctx.FillEllipse(&circle, &res.solid_brush);

        res.set_brush_color(fg);
        res.d2d_ctx
            .DrawEllipse(&circle, &res.solid_brush, 1.5, None);

        let box_dim = (r * 2.0).clamp(16.0, 16_384.0);
        let layout = dw
            .factory
            .CreateTextLayout(utf16, &dw.text_format_badge, box_dim, box_dim)?;
        let range = DWRITE_TEXT_RANGE {
            startPosition: 0,
            length: utf16.len() as u32,
        };
        layout.SetFontSize(font_size, range)?;
        res.d2d_ctx.DrawTextLayout(
            Vector2 {
                x: cx - box_dim * 0.5,
                y: cy - box_dim * 0.5,
            },
            &layout,
            &res.solid_brush,
            D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
        );
    }
    Ok(())
}

unsafe fn draw_d2d_spotlight(
    res: &DeviceResources,
    sx: f32,
    sy: f32,
    mon_w: f32,
    mon_h: f32,
    radius_norm: f32,
    dim_alpha: u8,
) -> WinResult<()> {
    if !sx.is_finite()
        || !sy.is_finite()
        || !radius_norm.is_finite()
        || !mon_w.is_finite()
        || !mon_h.is_finite()
    {
        return Ok(());
    }
    let radius = (mon_h * radius_norm.clamp(0.0, 4.0)).max(72.0);
    let ring = D2D1_ELLIPSE {
        point: Vector2 {
            x: sx * mon_w,
            y: sy * mon_h,
        },
        radiusX: radius,
        radiusY: radius,
    };

    // SAFETY: Creating ellipse hole over cached rectangle geometry and alternate-fill geometry group.
    unsafe {
        let rect_geom: ID2D1RectangleGeometry = if let Some((kw, kh, cached)) =
            &res.spotlight_rect_geom
            && *kw == mon_w.to_bits()
            && *kh == mon_h.to_bits()
        {
            cached.clone()
        } else {
            let screen_rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: mon_w,
                bottom: mon_h,
            };
            res.d2d_factory.CreateRectangleGeometry(&screen_rect)?
        };
        let hole_geom = res.d2d_factory.CreateEllipseGeometry(&ring)?;
        let geometries: [Option<ID2D1Geometry>; 2] =
            [Some(rect_geom.cast()?), Some(hole_geom.cast()?)];
        let vignette = res
            .d2d_factory
            .CreateGeometryGroup(D2D1_FILL_MODE_ALTERNATE, &geometries)?;

        if dim_alpha > 0 {
            res.set_brush_color(ColorRgba::new(0, 0, 0, dim_alpha));
            res.d2d_ctx.FillGeometry(&vignette, &res.solid_brush, None);
        }

        res.set_brush_color(ColorRgba::new(0x4F, 0x7C, 0xFF, 0xCC));
        res.d2d_ctx.DrawEllipse(&ring, &res.solid_brush, 3.5, None);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn create_text_layout(
    dw: &DWriteResources,
    text: &str,
    format: &IDWriteTextFormat,
    font_size: f32,
    bold: bool,
    italic: bool,
    max_width: f32,
    max_height: f32,
    utf16: &mut Vec<u16>,
) -> WinResult<IDWriteTextLayout> {
    encode_utf16_into(text, utf16);
    let safe_size = if font_size.is_finite() {
        font_size.clamp(6.0, 256.0)
    } else {
        16.0
    };
    let safe_max_w = if max_width.is_finite() {
        max_width.clamp(16.0, 16_384.0)
    } else {
        200.0
    };
    let safe_max_h = if max_height.is_finite() {
        max_height.clamp(16.0, 16_384.0)
    } else {
        1080.0
    };
    let range = DWRITE_TEXT_RANGE {
        startPosition: 0,
        length: utf16.len().min(u32::MAX as usize) as u32,
    };
    // SAFETY: Valid DirectWrite CreateTextLayout and property setters on live factory/layout.
    unsafe {
        let layout = dw
            .factory
            .CreateTextLayout(utf16, format, safe_max_w, safe_max_h)?;
        layout.SetFontSize(safe_size, range)?;
        if bold {
            layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range)?;
        }
        if italic {
            layout.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range)?;
        }
        Ok(layout)
    }
}

fn utf16_z_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_owned()
}

fn enumerate_dxgi_adapters_inner(prefer_high_perf: bool) -> Vec<(GpuAdapterInfo, IDXGIAdapter1)> {
    let mut out = Vec::new();
    // SAFETY: Standard DXGI factory creation and adapter enumeration.
    let Ok(factory1) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return out;
    };
    let factory6 = factory1.cast::<IDXGIFactory6>().ok();
    let pref = if prefer_high_perf {
        DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE
    } else {
        DXGI_GPU_PREFERENCE_MINIMUM_POWER
    };

    for idx in 0..32u32 {
        let adapter_res: WinResult<IDXGIAdapter1> = if let Some(ref f6) = factory6 {
            // SAFETY: Enumerating DXGI adapters by GPU power/performance preference.
            unsafe { f6.EnumAdapterByGpuPreference(idx, pref) }
        } else {
            // SAFETY: Fallback DXGI 1.1 adapter enumeration.
            unsafe { factory1.EnumAdapters1(idx) }
        };
        let adapter = match adapter_res {
            Ok(a) => a,
            Err(err) if err.code() == DXGI_ERROR_NOT_FOUND => break,
            Err(_) => break,
        };
        // SAFETY: Querying DXGI_ADAPTER_DESC1 for valid IDXGIAdapter1.
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        let is_software =
            (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0 || desc.VendorId == 0x1414;
        let vendor = GpuVendor::from_pci_vendor_id(desc.VendorId);
        let name = utf16_z_to_string(&desc.Description);
        let dedicated_vram_mb = (desc.DedicatedVideoMemory as u64) / (1024 * 1024);
        let shared_memory_mb = (desc.SharedSystemMemory as u64) / (1024 * 1024);
        let info = GpuAdapterInfo::classify(
            name,
            vendor,
            desc.DeviceId,
            dedicated_vram_mb,
            shared_memory_mb,
            is_software,
        );
        out.push((info, adapter));
    }
    out
}

fn create_d3d_device_with_preference(
    preferred_backend: RendererBackend,
    prefer_high_perf_gpu: bool,
) -> WinResult<ID3D11Device> {
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];

    if preferred_backend != RendererBackend::Software {
        for (info, adapter) in enumerate_dxgi_adapters_inner(prefer_high_perf_gpu) {
            if info.is_software {
                continue;
            }
            if let Ok(base_adapter) = adapter.cast::<IDXGIAdapter>() {
                let mut device: Option<ID3D11Device> = None;
                // SAFETY: When specifying an explicit IDXGIAdapter, D3D11CreateDevice requires D3D_DRIVER_TYPE_UNKNOWN.
                let res = unsafe {
                    D3D11CreateDevice(
                        Some(&base_adapter),
                        D3D_DRIVER_TYPE_UNKNOWN,
                        Default::default(),
                        flags,
                        Some(&levels),
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        None,
                        None,
                    )
                };
                if res.is_ok()
                    && let Some(dev) = device
                {
                    return Ok(dev);
                }
            }
        }

        let mut device: Option<ID3D11Device> = None;
        // SAFETY: Standard D3D11CreateDevice trying hardware first, falling back to WARP software rasterizer.
        let res = unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                flags,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                None,
            )
        };
        if res.is_ok()
            && let Some(dev) = device
        {
            return Ok(dev);
        }
    }

    let mut warp: Option<ID3D11Device> = None;
    // SAFETY: Using D3D_DRIVER_TYPE_WARP when requested (`RendererBackend::Software`) or when hardware GPU is absent.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_WARP,
            Default::default(),
            flags,
            Some(&levels),
            D3D11_SDK_VERSION,
            Some(&mut warp),
            None,
            None,
        )?;
    }
    warp.ok_or_else(|| windows::core::Error::from_hresult(HRESULT(-1)))
}

fn create_d3d_device(preferred_backend: RendererBackend) -> WinResult<ID3D11Device> {
    create_d3d_device_with_preference(preferred_backend, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_matrix_identity_and_pivot_invariant() {
        assert_eq!(
            matrix_for_zoom(1.0, (0.5, 0.5), 1920.0, 1080.0),
            Matrix3x2::identity()
        );
        assert_eq!(
            matrix_for_zoom(f32::NAN, (0.5, 0.5), 1920.0, 1080.0),
            Matrix3x2::identity()
        );
        assert_eq!(
            matrix_for_zoom(0.2, (0.5, 0.5), 1920.0, 1080.0),
            Matrix3x2::identity()
        );
        assert_eq!(
            matrix_for_zoom(f32::INFINITY, (0.5, 0.5), 1920.0, 1080.0),
            Matrix3x2::identity()
        );

        let m = matrix_for_zoom(2.5, (0.25, 0.75), 1600.0, 800.0);
        assert!((m.m11 - 2.5).abs() < 1e-4);
        assert!((m.m22 - 2.5).abs() < 1e-4);
        assert_eq!(m.m12, 0.0);
        assert_eq!(m.m21, 0.0);

        let px = 0.25 * 1600.0;
        let py = 0.75 * 800.0;
        let mapped_x = px * m.m11 + py * m.m21 + m.m31;
        let mapped_y = px * m.m12 + py * m.m22 + m.m32;
        assert!((mapped_x - px).abs() < 1e-3);
        assert!((mapped_y - py).abs() < 1e-3);

        // Non-pivot point scales away from pivot by 2.5x
        let ox = 0.0f32 * m.m11 + 0.0f32 * m.m21 + m.m31;
        let oy = 0.0f32 * m.m12 + 0.0f32 * m.m22 + m.m32;
        assert!(((ox - px) - (0.0 - px) * 2.5).abs() < 1e-3);
        assert!(((oy - py) - (0.0 - py) * 2.5).abs() < 1e-3);

        // Clamping scale > 8.0 and out-of-range center_norm
        let clamped = matrix_for_zoom(12.0, (-1.0, 2.0), 1000.0, 500.0);
        assert!((clamped.m11 - 8.0).abs() < 1e-4);
        assert!((clamped.m22 - 8.0).abs() < 1e-4);
        // Pivot clamped to (0.0, 500.0)
        let cx = 0.0f32 * clamped.m11 + clamped.m31;
        let cy = 500.0f32 * clamped.m22 + clamped.m32;
        assert!(cx.abs() < 1e-3);
        assert!((cy - 500.0).abs() < 1e-3);
    }

    #[test]
    fn d2d_arrowhead_helpers_stay_finite_for_extreme_widths() {
        let w = capink_core::model::clamp_width_dip(f32::MAX).max(1.5);
        assert_eq!(w, capink_core::model::MAX_STROKE_WIDTH_DIP);
        let head = (w * ARROW_HEAD_RATIO).max(12.0);
        let legs = arrowhead_legs((800.0, 600.0), 100.0, -50.0, head).unwrap();
        assert!(legs.iter().all(|p| p.0.is_finite() && p.1.is_finite()));
        assert!(arrowhead_legs((800.0, 600.0), 100.0, -50.0, f32::INFINITY).is_none());
    }

    #[test]
    fn utf16_cursor_offset_handles_multibyte_spanish_and_emoji() {
        let s = "aá😀b";
        assert_eq!(utf16_offset_for_char_idx(s, 0), 0);
        assert_eq!(utf16_offset_for_char_idx(s, 1), 1);
        assert_eq!(utf16_offset_for_char_idx(s, 2), 2);
        assert_eq!(utf16_offset_for_char_idx(s, 3), 4);
        assert_eq!(utf16_offset_for_char_idx(s, 99), 5);
    }

    #[test]
    fn rgba_to_premul_bgra_swaps_channels_and_premultiplies() {
        let src = [200, 100, 50, 255, 255, 100, 50, 128, 10, 20, 30, 0];
        let mut dst = Vec::new();
        rgba_to_premul_bgra(&src, &mut dst);
        assert_eq!(&dst[0..4], &[50, 100, 200, 255]);
        // Semi-transparent: B=(50*128+127)/255=25, G=(100*128+127)/255=50, R=(255*128+127)/255=128, A=128
        assert_eq!(&dst[4..8], &[25, 50, 128, 128]);
        assert_eq!(&dst[8..12], &[0, 0, 0, 0]);
    }

    #[test]
    fn pure_helpers_d2d_color_utf16_and_premul_bgra_full_channels() {
        let c1 = d2d_color(ColorRgba::new(255, 0, 128, 0));
        assert_eq!(c1.r, 1.0);
        assert_eq!(c1.g, 0.0);
        assert!((c1.b - 128.0 / 255.0).abs() < 1e-5);
        assert_eq!(c1.a, 0.0);

        let c2 = d2d_color(ColorRgba::HIGHLIGHT_YELLOW);
        assert!((c2.r - 0xFA as f32 / 255.0).abs() < 1e-5);
        assert!((c2.g - 0xCC as f32 / 255.0).abs() < 1e-5);
        assert!((c2.b - 0x15 as f32 / 255.0).abs() < 1e-5);
        assert!((c2.a - 0x88 as f32 / 255.0).abs() < 1e-5);

        let mut utf16 = vec![123, 456];
        encode_utf16_into("ñ😀", &mut utf16);
        assert_eq!(utf16, "ñ😀".encode_utf16().collect::<Vec<u16>>());
        encode_utf16_into("", &mut utf16);
        assert!(utf16.is_empty());

        let mut scratch = vec![99u8; 64];
        rgba_to_premul_bgra(&[20, 40, 200, 64], &mut scratch);
        // B=(200*64+127)/255=50, G=(40*64+127)/255=10, R=(20*64+127)/255=5, A=64
        assert_eq!(scratch, vec![50, 10, 5, 64]);
    }

    #[test]
    fn device_lost_hr_classification_and_probe_do_not_panic() {
        assert!(is_device_lost_hr(D2DERR_RECREATE_TARGET));
        assert!(is_device_lost_hr(DXGI_ERROR_DEVICE_REMOVED));
        assert!(is_device_lost_hr(DXGI_ERROR_DEVICE_RESET));
        assert!(!is_device_lost_hr(HRESULT(0)));
        assert!(WindowsD2dSurface::probe_available());
        assert!(create_d3d_device(RendererBackend::Software).is_ok());
    }

    #[test]
    fn sync_frozen_frame_none_reclaims_bgra_scratch_capacity() {
        let mut surface = WindowsD2dSurface::new_headless_for_test();
        surface.bgra_scratch = vec![0xAB; 512 * 1024];
        assert!(surface.bgra_scratch.capacity() >= 512 * 1024);

        surface.sync_frozen_frame_if_needed(None, None).unwrap();
        assert_eq!(surface.bgra_scratch.capacity(), 0);
        assert!(surface.bgra_scratch.is_empty());

        surface.bgra_scratch = vec![0xCD; 256 * 1024];
        surface.sync_frozen_frame(None).unwrap();
        assert_eq!(surface.bgra_scratch.capacity(), 0);

        // Overflowing dimensions safely return Ok(()) without allocating or reading out of bounds.
        let overflow_frame = FrozenFrame {
            width: u32::MAX,
            height: 2,
            rgba: Vec::new(),
        };
        surface
            .sync_frozen_frame_with_gen(Some(&overflow_frame), Some(1))
            .unwrap();

        // trim_gpu_memory safely handles uninitialized DeviceResources.
        surface.trim_gpu_memory();
    }

    #[test]
    fn committed_cache_key_equality_and_invalidation() {
        use capink_core::{EngineConfig, MonitorId, MonitorRect};

        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());

        let base = CommittedCacheKey::from_state(
            &engine,
            1920,
            1080,
            96.0,
            QualityTier::Q3Ultra,
            engine.frozen_frame_generation(),
        );
        assert_eq!(
            base,
            CommittedCacheKey::from_state(
                &engine,
                1920,
                1080,
                96.0,
                QualityTier::Q3Ultra,
                engine.frozen_frame_generation(),
            )
        );

        // 1. Committed revision invalidation
        engine.add_text_block((0.1, 0.1), 16.0, "hi".to_owned());
        let after_commit = CommittedCacheKey::from_state(
            &engine,
            1920,
            1080,
            96.0,
            QualityTier::Q3Ultra,
            engine.frozen_frame_generation(),
        );
        assert_ne!(base, after_commit);

        // 2. Zoom scale & zoom center invalidation
        engine.set_zoom(2.0, (0.25, 0.75));
        let after_zoom = CommittedCacheKey::from_state(
            &engine,
            1920,
            1080,
            96.0,
            QualityTier::Q3Ultra,
            engine.frozen_frame_generation(),
        );
        assert_ne!(after_commit, after_zoom);
        engine.set_zoom(2.0, (0.50, 0.75));
        let after_pan = CommittedCacheKey::from_state(
            &engine,
            1920,
            1080,
            96.0,
            QualityTier::Q3Ultra,
            engine.frozen_frame_generation(),
        );
        assert_ne!(after_zoom, after_pan);

        // 3. Board mode invalidation
        engine.set_board_mode(BoardMode::Blackboard);
        let after_mode = CommittedCacheKey::from_state(
            &engine,
            1920,
            1080,
            96.0,
            QualityTier::Q3Ultra,
            engine.frozen_frame_generation(),
        );
        assert_ne!(after_pan, after_mode);

        // 4. Grid style invalidation
        engine.set_grid_style(GridStyle::Dots);
        let after_grid = CommittedCacheKey::from_state(
            &engine,
            1920,
            1080,
            96.0,
            QualityTier::Q3Ultra,
            engine.frozen_frame_generation(),
        );
        assert_ne!(after_mode, after_grid);

        // 5. QualityTier invalidation
        let after_qtier = CommittedCacheKey::from_state(
            &engine,
            1920,
            1080,
            96.0,
            QualityTier::Q0LowLatency,
            engine.frozen_frame_generation(),
        );
        assert_ne!(after_grid, after_qtier);

        // 6. Frozen frame generation invalidation (immune to ABA pointer reuse)
        engine.set_frozen_frame(Some(FrozenFrame {
            width: 2,
            height: 2,
            rgba: vec![0; 16],
        }));
        let with_frozen = CommittedCacheKey::from_state(
            &engine,
            1920,
            1080,
            96.0,
            QualityTier::Q3Ultra,
            engine.frozen_frame_generation(),
        );
        assert_ne!(after_grid, with_frozen);
        engine.set_frozen_frame(Some(FrozenFrame {
            width: 2,
            height: 2,
            rgba: vec![255; 16],
        }));
        let with_other_frozen = CommittedCacheKey::from_state(
            &engine,
            1920,
            1080,
            96.0,
            QualityTier::Q3Ultra,
            engine.frozen_frame_generation(),
        );
        assert_ne!(with_frozen, with_other_frozen);

        // 7. Dimensions and DPI invalidation
        assert_ne!(
            with_other_frozen,
            CommittedCacheKey::from_state(
                &engine,
                1280,
                720,
                96.0,
                QualityTier::Q3Ultra,
                engine.frozen_frame_generation(),
            )
        );
        assert_ne!(
            with_other_frozen,
            CommittedCacheKey::from_state(
                &engine,
                1920,
                1080,
                144.0,
                QualityTier::Q3Ultra,
                engine.frozen_frame_generation(),
            )
        );
    }

    static REGISTER_TEST_WND_CLASS: std::sync::Once = std::sync::Once::new();

    unsafe extern "system" fn test_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: windows::Win32::Foundation::WPARAM,
        lparam: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        // SAFETY: Forwarding all test window messages to DefWindowProcW.
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }

    struct HiddenD2dTestWindow {
        hwnd: HWND,
    }

    impl HiddenD2dTestWindow {
        fn new(width: i32, height: i32) -> Self {
            use windows::Win32::System::LibraryLoader::GetModuleHandleW;
            use windows::Win32::UI::WindowsAndMessaging::{
                CreateWindowExW, RegisterClassW, WNDCLASSW, WS_EX_NOACTIVATE,
                WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_POPUP,
            };

            let class_name = windows::core::w!("CapInkD2dTestWindow");
            // SAFETY: Getting current module handle and registering a minimal DefWindowProcW class once.
            let hinstance = unsafe { GetModuleHandleW(None).unwrap() };
            REGISTER_TEST_WND_CLASS.call_once(|| {
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(test_wnd_proc),
                    hInstance: hinstance.into(),
                    lpszClassName: class_name,
                    ..Default::default()
                };
                // SAFETY: Valid WNDCLASSW passed to RegisterClassW.
                unsafe {
                    RegisterClassW(&wc);
                }
            });
            // SAFETY: Creating an unshown popup HWND (never shown) for offscreen DComp/D2D1 testing.
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    class_name,
                    windows::core::w!("CapInk D2D Test"),
                    WS_POPUP,
                    0,
                    0,
                    width,
                    height,
                    None,
                    None,
                    Some(hinstance.into()),
                    None,
                )
                .expect("CreateWindowExW failed for HiddenD2dTestWindow")
            };
            Self { hwnd }
        }
    }

    impl Drop for HiddenD2dTestWindow {
        fn drop(&mut self) {
            if !self.hwnd.0.is_null() {
                // SAFETY: Destroying the test HWND owned by this RAII guard.
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(self.hwnd);
                }
            }
        }
    }

    fn read_committed_cache_bgra(surface: &WindowsD2dSurface) -> Option<Vec<u8>> {
        use windows::Win32::Graphics::Direct2D::{
            D2D1_BITMAP_OPTIONS_CPU_READ, D2D1_MAP_OPTIONS_READ, ID2D1Bitmap,
        };

        let res = surface.res.as_ref()?;
        let cache_bmp = res.committed_cache.as_ref()?;
        // SAFETY: Creating a CPU-readable staging bitmap matching `cache_bmp`, copying pixels, and mapping for read.
        unsafe {
            let size = cache_bmp.GetPixelSize();
            if size.width == 0 || size.height == 0 {
                return None;
            }
            let mut dpi_x = 96.0f32;
            let mut dpi_y = 96.0f32;
            cache_bmp.GetDpi(&mut dpi_x, &mut dpi_y);
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi_x,
                dpiY: dpi_y,
                bitmapOptions: D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let staging = res.d2d_ctx.CreateBitmap(size, None, 0, &props).ok()?;
            let src_bmp: &ID2D1Bitmap = cache_bmp;
            staging.CopyFromBitmap(None, src_bmp, None).ok()?;
            let mapped = staging.Map(D2D1_MAP_OPTIONS_READ).ok()?;
            let row_bytes = (size.width as usize) * 4;
            let mut out = vec![0u8; row_bytes * (size.height as usize)];
            if !mapped.bits.is_null() && mapped.pitch as usize >= row_bytes {
                for y in 0..size.height as usize {
                    let src_row = std::slice::from_raw_parts(
                        mapped.bits.add(y * mapped.pitch as usize),
                        row_bytes,
                    );
                    let dst_off = y * row_bytes;
                    out[dst_off..dst_off + row_bytes].copy_from_slice(src_row);
                }
            }
            let _ = staging.Unmap();
            Some(out)
        }
    }

    #[test]
    fn live_warp_fading_ink_baked_under_redact_leaves_no_ghost_in_committed_cache() {
        use capink_core::{
            EngineConfig, MonitorId, MonitorRect, PenButton, PointerPhase, PointerSource,
        };

        let win = HiddenD2dTestWindow::new(640, 360);
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        engine.set_board_mode(BoardMode::Transparent);
        engine.set_grid_style(GridStyle::Blank);
        let mut surface = WindowsD2dSurface::new_with_backend(
            win.hwnd.0 as isize,
            640,
            360,
            1.0,
            RendererBackend::Software,
        )
        .unwrap();

        let mut drag = |tool: ToolKind, from: (f32, f32), to: (f32, f32), at: u64| {
            engine.active_tool = tool;
            for (phase, (x, y), t) in [
                (PointerPhase::Down, from, at),
                (PointerPhase::Move, to, at + 500),
                (PointerPhase::Up, to, at + 1_000),
            ] {
                engine.handle_pointer(
                    PointerSource::Mouse,
                    PenButton::Primary,
                    phase,
                    PointSample::new(x, y, 0.5, t),
                );
            }
        };
        drag(ToolKind::Laser, (0.1, 0.2), (0.3, 0.2), 1_000_000);
        drag(ToolKind::Redact, (0.6, 0.4), (0.8, 0.6), 1_500_000);
        drag(ToolKind::Laser, (0.1, 0.8), (0.3, 0.8), 2_000_000);

        // Painted pixels around a horizontal trail at `y` px, away from the Redact.
        let inked = |bgra: &[u8], y: usize| {
            (y - 8..y + 8)
                .flat_map(|py| (48..208).map(move |px| (py * 640 + px) * 4 + 3))
                .filter(|&alpha| bgra[alpha] != 0)
                .count()
        };

        assert!(surface.render_if_dirty(&mut engine).unwrap());
        let baked = read_committed_cache_bgra(&surface).unwrap();
        assert!(
            inked(&baked, 72) > 0 && inked(&baked, 288) > 0,
            "both trails are painted into the cache while the older one is under the Redact"
        );

        // The first trail expires, the newer one is still fading.
        engine.tick(3_300_000);
        assert_eq!(engine.doc.strokes.len(), 1);
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        let after = read_committed_cache_bgra(&surface).unwrap();
        assert_eq!(inked(&after, 72), 0, "expired trail left in the cache");
        assert_eq!(inked(&after, 288), 0, "fading trail left in the cache");
    }

    #[test]
    fn live_warp_board_modes_and_grids_pixel_readback() {
        use capink_core::{EngineConfig, MonitorId, MonitorRect};

        let win = HiddenD2dTestWindow::new(640, 360);
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut surface = WindowsD2dSurface::new_with_backend(
            win.hwnd.0 as isize,
            640,
            360,
            1.75,
            RendererBackend::Software,
        )
        .unwrap();

        let pixel_at = |bgra: &[u8], x: u32, y: u32| -> [u8; 4] {
            let idx = ((y * 640 + x) as usize) * 4;
            [bgra[idx], bgra[idx + 1], bgra[idx + 2], bgra[idx + 3]]
        };

        // 1. Whiteboard + Dots -> white pixels + non-uniform grid dot pixels
        engine.set_board_mode(BoardMode::Whiteboard);
        engine.set_grid_style(GridStyle::Dots);
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        let wb_px = read_committed_cache_bgra(&surface).unwrap();
        assert_eq!(wb_px.len(), 640 * 360 * 4);
        let bg_wb = pixel_at(&wb_px, 16, 16);
        assert!(bg_wb[2] >= 248 && bg_wb[1] >= 248 && bg_wb[0] >= 250 && bg_wb[3] == 255);
        // At dpi_scale = 1.75, 32 DIP spacing = 56 px; dot around (56, 56) differs from white bg.
        let mut dot_pixels = 0usize;
        for py in 52..=60 {
            for px in 52..=60 {
                if pixel_at(&wb_px, px, py) != bg_wb {
                    dot_pixels += 1;
                }
            }
        }
        assert!(dot_pixels > 0, "expected grid dot pixels near (56, 56)");

        // 2. Blackboard + Ruled -> dark background + ruled lines
        engine.set_board_mode(BoardMode::Blackboard);
        engine.set_grid_style(GridStyle::Ruled);
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        let bb_px = read_committed_cache_bgra(&surface).unwrap();
        let bg_bb = pixel_at(&bb_px, 16, 16);
        assert!(bg_bb[2] <= 25 && bg_bb[1] <= 30 && bg_bb[0] <= 36 && bg_bb[3] == 255);
        let ruled_line_px = (54..=58)
            .filter(|&py| pixel_at(&bb_px, 16, py) != bg_bb)
            .count();
        assert!(
            ruled_line_px > 0,
            "expected horizontal ruled line near y=56"
        );

        // 3. Transparent + Grid -> transparent background + horizontal and vertical grid lines
        engine.set_board_mode(BoardMode::Transparent);
        engine.set_grid_style(GridStyle::Grid);
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        let tr_px = read_committed_cache_bgra(&surface).unwrap();
        assert_eq!(pixel_at(&tr_px, 16, 16), [0, 0, 0, 0]);
        let h_grid = (54..=58)
            .filter(|&py| pixel_at(&tr_px, 16, py)[3] > 0)
            .count();
        let v_grid = (54..=58)
            .filter(|&px| pixel_at(&tr_px, px, 16)[3] > 0)
            .count();
        assert!(
            h_grid > 0 && v_grid > 0,
            "expected both horizontal and vertical grid lines"
        );
    }

    #[test]
    fn live_warp_frozen_frame_reuse_zoom_and_scratch_reclaim() {
        use capink_core::{EngineConfig, MonitorId, MonitorRect};

        let win = HiddenD2dTestWindow::new(640, 360);
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        engine.set_board_mode(BoardMode::FrozenScreen);

        let mut surface = WindowsD2dSurface::new_with_backend(
            win.hwnd.0 as isize,
            640,
            360,
            1.75,
            RendererBackend::Software,
        )
        .unwrap();

        // 4. Initial CreateBitmap with 4-quadrant FrozenFrame (TL Red, TR Green, BL Blue, BR White)
        let mut quad_rgba = Vec::with_capacity(4 * 4 * 4);
        for y in 0..4 {
            for x in 0..4 {
                let px = match (x < 2, y < 2) {
                    (true, true) => [240, 20, 20, 255],
                    (false, true) => [20, 240, 20, 255],
                    (true, false) => [20, 20, 240, 255],
                    (false, false) => [240, 240, 240, 255],
                };
                quad_rgba.extend_from_slice(&px);
            }
        }
        engine.set_frozen_frame(Some(FrozenFrame {
            width: 4,
            height: 4,
            rgba: quad_rgba.clone(),
        }));
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        assert!(surface.res.as_ref().unwrap().frozen_bitmap.is_some());
        let px1 = read_committed_cache_bgra(&surface).unwrap();
        let tl = ((45 * 640 + 80) as usize) * 4;
        assert!(px1[tl + 2] >= 220 && px1[tl + 1] <= 40 && px1[tl] <= 40);

        // Second frame with same dimensions (4x4) exercises CopyFromMemory reuse path
        let mut green_rgba = Vec::with_capacity(4 * 4 * 4);
        for _ in 0..16 {
            green_rgba.extend_from_slice(&[20, 235, 20, 255]);
        }
        engine.set_frozen_frame(Some(FrozenFrame {
            width: 4,
            height: 4,
            rgba: green_rgba,
        }));
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        let px2 = read_committed_cache_bgra(&surface).unwrap();
        assert!(px2[tl + 1] >= 210 && px2[tl + 2] <= 40 && px2[tl] <= 40);

        // Zoom 2.0 around (0.25, 0.25) on 4-quadrant frame -> center (320, 180) samples TL Red
        engine.set_frozen_frame(Some(FrozenFrame {
            width: 4,
            height: 4,
            rgba: quad_rgba,
        }));
        engine.set_zoom(2.0, (0.25, 0.25));
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        let px_zoom = read_committed_cache_bgra(&surface).unwrap();
        let center = ((180 * 640 + 320) as usize) * 4;
        assert!(px_zoom[center + 2] >= 220 && px_zoom[center + 1] <= 40);

        // set_frozen_frame(None) reclaims bgra_scratch and clears frozen_bitmap
        engine.set_frozen_frame(None);
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        assert_eq!(surface.bgra_scratch.capacity(), 0);
        assert!(surface.res.as_ref().unwrap().frozen_bitmap.is_none());
    }

    #[test]
    fn live_warp_strokes_styles_opacity_and_laser_quality_tiers() {
        use capink_core::model::Aabb2D;
        use capink_core::{EngineConfig, MonitorId, MonitorRect};

        let win = HiddenD2dTestWindow::new(640, 360);
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut surface = WindowsD2dSurface::new_with_backend(
            win.hwnd.0 as isize,
            640,
            360,
            1.75,
            RendererBackend::Software,
        )
        .unwrap();

        // 5. Empty, alpha == 0, opacity < 1.0, single-point Pen & Laser, multi-point Pen (Solid/Dashed/Dotted), Highlighter
        engine.doc.strokes.push(Stroke {
            id: 1,
            tool: ToolKind::Pen,
            color: ColorRgba::CORAL_RED,
            base_width_dip: 4.0,
            points: Vec::new(),
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::EMPTY,
            chunks: Vec::new(),
            ..Default::default()
        });
        engine.doc.strokes.push(Stroke {
            id: 2,
            tool: ToolKind::Pen,
            color: ColorRgba::new(255, 0, 0, 0),
            base_width_dip: 8.0,
            points: vec![
                PointSample::new(0.1, 0.05, 0.8, 0),
                PointSample::new(0.9, 0.05, 0.8, 1_000),
            ],
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.1, 0.05, 0.9, 0.05),
            chunks: Vec::new(),
            ..Default::default()
        });
        engine.doc.strokes.push(Stroke {
            id: 3,
            tool: ToolKind::Pen,
            color: ColorRgba::BLUE_ACCENT,
            base_width_dip: 6.0,
            points: vec![PointSample::new(0.1, 0.15, 0.8, 0)],
            fading: false,
            opacity: 0.5,
            created_at_us: 0,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.1, 0.15, 0.1, 0.15),
            chunks: Vec::new(),
            ..Default::default()
        });
        engine.doc.strokes.push(Stroke {
            id: 4,
            tool: ToolKind::Laser,
            color: ColorRgba::CORAL_RED,
            base_width_dip: 5.0,
            points: vec![PointSample::new(0.2, 0.15, 0.8, 0)],
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.2, 0.15, 0.2, 0.15),
            chunks: Vec::new(),
            ..Default::default()
        });
        // Multi-point Solid, Dashed, Dotted Pen strokes
        engine.doc.strokes.push(Stroke {
            id: 5,
            tool: ToolKind::Pen,
            color: ColorRgba::EMERALD,
            base_width_dip: 4.0,
            points: vec![
                PointSample::new(0.1, 0.30, 0.6, 0),
                PointSample::new(0.5, 0.30, 0.9, 1_000),
                PointSample::new(0.9, 0.30, 0.7, 2_000),
            ],
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.1, 0.30, 0.9, 0.30),
            chunks: Vec::new(),
            ..Default::default()
        });
        engine.doc.strokes.push(Stroke {
            id: 6,
            tool: ToolKind::Pen,
            color: ColorRgba::CORAL_RED,
            base_width_dip: 4.0,
            points: vec![
                PointSample::new(0.1, 0.45, 0.7, 0),
                PointSample::new(0.5, 0.45, 0.7, 1_000),
                PointSample::new(0.9, 0.45, 0.7, 2_000),
            ],
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
            style: StrokeStyleKind::Dashed,
            bounds: Aabb2D::from_points(0.1, 0.45, 0.9, 0.45),
            chunks: Vec::new(),
            ..Default::default()
        });
        engine.doc.strokes.push(Stroke {
            id: 7,
            tool: ToolKind::Pen,
            color: ColorRgba::AMBER,
            base_width_dip: 4.0,
            points: vec![
                PointSample::new(0.1, 0.60, 0.7, 0),
                PointSample::new(0.5, 0.60, 0.7, 1_000),
                PointSample::new(0.9, 0.60, 0.7, 2_000),
            ],
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
            style: StrokeStyleKind::Dotted,
            bounds: Aabb2D::from_points(0.1, 0.60, 0.9, 0.60),
            chunks: Vec::new(),
            ..Default::default()
        });
        engine.doc.strokes.push(Stroke {
            id: 8,
            tool: ToolKind::Highlighter,
            color: ColorRgba::HIGHLIGHT_YELLOW,
            base_width_dip: 14.0,
            points: vec![
                PointSample::new(0.1, 0.78, 1.0, 0),
                PointSample::new(0.9, 0.78, 1.0, 1_000),
            ],
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.1, 0.78, 0.9, 0.78),
            chunks: Vec::new(),
            ..Default::default()
        });

        engine.mark_all_dirty();
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        let px = read_committed_cache_bgra(&surface).unwrap();
        let alpha_at = |x: u32, y: u32| -> u8 { px[((y * 640 + x) as usize) * 4 + 3] };

        // alpha == 0 stroke at y=18 left transparent
        assert_eq!(alpha_at(320, 18), 0);
        // Opacity < 1.0 single point at (64, 54) is semi-transparent
        let single_a = alpha_at(64, 54);
        assert!(
            single_a > 0 && single_a < 200,
            "expected semi-transparent alpha, got {single_a}"
        );
        // Dashed stroke at y = 0.45 * 360 = 162 has both ink and transparent gaps
        let dashed_ink = (80..560).filter(|&x| alpha_at(x, 162) > 0).count();
        let dashed_gaps = (80..560).filter(|&x| alpha_at(x, 162) == 0).count();
        assert!(dashed_ink > 40 && dashed_gaps > 40);
        // Dotted stroke at y = 0.60 * 360 = 216 has both dots and transparent gaps
        let dotted_ink = (80..560).filter(|&x| alpha_at(x, 216) > 0).count();
        let dotted_gaps = (80..560).filter(|&x| alpha_at(x, 216) == 0).count();
        assert!(dotted_ink > 15 && dotted_gaps > 80);

        // Multi-point Laser in Q3Ultra (halo drawn) vs Q0LowLatency (ALIASED, halo skipped)
        let mut laser_engine = CapInkEngine::new(mon, EngineConfig::default());
        laser_engine.clear(); // Bump committed_revision so CommittedCacheKey differs from `engine`.
        laser_engine.doc.strokes.push(Stroke {
            id: 10,
            tool: ToolKind::Laser,
            color: ColorRgba::CORAL_RED,
            base_width_dip: 8.0,
            points: vec![
                PointSample::new(0.2, 0.5, 0.8, 0),
                PointSample::new(0.8, 0.5, 0.8, 1_000),
            ],
            fading: false,
            opacity: 1.0,
            created_at_us: 0,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.2, 0.5, 0.8, 0.5),
            chunks: Vec::new(),
            ..Default::default()
        });
        laser_engine.mark_all_dirty();
        assert!(surface.render_if_dirty(&mut laser_engine).unwrap());
        let px_q3 = read_committed_cache_bgra(&surface).unwrap();
        let q3_col = (0..360)
            .filter(|&y| px_q3[((y * 640 + 320) as usize) * 4 + 3] > 0)
            .count();

        laser_engine.set_on_battery(true);
        assert_eq!(laser_engine.quality_tier(), QualityTier::Q0LowLatency);
        assert!(surface.render_if_dirty(&mut laser_engine).unwrap());
        let px_q0 = read_committed_cache_bgra(&surface).unwrap();
        let q0_col = (0..360)
            .filter(|&y| px_q0[((y * 640 + 320) as usize) * 4 + 3] > 0)
            .count();
        assert!(q0_col > 0);
        assert!(
            q3_col > q0_col,
            "expected Q3Ultra laser halo ({q3_col}) wider than Q0LowLatency ({q0_col})"
        );
    }

    #[test]
    fn live_warp_shapes_and_active_preview() {
        use capink_core::model::Aabb2D;
        use capink_core::{
            EngineConfig, MonitorId, MonitorRect, PenButton, PointerPhase, PointerSource,
        };

        let win = HiddenD2dTestWindow::new(640, 360);
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut surface = WindowsD2dSurface::new_with_backend(
            win.hwnd.0 as isize,
            640,
            360,
            1.75,
            RendererBackend::Software,
        )
        .unwrap();

        // 6. alpha == 0, Line, Arrow, Rect (filled & outlined), Ellipse (filled & outlined dashed/dotted)
        engine.doc.shapes.push(ShapeItem {
            id: 1,
            kind: ShapeKind::Rect,
            color: ColorRgba::new(255, 0, 0, 0),
            width_dip: 4.0,
            start: (0.02, 0.02),
            end: (0.10, 0.10),
            filled: true,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.02, 0.02, 0.10, 0.10),
            ..Default::default()
        });
        engine.doc.shapes.push(ShapeItem {
            id: 2,
            kind: ShapeKind::Line,
            color: ColorRgba::CORAL_RED,
            width_dip: 4.0,
            start: (0.1, 0.15),
            end: (0.4, 0.15),
            filled: false,
            style: StrokeStyleKind::Dashed,
            bounds: Aabb2D::from_points(0.1, 0.15, 0.4, 0.15),
            ..Default::default()
        });
        engine.doc.shapes.push(ShapeItem {
            id: 3,
            kind: ShapeKind::Arrow,
            color: ColorRgba::EMERALD,
            width_dip: 4.0,
            start: (0.1, 0.30),
            end: (0.4, 0.30),
            filled: false,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.1, 0.30, 0.4, 0.30),
            ..Default::default()
        });
        engine.doc.shapes.push(ShapeItem {
            id: 4,
            kind: ShapeKind::Rect,
            color: ColorRgba::BLUE_ACCENT,
            width_dip: 4.0,
            start: (0.5, 0.10),
            end: (0.7, 0.35),
            filled: true,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.5, 0.10, 0.7, 0.35),
            ..Default::default()
        });
        engine.doc.shapes.push(ShapeItem {
            id: 5,
            kind: ShapeKind::Rect,
            color: ColorRgba::AMBER,
            width_dip: 4.0,
            start: (0.75, 0.10),
            end: (0.95, 0.35),
            filled: false,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.75, 0.10, 0.95, 0.35),
            ..Default::default()
        });
        engine.doc.shapes.push(ShapeItem {
            id: 6,
            kind: ShapeKind::Ellipse,
            color: ColorRgba::CORAL_RED,
            width_dip: 4.0,
            start: (0.1, 0.50),
            end: (0.35, 0.85),
            filled: true,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.1, 0.50, 0.35, 0.85),
            ..Default::default()
        });
        engine.doc.shapes.push(ShapeItem {
            id: 7,
            kind: ShapeKind::Ellipse,
            color: ColorRgba::CHALK_WHITE,
            width_dip: 4.0,
            start: (0.42, 0.50),
            end: (0.67, 0.85),
            filled: false,
            style: StrokeStyleKind::Dashed,
            bounds: Aabb2D::from_points(0.42, 0.50, 0.67, 0.85),
            ..Default::default()
        });
        engine.doc.shapes.push(ShapeItem {
            id: 8,
            kind: ShapeKind::Ellipse,
            color: ColorRgba::EMERALD,
            width_dip: 4.0,
            start: (0.72, 0.50),
            end: (0.95, 0.85),
            filled: false,
            style: StrokeStyleKind::Dotted,
            bounds: Aabb2D::from_points(0.72, 0.50, 0.95, 0.85),
            ..Default::default()
        });

        engine.mark_all_dirty();
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        let px = read_committed_cache_bgra(&surface).unwrap();
        let alpha_at = |x: u32, y: u32| -> u8 { px[((y * 640 + x) as usize) * 4 + 3] };

        assert_eq!(alpha_at(30, 20), 0); // alpha==0 skipped
        assert_eq!(alpha_at((0.60 * 640.0) as u32, (0.225 * 360.0) as u32), 255); // filled rect center
        assert_eq!(alpha_at((0.85 * 640.0) as u32, (0.225 * 360.0) as u32), 0); // outlined rect center
        assert_eq!(
            alpha_at((0.225 * 640.0) as u32, (0.675 * 360.0) as u32),
            255
        ); // filled ellipse center
        assert_eq!(alpha_at((0.545 * 640.0) as u32, (0.675 * 360.0) as u32), 0); // outlined ellipse center

        // Active shape preview (Down -> Move)
        engine.active_tool = ToolKind::Rect;
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000),
        );
        engine.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.4, 0.4, 0.5, 10_000),
        );
        assert!(engine.active_shape_preview().is_some());
        assert!(surface.render_if_dirty(&mut engine).unwrap());
    }

    #[test]
    fn live_warp_lazy_dwrite_markdown_active_text_and_step_badges() {
        use capink_core::model::Aabb2D;
        use capink_core::{EngineConfig, MonitorId, MonitorRect};

        let win = HiddenD2dTestWindow::new(640, 360);
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut surface = WindowsD2dSurface::new_with_backend(
            win.hwnd.0 as isize,
            640,
            360,
            1.75,
            RendererBackend::Software,
        )
        .unwrap();

        // 7. Verify dwrite is None BEFORE first text/badge
        engine.mark_all_dirty();
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        assert!(surface.res.as_ref().unwrap().dwrite.is_none());

        // Render Markdown TextItem covering H1, H2, H3, bullet, blank line, paragraph, multi-line code block, empty code block
        engine.active_color = ColorRgba::CHALK_WHITE;
        engine.add_text_block(
            (0.05, 0.05),
            12.0,
            "# H1\n## H2\n### H3\n- bullet\n\nParagraph\n```\nline1\nline2\n```\nsep\n```\n\n```"
                .to_owned(),
        );
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        assert!(surface.res.as_ref().unwrap().dwrite.is_some());
        let md_px = read_committed_cache_bgra(&surface).unwrap();
        let ink_count = md_px.as_chunks::<4>().0.iter().filter(|p| p[3] > 0).count();
        assert!(
            ink_count > 500,
            "expected rendered markdown text/card pixels, got {ink_count}"
        );

        // 8. ActiveTextSession: empty buffer AND "Hola 🎨" on INK_BLACK (light pill) AND CHALK_WHITE (dark pill)
        engine.active_color = ColorRgba::INK_BLACK;
        engine.begin_text_edit((0.2, 0.2));
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        for ch in "Hola 🎨".chars() {
            engine.text_insert_char(ch);
        }
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        engine.cancel_text_edit();

        engine.active_color = ColorRgba::CHALK_WHITE;
        engine.begin_text_edit((0.2, 0.4));
        for ch in "Hola 🎨".chars() {
            engine.text_insert_char(ch);
        }
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        engine.cancel_text_edit();

        // 9. StepBadge: alpha == 0, badge 1 (blue -> white text), badge 42 (CHALK_WHITE -> dark contrast text)
        engine.clear(); // Clears texts and bumps committed_revision so CommittedCacheKey misses.
        engine.doc.steps.push(StepBadgeItem {
            id: 1,
            number: 9,
            pos: (0.15, 0.5),
            radius_dip: 16.0,
            color: ColorRgba::new(0, 0, 255, 0),
            ..Default::default()
        });
        engine.doc.steps.push(StepBadgeItem {
            id: 2,
            number: 1,
            pos: (0.40, 0.5),
            radius_dip: 16.0,
            color: ColorRgba::BLUE_ACCENT,
            ..Default::default()
        });
        engine.doc.steps.push(StepBadgeItem {
            id: 3,
            number: 42,
            pos: (0.70, 0.5),
            radius_dip: 16.0,
            color: ColorRgba::CHALK_WHITE,
            ..Default::default()
        });
        engine.mark_all_dirty();
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        let badge_px = read_committed_cache_bgra(&surface).unwrap();
        let px_at = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * 640 + x) as usize) * 4;
            [
                badge_px[i],
                badge_px[i + 1],
                badge_px[i + 2],
                badge_px[i + 3],
            ]
        };
        assert_eq!(px_at(96, 180), [0, 0, 0, 0]); // alpha==0 skipped
        // Badge 1 at (256, 180): blue bg & white text pixels inside circle
        let b1_white = (172..=188)
            .flat_map(|y| (248..=264).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let p = px_at(x, y);
                p[3] == 255 && p[0] > 200 && p[1] > 200 && p[2] > 200
            })
            .count();
        assert!(b1_white > 5, "expected white text inside blue badge 1");
        // Badge 42 at (448, 180): white bg & dark contrast text pixels inside circle
        let b42_dark = (172..=188)
            .flat_map(|y| (440..=456).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let p = px_at(x, y);
                p[3] == 255 && p[0] < 80 && p[1] < 80 && p[2] < 80
            })
            .count();
        assert!(
            b42_dark > 5,
            "expected dark contrast text inside CHALK_WHITE badge 42"
        );

        // Sanitized extreme/non-finite TextItem, StepBadgeItem, and ActiveTextSession never return E_INVALIDARG
        engine.add_text_block((0.1, 0.1), 1e30, "Clamped".to_owned());
        engine.doc.texts.push(TextItem {
            id: 100,
            pos: (f32::NAN, 0.1),
            font_size_dip: f32::NAN,
            color: ColorRgba::CHALK_WHITE,
            markdown: "Skipped".to_owned(),
            bounds: Aabb2D::EMPTY,
            ..Default::default()
        });
        engine.doc.steps.push(StepBadgeItem {
            id: 101,
            number: 7,
            pos: (0.85, 0.8),
            radius_dip: 1e30,
            color: ColorRgba::EMERALD,
            ..Default::default()
        });
        engine.mark_all_dirty();
        assert!(surface.render_if_dirty(&mut engine).unwrap());

        let res = surface.res.as_ref().unwrap();
        let dw = res.dwrite.as_ref().unwrap();
        let mut utf16 = Vec::new();
        // SAFETY: Direct helper check inside unit test; validates clamping prevents E_INVALIDARG.
        unsafe {
            res.d2d_ctx
                .SetTarget(res.backbuffer_target.as_ref().unwrap());
            res.d2d_ctx.BeginDraw();
            draw_d2d_active_text_session(
                res,
                dw,
                &ActiveTextSession {
                    pos: (0.1, 0.1),
                    buffer: "Huge".to_owned(),
                    font_size_dip: 1e30,
                    color: ColorRgba::CHALK_WHITE,
                    cursor_char_idx: 2,
                    ..Default::default()
                },
                365.7,
                205.7,
                &mut utf16,
            )
            .unwrap();
            draw_d2d_active_text_session(
                res,
                dw,
                &ActiveTextSession {
                    pos: (f32::NAN, 0.1),
                    buffer: "NaN".to_owned(),
                    font_size_dip: f32::NAN,
                    color: ColorRgba::CHALK_WHITE,
                    cursor_char_idx: 0,
                    ..Default::default()
                },
                365.7,
                205.7,
                &mut utf16,
            )
            .unwrap();
            res.d2d_ctx.EndDraw(None, None).unwrap();
        }
        let fonts = enumerate_system_font_families("en-US");
        assert!(fonts.iter().any(|f| f.eq_ignore_ascii_case("Segoe UI")));
        assert!(fonts.iter().any(|f| f.eq_ignore_ascii_case("Consolas")));
    }

    #[test]
    fn live_warp_spotlight_cache_hit_resize_lifecycle_and_trait() {
        use capink_core::config::AppConfig;
        use capink_core::model::Aabb2D;
        use capink_core::{
            EngineConfig, MonitorId, MonitorRect, PenButton, PointerPhase, PointerSource,
        };

        let win = HiddenD2dTestWindow::new(640, 360);
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut surface = WindowsD2dSurface::new_with_backend(
            win.hwnd.0 as isize,
            640,
            360,
            1.75,
            RendererBackend::Software,
        )
        .unwrap();

        // 10. Spotlight at (0.5, 0.5) with dim_opacity = 0.6 and 0.0
        let mut cfg = AppConfig::default();
        cfg.canvas.spotlight.dim_opacity = 0.6;
        engine.apply_app_config(&cfg);
        engine.spotlight_pos = Some((0.5, 0.5));
        engine.mark_all_dirty();
        assert!(surface.render_if_dirty(&mut engine).unwrap());

        cfg.canvas.spotlight.dim_opacity = 0.0;
        engine.apply_app_config(&cfg);
        engine.mark_all_dirty();
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        engine.spotlight_pos = None;

        // 11. Clean second frame returns Ok(false)
        assert!(!surface.render_if_dirty(&mut engine).unwrap());

        // Dynamic fading stroke + active stroke on top of committed_cache hit
        let prev_key = surface.res.as_ref().unwrap().committed_cache_key;
        engine.doc.strokes.push(Stroke {
            id: 1,
            tool: ToolKind::Laser,
            color: ColorRgba::CORAL_RED,
            base_width_dip: 4.0,
            points: vec![
                PointSample::new(0.2, 0.2, 0.7, 0),
                PointSample::new(0.4, 0.2, 0.7, 1_000),
            ],
            fading: true,
            opacity: 0.8,
            created_at_us: 0,
            style: StrokeStyleKind::Solid,
            bounds: Aabb2D::from_points(0.2, 0.2, 0.4, 0.2),
            chunks: Vec::new(),
            ..Default::default()
        });
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.5, 0.5, 0.7, 2_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.6, 0.6, 0.7, 5_000),
        );
        assert!(surface.render_if_dirty(&mut engine).unwrap());
        assert_eq!(surface.res.as_ref().unwrap().committed_cache_key, prev_key);

        // Resize dimension+DPI, DPI-only, and no-op resize
        surface.resize(800, 450, 2.0).unwrap();
        assert!(surface.res.as_ref().unwrap().committed_cache.is_none());
        engine.mark_all_dirty();
        assert!(surface.render_if_dirty(&mut engine).unwrap());

        surface.resize(800, 450, 1.5).unwrap();
        assert!(surface.res.as_ref().unwrap().committed_cache.is_none());
        surface.resize(800, 450, 1.5).unwrap();

        // recreate_resources + trim_gpu_memory + SurfaceRenderer trait calls
        surface.recreate_resources().unwrap();
        surface.trim_gpu_memory();
        {
            let trait_surf: &mut dyn SurfaceRenderer = &mut surface;
            trait_surf.resize(640, 360, 1.0).unwrap();
            engine.mark_all_dirty();
            assert!(trait_surf.render_if_dirty(&mut engine).unwrap());
            trait_surf.trim_memory();
        }
        drop(surface);

        // WindowsD2dSurface::new(...) + DXGI adapter enumeration + RenderError::from
        let adapters = WindowsD2dSurface::enumerate_adapters(true);
        assert!(!adapters.is_empty());
        let (_hw_avail, _primary, _count, desc) = WindowsD2dSurface::probe_gpu_summary();
        assert!(!desc.is_empty());
        let _default_surface = WindowsD2dSurface::new_with_options(
            win.hwnd.0 as isize,
            640,
            360,
            1.0,
            RendererBackend::Software,
            false,
            "es-ES",
        )
        .unwrap();
        let err = RenderError::from(windows::core::Error::from_hresult(D2DERR_RECREATE_TARGET));
        assert!(matches!(err, RenderError::Backend(_)));
    }

    #[test]
    fn live_warp_incremental_cache_append_and_cpu_parity() {
        use capink_core::{
            EngineConfig, MonitorId, MonitorRect, PenButton, PointerPhase, PointerSource,
        };

        let win_inc = HiddenD2dTestWindow::new(640, 360);
        let win_full = HiddenD2dTestWindow::new(640, 360);
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();

        let mut eng = CapInkEngine::new(mon, EngineConfig::default());
        eng.set_board_mode(BoardMode::Blackboard);
        eng.set_grid_style(GridStyle::Grid);

        let mut surf_inc = WindowsD2dSurface::new_with_backend(
            win_inc.hwnd.0 as isize,
            640,
            360,
            1.0,
            RendererBackend::Software,
        )
        .unwrap();
        let mut surf_full = WindowsD2dSurface::new_with_backend(
            win_full.hwnd.0 as isize,
            640,
            360,
            1.0,
            RendererBackend::Software,
        )
        .unwrap();

        // Initial render populates base committed_cache
        assert!(surf_inc.render_if_dirty(&mut eng).unwrap());

        // Add committed stroke (triggers O(1) incremental_base append path)
        eng.active_color = ColorRgba::EMERALD;
        eng.active_tool = ToolKind::Highlighter;
        eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.15, 0.30, 0.4, 1_000),
        );
        eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.75, 0.30, 0.9, 10_000),
        );
        assert!(surf_inc.render_if_dirty(&mut eng).unwrap());

        // Add committed shape (second incremental append)
        eng.active_tool = ToolKind::Rect;
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.20, 0.50, 0.5, 200_000),
        );
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.45, 0.75, 0.5, 210_000),
        );
        assert!(surf_inc.render_if_dirty(&mut eng).unwrap());

        // Add step badge (third incremental append) & cursor ring + locale switch smoke
        eng.active_tool = ToolKind::StepBadge;
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.80, 0.25, 0.5, 250_000),
        );
        surf_inc.set_cursor_ring(Some((0.5, 0.5)), 12.0, ColorRgba::BLUE_ACCENT);
        assert!(surf_inc.render_if_dirty(&mut eng).unwrap());
        surf_inc.set_locale("es-ES");
        assert!(surf_inc.res.as_ref().unwrap().dwrite.is_none());

        // Compare incremental committed_cache against cold full rebuild on surf_full
        eng.mark_all_dirty();
        assert!(surf_full.render_if_dirty(&mut eng).unwrap());
        let px_inc = read_committed_cache_bgra(&surf_inc).unwrap();
        let px_full = read_committed_cache_bgra(&surf_full).unwrap();
        assert_eq!(
            px_inc, px_full,
            "O(1) incremental committed_cache append must match cold full rebuild"
        );

        // CPU SoftwareTiledRenderer vs WARP D2D visual parity check:
        // Highlighter width must remain flat across pressure (midpoint pixel alpha > 0 at exact stroke band)
        let mut cpu = crate::SoftwareTiledRenderer::new(640, 360);
        eng.mark_all_dirty();
        cpu.render_incremental(&mut eng);
        // Check pixel at (0, 0) is background [18, 22, 29, 255] on BOTH CPU and WARP (grid starts at spacing 32)
        assert_eq!(&cpu.rgba_buf[0..4], &[18, 22, 29, 255]);
        assert_eq!(&px_full[0..4], &[29, 22, 18, 255]); // BGRA vs RGBA
        // Check grid line pixel at (32, 16) is non-background on BOTH CPU and WARP
        let idx_32_16 = ((16 * 640 + 32) as usize) * 4;
        assert_ne!(&cpu.rgba_buf[idx_32_16..idx_32_16 + 4], &[18, 22, 29, 255]);
        assert_ne!(&px_full[idx_32_16..idx_32_16 + 4], &[29, 22, 18, 255]);
        // Check highlighter stroke midpoint at (0.45*640=288, 0.30*360=108) is highlighted on BOTH
        let idx_hl = ((108 * 640 + 288) as usize) * 4;
        assert!(
            cpu.rgba_buf[idx_hl + 1] > 40,
            "CPU highlighter missing at midpoint"
        );
        assert!(
            px_full[idx_hl + 1] > 40,
            "D2D highlighter missing at midpoint"
        );
    }

    #[test]
    fn live_warp_redact_timer_ripples_loupe_and_action_hud() {
        use capink_core::{
            EngineConfig, MonitorId, MonitorRect, PenButton, PointerPhase, PointerSource,
        };
        let win = HiddenD2dTestWindow::new(640, 360);
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut eng = CapInkEngine::new(mon, EngineConfig::default());
        let mut surface = WindowsD2dSurface::new_with_backend(
            win.hwnd.0 as isize,
            640,
            360,
            1.75,
            RendererBackend::Software,
        )
        .unwrap();
        eng.set_board_mode(BoardMode::Blackboard);
        eng.active_tool = ToolKind::Redact;
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.5, 10_000),
        );
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.3, 0.3, 0.5, 20_000),
        );
        eng.toggle_timer(20_000);
        eng.click_ripples_enabled = true;
        eng.emit_click_ripple(0.5, 0.5, PenButton::Primary, 20_000);
        eng.toggle_loupe();
        eng.set_loupe_pos(0.2, 0.7);
        eng.push_action_hud("Privacy Redact", 20_000);

        eng.mark_all_dirty();
        assert!(surface.render_if_dirty(&mut eng).unwrap());
        let bgra = read_committed_cache_bgra(&surface).unwrap();
        let ridx = ((72 * 640 + 128) as usize) * 4;
        assert_ne!(&bgra[ridx..ridx + 4], &[29, 22, 18, 255]);
    }

    #[test]
    fn partition_stroke_width_runs_batches_uniform_and_variable_pressure_continuously() {
        // Uniform mouse stroke -> single polyline run
        let uniform = vec![4.0; 120];
        let u_runs = partition_stroke_width_runs(&uniform, 0.35);
        assert_eq!(u_runs.len(), 1);
        assert_eq!(u_runs[0].0, 0);
        assert_eq!(u_runs[0].1, 120);
        assert!((u_runs[0].2 - 4.0).abs() < 1e-4);

        // Minimal 2-point stroke -> single segment run
        let two = vec![2.0, 6.0];
        let two_runs = partition_stroke_width_runs(&two, 0.35);
        assert_eq!(two_runs, vec![(0, 2, 6.0)]);

        // Variable-pressure stylus ramp -> multiple overlapping continuous runs covering all segments
        let ramp: Vec<f32> = (0..12).map(|i| 2.0 + (i as f32) * 0.5).collect();
        let r_runs = partition_stroke_width_runs(&ramp, 0.35);
        assert!(r_runs.len() > 1);
        assert_eq!(r_runs.first().unwrap().0, 0);
        assert_eq!(r_runs.last().unwrap().1, ramp.len());
        for pair in r_runs.windows(2) {
            assert_eq!(
                pair[0].1 - 1,
                pair[1].0,
                "runs must share boundary vertex for gap-free geometry"
            );
        }
    }

    #[test]
    fn live_warp_cursor_halo_and_keycast_hud_render_and_idle_cleanup() {
        use capink_core::{EngineConfig, MonitorId, MonitorRect};

        let win = HiddenD2dTestWindow::new(640, 360);
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut eng = CapInkEngine::new(mon, EngineConfig::default());
        let mut surface = WindowsD2dSurface::new_with_backend(
            win.hwnd.0 as isize,
            640,
            360,
            1.0,
            RendererBackend::Software,
        )
        .unwrap();

        eng.toggle_cursor_highlight();
        assert!(eng.set_cursor_highlight_pos(Some((0.5, 0.5))));
        eng.push_keycap("Ctrl+Shift+P", "Pen - Draw", 100_000);
        eng.push_keycap("Ctrl+Shift+P", "Pen - Draw", 250_000);
        assert!(surface.render_if_dirty(&mut eng).unwrap());
        // Stationary second call returns Ok(false) (zero idle repaints!)
        assert!(!surface.render_if_dirty(&mut eng).unwrap());

        // Exercise Direct2D Halo + all 6 KeyCast HUD formats directly onto committed_cache for WARP pixel verification
        let mut style_snapshots: Vec<Vec<u8>> = Vec::new();
        for &style in &capink_core::KeyCastStyle::ALL {
            eng.set_keycast_style(style);
            {
                let res = surface.res.as_mut().unwrap();
                res.ensure_dwrite().unwrap();
                let cache = res.committed_cache.as_ref().unwrap().clone();
                let mut utf16 = Vec::new();
                // SAFETY: Valid WARP D2D device context BeginDraw/SetTarget/EndDraw pixel-readback test.
                unsafe {
                    res.d2d_ctx.SetTarget(&cache);
                    res.d2d_ctx.BeginDraw();
                    res.d2d_ctx.Clear(None);
                    res.d2d_ctx.SetTransform(&Matrix3x2::identity());
                    draw_d2d_cursor_halo(res, &eng, 640.0, 360.0);
                    if let Some(dw) = res.dwrite.as_ref() {
                        draw_d2d_keycast_hud(res, dw, &eng, 640.0, 360.0, &mut utf16).unwrap();
                    }
                    res.d2d_ctx.EndDraw(None, None).unwrap();
                }
            }
            let px = read_committed_cache_bgra(&surface).unwrap();
            let halo_idx = ((180 * 640 + 320) as usize) * 4;
            assert!(px[halo_idx + 3] > 0, "Cursor Halo must fill center alpha");
            let kc_non_zero = (255..325)
                .flat_map(|y| (200..440).map(move |x| (x, y)))
                .filter(|&(x, y)| px[((y * 640 + x) as usize) * 4 + 3] > 0)
                .count();
            assert!(
                kc_non_zero > 50,
                "KeyCast HUD format {style:?} must render visible pixels"
            );
            style_snapshots.push(px);
        }
        assert_ne!(style_snapshots[0], style_snapshots[2]); // Keycap3D vs LightCard
        assert_ne!(style_snapshots[0], style_snapshots[5]); // Keycap3D vs HighContrast

        // Expiration returns engine to 0 idle repaints
        assert!(eng.tick(3_000_000));
        assert!(surface.render_if_dirty(&mut eng).unwrap());
        assert!(!eng.tick(3_100_000));
        assert!(!surface.render_if_dirty(&mut eng).unwrap());
    }

    #[test]
    fn d2d_keycast_chip_text_centered_inside_chip_rect() {
        use capink_core::model::Aabb2D;
        use capink_core::{EngineConfig, KeyCastStyle, MonitorId, MonitorRect, PointSample};

        let win = HiddenD2dTestWindow::new(640, 360);
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0).unwrap();
        let mut eng = CapInkEngine::new(mon, EngineConfig::default());
        let mut surface = WindowsD2dSurface::new_with_backend(
            win.hwnd.0 as isize,
            640,
            360,
            1.0,
            RendererBackend::Software,
        )
        .unwrap();

        eng.keycast_config.enabled = true;
        eng.keycast_config.style = KeyCastStyle::Keycap3D;
        eng.keycast_config.position = KeyCastPosition::TopLeft;
        eng.keycast_config.show_action_label = false;
        eng.push_keycap("W", "", 100_000);
        assert!(surface.render_if_dirty(&mut eng).unwrap());

        {
            let res = surface.res.as_mut().unwrap();
            res.ensure_dwrite().unwrap();
            let cache = res.committed_cache.as_ref().unwrap().clone();
            let mut utf16 = Vec::new();
            // SAFETY: Valid WARP D2D device context BeginDraw/SetTarget/EndDraw pixel-readback test.
            unsafe {
                res.d2d_ctx.SetTarget(&cache);
                res.d2d_ctx.BeginDraw();
                res.d2d_ctx.Clear(None);
                res.d2d_ctx.SetTransform(&Matrix3x2::identity());
                if let Some(dw) = res.dwrite.as_ref() {
                    draw_d2d_keycast_hud(res, dw, &eng, 640.0, 360.0, &mut utf16).unwrap();
                }
                res.d2d_ctx.EndDraw(None, None).unwrap();
            }
        }
        let px = read_committed_cache_bgra(&surface).unwrap();
        // TopLeft margin_x=24, left_accent_extra=0 -> chip starts around x=35..80, y=29..57.
        // Chip text color is near white while chip bg is dark slate; verify bright text glyph
        // pixels sit cleanly centered near x=35..75 and do NOT spill past x=95 (old SetMaxWidth bug).
        let mut text_xs = Vec::new();
        for y in 26..64u32 {
            for x in 26..180u32 {
                let idx = ((y * 640 + x) as usize) * 4;
                let (b, g, r, a) = (px[idx], px[idx + 1], px[idx + 2], px[idx + 3]);
                if a > 200 && r > 180 && g > 180 && b > 180 {
                    text_xs.push(x);
                }
            }
        }
        assert!(
            !text_xs.is_empty(),
            "expected bright 'W' glyph pixels in chip"
        );
        let min_x = *text_xs.iter().min().unwrap();
        let max_x = *text_xs.iter().max().unwrap();
        assert!(
            min_x >= 32 && max_x <= 75,
            "glyph shifted outside chip: {min_x}..={max_x}"
        );

        // Exercise D2D Rainbow stroke + Squircle dashed halo + CustomColor board in the same pass
        eng.set_board_mode(BoardMode::CustomColor);
        eng.set_custom_board_color(ColorRgba::new(20, 40, 80, 255));
        eng.cursor_highlight.enabled = true;
        eng.cursor_highlight.shape = CursorHighlightShape::Squircle;
        eng.cursor_highlight.dashed = true;
        assert!(eng.set_cursor_highlight_pos(Some((0.5, 0.5))));
        eng.doc.strokes.push(Stroke {
            id: 77,
            tool: ToolKind::Pen,
            color: ColorRgba::CORAL_RED,
            base_width_dip: 6.0,
            rainbow: true,
            rainbow_seed_deg: 120.0,
            points: vec![
                PointSample::new(0.1, 0.2, 0.8, 0),
                PointSample::new(0.9, 0.2, 0.8, 1_000),
            ],
            bounds: Aabb2D::from_points(0.1, 0.2, 0.9, 0.2),
            ..Default::default()
        });
        assert!(surface.render_if_dirty(&mut eng).unwrap());
    }

    #[test]
    fn incremental_committed_cache_append_respects_z_order_and_fading() {
        use capink_core::{
            EngineConfig, MonitorId, MonitorRect, PenButton, PointSample, PointerPhase,
            PointerSource,
        };

        let mon = MonitorRect::new(MonitorId(1), 0, 0, 800, 600, 1.0).unwrap();
        let mut eng = CapInkEngine::new(mon, EngineConfig::default());
        let base_counts = |e: &CapInkEngine| CommittedCounts::from_engine(e);
        let base_key = |e: &CapInkEngine| {
            CommittedCacheKey::from_state(e, 800, 600, 96.0, QualityTier::Q3Ultra, None)
        };

        // 1. Append stroke onto empty doc -> allowed
        let k0 = base_key(&eng);
        let c0 = base_counts(&eng);
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.5, 1_000),
        );
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.2, 0.2, 0.5, 2_000),
        );
        assert!(can_incremental_append_committed(
            k0,
            base_key(&eng),
            c0,
            base_counts(&eng),
            &eng
        ));

        // 2. Append shape after stroke -> allowed
        let k1 = base_key(&eng);
        let c1 = base_counts(&eng);
        eng.active_tool = ToolKind::Rect;
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.3, 0.3, 0.5, 10_000),
        );
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.4, 0.4, 0.5, 12_000),
        );
        assert!(can_incremental_append_committed(
            k1,
            base_key(&eng),
            c1,
            base_counts(&eng),
            &eng
        ));

        // 3. Append text after shape -> allowed
        let k2 = base_key(&eng);
        let c2 = base_counts(&eng);
        eng.add_text_block((0.5, 0.5), 18.0, "Hi".to_owned());
        assert!(can_incremental_append_committed(
            k2,
            base_key(&eng),
            c2,
            base_counts(&eng),
            &eng
        ));

        // 4. Append step after text -> allowed
        let k3 = base_key(&eng);
        let c3 = base_counts(&eng);
        eng.active_tool = ToolKind::StepBadge;
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.7, 0.7, 0.5, 20_000),
        );
        assert!(can_incremental_append_committed(
            k3,
            base_key(&eng),
            c3,
            base_counts(&eng),
            &eng
        ));

        // 5. Append another stroke when non-fading shapes/texts/steps already exist -> rejected (preserve z-order)
        let k4 = base_key(&eng);
        let c4 = base_counts(&eng);
        eng.active_tool = ToolKind::Pen;
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.15, 0.15, 0.5, 30_000),
        );
        eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.25, 0.25, 0.5, 31_000),
        );
        assert!(!can_incremental_append_committed(
            k4,
            base_key(&eng),
            c4,
            base_counts(&eng),
            &eng
        ));
    }

    #[test]
    fn keycast_pill_width_handles_mon_w_120_at_scale_pct_160_without_inverted_clamp() {
        let cfg = capink_core::KeyCastConfig {
            scale_pct: 160,
            ..Default::default()
        };
        let sc = cfg.scale_factor();
        let max_w = (120.0 - 24.0 * 2.0_f32).max(80.0);
        assert!(
            68.0 * sc > max_w,
            "case must invert the old clamp bounds before the fix"
        );
        let pill_w = keycast_pill_width(35.0, sc, 0.0, 120.0, 24.0);
        assert!(pill_w.is_finite());
        assert_eq!(pill_w, max_w);
    }
}
