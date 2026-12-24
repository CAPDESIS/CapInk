use crate::i18n::{Locale, UiKey, tr};
use crate::quality::QualityTier;
use serde::{Deserialize, Serialize};

/// Identified GPU hardware vendor via PCI vendor ID or platform probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum GpuVendor {
    /// NVIDIA discrete or workstation GPU.
    Nvidia,
    /// AMD Radeon discrete or integrated GPU.
    Amd,
    /// Intel integrated or Arc GPU.
    Intel,
    /// Apple Silicon unified GPU.
    Apple,
    /// Qualcomm Adreno GPU.
    Qualcomm,
    /// Software rasterizer such as Microsoft WARP or llvmpipe.
    SoftwareWarp,
    /// Unrecognized or unreported vendor.
    #[default]
    Unknown,
}

impl GpuVendor {
    /// Maps a standard PCI vendor ID (`DXGI_ADAPTER_DESC1.VendorId` / Linux `/sys/class/drm/.../vendor`).
    pub const fn from_pci_vendor_id(vendor_id: u32) -> Self {
        match vendor_id {
            0x10DE => Self::Nvidia,
            0x1002 | 0x1022 => Self::Amd,
            0x8086 => Self::Intel,
            0x106B => Self::Apple,
            0x5143 => Self::Qualcomm,
            0x1414 => Self::SoftwareWarp,
            _ => Self::Unknown,
        }
    }

    /// Returns the human-readable vendor name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Nvidia => "NVIDIA",
            Self::Amd => "AMD",
            Self::Intel => "Intel",
            Self::Apple => "Apple",
            Self::Qualcomm => "Qualcomm",
            Self::SoftwareWarp => "Software/WARP",
            Self::Unknown => "Unknown",
        }
    }
}

/// Performance tier classification of a GPU adapter.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum GpuClass {
    /// No GPU adapter reported.
    #[default]
    None,
    /// CPU-based software rasterizer.
    Software,
    /// Integrated GPU sharing system memory.
    Integrated,
    /// Discrete GPU with standard VRAM capacity.
    Discrete,
    /// Discrete GPU with high VRAM capacity (`>= 3 GiB`, or `>= 4 GiB` unified Apple Silicon).
    DiscreteHighVram,
}

/// Probed GPU adapter summary used for hardware profile recommendations and telemetry.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GpuAdapterInfo {
    /// Adapter display name reported by the graphics backend.
    pub name: String,
    /// Classified hardware vendor.
    pub vendor: GpuVendor,
    /// PCI device identifier (or `0` when unavailable).
    pub device_id: u32,
    /// Dedicated video memory in MiB (or unified budget for Apple Silicon).
    pub dedicated_vram_mb: u64,
    /// Shared system memory available to the adapter in MiB.
    pub shared_memory_mb: u64,
    /// Whether the adapter is a software fallback rasterizer.
    pub is_software: bool,
    /// Derived performance tier classification.
    pub class: GpuClass,
}

impl GpuAdapterInfo {
    /// Builds an adapter summary and computes its [`GpuClass`] tier.
    pub fn classify(
        name: String,
        vendor: GpuVendor,
        device_id: u32,
        dedicated_vram_mb: u64,
        shared_memory_mb: u64,
        is_software: bool,
    ) -> Self {
        let class = if is_software || vendor == GpuVendor::SoftwareWarp {
            GpuClass::Software
        } else if (vendor != GpuVendor::Apple && dedicated_vram_mb >= 3072)
            || (vendor == GpuVendor::Apple && dedicated_vram_mb >= 4096)
        {
            GpuClass::DiscreteHighVram
        } else if dedicated_vram_mb >= 1024
            && matches!(
                vendor,
                GpuVendor::Nvidia | GpuVendor::Amd | GpuVendor::Intel
            )
        {
            GpuClass::Discrete
        } else if dedicated_vram_mb > 0 || shared_memory_mb > 0 || vendor != GpuVendor::Unknown {
            GpuClass::Integrated
        } else {
            GpuClass::None
        };
        Self {
            name,
            vendor,
            device_id,
            dedicated_vram_mb,
            shared_memory_mb,
            is_software,
            class,
        }
    }
}

