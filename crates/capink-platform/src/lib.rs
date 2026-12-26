//! Cross-platform OS adapters for CapInk.

#![deny(missing_docs)]

pub mod account_badge;
pub(crate) mod export_io;
/// Linux DRM/Wayland/X11 capability and monitor probes.
pub mod linux;
/// macOS CoreGraphics capability and monitor probes.
pub mod macos;
pub mod panic_log;
/// At-rest protection of the stored license token.
pub mod token_store;
/// Shared platform probe traits.
pub mod traits;
pub(crate) mod wide;
/// Windows Win32/DWM/DirectComposition adapters.
#[cfg(target_os = "windows")]
pub mod windows;

#[cfg(any(target_os = "windows", test))]
pub(crate) mod resize_guard;

pub use traits::{DisplayProbe, PlatformMonitorProbe};

use capink_core::MonitorRect;
#[cfg(test)]
use capink_core::hardware::GpuAdapterInfo;
#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
use capink_core::hardware::PowerSource;
#[cfg(any(
    test,
    not(any(target_os = "windows", target_os = "macos", target_os = "linux"))
))]
use capink_core::hardware::{GpuVendor, PerformanceProfile, recommend_profile};
use capink_core::hardware::{HardwareProfileSpec, SimdTier};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors returned by platform adapter operations.
#[derive(Debug, Error)]
pub enum PlatformError {
    /// Underlying OS API returned an error.
    #[error("OS API error: {0}")]
    Os(String),
    /// Requested feature is unsupported on this OS or compositor.
    #[error("feature unsupported on this compositor/OS: {0}")]
    Unsupported(String),
}

/// Whether application windows appear in screen captures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaptureVisibility {
    /// Windows are visible to screen capture APIs.
    VisibleInCapture,
    /// Windows are excluded from screen capture APIs.
    ExcludedFromCapture,
}

/// Detected runtime platform, hardware, and compositor capabilities.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformCapabilities {
    /// Operating system identifier (e.g. `windows`, `macos`, `linux`).
    pub os: String,
    /// Session or display server type.
    pub session_type: String,
    /// Enumerated monitors and geometry.
    pub monitors: Vec<MonitorRect>,
    /// Active graphics backend label.
    pub gpu_backend: String,
    /// Whether a usable GPU backend is available.
    pub gpu_available: bool,
    /// Whether `Wintab32.dll` is present on the host.
    pub wintab_dll_present: bool,
    /// Whether capture exclusion is supported.
    pub capture_exclusion_supported: bool,
    /// Logical CPU core count visible to this process.
    pub logical_cores: usize,
    /// Total system RAM in MiB.
    pub total_ram_mb: u64,
    /// Highest detected CPU SIMD tier label.
    pub simd_tier: String,
    /// Primary GPU vendor label.
    pub gpu_vendor: String,
    /// Primary GPU adapter name.
    pub gpu_name: String,
    /// Dedicated VRAM of the primary GPU in MiB.
    pub gpu_vram_mb: u64,
    /// Current power source label.
    pub power_source: String,
    /// Recommended performance profile label.
    pub recommended_profile: String,
    /// Informational notes and warnings produced during probing.
    pub notes: Vec<String>,
}

/// Returns logical CPU cores visible to this process (respecting affinity/cgroups).
pub fn logical_cores() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
}

/// Detects the highest CPU SIMD tier supported at runtime (`#![forbid(unsafe_code)]`-safe macro).
pub fn detect_simd_tier() -> SimdTier {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if std::is_x86_feature_detected!("avx512f") {
            return SimdTier::Avx512;
        }
        if std::is_x86_feature_detected!("avx2") {
            return SimdTier::Avx2;
        }
        if std::is_x86_feature_detected!("sse4.2") {
            return SimdTier::Sse42;
        }
        SimdTier::Scalar
    }
    #[cfg(target_arch = "aarch64")]
    {
        if std::arch::is_aarch64_feature_detected!("neon") {
            SimdTier::Neon
        } else {
            SimdTier::Scalar
        }
    }
    #[cfg(not(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")))]
    {
        SimdTier::Scalar
    }
}

pub(crate) fn sum_display_megapixels(monitors: &[MonitorRect]) -> f32 {
    let px_sum: u64 = monitors
        .iter()
        .map(|m| u64::from(m.physical_width()) * u64::from(m.physical_height()))
        .sum();
    (px_sum as f32) / 1_000_000.0
}

#[cfg_attr(
    not(any(target_os = "windows", target_os = "macos", target_os = "linux")),
    allow(dead_code)
)]
pub(crate) fn max_display_refresh_hz(monitors: &[MonitorRect]) -> u16 {
    monitors
        .iter()
        .map(|m| m.refresh_rate_hz)
        .filter(|&hz| hz >= 30)
        .max()
        .unwrap_or(60)
}

