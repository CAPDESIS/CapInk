#![forbid(unsafe_code)]
#![deny(missing_docs)]
//! CapInk desktop application entrypoint, CLI, remote control bridge, and overlay launcher.
#![cfg_attr(all(not(test), target_os = "windows"), windows_subsystem = "windows")]

use anyhow::{Context as _, Result};
use capink_core::{
    AccountLicenseBadge, Action, AppConfig, BoardMode, CapInkEngine, ColorRgba, EngineConfig,
    HardwareProfileSpec, HardwareRecommendation, HotkeyProfile, KeyboardLayout, LanguageSetting,
    Locale, MonitorId, MonitorRect, MonitorTargetMode, NetworkControlConfig, PenButton,
    PerformanceProfile, PointSample, PointerPhase, PointerResolution, PointerSource, QualityTier,
    ToolKind, ToolbarTheme, UpdateChannel, adjust_active_tool_width, export_deck_to_pdf,
    frame_budget_us_for_fps, parse_target_fps_override, recommend_profile,
    resolve_effective_target_fps,
};
use capink_diag::{
    DiagSystemInfo, LogLevel, RollingLogger, TelemetryRing, build_diag_zip_bytes, export_diag_zip,
};
use capink_license::{
    LicenseChannel, LicenseError, LicensePayload, LicenseTier, SignedUpdateManifest, UpdatePolicy,
    parse_hex_32, public_key_from_seed, sign_token, verify_manifest_with_policy, verify_token,
};
use capink_platform::account_badge::{
    activate_license, refresh_account_badge, resolve_account_badge,
};
use capink_platform::token_store::open_token;
use capink_platform::{
    PlatformCapabilities, current_process_rss_kb, probe_hardware_spec, probe_platform_capabilities,
};
use capink_protocol::{
    ControlRequest, ControlResponse, MAX_OSC_PACKET_BYTES, OscArg, OscError, OscMessage,
    RemoteCommand,
};
use capink_render::SoftwareTiledRenderer;
use clap::Parser;
use flate2::read::DeflateDecoder;
use parking_lot::Mutex;
use serde::Serialize;
use sha2::Digest as _;
use std::collections::BTreeMap;
use std::io::{Cursor, Read as _, Seek as _, SeekFrom, Write as _};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use subtle::ConstantTimeEq as _;
use zeroize::Zeroize as _;

const MAX_TCP_LINE_BYTES: u64 = 8_192;
const MAX_CONCURRENT_TCP_CONNS: usize = 16;
const MAX_ZIP_ENTRY_BYTES: usize = 16 * 1024 * 1024;
const MAX_DIAG_LOG_TAIL_BYTES: usize = 1024 * 1024;

#[derive(Debug, Parser)]
#[command(
    name = "capink",
    version,
    about = "CapInk - Ultra-low-latency native Rust screen annotation overlay",
    group(
        clap::ArgGroup::new("mode")
            .args(["check_env", "diag_zip", "activate", "account_status", "verify_update_manifest"])
            .multiple(false)
    )
)]
struct Cli {
    /// Run deterministic anti-false-positive verification suite (P01–P09 + protocols + exports).
    #[arg(long, conflicts_with = "mode")]
    smoke: bool,

    /// Run real incremental dirty-tile and 10k-segment rendering benchmark.
    #[arg(long, conflicts_with = "mode")]
    bench: bool,

    /// Print the result as JSON for `--smoke`, `--bench`, `--check-env`, `--activate`,
    /// `--account-status` and `--verify-update-manifest`.
    #[arg(long)]
    json: bool,

    /// Inspect local monitors, DPI scales, Wintab32, and GPU Direct2D/DirectComposition availability.
    #[arg(long)]
    check_env: bool,

    /// Export privacy-scrubbed diagnostic bundle to the specified `.zip` path.
    #[arg(long)]
    diag_zip: Option<PathBuf>,

    /// Path to persistent JSON configuration file (defaults to OS-conventional CapInk config path).
    #[arg(long)]
    config: Option<PathBuf>,

    /// Override hardware performance profile (`auto`, `eco`, `balanced`, `performance`, `ultra`).
    #[arg(long)]
    profile: Option<String>,

    /// Override target frame/animation rate (`auto`, `60`, `120`, `144`, `240`, `360`, `uncapped`).
    #[arg(long)]
    max_fps: Option<String>,

    /// Override UI language (`system`, `en`, `es`).
    #[arg(long)]
    lang: Option<String>,

    /// Override overlay/toolbar visual theme (`system`, `dark`, `light`, `high-contrast`).
    #[arg(long)]
    theme: Option<String>,

    /// Override target monitor mode (`all`, `active`, or 0-based monitor index).
    #[arg(long)]
    monitor: Option<String>,

    /// Activate an offline-first `CAPINK1` license token against `--pubkey-hex` and switch to Pro auto-updates.
    #[arg(long)]
    activate: Option<String>,

    /// Optional account email associated with `--activate`.
    #[arg(long)]
    email: Option<String>,

    /// Print sanitized account licensing and update channel status (never prints raw tokens).
    #[arg(long)]
    account_status: bool,

    /// Verify a signed `CAPINK-UPDATE-V1` JSON manifest file using `--pubkey-hex`.
    #[arg(long)]
    verify_update_manifest: Option<PathBuf>,

    /// Optional update artifact binary whose SHA-256 must match the verified manifest.
    #[arg(long, requires = "verify_update_manifest")]
    artifact: Option<PathBuf>,

    /// Minimum accepted manifest version (default: binary version; rejects downgrades).
    #[arg(long, requires = "verify_update_manifest")]
    min_version: Option<String>,

    /// Expected manifest platform tag (default: host OS-architecture).
    #[arg(long, requires = "verify_update_manifest")]
    platform: Option<String>,

    /// Expected manifest channel (default: configured update channel).
    #[arg(long, requires = "verify_update_manifest")]
    channel: Option<String>,

    /// 64-character hex Ed25519 public key for `--activate`, `--account-status`, or `--verify-update-manifest`.
    #[arg(long)]
    pubkey_hex: Option<String>,
}

#[derive(Debug, Serialize)]
struct CheckEnvReport {
    #[serde(flatten)]
    capabilities: PlatformCapabilities,
    hardware: HardwareProfileSpec,
    recommendation: HardwareRecommendation,
    advisory_message: Option<String>,
}

fn resolve_host_locale(lang: LanguageSetting) -> Locale {
    #[cfg(target_os = "windows")]
    let sys_loc = capink_platform::windows::detect_system_locale();
    #[cfg(not(target_os = "windows"))]
    let sys_loc = {
        let env_raw = std::env::var("LC_ALL")
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| std::env::var("LANG").ok())
            .unwrap_or_default();
        if env_raw.trim().to_ascii_lowercase().starts_with("es") {
            Locale::Es
        } else {
            Locale::En
        }
    };
    lang.resolve(sys_loc)
}

fn parse_theme_override(raw: &str) -> Option<ToolbarTheme> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "system" | "auto" => Some(ToolbarTheme::System),
        "dark" => Some(ToolbarTheme::Dark),
        "light" => Some(ToolbarTheme::Light),
        "high-contrast" | "high_contrast" | "highcontrast" | "hc" => {
            Some(ToolbarTheme::HighContrast)
        }
        _ => None,
    }
}

fn parse_monitor_override(raw: &str) -> Option<MonitorTargetMode> {
    let lower = raw.trim().to_ascii_lowercase();
    match lower.as_str() {
        "all" | "span" | "virtual" => Some(MonitorTargetMode::AllMonitors),
        "active" | "cursor" | "follow" => Some(MonitorTargetMode::ActiveMonitor),
        _ => lower
            .parse::<usize>()
            .ok()
            .map(|index| MonitorTargetMode::SpecificMonitor { index }),
    }
}

fn apply_cli_overrides(cfg: &mut AppConfig, cli: &Cli) {
    if let Some(ref prof_raw) = cli.profile {
        if let Some(prof) = PerformanceProfile::from_str_lossy(prof_raw) {
            cfg.performance.profile = prof;
        } else {
            eprintln!(
                "[capink] Warning: unknown --profile '{prof_raw}'; keeping configured profile."
            );
        }
    }
    if let Some(ref fps_raw) = cli.max_fps {
        if let Some(fps) = parse_target_fps_override(fps_raw) {
            cfg.performance.target_fps = fps;
        } else {
            eprintln!(
                "[capink] Warning: invalid --max-fps '{fps_raw}'; keeping configured FPS limit."
            );
        }
    }
    if let Some(ref lang_raw) = cli.lang {
        cfg.system.language = LanguageSetting::from_str_lossy(lang_raw)
            .canonical_tag()
            .to_owned();
    }
    if let Some(ref theme_raw) = cli.theme {
        if let Some(theme) = parse_theme_override(theme_raw) {
            cfg.toolbar.theme = theme;
            match theme {
                ToolbarTheme::HighContrast => cfg.accessibility.high_contrast = true,
                ToolbarTheme::Dark | ToolbarTheme::Light => cfg.accessibility.high_contrast = false,
                ToolbarTheme::System => {
                    #[cfg(target_os = "windows")]
                    {
                        cfg.accessibility.high_contrast =
                            capink_platform::windows::detect_system_theme()
                                == capink_core::toolbar::ResolvedTheme::HighContrast;
                    }
                    #[cfg(not(target_os = "windows"))]
                    {
                        cfg.accessibility.high_contrast = false;
                    }
                }
            }
        } else {
            eprintln!("[capink] Warning: unknown --theme '{theme_raw}'; keeping configured theme.");
        }
    }
    if let Some(ref mon_raw) = cli.monitor {
        if let Some(mode) = parse_monitor_override(mon_raw) {
            cfg.display.monitor_target = mode;
        } else {
            eprintln!(
                "[capink] Warning: invalid --monitor '{mon_raw}'; keeping configured monitor target."
            );
        }
    }
    cfg.sanitize();
}

fn build_check_env_report(
    capabilities: PlatformCapabilities,
    hardware: HardwareProfileSpec,
    requested: PerformanceProfile,
    requested_fps: u16,
    locale: Locale,
) -> CheckEnvReport {
    let mut recommendation = recommend_profile(&hardware, requested);
    if requested_fps > 0 {
        let eff_fps = resolve_effective_target_fps(
            hardware.max_display_refresh_hz,
            requested_fps,
            recommendation.effective,
        );
        recommendation.target_fps = eff_fps;
        recommendation.target_frame_budget_us = frame_budget_us_for_fps(eff_fps);
    }
    let advisory_message = recommendation
        .advisory
        .map(|adv| adv.code.localized_message(locale).to_owned());
    CheckEnvReport {
        capabilities,
        hardware,
        recommendation,
        advisory_message,
    }
}

#[derive(Debug, Serialize)]
struct SmokeReport {
    passed: bool,
    checks: Vec<(&'static str, bool, String)>,
    bench_p50_us: u64,
    bench_p95_us: u64,
    bench_p99_us: u64,
    bench_segments_per_sec: u64,
    startup_rss_kb: u64,
    post_engine_rss_kb: u64,
}

#[cfg(any(target_os = "windows", test))]
fn should_attach_cli_console<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut expect_gui_val = false;
    let mut any_cli_arg = false;
    for arg in args.into_iter().skip(1) {
        let s = arg.as_ref().to_string_lossy();
        if expect_gui_val {
            expect_gui_val = false;
            continue;
        }
        if matches!(
            s.as_ref(),
            "--config" | "--profile" | "--max-fps" | "--lang" | "--theme" | "--monitor"
        ) {
            expect_gui_val = true;
            continue;
        }
        if s.starts_with("--config=")
            || s.starts_with("--profile=")
            || s.starts_with("--max-fps=")
            || s.starts_with("--lang=")
            || s.starts_with("--theme=")
            || s.starts_with("--monitor=")
        {
            continue;
        }
        any_cli_arg = true;
        break;
    }
    any_cli_arg
}

fn main() -> Result<()> {
    capink_platform::panic_log::install_panic_hook();
    #[cfg(target_os = "windows")]
    {
        let _ = capink_platform::windows::harden_dll_search_path();
        let _ = capink_platform::windows::attach_parent_console_if_cli(should_attach_cli_console(
            std::env::args_os(),
        ));
    }

    let startup_rss_kb = current_process_rss_kb().unwrap_or(0);
    let cli = Cli::parse();
    run_cli(&cli, startup_rss_kb)
}

fn run_cli(cli: &Cli, startup_rss_kb: u64) -> Result<()> {
    let config_path = cli.config.clone().unwrap_or_else(AppConfig::default_path);
    // Drop orphaned `config.json.<pid>.<seq>.tmp` files left by a crash mid-save.
    let _ = capink_core::tmpsweep::sweep_config_tmp(&config_path);
    let mut app_config = AppConfig::load_or_default(&config_path);
    apply_cli_overrides(&mut app_config, cli);

    if cli.check_env {
        let caps = probe_platform_capabilities();
        let hw_spec = probe_hardware_spec();
        let active_locale =
            resolve_host_locale(LanguageSetting::from_str_lossy(&app_config.system.language));
        let report = build_check_env_report(
            caps,
            hw_spec,
            app_config.performance.profile,
            app_config.performance.target_fps,
            active_locale,
        );
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            let caps = &report.capabilities;
            let hw = &report.hardware;
            let rec = &report.recommendation;
            println!("CapInk Environment Check:");
            println!("  OS: {} ({})", caps.os, caps.session_type);
            println!(
                "  CPU: {} logical cores, SIMD={}, RAM={} MiB",
                hw.logical_cores,
                hw.simd_tier.as_str(),
                hw.total_ram_mb
            );
            println!(
                "  GPU Backend: {} (available={}), Adapter: {} ({}, {} MiB VRAM)",
                caps.gpu_backend,
                caps.gpu_available,
                caps.gpu_name,
                caps.gpu_vendor,
                caps.gpu_vram_mb
            );
            println!(
                "  Profile: effective={:?} (recommended={:?}), target_fps={} Hz ({}us budget), workers={}, power={}, high_perf_gpu={}",
                rec.effective,
                rec.recommended,
                rec.target_fps,
                rec.target_frame_budget_us,
                rec.max_worker_threads,
                hw.power_source.as_str(),
                rec.prefer_high_perf_gpu
            );
            if let Some(ref adv) = report.advisory_message {
                println!("  Advisory: {adv}");
            }
            println!("  Wintab32.dll present: {}", caps.wintab_dll_present);
            println!(
                "  Capture exclusion supported: {}",
                caps.capture_exclusion_supported
            );
            for m in &caps.monitors {
                println!(
                    "  Monitor {:?}: origin=({}, {}), dip={}x{}, scale={:.2}x (phys={}x{} @ {}Hz)",
                    m.id,
                    m.x,
                    m.y,
                    m.width,
                    m.height,
                    m.dpi_scale,
                    m.physical_width(),
                    m.physical_height(),
                    m.refresh_rate_hz
                );
            }
            for note in &caps.notes {
                println!("  Note: {note}");
            }
        }
        return Ok(());
    }

    if let Some(zip_path) = cli.diag_zip.as_deref() {
        let caps = probe_platform_capabilities();
        let ring =
            collect_diag_telemetry(caps.monitors.first().copied().unwrap_or(MonitorRect::new(
                MonitorId(1),
                0,
                0,
                1920,
                1080,
                1.0,
            )?));
        let sys = DiagSystemInfo {
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            os: caps.os,
            arch: std::env::consts::ARCH.to_owned(),
            monitors_count: caps.monitors.len(),
            backend: caps.gpu_backend,
        };
        let mut diag_cfg = app_config.clone();
        if !diag_cfg.network.auth_token.is_empty() {
            diag_cfg.network.auth_token = "<REDACTED>".to_owned();
        }
        if !diag_cfg.account.license_token.is_empty() {
            diag_cfg.account.license_token = "<REDACTED>".to_owned();
        }
        if !diag_cfg.account.email.is_empty() {
            diag_cfg.account.email = "<EMAIL>".to_owned();
        }
        let settings_json = capink_diag::scrub_sensitive(&serde_json::to_string(&diag_cfg)?);
        let log_dir = capink_log_dir(&config_path);
        let logger = init_rolling_logger(log_dir.clone(), fallback_log_dir);
        let logs_raw = read_latest_rolling_log(&log_dir);
        if let Err(err) =
            export_diag_zip(zip_path, &sys, &ring.summary(), &settings_json, &logs_raw)
        {
            // RollingLogger::append_line scrubs the message via scrub_sensitive.
            // The cause goes before the path: the home-path redactor consumes the rest of the line.
            if let Some(lg) = logger.as_ref()
                && let Err(log_err) =
                    lg.append_line(LogLevel::Error, &diag_zip_failure_line(&err, zip_path))
            {
                eprintln!("[capink] Rolling log append failed: {log_err}");
            }
            return Err(err.into());
        }
        println!("Exported scrubbed diagnostics to {}", zip_path.display());
        return Ok(());
    }

    if let Some(ref token) = cli.activate {
        let pk_hex =
            resolve_cli_pubkey_hex(cli.pubkey_hex.as_deref(), "CAPINK_LICENSE_PUBKEY_HEX")?;
        let wall_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let now_unix = app_config.account.observe_time(wall_unix);
        let summary = activate_license_into_config(
            &config_path,
            &mut app_config,
            token,
            cli.email.as_deref(),
            &pk_hex,
            now_unix,
        )?;
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&summary)?);
        } else {
            println!(
                "Activated CapInk {:?} (channel={:?}, grace={}, account={})",
                summary.tier, summary.update_channel, summary.in_grace_period, summary.masked_email
            );
        }
        return Ok(());
    }

    if cli.account_status {
        let wall_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        // Best-effort persistence of the anti-rollback floor and sealing of a token that was
        // stored in the clear; status stays read-only otherwise.
        refresh_account_badge(&mut app_config.account, None, wall_unix, Some(&config_path));
        let now_unix = app_config.account.last_seen_unix;
        let pk_hex =
            resolve_optional_pubkey_hex(cli.pubkey_hex.as_deref(), "CAPINK_LICENSE_PUBKEY_HEX")?;
        if let Some(ref pk) = pk_hex {
            let _ = parse_hex_32(pk).map_err(|e| anyhow::anyhow!("invalid --pubkey-hex: {e}"))?;
        }
        let report = build_account_status_report(&app_config, pk_hex.as_deref(), now_unix);
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            print!("{}", format_account_status_human(&report));
        }
        return Ok(());
    }

    if let Some(ref manifest_path) = cli.verify_update_manifest {
        let pk_hex = resolve_cli_pubkey_hex(cli.pubkey_hex.as_deref(), "CAPINK_UPDATE_PUBKEY_HEX")?;
        let wall_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let now_unix = app_config.account.observe_time(wall_unix);
        let overrides = UpdateManifestPolicyOverrides {
            min_version: cli.min_version.as_deref(),
            platform: cli.platform.as_deref(),
            channel: cli.channel.as_deref(),
        };
        let license_pk_hex = resolve_optional_pubkey_hex(None, "CAPINK_LICENSE_PUBKEY_HEX")?;
        let license_badge =
            resolve_account_badge(&app_config.account, license_pk_hex.as_deref(), now_unix);
        let effective_channel =
            effective_update_channel(app_config.account.update_channel, license_badge);
        let manifest = verify_update_manifest_files(
            manifest_path,
            cli.artifact.as_deref(),
            &pk_hex,
            now_unix,
            effective_channel,
            &overrides,
        )?;
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&manifest)?);
        } else {
            println!(
                "Verified CAPINK-UPDATE-V1 manifest: version={} channel={} platform={} artifact={}",
                manifest.version, manifest.channel, manifest.platform, manifest.artifact_name
            );
        }
        return Ok(());
    }

    if cli.smoke || cli.bench {
        let report = run_smoke_and_bench_with_options(
            cli.smoke,
            cli.bench,
            startup_rss_kb,
            app_config.performance.profile,
            app_config.performance.max_worker_threads,
        )?;
        if cli.json {
            println!("{}", serde_json::to_string_pretty(&report)?);
        } else {
            println!("CapInk Anti-False-Positive Verification Report:");
            for (name, ok, detail) in &report.checks {
                println!(
                    "  [{}] {}: {}",
                    if *ok { "PASS" } else { "FAIL" },
                    name,
                    detail
                );
            }
            if cli.bench {
                println!(
                    "  [BENCH] p50={}µs p95={}µs p99={}µs throughput={} seg/s",
                    report.bench_p50_us,
                    report.bench_p95_us,
                    report.bench_p99_us,
                    report.bench_segments_per_sec
                );
            }
        }
        if !report.passed {
            anyhow::bail!("One or more verification checks or latency budgets failed");
        }
        return Ok(());
    }

    // Production license gate (#149): before the interactive app starts, a
    // configured token must verify against the embedded key for this
    // build's channel, otherwise the account degrades to OSS/manual (the
    // app still runs; only Pro auto-update entitlement is withdrawn).
    // Diagnostic CLI modes above return earlier and are not gated.
    {
        use capink_platform::account_badge::{StartupLicenseVerdict, enforce_startup_license};

        let wall_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let now_unix = app_config.account.observe_time(wall_unix);
        let pk_hex = resolve_optional_pubkey_hex(
            cli.pubkey_hex.as_deref(),
            "CAPINK_LICENSE_PUBKEY_HEX",
        )
        .ok()
        .flatten();
        match enforce_startup_license(
            &config_path,
            &mut app_config.account,
            pk_hex.as_deref(),
            now_unix,
            LicenseChannel::StripeWeb,
        ) {
            StartupLicenseVerdict::Denied(err) => {
                eprintln!(
                    "[capink] Licencia no válida para este canal ({err}); se continuará en modo OSS manual. Activa una licencia válida para recuperar las actualizaciones automáticas."
                );
            }
            StartupLicenseVerdict::Granted(_) | StartupLicenseVerdict::NoLicense => {}
        }
    }

    run_interactive_app(&config_path, &app_config)
}

#[derive(Debug, Serialize)]
struct AccountStatusReport {
    badge: AccountLicenseBadge,
    tier: Option<LicenseTier>,
    update_channel: UpdateChannel,
    auto_check_updates: bool,
    masked_email: String,
    token_configured: bool,
    in_grace_period: bool,
    /// License expiry from the cryptographically verified payload (`None` when perpetual or
    /// unverified). Additive JSON field; existing keys are unchanged.
    expires_at_unix: Option<u64>,
}

/// Formats Unix seconds as `YYYY-MM-DD HH:MM:SS UTC` (proleptic Gregorian calendar).
fn format_unix_utc(unix_secs: u64) -> String {
    let days = unix_secs / 86_400;
    let secs_of_day = unix_secs % 86_400;
    // Howard Hinnant's civil_from_days algorithm, shifted to Unix epoch day 0.
    let z = days as i64 + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

/// Renders the human `--account-status` output. Shows tier, whether the license is in its
/// offline grace period, and the verified expiry when present, while masking the email and
/// never printing the raw license token.
fn format_account_status_human(report: &AccountStatusReport) -> String {
    let tier = report
        .tier
        .map(|tier| format!("{tier:?}"))
        .unwrap_or_else(|| "(none)".to_owned());
    let grace = if report.in_grace_period { "yes" } else { "no" };
    let expires = match (report.tier, report.expires_at_unix) {
        (Some(_), Some(ts)) => format_unix_utc(ts),
        (Some(_), None) => "never (perpetual)".to_owned(),
        (None, _) => "unknown (no verified license)".to_owned(),
    };
    format!(
        "CapInk Account & Updates:\n  Status: {:?}\n  Tier: {tier}\n  Update Channel: {:?}\n  Auto-Check Updates: {}\n  Auto-Updater: manual (--verify-update-manifest only; no background fetcher in this build)\n  Account Email: {}\n  Token Configured: {}\n  In Grace Period: {grace}\n  Expires At: {expires}\n",
        report.badge,
        report.update_channel,
        report.auto_check_updates,
        report.masked_email,
        report.token_configured,
    )
}

fn mask_email(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "(none)".to_owned();
    }
    let Some((local, domain)) = trimmed.split_once('@') else {
        return "<REDACTED>".to_owned();
    };
    let prefix: String = local.chars().take(2).collect();
    format!("{prefix}***@{domain}")
}

/// Resolves the Ed25519 public key used for license/update verification.
///
/// Release builds trust ONLY the key embedded at build time: a key from `--pubkey-hex` or the
/// environment would let a licensee self-sign a valid token with their own seed. Debug builds
/// (developer workflow and tests) still honor the CLI/env override.
fn resolve_pubkey_hex_with(
    cli_hex: Option<&str>,
    env_value: Option<&str>,
    embedded: Option<&str>,
    allow_override: bool,
) -> Result<Option<String>> {
    let non_empty = |v: Option<&str>| {
        v.map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    if allow_override {
        if let Some(h) = non_empty(cli_hex) {
            return Ok(Some(h));
        }
        if let Some(h) = non_empty(env_value) {
            return Ok(Some(h));
        }
    } else if non_empty(cli_hex).is_some() {
        anyhow::bail!(
            "--pubkey-hex is only honored in debug builds; release builds use the embedded public key"
        );
    }
    Ok(non_empty(embedded))
}

fn resolve_optional_pubkey_hex(cli_hex: Option<&str>, env_var: &str) -> Result<Option<String>> {
    let embedded = if env_var == "CAPINK_UPDATE_PUBKEY_HEX" {
        capink_license::EMBEDDED_UPDATE_PUBKEY_HEX
    } else {
        capink_license::EMBEDDED_LICENSE_PUBKEY_HEX
    };
    let env_value = std::env::var(env_var).ok();
    resolve_pubkey_hex_with(
        cli_hex,
        env_value.as_deref(),
        embedded,
        cfg!(debug_assertions),
    )
}

fn resolve_cli_pubkey_hex(cli_hex: Option<&str>, env_var: &str) -> Result<String> {
    resolve_optional_pubkey_hex(cli_hex, env_var)?.ok_or_else(|| {
        anyhow::anyhow!(
            "no Ed25519 public key available: this build has no embedded key (fail closed)"
        )
    })
}

fn activate_license_into_config(
    config_path: &Path,
    app_config: &mut AppConfig,
    token: &str,
    email_opt: Option<&str>,
    pubkey_hex: &str,
    now_unix: u64,
) -> Result<AccountStatusReport> {
    let verified = activate_license(
        config_path,
        &mut app_config.account,
        token,
        email_opt,
        pubkey_hex,
        now_unix,
    )
    .map_err(anyhow::Error::msg)?;
    Ok(AccountStatusReport {
        badge: if verified.in_grace_period {
            AccountLicenseBadge::ProGrace
        } else {
            AccountLicenseBadge::ProAutoUpdate
        },
        tier: Some(verified.payload.tier),
        update_channel: app_config.account.update_channel,
        auto_check_updates: app_config.account.auto_check_updates,
        masked_email: mask_email(&app_config.account.email),
        token_configured: true,
        in_grace_period: verified.in_grace_period,
        expires_at_unix: verified.payload.expires_at_unix,
    })
}

/// Returns the effective update channel allowed for `badge`. Unverified or invalid licenses
/// always fail closed to `ManualOss` even if `config.json` still lists `ProAutoUpdate`.
fn effective_update_channel(
    configured: UpdateChannel,
    badge: AccountLicenseBadge,
) -> UpdateChannel {
    match badge {
        AccountLicenseBadge::ProAutoUpdate | AccountLicenseBadge::ProGrace => configured,
        AccountLicenseBadge::OssManual | AccountLicenseBadge::Invalid => UpdateChannel::ManualOss,
    }
}

fn build_account_status_report(
    app_config: &AppConfig,
    pubkey_hex: Option<&str>,
    now_unix: u64,
) -> AccountStatusReport {
    let tok = app_config.account.license_token.trim();
    let token_configured = !tok.is_empty();
    let mut tier = None;
    let mut in_grace_period = false;
    let mut expires_at_unix = None;
    let badge = if !token_configured {
        AccountLicenseBadge::OssManual
    } else if let Some(pk_hex) = pubkey_hex {
        match parse_hex_32(pk_hex)
            .ok()
            .and_then(|pk| verify_token(&open_token(tok)?, &pk, now_unix).ok())
        {
            Some(v) => {
                tier = Some(v.payload.tier);
                in_grace_period = v.in_grace_period;
                expires_at_unix = v.payload.expires_at_unix;
                if v.in_grace_period {
                    AccountLicenseBadge::ProGrace
                } else {
                    AccountLicenseBadge::ProAutoUpdate
                }
            }
            None => AccountLicenseBadge::Invalid,
        }
    } else {
        // No public key to verify against: never trust the unverified config token.
        app_config.account.fallback_badge()
    };
    AccountStatusReport {
        badge,
        tier,
        update_channel: effective_update_channel(app_config.account.update_channel, badge),
        auto_check_updates: app_config.account.auto_check_updates,
        masked_email: mask_email(&app_config.account.email),
        token_configured,
        in_grace_period,
        expires_at_unix,
    }
}

/// HTTPS hosts a signed update manifest may point its download at.
const UPDATE_ALLOWED_HOSTS: &[&str] = &["capink.pro", "github.com"];

/// Explicit overrides for offline cross-platform/channel manifest audits (`--verify-update-manifest`).
/// Unset fields fall back to this binary's version, host platform, and configured update channel,
/// so manifest policy checks are never disabled by default.
#[derive(Debug, Clone, Copy, Default)]
struct UpdateManifestPolicyOverrides<'a> {
    min_version: Option<&'a str>,
    platform: Option<&'a str>,
    channel: Option<&'a str>,
}

