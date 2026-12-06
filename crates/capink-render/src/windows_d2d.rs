//! Windows GPU Renderer: Direct3D 11 + Direct2D 1.1 + DirectComposition (`DXGI_ALPHA_MODE_PREMULTIPLIED`).
//! Never mixes `WS_EX_LAYERED` or `DwmEnableBlurBehindWindow` with flip-model DirectComposition.

use capink_core::CapInkEngine;
use capink_core::filter::pressure_radius_dip;
use capink_core::model::{BoardMode, ColorRgba, ShapeKind, ToolKind};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_ELLIPSE, D2D1_FACTORY_OPTIONS,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1Device,
    ID2D1DeviceContext, ID2D1Factory1, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_PRESENT, DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
};
use windows::core::{Interface, Result as WinResult};
use windows_numerics::Vector2;

pub struct WindowsD2dSurface {
    _d3d_device: ID3D11Device,
    _d2d_factory: ID2D1Factory1,
    _d2d_device: ID2D1Device,
    d2d_ctx: ID2D1DeviceContext,
    swap_chain: IDXGISwapChain1,
    dcomp_device: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    width: u32,
    height: u32,
    dpi: f32,
}

impl WindowsD2dSurface {
    /// Checks whether Direct3D11 + Direct2D1 + DirectComposition can initialize on this machine.
    pub fn probe_available() -> bool {
        create_d3d_device().is_ok()
    }

    pub fn new(hwnd: HWND, width: u32, height: u32, dpi_scale: f32) -> WinResult<Self> {
        let w = width.max(1);
        let h = height.max(1);
        let dpi = (dpi_scale * 96.0).max(96.0);

        let d3d_device = create_d3d_device()?;
        let dxgi_device: IDXGIDevice = d3d_device.cast()?;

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
            Width: w,
            Height: h,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            Stereo: false.into(),
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            Scaling: windows::Win32::Graphics::Dxgi::DXGI_SCALING_STRETCH,
            SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
            AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
            Flags: 0,
        };

        // SAFETY: Creating composition swapchain for DirectComposition visual.
        let swap_chain =
            unsafe { dxgi_factory.CreateSwapChainForComposition(&dxgi_device, &swap_desc, None)? };

        // SAFETY: Creating DirectComposition device, HWND target, and root visual.
        let dcomp_device: IDCompositionDevice = unsafe { DCompositionCreateDevice(&dxgi_device)? };
        let dcomp_target = unsafe { dcomp_device.CreateTargetForHwnd(hwnd, true)? };
        let dcomp_visual = unsafe { dcomp_device.CreateVisual()? };
        unsafe {
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;
        }