/// CPU SIMD instruction-set tier detected at runtime.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum SimdTier {
    /// Portable scalar code path with no SIMD acceleration.
    #[default]
    Scalar,
    /// ARM NEON instruction set.
    Neon,
    /// x86-64 SSE4.2 instruction set.
    Sse42,
    /// x86-64 AVX2 instruction set.
    Avx2,
    /// x86-64 AVX-512 instruction set.
    Avx512,
}

impl SimdTier {
    /// Returns the human-readable SIMD instruction-set label.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Avx512 => "AVX-512",
            Self::Avx2 => "AVX2",
            Self::Sse42 => "SSE4.2",
            Self::Neon => "NEON",
            Self::Scalar => "Scalar",
        }
    }
}

/// Host power state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PowerSource {
    /// Connected to mains/AC power.
    Ac,
    /// Running on battery power.
    Battery,
    /// Power source could not be determined.
    #[default]
    Unknown,
}

impl PowerSource {
    /// Returns the human-readable power source label.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ac => "AC",
            Self::Battery => "Battery",
            Self::Unknown => "Unknown",
        }
    }
}

/// User-selectable or hardware-auto-selected CapInk performance profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PerformanceProfile {
    /// Automatically selects a profile from probed hardware and power state.
    #[default]
    Auto,
    /// Low-power profile capped for battery life and minimal CPU/GPU usage.
    Eco,
    /// Balanced profile for everyday laptops and integrated GPUs.
    Balanced,
    /// High-throughput profile for workstation CPUs and capable GPUs.
    Performance,
    /// Unthrottled profile allowing maximum quality and worker parallelism.
    Ultra,
}

impl PerformanceProfile {
    /// Comparable tier rank (`Eco=1 < Balanced=2 < Performance=3 < Ultra=4`); `Auto` maps to `0`.
    pub const fn rank(self) -> u8 {
        match self {
            Self::Auto => 0,
            Self::Eco => 1,
            Self::Balanced => 2,
            Self::Performance => 3,
            Self::Ultra => 4,
        }
    }

    /// Returns the canonical display label for this profile.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Eco => "Eco",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
            Self::Ultra => "Ultra",
        }
    }

    /// Parses a profile name case-insensitively, accepting common aliases.
    pub fn from_str_lossy(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "eco" | "low" | "battery" => Some(Self::Eco),
            "balanced" | "balance" | "normal" => Some(Self::Balanced),
            "performance" | "perf" | "high" => Some(Self::Performance),
            "ultra" | "max" => Some(Self::Ultra),
            _ => None,
        }
    }
}

/// `target_fps == 0` adapts automatically to the active display's native refresh rate.
pub const TARGET_FPS_AUTO: u16 = 0;
/// Minimum allowed explicit FPS cap.
pub const TARGET_FPS_MIN: u16 = 30;
/// Uncapped target FPS ceiling (`1000 Hz`).
pub const TARGET_FPS_UNCAPPED: u16 = 1000;

fn default_display_refresh_hz() -> u16 {
    60
}

/// Normalizes a user-configured FPS limit (`0` stays `Auto`, positive values clamp to `30..=1000`).
#[inline]
pub fn sanitize_target_fps(raw: u16) -> u16 {
    if raw == TARGET_FPS_AUTO {
        TARGET_FPS_AUTO
    } else {
        raw.clamp(TARGET_FPS_MIN, TARGET_FPS_UNCAPPED)
    }
}

/// Parses `--max-fps` CLI strings (`auto`/`native`/`0`, `uncapped`/`unlimited`/`max`, or integer Hz).
pub fn parse_target_fps_override(raw: &str) -> Option<u16> {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "auto" | "native" | "0" => Some(TARGET_FPS_AUTO),
        "uncapped" | "unlimited" | "max" | "off" => Some(TARGET_FPS_UNCAPPED),
        _ => lower.parse::<u16>().ok().map(sanitize_target_fps),
    }
}

