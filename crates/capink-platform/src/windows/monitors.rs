use crate::panic_log::catch_panic;
use capink_core::{MonitorId, MonitorRect};
use std::mem::size_of;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW,
    HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFOEXW, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, MONITORINFOF_PRIMARY};
use windows::core::{BOOL, PCWSTR};

/// Normalizes Win32 `DEVMODEW.dmDisplayFrequency` (`0` / `1` = adapter default -> `60`, clamped to `30..=1000`).
pub(crate) fn normalize_win32_refresh_hz(raw_hz: u32) -> u16 {
    if raw_hz <= 1 {
        60
    } else {
        (raw_hz.min(1_000) as u16).clamp(30, 1_000)
    }
}

/// Enables Per-Monitor DPI v2 awareness early at startup so coordinates across mixed 150%+100% monitors never drift.
pub fn enable_per_monitor_dpi_v2() -> bool {
    // SAFETY: Process-level Win32 DPI awareness call.
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_ok() }
}

/// Sorts enumerated `(is_primary, MonitorRect)` pairs so the primary monitor is always at `[0]`,
/// and assigns deterministic sequential `MonitorId(1..=N)` while preserving exact `phys_x`/`phys_y`.
pub(crate) fn sort_monitors_primary_first(entries: &mut [(bool, MonitorRect)]) -> Vec<MonitorRect> {
    entries.sort_by_key(|a| std::cmp::Reverse(a.0));
    entries
        .iter()
        .enumerate()
        .map(|(idx, (_, rect))| {
            let mut updated = *rect;
            updated.id = MonitorId((idx as u32) + 1);
            updated
        })
        .collect()
}

/// Enumerates connected Win32 monitors as `MonitorRect` entries.
pub fn enumerate_monitors() -> Vec<MonitorRect> {
    let mut collected: Vec<(bool, MonitorRect)> = Vec::new();
    let ptr = &mut collected as *mut Vec<(bool, MonitorRect)>;

    // SAFETY: `EnumDisplayMonitors` synchronously invokes `enum_monitor_cb` with valid `LPARAM` pointing to `collected`.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(enum_monitor_cb), LPARAM(ptr as isize));
    }

    let mut monitors = sort_monitors_primary_first(&mut collected);
    if monitors.is_empty()
        && let Ok(fallback) = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0)
    {
        monitors.push(fallback);
    }
    monitors
}

#[derive(Debug, Default, Clone, Copy)]
/// Windows display probe backed by `EnumDisplayMonitors`.
pub struct WindowsDisplayProbe;

impl crate::traits::DisplayProbe for WindowsDisplayProbe {
    fn enumerate_monitors(&self) -> Vec<MonitorRect> {
        enumerate_monitors()
    }
}

/// Computes the bounding virtual-desktop `MonitorRect` spanning all connected displays (`AllMonitors` mode).
pub fn virtual_desktop_rect(monitors: &[MonitorRect]) -> MonitorRect {
    if monitors.is_empty() {
        return MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
    }
    if monitors.len() == 1 {
        return monitors[0];
    }
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    let primary_scale = monitors[0].dpi_scale;
    for m in monitors {
        min_x = min_x.min(m.phys_x);
        min_y = min_y.min(m.phys_y);
        max_x = max_x.max(
            m.phys_x
                .saturating_add(m.physical_width().min(i32::MAX as u32) as i32),
        );
        max_y = max_y.max(
            m.phys_y
                .saturating_add(m.physical_height().min(i32::MAX as u32) as i32),
        );
    }
    let phys_w = (max_x.saturating_sub(min_x)).clamp(1, 16_384) as u32;
    let phys_h = (max_y.saturating_sub(min_y)).clamp(1, 16_384) as u32;
    let scale = if primary_scale.is_finite() {
        primary_scale.clamp(0.5, 8.0)
    } else {
        1.0
    };
    let dip_x = ((min_x as f32) / scale).round() as i32;
    let dip_y = ((min_y as f32) / scale).round() as i32;
    let dip_w = ((phys_w as f32) / scale).round().max(1.0) as u32;
    let dip_h = ((phys_h as f32) / scale).round().max(1.0) as u32;
    let max_hz = monitors
        .iter()
        .map(|m| m.refresh_rate_hz)
        .filter(|&hz| hz >= 30)
        .max()
        .unwrap_or(60);
    MonitorRect::with_physical_bounds(
        MonitorId(0),
        dip_x,
        dip_y,
        dip_w,
        dip_h,
        min_x,
        min_y,
        phys_w,
        phys_h,
        scale,
    )
    .map(|rect| rect.with_refresh_rate_hz(max_hz).unwrap_or(rect))
    .unwrap_or(monitors[0])
}