        let mut surface = Self {
            _d3d_device: d3d_device,
            _d2d_factory: d2d_factory,
            _d2d_device: d2d_device,
            d2d_ctx,
            swap_chain,
            dcomp_device,
            _dcomp_target: dcomp_target,
            _dcomp_visual: dcomp_visual,
            width: w,
            height: h,
            dpi,
        };
        surface.bind_target_bitmap()?;
        Ok(surface)
    }

    pub fn resize(&mut self, width: u32, height: u32, dpi_scale: f32) -> WinResult<()> {
        let w = width.max(1);
        let h = height.max(1);
        self.dpi = (dpi_scale * 96.0).max(96.0);
        if w != self.width || h != self.height {
            self.width = w;
            self.height = h;
            // SAFETY: Unbinding previous target before resizing swapchain buffers.
            unsafe {
                self.d2d_ctx.SetTarget(None);
                self.swap_chain.ResizeBuffers(
                    2,
                    w,
                    h,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    Default::default(),
                )?;
            }
            self.bind_target_bitmap()?;
        }
        Ok(())
    }

    fn bind_target_bitmap(&mut self) -> WinResult<()> {
        // SAFETY: Binding DXGI backbuffer surface 0 as a premultiplied D2D1 target bitmap.
        unsafe {
            let back_buf: IDXGISurface = self.swap_chain.GetBuffer(0)?;
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: self.dpi,
                dpiY: self.dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let bitmap = self
                .d2d_ctx
                .CreateBitmapFromDxgiSurface(&back_buf, Some(&props))?;
            self.d2d_ctx.SetTarget(&bitmap);
            self.d2d_ctx.SetDpi(self.dpi, self.dpi);
        }
        Ok(())
    }

    /// Renders the engine state on GPU via Direct2D + DirectComposition if dirty tiles exist.
    /// Returns `true` when a frame was presented, `false` when idle (`0` GPU work).
    pub fn render_if_dirty(&mut self, engine: &mut CapInkEngine) -> WinResult<bool> {
        let dirty = engine.take_dirty_tiles();
        if dirty.is_empty() {
            return Ok(false);
        }

        let mon_w = engine.doc.monitor.width as f32;
        let mon_h = engine.doc.monitor.height as f32;

        // SAFETY: Valid BeginDraw / EndDraw sequence on live D2D1DeviceContext.
        unsafe {
            self.d2d_ctx.BeginDraw();
            let clear_col = match engine.doc.mode {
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
            };
            self.d2d_ctx.Clear(Some(&clear_col));

            for stroke in &engine.doc.strokes {
                self.draw_d2d_stroke(stroke, mon_w, mon_h)?;
            }
            if let Some(active) = engine.active_stroke() {
                self.draw_d2d_stroke(active, mon_w, mon_h)?;
            }
            for shape in &engine.doc.shapes {
                self.draw_d2d_shape(shape, mon_w, mon_h)?;
            }
            if let Some(preview) = engine.active_shape_preview() {
                self.draw_d2d_shape(preview, mon_w, mon_h)?;
            }

            if let Some((sx, sy)) = engine.spotlight_pos {
                let brush = self.make_brush(ColorRgba::new(0x4F, 0x7C, 0xFF, 0x99))?;
                let ring = D2D1_ELLIPSE {
                    point: Vector2 {
                        X: sx * mon_w,
                        Y: sy * mon_h,
                    },
                    radiusX: mon_h * 0.14,
                    radiusY: mon_h * 0.14,
                };
                self.d2d_ctx.DrawEllipse(&ring, &brush, 4.0, None);
            }

            self.d2d_ctx.EndDraw(None, None)?;
            let _ = self.swap_chain.Present(0, DXGI_PRESENT(0));
            self.dcomp_device.Commit()?;
        }

        Ok(true)
    }

    unsafe fn make_brush(&self, color: ColorRgba) -> WinResult<ID2D1SolidColorBrush> {
        let [r, g, b, a] = color.to_f32_rgba();
        let col = D2D1_COLOR_F { r, g, b, a };
        // SAFETY: Caller ensures D2D1DeviceContext is valid.
        unsafe { self.d2d_ctx.CreateSolidColorBrush(&col, None) }
    }

    unsafe fn draw_d2d_stroke(
        &self,
        stroke: &capink_core::Stroke,
        mon_w: f32,
        mon_h: f32,
    ) -> WinResult<()> {
        if stroke.points.is_empty() {
            return Ok(());
        }
        let mut color = stroke.color;
        if stroke.opacity < 0.999 {
            color.a = ((f32::from(color.a) * stroke.opacity.clamp(0.0, 1.0)).round()) as u8;
        }
        // SAFETY: Creating brush and drawing vector line/ellipse primitives within BeginDraw/EndDraw.
        unsafe {
            let brush = self.make_brush(color)?;
            if stroke.points.len() == 1 {
                let p = &stroke.points[0];
                let r = pressure_radius_dip(stroke.base_width_dip, p);
                let dot = D2D1_ELLIPSE {
                    point: Vector2 {
                        X: p.x * mon_w,
                        Y: p.y * mon_h,
                    },
                    radiusX: r,
                    radiusY: r,
                };
                self.d2d_ctx.FillEllipse(&dot, &brush);
                return Ok(());
            }

            for pair in stroke.points.windows(2) {
                let p0 = &pair[0];
                let p1 = &pair[1];
                let w = (pressure_radius_dip(stroke.base_width_dip, p1) * 2.0).max(1.0);
                self.d2d_ctx.DrawLine(
                    Vector2 {
                        X: p0.x * mon_w,
                        Y: p0.y * mon_h,
                    },
                    Vector2 {
                        X: p1.x * mon_w,
                        Y: p1.y * mon_h,
                    },
                    &brush,
                    w,
                    None,
                );
                if stroke.tool == ToolKind::Laser {
                    let halo = self.make_brush(ColorRgba::new(255, 160, 180, color.a / 3))?;
                    self.d2d_ctx.DrawLine(
                        Vector2 {
                            X: p0.x * mon_w,
                            Y: p0.y * mon_h,
                        },
                        Vector2 {
                            X: p1.x * mon_w,
                            Y: p1.y * mon_h,
                        },
                        &halo,
                        w * 2.0,
                        None,
                    );
                }
            }
        }
        Ok(())
    }

    unsafe fn draw_d2d_shape(
        &self,
        shape: &capink_core::ShapeItem,
        mon_w: f32,
        mon_h: f32,
    ) -> WinResult<()> {
        let x0 = shape.start.0 * mon_w;
        let y0 = shape.start.1 * mon_h;
        let x1 = shape.end.0 * mon_w;
        let y1 = shape.end.1 * mon_h;
        let w = shape.width_dip.max(1.5);

        // SAFETY: Valid D2D1 draw calls inside BeginDraw/EndDraw.
        unsafe {
            let brush = self.make_brush(shape.color)?;
            match shape.kind {
                ShapeKind::Line => {
                    self.d2d_ctx.DrawLine(
                        Vector2 { X: x0, Y: y0 },
                        Vector2 { X: x1, Y: y1 },
                        &brush,
                        w,
                        None,
                    );
                }
                ShapeKind::Arrow => {
                    self.d2d_ctx.DrawLine(
                        Vector2 { X: x0, Y: y0 },
                        Vector2 { X: x1, Y: y1 },
                        &brush,
                        w,
                        None,
                    );
                    let dx = x1 - x0;
                    let dy = y1 - y0;
                    let len = (dx * dx + dy * dy).sqrt().max(1.0);
                    let ux = dx / len;
                    let uy = dy / len;
                    let head = (w * 4.0).max(12.0);
                    let px = -uy;
                    let py = ux;
                    self.d2d_ctx.DrawLine(
                        Vector2 { X: x1, Y: y1 },
                        Vector2 {
                            X: x1 - ux * head + px * (head * 0.45),
                            Y: y1 - uy * head + py * (head * 0.45),
                        },
                        &brush,
                        w,
                        None,
                    );
                    self.d2d_ctx.DrawLine(
                        Vector2 { X: x1, Y: y1 },
                        Vector2 {
                            X: x1 - ux * head - px * (head * 0.45),
                            Y: y1 - uy * head - py * (head * 0.45),
                        },
                        &brush,
                        w,
                        None,
                    );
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
                    self.d2d_ctx.DrawRoundedRectangle(&rr, &brush, w, None);
                }
                ShapeKind::Ellipse => {
                    let el = D2D1_ELLIPSE {
                        point: Vector2 {
                            X: (x0 + x1) * 0.5,
                            Y: (y0 + y1) * 0.5,
                        },
                        radiusX: (x1 - x0).abs() * 0.5,
                        radiusY: (y1 - y0).abs() * 0.5,
                    };
                    self.d2d_ctx.DrawEllipse(&el, &brush, w, None);
                }
            }
        }
        Ok(())
    }
}

fn create_d3d_device() -> WinResult<ID3D11Device> {
    let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
    let levels = [D3D_FEATURE_LEVEL_11_0];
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

    let mut warp: Option<ID3D11Device> = None;
    // SAFETY: Fallback to D3D_DRIVER_TYPE_WARP when hardware GPU is absent (e.g. headless CI runner).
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
    warp.ok_or_else(|| windows::core::Error::from_hresult(windows::core::HRESULT(-1)))
}