/// Resolves the effective refresh rate for frame budgets and animation pacing:
/// - Explicit `requested_fps > 0` always honors the user's chosen cap (`30..=1000`).
/// - `requested_fps == 0` (`Auto`) matches `monitor_hz` (`60–480Hz+`), or `<= 60 Hz` under `Eco`.
#[inline]
pub fn resolve_effective_target_fps(
    monitor_hz: u16,
    requested_fps: u16,
    effective_profile: PerformanceProfile,
) -> u16 {
    let mon = if monitor_hz <= 1 {
        60
    } else {
        monitor_hz.clamp(TARGET_FPS_MIN, TARGET_FPS_UNCAPPED)
    };
    if requested_fps > 0 {
        requested_fps.clamp(TARGET_FPS_MIN, TARGET_FPS_UNCAPPED)
    } else if effective_profile == PerformanceProfile::Eco {
        mon.min(60)
    } else {
        mon
    }
}

/// Converts a target FPS (`30..=1000`) into frame budget in microseconds.
#[inline]
pub fn frame_budget_us_for_fps(fps: u16) -> u64 {
    let safe = u64::from(fps.clamp(TARGET_FPS_MIN, TARGET_FPS_UNCAPPED));
    1_000_000 / safe
}

/// Converts a target FPS (`30..=1000`) into Win32 `SetTimer` animation cadence (`4..=33 ms`).
#[inline]
pub fn animation_timer_ms_for_fps(fps: u16) -> u32 {
    let safe = u32::from(fps.clamp(TARGET_FPS_MIN, TARGET_FPS_UNCAPPED));
    (1_000 / safe).clamp(4, 33)
}

/// Host hardware characteristics inspected at startup or via `--check-env`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HardwareProfileSpec {
    /// Number of logical CPU cores available to the process.
    pub logical_cores: usize,
    /// Total installed physical RAM in MiB.
    pub total_ram_mb: u64,
    /// Detected CPU SIMD tier.
    pub simd_tier: SimdTier,
    /// Primary GPU adapter information, if probed.
    pub primary_gpu: Option<GpuAdapterInfo>,
    /// Number of graphics adapters detected on the host.
    pub gpu_count: usize,
    /// Current AC or battery power source.
    pub power_source: PowerSource,
    /// Whether the operating system battery-saver mode is active.
    pub battery_saver: bool,
    /// Combined active display area in megapixels.
    pub total_display_megapixels: f32,
    /// Highest refresh rate in Hz across active displays.
    #[serde(default = "default_display_refresh_hz")]
    pub max_display_refresh_hz: u16,
}

impl Default for HardwareProfileSpec {
    fn default() -> Self {
        Self {
            logical_cores: 4,
            total_ram_mb: 8192,
            simd_tier: SimdTier::Scalar,
            primary_gpu: None,
            gpu_count: 0,
            power_source: PowerSource::Unknown,
            battery_saver: false,
            total_display_megapixels: 2.1,
            max_display_refresh_hz: 60,
        }
    }
}

/// Non-blocking warning when the user explicitly overrides above hardware recommendation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProfileAdvisoryCode {
    /// Host is currently on battery or in battery-saver mode.
    OnBattery,
    /// Host RAM is below the recommended threshold for the chosen profile.
    LowRam,
    /// Only software rasterization (no hardware GPU) is available.
    SoftwareGpuOnly,
    /// Ultra profile was requested on an integrated GPU.
    IntegratedGpuForUltra,
    /// Host logical core count is below the recommended threshold.
    LowCoreCount,
}

impl ProfileAdvisoryCode {
    /// Returns the localized advisory explanation string for `locale`.
    pub fn localized_message(self, locale: Locale) -> &'static str {
        let key = match self {
            Self::OnBattery => UiKey::AdvisoryOnBattery,
            Self::LowRam => UiKey::AdvisoryLowRam,
            Self::SoftwareGpuOnly => UiKey::AdvisorySoftwareGpuOnly,
            Self::IntegratedGpuForUltra => UiKey::AdvisoryIntegratedGpuForUltra,
            Self::LowCoreCount => UiKey::AdvisoryLowCoreCount,
        };
        tr(locale, key)
    }
}

/// Advisory warning pairing a reason code with requested and recommended profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileAdvisory {
    /// Specific hardware or power condition triggering the advisory.
    pub code: ProfileAdvisoryCode,
    /// Profile explicitly selected by the user.
    pub requested: PerformanceProfile,
    /// Profile recommended by the hardware heuristic.
    pub recommended: PerformanceProfile,
}