/// Canonical `CAPINK-UPDATE-V1` platform tag for the current host (`<os>-<arch>`),
/// e.g. `windows-x86_64`, `macos-aarch64`, or `linux-x86_64`.
fn current_update_platform_tag() -> String {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        "windows-x86_64".to_owned()
    }
    #[cfg(all(target_os = "windows", target_arch = "aarch64"))]
    {
        "windows-aarch64".to_owned()
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        "macos-aarch64".to_owned()
    }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    {
        "macos-x86_64".to_owned()
    }
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        "linux-x86_64".to_owned()
    }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    {
        "linux-aarch64".to_owned()
    }
    #[cfg(not(any(
        all(
            target_os = "windows",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(
            target_os = "macos",
            any(target_arch = "x86_64", target_arch = "aarch64")
        ),
        all(
            target_os = "linux",
            any(target_arch = "x86_64", target_arch = "aarch64")
        )
    )))]
    {
        format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
    }
}

/// Canonical update manifest channel tag for the configured account update channel.
fn update_channel_tag(channel: UpdateChannel) -> &'static str {
    match channel {
        UpdateChannel::ManualOss => "manual-oss",
        UpdateChannel::ProAutoUpdate => "pro-auto-update",
    }
}

/// Renders a short real incremental-stroke workload on this host so a one-shot `--diag-zip`
/// export carries measured frame timings (`sample_count > 0`) instead of an empty ring.
fn collect_diag_telemetry(mon: MonitorRect) -> TelemetryRing {
    let mut eng = CapInkEngine::new(mon, EngineConfig::default());
    let mut renderer = SoftwareTiledRenderer::new(mon.physical_width(), mon.physical_height());
    let _ = renderer.render_incremental(&mut eng);
    eng.handle_pointer(
        PointerSource::Pen,
        PenButton::Primary,
        PointerPhase::Down,
        PointSample::new(0.25, 0.25, 0.6, 0),
    );
    let _ = renderer.render_incremental(&mut eng);
    let mut ring = TelemetryRing::new(64, 16_000);
    for step in 1..=32u64 {
        let t0 = Instant::now();
        let offset = (step as f32) * 0.005;
        eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.25 + offset, 0.25 + offset * 0.5, 0.7, step * 8_333),
        );
        let _ = renderer.render_incremental(&mut eng);
        ring.record_frame_us(t0.elapsed().as_micros() as u64);
    }
    ring
}

fn verify_update_manifest_files(
    manifest_path: &Path,
    artifact_path: Option<&Path>,
    pubkey_hex: &str,
    now_unix: u64,
    configured_channel: UpdateChannel,
    overrides: &UpdateManifestPolicyOverrides<'_>,
) -> Result<SignedUpdateManifest> {
    const MAX_MANIFEST_BYTES: usize = 256 * 1024;
    const MAX_ARTIFACT_BYTES: u64 = capink_license::MAX_ARTIFACT_VERIFY_BYTES;
    let mfile = std::fs::File::open(manifest_path).with_context(|| {
        format!(
            "cannot open update manifest '{}' (check that the file exists and is readable)",
            manifest_path.display()
        )
    })?;
    let mut raw = String::new();
    mfile
        .take((MAX_MANIFEST_BYTES + 1) as u64)
        .read_to_string(&mut raw)
        .with_context(|| {
            format!(
                "cannot read update manifest '{}' as UTF-8 text",
                manifest_path.display()
            )
        })?;
    anyhow::ensure!(
        raw.len() <= MAX_MANIFEST_BYTES,
        "update manifest exceeds 256 KiB limit"
    );
    let manifest: SignedUpdateManifest = serde_json::from_str(&raw).with_context(|| {
        format!(
            "update manifest '{}' is not a valid CAPINK-UPDATE-V1 JSON document",
            manifest_path.display()
        )
    })?;
    let pk = parse_hex_32(pubkey_hex).map_err(|e| anyhow::anyhow!("invalid --pubkey-hex: {e}"))?;
    let default_platform = current_update_platform_tag();
    let expected_platform = overrides.platform.unwrap_or(default_platform.as_str());
    let expected_channel = overrides
        .channel
        .unwrap_or(update_channel_tag(configured_channel));
    let min_version = overrides.min_version.unwrap_or(env!("CARGO_PKG_VERSION"));
    let policy = UpdatePolicy {
        allowed_hosts: UPDATE_ALLOWED_HOSTS,
        expected_channel: Some(expected_channel),
        expected_platform: Some(expected_platform),
        min_version: Some(min_version),
        now_unix: Some(now_unix),
        max_age_secs: Some(capink_license::DEFAULT_MANIFEST_MAX_AGE_SECS),
    };
    verify_manifest_with_policy(&manifest, &pk, &policy)
        .map_err(|e| anyhow::anyhow!("manifest verification failed: {e}"))?;
    if let Some(art_path) = artifact_path {
        verify_update_artifact_file(art_path, &manifest.sha256_hex, MAX_ARTIFACT_BYTES)?;
    }
    Ok(manifest)
}

/// Streams the artifact through the `capink-license` bounded SHA-256 verifier, preserving the
/// CLI's path-qualified open error and stable user-facing failure messages.
fn verify_update_artifact_file(
    art_path: &Path,
    expected_sha256_hex: &str,
    max_bytes: u64,
) -> Result<()> {
    let mut afile = std::fs::File::open(art_path)
        .with_context(|| format!("cannot open update artifact '{}'", art_path.display()))?;
    capink_license::verify_artifact_reader(&mut afile, expected_sha256_hex, max_bytes).map_err(
        |err| match err {
            capink_license::UpdateError::InvalidHex(reason) => {
                anyhow::anyhow!("manifest sha256_hex invalid: invalid hex digest: {reason}")
            }
            capink_license::UpdateError::ArtifactTooLarge { .. } => {
                anyhow::anyhow!("artifact exceeds 256 MiB verification cap")
            }
            capink_license::UpdateError::HashMismatch => {
                anyhow::anyhow!("artifact SHA-256 verification failed")
            }
            capink_license::UpdateError::ArtifactIo(msg) => anyhow::anyhow!("{msg}"),
            other => anyhow::anyhow!("{other}"),
        },
    )
}

/// Log line for a failed `--diag-zip` export. The cause goes before the destination because the
/// home-path redactor consumes everything after a home path.
fn diag_zip_failure_line(err: &dyn std::fmt::Display, zip_path: &Path) -> String {
    format!(
        "Failed to export diag zip: {err} (destination: {})",
        zip_path.display()
    )
}

fn capink_log_dir(config_path: &Path) -> PathBuf {
    if let Some(parent) = config_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        return parent.join("logs");
    }
    if let Some(parent) = AppConfig::default_path()
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
    {
        return parent.join("logs");
    }
    PathBuf::from("logs")
}

fn fallback_log_dir() -> PathBuf {
    // %TEMP% is already per-user on Windows; keep a user suffix on shared Unix /tmp.
    #[cfg(windows)]
    {
        std::env::temp_dir().join("capink-logs")
    }
    #[cfg(not(windows))]
    {
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_default();
        let mut name = String::from("capink-logs-");
        name.extend(
            user.chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'))
                .take(32),
        );
        if name.len() == 12 {
            name.push_str("user");
        }
        std::env::temp_dir().join(name)
    }
}

fn fallback_dir_is_private(dir: &Path) -> bool {
    match std::fs::symlink_metadata(dir) {
        Ok(meta) => {
            // symlink_metadata does not follow links, so is_dir() rejects symlinks too.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                meta.is_dir() && meta.permissions().mode() & 0o077 == 0
            }
            #[cfg(not(unix))]
            {
                meta.is_dir()
            }
        }
        Err(err) => err.kind() == std::io::ErrorKind::NotFound,
    }
}

fn init_rolling_logger(
    primary_dir: PathBuf,
    fallback_dir: impl FnOnce() -> PathBuf,
) -> Option<Arc<RollingLogger>> {
    match RollingLogger::new(primary_dir) {
        Ok(logger) => Some(Arc::new(logger)),
        Err(err) => {
            let fallback_dir = fallback_dir();
            if fallback_dir_is_private(&fallback_dir)
                && let Ok(logger) = RollingLogger::new(fallback_dir)
            {
                eprintln!("[capink] Using fallback rolling logger");
                Some(Arc::new(logger))
            } else {
                eprintln!("[capink] Could not initialize rolling logger: {err}");
                None
            }
        }
    }
}

fn read_latest_rolling_log(log_dir: &Path) -> String {
    let Ok(rd) = std::fs::read_dir(log_dir) else {
        return "No rolling log files present yet.\n".to_owned();
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            let meta = std::fs::symlink_metadata(&path).ok()?;
            if name.starts_with("capink-")
                && name.ends_with(".log")
                && !meta.file_type().is_symlink()
                && meta.is_file()
            {
                Some(path)
            } else {
                None
            }
        })
        .collect();
    files.sort();
    let Some(latest) = files.last() else {
        return "No rolling log files present yet.\n".to_owned();
    };
    let Ok(mut file) = std::fs::File::open(latest) else {
        return "No readable rolling log files present.\n".to_owned();
    };
    let Ok(meta) = file.metadata() else {
        return "No readable rolling log files present.\n".to_owned();
    };
    let total_len = meta.len();
    if total_len == 0 {
        return "Latest rolling log file is empty.\n".to_owned();
    }
    let tail_cap = MAX_DIAG_LOG_TAIL_BYTES as u64;
    if total_len > tail_cap && file.seek(SeekFrom::Start(total_len - tail_cap)).is_err() {
        return "No readable rolling log files present.\n".to_owned();
    }
    let mut bytes = Vec::with_capacity((total_len.min(tail_cap)) as usize);
    if (&mut file).take(tail_cap).read_to_end(&mut bytes).is_err() {
        return "No readable rolling log files present.\n".to_owned();
    }
    if bytes.is_empty() {
        return "Latest rolling log file is empty.\n".to_owned();
    }
    let mut start = 0usize;
    while start < bytes.len() && (bytes[start] & 0xC0) == 0x80 {
        start += 1;
    }
    String::from_utf8_lossy(&bytes[start..]).into_owned()
}

fn validate_zip_entry_name(name: &str) -> Result<()> {
    anyhow::ensure!(!name.is_empty(), "empty zip entry name");
    anyhow::ensure!(
        !name.starts_with('/') && !name.contains('\\') && !name.contains(':'),
        "unsafe zip entry path: {name}"
    );
    anyhow::ensure!(
        !name.chars().any(char::is_control),
        "control character in zip entry name"
    );
    anyhow::ensure!(
        !name
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == ".."),
        "zip-slip traversal in entry name: {name}"
    );
    Ok(())
}

fn inflate_zip_entries(zip: &[u8]) -> Result<BTreeMap<String, String>> {
    let mut cursor = 0usize;
    let mut entries = BTreeMap::new();
    while cursor + 30 <= zip.len() && &zip[cursor..cursor + 4] == b"PK\x03\x04" {
        let method = u16::from_le_bytes(zip[cursor + 8..cursor + 10].try_into()?);
        anyhow::ensure!(method == 8, "expected deflate method 8, got {method}");
        let expected_crc = u32::from_le_bytes(zip[cursor + 14..cursor + 18].try_into()?);
        let comp_size = u32::from_le_bytes(zip[cursor + 18..cursor + 22].try_into()?) as usize;
        let uncomp_size = u32::from_le_bytes(zip[cursor + 22..cursor + 26].try_into()?) as usize;
        let name_len = u16::from_le_bytes(zip[cursor + 26..cursor + 28].try_into()?) as usize;
        let extra_len = u16::from_le_bytes(zip[cursor + 28..cursor + 30].try_into()?) as usize;

        let name_start = cursor
            .checked_add(30)
            .ok_or_else(|| anyhow::anyhow!("zip offset overflow"))?;
        let name_end = name_start
            .checked_add(name_len)
            .ok_or_else(|| anyhow::anyhow!("zip offset overflow"))?;
        let data_start = name_end
            .checked_add(extra_len)
            .ok_or_else(|| anyhow::anyhow!("zip offset overflow"))?;
        let data_end = data_start
            .checked_add(comp_size)
            .ok_or_else(|| anyhow::anyhow!("zip offset overflow"))?;
        anyhow::ensure!(data_end <= zip.len(), "truncated zip local entry");

        let name = std::str::from_utf8(&zip[name_start..name_end])?.to_owned();
        validate_zip_entry_name(&name)?;
        anyhow::ensure!(
            uncomp_size <= MAX_ZIP_ENTRY_BYTES,
            "zip entry {name} exceeds max uncompressed size ({uncomp_size} bytes)"
        );

        let mut decoder =
            DeflateDecoder::new(&zip[data_start..data_end]).take((MAX_ZIP_ENTRY_BYTES as u64) + 1);
        let mut inflated = Vec::with_capacity(uncomp_size.min(64 * 1024));
        decoder.read_to_end(&mut inflated)?;
        anyhow::ensure!(
            inflated.len() <= MAX_ZIP_ENTRY_BYTES && inflated.len() == uncomp_size,
            "inflated size mismatch for {name}"
        );
        let actual_crc = crc32fast::hash(&inflated);
        anyhow::ensure!(
            actual_crc == expected_crc,
            "zip CRC-32 mismatch for {name}: expected {expected_crc:#010x}, got {actual_crc:#010x}"
        );
        entries.insert(name, String::from_utf8(inflated)?);
        cursor = data_end;
    }
    Ok(entries)
}

fn decode_rendered_png_ink_pixels(renderer: &SoftwareTiledRenderer) -> Result<(u32, u32, usize)> {
    let png_bytes = renderer.export_png_bytes()?;
    let decoder = png::Decoder::new(Cursor::new(&png_bytes));
    let mut reader = decoder.read_info()?;
    let buf_len = reader.output_buffer_size().unwrap_or(0);
    let mut decoded_buf = vec![0u8; buf_len];
    let info = reader.next_frame(&mut decoded_buf)?;
    let non_zero_pixels = decoded_buf[..info.buffer_size()]
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| px[3] > 0)
        .count();
    Ok((info.width, info.height, non_zero_pixels))
}

#[cfg(test)]
fn run_smoke_and_bench(run_smoke: bool, run_bench: bool) -> Result<SmokeReport> {
    let startup_rss_kb = current_process_rss_kb().unwrap_or(0);
    run_smoke_and_bench_with_options(
        run_smoke,
        run_bench,
        startup_rss_kb,
        PerformanceProfile::Auto,
        0,
    )
}

