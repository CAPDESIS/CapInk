use capink_core::{MonitorId, MonitorRect};
use std::mem::size_of;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
    SetProcessDpiAwarenessContext,
};
use windows::core::BOOL;

/// Enables Per-Monitor DPI v2 awareness early at startup so coordinates across mixed 150%+100% monitors never drift.
pub fn enable_per_monitor_dpi_v2() -> bool {
    // SAFETY: Process-level Win32 DPI awareness call.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_ok() }
}

pub fn enumerate_monitors() -> Vec<MonitorRect> {
    let mut collected: Vec<MonitorRect> = Vec::new();
    let ptr = &mut collected as *mut Vec<MonitorRect>;

    // SAFETY: `EnumDisplayMonitors` synchronously invokes `enum_monitor_cb` with valid `LPARAM` pointing to `collected`.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(enum_monitor_cb), LPARAM(ptr as isize));
    }

    if collected.is_empty()
        && let Ok(fallback) = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0)
    {
        collected.push(fallback);
    }
    collected
}

unsafe extern "system" fn enum_monitor_cb(
    hmon: HMONITOR,
    _hdc: HDC,
    _rc: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let vec_ptr = lparam.0 as *mut Vec<MonitorRect>;
    if vec_ptr.is_null() {
        return BOOL(0);
    }
    // SAFETY: Valid non-null pointer passed from `enumerate_monitors`.
    let out = unsafe { &mut *vec_ptr };

    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: Valid `MONITORINFOEXW` buffer passed to `GetMonitorInfoW`.
    if unsafe { GetMonitorInfoW(hmon, &mut info.monitorInfo) }.as_bool() {
        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        // SAFETY: Valid HMONITOR queried for effective DPI.
        let _ = unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
        let scale = (dpi_x.max(96) as f32) / 96.0;
        let r = info.monitorInfo.rcMonitor;
        let phys_w = (r.right - r.left).max(1) as f32;
        let phys_h = (r.bottom - r.top).max(1) as f32;
        let dip_w = (phys_w / scale).round().max(1.0) as u32;
        let dip_h = (phys_h / scale).round().max(1.0) as u32;
        let id = MonitorId((out.len() as u32) + 1);
        if let Ok(rect) = MonitorRect::new(
            id,
            ((r.left as f32) / scale).round() as i32,
            ((r.top as f32) / scale).round() as i32,
            dip_w,
            dip_h,
            scale,
        ) {
            out.push(rect);
        }
    }
    BOOL(1)
}