/// Returns the index into `monitors` containing `(px, py)` in physical screen pixels, defaulting to `0`.
pub fn active_monitor_index_for_point(monitors: &[MonitorRect], px: i32, py: i32) -> usize {
    for (idx, m) in monitors.iter().enumerate() {
        let right = m
            .phys_x
            .saturating_add(m.physical_width().min(i32::MAX as u32) as i32);
        let bottom = m
            .phys_y
            .saturating_add(m.physical_height().min(i32::MAX as u32) as i32);
        if px >= m.phys_x && px < right && py >= m.phys_y && py < bottom {
            return idx;
        }
    }
    0
}

/// Returns the monitor index currently under the Win32 cursor (`ActiveMonitor` mode).
pub fn active_monitor_index_for_cursor(monitors: &[MonitorRect]) -> usize {
    if monitors.len() <= 1 {
        return 0;
    }
    let mut pt = POINT::default();
    // SAFETY: Querying OS cursor position into stack-allocated `POINT`.
    if unsafe { GetCursorPos(&mut pt) }.is_ok() {
        active_monitor_index_for_point(monitors, pt.x, pt.y)
    } else {
        0
    }
}

/// Queries the OS work-area rectangle `(x, y, w, h)` in physical pixels for `monitor`
/// (excluding the Windows taskbar / docked bars), falling back to full monitor bounds.
pub fn work_rect_for_monitor(monitor: &MonitorRect) -> (i32, i32, u32, u32) {
    let fallback = (
        monitor.phys_x,
        monitor.phys_y,
        monitor.physical_width(),
        monitor.physical_height(),
    );
    let center_x = monitor
        .phys_x
        .saturating_add((monitor.physical_width() / 2).min(i32::MAX as u32) as i32);
    let center_y = monitor
        .phys_y
        .saturating_add((monitor.physical_height() / 2).min(i32::MAX as u32) as i32);
    let pt = POINT {
        x: center_x,
        y: center_y,
    };
    // SAFETY: Querying nearest HMONITOR and its `rcWork` rectangle via Win32 GDI APIs.
    unsafe {
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        if hmon.is_invalid() {
            return fallback;
        }
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info.monitorInfo).as_bool() {
            let wr = info.monitorInfo.rcWork;
            let w = wr.right.saturating_sub(wr.left);
            let h = wr.bottom.saturating_sub(wr.top);
            if w > 0 && h > 0 {
                return (wr.left, wr.top, w as u32, h as u32);
            }
        }
    }
    fallback
}

/// Resolves the geometry of the monitor currently containing `hwnd`,
/// keeping `fallback.id` (callers track identity separately). Used after
/// drags across monitors so work-rect math never uses the previous
/// monitor's geometry (#196).
pub(crate) fn monitor_for_hwnd(hwnd: HWND, fallback: MonitorRect) -> MonitorRect {
    // SAFETY: Querying nearest HMONITOR and effective DPI for the window's current position.
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if hmon.is_invalid() {
            return fallback;
        }
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(hmon, &mut info.monitorInfo).as_bool() {
            return fallback;
        }
        let mut dx = 96u32;
        let mut dy = 96u32;
        let scale = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok() && dx > 0
        {
            (dx as f32 / 96.0).clamp(0.5, 8.0)
        } else {
            fallback.dpi_scale
        };
        let r = info.monitorInfo.rcMonitor;
        let phys_w = r.right.saturating_sub(r.left).max(1) as u32;
        let phys_h = r.bottom.saturating_sub(r.top).max(1) as u32;
        let dip_x = ((r.left as f32) / scale).round() as i32;
        let dip_y = ((r.top as f32) / scale).round() as i32;
        let dip_w = ((phys_w as f32) / scale).round().max(1.0) as u32;
        let dip_h = ((phys_h as f32) / scale).round().max(1.0) as u32;
        MonitorRect::with_physical_bounds(
            MonitorId(fallback.id.0),
            dip_x,
            dip_y,
            dip_w,
            dip_h,
            r.left,
            r.top,
            phys_w,
            phys_h,
            scale,
        )
        .unwrap_or(fallback)
    }
}

pub(crate) fn monitor_rect_from_win32_rect(
    id: MonitorId,
    r: RECT,
    scale: f32,
) -> Option<MonitorRect> {
    let phys_w = r.right.saturating_sub(r.left).max(1) as u32;
    let phys_h = r.bottom.saturating_sub(r.top).max(1) as u32;
    let dip_x = ((r.left as f32) / scale).round() as i32;
    let dip_y = ((r.top as f32) / scale).round() as i32;
    let dip_w = ((phys_w as f32) / scale).round().max(1.0) as u32;
    let dip_h = ((phys_h as f32) / scale).round().max(1.0) as u32;
    MonitorRect::with_physical_bounds(
        id, dip_x, dip_y, dip_w, dip_h, r.left, r.top, phys_w, phys_h, scale,
    )
    .ok()
}