fn run_smoke_and_bench_with_options(
    run_smoke: bool,
    run_bench: bool,
    startup_rss_kb: u64,
    perf_profile: PerformanceProfile,
    max_worker_override: usize,
) -> Result<SmokeReport> {
    let mut checks: Vec<(&'static str, bool, String)> = Vec::new();
    let mut all_ok = true;
    let mut post_engine_rss_kb = startup_rss_kb;

    if run_smoke {
        // P09: Startup & post-engine RSS footprint guardrail (checked before 1080p software buffers)
        let rss_mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0)?;
        let rss_engine = CapInkEngine::new(rss_mon, EngineConfig::default());
        std::hint::black_box(&rss_engine);
        post_engine_rss_kb = current_process_rss_kb().unwrap_or(0);
        drop(rss_engine);
        let startup_budget_kb: u64 = if cfg!(test) {
            131_072
        } else if cfg!(target_os = "windows") {
            24_576
        } else {
            16_384
        };
        let delta_budget_kb: u64 = if cfg!(test) { 65_536 } else { 4_096 };
        let delta_rss_kb = post_engine_rss_kb.saturating_sub(startup_rss_kb);
        let rss_supported = cfg!(any(
            target_os = "windows",
            target_os = "linux",
            target_os = "macos"
        ));
        let p09_startup_ok = if rss_supported {
            startup_rss_kb > 0 && startup_rss_kb <= startup_budget_kb
        } else {
            startup_rss_kb == 0 || startup_rss_kb <= startup_budget_kb
        };
        let p09_delta_ok =
            (!rss_supported || post_engine_rss_kb > 0) && delta_rss_kb <= delta_budget_kb;
        let p09 = p09_startup_ok && p09_delta_ok;
        all_ok &= p09;
        checks.push((
            "P09_memory_footprint_rss",
            p09,
            format!(
                "startup={}KiB (<={startup_budget_kb}KiB), post_engine={}KiB, delta={}KiB (<={delta_budget_kb}KiB)",
                startup_rss_kb, post_engine_rss_kb, delta_rss_kb
            ),
        ));

        // P01: Idle zero repaints
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0)?;
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut renderer = SoftwareTiledRenderer::new(1920, 1080);
        let _ = renderer.render_incremental(&mut engine);
        let idle = renderer.render_incremental(&mut engine);
        let p01 = idle.repainted_tiles == 0 && !engine.tick(10_000);
        all_ok &= p01;
        checks.push((
            "P01_idle_zero_repaints",
            p01,
            format!("repainted_tiles={}", idle.repainted_tiles),
        ));

        // P02: Strict palm rejection, 60Hz pen stroke, EraserTip erasure, redraw + PNG pixel decode
        let palm_blocked = engine.handle_pointer(
            PointerSource::Touch,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 1_000),
        ) == PointerResolution::IgnoredPalm;
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.4, 2_000),
        );
        for step in 1..=60 {
            let t = 2_000 + step * 16_667;
            let a = (step as f32) * 0.1;
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Move,
                PointSample::new(0.5 + a.cos() * 0.1, 0.5 + a.sin() * 0.1, 0.7, t),
            );
        }
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.6, 0.5, 0.5, 1_020_000),
        );
        let drew_60hz = engine.doc.strokes.len() == 1;
        let _ = renderer.render_incremental(&mut engine);
        let (w_before, h_before, pixels_before_erase) = decode_rendered_png_ink_pixels(&renderer)?;

        // Erase the stroke via PenButton::EraserTip at its starting coordinate
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::EraserTip,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.6, 1_040_000),
        );
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::EraserTip,
            PointerPhase::Up,
            PointSample::new(0.2, 0.2, 0.0, 1_050_000),
        );
        let erased_by_tip = engine.doc.strokes.is_empty();
        let _ = renderer.render_incremental(&mut engine);
        let (w_erased, h_erased, pixels_after_erase) = decode_rendered_png_ink_pixels(&renderer)?;

        // Redraw a stroke, render, encode PNG, and decode PNG frame pixels
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.25, 0.25, 0.6, 1_100_000),
        );
        for step in 1..=20 {
            let f = step as f32 * 0.015;
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Move,
                PointSample::new(0.25 + f, 0.25 + f, 0.75, 1_100_000 + step * 16_667),
            );
        }
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.56, 0.56, 0.6, 1_450_000),
        );
        let _ = renderer.render_incremental(&mut engine);
        let (w_after, h_after, non_zero_ink_pixels) = decode_rendered_png_ink_pixels(&renderer)?;

        let p02 = palm_blocked
            && drew_60hz
            && w_before == 1920
            && h_before == 1080
            && pixels_before_erase > 0
            && erased_by_tip
            && w_erased == 1920
            && h_erased == 1080
            && pixels_after_erase == 0
            && engine.doc.strokes.len() == 1
            && w_after == 1920
            && h_after == 1080
            && non_zero_ink_pixels > 0;
        all_ok &= p02;
        checks.push((
            "P02_pen_60fps_palm_eraser_and_pixels",
            p02,
            format!(
                "palm_blocked={palm_blocked}, drew={drew_60hz}, before_px={pixels_before_erase}, erased={erased_by_tip}, erased_px={pixels_after_erase}, redraw_px={non_zero_ink_pixels}"
            ),
        ));

        // P04 + P08: Multi-monitor non-zero origins ((0,0)@150%, (1920,0)@100% phys (2880,0), and 2880x1800@175%) + live DPI switch
        let m150 = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1200, 1.5)?;
        let m100 =
            MonitorRect::with_physical_origin(MonitorId(2), 1920, 0, 2880, 0, 1920, 1080, 1.0)?;
        engine.set_monitor(m150);
        let (nx1, ny1) = m150.virtual_dip_to_normalized(1234.25, 789.5);
        let m200 = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1200, 2.0)?;
        engine.set_monitor(m200);
        let (px1, py1) = m200.normalized_to_physical(nx1, ny1);
        let (nx1_b, ny1_b) = m200.physical_to_normalized(px1, py1);
        let (dx1, dy1) = m200.normalized_to_dip(nx1_b, ny1_b);
        let err1 = ((dx1 - 1234.25).powi(2) + (dy1 - 789.5).powi(2)).sqrt();

        engine.set_monitor(m100);
        let virt_x = 2880.25_f32;
        let virt_y = 540.5_f32;
        let second_mon_hit =
            m100.contains_virtual_dip(virt_x, virt_y) && !m150.contains_virtual_dip(virt_x, virt_y);
        let (nx2, ny2) = m100.virtual_dip_to_normalized(virt_x, virt_y);
        let (px2, py2) = m100.normalized_to_physical(nx2, ny2);
        let (nx2_b, ny2_b) = m100.physical_to_normalized(px2, py2);
        let (dx2, dy2) = m100.normalized_to_dip(nx2_b, ny2_b);
        let expected_local_x = virt_x - (m100.x as f32);
        let expected_local_y = virt_y - (m100.y as f32);
        let err2 = ((dx2 - expected_local_x).powi(2) + (dy2 - expected_local_y).powi(2)).sqrt();

        let m175 = MonitorRect::with_physical_bounds(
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
        )?;
        let mut eng_175 = CapInkEngine::new(m175, EngineConfig::default());
        let mut rend_175 =
            SoftwareTiledRenderer::new(m175.physical_width(), m175.physical_height());
        eng_175.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.65, 1_000),
        );
        eng_175.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Move,
            PointSample::new(0.5, 0.5, 0.75, 17_667),
        );
        eng_175.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.8, 0.8, 0.65, 34_334),
        );
        let _ = rend_175.render_incremental(&mut eng_175);
        let (w_175, h_175, pixels_175) = decode_rendered_png_ink_pixels(&rend_175)?;

        let p04 = second_mon_hit
            && err1 < 0.5
            && err2 < 0.5
            && engine.doc.monitor == m100
            && w_175 == 2880
            && h_175 == 1800
            && pixels_175 > 0;
        all_ok &= p04;
        checks.push((
            "P04_P08_multi_monitor_mixed_dpi",
            p04,
            format!(
                "err_m200={err1:.4}dip, err_m100_offset={err2:.4}dip, hit={second_mon_hit}, m175={}x{}_px={pixels_175}",
                w_175, h_175
            ),
        ));

        // P05: Cold init (engine + renderer) + AppConfig serialize/sanitize/roundtrip < 50 ms
        let t_cold = Instant::now();
        let cold_mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0)?;
        let mut cold_engine = CapInkEngine::new(cold_mon, EngineConfig::default());
        let mut cold_renderer = SoftwareTiledRenderer::new(1920, 1080);
        let _ = cold_renderer.render_incremental(&mut cold_engine);
        let mut cfg = AppConfig::default();
        cfg.tools.base_pen_width_dip = 6.5;
        cfg.network.osc_port = 9101;
        cfg.canvas.fading_ink.enabled = true;
        let cfg_json = serde_json::to_string(&cfg)?;
        let mut roundtrip: AppConfig = serde_json::from_str(&cfg_json)?;
        roundtrip.sanitize();
        cold_engine.apply_app_config(&roundtrip);
        let cold_us = t_cold.elapsed().as_micros() as u64;
        let p05_budget_us: u64 = if cfg!(debug_assertions) {
            250_000
        } else {
            50_000
        };
        let p05 = cold_us < p05_budget_us && roundtrip == cfg && cold_engine.fading_ink_enabled;
        all_ok &= p05;
        checks.push((
            "P05_cold_init_and_config_roundtrip",
            p05,
            format!("elapsed={cold_us}µs (<{p05_budget_us}µs)"),
        ));

        // P06: Battery forces Q0LowLatency (captured while on_battery=true) + load Q3->Q0 degradation & recovery
        let mut q_eng = CapInkEngine::new(mon, EngineConfig::default());
        let initial_tier = q_eng.quality_tier();
        q_eng.set_on_battery(true);
        let battery_tier = q_eng.quality_tier();
        q_eng.set_on_battery(false);

        for _ in 0..9 {
            q_eng.record_frame_time_us(22_000);
        }
        let degraded_tier = q_eng.quality_tier();
        for _ in 0..36 {
            q_eng.record_frame_time_us(3_000);
        }
        let recovered_tier = q_eng.quality_tier();
        let p06 = initial_tier == QualityTier::Q3Ultra
            && battery_tier == QualityTier::Q0LowLatency
            && degraded_tier == QualityTier::Q0LowLatency
            && recovered_tier == QualityTier::Q3Ultra;
        all_ok &= p06;
        checks.push((
            "P06_battery_q0_and_load_degradation",
            p06,
            format!(
                "battery={battery_tier:?}, degraded={degraded_tier:?}, recovered={recovered_tier:?}"
            ),
        ));

        // P07: Localized 120Hz single-segment incremental frame budget (p50 < 8_333 µs)
        let mut inc_eng = CapInkEngine::new(mon, EngineConfig::default());
        let mut inc_renderer = SoftwareTiledRenderer::new(1920, 1080);
        let _ = inc_renderer.render_incremental(&mut inc_eng);
        inc_eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.25, 0.25, 0.6, 0),
        );
        let _ = inc_renderer.render_incremental(&mut inc_eng);
        let mut inc_ring = TelemetryRing::new(128, 8_333);
        let mut repainted_frames = 0usize;
        for step in 1..=60u64 {
            let t0 = Instant::now();
            let offset = (step as f32) * 0.005;
            inc_eng.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Move,
                PointSample::new(0.25 + offset, 0.25 + offset * 0.5, 0.7, step * 8_333),
            );
            let stats = inc_renderer.render_incremental(&mut inc_eng);
            if stats.repainted_tiles > 0 {
                repainted_frames += 1;
            }
            inc_ring.record_frame_us(t0.elapsed().as_micros() as u64);
        }
        let inc_summary = inc_ring.summary();
        let p07_budget_us: u64 = if cfg!(debug_assertions) {
            32_000
        } else {
            8_333
        };
        let p07 = inc_summary.sample_count == 60
            && repainted_frames >= 50
            && inc_summary.p50_us < p07_budget_us
            && inc_summary.p95_us < p07_budget_us;
        all_ok &= p07;
        checks.push((
            "P07_120hz_incremental_frame_budget",
            p07,
            format!(
                "p50={}µs p95={}µs (<{p07_budget_us}µs gate; 120–480Hz+ headroom), repainted_frames={repainted_frames}/60, samples={}",
                inc_summary.p50_us, inc_summary.p95_us, inc_summary.sample_count
            ),
        ));

        // Hotkeys US & LATAM AltGr-safe
        let us_ok = HotkeyProfile::default_for(KeyboardLayout::UsAnsi)
            .validate()
            .is_ok();
        let latam_ok = HotkeyProfile::default_for(KeyboardLayout::LatamEs)
            .validate()
            .is_ok();
        let hk_ok = us_ok && latam_ok;
        all_ok &= hk_ok;
        checks.push((
            "ALTGR_SAFE_HOTKEYS",
            hk_ok,
            format!("us={us_ok}, latam={latam_ok}"),
        ));

        // Interactive text, Shift-constrained filled shape, StepBadge (1,2), 2-page BoardDeck, PDF 1.4 WinAnsi
        let mut deck_eng = CapInkEngine::new(
            MonitorRect::new(MonitorId(1), 0, 0, 1000, 1000, 1.0)?,
            EngineConfig::default(),
        );
        deck_eng.set_text_font_family("Georgia");
        deck_eng.set_text_bold(true);
        deck_eng.set_text_background_pill(true);
        deck_eng.begin_text_edit((0.1, 0.2));
        for ch in "Paso 1: áéíóúñ".chars() {
            deck_eng.text_insert_char(ch);
        }
        deck_eng.text_newline();
        for ch in "O(log n)".chars() {
            deck_eng.text_insert_char(ch);
        }
        let text_committed = deck_eng.commit_text_edit();
        let reedit_ok = deck_eng.begin_reedit_text_at((0.11, 0.2));
        if reedit_ok {
            deck_eng.text_insert_str("!");
        }
        let reedit_committed = deck_eng.commit_text_edit();
        let text_ok = text_committed && reedit_ok && reedit_committed;

        deck_eng.active_tool = ToolKind::Rect;
        deck_eng.shape_filled = true;
        deck_eng.handle_pointer_with_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.2, 0.2, 0.5, 10_000),
            true,
            false,
        );
        deck_eng.handle_pointer_with_mods(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.5, 0.3, 0.5, 20_000),
            true,
            false,
        );
        let shift_square_ok = deck_eng.doc.shapes.first().is_some_and(|sh| {
            sh.filled
                && ((sh.end.0 - sh.start.0).abs() - (sh.end.1 - sh.start.1).abs()).abs() < 1e-4
        });

        deck_eng.active_tool = ToolKind::StepBadge;
        deck_eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.4, 0.4, 0.5, 30_000),
        );
        deck_eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.6, 0.6, 0.5, 40_000),
        );
        let steps_ok = deck_eng.doc.steps.len() == 2
            && deck_eng.doc.steps[0].number == 1
            && deck_eng.doc.steps[1].number == 2;

        let p2_idx = deck_eng.add_page();
        deck_eng.active_tool = ToolKind::Pen;
        deck_eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.15, 0.15, 0.7, 50_000),
        );
        deck_eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.75, 0.75, 0.7, 60_000),
        );
        let deck = deck_eng.export_deck("Smoke Multi-Board");
        let pdf = export_deck_to_pdf(&deck.pages, 960.0, 540.0);
        let pdf_text = String::from_utf8_lossy(&pdf);
        let pdf_ok = p2_idx == 1
            && deck.pages.len() == 2
            && pdf_text.starts_with("%PDF-1.4")
            && pdf_text.contains("/Count 2")
            && pdf_text.contains("xref\n")
            && pdf_text.trim_end().ends_with("%%EOF")
            && pdf_text.contains("/Encoding /WinAnsiEncoding")
            && pdf_text.contains("/BaseFont /Times-Bold")
            && pdf_text.contains("\\341\\351\\355\\363\\372\\361")
            && pdf_text.contains("re B");
        let multiboard_ok = text_ok && shift_square_ok && steps_ok && pdf_ok;
        all_ok &= multiboard_ok;
        checks.push((
            "TEXT_SHAPES_STEPS_MULTIBOARD_PDF",
            multiboard_ok,
            format!(
                "text={text_ok}, square={shift_square_ok}, steps={steps_ok}, pdf={}B",
                pdf.len()
            ),
        ));

        // Ed25519 Offline License: valid + tampered + wrong key + small-order torsion key + expired
        let seed = [11u8; 32];
        let pk = public_key_from_seed(&seed)?;
        let exp = 1_750_000_000u64;
        let tok = sign_token(
            &LicensePayload {
                license_id: "smoke".into(),
                holder_hash: "sha256:smoke".into(),
                product: "capink".into(),
                tier: LicenseTier::AllPlatformsBundle,
                channels: vec![LicenseChannel::StripeWeb],
                issued_at_unix: 1_700_000_000,
                expires_at_unix: Some(exp),
                offline_grace_days: 14,
            },
            &seed,
        )?;
        let valid_ok = verify_token(&tok, &pk, 1_740_000_000).is_ok();
        let mut tampered = tok.clone();
        let flip = if &tok[10..11] == "A" { "B" } else { "A" };
        tampered.replace_range(10..11, flip);
        let tampered_rejected =
            verify_token(&tampered, &pk, 1_740_000_000) == Err(LicenseError::InvalidSignature);
        let wrong_pk = public_key_from_seed(&[12u8; 32])?;
        let wrong_key_rejected =
            verify_token(&tok, &wrong_pk, 1_740_000_000) == Err(LicenseError::InvalidSignature);
        let mut small_order_pk = [0u8; 32];
        small_order_pk[0] = 1;
        let small_order_rejected =
            verify_token(&tok, &small_order_pk, 1_740_000_000) == Err(LicenseError::InvalidKey);
        let expired_rejected =
            verify_token(&tok, &pk, exp + 15 * 86_400) == Err(LicenseError::Expired);
        let lic_ok = valid_ok
            && tampered_rejected
            && wrong_key_rejected
            && small_order_rejected
            && expired_rejected;
        all_ok &= lic_ok;
        checks.push((
            "ED25519_NEGATIVE_AND_VALID",
            lic_ok,
            format!(
                "valid={valid_ok}, tampered={tampered_rejected}, wrong_key={wrong_key_rejected}, small_order={small_order_rejected}, expired={expired_rejected}"
            ),
        ));

        // OSC 1.0 command mapping + NaN rejection
        let osc_bytes = OscMessage {
            address: "/capink/pen/color".into(),
            args: vec![OscArg::String("#4F7CFF".into())],
        }
        .encode();
        let osc_cmd_ok = OscMessage::parse(&osc_bytes)
            .ok()
            .and_then(|m| m.to_remote_command())
            == Some(RemoteCommand::SetColor(ColorRgba::BLUE_ACCENT));
        let osc_nan_pkt = OscMessage {
            address: "/capink/zoom".into(),
            args: vec![OscArg::Float(f32::NAN)],
        }
        .encode();
        let osc_nan_rejected = OscMessage::parse(&osc_nan_pkt) == Err(OscError::InvalidFloat);
        let proto_ok = osc_cmd_ok && osc_nan_rejected;
        all_ok &= proto_ok;
        checks.push((
            "OSC_PROTOCOL",
            proto_ok,
            format!("osc_cmd={osc_cmd_ok}, osc_nan_rej={osc_nan_rejected}"),
        ));

        // Diag ZIP inflate & privacy scrub verification
        let sys = DiagSystemInfo {
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            os: std::env::consts::OS.to_owned(),
            arch: std::env::consts::ARCH.to_owned(),
            monitors_count: 1,
            backend: "SoftwareTiledRenderer".to_owned(),
        };
        let perf_ring = TelemetryRing::new(16, 16_000);
        let zip_bytes = build_diag_zip_bytes(
            &sys,
            &perf_ring.summary(),
            r#"{"home":"C:\\Users\\jorge\\AppData","email":"teacher@capdesis.com"}"#,
            r"opened C:\Users\jorge\lesson.capink by teacher@capdesis.com",
        )?;
        let inflated = inflate_zip_entries(&zip_bytes)?;
        let no_leaks = inflated.len() == 4
            && inflated
                .values()
                .all(|txt| !txt.contains("teacher@capdesis.com") && !txt.contains("jorge"));
        all_ok &= no_leaks;
        checks.push((
            "DIAG_ZIP_INFLATE_AND_PRIVACY",
            no_leaks,
            format!("entries={}, scrubbed={no_leaks}", inflated.len()),
        ));

        // Competitor superset parity: Redact mosaic + PDF redaction, Timer MM:SS zero-idle,
        // Click Ripples expiry, Loupe zoomed pixels, and Rainbow Ink hue cycling.
        let sup_mon = MonitorRect::new(MonitorId(1), 0, 0, 640, 360, 1.0)?;
        let mut sup_eng = CapInkEngine::new(sup_mon, EngineConfig::default());
        let mut sup_ren = SoftwareTiledRenderer::new(640, 360);
        sup_eng.set_board_mode(BoardMode::Blackboard);
        sup_eng.active_tool = ToolKind::Redact;
        sup_eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.5, 10_000),
        );
        sup_eng.handle_pointer(
            PointerSource::Mouse,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.3, 0.3, 0.5, 20_000),
        );
        sup_eng.toggle_timer(20_000);
        sup_eng.click_ripples_enabled = true;
        sup_eng.emit_click_ripple(0.5, 0.5, PenButton::Primary, 20_000);
        sup_eng.toggle_loupe();
        sup_eng.set_loupe_pos(0.2, 0.7);
        sup_eng.toggle_rainbow_ink();
        sup_eng.active_tool = ToolKind::Pen;
        sup_eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.4, 0.4, 0.7, 25_000),
        );
        sup_eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.6, 0.4, 0.7, 30_000),
        );
        sup_eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.4, 0.6, 0.7, 35_000),
        );
        sup_eng.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.6, 0.6, 0.7, 40_000),
        );
        let rainbow_ok = sup_eng.doc.strokes.len() == 2
            && sup_eng.doc.strokes[0].color != sup_eng.doc.strokes[1].color;
        sup_eng.mark_all_dirty();
        let sup_stats = sup_ren.render_incremental(&mut sup_eng);
        let ridx = ((72 * 640 + 128) as usize) * 4;
        let redact_px_ok =
            sup_stats.repainted_tiles >= 4 && sup_ren.rgba_buf[ridx..ridx + 4] != [18, 22, 29, 255];
        let sup_pdf = export_deck_to_pdf(&sup_eng.export_deck("sup").pages, 640.0, 360.0);
        let redact_pdf_ok = String::from_utf8_lossy(&sup_pdf).contains("0.12 0.16 0.23 rg");
        let ripple_exp_ok =
            sup_eng.tick(450_000) && sup_eng.click_ripples().iter().all(Option::is_none);
        sup_eng.toggle_timer(450_000); // hide/pause timer
        let timer_idle_ok = !sup_eng.has_active_animations() && !sup_eng.tick(500_000);
        let halo_init_off = !sup_eng.cursor_highlight.enabled;
        let halo_on =
            sup_eng.toggle_cursor_highlight() && sup_eng.set_cursor_highlight_pos(Some((0.5, 0.5)));
        let mut kc_styles_ok = true;
        for &style in &capink_core::KeyCastStyle::ALL {
            sup_eng.set_keycast_style(style);
            sup_eng.push_keycap("Ctrl+Shift+P", style.canonical_name(), 500_000);
            sup_eng.mark_all_dirty();
            let st_ren = sup_ren.render_incremental(&mut sup_eng);
            kc_styles_ok &= st_ren.repainted_tiles > 0;
        }
        let token_fmt_ok = capink_core::format_keycast_token("Ctrl", true) == "\u{2303}"
            && capink_core::format_keycast_token_ascii("Ctrl", true) == "^";
        let keycast_pushed =
            kc_styles_ok && token_fmt_ok && sup_eng.active_keycaps(500_000).count() >= 1;
        sup_eng.tick(3_000_000);
        let keycast_expired = sup_eng.active_keycaps(3_000_000).count() == 0;
        let cam_privacy_ok = !sup_eng.camera_bubble_active
            && sup_eng.cycle_camera_shape() == capink_core::CameraShape::RoundedSquare;
        let sup_ok = rainbow_ok
            && redact_px_ok
            && redact_pdf_ok
            && ripple_exp_ok
            && timer_idle_ok
            && halo_init_off
            && halo_on
            && keycast_pushed
            && keycast_expired
            && cam_privacy_ok;
        all_ok &= sup_ok;
        checks.push((
            "COMPETITOR_PARITY_FEATURES",
            sup_ok,
            format!(
                "redact_px={redact_px_ok}, redact_pdf={redact_pdf_ok}, rainbow={rainbow_ok}, ripple_exp={ripple_exp_ok}, timer_idle={timer_idle_ok}, studio_pack={}",
                halo_init_off && halo_on && keycast_pushed && keycast_expired && cam_privacy_ok
            ),
        ));
    }

    let mut p50 = 0;
    let mut p95 = 0;
    let mut p99 = 0;
    let mut throughput = 0;

    if run_bench {
        let hw_spec = probe_hardware_spec();
        let hw_rec = recommend_profile(&hw_spec, perf_profile);
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0)?;
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        let mut renderer = SoftwareTiledRenderer::new(1920, 1080);
        let workers = effective_max_worker_threads(max_worker_override, hw_rec.max_worker_threads);
        if workers > 0 {
            renderer.set_max_threads(workers);
        }
        let _ = renderer.render_incremental(&mut engine);

        // 5 untimed warmup frames eliminate first-touch page faults and JIT/translation spikes.
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.1, 0.1, 0.6, 0),
        );
        for w in 1..=5u64 {
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Move,
                PointSample::new(0.1 + (w as f32) * 0.05, 0.1, 0.6, w * 1_000),
            );
            let _ = renderer.render_incremental(&mut engine);
        }
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.35, 0.1, 0.6, 6_000),
        );
        engine.clear();
        let _ = renderer.render_incremental(&mut engine);

        let mut ring = TelemetryRing::new(1_200, 16_000);
        let total_segments = 10_000u64;
        let bench_start = Instant::now();

        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Down,
            PointSample::new(0.05, 0.05, 0.6, 0),
        );
        let mut frame_t0 = Instant::now();
        for i in 1..=total_segments {
            let row = i / 200;
            let col = i % 200;
            let fx = if row % 2 == 0 {
                0.05 + (col as f32) * 0.004
            } else {
                0.85 - (col as f32) * 0.004
            };
            let fy = 0.05 + (row as f32) * 0.015;
            engine.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Move,
                PointSample::new(fx.min(0.95), fy.min(0.95), 0.7, i * 1_000),
            );
            // Time the ENTIRE 10-sample + render frame (no eviction in 1200-cap ring)
            if i % 10 == 0 {
                let _ = renderer.render_incremental(&mut engine);
                ring.record_frame_us(frame_t0.elapsed().as_micros() as u64);
                frame_t0 = Instant::now();
            }
        }
        engine.handle_pointer(
            PointerSource::Pen,
            PenButton::Primary,
            PointerPhase::Up,
            PointSample::new(0.9, 0.9, 0.6, total_segments * 1_000 + 1_000),
        );
        let _ = renderer.render_incremental(&mut engine);

        let total_elapsed = bench_start.elapsed().as_secs_f64().max(1e-6);
        throughput = (total_segments as f64 / total_elapsed) as u64;
        let summary = ring.summary();
        p50 = summary.p50_us;
        p95 = summary.p95_us;
        p99 = summary.p99_us;
        let non_zero_pixels = renderer
            .rgba_buf
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 0)
            .count();

        let p95_budget_us: u64 = if cfg!(debug_assertions) {
            64_000
        } else {
            16_000
        };
        let p99_ok = cfg!(debug_assertions) || p99 < 16_000;
        let budget_ok =
            summary.sample_count == 1_000 && p95 < p95_budget_us && p99_ok && non_zero_pixels > 0;
        all_ok &= budget_ok;
        checks.push((
            "P03_10k_segments_full_frame_bench",
            budget_ok,
            format!(
                "samples={}, p95={p95}µs (<{p95_budget_us}µs), p99={p99}µs, dropped={}, pixels={non_zero_pixels}, throughput={throughput} seg/s",
                summary.sample_count, summary.dropped_frames
            ),
        ));
    }

    Ok(SmokeReport {
        passed: all_ok,
        checks,
        bench_p50_us: p50,
        bench_p95_us: p95,
        bench_p99_us: p99,
        bench_segments_per_sec: throughput,
        startup_rss_kb,
        post_engine_rss_kb,
    })
}

struct ActiveConnGuard(Arc<AtomicUsize>);

impl Drop for ActiveConnGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

fn try_acquire_conn_guard(counter: &Arc<AtomicUsize>) -> Option<ActiveConnGuard> {
    let mut cur = counter.load(Ordering::Acquire);
    loop {
        if cur >= MAX_CONCURRENT_TCP_CONNS {
            return None;
        }
        match counter.compare_exchange_weak(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return Some(ActiveConnGuard(Arc::clone(counter))),
            Err(observed) => cur = observed,
        }
    }
}

#[cfg(test)]
fn try_acquire_conn(counter: &AtomicUsize) -> bool {
    let mut cur = counter.load(Ordering::Acquire);
    loop {
        if cur >= MAX_CONCURRENT_TCP_CONNS {
            return false;
        }
        match counter.compare_exchange_weak(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return true,
            Err(observed) => cur = observed,
        }
    }
}

fn constant_time_auth_match(expected: &str, provided: Option<&str>) -> bool {
    if expected.is_empty() {
        return false;
    }
    let Some(tok) = provided else {
        return false;
    };
    let mut expected_digest: [u8; 32] = sha2::Sha256::digest(expected.as_bytes()).into();
    let mut provided_digest: [u8; 32] = sha2::Sha256::digest(tok.as_bytes()).into();
    let matched = bool::from(expected_digest.ct_eq(&provided_digest));
    expected_digest.zeroize();
    provided_digest.zeroize();
    matched
}

#[derive(Debug, Clone)]
struct FixedWindowLimiter {
    window_start: Instant,
    count: u32,
    max_per_window: u32,
    window: Duration,
}

impl FixedWindowLimiter {
    fn new(max_per_window: u32, window: Duration) -> Self {
        Self {
            window_start: Instant::now(),
            count: 0,
            max_per_window,
            window,
        }
    }

    fn refresh_window(&mut self, now: Instant) {
        if now.saturating_duration_since(self.window_start) >= self.window {
            self.window_start = now;
            self.count = 0;
        }
    }

    fn is_exhausted(&mut self, now: Instant) -> bool {
        self.refresh_window(now);
        self.count >= self.max_per_window
    }

    fn allow(&mut self, now: Instant) -> bool {
        self.refresh_window(now);
        if self.count >= self.max_per_window {
            return false;
        }
        self.count += 1;
        true
    }
}

struct ControlLimiters {
    global_tcp: FixedWindowLimiter,
    auth_failures: FixedWindowLimiter,
    side_effect_cooldown: FixedWindowLimiter,
}

impl ControlLimiters {
    fn new() -> Self {
        Self {
            global_tcp: FixedWindowLimiter::new(60, Duration::from_secs(1)),
            auth_failures: FixedWindowLimiter::new(10, Duration::from_secs(60)),
            side_effect_cooldown: FixedWindowLimiter::new(2, Duration::from_secs(1)),
        }
    }

    #[cfg(test)]
    fn with_windows(global_w: Duration, auth_w: Duration, cooldown_w: Duration) -> Self {
        Self {
            global_tcp: FixedWindowLimiter::new(60, global_w),
            auth_failures: FixedWindowLimiter::new(10, auth_w),
            side_effect_cooldown: FixedWindowLimiter::new(2, cooldown_w),
        }
    }
}

/// Remote commands with externally visible side effects (exports, clipboard,
/// snapshot writes, camera/toolbar toggles). TCP and OSC must apply the same
/// `FixedWindowLimiter` cooldown to every command in this list, and OSC must
/// also refuse them when auth is required but absent. Keeping one predicate
/// prevents the lists from drifting apart again (#127).
fn remote_command_has_side_effects(cmd: &RemoteCommand) -> bool {
    matches!(
        cmd,
        RemoteCommand::ExportPdf
            | RemoteCommand::ScreenshotClipboard
            | RemoteCommand::SaveSnapshotPng
            | RemoteCommand::ToggleToolbarCapture
            | RemoteCommand::ToggleFreezeZoom
            | RemoteCommand::ToggleLoupe
            | RemoteCommand::ToggleCameraBubble
    )
}

fn write_control_response(stream: &mut TcpStream, resp: &ControlResponse) {
    if let Ok(json) = serde_json::to_string(resp) {
        let _ = writeln!(stream, "{json}");
        let _ = stream.flush();
    }
}

#[cfg(test)]
fn handle_tcp_connection(
    stream: TcpStream,
    engine: &Arc<Mutex<CapInkEngine>>,
    net_cfg: &NetworkControlConfig,
) {
    let limiters = Arc::new(Mutex::new(ControlLimiters::new()));
    handle_tcp_connection_with_limiters(stream, engine, net_cfg, &limiters);
}

fn finish_control_response(mut stream: TcpStream, response: &ControlResponse) {
    write_control_response(&mut stream, response);
    // Send response EOF (FIN) first, then perform a short bounded lingering read
    // so in-flight request bytes and the peer's FIN arrive before socket close.
    // Without this, Winsock loopback can emit TCP RST (WSAECONNABORTED 10053)
    // and discard the unread JSON response in the client's receive buffer.
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let linger_deadline = Instant::now() + Duration::from_millis(50);
    let mut sink = [0u8; 4096];
    let mut drained = 0usize;
    while drained < 65_536 {
        let Some(remaining) = linger_deadline.checked_duration_since(Instant::now()) else {
            break;
        };
        if remaining.is_zero() {
            break;
        }
        if stream.set_read_timeout(Some(remaining)).is_err() {
            break;
        }
        match stream.read(&mut sink) {
            Ok(0) | Err(_) => break,
            Ok(n) => drained += n,
        }
    }
}

fn handle_tcp_connection_with_limiters(
    mut stream: TcpStream,
    engine: &Arc<Mutex<CapInkEngine>>,
    net_cfg: &NetworkControlConfig,
    limiters: &Arc<Mutex<ControlLimiters>>,
) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let entry_now = Instant::now();
    let preread_reject = {
        let mut lim = limiters.lock();
        if lim.global_tcp.is_exhausted(entry_now) {
            Some("rate limited")
        } else if net_cfg.require_auth && lim.auth_failures.is_exhausted(entry_now) {
            Some("too many authentication failures")
        } else {
            None
        }
    };
    if let Some(msg) = preread_reject {
        finish_control_response(
            stream,
            &ControlResponse {
                id: 0,
                ok: false,
                message: msg.to_owned(),
            },
        );
        return;
    }

    let deadline = Instant::now() + Duration::from_secs(2);

    let max_line = MAX_TCP_LINE_BYTES as usize;
    let mut line_bytes = Vec::with_capacity(256);
    let mut buf = [0u8; 1024];
    let mut eof = false;

    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            finish_control_response(
                stream,
                &ControlResponse {
                    id: 0,
                    ok: false,
                    message: "read timeout".to_owned(),
                },
            );
            return;
        }
        let _ = stream.set_read_timeout(Some(remaining));
        let to_read = (max_line + 1 - line_bytes.len()).min(buf.len());
        match stream.read(&mut buf[..to_read]) {
            Ok(0) => {
                eof = true;
                break;
            }
            Ok(n) => {
                if let Some(nl_pos) = buf[..n].iter().position(|&b| b == b'\n') {
                    line_bytes.extend_from_slice(&buf[..=nl_pos]);
                    break;
                }
                line_bytes.extend_from_slice(&buf[..n]);
                if line_bytes.len() > max_line {
                    break;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => {
                finish_control_response(
                    stream,
                    &ControlResponse {
                        id: 0,
                        ok: false,
                        message: format!("read error: {err}"),
                    },
                );
                return;
            }
        }
    }

    if line_bytes.is_empty() && eof {
        let _ = stream.shutdown(std::net::Shutdown::Both);
        return;
    }

    if line_bytes.len() > max_line || (line_bytes.len() == max_line && !line_bytes.ends_with(b"\n"))
    {
        finish_control_response(
            stream,
            &ControlResponse {
                id: 0,
                ok: false,
                message: format!("request exceeds {MAX_TCP_LINE_BYTES} byte limit"),
            },
        );
        return;
    }

    let Ok(line_str) = std::str::from_utf8(&line_bytes) else {
        finish_control_response(
            stream,
            &ControlResponse {
                id: 0,
                ok: false,
                message: "invalid UTF-8 control request".to_owned(),
            },
        );
        return;
    };

    let now = Instant::now();
    let postread_reject = {
        let mut lim = limiters.lock();
        if !lim.global_tcp.allow(now) {
            Some("rate limited")
        } else if net_cfg.require_auth && lim.auth_failures.is_exhausted(now) {
            Some("too many authentication failures")
        } else {
            None
        }
    };
    if let Some(msg) = postread_reject {
        finish_control_response(
            stream,
            &ControlResponse {
                id: 0,
                ok: false,
                message: msg.to_owned(),
            },
        );
        return;
    }

    let req: ControlRequest = match serde_json::from_str(line_str.trim_end()) {
        Ok(r) => r,
        Err(err) => {
            finish_control_response(
                stream,
                &ControlResponse {
                    id: 0,
                    ok: false,
                    message: format!("malformed control request: {err}"),
                },
            );
            return;
        }
    };

    if net_cfg.require_auth
        && !constant_time_auth_match(&net_cfg.auth_token, req.auth_token.as_deref())
    {
        let mut lim = limiters.lock();
        let msg = if lim.auth_failures.allow(now) {
            "unauthorized"
        } else {
            "too many authentication failures"
        };
        drop(lim);
        finish_control_response(
            stream,
            &ControlResponse {
                id: req.id,
                ok: false,
                message: msg.to_owned(),
            },
        );
        return;
    }

    if remote_command_has_side_effects(&req.command) {
        let allowed = {
            let mut lim = limiters.lock();
            lim.side_effect_cooldown.allow(now)
        };
        if !allowed {
            finish_control_response(
                stream,
                &ControlResponse {
                    id: req.id,
                    ok: false,
                    message: "rate limited: cooldown active".to_owned(),
                },
            );
            return;
        }
    }

    let resp = match apply_remote_command(engine, req.command) {
        Ok(msg) => ControlResponse {
            id: req.id,
            ok: true,
            message: msg,
        },
        Err(err) => ControlResponse {
            id: req.id,
            ok: false,
            message: err,
        },
    };
    finish_control_response(stream, &resp);
}

fn is_transient_udp_err(err: &std::io::Error) -> bool {
    matches!(
        err.kind(),
        std::io::ErrorKind::WouldBlock
            | std::io::ErrorKind::TimedOut
            | std::io::ErrorKind::Interrupted
            | std::io::ErrorKind::ConnectionReset
    ) || matches!(err.raw_os_error(), Some(10040 | 10054))
}

