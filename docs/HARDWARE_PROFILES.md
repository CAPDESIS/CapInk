# CapInk Hardware Profiles & Multi-Core Scaling

CapInk automatically adapts rendering quality, frame-time targets, GPU preference, and CPU worker-thread parallelism to the host workstation, laptop, or VM—without ever locking users out of manual overrides.

---

## 1. Architecture (`capink-core::hardware`)

Hardware classification is implemented in pure safe Rust (`#![forbid(unsafe_code)]`) inside [`crates/capink-core/src/hardware.rs`](../crates/capink-core/src/hardware.rs) using platform-agnostic structs populated by OS probes (`capink-platform`):

- **`HardwareProfileSpec`:**
  - `logical_cores: usize` — Logical CPU threads available on the host (`1` to `64+`).
  - `total_ram_mb: u64` — System physical memory in MiB.
  - `simd_tier: SimdTier` — Runtime CPU vector tier (`Scalar`, `Neon`, `Sse42`, `Avx2`, `Avx512`).
  - `primary_gpu: Option<GpuAdapterInfo>` & `gpu_count: usize` — Primary display adapter metadata.
  - `power_source: PowerSource` (`Ac`, `Battery`, `Unknown`) & `battery_saver: bool`.
  - `total_display_megapixels: f32` — Aggregate pixel load across connected displays.
  - `max_display_refresh_hz: u16` — Highest native display refresh rate detected across connected displays (`30–1000 Hz`).

---

## 2. GPU Vendor & Tier Classification

`GpuVendor::from_pci_vendor_id(vendor_id)` maps standard PCI / DXGI vendor IDs (`DXGI_ADAPTER_DESC1.VendorId` on Windows or `/sys/class/drm/.../vendor` on Linux):

| PCI Vendor ID | `GpuVendor` | Notes |
|---|---|---|
| `0x10DE` | `Nvidia` | GeForce / RTX / Quadro discrete GPUs |
| `0x1002`, `0x1022` | `Amd` | Radeon discrete & integrated APUs |
| `0x8086` | `Intel` | Arc discrete & UHD/Iris Xe integrated GPUs |
| `0x106B` | `Apple` | Apple Silicon unified GPU |
| `0x5143` | `Qualcomm` | Adreno (Windows on ARM / Snapdragon X) |
| `0x1414` | `SoftwareWarp` | Microsoft Basic Render Driver / WARP |
| Other | `Unknown` | Fallback classification |

`GpuAdapterInfo::classify(...)` assigns `GpuClass`:
- **`Software`**: `is_software == true` or `GpuVendor::SoftwareWarp`.
- **`DiscreteHighVram`**: Apple GPU with `>= 4096 MiB` dedicated VRAM or any non-Apple adapter with `>= 3072 MiB` dedicated VRAM *(on Apple Silicon unified-memory integrated GPUs, macOS probes set `dedicated_vram_mb = 0` and report unified budget in `shared_memory_mb`, classifying them accurately as `Integrated`)*.
- **`Discrete`**: NVIDIA / AMD / Intel with `>= 1024 MiB` dedicated VRAM.
- **`Integrated`**: Remaining hardware adapters (`dedicated_vram_mb > 0`, `shared_memory_mb > 0`, or known non-software vendor).
- **`None`**: No adapter detected.

---

## 3. Performance Profiles (`Auto` / `Eco` / `Balanced` / `Performance` / `Ultra`)

`recommend_profile(&spec, requested)` computes the hardware-recommended tier and resolves runtime parameters into `HardwareRecommendation`:

| Profile | Auto-Selection Criteria (AC Power) | `max_quality_tier` | `target_frame_budget_us` | `force_q0_on_battery` | `max_worker_threads` (CPU Tile Scaling) | `prefer_high_perf_gpu` |
|---|---|---|---|---|---|---|
| **`Auto`** | Resolves dynamically to one of the 4 tiers below | Inherited | Inherited | Inherited | Inherited | Inherited |
| **`Eco`** | Battery / Battery Saver, `< 4` cores, `< 4,000 MiB` RAM, or `Software` GPU | `Q1Balanced` | `min(monitor_hz, 60)` (`~16_666 µs`) | `true` | `cores.min(2).max(1)` (`1–2`) | `false` |
| **`Balanced`** | `>= 4` cores, `>= 4,000 MiB` RAM, non-software GPU | `Q2High` | Native `monitor_hz` (`30–1000 Hz`, `1_000_000 / hz`) | `true` | `(cores / 2).clamp(1, 16).min(cores)` | `false` |
| **`Performance`** | `>= 8` cores, `>= 8,000 MiB` RAM, `Integrated` / `Discrete` / `DiscreteHighVram` | `Q3Ultra` | Native `monitor_hz` (`30–1000 Hz`, `1_000_000 / hz`) | `true` | `cores.saturating_sub(1).clamp(1, 32).min(cores)` | `true` |
| **`Ultra`** | `>= 12` cores, `>= 16,000 MiB` RAM, `Discrete` / `DiscreteHighVram` | `Q3Ultra` | Native `monitor_hz` (`30–1000 Hz`, `1_000_000 / hz`) | `false` | `cores.clamp(1, 64)` | `true` |