unsafe extern "system" fn enum_monitor_cb(
    hmon: HMONITOR,
    _hdc: HDC,
    _rc: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    catch_panic(
        "monitor",
        || {
            let vec_ptr = lparam.0 as *mut Vec<(bool, MonitorRect)>;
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
                let _ =
                    unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
                let scale = (dpi_x.max(96) as f32) / 96.0;
                let r = info.monitorInfo.rcMonitor;
                let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
                let id = MonitorId((out.len() as u32) + 1);
                let mut dm = DEVMODEW {
                    dmSize: size_of::<DEVMODEW>() as u16,
                    ..Default::default()
                };
                // SAFETY: `info.szDevice` is NUL-terminated by `GetMonitorInfoW`; `dm.dmSize` is initialized.
                let hz = if unsafe {
                    EnumDisplaySettingsW(
                        PCWSTR(info.szDevice.as_ptr()),
                        ENUM_CURRENT_SETTINGS,
                        &mut dm,
                    )
                }
                .as_bool()
                {
                    normalize_win32_refresh_hz(dm.dmDisplayFrequency)
                } else {
                    60
                };
                if let Some(rect) = monitor_rect_from_win32_rect(id, r, scale) {
                    out.push((is_primary, rect.with_refresh_rate_hz(hz).unwrap_or(rect)));
                }
            }
            BOOL(1)
        },
        || BOOL(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_monitors_places_primary_first_and_preserves_physical_origin() {
        let sec_left =
            MonitorRect::with_physical_origin(MonitorId(1), -1920, 0, -1920, 0, 1920, 1080, 1.0)
                .unwrap();
        let primary =
            MonitorRect::with_physical_origin(MonitorId(2), 0, 0, 0, 0, 1920, 1200, 1.5).unwrap();
        let sec_right =
            MonitorRect::with_physical_origin(MonitorId(3), 1920, 0, 2880, 0, 2560, 1440, 1.25)
                .unwrap();

        let mut entries = vec![(false, sec_left), (true, primary), (false, sec_right)];
        let sorted = sort_monitors_primary_first(&mut entries);

        assert_eq!(sorted.len(), 3);
        assert_eq!(sorted[0].id, MonitorId(1));
        assert_eq!(sorted[0].dpi_scale, 1.5);
        assert_eq!(sorted[0].phys_x, 0);
        assert_eq!(sorted[1].id, MonitorId(2));
        assert_eq!(sorted[1].phys_x, -1920);
        assert_eq!(sorted[2].id, MonitorId(3));
        assert_eq!(sorted[2].phys_x, 2880);
    }

    #[test]
    fn mixed_dpi_physical_origin_never_drifts() {
        // Secondary 125% monitor sitting right of a 150% primary (2880px physical)
        let m = MonitorRect::with_physical_origin(MonitorId(2), 2304, 0, 2880, 0, 1536, 864, 1.25)
            .unwrap();
        assert_eq!(m.phys_x, 2880);
        assert_eq!(m.physical_width(), 1920);
        assert_eq!(m.physical_height(), 1080);
    }

    #[test]
    fn sort_monitors_handles_empty_no_primary_and_negative_y() {
        let mut empty: Vec<(bool, MonitorRect)> = Vec::new();
        assert!(sort_monitors_primary_first(&mut empty).is_empty());

        let m_top =
            MonitorRect::with_physical_origin(MonitorId(9), 0, -1080, 0, -1080, 1920, 1080, 1.0)
                .unwrap();
        let m_bot =
            MonitorRect::with_physical_origin(MonitorId(4), 0, 0, 0, 0, 2560, 1440, 1.5).unwrap();
        let mut no_primary = vec![(false, m_top), (false, m_bot)];
        let sorted_no_primary = sort_monitors_primary_first(&mut no_primary);
        assert_eq!(sorted_no_primary.len(), 2);
        assert_eq!(sorted_no_primary[0].id, MonitorId(1));
        assert_eq!(sorted_no_primary[0].phys_y, -1080);
        assert_eq!(sorted_no_primary[1].id, MonitorId(2));
        assert_eq!(sorted_no_primary[1].phys_y, 0);

        let mut with_neg_y_secondary = vec![(false, m_top), (true, m_bot)];
        let sorted = sort_monitors_primary_first(&mut with_neg_y_secondary);
        assert_eq!(sorted[0].phys_y, 0);
        assert_eq!(sorted[0].id, MonitorId(1));
        assert_eq!(sorted[1].phys_y, -1080);
        assert_eq!(sorted[1].id, MonitorId(2));
    }

    #[test]
    fn enumerate_monitors_returns_valid_non_empty_list() {
        let mons = enumerate_monitors();
        assert!(!mons.is_empty());
        for (idx, m) in mons.iter().enumerate() {
            assert_eq!(m.id, MonitorId((idx as u32) + 1));
            assert!(m.width > 0 && m.height > 0);
            assert!(m.dpi_scale.is_finite() && (0.25..=8.0).contains(&m.dpi_scale));
        }
    }

    #[test]
    fn win32_rect_preserves_exact_physical_bounds_at_175_percent_dpi() {
        // ASUS Zenbook S 14: 2880x1800 @ 175% DPI (168 DPI)
        let rc = RECT {
            left: 0,
            top: 0,
            right: 2880,
            bottom: 1800,
        };
        let m = monitor_rect_from_win32_rect(MonitorId(1), rc, 1.75)
            .expect("Zenbook 2880x1800 @ 1.75x should build");
        assert_eq!(m.phys_width, 2880);
        assert_eq!(m.phys_height, 1800);
        assert_eq!(m.physical_width(), 2880);
        assert_eq!(m.physical_height(), 1800);
        assert_eq!(m.width, 1646);
        assert_eq!(m.height, 1029);

        // Secondary fractional-DPI monitor with non-zero negative physical origin
        let sec = RECT {
            left: -2560,
            top: 120,
            right: 0,
            bottom: 1560,
        };
        let m_sec = monitor_rect_from_win32_rect(MonitorId(2), sec, 1.25).unwrap();
        assert_eq!(m_sec.phys_x, -2560);
        assert_eq!(m_sec.phys_y, 120);
        assert_eq!(m_sec.phys_width, 2560);
        assert_eq!(m_sec.phys_height, 1440);
        assert_eq!(m_sec.physical_width(), 2560);
        assert_eq!(m_sec.physical_height(), 1440);
    }

    #[test]
    fn work_rect_and_inverted_rect_saturate_cleanly() {
        let inverted = RECT {
            left: 100,
            top: 200,
            right: -50,
            bottom: 100,
        };
        let m = monitor_rect_from_win32_rect(MonitorId(1), inverted, 1.0).unwrap();
        assert_eq!(m.physical_width(), 1);
        assert_eq!(m.physical_height(), 1);

        let mons = enumerate_monitors();
        let (wx, wy, ww, wh) = work_rect_for_monitor(&mons[0]);
        assert!(ww > 0 && wh > 0);
        assert!(ww <= mons[0].physical_width() && wh <= mons[0].physical_height());
        let _ = (wx, wy);
    }

    #[test]
    fn enum_monitor_cb_rejects_null_lparam_safely() {
        // SAFETY: Testing null LPARAM guard inside `enum_monitor_cb`.
        let res = unsafe {
            enum_monitor_cb(
                HMONITOR::default(),
                HDC::default(),
                std::ptr::null_mut(),
                LPARAM(0),
            )
        };
        assert_eq!(res, BOOL(0));
    }

    #[test]
    fn virtual_desktop_rect_and_point_hit_test_cover_multi_monitor_layouts() {
        let m1 = MonitorRect::with_physical_bounds(
            MonitorId(1),
            0,
            0,
            1920,
            1080,
            0,
            0,
            1920,
            1080,
            1.0,
        )
        .unwrap();
        let m2 = MonitorRect::with_physical_bounds(
            MonitorId(2),
            -2560,
            0,
            2560,
            1440,
            -2560,
            0,
            2560,
            1440,
            1.0,
        )
        .unwrap();
        let mons = [
            m1.with_refresh_rate_hz(60).unwrap(),
            m2.with_refresh_rate_hz(240).unwrap(),
        ];
        let vd = virtual_desktop_rect(&mons);
        assert_eq!(vd.phys_x, -2560);
        assert_eq!(vd.phys_y, 0);
        assert_eq!(vd.physical_width(), 4480);
        assert_eq!(vd.physical_height(), 1440);
        assert_eq!(vd.refresh_rate_hz, 240);

        assert_eq!(active_monitor_index_for_point(&mons, 500, 500), 0);
        assert_eq!(active_monitor_index_for_point(&mons, -1200, 700), 1);
        assert_eq!(active_monitor_index_for_point(&mons, 9999, 9999), 0);

        assert_eq!(normalize_win32_refresh_hz(0), 60);
        assert_eq!(normalize_win32_refresh_hz(1), 60);
        assert_eq!(normalize_win32_refresh_hz(60), 60);
        assert_eq!(normalize_win32_refresh_hz(144), 144);
        assert_eq!(normalize_win32_refresh_hz(240), 240);
        assert_eq!(normalize_win32_refresh_hz(360), 360);
        assert_eq!(normalize_win32_refresh_hz(480), 480);
        assert_eq!(normalize_win32_refresh_hz(2_500), 1_000);
    }
}