fn handle_osc_datagram_with_cooldown(
    buf: &[u8],
    engine: &Arc<Mutex<CapInkEngine>>,
    net_cfg: &NetworkControlConfig,
    side_effect_limiter: Option<&mut FixedWindowLimiter>,
) -> bool {
    let Ok(msg) = OscMessage::parse(buf) else {
        return false;
    };
    let Some(cmd) = msg.to_remote_command() else {
        return false;
    };
    if net_cfg.require_auth && remote_command_has_side_effects(&cmd) {
        return false;
    }
    if let Some(lim) = side_effect_limiter
        && remote_command_has_side_effects(&cmd)
        && !lim.allow(Instant::now())
    {
        return false;
    }
    match apply_remote_command(engine, cmd) {
        Ok(_) => true,
        Err(err) => {
            eprintln!("[capink] OSC command failed: {err}");
            false
        }
    }
}

#[cfg_attr(not(test), allow(dead_code))]
fn handle_osc_datagram(
    buf: &[u8],
    engine: &Arc<Mutex<CapInkEngine>>,
    net_cfg: &NetworkControlConfig,
) -> bool {
    handle_osc_datagram_with_cooldown(buf, engine, net_cfg, None)
}

const LOG_APPEND_FAILURE_REPORT_EVERY: u64 = 100;
static LOG_APPEND_FAILURE_COUNT: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
thread_local! {
    static LOG_FAILURE_CAPTURE: std::cell::RefCell<Option<Vec<String>>> =
        const { std::cell::RefCell::new(None) };
}

fn log_append_failure_should_report(consecutive_failures: u64) -> bool {
    consecutive_failures == 1
        || (consecutive_failures > 0
            && consecutive_failures.is_multiple_of(LOG_APPEND_FAILURE_REPORT_EVERY))
}

fn format_log_append_failure(
    level: LogLevel,
    err: &dyn std::fmt::Display,
    failures: u64,
) -> String {
    let clean_level = level.as_str();
    let clean_err = capink_diag::scrub_sensitive(&err.to_string()).replace(['\r', '\n'], " ");
    if failures > 1 {
        format!(
            "[capink] Rolling log append failed (level={clean_level}): {clean_err}; {failures} consecutive failures, will report again every {LOG_APPEND_FAILURE_REPORT_EVERY} failures"
        )
    } else {
        format!(
            "[capink] Rolling log append failed (level={clean_level}): {clean_err}; repeated failures are suppressed until failure #{LOG_APPEND_FAILURE_REPORT_EVERY}"
        )
    }
}

fn emit_log_line_failure(line: &str) {
    #[cfg(test)]
    {
        let captured = LOG_FAILURE_CAPTURE.with(|cell| {
            if let Some(buf) = cell.borrow_mut().as_mut() {
                buf.push(line.to_owned());
                true
            } else {
                false
            }
        });
        if captured {
            return;
        }
    }
    eprintln!("{line}");
}

fn log_line(logger: Option<&Arc<RollingLogger>>, level: LogLevel, message: &str) {
    if let Some(lg) = logger {
        match lg.append_line(level, message) {
            Ok(()) => LOG_APPEND_FAILURE_COUNT.store(0, Ordering::Relaxed),
            Err(err) => {
                let failures = LOG_APPEND_FAILURE_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
                if log_append_failure_should_report(failures) {
                    emit_log_line_failure(&format_log_append_failure(level, &err, failures));
                }
            }
        }
    }
}

type ControlBindAddrs = (Option<std::net::SocketAddr>, Option<std::net::SocketAddr>);
type InteractiveSessionInit = (
    Arc<Mutex<CapInkEngine>>,
    Option<Arc<RollingLogger>>,
    ControlBindAddrs,
);

fn spawn_control_listeners(
    engine: Arc<Mutex<CapInkEngine>>,
    net_cfg: &NetworkControlConfig,
    logger: Option<&Arc<RollingLogger>>,
) -> ControlBindAddrs {
    let mut osc_bound = None;
    let mut tcp_bound = None;

    if net_cfg.osc_enabled {
        match net_cfg.osc_bind_addr.parse::<std::net::IpAddr>() {
            Ok(ip) if !ip.is_loopback() && net_cfg.require_auth => {
                eprintln!(
                    "[capink] Refusing to bind unauthenticated OSC listener on non-loopback address {ip} while require_auth=true"
                );
                log_line(
                    logger,
                    LogLevel::Warn,
                    &format!(
                        "Refusing to bind unauthenticated OSC listener on non-loopback address {ip} while require_auth=true"
                    ),
                );
            }
            Ok(ip) => {
                let addr = std::net::SocketAddr::new(ip, net_cfg.osc_port);
                match UdpSocket::bind(addr) {
                    Ok(sock) => {
                        let bound = sock.local_addr().unwrap_or(addr);
                        osc_bound = Some(bound);
                        eprintln!("[capink] OSC control listener bound on {bound}");
                        log_line(
                            logger,
                            LogLevel::Info,
                            &format!("OSC control listener bound on {bound}"),
                        );
                        let eng_osc = Arc::clone(&engine);
                        let osc_cfg = net_cfg.clone();
                        let osc_logger = logger.cloned();
                        std::thread::spawn(move || {
                            let mut osc_limiter =
                                FixedWindowLimiter::new(60, Duration::from_secs(1));
                            let mut osc_side_effect_limiter =
                                FixedWindowLimiter::new(2, Duration::from_millis(700));
                            let mut buf = [0u8; MAX_OSC_PACKET_BYTES + 1];
                            loop {
                                match sock.recv_from(&mut buf) {
                                    Ok((len, _)) => {
                                        if len > MAX_OSC_PACKET_BYTES {
                                            continue;
                                        }
                                        if !osc_limiter.allow(Instant::now()) {
                                            continue;
                                        }
                                        let _ = handle_osc_datagram_with_cooldown(
                                            &buf[..len],
                                            &eng_osc,
                                            &osc_cfg,
                                            Some(&mut osc_side_effect_limiter),
                                        );
                                    }
                                    Err(ref e) if is_transient_udp_err(e) => continue,
                                    Err(err) => {
                                        log_line(
                                            osc_logger.as_ref(),
                                            LogLevel::Error,
                                            &format!("OSC UDP recv_from stopped: {err}"),
                                        );
                                        break;
                                    }
                                }
                            }
                        });
                    }
                    Err(err) => {
                        eprintln!("[capink] Failed to bind OSC UDP listener on {addr}: {err}");
                        log_line(
                            logger,
                            LogLevel::Error,
                            &format!("Failed to bind OSC UDP listener on {addr}: {err}"),
                        );
                    }
                }
            }
            Err(err) => {
                eprintln!(
                    "[capink] Invalid OSC bind address {}: {err}",
                    net_cfg.osc_bind_addr
                );
                log_line(
                    logger,
                    LogLevel::Error,
                    &format!("Invalid OSC bind address {}: {err}", net_cfg.osc_bind_addr),
                );
            }
        }
    }

    if net_cfg.tcp_enabled {
        match net_cfg.tcp_bind_addr.parse::<std::net::IpAddr>() {
            Ok(ip)
                if !ip.is_loopback()
                    && (!net_cfg.require_auth || net_cfg.auth_token.is_empty()) =>
            {
                eprintln!(
                    "[capink] Refusing to bind TCP control listener on non-loopback address {ip} without require_auth and non-empty auth_token"
                );
                log_line(
                    logger,
                    LogLevel::Warn,
                    &format!(
                        "Refusing to bind TCP control listener on non-loopback address {ip} without require_auth and non-empty auth_token"
                    ),
                );
            }
            Ok(ip) => {
                let addr = std::net::SocketAddr::new(ip, net_cfg.tcp_port);
                match TcpListener::bind(addr) {
                    Ok(listener) => {
                        let bound = listener.local_addr().unwrap_or(addr);
                        tcp_bound = Some(bound);
                        eprintln!("[capink] TCP control listener bound on {bound}");
                        log_line(
                            logger,
                            LogLevel::Info,
                            &format!("TCP control listener bound on {bound}"),
                        );
                        let eng_tcp = Arc::clone(&engine);
                        let tcp_cfg = net_cfg.clone();
                        let tcp_logger = logger.cloned();
                        std::thread::spawn(move || {
                            let active_conns = Arc::new(AtomicUsize::new(0));
                            let limiters = Arc::new(Mutex::new(ControlLimiters::new()));
                            loop {
                                match listener.accept() {
                                    Ok((stream, _)) => {
                                        let Some(conn_guard) =
                                            try_acquire_conn_guard(&active_conns)
                                        else {
                                            // Drop immediately without blocking the accept loop on slow clients.
                                            let _ = stream.shutdown(std::net::Shutdown::Both);
                                            continue;
                                        };
                                        let eng = Arc::clone(&eng_tcp);
                                        let cfg = tcp_cfg.clone();
                                        let lim = Arc::clone(&limiters);
                                        let _ = std::thread::Builder::new()
                                            .name("capink-tcp-ctrl".to_owned())
                                            .spawn(move || {
                                                let _conn_guard = conn_guard;
                                                handle_tcp_connection_with_limiters(
                                                    stream, &eng, &cfg, &lim,
                                                );
                                            });
                                    }
                                    Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => {
                                        continue;
                                    }
                                    Err(err) => {
                                        log_line(
                                            tcp_logger.as_ref(),
                                            LogLevel::Warn,
                                            &format!("TCP accept error: {err}"),
                                        );
                                        std::thread::sleep(Duration::from_millis(50));
                                    }
                                }
                            }
                        });
                    }
                    Err(err) => {
                        eprintln!("[capink] Failed to bind TCP control listener on {addr}: {err}");
                        log_line(
                            logger,
                            LogLevel::Error,
                            &format!("Failed to bind TCP control listener on {addr}: {err}"),
                        );
                    }
                }
            }
            Err(err) => {
                eprintln!(
                    "[capink] Invalid TCP bind address {}: {err}",
                    net_cfg.tcp_bind_addr
                );
                log_line(
                    logger,
                    LogLevel::Error,
                    &format!("Invalid TCP bind address {}: {err}", net_cfg.tcp_bind_addr),
                );
            }
        }
    }

    (osc_bound, tcp_bound)
}

fn unique_temp_path(prefix: &str, ext: &str) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let pid = std::process::id();
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("{prefix}-{ts}-{pid}-{seq}.{ext}"))
}

fn remote_export_temp_path(dir: &Path) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let _ = capink_core::tmpsweep::sweep_export_tmp(dir);
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    dir.join(capink_core::tmpsweep::export_pdf_tmp_name(
        std::process::id(),
        nonce,
        seq,
    ))
}

fn write_private_new_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut opts = std::fs::OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    file.write_all(bytes)?;
    file.flush()
}

/// Effective software-renderer worker cap: the user-configured
/// `performance.max_worker_threads` override (sanitized to `1..=64` when
/// set) wins over the hardware recommendation; `0` means no override (#138).
fn effective_max_worker_threads(config_override: usize, hw_recommendation: usize) -> usize {
    if config_override > 0 {
        config_override.min(64)
    } else {
        hw_recommendation
    }
}

fn render_headless_snapshot_png(
    engine: &Arc<Mutex<CapInkEngine>>,
    prefix: &str,
) -> Result<(u32, u32, usize, std::path::PathBuf), String> {
    let (mon, doc_snapshot, max_worker_override) = {
        let eng = engine.lock();
        (
            eng.doc.monitor,
            eng.doc.clone(),
            eng.config.max_worker_threads,
        )
    };
    let hw_rec = recommend_profile(&probe_hardware_spec(), PerformanceProfile::Auto);
    let mut snap_engine = CapInkEngine::new(mon, EngineConfig::default());
    snap_engine.doc = doc_snapshot;
    snap_engine.mark_all_dirty();
    let mut renderer = SoftwareTiledRenderer::new(mon.physical_width(), mon.physical_height());
    let workers = effective_max_worker_threads(max_worker_override, hw_rec.max_worker_threads);
    if workers > 0 {
        renderer.set_max_threads(workers);
    }
    let _ = renderer.render_incremental(&mut snap_engine);
    let (w, h) = renderer.dimensions();
    let png = renderer
        .export_png_bytes()
        .map_err(|e| format!("snapshot PNG encode failed: {e}"))?;
    let out_path = unique_temp_path(prefix, "png");
    write_private_new_file(&out_path, &png)
        .map_err(|e| format!("snapshot PNG write failed: {e}"))?;
    Ok((w, h, png.len(), out_path))
}

#[cfg(any(target_os = "windows", test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RemoteOverlayExecAction {
    ClearBoard,
    ExportPdf,
    SaveSnapshotPng,
    ScreenshotClipboard,
    ToggleCameraBubble,
    ToggleFreezeZoom,
    ToggleLoupe,
    ToggleOverlay,
}

#[cfg(any(target_os = "windows", test))]
fn remote_overlay_exec_action(cmd: &RemoteCommand) -> Option<RemoteOverlayExecAction> {
    match cmd {
        RemoteCommand::ClearBoard => Some(RemoteOverlayExecAction::ClearBoard),
        RemoteCommand::ExportPdf => Some(RemoteOverlayExecAction::ExportPdf),
        RemoteCommand::SaveSnapshotPng => Some(RemoteOverlayExecAction::SaveSnapshotPng),
        RemoteCommand::ScreenshotClipboard => Some(RemoteOverlayExecAction::ScreenshotClipboard),
        RemoteCommand::ToggleCameraBubble => Some(RemoteOverlayExecAction::ToggleCameraBubble),
        RemoteCommand::ToggleFreezeZoom => Some(RemoteOverlayExecAction::ToggleFreezeZoom),
        RemoteCommand::ToggleLoupe => Some(RemoteOverlayExecAction::ToggleLoupe),
        RemoteCommand::ToggleOverlay => Some(RemoteOverlayExecAction::ToggleOverlay),
        _ => None,
    }
}

#[cfg(any(target_os = "windows", test))]
fn remote_overlay_dispatch_message(action: RemoteOverlayExecAction) -> &'static str {
    match action {
        RemoteOverlayExecAction::ClearBoard => "cleared",
        RemoteOverlayExecAction::ExportPdf => "PDF export dispatched",
        RemoteOverlayExecAction::SaveSnapshotPng => "snapshot PNG dispatched",
        RemoteOverlayExecAction::ScreenshotClipboard => "screenshot copied to clipboard",
        RemoteOverlayExecAction::ToggleCameraBubble => "camera_bubble toggled",
        RemoteOverlayExecAction::ToggleFreezeZoom => "freeze+zoom toggled",
        RemoteOverlayExecAction::ToggleLoupe => "loupe toggled",
        RemoteOverlayExecAction::ToggleOverlay => "overlay toggled",
    }
}

#[cfg(all(target_os = "windows", not(test)))]
fn overlay_exec_action_code(action: RemoteOverlayExecAction) -> usize {
    use capink_platform::windows::{
        EXEC_ACTION_CLEAR_BOARD, EXEC_ACTION_EXPORT_PDF, EXEC_ACTION_SAVE_PNG,
        EXEC_ACTION_SCREENSHOT, EXEC_ACTION_TOGGLE_CAMERA, EXEC_ACTION_TOGGLE_FREEZE_ZOOM,
        EXEC_ACTION_TOGGLE_LOUPE, EXEC_ACTION_TOGGLE_OVERLAY,
    };
    match action {
        RemoteOverlayExecAction::ClearBoard => EXEC_ACTION_CLEAR_BOARD,
        RemoteOverlayExecAction::ExportPdf => EXEC_ACTION_EXPORT_PDF,
        RemoteOverlayExecAction::SaveSnapshotPng => EXEC_ACTION_SAVE_PNG,
        RemoteOverlayExecAction::ScreenshotClipboard => EXEC_ACTION_SCREENSHOT,
        RemoteOverlayExecAction::ToggleCameraBubble => EXEC_ACTION_TOGGLE_CAMERA,
        RemoteOverlayExecAction::ToggleFreezeZoom => EXEC_ACTION_TOGGLE_FREEZE_ZOOM,
        RemoteOverlayExecAction::ToggleLoupe => EXEC_ACTION_TOGGLE_LOUPE,
        RemoteOverlayExecAction::ToggleOverlay => EXEC_ACTION_TOGGLE_OVERLAY,
    }
}

/// On Windows, hands overlay-aware commands to the live Win32 overlay UI thread so it performs
/// stealth capture, async export and `auto_save_sessions` handling. Returns `None` when there is
/// no active overlay (or outside Windows), letting the headless fallback run.
fn try_dispatch_remote_overlay(cmd: &RemoteCommand) -> Option<&'static str> {
    #[cfg(all(target_os = "windows", not(test)))]
    {
        let action = remote_overlay_exec_action(cmd)?;
        if capink_platform::windows::notify_overlay_exec_action(overlay_exec_action_code(action)) {
            return Some(remote_overlay_dispatch_message(action));
        }
    }
    #[cfg(not(all(target_os = "windows", not(test))))]
    let _ = cmd;
    None
}

fn apply_remote_command(
    engine: &Arc<Mutex<CapInkEngine>>,
    cmd: RemoteCommand,
) -> Result<String, String> {
    if let Some(msg) = try_dispatch_remote_overlay(&cmd) {
        return Ok(msg.to_owned());
    }
    if matches!(cmd, RemoteCommand::ScreenshotClipboard) {
        #[cfg(target_os = "windows")]
        {
            let mon = engine.lock().doc.monitor;
            capink_platform::windows::capture::capture_screen_region(
                mon.phys_x,
                mon.phys_y,
                mon.physical_width(),
                mon.physical_height(),
            )
            .and_then(|snap| {
                #[cfg(test)]
                {
                    capink_platform::windows::capture::validate_clipboard_image(
                        snap.width,
                        snap.height,
                        &snap.rgba,
                    )?;
                    Ok(format!(
                        "copied {}x{} screenshot to clipboard",
                        snap.width, snap.height
                    ))
                }
                #[cfg(not(test))]
                {
                    capink_platform::windows::capture::copy_rgba_to_clipboard(
                        snap.width,
                        snap.height,
                        &snap.rgba,
                    )
                    .map(|()| {
                        format!(
                            "copied {}x{} screenshot to clipboard",
                            snap.width, snap.height
                        )
                    })
                }
            })
            .map_err(|e| format!("clipboard copy failed: {e}"))
        }
        #[cfg(not(target_os = "windows"))]
        {
            render_headless_snapshot_png(engine, "capink-screenshot").map(|(w, h, bytes, path)| {
                format!(
                    "rendered {w}x{h} screenshot ({bytes} PNG bytes) to {}",
                    path.display()
                )
            })
        }
    } else if matches!(cmd, RemoteCommand::SaveSnapshotPng) {
        #[cfg(target_os = "windows")]
        {
            let mon = engine.lock().doc.monitor;
            if let Ok(snap) = capink_platform::windows::capture::capture_screen_region(
                mon.phys_x,
                mon.phys_y,
                mon.physical_width(),
                mon.physical_height(),
            ) {
                let png = capink_render::encode_rgba_png(snap.width, snap.height, &snap.rgba)
                    .map_err(|e| format!("snapshot PNG encode failed: {e}"))?;
                let out_path = unique_temp_path("capink-snapshot", "png");
                write_private_new_file(&out_path, &png)
                    .map(|()| {
                        format!(
                            "saved {}x{} snapshot ({} PNG bytes) to {}",
                            snap.width,
                            snap.height,
                            png.len(),
                            out_path.display()
                        )
                    })
                    .map_err(|e| format!("snapshot PNG write failed: {e}"))
            } else {
                render_headless_snapshot_png(engine, "capink-snapshot").map(
                    |(w, h, bytes, path)| {
                        format!(
                            "saved {w}x{h} snapshot ({bytes} PNG bytes) to {}",
                            path.display()
                        )
                    },
                )
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            render_headless_snapshot_png(engine, "capink-snapshot").map(|(w, h, bytes, path)| {
                format!(
                    "saved {w}x{h} snapshot ({bytes} PNG bytes) to {}",
                    path.display()
                )
            })
        }
    } else if matches!(cmd, RemoteCommand::ExportPdf) {
        let (pages, w, h) = {
            let eng = engine.lock();
            (
                eng.export_deck_pages(),
                eng.doc.monitor.width as f32,
                eng.doc.monitor.height as f32,
            )
        };
        let pdf_bytes = export_deck_to_pdf(&pages, w, h);
        let out_path = remote_export_temp_path(&std::env::temp_dir());
        write_private_new_file(&out_path, &pdf_bytes)
            .map(|()| {
                format!(
                    "exported {} bytes to {}",
                    pdf_bytes.len(),
                    out_path.display()
                )
            })
            .map_err(|e| format!("PDF export failed: {e}"))
    } else {
        #[cfg(target_os = "windows")]
        let persists = matches!(
            &cmd,
            RemoteCommand::ToggleFadingInk
                | RemoteCommand::ToggleShapeFilled
                | RemoteCommand::CycleStrokeStyle
                | RemoteCommand::SetTextFont { .. }
                | RemoteCommand::CycleTextFont
                | RemoteCommand::ToggleTextBackdrop
                | RemoteCommand::ToggleRainbowInk
                | RemoteCommand::ToggleCursorHighlight
                | RemoteCommand::CycleCameraShape
                | RemoteCommand::ToggleCameraMirror
                | RemoteCommand::SetCameraZoom { .. }
                | RemoteCommand::CycleCameraFilter
                | RemoteCommand::SetCameraFilter { .. }
                | RemoteCommand::CycleCameraRingLight
                | RemoteCommand::ToggleCursorHaloStyle
                | RemoteCommand::ToggleCursorHaloShape
                | RemoteCommand::ToggleKeyCastHud
                | RemoteCommand::CycleKeyCastStyle
                | RemoteCommand::SetKeyCastStyle { .. }
                | RemoteCommand::IncreaseWidth
                | RemoteCommand::DecreaseWidth
                | RemoteCommand::SetWidth { .. }
        );
        let mut eng = engine.lock();
        let res = match cmd {
            RemoteCommand::ClearBoard => {
                eng.clear();
                Ok("cleared".to_owned())
            }
            RemoteCommand::Undo => {
                let changed = eng.undo();
                Ok(if changed { "undone" } else { "nothing to undo" }.to_owned())
            }
            RemoteCommand::Redo => {
                let changed = eng.redo();
                Ok(if changed { "redone" } else { "nothing to redo" }.to_owned())
            }
            RemoteCommand::NextPage => {
                let switched = eng.next_page();
                Ok(if switched {
                    format!("page {}", eng.active_page_index() + 1)
                } else {
                    "already on last page".to_owned()
                })
            }
            RemoteCommand::PrevPage => {
                let switched = eng.prev_page();
                Ok(if switched {
                    format!("page {}", eng.active_page_index() + 1)
                } else {
                    "already on first page".to_owned()
                })
            }
            RemoteCommand::ToggleOverlay => {
                eng.overlay_visible = !eng.overlay_visible;
                eng.mark_all_dirty();
                Ok(format!("overlay_visible={}", eng.overlay_visible))
            }
            RemoteCommand::ToggleClickThrough => {
                let next = !eng.click_through;
                eng.set_click_through(next);
                Ok(format!("click_through={}", eng.click_through))
            }
            RemoteCommand::ToggleToolbarCapture => {
                eng.toolbar_excluded_from_capture = !eng.toolbar_excluded_from_capture;
                Ok(format!(
                    "toolbar_excluded_from_capture={}",
                    eng.toolbar_excluded_from_capture
                ))
            }
            RemoteCommand::ToggleWhiteboard => {
                let next = if eng.doc.mode == BoardMode::Whiteboard {
                    BoardMode::Transparent
                } else {
                    BoardMode::Whiteboard
                };
                eng.set_board_mode(next);
                Ok(format!("board_mode={next:?}"))
            }
            RemoteCommand::ToggleBlackboard => {
                let next = if eng.doc.mode == BoardMode::Blackboard {
                    BoardMode::Transparent
                } else {
                    BoardMode::Blackboard
                };
                eng.set_board_mode(next);
                Ok(format!("board_mode={next:?}"))
            }
            RemoteCommand::ToggleFreezeZoom => {
                let next = if eng.zoom_scale > 1.05 { 1.0 } else { 2.0 };
                eng.set_zoom(next, (0.5, 0.5));
                Ok(format!("zoom_scale={:.2}", eng.zoom_scale))
            }
            RemoteCommand::ToggleFadingInk => {
                eng.fading_ink_enabled = !eng.fading_ink_enabled;
                Ok(format!("fading_ink_enabled={}", eng.fading_ink_enabled))
            }
            RemoteCommand::ToggleShapeFilled => {
                eng.shape_filled = !eng.shape_filled;
                Ok(format!("shape_filled={}", eng.shape_filled))
            }
            RemoteCommand::CycleStrokeStyle => {
                eng.stroke_style = match eng.stroke_style {
                    capink_core::StrokeStyleKind::Solid => capink_core::StrokeStyleKind::Dashed,
                    capink_core::StrokeStyleKind::Dashed => capink_core::StrokeStyleKind::Dotted,
                    capink_core::StrokeStyleKind::Dotted => capink_core::StrokeStyleKind::Solid,
                };
                Ok(format!("stroke_style={:?}", eng.stroke_style))
            }
            RemoteCommand::SetTextFont { font_family } => {
                eng.set_text_font_family(&font_family);
                Ok(format!("text_font={}", eng.text_font_family()))
            }
            RemoteCommand::CycleTextFont => {
                let next = eng.cycle_text_font();
                Ok(format!("text_font={next}"))
            }
            RemoteCommand::ToggleTextBackdrop => {
                let on = eng.toggle_text_background_pill();
                Ok(format!("text_backdrop={on}"))
            }
            RemoteCommand::ToggleTimer => {
                eng.toggle_timer_now();
                Ok(format!("timer_visible={}", eng.timer.visible))
            }
            RemoteCommand::AdjustTimerSecs(delta) => {
                eng.timer_adjust_secs(delta);
                Ok(format!("timer_secs={}", eng.timer.duration_secs))
            }
            RemoteCommand::ResetTimer => {
                eng.timer_reset();
                Ok(format!("timer_secs={}", eng.timer.duration_secs))
            }
            RemoteCommand::ToggleLoupe => {
                eng.toggle_loupe();
                Ok(format!("loupe_enabled={}", eng.loupe_enabled()))
            }
            RemoteCommand::ToggleRainbowInk => {
                eng.toggle_rainbow_ink();
                Ok(format!("rainbow_ink={}", eng.rainbow_ink))
            }
            RemoteCommand::ToggleCursorHighlight => {
                let on = eng.toggle_cursor_highlight();
                Ok(format!("cursor_highlight={on}"))
            }
            RemoteCommand::ToggleCameraBubble => {
                let on = eng.toggle_camera_bubble();
                Ok(format!("camera_bubble={on}"))
            }
            RemoteCommand::CycleCameraShape => {
                let shape = eng.cycle_camera_shape();
                Ok(format!("camera_shape={shape:?}"))
            }
            RemoteCommand::ToggleCameraMirror => {
                let mirror = eng.toggle_camera_mirror();
                Ok(format!("camera_mirror={mirror}"))
            }
            RemoteCommand::SetCameraZoom { zoom } => {
                if !zoom.is_finite() {
                    return Err("zoom must be finite".to_owned());
                }
                let next = eng.set_camera_zoom(zoom);
                Ok(format!("camera_zoom={next:.2}"))
            }
            RemoteCommand::CycleCameraFilter => {
                let filter = eng.cycle_camera_filter();
                Ok(format!("camera_filter={filter:?}"))
            }
            RemoteCommand::SetCameraFilter { filter } => {
                eng.set_camera_filter(filter);
                Ok(format!("camera_filter={filter:?}"))
            }
            RemoteCommand::CycleCameraRingLight => {
                let rl = eng.cycle_camera_ring_light();
                Ok(format!("camera_ring_light={rl:?}"))
            }
            RemoteCommand::ToggleCursorHaloStyle => {
                let dashed = eng.toggle_cursor_halo_dashed();
                Ok(format!("cursor_halo_dashed={dashed}"))
            }
            RemoteCommand::ToggleCursorHaloShape => {
                let shape = eng.toggle_cursor_halo_shape();
                Ok(format!("cursor_halo_shape={shape:?}"))
            }
            RemoteCommand::ToggleKeyCastHud => {
                let on = eng.toggle_keycast_hud();
                Ok(format!("keycast_hud={on}"))
            }
            RemoteCommand::CycleKeyCastStyle => {
                let style = eng.cycle_keycast_style();
                if eng.keycast_config.enabled {
                    eng.push_keycap(
                        "Ctrl+Shift+Alt+K",
                        style.canonical_name(),
                        current_monotonic_us(),
                    );
                }
                Ok(format!("keycast_style={style:?}"))
            }
            RemoteCommand::SetKeyCastStyle { style } => {
                eng.set_keycast_style(style);
                if eng.keycast_config.enabled {
                    eng.push_keycap(
                        "Ctrl+Shift+Alt+K",
                        style.canonical_name(),
                        current_monotonic_us(),
                    );
                }
                Ok(format!("keycast_style={style:?}"))
            }
            RemoteCommand::ShowKeyCap { keys, label } => {
                if keys.trim().is_empty() || keys.len() > 64 {
                    return Err("keys must be non-empty and <= 64 bytes".to_owned());
                }
                eng.push_keycap(
                    &keys,
                    label.as_deref().unwrap_or(""),
                    current_monotonic_us(),
                );
                Ok("keycap shown".to_owned())
            }
            RemoteCommand::ScreenshotClipboard
            | RemoteCommand::SaveSnapshotPng
            | RemoteCommand::ExportPdf => unreachable!(),
            RemoteCommand::SetTool(t) => {
                // Goes through the engine helper so an open text session is committed first.
                eng.set_active_tool(t);
                Ok(format!("tool={t:?}"))
            }
            RemoteCommand::SetColor(c) => {
                eng.active_color = c;
                Ok(format!("color={}", c.to_hex()))
            }
            RemoteCommand::IncreaseWidth => {
                adjust_active_tool_width(&mut eng, 1.0);
                Ok(format!("width={:.1}", eng.active_tool_width_dip()))
            }
            RemoteCommand::DecreaseWidth => {
                adjust_active_tool_width(&mut eng, -1.0);
                Ok(format!("width={:.1}", eng.active_tool_width_dip()))
            }
            RemoteCommand::SetWidth { width_dip } => {
                if !width_dip.is_finite() || !(0.5..=128.0).contains(&width_dip) {
                    return Err("width_dip must be finite and within 0.5..=128.0".to_owned());
                }
                let tool = eng.active_tool;
                eng.apply_explicit_tool_width_dip(tool, width_dip);
                Ok(format!("width={:.1}", eng.active_tool_width_dip()))
            }
            RemoteCommand::Ping => Ok("pong".to_owned()),
        };
        drop(eng);
        #[cfg(target_os = "windows")]
        if res.is_ok() {
            if persists {
                capink_platform::windows::overlay::notify_overlay_wakeup_persist();
            } else {
                capink_platform::windows::overlay::notify_overlay_wakeup();
            }
        }
        res
    }
}

fn init_interactive_session(
    config_path: &Path,
    app_config: &AppConfig,
) -> Result<InteractiveSessionInit> {
    let logger = init_rolling_logger(capink_log_dir(config_path), fallback_log_dir);

    if !config_path.exists()
        && let Err(err) = app_config.save_atomic(config_path)
    {
        eprintln!(
            "[capink] Could not persist initial config to {}: {err}",
            config_path.display()
        );
        log_line(
            logger.as_ref(),
            LogLevel::Warn,
            &format!(
                "Could not persist initial config to {}: {err}",
                config_path.display()
            ),
        );
    }

    #[cfg(target_os = "windows")]
    let mon = {
        let _ = capink_platform::windows::monitors::enable_per_monitor_dpi_v2();
        let mons = capink_platform::windows::monitors::enumerate_monitors();
        mons.first()
            .copied()
            .unwrap_or(MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0)?)
    };
    #[cfg(not(target_os = "windows"))]
    let mon = {
        let caps = probe_platform_capabilities();
        caps.monitors.first().copied().unwrap_or(MonitorRect::new(
            MonitorId(1),
            0,
            0,
            1920,
            1080,
            1.0,
        )?)
    };

    log_line(
        logger.as_ref(),
        LogLevel::Info,
        &format!(
            "CapInk {} starting (monitor={}x{}@{:.2}x, config={})",
            env!("CARGO_PKG_VERSION"),
            mon.width,
            mon.height,
            mon.dpi_scale,
            config_path.display()
        ),
    );

    let mut engine_val = CapInkEngine::new(mon, EngineConfig::default());
    engine_val.apply_app_config(app_config);
    engine_val.set_board_mode(app_config.canvas.default_board_mode);
    let engine = Arc::new(Mutex::new(engine_val));

    if let Err(err) = app_config.hotkeys.resolve_profile() {
        eprintln!("[capink] Invalid hotkey override in config; using layout defaults: {err}");
        log_line(
            logger.as_ref(),
            LogLevel::Warn,
            &format!("Invalid hotkey override in config; using layout defaults: {err}"),
        );
        let fallback = HotkeyProfile::default_for(app_config.hotkeys.layout);
        let _ = fallback.bindings.get(&Action::ToggleOverlay);
    }

    let bound_addrs =
        spawn_control_listeners(Arc::clone(&engine), &app_config.network, logger.as_ref());

    Ok((engine, logger, bound_addrs))
}