/// Resolved runtime parameters derived from hardware spec + requested profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareRecommendation {
    /// Profile recommended automatically for this host.
    pub recommended: PerformanceProfile,
    /// Profile actually applied (honoring explicit overrides).
    pub effective: PerformanceProfile,
    /// Upper quality tier ceiling for adaptive degradation.
    pub max_quality_tier: QualityTier,
    /// Effective target frame rate in Hz.
    pub target_fps: u16,
    /// Frame budget derived from [`Self::target_fps`] in microseconds.
    pub target_frame_budget_us: u64,
    /// Whether battery power forces [`QualityTier::Q0LowLatency`].
    pub force_q0_on_battery: bool,
    /// Maximum worker threads recommended for CPU-bound work.
    pub max_worker_threads: usize,
    /// Whether the renderer should prefer a discrete/high-performance GPU.
    pub prefer_high_perf_gpu: bool,
    /// Optional non-blocking advisory when the user overrides above [`Self::recommended`].
    pub advisory: Option<ProfileAdvisory>,
}

/// Computes the recommended profile and worker/GPU scaling for any host hardware spec.
///
/// Explicit user overrides above `recommended` are ALWAYS honored cleanly and emit a
/// non-blocking `ProfileAdvisory` explaining the hardware trade-off.
pub fn recommend_profile(
    spec: &HardwareProfileSpec,
    requested: PerformanceProfile,
) -> HardwareRecommendation {
    let cores = spec.logical_cores.max(1);
    let ram = spec.total_ram_mb;
    let gpu_class = spec
        .primary_gpu
        .as_ref()
        .map(|g| g.class)
        .unwrap_or(GpuClass::None);

    let recommended = if spec.power_source == PowerSource::Battery || spec.battery_saver {
        PerformanceProfile::Eco
    } else if cores >= 12
        && ram >= 16_000
        && matches!(gpu_class, GpuClass::Discrete | GpuClass::DiscreteHighVram)
    {
        PerformanceProfile::Ultra
    } else if cores >= 8
        && ram >= 8_000
        && matches!(
            gpu_class,
            GpuClass::Integrated | GpuClass::Discrete | GpuClass::DiscreteHighVram
        )
    {
        PerformanceProfile::Performance
    } else if cores >= 4 && ram >= 4_000 && gpu_class != GpuClass::Software {
        PerformanceProfile::Balanced
    } else {
        PerformanceProfile::Eco
    };

    let effective = match requested {
        PerformanceProfile::Auto => recommended,
        explicit => explicit,
    };

    let (max_quality_tier, force_q0_on_battery, max_worker_threads, prefer_high_perf_gpu) =
        match effective {
            PerformanceProfile::Auto => unreachable!(),
            PerformanceProfile::Eco => (QualityTier::Q1Balanced, true, cores.clamp(1, 2), false),
            PerformanceProfile::Balanced => (
                QualityTier::Q2High,
                true,
                (cores / 2).clamp(1, 16).min(cores),
                false,
            ),
            PerformanceProfile::Performance => (
                QualityTier::Q3Ultra,
                true,
                cores.saturating_sub(1).clamp(1, 32).min(cores),
                true,
            ),
            PerformanceProfile::Ultra => (QualityTier::Q3Ultra, false, cores.clamp(1, 64), true),
        };
    let target_fps =
        resolve_effective_target_fps(spec.max_display_refresh_hz, TARGET_FPS_AUTO, effective);
    let target_frame_budget_us = frame_budget_us_for_fps(target_fps);

    let advisory = if requested != PerformanceProfile::Auto && effective.rank() > recommended.rank()
    {
        let code = if spec.power_source == PowerSource::Battery || spec.battery_saver {
            ProfileAdvisoryCode::OnBattery
        } else if gpu_class == GpuClass::Software || gpu_class == GpuClass::None {
            ProfileAdvisoryCode::SoftwareGpuOnly
        } else if ram < 8_000 {
            ProfileAdvisoryCode::LowRam
        } else if effective == PerformanceProfile::Ultra && gpu_class == GpuClass::Integrated {
            ProfileAdvisoryCode::IntegratedGpuForUltra
        } else {
            ProfileAdvisoryCode::LowCoreCount
        };
        Some(ProfileAdvisory {
            code,
            requested: effective,
            recommended,
        })
    } else {
        None
    };

    HardwareRecommendation {
        recommended,
        effective,
        max_quality_tier,
        target_fps,
        target_frame_budget_us,
        force_q0_on_battery,
        max_worker_threads,
        prefer_high_perf_gpu,
        advisory,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn high_core_workstation_with_nvidia_dgpu_recommends_ultra_and_scales_32_cores() {
        let spec = HardwareProfileSpec {
            logical_cores: 32,
            total_ram_mb: 65_536,
            simd_tier: SimdTier::Avx2,
            primary_gpu: Some(GpuAdapterInfo::classify(
                "NVIDIA GeForce RTX 4080".to_owned(),
                GpuVendor::Nvidia,
                0x2704,
                16_384,
                32_768,
                false,
            )),
            gpu_count: 1,
            power_source: PowerSource::Ac,
            battery_saver: false,
            total_display_megapixels: 8.3,
            max_display_refresh_hz: 240,
        };
        let rec = recommend_profile(&spec, PerformanceProfile::Auto);
        assert_eq!(rec.recommended, PerformanceProfile::Ultra);
        assert_eq!(rec.effective, PerformanceProfile::Ultra);
        assert_eq!(rec.target_fps, 240);
        assert_eq!(rec.target_frame_budget_us, 4_166);
        assert_eq!(rec.max_worker_threads, 32);
        assert!(rec.prefer_high_perf_gpu);
        assert!(rec.advisory.is_none());
    }

    #[test]
    fn amd_laptop_on_battery_recommends_eco_and_allows_non_blocking_ultra_override() {
        let spec = HardwareProfileSpec {
            logical_cores: 16,
            total_ram_mb: 32_768,
            simd_tier: SimdTier::Avx2,
            primary_gpu: Some(GpuAdapterInfo::classify(
                "AMD Radeon 880M".to_owned(),
                GpuVendor::Amd,
                0x150E,
                2_048,
                16_384,
                false,
            )),
            gpu_count: 1,
            power_source: PowerSource::Battery,
            battery_saver: false,
            total_display_megapixels: 4.1,
            max_display_refresh_hz: 144,
        };

        let auto_rec = recommend_profile(&spec, PerformanceProfile::Auto);
        assert_eq!(auto_rec.recommended, PerformanceProfile::Eco);
        assert_eq!(auto_rec.effective, PerformanceProfile::Eco);
        assert_eq!(auto_rec.max_worker_threads, 2);

        let override_rec = recommend_profile(&spec, PerformanceProfile::Ultra);
        assert_eq!(override_rec.effective, PerformanceProfile::Ultra);
        assert_eq!(override_rec.max_worker_threads, 16);
        let adv = override_rec
            .advisory
            .expect("must emit non-blocking advisory");
        assert_eq!(adv.code, ProfileAdvisoryCode::OnBattery);
        assert!(!adv.code.localized_message(Locale::Es).is_empty());
        assert!(!adv.code.localized_message(Locale::En).is_empty());
    }

    #[test]
    fn software_warp_vm_emits_software_gpu_advisory_when_forced_high() {
        let spec = HardwareProfileSpec {
            logical_cores: 8,
            total_ram_mb: 16_384,
            simd_tier: SimdTier::Sse42,
            primary_gpu: Some(GpuAdapterInfo::classify(
                "Microsoft Basic Render Driver".to_owned(),
                GpuVendor::SoftwareWarp,
                0x008C,
                0,
                8_192,
                true,
            )),
            gpu_count: 1,
            power_source: PowerSource::Ac,
            battery_saver: false,
            total_display_megapixels: 2.1,
            max_display_refresh_hz: 120,
        };
        let rec = recommend_profile(&spec, PerformanceProfile::Performance);
        assert_eq!(rec.recommended, PerformanceProfile::Eco);
        assert_eq!(rec.effective, PerformanceProfile::Performance);
        assert_eq!(rec.max_worker_threads, 7);
        assert_eq!(
            rec.advisory.unwrap().code,
            ProfileAdvisoryCode::SoftwareGpuOnly
        );
    }

    #[test]
    fn pci_vendor_mapping_and_profile_parsing_work_cleanly() {
        assert_eq!(GpuVendor::from_pci_vendor_id(0x10DE), GpuVendor::Nvidia);
        assert_eq!(GpuVendor::from_pci_vendor_id(0x1002), GpuVendor::Amd);
        assert_eq!(GpuVendor::from_pci_vendor_id(0x8086), GpuVendor::Intel);
        assert_eq!(
            GpuVendor::from_pci_vendor_id(0x1414),
            GpuVendor::SoftwareWarp
        );
        assert_eq!(GpuVendor::from_pci_vendor_id(0x5143), GpuVendor::Qualcomm);
        assert_eq!(
            PerformanceProfile::from_str_lossy("ultra"),
            Some(PerformanceProfile::Ultra)
        );
        assert_eq!(
            PerformanceProfile::from_str_lossy("balanced"),
            Some(PerformanceProfile::Balanced)
        );
        assert_eq!(PerformanceProfile::from_str_lossy("bad"), None);
    }

    #[test]
    fn adaptive_refresh_rate_and_explicit_fps_caps_work_across_60_to_480hz() {
        assert_eq!(
            resolve_effective_target_fps(360, TARGET_FPS_AUTO, PerformanceProfile::Ultra),
            360
        );
        assert_eq!(
            resolve_effective_target_fps(480, TARGET_FPS_AUTO, PerformanceProfile::Performance),
            480
        );
        assert_eq!(
            resolve_effective_target_fps(144, TARGET_FPS_AUTO, PerformanceProfile::Balanced),
            144
        );
        // Eco caps automatic refresh to 60 Hz unless user explicitly requests another cap.
        assert_eq!(
            resolve_effective_target_fps(240, TARGET_FPS_AUTO, PerformanceProfile::Eco),
            60
        );
        assert_eq!(
            resolve_effective_target_fps(240, 120, PerformanceProfile::Ultra),
            120
        );
        assert_eq!(
            resolve_effective_target_fps(60, 360, PerformanceProfile::Eco),
            360
        );
        assert_eq!(
            resolve_effective_target_fps(60, TARGET_FPS_UNCAPPED, PerformanceProfile::Performance),
            1000
        );

        assert_eq!(frame_budget_us_for_fps(60), 16_666);
        assert_eq!(frame_budget_us_for_fps(120), 8_333);
        assert_eq!(frame_budget_us_for_fps(240), 4_166);
        assert_eq!(frame_budget_us_for_fps(360), 2_777);
        assert_eq!(animation_timer_ms_for_fps(60), 16);
        assert_eq!(animation_timer_ms_for_fps(144), 6);
        assert_eq!(animation_timer_ms_for_fps(240), 4);
        assert_eq!(animation_timer_ms_for_fps(480), 4);

        assert_eq!(parse_target_fps_override("auto"), Some(TARGET_FPS_AUTO));
        assert_eq!(parse_target_fps_override("native"), Some(TARGET_FPS_AUTO));
        assert_eq!(parse_target_fps_override("144"), Some(144));
        assert_eq!(
            parse_target_fps_override("uncapped"),
            Some(TARGET_FPS_UNCAPPED)
        );
        assert_eq!(parse_target_fps_override("10"), Some(TARGET_FPS_MIN));
        assert_eq!(parse_target_fps_override("invalid"), None);
    }

    #[test]
    fn hardware_profiles_doc_declares_same_refresh_range_as_probes_and_clamps() {
        const DOC: &str = include_str!("../../../docs/HARDWARE_PROFILES.md");
        let canonical = format!("`{TARGET_FPS_MIN}–{TARGET_FPS_UNCAPPED} Hz`");
        // max_display_refresh_hz (L18), the three native-Hz profile rows (L53-L55), and
        // the Adaptive Refresh Rate section (L58) must all state the probed/clamped range.
        assert_eq!(
            DOC.matches(&canonical).count(),
            5,
            "docs/HARDWARE_PROFILES.md must document the refresh range as {canonical} in all 5 places"
        );
        assert!(
            !DOC.contains("60–480") && !DOC.contains("60-480"),
            "docs/HARDWARE_PROFILES.md must not claim the stale 60–480 Hz range"
        );
    }
}
