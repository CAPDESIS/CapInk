use capink_core::{MonitorRect, PenButton, PointSample, PointerPhase, PointerSource};
use std::ffi::c_void;
use std::sync::OnceLock;
use windows::Win32::Foundation::{FreeLibrary, HMODULE, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
pub use windows::Win32::UI::Input::Pointer::POINTER_PEN_INFO;
use windows::Win32::UI::Input::Pointer::{
    GetPointerInfo, GetPointerPenInfo, GetPointerPenInfoHistory, POINTER_FLAG_DOWN,
    POINTER_FLAG_INCONTACT, POINTER_FLAG_UP, POINTER_INFO,
};
use windows::Win32::UI::WindowsAndMessaging::{PT_MOUSE, PT_PEN, PT_TOUCH};
use windows::core::{s, w};

/// Win32 `PEN_FLAG_*` constants per `winuser.h`.
const PEN_FLAG_BARREL: u32 = 0x0000_0001;
const PEN_FLAG_INVERTED: u32 = 0x0000_0002;
const PEN_FLAG_ERASER: u32 = 0x0000_0004;

/// Win32 `PEN_MASK_*` constants per `winuser.h`.
const PEN_MASK_PRESSURE: u32 = 0x0000_0001;
const PEN_MASK_TILT_X: u32 = 0x0000_0004;
const PEN_MASK_TILT_Y: u32 = 0x0000_0008;

/// Wintab32 window messages (`wintab.h`).
pub const WT_PACKET: u32 = 0x7FF0;
/// Wintab proximity window message identifier (`WT_PROXIMITY`).
pub const WT_PROXIMITY: u32 = 0x7FF5;

const WTI_DEFCONTEXT: u32 = 3;
const WTI_DEFSYSCTX: u32 = 4;
const WTI_DEVICES: u32 = 100;
const DVC_NPRESSURE: u32 = 15;

const CXO_SYSTEM: u32 = 0x0001;
const CXO_MESSAGES: u32 = 0x0004;

const PK_STATUS: u32 = 0x0002;
const PK_CURSOR: u32 = 0x0020;
const PK_BUTTONS: u32 = 0x0040;
const PK_X: u32 = 0x0080;
const PK_Y: u32 = 0x0100;
const PK_NORMAL_PRESSURE: u32 = 0x0400;
const PK_ORIENTATION: u32 = 0x1000;

const TPS_INVERT: u32 = 0x0010;

static QPC_FREQ: OnceLock<u64> = OnceLock::new();

fn qpc_frequency() -> u64 {
    *QPC_FREQ.get_or_init(|| {
        let mut freq: i64 = 0;
        // SAFETY: Querying system QPC frequency into a valid stack `i64`.
        let ok = unsafe { QueryPerformanceFrequency(&mut freq) }.is_ok();
        if ok && freq > 0 {
            freq as u64
        } else {
            10_000_000
        }
    })
}

/// Converts a hardware `QueryPerformanceCounter` tick count to monotonic microseconds.
pub fn qpc_to_us(perf_count: u64) -> u64 {
    let freq = qpc_frequency().max(1);
    ((u128::from(perf_count) * 1_000_000) / u128::from(freq)) as u64
}

/// Returns the current monotonic timestamp in microseconds using `QueryPerformanceCounter`.
pub fn qpc_now_us() -> u64 {
    let mut counter: i64 = 0;
    // SAFETY: Querying system QPC counter into a valid stack `i64`.
    if unsafe { QueryPerformanceCounter(&mut counter) }.is_ok() && counter > 0 {
        qpc_to_us(counter as u64)
    } else {
        0
    }
}

#[derive(Debug, Clone)]
/// Normalized pointer/stylus input sample decoded from Win32 or Wintab.
pub struct DecodedPointer {
    /// Input API source that produced this sample.
    pub source: PointerSource,
    /// Active stylus or mouse button.
    pub button: PenButton,
    /// Transition phase (down, move, up, cancel).
    pub phase: PointerPhase,
    /// Position, pressure, tilt, and timestamp payload.
    pub sample: PointSample,
    /// Whether the pointer is hovering without contact.
    pub is_hover: bool,
}

/// Safe dynamic probe/loader for `Wintab32.dll` (Wacom/Huion fallback when Windows Ink is disabled).
pub struct WintabLoader;

impl WintabLoader {
    /// Returns whether `Wintab32.dll` is available in the system search path.
    pub fn is_present() -> bool {
        // SAFETY: Probing whether `Wintab32.dll` exists in System32 and releasing it immediately.
        unsafe {
            match LoadLibraryExW(w!("Wintab32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) {
                Ok(hmod) => {
                    let _ = FreeLibrary(hmod);
                    true
                }
                Err(_) => false,
            }
        }
    }
}

type Hctx = *mut c_void;
type FnWtInfoW = unsafe extern "system" fn(u32, u32, *mut c_void) -> u32;
type FnWtOpenW = unsafe extern "system" fn(HWND, *mut LogContextW, i32) -> Hctx;
type FnWtPacket = unsafe extern "system" fn(Hctx, u32, *mut c_void) -> i32;
type FnWtClose = unsafe extern "system" fn(Hctx) -> i32;
type FnWtOverlap = unsafe extern "system" fn(Hctx, i32) -> i32;
type FnWtSetW = unsafe extern "system" fn(Hctx, *mut LogContextW) -> i32;

/// Returns `true` if a `WT_PROXIMITY` (`0x7FF5`) `lparam` indicates the stylus is entering proximity,
/// or `false` when the stylus leaves proximity (`LOWORD(lParam) == 0`).
#[inline]
pub fn is_wintab_proximity_entering(lparam: LPARAM) -> bool {
    (lparam.0 & 0xFFFF) != 0
}

#[repr(C)]
#[derive(Clone, Copy)]
struct LogContextW {
    lc_name: [u16; 40],
    lc_options: u32,
    lc_status: u32,
    lc_locks: u32,
    lc_msg_base: u32,
    lc_device: u32,
    lc_pkt_rate: u32,
    lc_pkt_data: u32,
    lc_pkt_mode: u32,
    lc_move_mask: u32,
    lc_btn_dn_mask: u32,
    lc_btn_up_mask: u32,
    lc_in_org_x: i32,
    lc_in_org_y: i32,
    lc_in_org_z: i32,
    lc_in_ext_x: i32,
    lc_in_ext_y: i32,
    lc_in_ext_z: i32,
    lc_out_org_x: i32,
    lc_out_org_y: i32,
    lc_out_org_z: i32,
    lc_out_ext_x: i32,
    lc_out_ext_y: i32,
    lc_out_ext_z: i32,
    lc_sens_x: u32,
    lc_sens_y: u32,
    lc_sens_z: u32,
    lc_sys_mode: i32,
    lc_sys_org_x: i32,
    lc_sys_org_y: i32,
    lc_sys_ext_x: i32,
    lc_sys_ext_y: i32,
    lc_sys_sens_x: u32,
    lc_sys_sens_y: u32,
}

impl Default for LogContextW {
    fn default() -> Self {
        Self {
            lc_name: [0; 40],
            lc_options: 0,
            lc_status: 0,
            lc_locks: 0,
            lc_msg_base: 0,
            lc_device: 0,
            lc_pkt_rate: 0,
            lc_pkt_data: 0,
            lc_pkt_mode: 0,
            lc_move_mask: 0,
            lc_btn_dn_mask: 0,
            lc_btn_up_mask: 0,
            lc_in_org_x: 0,
            lc_in_org_y: 0,
            lc_in_org_z: 0,
            lc_in_ext_x: 0,
            lc_in_ext_y: 0,
            lc_in_ext_z: 0,
            lc_out_org_x: 0,
            lc_out_org_y: 0,
            lc_out_org_z: 0,
            lc_out_ext_x: 0,
            lc_out_ext_y: 0,
            lc_out_ext_z: 0,
            lc_sens_x: 0,
            lc_sens_y: 0,
            lc_sens_z: 0,
            lc_sys_mode: 0,
            lc_sys_org_x: 0,
            lc_sys_org_y: 0,
            lc_sys_ext_x: 0,
            lc_sys_ext_y: 0,
            lc_sys_sens_x: 0,
            lc_sys_sens_y: 0,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct WintabAxis {
    ax_min: i32,
    ax_max: i32,
    ax_units: u32,
    ax_resolution: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct WintabOrientation {
    or_azimuth: i32,
    or_altitude: i32,
    or_twist: i32,
}

/// Packet layout matching `PK_STATUS | PK_CURSOR | PK_BUTTONS | PK_X | PK_Y | PK_NORMAL_PRESSURE | PK_ORIENTATION`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct WintabPacket {
    pk_status: u32,
    pk_cursor: u32,
    pk_buttons: u32,
    pk_x: i32,
    pk_y: i32,
    pk_normal_pressure: u32,
    pk_orientation: WintabOrientation,
}

#[inline]
fn apply_monitor_to_log_context(lc: &mut LogContextW, mon: MonitorRect) {
    let pw = mon.physical_width().min(i32::MAX as u32) as i32;
    let ph = mon.physical_height().min(i32::MAX as u32) as i32;
    lc.lc_out_org_x = mon.phys_x;
    lc.lc_out_org_y = mon.phys_y;
    lc.lc_out_ext_x = pw;
    lc.lc_out_ext_y = -ph;
    lc.lc_sys_org_x = mon.phys_x;
    lc.lc_sys_org_y = mon.phys_y;
    lc.lc_sys_ext_x = pw;
    lc.lc_sys_ext_y = ph;
}

/// Queries `WTInfoW` safely by checking the driver-reported byte size before writing into `out`.
///
/// # Safety
/// Caller must pass a valid `WTInfoW` function pointer from an active `Wintab32.dll` module.
unsafe fn query_wt_info_checked<T>(wt_info: FnWtInfoW, cat: u32, idx: u32, out: &mut T) -> bool {
    // SAFETY: Querying required struct size with null output pointer, then filling `out` only
    // when the reported size fits within `1..=size_of::<T>()`.
    unsafe {
        let req = wt_info(cat, idx, std::ptr::null_mut()) as usize;
        if !(1..=std::mem::size_of::<T>()).contains(&req) {
            return false;
        }
        let copied = wt_info(cat, idx, (out as *mut T).cast()) as usize;
        copied > 0 && copied <= std::mem::size_of::<T>()
    }
}

/// Dynamic Wintab32 tablet context loaded at runtime via `LoadLibraryExW` / `GetProcAddress` (zero static link).
pub struct WintabContext {
    module: HMODULE,
    hctx: Hctx,
    wt_packet: FnWtPacket,
    wt_close: FnWtClose,
    wt_overlap: FnWtOverlap,
    wt_set: Option<FnWtSetW>,
    lc: LogContextW,
    explicit_output_rect: bool,
    sys_mode: bool,
    out_org_x: i32,
    out_org_y: i32,
    out_ext_x: i32,
    out_ext_y: i32,
    pressure_min: i32,
    pressure_max: i32,
    prev_tip_down: bool,
}

impl WintabContext {
    /// Opens a live Wintab32 context attached to `hwnd` using default Wintab output extents.
    pub fn open(hwnd: HWND) -> Option<Self> {
        Self::open_internal(hwnd, None)
    }

    /// Opens a live Wintab32 context mapped cleanly to `mon`'s physical pixel origin and top-down bounds.
    pub fn open_for_monitor(hwnd: HWND, mon: MonitorRect) -> Option<Self> {
        Self::open_internal(hwnd, Some(mon))
    }

    fn open_internal(hwnd: HWND, target_mon: Option<MonitorRect>) -> Option<Self> {
        // SAFETY: Dynamically loading `Wintab32.dll` from System32 and resolving standard Wintab API symbols.
        unsafe {
            let module =
                LoadLibraryExW(w!("Wintab32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;

            let wt_info = match GetProcAddress(module, s!("WTInfoW")) {
                Some(f) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, FnWtInfoW>(f)
                }
                None => {
                    let _ = FreeLibrary(module);
                    return None;
                }
            };
            let wt_open = match GetProcAddress(module, s!("WTOpenW")) {
                Some(f) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, FnWtOpenW>(f)
                }
                None => {
                    let _ = FreeLibrary(module);
                    return None;
                }
            };
            let wt_packet = match GetProcAddress(module, s!("WTPacket")) {
                Some(f) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, FnWtPacket>(f)
                }
                None => {
                    let _ = FreeLibrary(module);
                    return None;
                }
            };
            let wt_close = match GetProcAddress(module, s!("WTClose")) {
                Some(f) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, FnWtClose>(f)
                }
                None => {
                    let _ = FreeLibrary(module);
                    return None;
                }
            };
            let wt_overlap = match GetProcAddress(module, s!("WTOverlap")) {
                Some(f) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, FnWtOverlap>(f)
                }
                None => {
                    let _ = FreeLibrary(module);
                    return None;
                }
            };
            let wt_set = GetProcAddress(module, s!("WTSetW"))
                .map(|f| std::mem::transmute::<unsafe extern "system" fn() -> isize, FnWtSetW>(f));

            let mut lc = LogContextW::default();
            let got_lc = query_wt_info_checked(wt_info, WTI_DEFSYSCTX, 0, &mut lc)
                || query_wt_info_checked(wt_info, WTI_DEFCONTEXT, 0, &mut lc);
            if !got_lc {
                let _ = FreeLibrary(module);
                return None;
            }

            let pkt_mask = PK_STATUS
                | PK_CURSOR
                | PK_BUTTONS
                | PK_X
                | PK_Y
                | PK_NORMAL_PRESSURE
                | PK_ORIENTATION;
            lc.lc_options |= CXO_MESSAGES | CXO_SYSTEM;
            lc.lc_pkt_data = pkt_mask;
            lc.lc_pkt_mode = 0; // Absolute mode for all packet fields
            lc.lc_move_mask = pkt_mask;
            lc.lc_btn_dn_mask = !0;
            lc.lc_btn_up_mask = !0;

            let explicit_output_rect = if let Some(mon) = target_mon {
                lc.lc_sys_mode = 0;
                apply_monitor_to_log_context(&mut lc, mon);
                true
            } else {
                false
            };

            let dev_cat = if lc.lc_device == u32::MAX {
                WTI_DEVICES
            } else {
                WTI_DEVICES.saturating_add(lc.lc_device)
            };
            let mut pressure_axis = WintabAxis::default();
            let got_pressure =
                query_wt_info_checked(wt_info, dev_cat, DVC_NPRESSURE, &mut pressure_axis);
            let (pressure_min, pressure_max) =
                if got_pressure && pressure_axis.ax_max > pressure_axis.ax_min {
                    (pressure_axis.ax_min, pressure_axis.ax_max)
                } else {
                    (0, 1023)
                };

            let hctx = wt_open(hwnd, &mut lc, 1);
            if hctx.is_null() {
                let _ = FreeLibrary(module);
                return None;
            }
            if lc.lc_pkt_data != pkt_mask {
                let _ = wt_close(hctx);
                let _ = FreeLibrary(module);
                return None;
            }

            if let Some(mon) = target_mon {
                // Re-anchor explicit monitor rect in case driver returned a modified struct.
                apply_monitor_to_log_context(&mut lc, mon);
            }

            Some(Self {
                module,
                hctx,
                wt_packet,
                wt_close,
                wt_overlap,
                wt_set,
                lc,
                explicit_output_rect,
                sys_mode: lc.lc_sys_mode != 0,
                out_org_x: lc.lc_out_org_x,
                out_org_y: lc.lc_out_org_y,
                out_ext_x: lc.lc_out_ext_x,
                out_ext_y: lc.lc_out_ext_y,
                pressure_min,
                pressure_max,
                prev_tip_down: false,
            })
        }
    }

    /// Updates Wintab output extents via `WTSetW` when switching monitors or DPI.
    pub fn update_output_rect(&mut self, mon: MonitorRect) {
        apply_monitor_to_log_context(&mut self.lc, mon);
        self.lc.lc_sys_mode = 0;
        self.explicit_output_rect = true;
        self.sys_mode = false;
        self.out_org_x = self.lc.lc_out_org_x;
        self.out_org_y = self.lc.lc_out_org_y;
        self.out_ext_x = self.lc.lc_out_ext_x;
        self.out_ext_y = self.lc.lc_out_ext_y;

        if !self.hctx.is_null()
            && let Some(wt_set) = self.wt_set
        {
            // SAFETY: Updating active Wintab context output rectangle via `WTSetW`.
            unsafe {
                let _ = wt_set(self.hctx, &mut self.lc);
            }
        }
    }

    /// Resets cached tip-down state when the stylus leaves proximity.
    pub fn reset_tip_state(&mut self) {
        self.prev_tip_down = false;
    }

    /// Brings or removes this Wintab context at the top of the tablet packet overlap order.
    pub fn set_overlap(&self, to_top: bool) {
        if !self.hctx.is_null() {
            // SAFETY: Valid `HCTX` opened by `WTOpenW`.
            unsafe {
                let _ = (self.wt_overlap)(self.hctx, i32::from(to_top));
            }
        }
    }

    /// Decodes a `WT_PACKET` (`0x7FF0`) Windows message into a normalized `DecodedPointer`.
    pub fn decode_packet(
        &mut self,
        hwnd: HWND,
        monitor: MonitorRect,
        wparam: WPARAM,
        lparam: LPARAM,
        timestamp_us: u64,
    ) -> Option<DecodedPointer> {
        let packet_hctx = lparam.0 as Hctx;
        if packet_hctx != self.hctx {
            return None;
        }
        let serial = wparam.0 as u32;
        let mut pkt = WintabPacket::default();
        // SAFETY: Valid `HCTX` and stack `WintabPacket` buffer matching `lcPktData`.
        let ok =
            unsafe { (self.wt_packet)(self.hctx, serial, (&mut pkt as *mut WintabPacket).cast()) };
        if ok == 0 {
            return None;
        }

        let (nx, ny) = if self.explicit_output_rect || !self.sys_mode {
            normalize_wintab_xy(
                pkt.pk_x,
                pkt.pk_y,
                self.out_org_x,
                self.out_org_y,
                self.out_ext_x,
                self.out_ext_y,
            )
        } else {
            let mut pt = POINT {
                x: pkt.pk_x,
                y: pkt.pk_y,
            };
            // SAFETY: Converting screen coordinates from system-mode Wintab packet to `hwnd` client area.
            let _ = unsafe { ScreenToClient(hwnd, &mut pt) };
            (
                (pt.x as f32 / monitor.physical_width() as f32).clamp(0.0, 1.0),
                (pt.y as f32 / monitor.physical_height() as f32).clamp(0.0, 1.0),
            )
        };

        let decoded = decode_wintab_packet_fields(
            pkt,
            nx,
            ny,
            self.pressure_min,
            self.pressure_max,
            self.prev_tip_down,
            timestamp_us,
        );
        self.prev_tip_down = (pkt.pk_buttons & 0x01) != 0
            || i64::from(pkt.pk_normal_pressure) > i64::from(self.pressure_min);
        Some(decoded)
    }
}

impl Drop for WintabContext {
    fn drop(&mut self) {
        // SAFETY: Closing active Wintab context before freeing `Wintab32.dll`.
        unsafe {
            if !self.hctx.is_null() {
                let _ = (self.wt_close)(self.hctx);
                self.hctx = std::ptr::null_mut();
            }
            if !self.module.is_invalid() {
                let _ = FreeLibrary(self.module);
            }
        }
    }
}

fn normalize_wintab_xy(
    pk_x: i32,
    pk_y: i32,
    org_x: i32,
    org_y: i32,
    ext_x: i32,
    ext_y: i32,
) -> (f32, f32) {
    let w = ext_x.unsigned_abs().max(1) as f32;
    let h = ext_y.unsigned_abs().max(1) as f32;
    let dx = (pk_x as i64 - org_x as i64) as f32;
    let dy = (pk_y as i64 - org_y as i64) as f32;
    let nx = if ext_x >= 0 { dx / w } else { 1.0 - dx / w };
    let ny = if ext_y < 0 { dy / h } else { 1.0 - dy / h };
    (nx.clamp(0.0, 1.0), ny.clamp(0.0, 1.0))
}

fn wintab_orientation_to_tilt(orient: WintabOrientation) -> (f32, f32) {
    if orient.or_azimuth == 0 && orient.or_altitude == 0 {
        return (0.0, 0.0);
    }
    let alt_deg = (orient.or_altitude.unsigned_abs() as f32 / 10.0).clamp(0.0, 90.0);
    let tilt_mag = 90.0 - alt_deg;
    let az_rad = (orient.or_azimuth as f32 / 10.0).to_radians();
    let tilt_x = (tilt_mag * az_rad.sin()).clamp(-90.0, 90.0);
    let tilt_y = (-tilt_mag * az_rad.cos()).clamp(-90.0, 90.0);
    (tilt_x, tilt_y)
}

fn decode_wintab_packet_fields(
    pkt: WintabPacket,
    nx: f32,
    ny: f32,
    pressure_min: i32,
    pressure_max: i32,
    prev_tip_down: bool,
    timestamp_us: u64,
) -> DecodedPointer {
    let span = (i64::from(pressure_max) - i64::from(pressure_min)).max(1) as f32;
    let raw_p = (i64::from(pkt.pk_normal_pressure) - i64::from(pressure_min)) as f32 / span;
    let pressure = raw_p.clamp(0.05, 1.0);

    let tip_down =
        (pkt.pk_buttons & 0x01) != 0 || i64::from(pkt.pk_normal_pressure) > i64::from(pressure_min);
    let (phase, is_hover) = match (prev_tip_down, tip_down) {
        (false, true) => (PointerPhase::Down, false),
        (true, true) => (PointerPhase::Move, false),
        (true, false) => (PointerPhase::Up, false),
        (false, false) => (PointerPhase::Move, true),
    };

    let button = if (pkt.pk_status & TPS_INVERT) != 0 {
        PenButton::EraserTip
    } else if (pkt.pk_buttons & 0x02) != 0 {
        PenButton::Barrel
    } else {
        PenButton::Primary
    };

    let (tilt_x, tilt_y) = wintab_orientation_to_tilt(pkt.pk_orientation);
    let sample = PointSample::new(nx, ny, pressure, timestamp_us).with_tilt(tilt_x, tilt_y);

    DecodedPointer {
        source: PointerSource::Pen,
        button,
        phase,
        sample,
        is_hover,
    }
}

#[inline]
fn decode_pen_pressure_and_button(
    pen_mask: u32,
    pen_flags: u32,
    raw_pressure: u32,
) -> (f32, PenButton) {
    let pressure = if (pen_mask & PEN_MASK_PRESSURE) != 0 {
        (raw_pressure as f32 / 1024.0).clamp(0.05, 1.0)
    } else {
        0.5
    };
    let button = if (pen_flags & (PEN_FLAG_ERASER | PEN_FLAG_INVERTED)) != 0 {
        PenButton::EraserTip
    } else if (pen_flags & PEN_FLAG_BARREL) != 0 {
        PenButton::Barrel
    } else {
        PenButton::Primary
    };
    (pressure, button)
}

#[inline]
fn resolve_phase_and_hover(
    pointer_flags: u32,
    fallback_phase: PointerPhase,
    is_newest: bool,
) -> (PointerPhase, bool) {
    let phase = if (pointer_flags & POINTER_FLAG_DOWN.0) != 0 {
        PointerPhase::Down
    } else if (pointer_flags & POINTER_FLAG_UP.0) != 0 {
        PointerPhase::Up
    } else if is_newest {
        fallback_phase
    } else {
        PointerPhase::Move
    };
    let in_contact = (pointer_flags & POINTER_FLAG_INCONTACT.0) != 0;
    let is_hover = !in_contact && !matches!(phase, PointerPhase::Down | PointerPhase::Up);
    (phase, is_hover)
}

fn pointer_timestamp_us(perf_count: u64, fallback_us: u64) -> u64 {
    if perf_count > 0 {
        qpc_to_us(perf_count)
    } else {
        fallback_us
    }
}

fn decode_single_pen_entry(
    hwnd: HWND,
    monitor: MonitorRect,
    pen: &POINTER_PEN_INFO,
    fallback_phase: PointerPhase,
    fallback_timestamp_us: u64,
    is_newest: bool,
) -> DecodedPointer {
    let mut pt = pen.pointerInfo.ptPixelLocation;
    // SAFETY: Converting screen coordinates to client surface coordinates of `hwnd`.
    let _ = unsafe { ScreenToClient(hwnd, &mut pt) };

    let nx = ((pt.x as f32) / (monitor.physical_width() as f32)).clamp(0.0, 1.0);
    let ny = ((pt.y as f32) / (monitor.physical_height() as f32)).clamp(0.0, 1.0);

    let (phase, is_hover) =
        resolve_phase_and_hover(pen.pointerInfo.pointerFlags.0, fallback_phase, is_newest);
    let (pressure, button) =
        decode_pen_pressure_and_button(pen.penMask, pen.penFlags, pen.pressure);
    let tilt_x = if (pen.penMask & PEN_MASK_TILT_X) != 0 {
        pen.tiltX as f32
    } else {
        0.0
    };
    let tilt_y = if (pen.penMask & PEN_MASK_TILT_Y) != 0 {
        pen.tiltY as f32
    } else {
        0.0
    };
    let ts = pointer_timestamp_us(pen.pointerInfo.PerformanceCount, fallback_timestamp_us);
    let sample = PointSample::new(nx, ny, pressure, ts).with_tilt(tilt_x, tilt_y);

    DecodedPointer {
        source: PointerSource::Pen,
        button,
        phase,
        sample,
        is_hover,
    }
}

/// Decodes `WM_POINTERDOWN`, `WM_POINTERUPDATE`, and `WM_POINTERUP` into `out`
/// (chronological oldest -> newest) using caller-owned scratch buffers for zero-allocation steady state.
#[allow(clippy::too_many_arguments)]
pub fn decode_wm_pointer_into(
    hwnd: HWND,
    monitor: MonitorRect,
    wparam: WPARAM,
    _lparam: LPARAM,
    fallback_timestamp_us: u64,
    fallback_phase: PointerPhase,
    out: &mut Vec<DecodedPointer>,
    hist_scratch: &mut Vec<POINTER_PEN_INFO>,
) {
    out.clear();
    let pointer_id = (wparam.0 & 0xFFFF) as u32;
    let mut info = POINTER_INFO::default();
    // SAFETY: Querying Win32 pointer info for a live `WM_POINTER*` message.
    if unsafe { GetPointerInfo(pointer_id, &mut info) }.is_err() {
        return;
    }

    let source = match info.pointerType {
        t if t == PT_PEN => PointerSource::Pen,
        t if t == PT_TOUCH => PointerSource::Touch,
        t if t == PT_MOUSE => PointerSource::Mouse,
        _ => PointerSource::Mouse,
    };

    if source == PointerSource::Pen {
        let hist_count = (info.historyCount as usize).clamp(1, 256);
        if hist_count > 1 {
            let mut count = hist_count as u32;
            hist_scratch.resize(hist_count, POINTER_PEN_INFO::default());
            // SAFETY: Querying coalesced `PT_PEN` history buffer sized by `info.historyCount`.
            if unsafe {
                GetPointerPenInfoHistory(pointer_id, &mut count, Some(hist_scratch.as_mut_ptr()))
            }
            .is_ok()
                && count > 0
            {
                let valid = (count as usize).min(hist_scratch.len());
                // Windows returns history newest-first `[0]`; reverse to emit oldest -> newest.
                for (idx, pen) in hist_scratch[..valid].iter().rev().enumerate() {
                    let is_newest = idx + 1 == valid;
                    out.push(decode_single_pen_entry(
                        hwnd,
                        monitor,
                        pen,
                        fallback_phase,
                        fallback_timestamp_us,
                        is_newest,
                    ));
                }
                return;
            }
        }

        let mut pen = POINTER_PEN_INFO::default();
        // SAFETY: Querying pen-specific pressure/tilt/flags for `PT_PEN`.
        if unsafe { GetPointerPenInfo(pointer_id, &mut pen) }.is_ok() {
            out.push(decode_single_pen_entry(
                hwnd,
                monitor,
                &pen,
                fallback_phase,
                fallback_timestamp_us,
                true,
            ));
            return;
        }
    }

    let mut pt = info.ptPixelLocation;
    // SAFETY: Converting screen coordinates to client surface coordinates of `hwnd`.
    let _ = unsafe { ScreenToClient(hwnd, &mut pt) };

    let nx = ((pt.x as f32) / (monitor.physical_width() as f32)).clamp(0.0, 1.0);
    let ny = ((pt.y as f32) / (monitor.physical_height() as f32)).clamp(0.0, 1.0);
    let (phase, is_hover) = resolve_phase_and_hover(info.pointerFlags.0, fallback_phase, true);
    let ts = pointer_timestamp_us(info.PerformanceCount, fallback_timestamp_us);

    out.push(DecodedPointer {
        source,
        button: PenButton::Primary,
        phase,
        sample: PointSample::new(nx, ny, 0.5, ts),
        is_hover,
    });
}

/// Decodes `WM_POINTERDOWN`, `WM_POINTERUPDATE`, and `WM_POINTERUP` into one or more
/// chronological (oldest -> newest) normalized `DecodedPointer` samples, including coalesced
/// `GetPointerPenInfoHistory` points, hardware `PerformanceCount`, hover detection, and
/// `PEN_MASK_PRESSURE` / `PEN_FLAG_ERASER | PEN_FLAG_INVERTED` handling.
pub fn decode_wm_pointer(
    hwnd: HWND,
    monitor: MonitorRect,
    wparam: WPARAM,
    lparam: LPARAM,
    fallback_timestamp_us: u64,
    fallback_phase: PointerPhase,
) -> Vec<DecodedPointer> {
    let mut out = Vec::new();
    let mut hist_scratch = Vec::new();
    decode_wm_pointer_into(
        hwnd,
        monitor,
        wparam,
        lparam,
        fallback_timestamp_us,
        fallback_phase,
        &mut out,
        &mut hist_scratch,
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pressure_mask_preserves_light_zero_pressure_and_defaults_only_when_absent() {
        // Pressure mask present with 0 raw pressure -> clamped to 0.05, NOT 0.5 blob!
        let (p_light, btn) = decode_pen_pressure_and_button(PEN_MASK_PRESSURE, 0, 0);
        assert!((p_light - 0.05).abs() < 1e-6);
        assert_eq!(btn, PenButton::Primary);

        // Pressure mask absent -> defaults to 0.5
        let (p_absent, _) = decode_pen_pressure_and_button(0, 0, 0);
        assert!((p_absent - 0.5).abs() < 1e-6);

        // Full 1024 pressure
        let (p_full, _) = decode_pen_pressure_and_button(PEN_MASK_PRESSURE, 0, 1024);
        assert!((p_full - 1.0).abs() < 1e-6);
    }

    #[test]
    fn pen_eraser_and_inverted_flags_map_to_eraser_tip() {
        let (_, b_eraser) = decode_pen_pressure_and_button(0, PEN_FLAG_ERASER, 512);
        let (_, b_inverted) = decode_pen_pressure_and_button(0, PEN_FLAG_INVERTED, 512);
        let (_, b_barrel) = decode_pen_pressure_and_button(0, PEN_FLAG_BARREL, 512);
        assert_eq!(b_eraser, PenButton::EraserTip);
        assert_eq!(b_inverted, PenButton::EraserTip);
        assert_eq!(b_barrel, PenButton::Barrel);
    }

    #[test]
    fn hover_detection_distinguishes_hover_from_up_and_contact() {
        // Move without INCONTACT -> hover
        let (ph_hover, hover) = resolve_phase_and_hover(0, PointerPhase::Move, true);
        assert_eq!(ph_hover, PointerPhase::Move);
        assert!(hover);

        // Up without INCONTACT -> NOT hover (must finish stroke!)
        let (ph_up, up_hover) = resolve_phase_and_hover(POINTER_FLAG_UP.0, PointerPhase::Up, true);
        assert_eq!(ph_up, PointerPhase::Up);
        assert!(!up_hover);

        // Move with INCONTACT -> NOT hover
        let (ph_draw, draw_hover) =
            resolve_phase_and_hover(POINTER_FLAG_INCONTACT.0, PointerPhase::Move, true);
        assert_eq!(ph_draw, PointerPhase::Move);
        assert!(!draw_hover);
    }

    #[test]
    fn wintab_packet_decoding_maps_pressure_eraser_and_tilt() {
        let pkt = WintabPacket {
            pk_status: TPS_INVERT,
            pk_cursor: 2,
            pk_buttons: 1,
            pk_x: 960,
            pk_y: 540,
            pk_normal_pressure: 512,
            pk_orientation: WintabOrientation {
                or_azimuth: 900,  // 90 deg
                or_altitude: 600, // 60 deg -> 30 deg tilt
                or_twist: 0,
            },
        };
        let dec = decode_wintab_packet_fields(pkt, 0.5, 0.5, 0, 1024, false, 42_000);
        assert_eq!(dec.source, PointerSource::Pen);
        assert_eq!(dec.button, PenButton::EraserTip);
        assert_eq!(dec.phase, PointerPhase::Down);
        assert!(!dec.is_hover);
        assert!((dec.sample.pressure - 0.5).abs() < 0.01);
        assert!((dec.sample.tilt_x - 30.0).abs() < 0.1);
        assert!(dec.sample.tilt_y.abs() < 0.1);
    }

    #[test]
    fn wintab_c_abi_struct_sizes_match_specification() {
        assert_eq!(std::mem::size_of::<LogContextW>(), 212);
        assert_eq!(std::mem::size_of::<WintabAxis>(), 16);
        assert_eq!(std::mem::size_of::<WintabOrientation>(), 12);
        assert_eq!(std::mem::size_of::<WintabPacket>(), 36);
    }

    #[test]
    fn normalize_wintab_xy_handles_all_extent_signs_zero_and_extreme_i32_values() {
        // 1. (+ext_x, +ext_y): Wintab default bottom-up Y
        let (x1, y1) = normalize_wintab_xy(250, 250, 0, 0, 1000, 1000);
        assert!((x1 - 0.25).abs() < 1e-6);
        assert!((y1 - 0.75).abs() < 1e-6);

        // 2. (+ext_x, -ext_y): top-down Y
        let (x2, y2) = normalize_wintab_xy(250, 250, 0, 0, 1000, -1000);
        assert!((x2 - 0.25).abs() < 1e-6);
        assert!((y2 - 0.25).abs() < 1e-6);

        // 3. (-ext_x, +ext_y)
        let (x3, y3) = normalize_wintab_xy(250, 250, 0, 0, -1000, 1000);
        assert!((x3 - 0.75).abs() < 1e-6);
        assert!((y3 - 0.75).abs() < 1e-6);

        // 4. (-ext_x, -ext_y)
        let (x4, y4) = normalize_wintab_xy(250, 250, 0, 0, -1000, -1000);
        assert!((x4 - 0.75).abs() < 1e-6);
        assert!((y4 - 0.25).abs() < 1e-6);

        // Zero extent does not divide by zero
        let (xz, yz) = normalize_wintab_xy(5, 5, 0, 0, 0, 0);
        assert_eq!((xz, yz), (1.0, 0.0));

        // Clamping outside [0, 1]
        let (xc, yc) = normalize_wintab_xy(-500, 1500, 0, 0, 1000, -1000);
        assert_eq!((xc, yc), (0.0, 1.0));

        // Extreme i32::MIN / i32::MAX values never panic in debug subtraction
        let (xmin, ymin) =
            normalize_wintab_xy(i32::MIN, i32::MAX, i32::MAX, i32::MIN, i32::MIN, i32::MAX);
        assert!(xmin.is_finite() && (0.0..=1.0).contains(&xmin));
        assert!(ymin.is_finite() && (0.0..=1.0).contains(&ymin));

        let (xmax, ymax) = normalize_wintab_xy(i32::MAX, i32::MIN, -10, 10, i32::MAX, i32::MIN);
        assert!(xmax.is_finite() && (0.0..=1.0).contains(&xmax));
        assert!(ymax.is_finite() && (0.0..=1.0).contains(&ymax));
    }

    #[test]
    fn wintab_orientation_to_tilt_covers_zero_negative_altitude_and_quadrants() {
        assert_eq!(
            wintab_orientation_to_tilt(WintabOrientation {
                or_azimuth: 0,
                or_altitude: 0,
                or_twist: 0,
            }),
            (0.0, 0.0)
        );

        // Negative altitude uses abs(or_altitude)
        let (tx_neg, ty_neg) = wintab_orientation_to_tilt(WintabOrientation {
            or_azimuth: 900,
            or_altitude: -600,
            or_twist: 0,
        });
        assert!((tx_neg - 30.0).abs() < 0.1);
        assert!(ty_neg.abs() < 0.1);

        // 4 quadrants at 60 deg altitude -> 30 deg tilt magnitude
        let q1 = wintab_orientation_to_tilt(WintabOrientation {
            or_azimuth: 450,
            or_altitude: 600,
            or_twist: 0,
        });
        assert!(q1.0 > 0.0 && q1.1 < 0.0);

        let q2 = wintab_orientation_to_tilt(WintabOrientation {
            or_azimuth: 1350,
            or_altitude: 600,
            or_twist: 0,
        });
        assert!(q2.0 > 0.0 && q2.1 > 0.0);

        let q3 = wintab_orientation_to_tilt(WintabOrientation {
            or_azimuth: 2250,
            or_altitude: 600,
            or_twist: 0,
        });
        assert!(q3.0 < 0.0 && q3.1 > 0.0);

        let q4 = wintab_orientation_to_tilt(WintabOrientation {
            or_azimuth: 3150,
            or_altitude: 600,
            or_twist: 0,
        });
        assert!(q4.0 < 0.0 && q4.1 < 0.0);
    }

    #[test]
    fn decode_wintab_packet_fields_covers_transitions_buttons_and_degenerate_pressure() {
        let down_pkt = WintabPacket {
            pk_buttons: 0x01,
            pk_normal_pressure: 256,
            ..Default::default()
        };
        let move_pkt = WintabPacket {
            pk_buttons: 0x02, // Barrel button while pressure > pressure_min keeps tip down
            pk_normal_pressure: 512,
            ..Default::default()
        };
        let up_pkt = WintabPacket {
            pk_buttons: 0,
            pk_normal_pressure: 0,
            ..Default::default()
        };

        // (false, true) -> Down + Primary
        let d_down = decode_wintab_packet_fields(down_pkt, 0.1, 0.2, 0, 1024, false, 10);
        assert_eq!(d_down.phase, PointerPhase::Down);
        assert!(!d_down.is_hover);
        assert_eq!(d_down.button, PenButton::Primary);

        // (true, true) -> Move + Barrel
        let d_move = decode_wintab_packet_fields(move_pkt, 0.2, 0.3, 0, 1024, true, 20);
        assert_eq!(d_move.phase, PointerPhase::Move);
        assert!(!d_move.is_hover);
        assert_eq!(d_move.button, PenButton::Barrel);

        // (true, false) -> Up
        let d_up = decode_wintab_packet_fields(up_pkt, 0.2, 0.3, 0, 1024, true, 30);
        assert_eq!(d_up.phase, PointerPhase::Up);
        assert!(!d_up.is_hover);

        // (false, false) -> Hover Move
        let d_hover = decode_wintab_packet_fields(up_pkt, 0.2, 0.3, 0, 1024, false, 40);
        assert_eq!(d_hover.phase, PointerPhase::Move);
        assert!(d_hover.is_hover);

        // Degenerate pressure_max <= pressure_min never divides by zero or produces NaN
        let d_eq = decode_wintab_packet_fields(down_pkt, 0.5, 0.5, 100, 100, false, 50);
        assert!(d_eq.sample.pressure.is_finite() && (0.05..=1.0).contains(&d_eq.sample.pressure));
        let d_inv = decode_wintab_packet_fields(down_pkt, 0.5, 0.5, 500, 100, false, 60);
        assert!(d_inv.sample.pressure.is_finite() && (0.05..=1.0).contains(&d_inv.sample.pressure));

        // Extreme i32/u32 pressure bounds never overflow i32 arithmetic
        let extreme_pkt = WintabPacket {
            pk_buttons: 0,
            pk_normal_pressure: u32::MAX,
            ..Default::default()
        };
        let d_ext =
            decode_wintab_packet_fields(extreme_pkt, 0.5, 0.5, i32::MIN, i32::MAX, false, 70);
        assert_eq!(d_ext.phase, PointerPhase::Down);
        assert!(!d_ext.is_hover);
        assert!((d_ext.sample.pressure - 1.0).abs() < 1e-5);
    }

    #[test]
    fn resolve_phase_and_hover_handles_down_and_coalesced_history_entries() {
        // Explicit POINTER_FLAG_DOWN -> Down, never hover
        let (ph_down, hov_down) =
            resolve_phase_and_hover(POINTER_FLAG_DOWN.0, PointerPhase::Move, true);
        assert_eq!(ph_down, PointerPhase::Down);
        assert!(!hov_down);

        // Coalesced history entry (is_newest = false) with fallback = Up must emit Move, not Up
        let (ph_hist, hov_hist) =
            resolve_phase_and_hover(POINTER_FLAG_INCONTACT.0, PointerPhase::Up, false);
        assert_eq!(ph_hist, PointerPhase::Move);
        assert!(!hov_hist);

        // Newest entry (is_newest = true) with fallback = Up uses fallback
        let (ph_last, hov_last) =
            resolve_phase_and_hover(POINTER_FLAG_INCONTACT.0, PointerPhase::Up, true);
        assert_eq!(ph_last, PointerPhase::Up);
        assert!(!hov_last);
    }

    #[test]
    fn pointer_timestamp_us_and_qpc_now_us_are_monotonic_and_respect_fallback() {
        assert_eq!(pointer_timestamp_us(0, 123_456), 123_456);
        let from_qpc = pointer_timestamp_us(10_000_000, 123_456);
        assert_eq!(from_qpc, qpc_to_us(10_000_000));
        assert!(from_qpc > 0);

        let t1 = qpc_now_us();
        let t2 = qpc_now_us();
        assert!(t1 > 0);
        assert!(t2 >= t1);
    }

    #[test]
    fn wintab_monitor_mapping_and_proximity_lparam_work_across_multi_monitor_spans() {
        use capink_core::MonitorId;

        // Primary 2880x1800 @ 175% DPI
        let primary = MonitorRect::with_physical_bounds(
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
        let mut lc = LogContextW::default();
        apply_monitor_to_log_context(&mut lc, primary);
        assert_eq!(lc.lc_out_org_x, 0);
        assert_eq!(lc.lc_out_org_y, 0);
        assert_eq!(lc.lc_out_ext_x, 2880);
        assert_eq!(lc.lc_out_ext_y, -1800);
        let (nx0, ny0) = normalize_wintab_xy(
            1440,
            900,
            lc.lc_out_org_x,
            lc.lc_out_org_y,
            lc.lc_out_ext_x,
            lc.lc_out_ext_y,
        );
        assert!((nx0 - 0.5).abs() < 1e-6);
        assert!((ny0 - 0.5).abs() < 1e-6);

        // Secondary left monitor at negative origin (-2560, 120), 2560x1440
        let sec = MonitorRect::with_physical_bounds(
            MonitorId(2),
            -2048,
            96,
            2048,
            1152,
            -2560,
            120,
            2560,
            1440,
            1.25,
        )
        .unwrap();
        apply_monitor_to_log_context(&mut lc, sec);
        assert_eq!(lc.lc_out_org_x, -2560);
        assert_eq!(lc.lc_out_org_y, 120);
        assert_eq!(lc.lc_out_ext_x, 2560);
        assert_eq!(lc.lc_out_ext_y, -1440);
        let (nx1, ny1) = normalize_wintab_xy(
            -1280,
            840,
            lc.lc_out_org_x,
            lc.lc_out_org_y,
            lc.lc_out_ext_x,
            lc.lc_out_ext_y,
        );
        assert!((nx1 - 0.5).abs() < 1e-6);
        assert!((ny1 - 0.5).abs() < 1e-6);

        // WT_PROXIMITY lParam low word 0 -> leaving, non-zero -> entering
        assert!(!is_wintab_proximity_entering(LPARAM(0)));
        assert!(!is_wintab_proximity_entering(LPARAM(0x0001_0000)));
        assert!(is_wintab_proximity_entering(LPARAM(1)));
        assert!(is_wintab_proximity_entering(LPARAM(0x0002_0001)));

        // decode_wm_pointer_into clears pre-existing output buffer even on invalid pointer ID
        let mut out = vec![DecodedPointer {
            source: PointerSource::Mouse,
            button: PenButton::Primary,
            phase: PointerPhase::Down,
            sample: PointSample::new(0.5, 0.5, 0.5, 1),
            is_hover: false,
        }];
        let mut scratch = Vec::new();
        decode_wm_pointer_into(
            HWND::default(),
            primary,
            WPARAM(0),
            LPARAM(0),
            100,
            PointerPhase::Move,
            &mut out,
            &mut scratch,
        );
        assert!(out.is_empty());

        let direct = decode_wm_pointer(
            HWND::default(),
            primary,
            WPARAM(0xFFFF),
            LPARAM(0),
            100,
            PointerPhase::Move,
        );
        assert!(direct.is_empty());

        // Buggy driver reporting i32::MIN altitude must never panic on abs()
        let extreme_tilt = wintab_orientation_to_tilt(WintabOrientation {
            or_azimuth: 900,
            or_altitude: i32::MIN,
            or_twist: 0,
        });
        assert!(extreme_tilt.0.is_finite() && extreme_tilt.1.is_finite());
    }

    #[test]
    fn wintab_loader_and_open_handle_absent_dll_cleanly() {
        let mon = MonitorRect::new(capink_core::MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let present = WintabLoader::is_present();
        if !present {
            assert!(WintabContext::open(HWND::default()).is_none());
            assert!(WintabContext::open_for_monitor(HWND::default(), mon).is_none());
        } else {
            drop(WintabContext::open(HWND::default()));
            drop(WintabContext::open_for_monitor(HWND::default(), mon));
        }
    }

    #[test]
    fn query_wt_info_checked_validates_sizes_and_copy_results() {
        unsafe extern "system" fn mock_valid(cat: u32, idx: u32, out: *mut c_void) -> u32 {
            let sz = std::mem::size_of::<WintabAxis>() as u32;
            if cat != 100 || idx != 15 {
                return 0;
            }
            if out.is_null() {
                return sz;
            }
            // SAFETY: Test passes valid `*mut WintabAxis` when `out` is non-null.
            unsafe {
                *(out as *mut WintabAxis) = WintabAxis {
                    ax_min: 5,
                    ax_max: 4095,
                    ax_units: 1,
                    ax_resolution: 2540,
                };
            }
            sz
        }

        unsafe extern "system" fn mock_zero(_cat: u32, _idx: u32, _out: *mut c_void) -> u32 {
            0
        }

        unsafe extern "system" fn mock_oversized(_cat: u32, _idx: u32, out: *mut c_void) -> u32 {
            if out.is_null() {
                return (std::mem::size_of::<WintabAxis>() + 8) as u32;
            }
            // Must never be invoked when size exceeds size_of::<T>()
            panic!("query_wt_info_checked must not call copy when required size exceeds T");
        }

        unsafe extern "system" fn mock_fail_second_copy(
            _cat: u32,
            _idx: u32,
            out: *mut c_void,
        ) -> u32 {
            if out.is_null() {
                std::mem::size_of::<WintabAxis>() as u32
            } else {
                0
            }
        }

        let mut ax = WintabAxis::default();
        // SAFETY: Passing valid mock `FnWtInfoW` callbacks to `query_wt_info_checked`.
        unsafe {
            assert!(query_wt_info_checked(mock_valid, 100, 15, &mut ax));
            assert_eq!(ax.ax_min, 5);
            assert_eq!(ax.ax_max, 4095);

            let mut untouched = WintabAxis::default();
            assert!(!query_wt_info_checked(mock_zero, 100, 15, &mut untouched));
            assert!(!query_wt_info_checked(
                mock_oversized,
                100,
                15,
                &mut untouched
            ));
            assert!(!query_wt_info_checked(
                mock_fail_second_copy,
                100,
                15,
                &mut untouched
            ));
            assert_eq!(untouched.ax_min, 0);
            assert_eq!(untouched.ax_max, 0);
        }
    }

    #[test]
    fn wintab_context_lifecycle_mocks_cover_packets_sys_mode_overlap_set_and_drop() {
        use capink_core::MonitorId;
        use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_POPUP,
        };

        struct TestHwndGuard(HWND);
        impl Drop for TestHwndGuard {
            fn drop(&mut self) {
                if !self.0.0.is_null() {
                    // SAFETY: Destroying hidden test window created for ScreenToClient checks.
                    unsafe {
                        let _ = DestroyWindow(self.0);
                    }
                }
            }
        }

        static MOCK_PKT_IDX: AtomicUsize = AtomicUsize::new(0);
        static MOCK_PKT_FAIL: AtomicUsize = AtomicUsize::new(0);
        static MOCK_CLOSE_COUNT: AtomicUsize = AtomicUsize::new(0);
        static MOCK_OVERLAP_LAST: AtomicI32 = AtomicI32::new(-1);
        static MOCK_OVERLAP_COUNT: AtomicUsize = AtomicUsize::new(0);
        static MOCK_SET_COUNT: AtomicUsize = AtomicUsize::new(0);

        const FAKE_HCTX_ADDR: usize = 0x1234_5678;

        unsafe extern "system" fn mock_wt_packet(
            hctx: Hctx,
            serial: u32,
            pkt_out: *mut c_void,
        ) -> i32 {
            if hctx as usize != FAKE_HCTX_ADDR || MOCK_PKT_FAIL.load(Ordering::Acquire) != 0 {
                return 0;
            }
            let seq = [
                // 0: Down at (500, 250)
                WintabPacket {
                    pk_status: 0,
                    pk_cursor: 1,
                    pk_buttons: 0x01,
                    pk_x: 500,
                    pk_y: 250,
                    pk_normal_pressure: 512,
                    pk_orientation: WintabOrientation {
                        or_azimuth: 900,
                        or_altitude: 600,
                        or_twist: 0,
                    },
                },
                // 1: Move with barrel button
                WintabPacket {
                    pk_status: 0,
                    pk_cursor: 1,
                    pk_buttons: 0x03,
                    pk_x: 750,
                    pk_y: 375,
                    pk_normal_pressure: 768,
                    pk_orientation: WintabOrientation::default(),
                },
                // 2: Up
                WintabPacket {
                    pk_status: 0,
                    pk_cursor: 1,
                    pk_buttons: 0,
                    pk_x: 750,
                    pk_y: 375,
                    pk_normal_pressure: 0,
                    pk_orientation: WintabOrientation::default(),
                },
                // 3: Hover
                WintabPacket {
                    pk_status: TPS_INVERT,
                    pk_cursor: 2,
                    pk_buttons: 0,
                    pk_x: 250,
                    pk_y: 125,
                    pk_normal_pressure: 0,
                    pk_orientation: WintabOrientation::default(),
                },
                // 4: Sys-mode screen-space packet at (600, 450) for HWND at (100, 200) -> client (500, 250)
                WintabPacket {
                    pk_status: 0,
                    pk_cursor: 1,
                    pk_buttons: 0x01,
                    pk_x: 600,
                    pk_y: 450,
                    pk_normal_pressure: 1024,
                    pk_orientation: WintabOrientation::default(),
                },
            ];
            let idx = (serial as usize).min(seq.len() - 1);
            MOCK_PKT_IDX.store(idx, Ordering::Release);
            // SAFETY: Caller passes valid `*mut WintabPacket`.
            unsafe {
                *(pkt_out as *mut WintabPacket) = seq[idx];
            }
            1
        }

        unsafe extern "system" fn mock_wt_close(hctx: Hctx) -> i32 {
            if hctx as usize == FAKE_HCTX_ADDR {
                MOCK_CLOSE_COUNT.fetch_add(1, Ordering::AcqRel);
                1
            } else {
                0
            }
        }

        unsafe extern "system" fn mock_wt_overlap(_hctx: Hctx, to_top: i32) -> i32 {
            MOCK_OVERLAP_LAST.store(to_top, Ordering::Release);
            MOCK_OVERLAP_COUNT.fetch_add(1, Ordering::AcqRel);
            1
        }

        unsafe extern "system" fn mock_wt_set(_hctx: Hctx, _lc: *mut LogContextW) -> i32 {
            MOCK_SET_COUNT.fetch_add(1, Ordering::AcqRel);
            1
        }

        MOCK_PKT_FAIL.store(0, Ordering::Release);
        MOCK_CLOSE_COUNT.store(0, Ordering::Release);
        MOCK_OVERLAP_LAST.store(-1, Ordering::Release);
        MOCK_OVERLAP_COUNT.store(0, Ordering::Release);
        MOCK_SET_COUNT.store(0, Ordering::Release);

        // SAFETY: Creating hidden popup window at (100, 200) 1000x500 for ScreenToClient verification.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                100,
                200,
                1000,
                500,
                None,
                None,
                None,
                None,
            )
            .expect("CreateWindowExW should create hidden test window")
        };
        let _guard = TestHwndGuard(hwnd);

        let mon1 =
            MonitorRect::with_physical_bounds(MonitorId(1), 0, 0, 1000, 500, 0, 0, 1000, 500, 1.0)
                .unwrap();
        let mon2 = MonitorRect::with_physical_bounds(
            MonitorId(2),
            1000,
            0,
            1000,
            500,
            1000,
            0,
            1000,
            500,
            1.0,
        )
        .unwrap();

        {
            let mut ctx = WintabContext {
                module: HMODULE::default(),
                hctx: FAKE_HCTX_ADDR as Hctx,
                wt_packet: mock_wt_packet,
                wt_close: mock_wt_close,
                wt_overlap: mock_wt_overlap,
                wt_set: Some(mock_wt_set),
                lc: LogContextW::default(),
                explicit_output_rect: false,
                sys_mode: true,
                out_org_x: 0,
                out_org_y: 0,
                out_ext_x: 1000,
                out_ext_y: -500,
                pressure_min: 0,
                pressure_max: 1024,
                prev_tip_down: false,
            };

            // 1. sys_mode = true uses ScreenToClient against hidden HWND at (100, 200)
            let d_sys = ctx
                .decode_packet(
                    hwnd,
                    mon1,
                    WPARAM(4),
                    LPARAM(FAKE_HCTX_ADDR as isize),
                    5_000,
                )
                .expect("sys_mode packet should decode");
            assert_eq!(d_sys.phase, PointerPhase::Down);
            assert!((d_sys.sample.x - 0.5).abs() < 1e-4);
            assert!((d_sys.sample.y - 0.5).abs() < 1e-4);

            // reset_tip_state clears prev_tip_down
            ctx.reset_tip_state();
            assert!(!ctx.prev_tip_down);

            // 2. set_overlap calls wt_overlap
            ctx.set_overlap(true);
            assert_eq!(MOCK_OVERLAP_LAST.load(Ordering::Acquire), 1);
            ctx.set_overlap(false);
            assert_eq!(MOCK_OVERLAP_LAST.load(Ordering::Acquire), 0);
            assert_eq!(MOCK_OVERLAP_COUNT.load(Ordering::Acquire), 2);

            // 3. update_output_rect switches to explicit rect & invokes wt_set
            ctx.update_output_rect(mon1);
            assert_eq!(MOCK_SET_COUNT.load(Ordering::Acquire), 1);
            assert!(ctx.explicit_output_rect);
            assert!(!ctx.sys_mode);

            // 4. Wrong hctx -> None
            assert!(
                ctx.decode_packet(hwnd, mon1, WPARAM(0), LPARAM(0x9999), 10_000)
                    .is_none()
            );

            // 5. wt_packet returning 0 -> None
            MOCK_PKT_FAIL.store(1, Ordering::Release);
            assert!(
                ctx.decode_packet(
                    hwnd,
                    mon1,
                    WPARAM(0),
                    LPARAM(FAKE_HCTX_ADDR as isize),
                    10_000
                )
                .is_none()
            );
            MOCK_PKT_FAIL.store(0, Ordering::Release);

            // 6. Explicit rect Down -> Move -> Up -> Hover sequence
            let d0 = ctx
                .decode_packet(
                    hwnd,
                    mon1,
                    WPARAM(0),
                    LPARAM(FAKE_HCTX_ADDR as isize),
                    1_000,
                )
                .unwrap();
            assert_eq!(d0.phase, PointerPhase::Down);
            assert!(!d0.is_hover);
            assert!((d0.sample.x - 0.5).abs() < 1e-4);
            assert!((d0.sample.y - 0.5).abs() < 1e-4);
            assert!((d0.sample.pressure - 0.5).abs() < 0.01);

            let d1 = ctx
                .decode_packet(
                    hwnd,
                    mon1,
                    WPARAM(1),
                    LPARAM(FAKE_HCTX_ADDR as isize),
                    2_000,
                )
                .unwrap();
            assert_eq!(d1.phase, PointerPhase::Move);
            assert_eq!(d1.button, PenButton::Barrel);
            assert!((d1.sample.x - 0.75).abs() < 1e-4);
            assert!((d1.sample.y - 0.75).abs() < 1e-4);

            let d2 = ctx
                .decode_packet(
                    hwnd,
                    mon1,
                    WPARAM(2),
                    LPARAM(FAKE_HCTX_ADDR as isize),
                    3_000,
                )
                .unwrap();
            assert_eq!(d2.phase, PointerPhase::Up);
            assert!(!d2.is_hover);

            let d3 = ctx
                .decode_packet(
                    hwnd,
                    mon1,
                    WPARAM(3),
                    LPARAM(FAKE_HCTX_ADDR as isize),
                    4_000,
                )
                .unwrap();
            assert_eq!(MOCK_PKT_IDX.load(Ordering::Acquire), 3);
            assert_eq!(d3.phase, PointerPhase::Move);
            assert!(d3.is_hover);
            assert_eq!(d3.button, PenButton::EraserTip);

            // Update to secondary monitor rect
            ctx.update_output_rect(mon2);
            assert_eq!(MOCK_SET_COUNT.load(Ordering::Acquire), 2);
            assert_eq!(ctx.out_org_x, 1000);
            assert_eq!(ctx.out_ext_x, 1000);
            assert_eq!(ctx.out_ext_y, -500);
        }

        // Drop must invoke wt_close exactly once and never crash on default HMODULE
        assert_eq!(MOCK_CLOSE_COUNT.load(Ordering::Acquire), 1);
    }

    #[test]
    fn decode_single_pen_entry_handles_masks_flags_and_timestamps_with_hidden_hwnd() {
        use capink_core::MonitorId;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_POPUP,
        };

        struct TestHwndGuard(HWND);
        impl Drop for TestHwndGuard {
            fn drop(&mut self) {
                if !self.0.0.is_null() {
                    // SAFETY: Destroying hidden test window after ScreenToClient checks.
                    unsafe {
                        let _ = DestroyWindow(self.0);
                    }
                }
            }
        }

        // SAFETY: Creating hidden popup window at (100, 200) 1000x500 for ScreenToClient.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                100,
                200,
                1000,
                500,
                None,
                None,
                None,
                None,
            )
            .expect("CreateWindowExW should create hidden test window")
        };
        let _guard = TestHwndGuard(hwnd);

        let mon =
            MonitorRect::with_physical_bounds(MonitorId(1), 0, 0, 1000, 500, 0, 0, 1000, 500, 1.0)
                .unwrap();

        // 1. Pressure + tilt X/Y masks + barrel flag + QPC timestamp
        let pen_qpc = POINTER_PEN_INFO {
            pointerInfo: POINTER_INFO {
                pointerType: PT_PEN,
                pointerFlags: POINTER_FLAG_DOWN | POINTER_FLAG_INCONTACT,
                ptPixelLocation: POINT { x: 600, y: 450 },
                PerformanceCount: 20_000_000,
                ..Default::default()
            },
            penFlags: PEN_FLAG_BARREL,
            penMask: PEN_MASK_PRESSURE | PEN_MASK_TILT_X | PEN_MASK_TILT_Y,
            pressure: 256,
            tiltX: -15,
            tiltY: 22,
            ..Default::default()
        };

        let d1 = decode_single_pen_entry(hwnd, mon, &pen_qpc, PointerPhase::Move, 999, true);
        assert_eq!(d1.source, PointerSource::Pen);
        assert_eq!(d1.button, PenButton::Barrel);
        assert_eq!(d1.phase, PointerPhase::Down);
        assert!(!d1.is_hover);
        assert!((d1.sample.x - 0.5).abs() < 1e-4);
        assert!((d1.sample.y - 0.5).abs() < 1e-4);
        assert!((d1.sample.pressure - 0.25).abs() < 1e-4);
        assert_eq!(d1.sample.tilt_x, -15.0);
        assert_eq!(d1.sample.tilt_y, 22.0);
        assert_eq!(d1.sample.timestamp_us, qpc_to_us(20_000_000));

        // 2. Absent masks + eraser flag + fallback timestamp + hover when not in contact
        let pen_fb = POINTER_PEN_INFO {
            pointerInfo: POINTER_INFO {
                pointerType: PT_PEN,
                ptPixelLocation: POINT { x: 350, y: 325 },
                PerformanceCount: 0,
                ..Default::default()
            },
            penFlags: PEN_FLAG_ERASER,
            penMask: 0,
            pressure: 1024,
            tiltX: 45,
            tiltY: -45,
            ..Default::default()
        };

        let d2 = decode_single_pen_entry(hwnd, mon, &pen_fb, PointerPhase::Move, 777_888, true);
        assert_eq!(d2.button, PenButton::EraserTip);
        assert_eq!(d2.phase, PointerPhase::Move);
        assert!(d2.is_hover);
        assert!((d2.sample.x - 0.25).abs() < 1e-4);
        assert!((d2.sample.y - 0.25).abs() < 1e-4);
        assert!((d2.sample.pressure - 0.5).abs() < 1e-6);
        assert_eq!(d2.sample.tilt_x, 0.0);
        assert_eq!(d2.sample.tilt_y, 0.0);
        assert_eq!(d2.sample.timestamp_us, 777_888);
    }
}