/// Takes an exclusive advisory lock on `<config dir>/capink.lock` (same contract as the Windows
/// mutex guard): `Ok(Some(file))` keeps the lock while alive, `Ok(None)` means another instance holds it.
#[cfg(not(target_os = "windows"))]
fn acquire_single_instance_lock(config_path: &Path) -> Result<Option<std::fs::File>> {
    let dir = config_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(std::env::temp_dir);
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("cannot create config directory '{}'", dir.display()))?;
    let lock_path = dir.join("capink.lock");
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.mode(0o600);
    }
    let file = opts
        .open(&lock_path)
        .with_context(|| format!("cannot open lock file '{}'", lock_path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(err)) => Err(err).with_context(|| {
            format!(
                "cannot lock '{}' for single-instance guard",
                lock_path.display()
            )
        }),
    }
}

fn run_interactive_app(config_path: &Path, app_config: &AppConfig) -> Result<()> {
    #[cfg(target_os = "windows")]
    let _instance_guard = match capink_platform::windows::acquire_single_instance_guard()? {
        Some(g) => g,
        None => {
            eprintln!("[capink] Another CapInk instance is already running.");
            return Ok(());
        }
    };
    // Fail open: a lock that cannot be created (read-only config dir, filesystem without
    // `flock`) must not stop the app from starting; only a lock held by a live instance does.
    #[cfg(not(target_os = "windows"))]
    let _instance_guard = match acquire_single_instance_lock(config_path) {
        Ok(Some(g)) => Some(g),
        Ok(None) => {
            eprintln!("[capink] Another CapInk instance is already running.");
            return Ok(());
        }
        Err(err) => {
            eprintln!(
                "[capink] single-instance lock unavailable ({err:#}); continuing without it."
            );
            None
        }
    };

    let (engine, logger, _bound_addrs) = init_interactive_session(config_path, app_config)?;

    #[cfg(target_os = "windows")]
    {
        let res = capink_platform::windows::overlay::run_overlay_event_loop_with_config_path(
            engine,
            app_config,
            Some(config_path.to_path_buf()),
        );
        match &res {
            Ok(()) => log_line(logger.as_ref(), LogLevel::Info, "CapInk exited cleanly"),
            Err(err) => log_line(
                logger.as_ref(),
                LogLevel::Error,
                &format!("CapInk overlay event loop exited with error: {err}"),
            ),
        }
        res?;
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        // Keep the engine Arc alive for the background OSC/TCP listeners on headless Unix/macOS hosts.
        let _ = &engine;
        let caps = probe_platform_capabilities();
        let osc_status = if app_config.network.osc_enabled {
            format!(
                "{}:{}",
                app_config.network.osc_bind_addr, app_config.network.osc_port
            )
        } else {
            "disabled".to_owned()
        };
        let tcp_status = if app_config.network.tcp_enabled {
            format!(
                "{}:{}",
                app_config.network.tcp_bind_addr, app_config.network.tcp_port
            )
        } else {
            "disabled".to_owned()
        };
        log_line(
            logger.as_ref(),
            LogLevel::Info,
            &format!("Headless/control bridge ready (OSC={osc_status}, TCP={tcp_status})"),
        );
        println!(
            "CapInk headless/control bridge running on {} ({}).\n  Config: {}\n  Listeners: OSC={osc_status}, TCP={tcp_status}\n  Hint: run `capink --smoke --bench` or `capink --check-env` for diagnostics. Press Ctrl+C to exit.",
            caps.os,
            caps.session_type,
            config_path.display()
        );
        loop {
            std::thread::park();
        }
    }
}

