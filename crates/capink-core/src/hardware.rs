use crate::i18n::{Locale, UiKey, tr};
use crate::quality::QualityTier;
use serde::{Deserialize, Serialize};

/// Identified GPU hardware vendor via PCI vendor ID or platform probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum GpuVendor {
    Nvidia,
    Amd,
    Intel,
    Apple,
    Qualcomm,
    SoftwareWarp,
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
    #[default]
    None,
    Software,
    Integrated,
    Discrete,
    DiscreteHighVram,
}

/// Probed GPU adapter summary used for hardware profile recommendations and telemetry.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GpuAdapterInfo {
    pub name: String,
    pub vendor: GpuVendor,
    pub device_id: u32,
    pub dedicated_vram_mb: u64,
    pub shared_memory_mb: u64,
    pub is_software: bool,
    pub class: GpuClass,
}

impl GpuAdapterInfo {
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
    #[default]
    Scalar,
    Neon,
    Sse42,
    Avx2,
    Avx512,
}

impl SimdTier {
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
    Ac,
    Battery,
    #[default]
    Unknown,
}

impl PowerSource {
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
    #[default]
    Auto,
    Eco,
    Balanced,
    Performance,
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

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Eco => "Eco",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
            Self::Ultra => "Ultra",
        }
    }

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

/// Host hardware characteristics inspected at startup or via `--check-env`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HardwareProfileSpec {
    pub logical_cores: usize,
    pub total_ram_mb: u64,
    pub simd_tier: SimdTier,
    pub primary_gpu: Option<GpuAdapterInfo>,
    pub gpu_count: usize,
    pub power_source: PowerSource,
    pub battery_saver: bool,
    pub total_display_megapixels: f32,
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
        }
    }
}

/// Non-blocking warning when the user explicitly overrides above hardware recommendation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProfileAdvisoryCode {
    OnBattery,
    LowRam,
    SoftwareGpuOnly,
    IntegratedGpuForUltra,
    LowCoreCount,
}

impl ProfileAdvisoryCode {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileAdvisory {
    pub code: ProfileAdvisoryCode,
    pub requested: PerformanceProfile,
    pub recommended: PerformanceProfile,
}

/// Resolved runtime parameters derived from hardware spec + requested profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareRecommendation {
    pub recommended: PerformanceProfile,
    pub effective: PerformanceProfile,
    pub max_quality_tier: QualityTier,
    pub target_frame_budget_us: u64,
    pub force_q0_on_battery: bool,
    pub max_worker_threads: usize,
    pub prefer_high_perf_gpu: bool,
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

    let (
        max_quality_tier,
        target_frame_budget_us,
        force_q0_on_battery,
        max_worker_threads,
        prefer_high_perf_gpu,
    ) = match effective {
        PerformanceProfile::Auto => unreachable!(),
        PerformanceProfile::Eco => (
            QualityTier::Q1Balanced,
            16_667,
            true,
            cores.clamp(1, 2),
            false,
        ),
        PerformanceProfile::Balanced => (
            QualityTier::Q2High,
            16_000,
            true,
            (cores / 2).clamp(1, 16).min(cores),
            false,
        ),
        PerformanceProfile::Performance => (
            QualityTier::Q3Ultra,
            8_333,
            true,
            cores.saturating_sub(1).clamp(1, 32).min(cores),
            true,
        ),
        PerformanceProfile::Ultra => (QualityTier::Q3Ultra, 8_333, false, cores.clamp(1, 64), true),
    };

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
        };
        let rec = recommend_profile(&spec, PerformanceProfile::Auto);
        assert_eq!(rec.recommended, PerformanceProfile::Ultra);
        assert_eq!(rec.effective, PerformanceProfile::Ultra);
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
}