/// Probes host CPU, memory, GPU, power, and display specifications.
pub fn probe_hardware_spec() -> HardwareProfileSpec {
    #[cfg(target_os = "windows")]
    {
        windows::probe_hardware_spec()
    }
    #[cfg(target_os = "linux")]
    {
        linux::probe_hardware_spec()
    }
    #[cfg(target_os = "macos")]
    {
        macos::probe_hardware_spec()
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
    {
        HardwareProfileSpec {
            logical_cores: logical_cores(),
            simd_tier: detect_simd_tier(),
            ..Default::default()
        }
    }
}

pub(crate) fn parse_proc_meminfo_mb(meminfo: &str) -> Option<u64> {
    for line in meminfo.lines() {
        let Some(rest) = line.strip_prefix("MemTotal:") else {
            continue;
        };
        let kb_str = rest.split_whitespace().next()?;
        let kb = kb_str.parse::<u64>().ok()?;
        return Some(kb / 1024);
    }
    None
}

pub(crate) fn parse_pci_vendor_hex(raw: &str) -> Option<u32> {
    let trimmed = raw.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    u32::from_str_radix(hex, 16).ok()
}

/// Probes full platform capabilities for the current operating system.
pub fn probe_platform_capabilities() -> PlatformCapabilities {
    #[cfg(target_os = "windows")]
    {
        windows::probe_capabilities()
    }
    #[cfg(target_os = "macos")]
    {
        macos::probe_capabilities()
    }
    #[cfg(target_os = "linux")]
    {
        linux::probe_capabilities()
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        let spec = probe_hardware_spec();
        let rec = recommend_profile(&spec, PerformanceProfile::Auto);
        PlatformCapabilities {
            os: std::env::consts::OS.to_owned(),
            session_type: "unknown".to_owned(),
            monitors: Vec::new(),
            gpu_backend: "SoftwareTiledRenderer".to_owned(),
            gpu_available: false,
            wintab_dll_present: false,
            capture_exclusion_supported: false,
            logical_cores: spec.logical_cores,
            total_ram_mb: spec.total_ram_mb,
            simd_tier: spec.simd_tier.as_str().to_owned(),
            gpu_vendor: GpuVendor::Unknown.as_str().to_owned(),
            gpu_name: "None".to_owned(),
            gpu_vram_mb: 0,
            power_source: PowerSource::Unknown.as_str().to_owned(),
            recommended_profile: rec.recommended.as_str().to_owned(),
            notes: vec!["Unsupported desktop target".to_owned()],
        }
    }
}

#[cfg(any(target_os = "linux", test))]
pub(crate) fn parse_proc_status_rss_kb(status_text: &str) -> Option<u64> {
    for line in status_text.lines() {
        let Some(rest) = line.trim_start().strip_prefix("VmRSS:") else {
            continue;
        };
        let mut parts = rest.split_whitespace();
        let num_str = parts.next()?;
        let val = num_str.parse::<u64>().ok()?;
        if let Some(unit) = parts.next()
            && !unit.eq_ignore_ascii_case("kb")
        {
            return None;
        }
        return Some(val);
    }
    None
}

/// Returns the current process resident set size (Working Set / RSS) in KiB, or `None` if unavailable.
pub fn current_process_rss_kb() -> Option<u64> {
    #[cfg(target_os = "windows")]
    {
        use ::windows::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use ::windows::Win32::System::Threading::GetCurrentProcess;
        use std::mem::size_of;

        let mut pmc = PROCESS_MEMORY_COUNTERS {
            cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        // SAFETY: Querying the current process working set into a stack-allocated
        // `PROCESS_MEMORY_COUNTERS` struct initialized with `cb = size_of::<PROCESS_MEMORY_COUNTERS>()`.
        let ok =
            unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) }.as_bool();
        if ok {
            Some((pmc.WorkingSetSize as u64) / 1024)
        } else {
            None
        }
    }
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        parse_proc_status_rss_kb(&status)
    }
    #[cfg(all(target_os = "macos", target_pointer_width = "64"))]
    {
        #[repr(C)]
        struct MachTimeValue {
            seconds: i32,
            microseconds: i32,
        }
        #[repr(C)]
        struct MachTaskBasicInfo {
            virtual_size: u64,
            resident_size: u64,
            resident_size_max: u64,
            user_time: MachTimeValue,
            system_time: MachTimeValue,
            policy: i32,
            suspend_count: i32,
        }
        const MACH_TASK_BASIC_INFO: u32 = 20;
        const MACH_TASK_BASIC_INFO_COUNT: u32 = 12;

        // Darwin LP64 `struct timeval` (16B) + 14 `c_long` fields (112B) = 144 bytes total.
        // `ru_maxrss` is at byte offset 32 and is reported in bytes on macOS.
        #[repr(C)]
        struct TimeVal {
            tv_sec: i64,
            tv_usec: i32,
            _pad: i32,
        }
        #[repr(C)]
        struct Rusage {
            ru_utime: TimeVal,
            ru_stime: TimeVal,
            ru_maxrss: i64,
            _rest: [i64; 13],
        }
        const RUSAGE_SELF: i32 = 0;

        unsafe extern "C" {
            static mach_task_self_: u32;
            fn task_info(
                target_task: u32,
                flavor: u32,
                task_info_out: *mut MachTaskBasicInfo,
                task_info_out_cnt: *mut u32,
            ) -> i32;
            fn getrusage(who: i32, rusage: *mut Rusage) -> i32;
        }

        let mut info = std::mem::MaybeUninit::<MachTaskBasicInfo>::zeroed();
        let mut count = MACH_TASK_BASIC_INFO_COUNT;
        // SAFETY: Querying current Mach task basic info into a 48-byte `MachTaskBasicInfo` buffer
        // matching the 64-bit Darwin ABI (`MACH_TASK_BASIC_INFO_COUNT = 12` `natural_t` words).
        let kr = unsafe {
            task_info(
                mach_task_self_,
                MACH_TASK_BASIC_INFO,
                info.as_mut_ptr(),
                &mut count,
            )
        };
        if kr == 0 {
            // SAFETY: `task_info` returned KERN_SUCCESS (0) and initialized `info`.
            let info = unsafe { info.assume_init() };
            if info.resident_size > 0 {
                return Some(info.resident_size / 1024);
            }
        }

        let mut ru = std::mem::MaybeUninit::<Rusage>::zeroed();
        // SAFETY: Calling Darwin `getrusage(RUSAGE_SELF, &mut ru)` with a valid 144-byte
        // `Rusage` buffer matching the macOS LP64 ABI layout; checking return == 0 before reading.
        if unsafe { getrusage(RUSAGE_SELF, ru.as_mut_ptr()) } == 0 {
            // SAFETY: `getrusage` returned 0 and initialized the struct.
            let ru = unsafe { ru.assume_init() };
            if ru.ru_maxrss > 0 {
                Some((ru.ru_maxrss as u64) / 1024)
            } else {
                None
            }
        } else {
            None
        }
    }
    #[cfg(all(target_os = "macos", not(target_pointer_width = "64")))]
    {
        None
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_window_title_wiring_uses_localized_helper_not_literal() {
        let camera_src = include_str!("windows/camera.rs");
        let production = camera_src
            .split("#[cfg(test)]")
            .next()
            .expect("camera.rs must keep production code before tests");
        assert!(!production.contains("CapInk Camera"));
        assert!(production.contains("camera_window_title(locale)"));
    }

    #[test]
    fn overlay_wnd_proc_inner_stays_decomposed_under_pedantic_limit() {
        let overlay_src = include_str!("windows/overlay.rs");
        let production = overlay_src
            .rsplit_once("\n#[cfg(test)]\nmod tests {")
            .map(|(head, _)| head)
            .expect("overlay.rs must keep production code before mod tests");

        let mut found_inner = false;
        let mut helper_count = 0usize;
        let lines: Vec<&str> = production.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            let is_inner = line.starts_with("fn overlay_wnd_proc_inner(");
            let is_helper = line.starts_with("fn wnd_handle_");
            if is_inner || is_helper {
                let start = i;
                while i < lines.len() && lines[i] != "}" {
                    i += 1;
                }
                assert!(
                    i < lines.len(),
                    "unclosed function starting at line {}",
                    start + 1
                );
                let len = i - start + 1;
                assert!(
                    len <= 100,
                    "{} occupies {len} lines (must stay <= 100)",
                    line.trim()
                );
                if is_inner {
                    found_inner = true;
                } else {
                    helper_count += 1;
                }
            }
            i += 1;
        }
        assert!(
            found_inner,
            "overlay_wnd_proc_inner must exist in overlay.rs"
        );
        assert!(
            helper_count >= 20,
            "expected >= 20 wnd_handle_* helpers, found {helper_count}"
        );
    }

    #[test]
    fn macos_and_linux_capability_probes_report_truthful_stub_flags() {
        let mac = macos::probe_capabilities();
        assert_eq!(mac.os, "macos");
        assert!(!mac.gpu_available);
        assert!(!mac.capture_exclusion_supported);
        assert!(!mac.wintab_dll_present);
        assert!(!mac.monitors.is_empty());

        let lin = linux::probe_capabilities();
        assert_eq!(lin.os, "linux");
        assert!(!lin.gpu_available);
        assert!(!lin.capture_exclusion_supported);
        assert!(!lin.wintab_dll_present);
        assert!(!lin.monitors.is_empty());
    }

    #[test]
    fn platform_capabilities_monitors_have_valid_dimensions_and_dpi() {
        for caps in [macos::probe_capabilities(), linux::probe_capabilities()] {
            assert!(!caps.monitors.is_empty());
            for mon in &caps.monitors {
                assert!(mon.width > 0);
                assert!(mon.height > 0);
                assert!(mon.dpi_scale.is_finite() && (0.25..=8.0).contains(&mon.dpi_scale));
            }
        }
    }

    #[test]
    fn host_platform_probe_returns_non_empty_monitors_and_valid_dpi() {
        let caps = probe_platform_capabilities();
        assert!(!caps.os.is_empty());
        assert!(!caps.session_type.is_empty());
        assert!(!caps.gpu_backend.is_empty());
        assert!(!caps.monitors.is_empty());
        for mon in &caps.monitors {
            assert!(mon.width > 0);
            assert!(mon.height > 0);
            assert!(mon.dpi_scale.is_finite() && (0.25..=8.0).contains(&mon.dpi_scale));
        }
    }

    #[derive(Debug)]
    struct JsonTestErr(String);

    impl std::fmt::Display for JsonTestErr {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str(&self.0)
        }
    }

    impl std::error::Error for JsonTestErr {}

    impl serde::ser::Error for JsonTestErr {
        fn custom<T: std::fmt::Display>(msg: T) -> Self {
            Self(msg.to_string())
        }
    }

    impl serde::de::Error for JsonTestErr {
        fn custom<T: std::fmt::Display>(msg: T) -> Self {
            Self(msg.to_string())
        }
    }

    struct MiniJsonSerializer {
        out: String,
    }

    impl MiniJsonSerializer {
        fn push_escaped_str(&mut self, s: &str) {
            self.out.push('"');
            for ch in s.chars() {
                match ch {
                    '"' => self.out.push_str("\\\""),
                    '\\' => self.out.push_str("\\\\"),
                    '\n' => self.out.push_str("\\n"),
                    '\r' => self.out.push_str("\\r"),
                    '\t' => self.out.push_str("\\t"),
                    c => self.out.push(c),
                }
            }
            self.out.push('"');
        }
    }

    struct MiniJsonSeq<'a> {
        ser: &'a mut MiniJsonSerializer,
        first: bool,
    }

    impl serde::ser::SerializeSeq for MiniJsonSeq<'_> {
        type Ok = ();
        type Error = JsonTestErr;

        fn serialize_element<T: ?Sized + Serialize>(
            &mut self,
            value: &T,
        ) -> Result<(), JsonTestErr> {
            if !self.first {
                self.ser.out.push(',');
            }
            self.first = false;
            value.serialize(&mut *self.ser)
        }

        fn end(self) -> Result<(), JsonTestErr> {
            self.ser.out.push(']');
            Ok(())
        }
    }

    struct MiniJsonStruct<'a> {
        ser: &'a mut MiniJsonSerializer,
        first: bool,
    }

    impl serde::ser::SerializeStruct for MiniJsonStruct<'_> {
        type Ok = ();
        type Error = JsonTestErr;

        fn serialize_field<T: ?Sized + Serialize>(
            &mut self,
            key: &'static str,
            value: &T,
        ) -> Result<(), JsonTestErr> {
            if !self.first {
                self.ser.out.push(',');
            }
            self.first = false;
            self.ser.push_escaped_str(key);
            self.ser.out.push(':');
            value.serialize(&mut *self.ser)
        }

        fn end(self) -> Result<(), JsonTestErr> {
            self.ser.out.push('}');
            Ok(())
        }
    }

    impl<'a> serde::Serializer for &'a mut MiniJsonSerializer {
        type Ok = ();
        type Error = JsonTestErr;
        type SerializeSeq = MiniJsonSeq<'a>;
        type SerializeTuple = serde::ser::Impossible<(), JsonTestErr>;
        type SerializeTupleStruct = serde::ser::Impossible<(), JsonTestErr>;
        type SerializeTupleVariant = serde::ser::Impossible<(), JsonTestErr>;
        type SerializeMap = serde::ser::Impossible<(), JsonTestErr>;
        type SerializeStruct = MiniJsonStruct<'a>;
        type SerializeStructVariant = serde::ser::Impossible<(), JsonTestErr>;

        fn serialize_bool(self, v: bool) -> Result<(), JsonTestErr> {
            self.out.push_str(if v { "true" } else { "false" });
            Ok(())
        }
        fn serialize_i8(self, v: i8) -> Result<(), JsonTestErr> {
            self.serialize_i64(i64::from(v))
        }
        fn serialize_i16(self, v: i16) -> Result<(), JsonTestErr> {
            self.serialize_i64(i64::from(v))
        }
        fn serialize_i32(self, v: i32) -> Result<(), JsonTestErr> {
            self.serialize_i64(i64::from(v))
        }
        fn serialize_i64(self, v: i64) -> Result<(), JsonTestErr> {
            self.out.push_str(&v.to_string());
            Ok(())
        }
        fn serialize_u8(self, v: u8) -> Result<(), JsonTestErr> {
            self.serialize_u64(u64::from(v))
        }
        fn serialize_u16(self, v: u16) -> Result<(), JsonTestErr> {
            self.serialize_u64(u64::from(v))
        }
        fn serialize_u32(self, v: u32) -> Result<(), JsonTestErr> {
            self.serialize_u64(u64::from(v))
        }
        fn serialize_u64(self, v: u64) -> Result<(), JsonTestErr> {
            self.out.push_str(&v.to_string());
            Ok(())
        }
        fn serialize_f32(self, v: f32) -> Result<(), JsonTestErr> {
            self.out.push_str(&v.to_string());
            Ok(())
        }
        fn serialize_f64(self, v: f64) -> Result<(), JsonTestErr> {
            self.out.push_str(&v.to_string());
            Ok(())
        }
        fn serialize_char(self, v: char) -> Result<(), JsonTestErr> {
            self.push_escaped_str(&v.to_string());
            Ok(())
        }
        fn serialize_str(self, v: &str) -> Result<(), JsonTestErr> {
            self.push_escaped_str(v);
            Ok(())
        }
        fn serialize_bytes(self, _v: &[u8]) -> Result<(), JsonTestErr> {
            Err(JsonTestErr("unsupported bytes".into()))
        }
        fn serialize_none(self) -> Result<(), JsonTestErr> {
            self.out.push_str("null");
            Ok(())
        }
        fn serialize_some<T: ?Sized + Serialize>(self, v: &T) -> Result<(), JsonTestErr> {
            v.serialize(self)
        }
        fn serialize_unit(self) -> Result<(), JsonTestErr> {
            self.out.push_str("null");
            Ok(())
        }
        fn serialize_unit_struct(self, _name: &'static str) -> Result<(), JsonTestErr> {
            self.out.push_str("null");
            Ok(())
        }
        fn serialize_unit_variant(
            self,
            _name: &'static str,
            _idx: u32,
            variant: &'static str,
        ) -> Result<(), JsonTestErr> {
            self.push_escaped_str(variant);
            Ok(())
        }
        fn serialize_newtype_struct<T: ?Sized + Serialize>(
            self,
            _name: &'static str,
            value: &T,
        ) -> Result<(), JsonTestErr> {
            value.serialize(self)
        }
        fn serialize_newtype_variant<T: ?Sized + Serialize>(
            self,
            _name: &'static str,
            _idx: u32,
            _variant: &'static str,
            _value: &T,
        ) -> Result<(), JsonTestErr> {
            Err(JsonTestErr("unsupported newtype variant".into()))
        }
        fn serialize_seq(self, _len: Option<usize>) -> Result<Self::SerializeSeq, JsonTestErr> {
            self.out.push('[');
            Ok(MiniJsonSeq {
                ser: self,
                first: true,
            })
        }
        fn serialize_tuple(self, _len: usize) -> Result<Self::SerializeTuple, JsonTestErr> {
            Err(JsonTestErr("unsupported tuple".into()))
        }
        fn serialize_tuple_struct(
            self,
            _name: &'static str,
            _len: usize,
        ) -> Result<Self::SerializeTupleStruct, JsonTestErr> {
            Err(JsonTestErr("unsupported tuple struct".into()))
        }
        fn serialize_tuple_variant(
            self,
            _name: &'static str,
            _idx: u32,
            _variant: &'static str,
            _len: usize,
        ) -> Result<Self::SerializeTupleVariant, JsonTestErr> {
            Err(JsonTestErr("unsupported tuple variant".into()))
        }
        fn serialize_map(self, _len: Option<usize>) -> Result<Self::SerializeMap, JsonTestErr> {
            Err(JsonTestErr("unsupported map".into()))
        }
        fn serialize_struct(
            self,
            _name: &'static str,
            _len: usize,
        ) -> Result<Self::SerializeStruct, JsonTestErr> {
            self.out.push('{');
            Ok(MiniJsonStruct {
                ser: self,
                first: true,
            })
        }
        fn serialize_struct_variant(
            self,
            _name: &'static str,
            _idx: u32,
            _variant: &'static str,
            _len: usize,
        ) -> Result<Self::SerializeStructVariant, JsonTestErr> {
            Err(JsonTestErr("unsupported struct variant".into()))
        }
    }

    enum JsonVal {
        Bool(bool),
        Num(String),
        Str(String),
        Arr(Vec<JsonVal>),
        Obj(Vec<(String, JsonVal)>),
    }

    struct JsonParser<'a> {
        bytes: &'a [u8],
        pos: usize,
    }

    impl<'a> JsonParser<'a> {
        fn skip_ws(&mut self) {
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
                self.pos += 1;
            }
        }
        fn parse_str(&mut self) -> Result<String, JsonTestErr> {
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b'"') {
                return Err(JsonTestErr("expected '\"'".into()));
            }
            self.pos += 1;
            let mut s = String::new();
            while self.pos < self.bytes.len() {
                let b = self.bytes[self.pos];
                self.pos += 1;
                if b == b'"' {
                    return Ok(s);
                } else if b == b'\\' {
                    let esc = *self
                        .bytes
                        .get(self.pos)
                        .ok_or_else(|| JsonTestErr("eof in escape".into()))?;
                    self.pos += 1;
                    match esc {
                        b'"' => s.push('"'),
                        b'\\' => s.push('\\'),
                        b'n' => s.push('\n'),
                        b'r' => s.push('\r'),
                        b't' => s.push('\t'),
                        _ => s.push(esc as char),
                    }
                } else {
                    let start = self.pos - 1;
                    while self.pos < self.bytes.len()
                        && self.bytes[self.pos] != b'"'
                        && self.bytes[self.pos] != b'\\'
                    {
                        self.pos += 1;
                    }
                    let chunk = std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|e| JsonTestErr(e.to_string()))?;
                    s.push_str(chunk);
                }
            }
            Err(JsonTestErr("unterminated string".into()))
        }
        fn parse_val(&mut self) -> Result<JsonVal, JsonTestErr> {
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(b'"') => Ok(JsonVal::Str(self.parse_str()?)),
                Some(b't') => {
                    self.pos += 4;
                    Ok(JsonVal::Bool(true))
                }
                Some(b'f') => {
                    self.pos += 5;
                    Ok(JsonVal::Bool(false))
                }
                Some(b'[') => {
                    self.pos += 1;
                    let mut arr = Vec::new();
                    self.skip_ws();
                    if self.bytes.get(self.pos) == Some(&b']') {
                        self.pos += 1;
                        return Ok(JsonVal::Arr(arr));
                    }
                    loop {
                        arr.push(self.parse_val()?);
                        self.skip_ws();
                        match self.bytes.get(self.pos) {
                            Some(b',') => self.pos += 1,
                            Some(b']') => {
                                self.pos += 1;
                                break;
                            }
                            _ => return Err(JsonTestErr("expected ',' or ']'".into())),
                        }
                    }
                    Ok(JsonVal::Arr(arr))
                }
                Some(b'{') => {
                    self.pos += 1;
                    let mut obj = Vec::new();
                    self.skip_ws();
                    if self.bytes.get(self.pos) == Some(&b'}') {
                        self.pos += 1;
                        return Ok(JsonVal::Obj(obj));
                    }
                    loop {
                        let k = self.parse_str()?;
                        self.skip_ws();
                        if self.bytes.get(self.pos) != Some(&b':') {
                            return Err(JsonTestErr("expected ':'".into()));
                        }
                        self.pos += 1;
                        let v = self.parse_val()?;
                        obj.push((k, v));
                        self.skip_ws();
                        match self.bytes.get(self.pos) {
                            Some(b',') => self.pos += 1,
                            Some(b'}') => {
                                self.pos += 1;
                                break;
                            }
                            _ => return Err(JsonTestErr("expected ',' or '}'".into())),
                        }
                    }
                    Ok(JsonVal::Obj(obj))
                }
                Some(_) => {
                    let start = self.pos;
                    while self.pos < self.bytes.len()
                        && matches!(
                            self.bytes[self.pos],
                            b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E'
                        )
                    {
                        self.pos += 1;
                    }
                    let num = std::str::from_utf8(&self.bytes[start..self.pos])
                        .map_err(|e| JsonTestErr(e.to_string()))?
                        .to_owned();
                    Ok(JsonVal::Num(num))
                }
                None => Err(JsonTestErr("unexpected eof".into())),
            }
        }
    }

    struct MiniSeqAccess<'a>(std::slice::Iter<'a, JsonVal>);
    impl<'de> serde::de::SeqAccess<'de> for MiniSeqAccess<'_> {
        type Error = JsonTestErr;
        fn next_element_seed<T: serde::de::DeserializeSeed<'de>>(
            &mut self,
            seed: T,
        ) -> Result<Option<T::Value>, JsonTestErr> {
            match self.0.next() {
                Some(v) => seed.deserialize(v).map(Some),
                None => Ok(None),
            }
        }
    }

    struct MiniMapAccess<'a> {
        iter: std::slice::Iter<'a, (String, JsonVal)>,
        val: Option<&'a JsonVal>,
    }
    impl<'de> serde::de::MapAccess<'de> for MiniMapAccess<'_> {
        type Error = JsonTestErr;
        fn next_key_seed<K: serde::de::DeserializeSeed<'de>>(
            &mut self,
            seed: K,
        ) -> Result<Option<K::Value>, JsonTestErr> {
            match self.iter.next() {
                Some((k, v)) => {
                    self.val = Some(v);
                    seed.deserialize(serde::de::value::StrDeserializer::<JsonTestErr>::new(k))
                        .map(Some)
                }
                None => Ok(None),
            }
        }
        fn next_value_seed<V: serde::de::DeserializeSeed<'de>>(
            &mut self,
            seed: V,
        ) -> Result<V::Value, JsonTestErr> {
            seed.deserialize(self.val.take().unwrap())
        }
    }

    struct MiniEnumAccess<'a>(&'a str);
    impl<'de> serde::de::EnumAccess<'de> for MiniEnumAccess<'_> {
        type Error = JsonTestErr;
        type Variant = Self;
        fn variant_seed<V: serde::de::DeserializeSeed<'de>>(
            self,
            seed: V,
        ) -> Result<(V::Value, Self::Variant), JsonTestErr> {
            let v = seed.deserialize(serde::de::value::StrDeserializer::<JsonTestErr>::new(
                self.0,
            ))?;
            Ok((v, self))
        }
    }
    impl<'de> serde::de::VariantAccess<'de> for MiniEnumAccess<'_> {
        type Error = JsonTestErr;
        fn unit_variant(self) -> Result<(), JsonTestErr> {
            Ok(())
        }
        fn newtype_variant_seed<T: serde::de::DeserializeSeed<'de>>(
            self,
            _seed: T,
        ) -> Result<T::Value, JsonTestErr> {
            Err(JsonTestErr("unsupported".into()))
        }
        fn tuple_variant<V: serde::de::Visitor<'de>>(
            self,
            _len: usize,
            _visitor: V,
        ) -> Result<V::Value, JsonTestErr> {
            Err(JsonTestErr("unsupported".into()))
        }
        fn struct_variant<V: serde::de::Visitor<'de>>(
            self,
            _fields: &'static [&'static str],
            _visitor: V,
        ) -> Result<V::Value, JsonTestErr> {
            Err(JsonTestErr("unsupported".into()))
        }
    }

    impl<'de> serde::Deserializer<'de> for &JsonVal {
        type Error = JsonTestErr;
        fn deserialize_any<V: serde::de::Visitor<'de>>(
            self,
            visitor: V,
        ) -> Result<V::Value, JsonTestErr> {
            match self {
                JsonVal::Bool(b) => visitor.visit_bool(*b),
                JsonVal::Str(s) => visitor.visit_str(s),
                JsonVal::Num(n) => {
                    if n.contains('.') {
                        visitor.visit_f64(n.parse().map_err(|_| JsonTestErr("bad float".into()))?)
                    } else if n.starts_with('-') {
                        visitor.visit_i64(n.parse().map_err(|_| JsonTestErr("bad int".into()))?)
                    } else {
                        visitor.visit_u64(n.parse().map_err(|_| JsonTestErr("bad uint".into()))?)
                    }
                }
                JsonVal::Arr(a) => visitor.visit_seq(MiniSeqAccess(a.iter())),
                JsonVal::Obj(o) => visitor.visit_map(MiniMapAccess {
                    iter: o.iter(),
                    val: None,
                }),
            }
        }
        fn deserialize_newtype_struct<V: serde::de::Visitor<'de>>(
            self,
            _name: &'static str,
            visitor: V,
        ) -> Result<V::Value, JsonTestErr> {
            visitor.visit_newtype_struct(self)
        }
        fn deserialize_enum<V: serde::de::Visitor<'de>>(
            self,
            _name: &'static str,
            _variants: &'static [&'static str],
            visitor: V,
        ) -> Result<V::Value, JsonTestErr> {
            match self {
                JsonVal::Str(s) => visitor.visit_enum(MiniEnumAccess(s)),
                _ => Err(JsonTestErr("expected string enum".into())),
            }
        }
        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
            bytes byte_buf option unit unit_struct seq tuple tuple_struct map struct
            identifier ignored_any
        }
    }

    fn test_to_json<T: Serialize>(v: &T) -> String {
        let mut ser = MiniJsonSerializer { out: String::new() };
        v.serialize(&mut ser).unwrap();
        ser.out
    }

    fn test_from_json<T: for<'de> Deserialize<'de>>(s: &str) -> T {
        let mut parser = JsonParser {
            bytes: s.as_bytes(),
            pos: 0,
        };
        let val = parser.parse_val().unwrap();
        T::deserialize(&val).unwrap()
    }

    #[test]
    fn platform_capabilities_serde_json_roundtrip() {
        let original = probe_platform_capabilities();
        let json = test_to_json(&original);
        let decoded: PlatformCapabilities = test_from_json(&json);
        assert_eq!(decoded.os, original.os);
        assert_eq!(decoded.session_type, original.session_type);
        assert_eq!(decoded.monitors, original.monitors);
        assert_eq!(decoded.gpu_backend, original.gpu_backend);
        assert_eq!(decoded.gpu_available, original.gpu_available);
        assert_eq!(decoded.wintab_dll_present, original.wintab_dll_present);
        assert_eq!(
            decoded.capture_exclusion_supported,
            original.capture_exclusion_supported
        );
        assert_eq!(decoded.logical_cores, original.logical_cores);
        assert_eq!(decoded.total_ram_mb, original.total_ram_mb);
        assert_eq!(decoded.simd_tier, original.simd_tier);
        assert_eq!(decoded.gpu_vendor, original.gpu_vendor);
        assert_eq!(decoded.gpu_name, original.gpu_name);
        assert_eq!(decoded.gpu_vram_mb, original.gpu_vram_mb);
        assert_eq!(decoded.power_source, original.power_source);
        assert_eq!(decoded.recommended_profile, original.recommended_profile);
        assert_eq!(decoded.notes, original.notes);

        let hw_spec = probe_hardware_spec();
        assert!(hw_spec.logical_cores >= 1);
        let rec = recommend_profile(&hw_spec, PerformanceProfile::Auto);
        assert_eq!(rec.recommended.as_str(), original.recommended_profile);
        assert_eq!(
            parse_proc_meminfo_mb("MemTotal:       32768000 kB\n"),
            Some(32_000)
        );
        assert_eq!(parse_proc_meminfo_mb("MemFree: 1000 kB\n"), None);
        assert_eq!(parse_pci_vendor_hex("0x10de\n"), Some(0x10DE));
        assert_eq!(parse_pci_vendor_hex("0x1002\n"), Some(0x1002));
        assert_eq!(GpuAdapterInfo::default().vendor, GpuVendor::Unknown);

        let vis_json = test_to_json(&CaptureVisibility::ExcludedFromCapture);
        let vis_decoded: CaptureVisibility = test_from_json(&vis_json);
        assert_eq!(vis_decoded, CaptureVisibility::ExcludedFromCapture);
    }

    #[test]
    fn linux_probe_capabilities_from_env_covers_all_compositor_and_wsl_branches() {
        // 1. KDE Wayland
        let kde = linux::probe_capabilities_from_env(Some("wayland-0"), None, Some("KDE"), None);
        assert_eq!(kde.os, "linux");
        assert_eq!(kde.session_type, "wayland (KDE)");
        assert!(kde.notes.iter().any(|n| n.contains("zwlr_layer_shell_v1")));
        assert!(!kde.notes.iter().any(|n| n.contains("WSL2")));

        // 2. Hyprland Wayland
        let hypr =
            linux::probe_capabilities_from_env(Some("wayland-1"), None, Some("Hyprland"), None);
        assert_eq!(hypr.session_type, "wayland (Hyprland)");
        assert!(hypr.notes.iter().any(|n| n.contains("zwlr_layer_shell_v1")));
        assert!(!hypr.notes.iter().any(|n| n.contains("WSL2")));

        // 3. GNOME Wayland
        let gnome =
            linux::probe_capabilities_from_env(Some("wayland-0"), None, Some("ubuntu:GNOME"), None);
        assert_eq!(gnome.session_type, "wayland (ubuntu:GNOME)");
        assert!(gnome.notes.iter().any(|n| n.contains("GNOME Mutter")));

        // 4. X11
        let x11 = linux::probe_capabilities_from_env(None, Some(":0"), Some("XFCE"), None);
        assert_eq!(x11.session_type, "x11 (XFCE)");
        assert!(x11.notes.iter().any(|n| n.contains("XShape")));

        // 5. WSL (both Wayland and headless/X11)
        let wsl_wayland = linux::probe_capabilities_from_env(
            Some("wayland-0"),
            Some(":0"),
            Some("Weston"),
            Some("Ubuntu-24.04"),
        );
        assert_eq!(wsl_wayland.session_type, "wayland (Weston)");
        assert!(
            wsl_wayland
                .notes
                .iter()
                .any(|n| n.contains("wlr-layer-shell"))
        );
        assert!(
            wsl_wayland
                .notes
                .iter()
                .any(|n| n.contains("WSL2 detected"))
        );

        let wsl_headless =
            linux::probe_capabilities_from_env(None, None, None, Some("Ubuntu-24.04"));
        assert_eq!(wsl_headless.session_type, "headless ()");
        assert!(
            wsl_headless
                .notes
                .iter()
                .any(|n| n.contains("WSL2 detected"))
        );
    }

    #[test]
    fn current_process_rss_kb_reports_nonzero_and_proc_parser_handles_valid_and_invalid() {
        assert_eq!(
            parse_proc_status_rss_kb("Name:\tcapink\nVmRSS:\t  18432 kB\nThreads:\t2\n"),
            Some(18_432)
        );
        assert_eq!(parse_proc_status_rss_kb("VmRSS: 0 KB\n"), Some(0));
        assert_eq!(parse_proc_status_rss_kb("VmRSS: 512\n"), Some(512));
        assert_eq!(parse_proc_status_rss_kb("VmRSS: 100 MB\n"), None);
        assert_eq!(parse_proc_status_rss_kb("VmRSS_Extra: 100 kB\n"), None);
        assert_eq!(parse_proc_status_rss_kb(""), None);

        #[cfg(any(target_os = "windows", target_os = "linux", target_os = "macos"))]
        {
            let rss = current_process_rss_kb().expect("RSS should be available on host OS");
            assert!(rss > 0, "expected positive RSS in KiB, got {rss}");
        }
    }

    #[test]
    fn display_probe_returns_valid_non_empty_monitors() {
        let probe = PlatformMonitorProbe;
        let mons = probe.enumerate_monitors();
        assert!(!mons.is_empty());
        for mon in &mons {
            assert!(mon.width > 0);
            assert!(mon.height > 0);
            assert!(mon.dpi_scale.is_finite() && (0.25..=8.0).contains(&mon.dpi_scale));
        }

        let mac_mons = macos::MacosDisplayProbe.enumerate_monitors();
        assert!(!mac_mons.is_empty());
        let lin_mons = linux::LinuxDisplayProbe.enumerate_monitors();
        assert!(!lin_mons.is_empty());
    }

    #[test]
    fn linux_drm_mode_parser_and_connector_probe_handle_valid_and_invalid_inputs() {
        assert_eq!(
            linux::parse_drm_mode_resolution("3840x2160\n1920x1080\n"),
            Some((3840, 2160))
        );
        assert_eq!(
            linux::parse_drm_mode_resolution("\n  2560x1440p \n"),
            Some((2560, 1440))
        );
        assert_eq!(
            linux::parse_drm_mode_resolution("1920x1080i"),
            Some((1920, 1080))
        );
        assert_eq!(linux::parse_drm_mode_resolution(""), None);
        assert_eq!(linux::parse_drm_mode_resolution("0x1080"), None);
        assert_eq!(linux::parse_drm_mode_resolution("1920x0"), None);
        assert_eq!(linux::parse_drm_mode_resolution("badmode"), None);
        assert_eq!(linux::parse_drm_mode_resolution("1920x1080@60"), None);

        let uniq = format!(
            "capink-drm-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        );
        let root = std::env::temp_dir().join(uniq);
        let _ = std::fs::remove_dir_all(&root);

        // Missing DRM dir falls back safely to 1920x1080
        let fallback = linux::probe_linux_drm_monitors_from_dir(&root);
        assert_eq!(fallback.len(), 1);
        assert_eq!((fallback[0].width, fallback[0].height), (1920, 1080));

        // Sorted connected outputs concatenate horizontally; disconnected outputs are skipped
        let c0_dp1 = root.join("card0-DP-1");
        let c0_hdmi = root.join("card0-HDMI-A-1");
        let c1_edp = root.join("card1-eDP-1");
        std::fs::create_dir_all(&c0_dp1).unwrap();
        std::fs::create_dir_all(&c0_hdmi).unwrap();
        std::fs::create_dir_all(&c1_edp).unwrap();
        std::fs::write(c0_dp1.join("status"), "connected\n").unwrap();
        std::fs::write(c0_dp1.join("modes"), "3440x1440\n2560x1440\n").unwrap();
        std::fs::write(c0_hdmi.join("status"), "disconnected\n").unwrap();
        std::fs::write(c0_hdmi.join("modes"), "1920x1080\n").unwrap();
        std::fs::write(c1_edp.join("status"), "connected\n").unwrap();
        std::fs::write(c1_edp.join("modes"), "2560x1600p\n").unwrap();

        let mons = linux::probe_linux_drm_monitors_from_dir(&root);
        assert_eq!(mons.len(), 2);
        assert_eq!((mons[0].x, mons[0].width, mons[0].height), (0, 3440, 1440));
        assert_eq!(
            (mons[1].x, mons[1].width, mons[1].height),
            (3440, 2560, 1600)
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn macos_pmset_output_maps_to_power_source() {
        use capink_core::hardware::PowerSource;
        let ac = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged; 0:00 remaining present: true\n";
        let bat = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t54%; discharging; 3:10 remaining present: true\n";
        assert_eq!(macos::parse_pmset_power_source(ac), PowerSource::Ac);
        assert_eq!(macos::parse_pmset_power_source(bat), PowerSource::Battery);
        assert_eq!(macos::parse_pmset_power_source(""), PowerSource::Unknown);
        assert_eq!(
            macos::parse_pmset_power_source("Now drawing from 'Mystery'"),
            PowerSource::Unknown
        );
    }

    #[test]
    fn linux_xrandr_listmonitors_yields_real_origins_primary_first() {
        let raw = "Monitors: 3\n 0: +HDMI-1 1920/509x1080/286+0+0  HDMI-1\n 1: +*DP-1 2560/597x1440/336+1920+0  DP-1\n 2: +eDP-1 1280/300x720/170-1280+360  eDP-1\n";
        let mons = linux::parse_xrandr_listmonitors(raw);
        assert_eq!(mons.len(), 3);
        assert_eq!(
            (mons[0].x, mons[0].y, mons[0].width, mons[0].height),
            (1920, 0, 2560, 1440)
        );
        assert_eq!((mons[1].x, mons[1].y), (0, 0));
        assert_eq!((mons[2].x, mons[2].y, mons[2].width), (-1280, 360, 1280));
        assert_eq!(mons[0].id, capink_core::MonitorId(1));
        assert!(linux::parse_xrandr_listmonitors("Monitors: 0\n").is_empty());
        assert!(linux::parse_xrandr_listmonitors("garbage 0: x").is_empty());
    }

    #[test]
    fn linux_xrandr_listmonitors_tolerates_odd_output() {
        // CRLF, no physical size, no primary, overflowing and malformed geometries, and a
        // `Monitors:` header with a digit-free index must not panic or produce bogus monitors.
        let raw = "Monitors: 6\r\n 0: +VIRTUAL1 1920x1080+0+0  VIRTUAL1\r\n 1: +DP-2 99999999999/1x1080/1+0+0  DP-2\n 2: +DP-3 1280/1x720/1+5000000000+0  DP-3\n 3: +DP-4 1280/1x720/1+  DP-4\n 4: +DP-5\n x: +DP-6 800/1x600/1+0+0  DP-6\n 5: +DP-7 0/0x0/0+0+0  DP-7\n\n 6: +DP-8 1024/1x768/1-0-0 DP-8\n";
        let mons = linux::parse_xrandr_listmonitors(raw);
        let geo: Vec<_> = mons.iter().map(|m| (m.x, m.y, m.width, m.height)).collect();
        assert_eq!(geo, vec![(0, 0, 1920, 1080), (0, 0, 1024, 768)]);
        assert_eq!(mons[0].id, capink_core::MonitorId(1));
        assert_eq!(mons[1].id, capink_core::MonitorId(2));
    }

    #[test]
    fn linux_monitor_layout_source_is_reported_and_fallback_is_flagged() {
        let missing = std::env::temp_dir().join("capink-drm-missing-for-source-test");
        let _ = std::fs::remove_dir_all(&missing);
        let (mons, source) = linux::probe_linux_drm_monitors_checked(&missing);
        assert_eq!(mons.len(), 1);
        assert_eq!(source, linux::MonitorLayoutSource::FictionalFallback);
        assert!(source.note().unwrap().contains("fictional"));
        assert!(
            linux::MonitorLayoutSource::DrmSynthesizedOrigins
                .note()
                .unwrap()
                .contains("synthesized")
        );
        assert!(linux::MonitorLayoutSource::Xrandr.note().is_none());
    }
}