### Adaptive Refresh Rate & Custom FPS Limit (`target_fps` / `--max-fps`)
- By default (`performance.target_fps = 0`, **"Auto (Match Monitor Hz)"**), CapInk queries each display's native refresh rate (`EnumDisplaySettingsW` on Windows -> `30–1000 Hz`) and scales `target_frame_budget_us`, animation timers (`4–33 ms`), and telemetry accordingly (`60 Hz`, `120 Hz`, `144 Hz`, `165 Hz`, `240 Hz`, `360 Hz`, `480 Hz+`).
- Users can override this at any time via System Tray (`Refresh Rate / FPS`), CLI (`--max-fps auto|60|120|144|240|360|uncapped`), or `config.json` (`performance.target_fps`). Note that `Auto` and `Uncapped` never throttle live Direct2D pointer-driven ink presents.

### CPU Multi-Core Tile Scaling (`1` to `32+` Cores)
- Because CapInk partitions every display into independent **`256×256` dirty tiles** (`capink_core::tiles::TILE_SIZE = 256`), tile work scales cleanly across cores without lock contention on stationary tiles (`0` idle repaints).
- On a **32-core workstation** with a discrete GPU and a `240 Hz` monitor on AC power, `Auto` selects `Ultra` (`32` worker threads, `240 Hz` / `4_166 µs` budget, `Q3Ultra`), while `Performance` scales up to `32` threads (`cores - 1` clamped to `1..=32`) to keep one logical core reserved for input/compositor responsiveness.
- On a **battery-powered laptop** (even with 16 cores), `Auto` selects `Eco` (`2` worker threads, `force_q0_on_battery: true`) to maximize battery life during lectures.

---

## 4. Non-Blocking Override Advisories

Explicit user profile selections (`PerformanceProfile::{Eco, Balanced, Performance, Ultra}`) are **always honored**—CapInk never blocks a user from forcing `Performance` or `Ultra` on battery, low-RAM, integrated, or software-GPU hosts.

When `effective.rank() > recommended.rank()`, `recommend_profile` emits a localized `ProfileAdvisory` (`ProfileAdvisoryCode`, localized via `UiKey` in `Locale::En` and `Locale::Es`):

| `ProfileAdvisoryCode` | Trigger Condition | Effect |
|---|---|---|
| `OnBattery` | `power_source == Battery` or `battery_saver == true` | Informs presenter of higher power draw while keeping battery safeguards active |
| `SoftwareGpuOnly` | `GpuClass::Software` or `GpuClass::None` | Notes reliance on multi-core CPU tiles without hardware GPU acceleration |
| `LowRam` | `total_ram_mb < 8_000` | Warns that 4K/multi-monitor canvases may trigger adaptive `Q3→Q0` reduction |
| `IntegratedGpuForUltra` | `effective == Ultra` on `GpuClass::Integrated` | Notes Ultra works normally while recommending dGPU/more cores for 4K+ multi-monitor |
| `LowCoreCount` | Any remaining upward override (e.g., low logical core count) | Notes worker scaling is bounded to available logical cores |

---

## 5. Configuration & Diagnostics Usage

### Inspecting Live Hardware (`--check-env`)

```bash
# Human-readable monitor, DPI, Wintab32, and GPU Direct2D/DirectComposition report
capink --check-env

# Machine-readable JSON output for bug reports or automation
capink --check-env --json
```

### Selecting Profile & Worker Threads in `config.json`

`PerformanceConfig` (`crates/capink-core/src/config.rs`) persists and sanitizes profile preferences in `config.json`:
- Windows: `%APPDATA%\CapInk\config.json`
- macOS: `~/Library/Application Support/CapInk/config.json`
- Linux: `~/.config/capink/config.json`

```json
{
  "performance": {
    "profile": "Auto",
    "max_worker_threads": 0,
    "renderer": "Auto",
    "max_undo_depth": 256
  }
}
```

- `"profile"` accepts `"Auto"`, `"Eco"`, `"Balanced"`, `"Performance"`, or `"Ultra"` (`PerformanceProfile::from_str_lossy` also recognizes aliases such as `"perf"`, `"high"`, `"low"`, `"battery"`, `"max"`).
- `"max_worker_threads": 0` delegates thread count to `recommend_profile`; explicit positive values are clamped to `<= 64` by `PerformanceConfig::sanitize()`.
- When `--profile <auto|eco|balanced|performance|ultra>` or the tray **Performance Profile** menu (`UiKey::MenuPerformanceProfile`) is used in host integrations, it resolves through the same `PerformanceProfile` + `recommend_profile` pipeline.