#[inline]
fn current_monotonic_us() -> u64 {
    #[cfg(target_os = "windows")]
    {
        capink_platform::windows::qpc_now_us()
    }
    #[cfg(not(target_os = "windows"))]
    {
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START
            .get_or_init(std::time::Instant::now)
            .elapsed()
            .as_micros() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead as _, BufReader as StdBufReader};

    fn test_engine() -> Arc<Mutex<CapInkEngine>> {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        Arc::new(Mutex::new(CapInkEngine::new(mon, EngineConfig::default())))
    }

    #[test]
    fn remote_overlay_dispatch_maps_overlay_aware_commands() {
        let cases = [
            (
                RemoteCommand::ClearBoard,
                RemoteOverlayExecAction::ClearBoard,
                "cleared",
            ),
            (
                RemoteCommand::ExportPdf,
                RemoteOverlayExecAction::ExportPdf,
                "PDF export dispatched",
            ),
            (
                RemoteCommand::SaveSnapshotPng,
                RemoteOverlayExecAction::SaveSnapshotPng,
                "snapshot PNG dispatched",
            ),
            (
                RemoteCommand::ScreenshotClipboard,
                RemoteOverlayExecAction::ScreenshotClipboard,
                "screenshot copied to clipboard",
            ),
            (
                RemoteCommand::ToggleCameraBubble,
                RemoteOverlayExecAction::ToggleCameraBubble,
                "camera_bubble toggled",
            ),
            (
                RemoteCommand::ToggleFreezeZoom,
                RemoteOverlayExecAction::ToggleFreezeZoom,
                "freeze+zoom toggled",
            ),
            (
                RemoteCommand::ToggleLoupe,
                RemoteOverlayExecAction::ToggleLoupe,
                "loupe toggled",
            ),
            (
                RemoteCommand::ToggleOverlay,
                RemoteOverlayExecAction::ToggleOverlay,
                "overlay toggled",
            ),
        ];
        for (cmd, expected_action, expected_message) in cases {
            assert_eq!(
                remote_overlay_exec_action(&cmd),
                Some(expected_action),
                "unexpected overlay action for {cmd:?}"
            );
            assert_eq!(
                remote_overlay_dispatch_message(expected_action),
                expected_message
            );
        }
        for cmd in [
            RemoteCommand::Ping,
            RemoteCommand::Undo,
            RemoteCommand::Redo,
            RemoteCommand::NextPage,
            RemoteCommand::ToggleClickThrough,
            RemoteCommand::SetColor(ColorRgba::BLUE_ACCENT),
        ] {
            assert_eq!(remote_overlay_exec_action(&cmd), None);
        }
        // Test builds without a real Win32 overlay always fall back to the headless path.
        assert_eq!(try_dispatch_remote_overlay(&RemoteCommand::ExportPdf), None);
    }

    #[test]
    fn remote_export_temp_path_matches_tmpsweep_convention() {
        let dir = std::env::temp_dir().join(format!(
            "capink-remote-export-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let first = remote_export_temp_path(&dir);
        let second = remote_export_temp_path(&dir);
        assert_ne!(first, second);
        for path in [&first, &second] {
            assert_eq!(path.parent(), Some(dir.as_path()));
            let name = path.file_name().and_then(|n| n.to_str()).unwrap();
            assert!(
                capink_core::tmpsweep::is_export_tmp_name(name),
                "remote ExportPdf temp file {name} is not covered by tmpsweep"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn smoke_and_bench_suite_passes_all_anti_false_positive_checks() {
        let report = run_smoke_and_bench(true, true).unwrap();
        for (name, ok, detail) in &report.checks {
            assert!(ok, "smoke check {name} failed: {detail}");
        }
        assert!(report.passed);
        assert!(
            report.bench_p95_us
                < if cfg!(debug_assertions) {
                    64_000
                } else {
                    16_000
                }
        );
        assert!(report.bench_segments_per_sec > 0);
    }

    #[test]
    fn remote_commands_toggle_boards_pages_fading_and_export() {
        let eng = test_engine();

        // ToggleWhiteboard toggles on then back to Transparent
        assert!(apply_remote_command(&eng, RemoteCommand::ToggleWhiteboard).is_ok());
        assert_eq!(eng.lock().doc.mode, BoardMode::Whiteboard);
        assert!(apply_remote_command(&eng, RemoteCommand::ToggleWhiteboard).is_ok());
        assert_eq!(eng.lock().doc.mode, BoardMode::Transparent);

        // ToggleBlackboard toggles on then back to Transparent
        assert!(apply_remote_command(&eng, RemoteCommand::ToggleBlackboard).is_ok());
        assert_eq!(eng.lock().doc.mode, BoardMode::Blackboard);
        assert!(apply_remote_command(&eng, RemoteCommand::ToggleBlackboard).is_ok());
        assert_eq!(eng.lock().doc.mode, BoardMode::Transparent);

        // ToggleFadingInk flips flag
        assert!(!eng.lock().fading_ink_enabled);
        assert!(apply_remote_command(&eng, RemoteCommand::ToggleFadingInk).is_ok());
        assert!(eng.lock().fading_ink_enabled);

        // NextPage / PrevPage across multi-page deck
        let _ = eng.lock().add_page();
        eng.lock().switch_page(0);
        assert!(apply_remote_command(&eng, RemoteCommand::NextPage).is_ok());
        assert_eq!(eng.lock().active_page_index(), 1);
        assert!(apply_remote_command(&eng, RemoteCommand::PrevPage).is_ok());
        assert_eq!(eng.lock().active_page_index(), 0);

        // ExportPdf writes valid PDF bytes
        let pdf_msg = apply_remote_command(&eng, RemoteCommand::ExportPdf).unwrap();
        assert!(pdf_msg.contains("exported "));
        let Some(path_str) = pdf_msg.split(" to ").nth(1) else {
            panic!("missing exported PDF path in message: {pdf_msg}");
        };
        let exported_name = std::path::Path::new(path_str)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap();
        assert!(
            capink_core::tmpsweep::is_export_tmp_name(exported_name),
            "remote ExportPdf fallback temp {exported_name} must be tmpsweep-owned"
        );
        let exported = std::fs::read(path_str).unwrap();
        assert!(exported.starts_with(b"%PDF-1.4"));
        let _ = std::fs::remove_file(path_str);
    }

    #[test]
    fn tcp_handler_enforces_size_cap_auth_and_structured_errors() {
        let eng = test_engine();
        let net_cfg = NetworkControlConfig {
            tcp_enabled: true,
            require_auth: true,
            auth_token: "super-secret-token".to_owned(),
            ..Default::default()
        };

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let send_raw = |payload: &[u8]| -> ControlResponse {
            let eng_c = Arc::clone(&eng);
            let cfg_c = net_cfg.clone();
            let client_addr = addr;
            let payload_owned = payload.to_vec();
            let handle = std::thread::spawn(move || {
                let mut cli = TcpStream::connect(client_addr).unwrap();
                match cli.write_all(&payload_owned) {
                    Ok(()) => {
                        let _ = cli.flush();
                    }
                    Err(err)
                        if matches!(
                            err.kind(),
                            std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe
                        ) => {}
                    Err(err) => panic!("unexpected TCP write error: {err}"),
                }
                let _ = cli.shutdown(std::net::Shutdown::Write);
                let mut reader = StdBufReader::new(cli);
                let mut resp_line = String::new();
                reader.read_line(&mut resp_line).unwrap();
                serde_json::from_str::<ControlResponse>(&resp_line).unwrap()
            });
            let (srv, _) = listener.accept().unwrap();
            handle_tcp_connection(srv, &eng_c, &cfg_c);
            handle.join().unwrap()
        };

        // 1. Oversized (> 8192 bytes without newline) rejected cleanly
        let huge = vec![b'x'; 9000];
        let resp_huge = send_raw(&huge);
        assert!(!resp_huge.ok);
        assert!(resp_huge.message.contains("8192"));

        // 2. Malformed JSON returns structured error
        let resp_bad = send_raw(b"{not-valid-json\n");
        assert!(!resp_bad.ok);
        assert!(resp_bad.message.contains("malformed"));

        // 3. Missing / wrong auth_token rejected
        let resp_no_auth = send_raw(
            br#"{"id":1,"command":"ToggleWhiteboard"}
"#,
        );
        assert!(!resp_no_auth.ok);
        assert_eq!(resp_no_auth.id, 1);
        assert_eq!(resp_no_auth.message, "unauthorized");
        assert_eq!(eng.lock().doc.mode, BoardMode::Transparent);

        let resp_bad_auth = send_raw(
            br#"{"id":2,"command":"ToggleWhiteboard","auth_token":"wrong"}
"#,
        );
        assert!(!resp_bad_auth.ok);
        assert_eq!(resp_bad_auth.id, 2);

        // 4. Valid auth_token succeeds and updates engine state
        let resp_ok = send_raw(
            br#"{"id":3,"command":"ToggleWhiteboard","auth_token":"super-secret-token"}
"#,
        );
        assert!(resp_ok.ok);
        assert_eq!(resp_ok.id, 3);
        assert_eq!(eng.lock().doc.mode, BoardMode::Whiteboard);
    }

    #[test]
    fn config_cli_load_save_and_apply_roundtrip() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let cfg_path = std::env::temp_dir()
            .join(format!("capink_desktop_cfg_{unique}"))
            .join("config.json");

        let mut cfg = AppConfig::default();
        cfg.tools.base_pen_width_dip = 7.5;
        cfg.canvas.default_board_mode = BoardMode::Blackboard;
        cfg.canvas.fading_ink.enabled = true;
        cfg.save_atomic(&cfg_path).unwrap();

        let loaded = AppConfig::load_or_default(&cfg_path);
        assert_eq!(loaded, cfg);

        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1920, 1080, 1.0).unwrap();
        let mut engine = CapInkEngine::new(mon, EngineConfig::default());
        engine.apply_app_config(&loaded);
        engine.set_board_mode(loaded.canvas.default_board_mode);
        assert_eq!(engine.doc.mode, BoardMode::Blackboard);
        assert!(engine.fading_ink_enabled);
        assert_eq!(engine.config.base_pen_width_dip, 7.5);

        let _ = std::fs::remove_dir_all(cfg_path.parent().unwrap());
    }

    #[test]
    fn diag_zip_failure_line_keeps_cause_after_home_path_redaction() {
        let line = diag_zip_failure_line(
            &"I/O failure: not a directory",
            Path::new(r"C:\Users\alice\Desktop\diag.zip"),
        );
        let scrubbed = capink_diag::scrub_sensitive(&line);
        assert!(
            scrubbed.contains("I/O failure: not a directory"),
            "{scrubbed}"
        );
        assert!(!scrubbed.contains("alice"), "{scrubbed}");
    }

    #[test]
    fn cli_parses_all_flags_and_rejects_unknown() {
        let empty = Cli::try_parse_from(["capink"]).unwrap();
        assert!(!empty.smoke);
        assert!(!empty.bench);
        assert!(!empty.json);
        assert!(!empty.check_env);
        assert!(empty.diag_zip.is_none());
        assert!(empty.config.is_none());

        let full = Cli::try_parse_from([
            "capink",
            "--smoke",
            "--bench",
            "--json",
            "--config",
            "capink.json",
        ])
        .unwrap();
        assert!(full.smoke);
        assert!(full.bench);
        assert!(full.json);
        assert_eq!(full.config, Some(PathBuf::from("capink.json")));
        let env = Cli::try_parse_from(["capink", "--check-env", "--json"]).unwrap();
        assert!(env.check_env && env.json);
        let zip = Cli::try_parse_from(["capink", "--diag-zip", "diag.zip"]).unwrap();
        assert_eq!(zip.diag_zip, Some(PathBuf::from("diag.zip")));

        assert!(Cli::try_parse_from(["capink", "--unknown-flag"]).is_err());
        assert!(Cli::try_parse_from(["capink", "--diag-zip"]).is_err());
    }

    #[test]
    fn cli_rejects_contradictory_modes_instead_of_picking_one_silently() {
        for args in [
            vec!["capink", "--smoke", "--activate", "tok"],
            vec!["capink", "--check-env", "--activate", "tok"],
            vec!["capink", "--bench", "--check-env"],
            vec!["capink", "--check-env", "--account-status"],
            vec!["capink", "--diag-zip", "a.zip", "--account-status"],
            vec!["capink", "--artifact", "a.bin"],
        ] {
            let err = Cli::try_parse_from(args.clone()).expect_err(&format!("{args:?}"));
            assert!(
                matches!(
                    err.kind(),
                    clap::error::ErrorKind::ArgumentConflict
                        | clap::error::ErrorKind::MissingRequiredArgument
                ),
                "{args:?}: {err}"
            );
        }
        assert!(Cli::try_parse_from(["capink", "--smoke", "--bench", "--json"]).is_ok());
        assert!(
            Cli::try_parse_from([
                "capink",
                "--verify-update-manifest",
                "m.json",
                "--artifact",
                "a.bin"
            ])
            .is_ok()
        );
    }

    #[test]
    fn cli_parse_errors_name_the_argument_and_suggest_the_closest_flag() {
        let err = Cli::try_parse_from(["capink", "--activte", "x"]).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("--activte"), "{msg}");
        assert!(msg.contains("--activate"), "no suggestion in: {msg}");
    }

    #[test]
    fn json_help_lists_every_json_capable_mode() {
        let help = <Cli as clap::CommandFactory>::command()
            .render_long_help()
            .to_string();
        for mode in ["--activate", "--account-status", "--verify-update-manifest"] {
            let line = help.split("--json").nth(1).unwrap_or("");
            assert!(line.contains(mode), "--json help omits {mode}: {help}");
        }
    }

    #[test]
    fn verify_manifest_errors_name_the_path_and_reason() {
        let dir = std::env::temp_dir().join(format!("capink_vm_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("nope.json");
        let pk = "00".repeat(32);
        let overrides = UpdateManifestPolicyOverrides::default();
        let err = verify_update_manifest_files(
            &missing,
            None,
            &pk,
            1_760_000_100,
            UpdateChannel::ManualOss,
            &overrides,
        )
        .unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains("nope.json"), "{msg}");
        assert!(msg.contains("cannot open update manifest"), "{msg}");

        let bad = dir.join("bad.json");
        std::fs::write(&bad, "{ not json").unwrap();
        let err = verify_update_manifest_files(
            &bad,
            None,
            &pk,
            1_760_000_100,
            UpdateChannel::ManualOss,
            &overrides,
        )
        .unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains("bad.json"), "{msg}");
        assert!(msg.contains("not a valid CAPINK-UPDATE-V1"), "{msg}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn update_policy_temp_dir(tag: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "capink-update-policy-{tag}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_signed_manifest(
        dir: &Path,
        file_name: &str,
        seed: &[u8; 32],
        version: &str,
        channel: &str,
        platform: &str,
        issued_at_unix: u64,
    ) -> (PathBuf, String) {
        let pk = public_key_from_seed(seed).unwrap();
        let pk_hex = pk.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let mut manifest = SignedUpdateManifest {
            version: version.to_owned(),
            channel: channel.to_owned(),
            platform: platform.to_owned(),
            artifact_name: "capink-pro.zip".to_owned(),
            sha256_hex: "ab".repeat(32),
            download_url: format!("https://capink.pro/releases/v{version}/capink-pro.zip"),
            issued_at_unix,
            signature_b64: String::new(),
        };
        capink_license::sign_manifest(&mut manifest, seed).unwrap();
        let path = dir.join(file_name);
        std::fs::write(&path, serde_json::to_string(&manifest).unwrap()).unwrap();
        (path, pk_hex)
    }

    #[test]
    fn update_policy_defaults_reject_downgrade_wrong_platform_and_channel() {
        let dir = update_policy_temp_dir("defaults");
        let seed = [31u8; 32];
        let issued = 1_760_000_000u64;
        let now = 1_760_000_100u64;
        let current_version = env!("CARGO_PKG_VERSION");
        let host_platform = current_update_platform_tag();
        assert_eq!(
            host_platform,
            format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
        );
        assert_eq!(update_channel_tag(UpdateChannel::ManualOss), "manual-oss");
        assert_eq!(
            update_channel_tag(UpdateChannel::ProAutoUpdate),
            "pro-auto-update"
        );
        let defaults = UpdateManifestPolicyOverrides::default();

        // 4. Matching current version + host platform + configured channel passes.
        let (valid_path, pk_hex) = write_signed_manifest(
            &dir,
            "valid.json",
            &seed,
            current_version,
            "manual-oss",
            &host_platform,
            issued,
        );
        let verified = verify_update_manifest_files(
            &valid_path,
            None,
            &pk_hex,
            now,
            UpdateChannel::ManualOss,
            &defaults,
        )
        .unwrap();
        assert_eq!(verified.version, current_version);

        // A newer version for the same host/channel is also accepted.
        let (newer_path, _) = write_signed_manifest(
            &dir,
            "newer.json",
            &seed,
            "99.0.0",
            "manual-oss",
            &host_platform,
            issued,
        );
        let newer = verify_update_manifest_files(
            &newer_path,
            None,
            &pk_hex,
            now,
            UpdateChannel::ManualOss,
            &defaults,
        )
        .unwrap();
        assert_eq!(newer.version, "99.0.0");

        // Configured Pro channel expects `pro-auto-update` and rejects manual-oss.
        let (pro_path, _) = write_signed_manifest(
            &dir,
            "pro.json",
            &seed,
            current_version,
            "pro-auto-update",
            &host_platform,
            issued,
        );
        verify_update_manifest_files(
            &pro_path,
            None,
            &pk_hex,
            now,
            UpdateChannel::ProAutoUpdate,
            &defaults,
        )
        .unwrap();
        let err = verify_update_manifest_files(
            &pro_path,
            None,
            &pk_hex,
            now,
            UpdateChannel::ManualOss,
            &defaults,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("channel"), "{err}");

        // 1. Older signed manifest with a fresh timestamp is rejected as a downgrade.
        let (downgrade_path, _) = write_signed_manifest(
            &dir,
            "downgrade.json",
            &seed,
            "0.1.0",
            "manual-oss",
            &host_platform,
            issued,
        );
        let err = verify_update_manifest_files(
            &downgrade_path,
            None,
            &pk_hex,
            now,
            UpdateChannel::ManualOss,
            &defaults,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("downgrade"), "{err}");

        // 2. Signed manifest for another OS/architecture is rejected by default.
        let wrong_platform = if host_platform == "windows-x86_64" {
            "linux-x86_64"
        } else {
            "windows-x86_64"
        };
        let (platform_path, _) = write_signed_manifest(
            &dir,
            "platform.json",
            &seed,
            current_version,
            "manual-oss",
            wrong_platform,
            issued,
        );
        let err = verify_update_manifest_files(
            &platform_path,
            None,
            &pk_hex,
            now,
            UpdateChannel::ManualOss,
            &defaults,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("platform"), "{err}");

        // 3. Signed manifest for another channel is rejected by default.
        let (channel_path, _) = write_signed_manifest(
            &dir,
            "channel.json",
            &seed,
            current_version,
            "canary",
            &host_platform,
            issued,
        );
        let err = verify_update_manifest_files(
            &channel_path,
            None,
            &pk_hex,
            now,
            UpdateChannel::ManualOss,
            &defaults,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("channel"), "{err}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_policy_overrides_enable_explicit_offline_cross_audits() {
        let dir = update_policy_temp_dir("overrides");
        let seed = [42u8; 32];
        let issued = 1_760_000_000u64;
        let now = 1_760_000_100u64;
        let (man_path, pk_hex) = write_signed_manifest(
            &dir,
            "cross.json",
            &seed,
            "0.1.0",
            "canary",
            "windows-x86_64",
            issued,
        );
        let configured = UpdateChannel::ManualOss;

        // Without overrides the cross-platform/old-version/other-channel manifest is rejected.
        let err = verify_update_manifest_files(
            &man_path,
            None,
            &pk_hex,
            now,
            configured,
            &UpdateManifestPolicyOverrides::default(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("policy check"), "{err}");

        // Explicit offline audit overrides accept the exact expected values.
        let overrides = UpdateManifestPolicyOverrides {
            min_version: Some("0.1.0"),
            platform: Some("windows-x86_64"),
            channel: Some("canary"),
        };
        let verified =
            verify_update_manifest_files(&man_path, None, &pk_hex, now, configured, &overrides)
                .unwrap();
        assert_eq!(verified.version, "0.1.0");
        assert_eq!(verified.platform, "windows-x86_64");
        assert_eq!(verified.channel, "canary");

        // Overrides keep each check active against the explicitly requested value.
        let higher_min = UpdateManifestPolicyOverrides {
            min_version: Some("0.2.1"),
            ..overrides
        };
        let err =
            verify_update_manifest_files(&man_path, None, &pk_hex, now, configured, &higher_min)
                .unwrap_err()
                .to_string();
        assert!(err.contains("downgrade"), "{err}");

        let other_platform = UpdateManifestPolicyOverrides {
            platform: Some("linux-x86_64"),
            ..overrides
        };
        let err = verify_update_manifest_files(
            &man_path,
            None,
            &pk_hex,
            now,
            configured,
            &other_platform,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("platform"), "{err}");

        let other_channel = UpdateManifestPolicyOverrides {
            channel: Some("beta"),
            ..overrides
        };
        let err =
            verify_update_manifest_files(&man_path, None, &pk_hex, now, configured, &other_channel)
                .unwrap_err()
                .to_string();
        assert!(err.contains("channel"), "{err}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_policy_cli_flags_require_verify_update_manifest_and_override_defaults() {
        let cli = Cli::try_parse_from([
            "capink",
            "--verify-update-manifest",
            "manifest.json",
            "--min-version",
            "0.1.0",
            "--platform",
            "windows-x86_64",
            "--channel",
            "canary",
        ])
        .unwrap();
        assert_eq!(cli.min_version.as_deref(), Some("0.1.0"));
        assert_eq!(cli.platform.as_deref(), Some("windows-x86_64"));
        assert_eq!(cli.channel.as_deref(), Some("canary"));
        for flag in ["--min-version", "--platform", "--channel"] {
            assert!(
                Cli::try_parse_from(["capink", flag, "x"]).is_err(),
                "{flag} must require --verify-update-manifest"
            );
        }
        let help = <Cli as clap::CommandFactory>::command()
            .render_long_help()
            .to_string();
        for flag in ["--min-version", "--platform", "--channel"] {
            assert!(help.contains(flag), "help omits {flag}: {help}");
        }
    }

    #[test]
    fn verify_update_artifact_file_bounds_size_and_preserves_messages() {
        let dir = std::env::temp_dir().join(format!("capink_va_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let art = dir.join("artifact.bin");
        let data = vec![0x5au8; 4096];
        std::fs::write(&art, &data).unwrap();
        let sha_hex = sha2::Sha256::digest(&data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();

        // Exact cap boundary succeeds; one byte less rejects with the legacy message.
        verify_update_artifact_file(&art, &sha_hex, data.len() as u64).unwrap();
        let err = verify_update_artifact_file(&art, &sha_hex, data.len() as u64 - 1)
            .unwrap_err()
            .to_string();
        assert_eq!(err, "artifact exceeds 256 MiB verification cap");

        let mut tampered = data.clone();
        tampered[0] ^= 0xff;
        std::fs::write(&art, &tampered).unwrap();
        let err = verify_update_artifact_file(&art, &sha_hex, u64::MAX)
            .unwrap_err()
            .to_string();
        assert_eq!(err, "artifact SHA-256 verification failed");

        let err = verify_update_artifact_file(&art, "not-hex", u64::MAX)
            .unwrap_err()
            .to_string();
        assert_eq!(
            err,
            "manifest sha256_hex invalid: invalid hex digest: expected 64 hex chars"
        );

        let missing = dir.join("missing.bin");
        let err = verify_update_artifact_file(&missing, &sha_hex, u64::MAX)
            .unwrap_err()
            .to_string();
        assert!(err.contains("cannot open update artifact"), "{err}");
        assert!(err.contains("missing.bin"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn diag_telemetry_collects_real_frame_samples() {
        let mon = MonitorRect::new(MonitorId(1), 0, 0, 1280, 720, 1.0).unwrap();
        let summary = collect_diag_telemetry(mon).summary();
        assert!(summary.sample_count > 0);
        assert!(summary.max_us > 0);
    }

    #[test]
    fn remote_set_tool_commits_an_open_text_session() {
        let eng = test_engine();
        {
            let mut g = eng.lock();
            g.active_tool = ToolKind::TextBlock;
            g.begin_text_edit((0.3, 0.3));
            g.text_insert_char('h');
        }
        apply_remote_command(&eng, RemoteCommand::SetTool(ToolKind::Pen)).unwrap();
        let g = eng.lock();
        assert_eq!(
            g.doc.texts.len(),
            1,
            "text session was dropped, not committed"
        );
        assert_eq!(g.doc.texts[0].markdown, "h");
    }

    /// Serializes the two tests below, which run in the same test process.
    ///
    /// `single_instance_lock_is_released_when_the_holder_process_dies` forks children through
    /// `Command::spawn()`. A forked child inherits open file descriptors until `execve()` (the
    /// close-on-exec flag only takes effect there), so it briefly shares the parent's open file
    /// description of `capink.lock` and keeps the `flock` held even after the parent drops its
    /// handle. Holding this guard in both tests prevents that cross-test fork/exec race.
    #[cfg(not(target_os = "windows"))]
    static SINGLE_INSTANCE_LOCK_TEST_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[cfg(not(target_os = "windows"))]
    fn serialize_single_instance_lock_test() -> std::sync::MutexGuard<'static, ()> {
        SINGLE_INSTANCE_LOCK_TEST_SERIAL
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn single_instance_lock_is_exclusive_until_the_holder_drops() {
        let _serial = serialize_single_instance_lock_test();
        let dir = std::env::temp_dir().join(format!("capink_lock_{}", std::process::id()));
        let cfg = dir.join("config.json");
        let first = acquire_single_instance_lock(&cfg).unwrap();
        assert!(first.is_some(), "first instance must get the lock");
        assert!(
            acquire_single_instance_lock(&cfg).unwrap().is_none(),
            "second instance must be refused while the first lives"
        );
        drop(first);
        assert!(acquire_single_instance_lock(&cfg).unwrap().is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn single_instance_lock_is_released_when_the_holder_process_dies() {
        let _serial = serialize_single_instance_lock_test();
        // flock locks belong to the open file description, so a crashed instance (killed
        // without running destructors) must not leave a stale lock behind.
        let dir = std::env::temp_dir().join(format!("capink_lock_crash_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lock = dir.join("capink.lock");
        let script = format!(
            "exec 9>'{}'; flock -n 9 || exit 3; kill -9 $$",
            lock.display()
        );
        let has_flock = std::process::Command::new("sh")
            .args(["-c", "command -v flock"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        if has_flock {
            let status = std::process::Command::new("sh")
                .args(["-c", &script])
                .status()
                .unwrap();
            use std::os::unix::process::ExitStatusExt as _;
            assert_eq!(
                status.signal(),
                Some(9),
                "holder must take the lock, then die"
            );
        } else {
            // No flock(1) on this host (macOS): hold the lock in a child that is SIGKILLed.
            let mut child = std::process::Command::new("perl")
                .args([
                    "-MFcntl=:flock",
                    "-e",
                    &format!(
                        "open(my $f, '>>', '{}') or die; flock($f, LOCK_EX|LOCK_NB) or exit 3; print \"held\\n\"; $|=1; sleep 60",
                        lock.display()
                    ),
                ])
                .stdout(std::process::Stdio::piped())
                .spawn()
                .unwrap();
            let mut out = child.stdout.take().unwrap();
            let mut buf = [0u8; 5];
            std::io::Read::read_exact(&mut out, &mut buf).unwrap();
            assert_eq!(&buf, b"held\n");
            assert!(
                acquire_single_instance_lock(&dir.join("config.json"))
                    .unwrap()
                    .is_none(),
                "lock must be held while the child lives"
            );
            child.kill().unwrap();
            child.wait().unwrap();
        }
        assert!(
            acquire_single_instance_lock(&dir.join("config.json"))
                .unwrap()
                .is_some(),
            "a killed holder must not leave a stale lock"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_remote_command_covers_all_17_variants_and_boundaries() {
        let eng = test_engine();

        // Ping
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::Ping).unwrap(),
            "pong"
        );

        // Undo / Redo empty boundaries
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::Undo).unwrap(),
            "nothing to undo"
        );
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::Redo).unwrap(),
            "nothing to redo"
        );

        // Draw a stroke, then Undo -> Redo -> ClearBoard
        {
            let mut g = eng.lock();
            g.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Down,
                PointSample::new(0.1, 0.1, 0.5, 1_000),
            );
            g.handle_pointer(
                PointerSource::Pen,
                PenButton::Primary,
                PointerPhase::Up,
                PointSample::new(0.4, 0.4, 0.5, 2_000),
            );
            assert_eq!(g.doc.strokes.len(), 1);
        }
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::Undo).unwrap(),
            "undone"
        );
        assert!(eng.lock().doc.strokes.is_empty());
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::Redo).unwrap(),
            "redone"
        );
        assert_eq!(eng.lock().doc.strokes.len(), 1);
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::ClearBoard).unwrap(),
            "cleared"
        );
        assert!(eng.lock().doc.strokes.is_empty());

        // NextPage / PrevPage boundaries
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::PrevPage).unwrap(),
            "already on first page"
        );
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::NextPage).unwrap(),
            "already on last page"
        );
        let _ = eng.lock().add_page();
        eng.lock().switch_page(0);
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::NextPage).unwrap(),
            "page 2"
        );
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::PrevPage).unwrap(),
            "page 1"
        );

        // Overlay, click-through, toolbar capture, boards, fading ink
        let initial_vis = eng.lock().overlay_visible;
        assert!(
            apply_remote_command(&eng, RemoteCommand::ToggleOverlay)
                .unwrap()
                .contains(&format!("overlay_visible={}", !initial_vis))
        );
        assert_eq!(eng.lock().overlay_visible, !initial_vis);

        let initial_ct = eng.lock().click_through;
        assert!(
            apply_remote_command(&eng, RemoteCommand::ToggleClickThrough)
                .unwrap()
                .contains(&format!("click_through={}", !initial_ct))
        );
        assert_eq!(eng.lock().click_through, !initial_ct);

        let initial_cap = eng.lock().toolbar_excluded_from_capture;
        assert!(
            apply_remote_command(&eng, RemoteCommand::ToggleToolbarCapture)
                .unwrap()
                .contains(&format!("toolbar_excluded_from_capture={}", !initial_cap))
        );
        assert_eq!(eng.lock().toolbar_excluded_from_capture, !initial_cap);

        assert!(
            apply_remote_command(&eng, RemoteCommand::ToggleWhiteboard)
                .unwrap()
                .contains("Whiteboard")
        );
        assert!(
            apply_remote_command(&eng, RemoteCommand::ToggleBlackboard)
                .unwrap()
                .contains("Blackboard")
        );
        assert!(
            apply_remote_command(&eng, RemoteCommand::ToggleFadingInk)
                .unwrap()
                .contains("true")
        );

        // ToggleFreezeZoom toggles 1.0 -> 2.0 -> 1.0
        assert!(
            apply_remote_command(&eng, RemoteCommand::ToggleFreezeZoom)
                .unwrap()
                .contains("2.00")
        );
        assert!((eng.lock().zoom_scale - 2.0).abs() < 1e-4);
        assert!(
            apply_remote_command(&eng, RemoteCommand::ToggleFreezeZoom)
                .unwrap()
                .contains("1.00")
        );
        assert!((eng.lock().zoom_scale - 1.0).abs() < 1e-4);

        // SetTool clears click_through + ToggleShapeFilled + CycleStrokeStyle + SetColor
        eng.lock().click_through = true;
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::SetTool(ToolKind::Laser)).unwrap(),
            "tool=Laser"
        );
        assert_eq!(eng.lock().active_tool, ToolKind::Laser);
        assert!(!eng.lock().click_through);
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::ToggleShapeFilled).unwrap(),
            "shape_filled=true"
        );
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::CycleStrokeStyle).unwrap(),
            "stroke_style=Dashed"
        );
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::ToggleTimer).unwrap(),
            "timer_visible=true"
        );
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::AdjustTimerSecs(60)).unwrap(),
            "timer_secs=360"
        );
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::ResetTimer).unwrap(),
            "timer_secs=360"
        );
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::ToggleLoupe).unwrap(),
            "loupe_enabled=true"
        );
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::ToggleRainbowInk).unwrap(),
            "rainbow_ink=true"
        );
        assert!(
            apply_remote_command(&eng, RemoteCommand::SetColor(ColorRgba::BLUE_ACCENT))
                .unwrap()
                .contains(&ColorRgba::BLUE_ACCENT.to_hex())
        );
        assert_eq!(eng.lock().active_color, ColorRgba::BLUE_ACCENT);

        // SaveSnapshotPng creates valid PNG
        let png_msg = apply_remote_command(&eng, RemoteCommand::SaveSnapshotPng).unwrap();
        let png_path = png_msg.split(" to ").nth(1).unwrap();
        assert!(
            std::fs::read(png_path)
                .unwrap()
                .starts_with(b"\x89PNG\r\n\x1a\n")
        );
        let _ = std::fs::remove_file(png_path);

        // ExportPdf creates distinct temp files on rapid back-to-back calls
        let pdf1 = apply_remote_command(&eng, RemoteCommand::ExportPdf).unwrap();
        let pdf2 = apply_remote_command(&eng, RemoteCommand::ExportPdf).unwrap();
        let p1 = pdf1.split(" to ").nth(1).unwrap();
        let p2 = pdf2.split(" to ").nth(1).unwrap();
        assert_ne!(p1, p2);
        assert!(std::fs::read(p1).unwrap().starts_with(b"%PDF-1.4"));
        assert!(std::fs::read(p2).unwrap().starts_with(b"%PDF-1.4"));
        let _ = std::fs::remove_file(p1);
        let _ = std::fs::remove_file(p2);

        // ScreenshotClipboard
        match apply_remote_command(&eng, RemoteCommand::ScreenshotClipboard) {
            Ok(msg) => {
                assert!(msg.contains("screenshot"));
                if let Some(png_path) = msg.split(" to ").nth(1)
                    && cfg!(not(target_os = "windows"))
                {
                    let bytes = std::fs::read(png_path).unwrap();
                    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
                    let _ = std::fs::remove_file(png_path);
                }
            }
            Err(err) => {
                assert!(
                    cfg!(target_os = "windows") && err.contains("clipboard copy failed"),
                    "unexpected ScreenshotClipboard error: {err}"
                );
            }
        }

        // SetTextFont, CycleTextFont & ToggleTextBackdrop
        assert_eq!(
            apply_remote_command(
                &eng,
                RemoteCommand::SetTextFont {
                    font_family: "  Georgia\n".to_owned(),
                },
            )
            .unwrap(),
            "text_font=Georgia"
        );
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::CycleTextFont).unwrap(),
            "text_font=Calibri"
        );
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::ToggleTextBackdrop).unwrap(),
            "text_backdrop=true"
        );
    }

    #[test]
    fn tcp_concurrency_limit_auth_edge_cases_and_exact_line_boundary() {
        // 1. try_acquire_conn + ActiveConnGuard cap at 16 and drop restore
        let counter = Arc::new(AtomicUsize::new(0));
        let mut guards = Vec::new();
        for _ in 0..MAX_CONCURRENT_TCP_CONNS {
            assert!(try_acquire_conn(&counter));
            guards.push(ActiveConnGuard(Arc::clone(&counter)));
        }
        assert!(!try_acquire_conn(&counter));
        assert_eq!(counter.load(Ordering::Acquire), MAX_CONCURRENT_TCP_CONNS);
        guards.pop();
        assert_eq!(
            counter.load(Ordering::Acquire),
            MAX_CONCURRENT_TCP_CONNS - 1
        );
        assert!(try_acquire_conn(&counter));
        guards.push(ActiveConnGuard(Arc::clone(&counter)));
        drop(guards);
        assert_eq!(counter.load(Ordering::Acquire), 0);

        // 2. constant_time_auth_match edge cases
        assert!(!constant_time_auth_match("", Some("")));
        assert!(!constant_time_auth_match("", Some("abc")));
        assert!(!constant_time_auth_match("", None));
        assert!(!constant_time_auth_match("secret", None));
        assert!(!constant_time_auth_match("secret", Some("secre")));
        assert!(!constant_time_auth_match("secret", Some("secreu"))); // same-length 1-bit mismatch
        assert!(constant_time_auth_match("secret", Some("secret")));

        // 3. handle_tcp_connection EOF, invalid UTF-8, exact 8192-byte line, and require_auth=false
        let eng = test_engine();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let no_auth_cfg = NetworkControlConfig {
            tcp_enabled: true,
            require_auth: false,
            auth_token: String::new(),
            ..Default::default()
        };

        // 3a. EOF without sending bytes
        {
            let eng_c = Arc::clone(&eng);
            let cfg_c = no_auth_cfg.clone();
            let h = std::thread::spawn(move || {
                let cli = TcpStream::connect(addr).unwrap();
                drop(cli);
            });
            let (srv, _) = listener.accept().unwrap();
            handle_tcp_connection(srv, &eng_c, &cfg_c);
            h.join().unwrap();
        }

        let send_raw = |payload: Vec<u8>, cfg: &NetworkControlConfig| -> ControlResponse {
            let eng_c = Arc::clone(&eng);
            let cfg_c = cfg.clone();
            let h = std::thread::spawn(move || {
                let mut cli = TcpStream::connect(addr).unwrap();
                cli.write_all(&payload).unwrap();
                cli.flush().unwrap();
                let mut reader = StdBufReader::new(cli);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                serde_json::from_str::<ControlResponse>(&line).unwrap()
            });
            let (srv, _) = listener.accept().unwrap();
            handle_tcp_connection(srv, &eng_c, &cfg_c);
            h.join().unwrap()
        };

        // 3b. Invalid UTF-8
        let resp_utf8 = send_raw(vec![0xFF, 0xFE, 0xFD, b'\n'], &no_auth_cfg);
        assert!(!resp_utf8.ok);
        assert!(resp_utf8.message.contains("invalid UTF-8"));

        // 3c. Exact 8192-byte JSON + '\n' with require_auth = false succeeds
        let prefix = br#"{"id":42,"command":"Ping"}"#;
        let mut exact_8192 = Vec::with_capacity(MAX_TCP_LINE_BYTES as usize);
        exact_8192.extend_from_slice(prefix);
        exact_8192.resize(MAX_TCP_LINE_BYTES as usize - 1, b' ');
        exact_8192.push(b'\n');
        assert_eq!(exact_8192.len(), 8192);
        let resp_exact = send_raw(exact_8192, &no_auth_cfg);
        assert!(resp_exact.ok);
        assert_eq!(resp_exact.id, 42);
        assert_eq!(resp_exact.message, "pong");
    }

    #[test]
    fn osc_udp_listener_processes_valid_and_survives_malformed_packets() {
        let eng = test_engine();
        let auth_cfg = NetworkControlConfig::default();

        // Direct unit coverage for handle_osc_datagram
        assert!(!handle_osc_datagram(b"not-valid-osc", &eng, &auth_cfg));
        let nan_pkt = OscMessage {
            address: "/capink/zoom".into(),
            args: vec![OscArg::Float(f32::NAN)],
        }
        .encode();
        assert!(!handle_osc_datagram(&nan_pkt, &eng, &auth_cfg));

        // Live UDP loopback listener survival across malformed + valid packets
        let srv = UdpSocket::bind("127.0.0.1:0").unwrap();
        srv.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let addr = srv.local_addr().unwrap();
        let eng_srv = Arc::clone(&eng);
        let cfg_srv = auth_cfg.clone();
        let handle = std::thread::spawn(move || {
            let mut buf = [0u8; MAX_OSC_PACKET_BYTES + 1];
            let mut handled = 0usize;
            while handled < 4 {
                match srv.recv_from(&mut buf) {
                    Ok((len, _)) => {
                        if len <= MAX_OSC_PACKET_BYTES {
                            let _ = handle_osc_datagram(&buf[..len], &eng_srv, &cfg_srv);
                        }
                        handled += 1;
                    }
                    Err(ref e) if is_transient_udp_err(e) => continue,
                    Err(_) => break,
                }
            }
        });

        let cli = UdpSocket::bind("127.0.0.1:0").unwrap();
        cli.send_to(b"malformed-udp-junk", addr).unwrap();
        cli.send_to(&nan_pkt, addr).unwrap();
        let white_pkt = OscMessage {
            address: "/capink/board/white".into(),
            args: vec![],
        }
        .encode();
        let laser_pkt = OscMessage {
            address: "/capink/tool".into(),
            args: vec![OscArg::String("laser".into())],
        }
        .encode();
        cli.send_to(&white_pkt, addr).unwrap();
        cli.send_to(&laser_pkt, addr).unwrap();

        handle.join().unwrap();
        let g = eng.lock();
        assert_eq!(g.doc.mode, BoardMode::Whiteboard);
        assert_eq!(g.active_tool, ToolKind::Laser);
    }

    #[test]
    fn constant_time_sha256_auth_handles_different_lengths_and_one_bit_mismatches() {
        assert!(!constant_time_auth_match("", Some("")));
        assert!(!constant_time_auth_match("", Some("a")));
        assert!(!constant_time_auth_match("alpha", None));
        assert!(!constant_time_auth_match("alpha", Some("")));
        assert!(!constant_time_auth_match("alpha", Some("a")));
        assert!(!constant_time_auth_match(
            "alpha",
            Some("alpha-extra-long-token")
        ));
        assert!(!constant_time_auth_match(
            "super-secret-token-1234",
            Some("super-secret-token-1235")
        ));
        assert!(constant_time_auth_match(
            "super-secret-token-1234",
            Some("super-secret-token-1234")
        ));
        assert!(constant_time_auth_match("x", Some("x")));
    }

    #[test]
    fn osc_require_auth_blocks_side_effect_commands_and_resists_oversized_packet() {
        let eng = test_engine();
        let auth_cfg = NetworkControlConfig {
            require_auth: true,
            ..Default::default()
        };
        let no_auth_cfg = NetworkControlConfig {
            require_auth: false,
            ..Default::default()
        };

        let export_pkt = OscMessage {
            address: "/capink/export/pdf".into(),
            args: vec![],
        }
        .encode();
        let screenshot_pkt = OscMessage {
            address: "/capink/screenshot".into(),
            args: vec![],
        }
        .encode();
        let stealth_pkt = OscMessage {
            address: "/capink/toolbar/capture_visibility".into(),
            args: vec![],
        }
        .encode();
        let white_pkt = OscMessage {
            address: "/capink/board/white".into(),
            args: vec![],
        }
        .encode();

        let initial_stealth = eng.lock().toolbar_excluded_from_capture;
        assert!(!handle_osc_datagram(&export_pkt, &eng, &auth_cfg));
        assert!(!handle_osc_datagram(&screenshot_pkt, &eng, &auth_cfg));
        assert!(!handle_osc_datagram(&stealth_pkt, &eng, &auth_cfg));
        assert_eq!(eng.lock().toolbar_excluded_from_capture, initial_stealth);

        // Non-side-effect command still works when require_auth = true
        assert!(handle_osc_datagram(&white_pkt, &eng, &auth_cfg));
        assert_eq!(eng.lock().doc.mode, BoardMode::Whiteboard);

        // Side-effect commands allowed only when require_auth = false
        assert!(handle_osc_datagram(&stealth_pkt, &eng, &no_auth_cfg));
        assert_eq!(eng.lock().toolbar_excluded_from_capture, !initial_stealth);

        // OSC side-effect cooldown also covers ToggleToolbarCapture (#127):
        // with a 2-per-window limiter the third stealth toggle is refused
        // and leaves the capture-exclusion state untouched.
        let mut osc_limiter = FixedWindowLimiter::new(2, Duration::from_secs(60));
        let cooled_stealth = eng.lock().toolbar_excluded_from_capture;
        assert!(handle_osc_datagram_with_cooldown(
            &stealth_pkt,
            &eng,
            &no_auth_cfg,
            Some(&mut osc_limiter)
        ));
        assert!(handle_osc_datagram_with_cooldown(
            &stealth_pkt,
            &eng,
            &no_auth_cfg,
            Some(&mut osc_limiter)
        ));
        assert!(!handle_osc_datagram_with_cooldown(
            &stealth_pkt,
            &eng,
            &no_auth_cfg,
            Some(&mut osc_limiter)
        ));
        assert_eq!(eng.lock().toolbar_excluded_from_capture, cooled_stealth);

        // Oversized (> MAX_OSC_PACKET_BYTES) UDP packet does not break subsequent valid packets
        let srv = UdpSocket::bind("127.0.0.1:0").unwrap();
        srv.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let addr = srv.local_addr().unwrap();
        let eng_srv = Arc::clone(&eng);
        let cfg_srv = auth_cfg.clone();
        let handle = std::thread::spawn(move || {
            let mut buf = [0u8; MAX_OSC_PACKET_BYTES + 1];
            let mut seen_valid = false;
            for _ in 0..4 {
                match srv.recv_from(&mut buf) {
                    Ok((len, _)) => {
                        if len > MAX_OSC_PACKET_BYTES {
                            continue;
                        }
                        if handle_osc_datagram(&buf[..len], &eng_srv, &cfg_srv) {
                            seen_valid = true;
                            break;
                        }
                    }
                    Err(ref e) if is_transient_udp_err(e) => continue,
                    Err(_) => break,
                }
            }
            seen_valid
        });

        let cli = UdpSocket::bind("127.0.0.1:0").unwrap();
        let oversized = vec![b'A'; MAX_OSC_PACKET_BYTES + 1];
        cli.send_to(&oversized, addr).unwrap();
        let black_pkt = OscMessage {
            address: "/capink/board/black".into(),
            args: vec![],
        }
        .encode();
        cli.send_to(&black_pkt, addr).unwrap();

        assert!(handle.join().unwrap());
        assert_eq!(eng.lock().doc.mode, BoardMode::Blackboard);
    }

    fn build_single_entry_test_zip(
        name: &str,
        payload: &[u8],
        override_crc: Option<u32>,
    ) -> Vec<u8> {
        use flate2::Compression;
        use flate2::write::DeflateEncoder;

        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(payload).unwrap();
        let comp = enc.finish().unwrap();
        let crc = override_crc.unwrap_or_else(|| crc32fast::hash(payload));
        let name_bytes = name.as_bytes();

        let mut out = Vec::new();
        out.extend_from_slice(b"PK\x03\x04");
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&8u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&comp);
        out
    }

    #[test]
    fn inflate_zip_entries_rejects_crc_mismatch_and_zip_slip_vectors() {
        let valid = build_single_entry_test_zip("logs.txt", b"hello capink", None);
        let parsed = inflate_zip_entries(&valid).unwrap();
        assert_eq!(
            parsed.get("logs.txt").map(String::as_str),
            Some("hello capink")
        );

        let bad_crc = build_single_entry_test_zip("logs.txt", b"hello capink", Some(0xDEAD_BEEF));
        let crc_err = inflate_zip_entries(&bad_crc).unwrap_err();
        assert!(crc_err.to_string().contains("CRC-32 mismatch"));

        for unsafe_name in [
            "../evil.txt",
            "dir/../../evil.txt",
            r"dir\evil.txt",
            "/etc/passwd",
            "C:drive.txt",
            "bad\0name.txt",
        ] {
            let z = build_single_entry_test_zip(unsafe_name, b"x", None);
            assert!(
                inflate_zip_entries(&z).is_err(),
                "expected Zip-Slip / unsafe name rejection for {unsafe_name:?}"
            );
        }
    }

    #[test]
    fn rolling_logger_and_latest_log_reader_share_directory_and_scrub() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let cfg_path = std::env::temp_dir()
            .join(format!("capink_log_dir_{unique}"))
            .join("config.json");
        let log_dir = capink_log_dir(&cfg_path);
        assert_eq!(log_dir, cfg_path.parent().unwrap().join("logs"));

        let empty_msg = read_latest_rolling_log(&log_dir);
        assert!(empty_msg.contains("No rolling log files"));

        let logger = RollingLogger::new(log_dir.clone()).unwrap();
        logger
            .append_line(
                LogLevel::Info,
                r"loaded C:\Users\alice\config.json for alice@example.com",
            )
            .unwrap();
        let latest = read_latest_rolling_log(&log_dir);
        assert!(latest.contains("[INFO]"));
        assert!(!latest.contains("alice"));
        assert!(latest.contains("<USER>"));
        assert!(latest.contains("<EMAIL>"));

        let _ = std::fs::remove_dir_all(cfg_path.parent().unwrap());
    }

    fn capture_log_failures(f: impl FnOnce()) -> Vec<String> {
        LOG_FAILURE_CAPTURE.with(|cell| *cell.borrow_mut() = Some(Vec::new()));
        f();
        LOG_FAILURE_CAPTURE
            .with(|cell| cell.borrow_mut().take())
            .unwrap_or_default()
    }

    #[test]
    fn log_line_reports_append_failure_without_leaking_message_or_panicking() {
        let temp = TempDirGuard::new("capink_log_line_failure");
        let log_dir = temp.0.join("logs");
        let logger = Arc::new(RollingLogger::new(log_dir.clone()).unwrap());
        let good_logger = Arc::new(RollingLogger::new(temp.0.join("good_logs")).unwrap());

        // Replace the log directory with a regular file so append_line fails
        // deterministically on every platform, even under elevated privileges.
        std::fs::remove_dir_all(&log_dir).unwrap();
        std::fs::write(&log_dir, b"not a directory").unwrap();

        // None logger and successful appends remain silent.
        assert!(capture_log_failures(|| log_line(None, LogLevel::Info, "ignored")).is_empty());
        assert!(
            capture_log_failures(|| log_line(Some(&good_logger), LogLevel::Info, "healthy line"))
                .is_empty()
        );

        LOG_APPEND_FAILURE_COUNT.store(0, Ordering::SeqCst);
        let sensitive = "CAPINK1.secret-payload alice@example.com auth_token=hunter2";
        let reported = capture_log_failures(|| {
            log_line(Some(&logger), LogLevel::Info, sensitive);
        });
        assert_eq!(
            reported.len(),
            1,
            "append failure must be reported visibly, got {reported:?}"
        );
        let line = &reported[0];
        assert!(line.contains("Rolling log append failed"));
        assert!(line.contains("level=INFO"));
        assert!(
            line.contains("I/O failure"),
            "error detail missing from report: {line}"
        );
        assert!(!line.contains("secret-payload"));
        assert!(!line.contains("alice@example.com"));
        assert!(!line.contains("hunter2"));
        assert!(!line.contains("CAPINK1"));
    }

    #[test]
    fn log_append_failure_rate_limit_reports_first_and_every_hundredth() {
        assert!(log_append_failure_should_report(1));
        for n in 2..LOG_APPEND_FAILURE_REPORT_EVERY {
            assert!(
                !log_append_failure_should_report(n),
                "failure #{n} should be suppressed"
            );
        }
        assert!(log_append_failure_should_report(
            LOG_APPEND_FAILURE_REPORT_EVERY
        ));
        assert!(!log_append_failure_should_report(
            LOG_APPEND_FAILURE_REPORT_EVERY + 1
        ));
        assert!(log_append_failure_should_report(
            LOG_APPEND_FAILURE_REPORT_EVERY * 2
        ));
        assert!(!log_append_failure_should_report(0));

        let first = format_log_append_failure(LogLevel::Info, &"disk full", 1);
        assert!(first.contains("Rolling log append failed"));
        assert!(first.contains("level=INFO"));
        assert!(first.contains("disk full"));
        assert!(first.contains("suppressed"));
        let burst = format_log_append_failure(LogLevel::Warn, &"disk full", 100);
        assert!(burst.contains("level=WARN"));
        assert!(burst.contains("100 consecutive failures"));
    }

    #[test]
    fn tcp_slowloris_partial_writes_hit_single_two_second_deadline() {
        let eng = test_engine();
        let net_cfg = NetworkControlConfig {
            tcp_enabled: true,
            require_auth: false,
            ..Default::default()
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let client_handle = std::thread::spawn(move || {
            let mut cli = TcpStream::connect(addr).unwrap();
            let _ = cli.set_read_timeout(Some(Duration::from_secs(4)));
            // Drip 3 bytes slowly without ever sending '\n'
            for b in [b"{", b"\"", b"i"] {
                if cli.write_all(b).is_err() {
                    break;
                }
                let _ = cli.flush();
                std::thread::sleep(Duration::from_millis(350));
            }
            let mut reader = StdBufReader::new(cli);
            let mut resp_line = String::new();
            let _ = reader.read_line(&mut resp_line);
            resp_line
        });

        let (srv, _) = listener.accept().unwrap();
        let started = Instant::now();
        handle_tcp_connection(srv, &eng, &net_cfg);
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_secs(3),
            "slowloris connection exceeded 2s deadline: {elapsed:?}"
        );

        let resp_line = client_handle.join().unwrap();
        let resp: ControlResponse = serde_json::from_str(&resp_line).unwrap();
        assert!(!resp.ok);
    }

    #[test]
    fn smoke_only_bench_only_and_inflate_zip_error_paths() {
        let smoke_only = run_smoke_and_bench(true, false).unwrap();
        assert!(
            smoke_only.passed,
            "smoke_only failed: {:?}",
            smoke_only.checks
        );
        assert!(!smoke_only.checks.is_empty());
        assert!(
            smoke_only
                .checks
                .iter()
                .all(|(name, ok, _)| *ok && *name != "P03_10k_segments_full_frame_bench")
        );
        assert_eq!(smoke_only.bench_p50_us, 0);
        assert_eq!(smoke_only.bench_p95_us, 0);
        assert_eq!(smoke_only.bench_p99_us, 0);
        assert_eq!(smoke_only.bench_segments_per_sec, 0);

        let bench_only = run_smoke_and_bench(false, true).unwrap();
        assert!(bench_only.passed);
        assert_eq!(bench_only.checks.len(), 1);
        assert_eq!(bench_only.checks[0].0, "P03_10k_segments_full_frame_bench");
        assert!(bench_only.checks[0].1);
        assert!(bench_only.bench_segments_per_sec > 0);

        // Non-deflate compression method (0 = stored) rejected
        let mut bad_method_zip = [0u8; 32];
        bad_method_zip[0..4].copy_from_slice(b"PK\x03\x04");
        bad_method_zip[8..10].copy_from_slice(&0u16.to_le_bytes());
        let err_method = inflate_zip_entries(&bad_method_zip).unwrap_err();
        assert!(err_method.to_string().contains("expected deflate method 8"));

        // Truncated local entry payload rejected
        let mut truncated_zip = [0u8; 32];
        truncated_zip[0..4].copy_from_slice(b"PK\x03\x04");
        truncated_zip[8..10].copy_from_slice(&8u16.to_le_bytes());
        truncated_zip[18..22].copy_from_slice(&64u32.to_le_bytes());
        truncated_zip[26..28].copy_from_slice(&4u16.to_le_bytes());
        let err_trunc = inflate_zip_entries(&truncated_zip).unwrap_err();
        assert!(err_trunc.to_string().contains("truncated zip local entry"));
    }

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(prefix: &str) -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!("{prefix}_{unique}_{seq}"));
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if pred() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        pred()
    }

    fn send_tcp_json_line(addr: std::net::SocketAddr, line: &str) -> ControlResponse {
        let mut cli = TcpStream::connect(addr).unwrap();
        let _ = cli.set_read_timeout(Some(Duration::from_secs(2)));
        cli.write_all(line.as_bytes()).unwrap();
        cli.flush().unwrap();
        let mut reader = StdBufReader::new(cli);
        let mut resp_line = String::new();
        reader.read_line(&mut resp_line).unwrap();
        serde_json::from_str(&resp_line).unwrap()
    }

    #[test]
    fn spawn_control_listeners_port_zero_roundtrip_and_osc_freeze_block() {
        let temp = TempDirGuard::new("capink_live_ctrl");
        let log_dir = temp.0.join("logs");
        let logger = Arc::new(RollingLogger::new(log_dir.clone()).unwrap());
        let eng = test_engine();

        let net_cfg = NetworkControlConfig {
            osc_enabled: true,
            osc_bind_addr: "127.0.0.1".to_owned(),
            osc_port: 0,
            tcp_enabled: true,
            tcp_bind_addr: "127.0.0.1".to_owned(),
            tcp_port: 0,
            require_auth: true,
            auth_token: "live-roundtrip-token".to_owned(),
        };

        let (osc_opt, tcp_opt) = spawn_control_listeners(Arc::clone(&eng), &net_cfg, Some(&logger));
        let osc_addr = osc_opt.expect("OSC listener should bind on 127.0.0.1:0");
        let tcp_addr = tcp_opt.expect("TCP listener should bind on 127.0.0.1:0");
        assert_ne!(osc_addr.port(), 0);
        assert_ne!(tcp_addr.port(), 0);

        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        let white_pkt = OscMessage {
            address: "/capink/board/white".into(),
            args: vec![],
        }
        .encode();
        udp.send_to(&white_pkt, osc_addr).unwrap();
        assert!(wait_until(Duration::from_secs(2), || {
            eng.lock().doc.mode == BoardMode::Whiteboard
        }));

        // ToggleFreezeZoom must be blocked over OSC when require_auth = true
        let freeze_pkt = OscMessage {
            address: "/capink/freeze/toggle".into(),
            args: vec![],
        }
        .encode();
        assert!(!handle_osc_datagram(&freeze_pkt, &eng, &net_cfg));
        let laser_pkt = OscMessage {
            address: "/capink/tool".into(),
            args: vec![OscArg::String("laser".into())],
        }
        .encode();
        udp.send_to(&freeze_pkt, osc_addr).unwrap();
        udp.send_to(&laser_pkt, osc_addr).unwrap();
        assert!(wait_until(Duration::from_secs(2), || {
            eng.lock().active_tool == ToolKind::Laser
        }));
        assert!((eng.lock().zoom_scale - 1.0).abs() < 1e-4);

        // Oversized (> 8192 B) UDP packet must not kill the live listener
        let oversized = vec![b'Z'; 8500];
        let _ = udp.send_to(&oversized, osc_addr);
        let black_pkt = OscMessage {
            address: "/capink/board/black".into(),
            args: vec![],
        }
        .encode();
        udp.send_to(&black_pkt, osc_addr).unwrap();
        assert!(wait_until(Duration::from_secs(2), || {
            eng.lock().doc.mode == BoardMode::Blackboard
        }));

        // TCP wrong token -> unauthorized, right token Ping -> pong
        let bad_resp = send_tcp_json_line(
            tcp_addr,
            "{\"id\":1,\"command\":\"Ping\",\"auth_token\":\"wrong-token\"}\n",
        );
        assert!(!bad_resp.ok);
        assert_eq!(bad_resp.message, "unauthorized");

        let ok_resp = send_tcp_json_line(
            tcp_addr,
            "{\"id\":2,\"command\":\"Ping\",\"auth_token\":\"live-roundtrip-token\"}\n",
        );
        assert_eq!(
            ok_resp,
            ControlResponse {
                id: 2,
                ok: true,
                message: "pong".to_owned(),
            }
        );

        // SaveSnapshotPng must be blocked over OSC when require_auth = true
        let snap_pkt = OscMessage {
            address: "/capink/snapshot/png".into(),
            args: vec![],
        }
        .encode();
        assert!(!handle_osc_datagram(&snap_pkt, &eng, &net_cfg));

        // 6 concurrent authenticated TCP clients execute cleanly without contention errors
        let tcp_threads: Vec<_> = (10..16u64)
            .map(|cid| {
                std::thread::spawn(move || {
                    let payload = format!(
                        "{{\"id\":{cid},\"command\":\"ToggleShapeFilled\",\"auth_token\":\"live-roundtrip-token\"}}\n"
                    );
                    let resp = send_tcp_json_line(tcp_addr, &payload);
                    assert!(resp.ok, "concurrent TCP client {cid} failed: {}", resp.message);
                    assert_eq!(resp.id, cid);
                })
            })
            .collect();
        for t in tcp_threads {
            t.join().unwrap();
        }

        let log_txt = read_latest_rolling_log(&log_dir);
        assert!(log_txt.contains("OSC control listener bound"));
        assert!(log_txt.contains("TCP control listener bound"));
    }

    #[test]
    fn spawn_control_listeners_refuses_non_loopback_and_invalid_bind_addrs() {
        let temp = TempDirGuard::new("capink_loopback_guard");
        let log_dir = temp.0.join("logs");
        let logger = Arc::new(RollingLogger::new(log_dir.clone()).unwrap());
        let eng = test_engine();

        // 1. Non-loopback TCP with require_auth = false refused; non-loopback OSC with require_auth = true refused
        let non_loopback_no_auth = NetworkControlConfig {
            osc_enabled: true,
            osc_bind_addr: "0.0.0.0".to_owned(),
            osc_port: 0,
            tcp_enabled: true,
            tcp_bind_addr: "0.0.0.0".to_owned(),
            tcp_port: 0,
            require_auth: false,
            auth_token: String::new(),
        };
        let (osc_none_expected, tcp_refused) =
            spawn_control_listeners(Arc::clone(&eng), &non_loopback_no_auth, Some(&logger));
        assert!(tcp_refused.is_none(), "non-loopback unauth TCP must refuse");
        // Clean up UDP socket if OS allowed 0.0.0.0 with require_auth=false by simply checking only non-auth OSC case:
        let _ = osc_none_expected;

        let non_loopback_osc_auth = NetworkControlConfig {
            osc_enabled: true,
            osc_bind_addr: "0.0.0.0".to_owned(),
            osc_port: 0,
            tcp_enabled: true,
            tcp_bind_addr: "0.0.0.0".to_owned(),
            tcp_port: 0,
            require_auth: true,
            auth_token: String::new(),
        };
        let (osc_refused, tcp_empty_tok_refused) =
            spawn_control_listeners(Arc::clone(&eng), &non_loopback_osc_auth, Some(&logger));
        assert!(
            osc_refused.is_none(),
            "non-loopback OSC with require_auth=true must refuse"
        );
        assert!(
            tcp_empty_tok_refused.is_none(),
            "non-loopback TCP with empty auth_token must refuse"
        );

        // 2. Invalid bind address ("256.256.256.256") degrades gracefully without panic
        let invalid_cfg = NetworkControlConfig {
            osc_enabled: true,
            osc_bind_addr: "256.256.256.256".to_owned(),
            osc_port: 0,
            tcp_enabled: true,
            tcp_bind_addr: "256.256.256.256".to_owned(),
            tcp_port: 0,
            require_auth: true,
            auth_token: "tok".to_owned(),
        };
        let (osc_inv, tcp_inv) =
            spawn_control_listeners(Arc::clone(&eng), &invalid_cfg, Some(&logger));
        assert!(osc_inv.is_none());
        assert!(tcp_inv.is_none());

        let log_txt = read_latest_rolling_log(&log_dir);
        assert!(log_txt.contains("Refusing to bind TCP control listener"));
        assert!(log_txt.contains("Refusing to bind unauthenticated OSC listener"));
        assert!(log_txt.contains("Invalid OSC bind address"));
        assert!(log_txt.contains("Invalid TCP bind address"));
    }

    #[test]
    fn fixed_window_limiter_and_tcp_rate_limits_enforce_quotas_and_cooldowns() {
        let mut lim = FixedWindowLimiter::new(3, Duration::from_secs(1));
        let t0 = lim.window_start;
        assert!(lim.allow(t0));
        assert!(lim.allow(t0 + Duration::from_millis(10)));
        assert!(lim.allow(t0 + Duration::from_millis(20)));
        assert!(!lim.allow(t0 + Duration::from_millis(999)));
        assert!(lim.allow(t0 + Duration::from_secs(1)));

        let send_with_limiters = |eng: &Arc<Mutex<CapInkEngine>>,
                                  cfg: &NetworkControlConfig,
                                  limiters: &Arc<Mutex<ControlLimiters>>,
                                  payload: &'static [u8]|
         -> ControlResponse {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let h = std::thread::spawn(move || {
                let mut cli = TcpStream::connect(addr).unwrap();
                cli.write_all(payload).unwrap();
                cli.flush().unwrap();
                let mut reader = StdBufReader::new(cli);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                serde_json::from_str::<ControlResponse>(&line).unwrap()
            });
            let (srv, _) = listener.accept().unwrap();
            handle_tcp_connection_with_limiters(srv, eng, cfg, limiters);
            h.join().unwrap()
        };

        let eng = test_engine();
        let auth_cfg = NetworkControlConfig {
            require_auth: true,
            auth_token: "good-secret".to_owned(),
            ..Default::default()
        };

        // 1. Failed auth limiter: 10 bad auths -> unauthorized, 11th -> too many authentication failures
        let auth_limiters = Arc::new(Mutex::new(ControlLimiters::new()));
        for i in 1..=10 {
            let r = send_with_limiters(
                &eng,
                &auth_cfg,
                &auth_limiters,
                br#"{"id":1,"command":"Ping","auth_token":"bad"}
"#,
            );
            assert!(!r.ok, "attempt {i} should fail");
            assert_eq!(r.message, "unauthorized");
        }
        let locked = send_with_limiters(
            &eng,
            &auth_cfg,
            &auth_limiters,
            br#"{"id":11,"command":"Ping","auth_token":"good-secret"}
"#,
        );
        assert!(!locked.ok);
        assert_eq!(locked.message, "too many authentication failures");

        // 2. Global TCP rate limiter: 60 allowed, 61st -> rate limited (60s window avoids CI timing flakes)
        let long_win = Duration::from_secs(60);
        let global_limiters = Arc::new(Mutex::new(ControlLimiters::with_windows(
            long_win, long_win, long_win,
        )));
        for i in 1..=60 {
            let r = send_with_limiters(
                &eng,
                &auth_cfg,
                &global_limiters,
                br#"{"id":20,"command":"Ping","auth_token":"good-secret"}
"#,
            );
            assert!(r.ok, "request {i} should succeed: {}", r.message);
        }
        let throttled = send_with_limiters(
            &eng,
            &auth_cfg,
            &global_limiters,
            br#"{"id":61,"command":"Ping","auth_token":"good-secret"}
"#,
        );
        assert!(!throttled.ok);
        assert_eq!(throttled.message, "rate limited");

        // 3. Side-effect cooldown: 2 ToggleFreezeZoom allowed, 3rd -> cooldown active
        let cooldown_limiters = Arc::new(Mutex::new(ControlLimiters::with_windows(
            long_win, long_win, long_win,
        )));
        for _ in 0..2 {
            let r = send_with_limiters(
                &eng,
                &auth_cfg,
                &cooldown_limiters,
                br#"{"id":30,"command":"ToggleFreezeZoom","auth_token":"good-secret"}
"#,
            );
            assert!(r.ok);
        }
        let cooled = send_with_limiters(
            &eng,
            &auth_cfg,
            &cooldown_limiters,
            br#"{"id":31,"command":"ToggleFreezeZoom","auth_token":"good-secret"}
"#,
        );
        assert!(!cooled.ok);
        assert!(cooled.message.contains("rate limited"));

        // 4. ToggleToolbarCapture is a side-effect command too (#127): same
        // 2-allowed / 3rd-cooled behaviour over TCP with fresh limiters.
        let capture_limiters = Arc::new(Mutex::new(ControlLimiters::with_windows(
            long_win, long_win, long_win,
        )));
        for _ in 0..2 {
            let r = send_with_limiters(
                &eng,
                &auth_cfg,
                &capture_limiters,
                br#"{"id":32,"command":"ToggleToolbarCapture","auth_token":"good-secret"}
"#,
            );
            assert!(r.ok, "ToggleToolbarCapture within cooldown quota: {r:?}");
        }
        let cooled_capture = send_with_limiters(
            &eng,
            &auth_cfg,
            &capture_limiters,
            br#"{"id":33,"command":"ToggleToolbarCapture","auth_token":"good-secret"}
"#,
        );
        assert!(!cooled_capture.ok);
        assert!(cooled_capture.message.contains("rate limited"));
    }

    #[test]
    fn remote_side_effect_predicate_covers_all_cooldown_commands() {
        for cmd in [
            RemoteCommand::ExportPdf,
            RemoteCommand::ScreenshotClipboard,
            RemoteCommand::SaveSnapshotPng,
            RemoteCommand::ToggleToolbarCapture,
            RemoteCommand::ToggleFreezeZoom,
            RemoteCommand::ToggleLoupe,
            RemoteCommand::ToggleCameraBubble,
        ] {
            assert!(
                remote_command_has_side_effects(&cmd),
                "{cmd:?} must require the side-effect cooldown"
            );
        }
        for cmd in [RemoteCommand::Ping, RemoteCommand::ToggleWhiteboard] {
            assert!(
                !remote_command_has_side_effects(&cmd),
                "{cmd:?} must not require the side-effect cooldown"
            );
        }
    }

    #[test]
    fn effective_max_worker_threads_prefers_config_override_capped_at_64() {
        // Config override wins over the hardware recommendation (#138).
        assert_eq!(effective_max_worker_threads(1, 8), 1);
        assert_eq!(effective_max_worker_threads(7, 8), 7);
        // No override -> hardware recommendation.
        assert_eq!(effective_max_worker_threads(0, 8), 8);
        assert_eq!(effective_max_worker_threads(0, 0), 0);
        // Override is sanitized to the same 64 ceiling as bench/config.
        assert_eq!(effective_max_worker_threads(512, 8), 64);
    }

    #[test]
    fn init_interactive_session_persists_config_logs_invalid_hotkey_and_binds() {
        let temp = TempDirGuard::new("capink_init_session");
        let cfg_path = temp.0.join("config.json");

        let mut cfg = AppConfig::default();
        cfg.canvas.default_board_mode = BoardMode::Blackboard;
        cfg.network.osc_enabled = true;
        cfg.network.osc_port = 0;
        cfg.network.tcp_enabled = true;
        cfg.network.tcp_port = 0;

        let defaults = HotkeyProfile::default_for(cfg.hotkeys.layout);
        let toggle_binding = defaults.bindings[&Action::ToggleOverlay];
        cfg.hotkeys
            .overrides
            .insert(Action::ClearBoard, toggle_binding);

        let (eng, logger, (osc_opt, tcp_opt)) =
            init_interactive_session(&cfg_path, &cfg).expect("init_interactive_session succeeds");
        assert!(cfg_path.exists());
        assert!(logger.is_some());
        assert!(osc_opt.is_some());
        assert!(tcp_opt.is_some());
        assert_eq!(eng.lock().doc.mode, BoardMode::Blackboard);

        let log_txt = read_latest_rolling_log(&capink_log_dir(&cfg_path));
        assert!(log_txt.contains("Invalid hotkey override in config"));
        assert!(log_txt.contains("OSC control listener bound"));
        assert!(log_txt.contains("TCP control listener bound"));
    }

    #[test]
    fn init_rolling_logger_primary_works_unchanged_and_scrubs() {
        let temp = TempDirGuard::new("capink_logger_primary");
        let primary = temp.0.join("logs");
        let fallback = temp.0.join("fallback_logs");

        let logger = init_rolling_logger(primary.clone(), || fallback.clone())
            .expect("primary logger must initialize");
        assert!(!fallback.exists(), "fallback dir must not be created");

        log_line(
            Some(&logger),
            LogLevel::Info,
            "primary ok mail=alice@example.com tok=CAPINK1.secret-payload",
        );
        let log_txt = read_latest_rolling_log(&primary);
        assert!(log_txt.contains("primary ok"));
        assert_login_scrubbed(&log_txt);
    }

    #[test]
    fn init_rolling_logger_falls_back_when_primary_unusable() {
        let temp = TempDirGuard::new("capink_logger_fallback");
        let primary = temp.0.join("logs");
        std::fs::write(&primary, b"not a directory").unwrap();
        let fallback = temp.0.join("fallback_logs");

        let logger = init_rolling_logger(primary.clone(), || fallback.clone())
            .expect("fallback logger must initialize");
        assert!(fallback.is_dir(), "fallback dir must be created");

        log_line(
            Some(&logger),
            LogLevel::Warn,
            "fallback survives mail=alice@example.com tok=CAPINK1.secret-payload",
        );
        let log_txt = read_latest_rolling_log(&fallback);
        assert!(log_txt.contains("fallback survives"));
        assert_login_scrubbed(&log_txt);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let dir_mode = std::fs::metadata(&fallback).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700, "fallback dir must stay private");
            let mut files: Vec<_> = std::fs::read_dir(&fallback)
                .unwrap()
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with("capink-") && name.ends_with(".log"))
                })
                .collect();
            files.sort();
            assert_eq!(files.len(), 1);
            let file_mode = std::fs::metadata(&files[0]).unwrap().permissions().mode() & 0o777;
            assert_eq!(file_mode, 0o600, "fallback log file must stay private");
        }
    }

    #[test]
    fn init_rolling_logger_returns_none_when_primary_and_fallback_fail() {
        let temp = TempDirGuard::new("capink_logger_both_fail");
        let primary = temp.0.join("logs");
        let fallback = temp.0.join("fallback_logs");
        std::fs::write(&primary, b"not a directory").unwrap();
        std::fs::write(&fallback, b"not a directory either").unwrap();

        let logger = init_rolling_logger(primary, || fallback);
        assert!(logger.is_none());
        // Existing production call sites tolerate a None logger without panicking.
        log_line(
            logger.as_ref(),
            LogLevel::Info,
            "dropped when no logger is available",
        );
    }

    #[cfg(unix)]
    #[test]
    fn init_rolling_logger_rejects_symlinked_fallback_dir() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = TempDirGuard::new("capink_logger_symlink");
        let primary = temp.0.join("logs");
        std::fs::write(&primary, b"not a directory").unwrap();
        let target = temp.0.join("target_logs");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o700)).unwrap();
        let fallback = temp.0.join("fallback_logs");
        std::os::unix::fs::symlink(&target, &fallback).unwrap();

        assert!(init_rolling_logger(primary, || fallback).is_none());
        assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn init_rolling_logger_rejects_permissive_existing_fallback_dir() {
        use std::os::unix::fs::PermissionsExt as _;

        let temp = TempDirGuard::new("capink_logger_perms");
        let primary = temp.0.join("logs");
        std::fs::write(&primary, b"not a directory").unwrap();
        let fallback = temp.0.join("fallback_logs");
        std::fs::create_dir_all(&fallback).unwrap();
        std::fs::set_permissions(&fallback, std::fs::Permissions::from_mode(0o755)).unwrap();

        assert!(init_rolling_logger(primary, || fallback.clone()).is_none());
        assert_eq!(std::fs::read_dir(&fallback).unwrap().count(), 0);
    }

    fn assert_login_scrubbed(log_txt: &str) {
        assert!(!log_txt.contains("alice@example.com"));
        assert!(!log_txt.contains("secret-payload"));
        assert!(!log_txt.contains("CAPINK1.secret"));
    }

    #[test]
    fn read_latest_rolling_log_edge_cases_and_transient_udp_errors() {
        let temp = TempDirGuard::new("capink_log_edges");
        let log_dir = temp.0.join("logs");
        std::fs::create_dir_all(&log_dir).unwrap();

        // 1. Unrelated files ignored
        std::fs::write(log_dir.join("notes.txt"), "ignore me").unwrap();
        std::fs::write(log_dir.join("other.log"), "ignore me too").unwrap();
        assert_eq!(
            read_latest_rolling_log(&log_dir),
            "No rolling log files present yet.\n"
        );

        // 2. Empty rolling log file
        let log_file = log_dir.join("capink-2026-12-06.log");
        std::fs::write(&log_file, "").unwrap();
        assert_eq!(
            read_latest_rolling_log(&log_dir),
            "Latest rolling log file is empty.\n"
        );

        // 3. > 1 MiB multi-byte UTF-8 tail slicing without panic
        let crab_count = (MAX_DIAG_LOG_TAIL_BYTES / 4) + 128;
        let big_utf8 = "🦀".repeat(crab_count);
        std::fs::write(&log_file, big_utf8.as_bytes()).unwrap();
        let tail = read_latest_rolling_log(&log_dir);
        assert!(tail.len() <= MAX_DIAG_LOG_TAIL_BYTES);
        assert!(tail.starts_with('🦀'));
        assert!(tail.ends_with('🦀'));
        assert_eq!(tail.len() % 4, 0);

        // 4. is_transient_udp_err coverage
        for kind in [
            std::io::ErrorKind::WouldBlock,
            std::io::ErrorKind::TimedOut,
            std::io::ErrorKind::Interrupted,
            std::io::ErrorKind::ConnectionReset,
        ] {
            assert!(is_transient_udp_err(&std::io::Error::from(kind)));
        }
        assert!(is_transient_udp_err(&std::io::Error::from_raw_os_error(
            10040
        )));
        assert!(is_transient_udp_err(&std::io::Error::from_raw_os_error(
            10054
        )));
        assert!(!is_transient_udp_err(&std::io::Error::from(
            std::io::ErrorKind::AddrInUse
        )));
        assert!(!is_transient_udp_err(&std::io::Error::from(
            std::io::ErrorKind::PermissionDenied
        )));
        assert!(!is_transient_udp_err(&std::io::Error::from_raw_os_error(
            99999
        )));
    }

    #[test]
    fn cli_overrides_and_localized_hardware_advisory_work() {
        let cli = Cli {
            smoke: false,
            bench: false,
            json: true,
            check_env: true,
            diag_zip: None,
            config: None,
            profile: Some("ultra".to_owned()),
            max_fps: Some("240".to_owned()),
            lang: Some("es".to_owned()),
            theme: Some("light".to_owned()),
            monitor: Some("all".to_owned()),
            activate: None,
            email: None,
            account_status: false,
            verify_update_manifest: None,
            artifact: None,
            min_version: None,
            platform: None,
            channel: None,
            pubkey_hex: None,
        };
        let mut cfg = AppConfig::default();
        apply_cli_overrides(&mut cfg, &cli);
        assert_eq!(cfg.performance.profile, PerformanceProfile::Ultra);
        assert_eq!(cfg.performance.target_fps, 240);
        assert_eq!(cfg.system.language, "es-ES");
        assert_eq!(cfg.toolbar.theme, ToolbarTheme::Light);
        assert_eq!(cfg.display.monitor_target, MonitorTargetMode::AllMonitors);

        let cli_uncapped = Cli {
            max_fps: Some("uncapped".to_owned()),
            ..cli
        };
        apply_cli_overrides(&mut cfg, &cli_uncapped);
        assert_eq!(cfg.performance.target_fps, capink_core::TARGET_FPS_UNCAPPED);

        let caps = probe_platform_capabilities();
        let low_hw = HardwareProfileSpec {
            logical_cores: 2,
            total_ram_mb: 2_048,
            ..Default::default()
        };
        let rep_en = build_check_env_report(
            caps.clone(),
            low_hw.clone(),
            PerformanceProfile::Ultra,
            240,
            Locale::En,
        );
        let rep_es = build_check_env_report(caps, low_hw, PerformanceProfile::Ultra, 0, Locale::Es);
        assert_eq!(rep_en.recommendation.effective, PerformanceProfile::Ultra);
        assert_eq!(rep_en.recommendation.target_fps, 240);
        assert_eq!(rep_en.recommendation.target_frame_budget_us, 4_166);
        assert!(
            rep_en
                .advisory_message
                .as_ref()
                .is_some_and(|m| !m.is_empty())
        );
        assert!(
            rep_es
                .advisory_message
                .as_ref()
                .is_some_and(|m| !m.is_empty())
        );
        assert_ne!(rep_en.advisory_message, rep_es.advisory_message);
    }

    #[test]
    fn remote_width_commands_activate_status_and_signed_update_manifest_work() {
        let eng = test_engine();
        let w0 = eng.lock().config.base_pen_width_dip;
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::IncreaseWidth).unwrap(),
            format!("width={:.1}", w0 + 1.0)
        );
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::DecreaseWidth).unwrap(),
            format!("width={:.1}", w0)
        );
        assert_eq!(
            apply_remote_command(&eng, RemoteCommand::SetWidth { width_dip: 14.0 }).unwrap(),
            "width=14.0"
        );
        assert!(
            apply_remote_command(
                &eng,
                RemoteCommand::SetWidth {
                    width_dip: f32::NAN
                }
            )
            .is_err()
        );

        // Dynamic Ed25519 keypair: activate CAPINK1 token -> verify account status masks email & hides token
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("capink-cli-acct-{nonce}"));
        std::fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("config.json");

        let seed = [31u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let pk_hex = pk.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let payload = LicensePayload {
            license_id: "lic_test_01".to_owned(),
            holder_hash: "sha256:test".to_owned(),
            product: "capink".to_owned(),
            tier: LicenseTier::Personal,
            channels: vec![LicenseChannel::StripeWeb],
            issued_at_unix: 1_750_000_000,
            expires_at_unix: None,
            offline_grace_days: 14,
        };
        let token = sign_token(&payload, &seed).unwrap();
        let mut cfg = AppConfig::default();

        let act = activate_license_into_config(
            &cfg_path,
            &mut cfg,
            &token,
            Some("alice.dev@example.com"),
            &pk_hex,
            1_760_000_000,
        )
        .unwrap();
        #[cfg(windows)]
        assert!(!std::fs::read_to_string(&cfg_path).unwrap().contains(&token));
        assert_eq!(act.badge, AccountLicenseBadge::ProAutoUpdate);
        assert_eq!(act.update_channel, UpdateChannel::ProAutoUpdate);
        assert_eq!(act.masked_email, "al***@example.com");

        let status = build_account_status_report(&cfg, Some(&pk_hex), 1_760_000_000);
        let status_json = serde_json::to_string(&status).unwrap();
        assert!(!status_json.contains(&token));
        assert!(!status_json.contains("alice.dev@example.com"));
        assert_eq!(status.badge, AccountLicenseBadge::ProAutoUpdate);

        // Verify signed update manifest + binary SHA-256 artifact
        let art_path = dir.join("capink-pro.zip");
        let art_bytes = b"capink pro binary bytes";
        std::fs::write(&art_path, art_bytes).unwrap();
        let sha_hex = sha2::Sha256::digest(art_bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let manifest_version = env!("CARGO_PKG_VERSION");
        let mut manifest = SignedUpdateManifest {
            version: manifest_version.to_owned(),
            channel: "pro-auto-update".to_owned(),
            platform: current_update_platform_tag(),
            artifact_name: "capink-pro.zip".to_owned(),
            sha256_hex: sha_hex,
            download_url: format!("https://capink.pro/releases/v{manifest_version}/capink-pro.zip"),
            issued_at_unix: 1_760_000_000,
            signature_b64: String::new(),
        };
        capink_license::sign_manifest(&mut manifest, &seed).unwrap();
        let man_path = dir.join("manifest.json");
        std::fs::write(&man_path, serde_json::to_string(&manifest).unwrap()).unwrap();
        let policy_defaults = UpdateManifestPolicyOverrides::default();
        let expected_channel = act.update_channel;

        let verified = verify_update_manifest_files(
            &man_path,
            Some(&art_path),
            &pk_hex,
            1_760_000_100,
            expected_channel,
            &policy_defaults,
        )
        .unwrap();
        assert_eq!(verified.version, manifest_version);

        std::fs::write(&art_path, b"corrupted").unwrap();
        assert!(
            verify_update_manifest_files(
                &man_path,
                Some(&art_path),
                &pk_hex,
                1_760_000_100,
                expected_channel,
                &policy_defaults,
            )
            .is_err()
        );

        // The CLI verifier enforces the update policy: a validly signed manifest pointing at a
        // host outside the allowlist, or issued long ago, must be refused.
        std::fs::write(&art_path, art_bytes).unwrap();
        let mut evil = manifest.clone();
        evil.download_url = "https://evil.example/releases/capink-pro.zip".to_owned();
        capink_license::sign_manifest(&mut evil, &seed).unwrap();
        std::fs::write(&man_path, serde_json::to_string(&evil).unwrap()).unwrap();
        let err = verify_update_manifest_files(
            &man_path,
            Some(&art_path),
            &pk_hex,
            1_760_000_100,
            expected_channel,
            &policy_defaults,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("host"), "{err}");
        std::fs::write(&man_path, serde_json::to_string(&manifest).unwrap()).unwrap();
        let stale_now = 1_760_000_000 + capink_license::DEFAULT_MANIFEST_MAX_AGE_SECS + 86_400;
        assert!(
            verify_update_manifest_files(
                &man_path,
                Some(&art_path),
                &pk_hex,
                stale_now,
                expected_channel,
                &policy_defaults,
            )
            .is_err()
        );

        // should_attach_cli_console distinguishes GUI launch flags from CLI commands
        assert!(!should_attach_cli_console(["capink.exe"]));
        assert!(!should_attach_cli_console([
            "capink.exe",
            "--lang",
            "es",
            "--profile=ultra"
        ]));
        assert!(should_attach_cli_console(["capink.exe", "--smoke"]));
        assert!(should_attach_cli_console(["capink.exe", "--help"]));

        // ToggleLoupe & ToggleCameraBubble are blocked under require_auth OSC (MITRE T1125 / screen privacy)
        let mut loupe_cfg = cfg.network.clone();
        loupe_cfg.require_auth = true;
        for blocked_addr in ["/capink/loupe/toggle", "/capink/camera/toggle"] {
            let blocked_osc = OscMessage {
                address: blocked_addr.to_owned(),
                args: vec![],
            }
            .encode();
            assert!(!handle_osc_datagram(
                &blocked_osc,
                &test_engine(),
                &loupe_cfg
            ));
        }

        // Studio Pack remote commands & OSC /capink/keycast work cleanly
        let studio_eng = test_engine();
        assert_eq!(
            apply_remote_command(&studio_eng, RemoteCommand::ToggleCursorHighlight).unwrap(),
            "cursor_highlight=true"
        );
        assert_eq!(
            apply_remote_command(&studio_eng, RemoteCommand::CycleCameraShape).unwrap(),
            "camera_shape=RoundedSquare"
        );
        assert_eq!(
            apply_remote_command(&studio_eng, RemoteCommand::ToggleCameraMirror).unwrap(),
            "camera_mirror=false"
        );
        assert_eq!(
            apply_remote_command(&studio_eng, RemoteCommand::ToggleKeyCastHud).unwrap(),
            "keycast_hud=false"
        );
        assert_eq!(
            apply_remote_command(&studio_eng, RemoteCommand::ToggleKeyCastHud).unwrap(),
            "keycast_hud=true"
        );
        assert_eq!(
            apply_remote_command(&studio_eng, RemoteCommand::CycleKeyCastStyle).unwrap(),
            "keycast_style=GlassPill"
        );
        assert_eq!(
            apply_remote_command(
                &studio_eng,
                RemoteCommand::SetKeyCastStyle {
                    style: capink_core::KeyCastStyle::HighContrast,
                }
            )
            .unwrap(),
            "keycast_style=HighContrast"
        );
        let kc_osc = OscMessage {
            address: "/capink/keycast".to_owned(),
            args: vec![
                OscArg::String("Ctrl+Shift+Z".to_owned()),
                OscArg::String("Redo".to_owned()),
            ],
        }
        .encode();
        assert!(handle_osc_datagram(&kc_osc, &studio_eng, &cfg.network));
        {
            let guard = studio_eng.lock();
            let active: Vec<_> = guard.active_keycaps(current_monotonic_us()).collect();
            assert_eq!(active.len(), 3);
            assert_eq!(active.last().unwrap().keys, "Ctrl+Shift+Z");
            assert_eq!(active.last().unwrap().label, "Redo");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn release_pubkey_ignores_cli_and_env_and_uses_embedded() {
        let embedded = "aa".repeat(32);
        let attacker = "bb".repeat(32);
        // Env override ignored in release mode.
        let got = resolve_pubkey_hex_with(None, Some(&attacker), Some(&embedded), false).unwrap();
        assert_eq!(got.as_deref(), Some(embedded.as_str()));
        // CLI override is rejected outright in release mode.
        assert!(resolve_pubkey_hex_with(Some(&attacker), None, Some(&embedded), false).is_err());
        // No embedded key: fail closed (None).
        assert_eq!(
            resolve_pubkey_hex_with(None, Some(&attacker), None, false).unwrap(),
            None
        );
        // Debug mode keeps the developer override.
        let dbg = resolve_pubkey_hex_with(None, Some(&attacker), Some(&embedded), true).unwrap();
        assert_eq!(dbg.as_deref(), Some(attacker.as_str()));
    }

    #[test]
    fn effective_update_channel_fails_closed_for_unverified_or_invalid_badges() {
        assert_eq!(
            effective_update_channel(
                UpdateChannel::ProAutoUpdate,
                AccountLicenseBadge::ProAutoUpdate
            ),
            UpdateChannel::ProAutoUpdate
        );
        assert_eq!(
            effective_update_channel(UpdateChannel::ProAutoUpdate, AccountLicenseBadge::ProGrace),
            UpdateChannel::ProAutoUpdate
        );
        assert_eq!(
            effective_update_channel(UpdateChannel::ManualOss, AccountLicenseBadge::ProAutoUpdate),
            UpdateChannel::ManualOss
        );
        assert_eq!(
            effective_update_channel(UpdateChannel::ProAutoUpdate, AccountLicenseBadge::OssManual),
            UpdateChannel::ManualOss
        );
        assert_eq!(
            effective_update_channel(UpdateChannel::ProAutoUpdate, AccountLicenseBadge::Invalid),
            UpdateChannel::ManualOss
        );
    }

    #[test]
    fn unverified_config_token_never_yields_pro_badge() {
        let mut cfg = AppConfig::default();
        cfg.account.license_token = "x".to_owned();
        cfg.account.update_channel = UpdateChannel::ProAutoUpdate;
        let report = build_account_status_report(&cfg, None, 1_760_000_000);
        assert_eq!(report.badge, AccountLicenseBadge::OssManual);
        assert_eq!(report.update_channel, UpdateChannel::ManualOss);
        assert_eq!(cfg.account.fallback_badge(), AccountLicenseBadge::OssManual);
        let human = format_account_status_human(&report);
        assert!(human.contains("Update Channel: ManualOss"), "{human}");
        assert!(
            human.contains("no background fetcher in this build"),
            "{human}"
        );
    }

    #[test]
    fn clock_rollback_does_not_revive_expired_license() {
        let seed = [47u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let pk_hex = pk.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let exp = 1_760_000_000u64;
        let payload = LicensePayload {
            license_id: "lic_rollback".to_owned(),
            holder_hash: "sha256:test".to_owned(),
            product: "capink".to_owned(),
            tier: LicenseTier::Personal,
            channels: vec![LicenseChannel::StripeWeb],
            issued_at_unix: 1_700_000_000,
            expires_at_unix: Some(exp),
            offline_grace_days: 14,
        };
        let token = sign_token(&payload, &seed).unwrap();
        let mut cfg = AppConfig::default();
        cfg.account.license_token = token;
        cfg.account.update_channel = UpdateChannel::ProAutoUpdate;

        // Valid before expiry.
        let t0 = cfg.account.observe_time(exp - 10);
        let ok = build_account_status_report(&cfg, Some(&pk_hex), t0);
        assert_eq!(ok.badge, AccountLicenseBadge::ProAutoUpdate);

        // Time moves far past expiry + grace and is recorded.
        let late = cfg.account.observe_time(exp + 20 * 86_400);
        let expired = build_account_status_report(&cfg, Some(&pk_hex), late);
        assert_eq!(expired.badge, AccountLicenseBadge::Invalid);
        assert_eq!(expired.update_channel, UpdateChannel::ManualOss);

        // User rolls the system clock back to just before expiry: floor keeps it expired.
        let rolled = cfg.account.observe_time(exp - 10);
        assert_eq!(rolled, exp + 20 * 86_400);
        let still = build_account_status_report(&cfg, Some(&pk_hex), rolled);
        assert_eq!(still.badge, AccountLicenseBadge::Invalid);
        assert_eq!(still.update_channel, UpdateChannel::ManualOss);
    }

    #[test]
    fn format_unix_utc_renders_known_and_leap_dates() {
        assert_eq!(format_unix_utc(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(format_unix_utc(1_760_000_000), "2025-10-09 08:53:20 UTC");
        assert_eq!(format_unix_utc(1_709_164_800), "2024-02-29 00:00:00 UTC");
    }

    #[test]
    fn account_status_human_reports_tier_grace_and_expiry_without_leaking_token() {
        let seed = [53u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let pk_hex = pk.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let exp = 1_760_000_000u64;
        let payload = LicensePayload {
            license_id: "lic_status_human".to_owned(),
            holder_hash: "sha256:test".to_owned(),
            product: "capink".to_owned(),
            tier: LicenseTier::AllPlatformsBundle,
            channels: vec![LicenseChannel::StripeWeb],
            issued_at_unix: 1_700_000_000,
            expires_at_unix: Some(exp),
            offline_grace_days: 14,
        };
        let token = sign_token(&payload, &seed).unwrap();
        let mut cfg = AppConfig::default();
        cfg.account.license_token = token.clone();
        cfg.account.email = "alice.dev@example.com".to_owned();
        cfg.account.update_channel = UpdateChannel::ProAutoUpdate;

        // Active (not yet expired): tier, "In Grace Period: no", formatted UTC expiry.
        let active = build_account_status_report(&cfg, Some(&pk_hex), exp - 10);
        assert_eq!(active.tier, Some(LicenseTier::AllPlatformsBundle));
        assert!(!active.in_grace_period);
        assert_eq!(active.expires_at_unix, Some(exp));
        let human = format_account_status_human(&active);
        assert!(human.contains("Status: ProAutoUpdate"), "{human}");
        assert!(human.contains("Tier: AllPlatformsBundle"), "{human}");
        assert!(human.contains("In Grace Period: no"), "{human}");
        assert!(
            human.contains("Expires At: 2025-10-09 08:53:20 UTC"),
            "{human}"
        );
        assert!(
            human.contains("Account Email: al***@example.com"),
            "{human}"
        );
        assert!(human.contains("Token Configured: true"), "{human}");
        assert!(!human.contains(&token), "raw token leaked in human output");
        assert!(!human.contains("alice.dev@example.com"));

        // JSON stays backwards compatible (existing keys keep their values) and adds expiry,
        // still without leaking the raw token or full email.
        let json = serde_json::to_value(&active).unwrap();
        for key in [
            "badge",
            "tier",
            "update_channel",
            "auto_check_updates",
            "masked_email",
            "token_configured",
            "in_grace_period",
            "expires_at_unix",
        ] {
            assert!(json.get(key).is_some(), "missing JSON key {key}");
        }
        assert_eq!(json["tier"], serde_json::json!("AllPlatformsBundle"));
        assert_eq!(json["masked_email"], serde_json::json!("al***@example.com"));
        assert_eq!(json["in_grace_period"], serde_json::json!(false));
        assert_eq!(json["expires_at_unix"], serde_json::json!(exp));
        let json_text = serde_json::to_string(&active).unwrap();
        assert!(!json_text.contains(&token));
        assert!(!json_text.contains("alice.dev@example.com"));

        // Inside offline grace window: explicit grace indicator yes + ProGrace status.
        let grace = build_account_status_report(&cfg, Some(&pk_hex), exp + 86_400);
        assert!(grace.in_grace_period);
        assert_eq!(grace.expires_at_unix, Some(exp));
        let grace_human = format_account_status_human(&grace);
        assert!(grace_human.contains("Status: ProGrace"), "{grace_human}");
        assert!(
            grace_human.contains("Tier: AllPlatformsBundle"),
            "{grace_human}"
        );
        assert!(
            grace_human.contains("In Grace Period: yes"),
            "{grace_human}"
        );
        assert!(
            grace_human.contains("Expires At: 2025-10-09 08:53:20 UTC"),
            "{grace_human}"
        );
        assert!(!grace_human.contains(&token));
    }

    #[test]
    fn account_status_human_handles_perpetual_and_missing_license_gracefully() {
        // Perpetual license: tier shown, no grace, explicit "never (perpetual)" expiry.
        let seed = [59u8; 32];
        let pk = public_key_from_seed(&seed).unwrap();
        let pk_hex = pk.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let payload = LicensePayload {
            license_id: "lic_status_perpetual".to_owned(),
            holder_hash: "sha256:test".to_owned(),
            product: "capink".to_owned(),
            tier: LicenseTier::Team5Seats,
            channels: vec![LicenseChannel::StripeWeb],
            issued_at_unix: 1_700_000_000,
            expires_at_unix: None,
            offline_grace_days: 14,
        };
        let token = sign_token(&payload, &seed).unwrap();
        let mut cfg = AppConfig::default();
        cfg.account.license_token = token.clone();
        let perpetual = build_account_status_report(&cfg, Some(&pk_hex), 1_760_000_000);
        assert_eq!(perpetual.tier, Some(LicenseTier::Team5Seats));
        assert_eq!(perpetual.expires_at_unix, None);
        let human = format_account_status_human(&perpetual);
        assert!(human.contains("Tier: Team5Seats"), "{human}");
        assert!(human.contains("In Grace Period: no"), "{human}");
        assert!(human.contains("Expires At: never (perpetual)"), "{human}");
        assert!(!human.contains(&token));
        let json = serde_json::to_value(&perpetual).unwrap();
        assert_eq!(json["expires_at_unix"], serde_json::Value::Null);

        // No token/email configured: no panic, explicit placeholders, never a bogus expiry.
        let empty = build_account_status_report(&AppConfig::default(), None, 1_760_000_000);
        assert_eq!(empty.tier, None);
        let empty_human = format_account_status_human(&empty);
        assert!(empty_human.contains("Status: OssManual"), "{empty_human}");
        assert!(empty_human.contains("Tier: (none)"), "{empty_human}");
        assert!(empty_human.contains("In Grace Period: no"), "{empty_human}");
        assert!(
            empty_human.contains("Expires At: unknown (no verified license)"),
            "{empty_human}"
        );
        assert!(
            empty_human.contains("Account Email: (none)"),
            "{empty_human}"
        );
        assert!(
            empty_human.contains("Token Configured: false"),
            "{empty_human}"
        );
    }

    #[test]
    fn tcp_rejection_releases_limiters_mutex_before_response() {
        let eng = test_engine();
        let long_win = Duration::from_secs(60);
        let net_cfg = NetworkControlConfig {
            require_auth: false,
            ..Default::default()
        };

        // 1. Pre-read global rate limit rejection must NOT hold limiters mutex during finish_control_response linger.
        let global_limiters = Arc::new(Mutex::new(ControlLimiters::with_windows(
            long_win, long_win, long_win,
        )));
        {
            let mut lim = global_limiters.lock();
            let now = Instant::now();
            while lim.global_tcp.allow(now) {}
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let cli = TcpStream::connect(addr).unwrap();
        let (srv, _) = listener.accept().unwrap();
        let eng_clone = Arc::clone(&eng);
        let cfg_clone = net_cfg.clone();
        let lim_clone = Arc::clone(&global_limiters);
        let handle = std::thread::spawn(move || {
            handle_tcp_connection_with_limiters(srv, &eng_clone, &cfg_clone, &lim_clone);
        });
        // Wait inside the 50 ms lingering read loop (client never shuts down write half).
        std::thread::sleep(Duration::from_millis(12));
        let free_during_preread_reject = global_limiters.try_lock().is_some();
        drop(cli);
        handle.join().unwrap();
        assert!(
            free_during_preread_reject,
            "limiters mutex must not be held during pre-read finish_control_response"
        );

        // 2. Side-effect cooldown rejection must NOT hold limiters mutex during finish_control_response linger.
        let cooldown_limiters = Arc::new(Mutex::new(ControlLimiters::with_windows(
            long_win, long_win, long_win,
        )));
        {
            let mut lim = cooldown_limiters.lock();
            let now = Instant::now();
            while lim.side_effect_cooldown.allow(now) {}
        }
        let listener2 = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let mut cli2 = TcpStream::connect(addr2).unwrap();
        cli2.write_all(
            br#"{"id":1,"command":"ToggleFreezeZoom"}
"#,
        )
        .unwrap();
        cli2.flush().unwrap();
        let (srv2, _) = listener2.accept().unwrap();
        let eng_clone2 = Arc::clone(&eng);
        let cfg_clone2 = net_cfg.clone();
        let lim_clone2 = Arc::clone(&cooldown_limiters);
        let handle2 = std::thread::spawn(move || {
            handle_tcp_connection_with_limiters(srv2, &eng_clone2, &cfg_clone2, &lim_clone2);
        });
        std::thread::sleep(Duration::from_millis(12));
        let free_during_cooldown_reject = cooldown_limiters.try_lock().is_some();
        let mut reply = String::new();
        cli2.read_to_string(&mut reply).unwrap();
        drop(cli2);
        handle2.join().unwrap();
        assert!(
            reply.contains("cooldown active"),
            "the request must take the cooldown branch, got {reply}"
        );
        assert!(
            free_during_cooldown_reject,
            "limiters mutex must not be held during side-effect cooldown finish_control_response"
        );
    }
}
