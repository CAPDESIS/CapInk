use flate2::read::DeflateDecoder;
use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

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

fn capink_bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_capink"))
}

fn inflate_zip_text_entries(zip: &[u8]) -> BTreeMap<String, String> {
    let mut cursor = 0usize;
    let mut entries = BTreeMap::new();
    while cursor + 30 <= zip.len() && &zip[cursor..cursor + 4] == b"PK\x03\x04" {
        let method = u16::from_le_bytes(zip[cursor + 8..cursor + 10].try_into().unwrap());
        assert_eq!(method, 8, "expected deflate method 8");
        let comp_size =
            u32::from_le_bytes(zip[cursor + 18..cursor + 22].try_into().unwrap()) as usize;
        let name_len =
            u16::from_le_bytes(zip[cursor + 26..cursor + 28].try_into().unwrap()) as usize;
        let extra_len =
            u16::from_le_bytes(zip[cursor + 28..cursor + 30].try_into().unwrap()) as usize;
        let name_start = cursor + 30;
        let data_start = name_start + name_len + extra_len;
        let data_end = data_start + comp_size;
        assert!(data_end <= zip.len(), "truncated zip local entry");
        let name = std::str::from_utf8(&zip[name_start..name_start + name_len])
            .unwrap()
            .to_owned();
        let mut decoder = DeflateDecoder::new(&zip[data_start..data_end]);
        let mut text = String::new();
        decoder.read_to_string(&mut text).unwrap();
        entries.insert(name, text);
        cursor = data_end;
    }
    entries
}

#[test]
fn cli_check_env_json_outputs_valid_capabilities() {
    let out = capink_bin()
        .args(["--check-env", "--json"])
        .output()
        .expect("failed to execute capink --check-env --json");
    assert!(
        out.status.success(),
        "status={}, stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert!(!v["os"].as_str().unwrap_or_default().is_empty());
    assert!(v["monitors"].as_array().is_some_and(|m| !m.is_empty()));
    assert!(!v["gpu_backend"].as_str().unwrap_or_default().is_empty());
    assert!(
        v["hardware"]["logical_cores"]
            .as_u64()
            .is_some_and(|c| c >= 1)
    );
    assert!(
        v["recommendation"]["max_worker_threads"]
            .as_u64()
            .is_some_and(|t| t >= 1)
    );
    assert!(
        !v["recommendation"]["effective"]
            .as_str()
            .unwrap_or_default()
            .is_empty()
    );

    let out_override = capink_bin()
        .args([
            "--profile",
            "ultra",
            "--lang",
            "es",
            "--theme",
            "light",
            "--monitor",
            "all",
            "--check-env",
            "--json",
        ])
        .output()
        .expect("failed to execute capink --profile ultra --check-env --json");
    assert!(out_override.status.success());
    let v_ov: serde_json::Value =
        serde_json::from_str(&String::from_utf8(out_override.stdout).unwrap()).unwrap();
    assert_eq!(v_ov["recommendation"]["effective"].as_str(), Some("Ultra"));
}

#[test]
fn cli_check_env_text_outputs_header() {
    let out = capink_bin()
        .arg("--check-env")
        .output()
        .expect("failed to execute capink --check-env");
    assert!(
        out.status.success(),
        "status={}, stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("CapInk Environment Check:"));
}

#[test]
fn cli_diag_zip_scrubs_config_tokens_and_rolling_logs() {
    let tmp = TempDirGuard::new("capink_cli_diag_zip");
    let cfg_path = tmp.0.join("config.json");
    let log_dir = tmp.0.join("logs");
    let zip_path = tmp.0.join("diag.zip");
    std::fs::create_dir_all(&log_dir).unwrap();

    let mut cfg = capink_core::AppConfig::default();
    cfg.network.auth_token = "cli-secret-token-999".to_owned();
    cfg.save_atomic(&cfg_path).unwrap();

    std::fs::write(
        log_dir.join("capink-2026-12-06.log"),
        "[INFO] loaded C:\\Users\\secretuser999\\Desktop\\notes.txt for secretuser999@example.com token=CAPINK1.deadbeefcafe.1234567890\n",
    )
    .unwrap();

    let out = capink_bin()
        .arg("--diag-zip")
        .arg(&zip_path)
        .arg("--config")
        .arg(&cfg_path)
        .output()
        .expect("failed to execute capink --diag-zip");
    assert!(
        out.status.success(),
        "status={}, stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(zip_path.exists());

    let raw_zip = std::fs::read(&zip_path).unwrap();
    let entries = inflate_zip_text_entries(&raw_zip);
    assert_eq!(entries.len(), 4);

    let raw_zip_lossy = String::from_utf8_lossy(&raw_zip);
    assert!(!raw_zip_lossy.contains("cli-secret-token-999"));

    for (name, txt) in &entries {
        for secret in [
            "cli-secret-token-999",
            "secretuser999",
            "secretuser999@example.com",
            "CAPINK1.deadbeefcafe",
        ] {
            assert!(
                !txt.contains(secret),
                "secret {secret:?} leaked into diag zip entry {name}"
            );
        }
    }
    assert!(entries["settings.json"].contains("<REDACTED>"));
}

#[test]
fn cli_diag_zip_failure_exits_nonzero_and_logs_scrubbed_error() {
    let tmp = TempDirGuard::new("capink_cli_diag_zip_failure");
    let cfg_path = tmp.0.join("config.json");
    let log_dir = tmp.0.join("logs");
    // Existing regular file as parent makes the destination fail even for privileged users.
    let blocker = tmp.0.join("unwritable-secretuser999@example.com");
    std::fs::write(&blocker, b"not a directory").unwrap();
    let zip_path = blocker.join("diag.zip");

    let out = capink_bin()
        .arg("--diag-zip")
        .arg(&zip_path)
        .arg("--config")
        .arg(&cfg_path)
        .output()
        .expect("failed to execute capink --diag-zip");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "diag zip failure must exit non-zero, status={}, stderr={stderr}",
        out.status
    );
    assert!(
        stderr.contains("I/O failure"),
        "diag zip failure must still report an error on stderr, got: {stderr}"
    );
    assert!(!zip_path.exists(), "failed export must not leave diag.zip");

    let mut log_files: Vec<_> = std::fs::read_dir(&log_dir)
        .expect("diag zip failure must keep log directory readable")
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("capink-") && name.ends_with(".log"))
        })
        .collect();
    log_files.sort();
    assert_eq!(
        log_files.len(),
        1,
        "diag zip failure must be persisted in a rolling log file: {log_files:?}"
    );
    let log_txt = std::fs::read_to_string(&log_files[0]).unwrap();
    assert!(
        log_txt.contains("[ERROR]"),
        "missing ERROR level: {log_txt}"
    );
    assert!(
        log_txt.contains("Failed to export diag zip"),
        "missing failure entry: {log_txt}"
    );
    assert!(
        log_txt.contains("I/O failure"),
        "missing I/O error detail: {log_txt}"
    );
    assert!(
        !log_txt.contains("secretuser999@example.com"),
        "sensitive destination path leaked into rolling log: {log_txt}"
    );
    // On Windows the temp dir lives under a home path, so the home-path redactor may consume the
    // destination (including the email) as <USER> before the email scrubber runs.
    assert!(
        log_txt.contains("<EMAIL>") || log_txt.contains("<USER>"),
        "scrubbed destination marker missing: {log_txt}"
    );
}

#[test]
fn cli_smoke_json_passes_all_checks() {
    let out = capink_bin()
        .args(["--smoke", "--json"])
        .output()
        .expect("failed to execute capink --smoke --json");
    assert!(
        out.status.success(),
        "status={}, stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    let v: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(v["passed"].as_bool(), Some(true));
    let checks = v["checks"].as_array().unwrap();
    assert_eq!(checks.len(), 13);
    assert!(checks.iter().all(|c| c[1].as_bool() == Some(true)));

    let out_full = capink_bin()
        .args(["--smoke", "--bench", "--json"])
        .output()
        .expect("failed to execute capink --smoke --bench --json");
    assert!(
        out_full.status.success(),
        "status={}, stderr={}",
        out_full.status,
        String::from_utf8_lossy(&out_full.stderr)
    );
    let stdout_full = String::from_utf8(out_full.stdout).unwrap();
    let v_full: serde_json::Value = serde_json::from_str(&stdout_full).unwrap();
    assert_eq!(v_full["passed"].as_bool(), Some(true));
    let checks_full = v_full["checks"].as_array().unwrap();
    assert_eq!(checks_full.len(), 14);
    assert!(checks_full.iter().all(|c| c[1].as_bool() == Some(true)));
}

#[test]
fn cli_smoke_text_prints_pass_markers() {
    let out = capink_bin()
        .arg("--smoke")
        .output()
        .expect("failed to execute capink --smoke");
    assert!(
        out.status.success(),
        "status={}, stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("[PASS]"));
}

#[test]
fn cli_bench_text_prints_percentiles() {
    let out = capink_bin()
        .arg("--bench")
        .output()
        .expect("failed to execute capink --bench");
    assert!(
        out.status.success(),
        "status={}, stderr={}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert!(stdout.contains("[BENCH] p50="));
}

#[test]
fn cli_account_status_human_and_json_show_tier_grace_expiry_without_token() {
    use capink_license::{
        LicenseChannel, LicensePayload, LicenseTier, public_key_from_seed, sign_token,
    };

    let tmp = TempDirGuard::new("capink_cli_account_status");
    let cfg_path = tmp.0.join("config.json");
    let seed = [61u8; 32];
    let pk = public_key_from_seed(&seed).unwrap();
    let pk_hex = pk.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let exp = 3_000_000_000u64; // 2065-01-24 05:20:00 UTC, safely after the wall clock.
    let payload = LicensePayload {
        license_id: "lic_cli_status".to_owned(),
        holder_hash: "sha256:test".to_owned(),
        product: "capink".to_owned(),
        tier: LicenseTier::Personal,
        channels: vec![LicenseChannel::StripeWeb],
        issued_at_unix: 1_700_000_000,
        expires_at_unix: Some(exp),
        offline_grace_days: 14,
    };
    let token = sign_token(&payload, &seed).unwrap();
    let mut cfg = capink_core::AppConfig::default();
    cfg.account.license_token = token.clone();
    cfg.account.email = "alice.dev@example.com".to_owned();
    cfg.account.update_channel = capink_core::UpdateChannel::ProAutoUpdate;
    cfg.save_atomic(&cfg_path).unwrap();

    let run = |extra: &[&str]| {
        let out = capink_bin()
            .arg("--account-status")
            .arg("--config")
            .arg(&cfg_path)
            .args(["--pubkey-hex", &pk_hex])
            .args(extra)
            .output()
            .expect("failed to execute capink --account-status");
        assert!(
            out.status.success(),
            "status={}, stderr={}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    };

    // Active license: human output shows tier, explicit non-grace indicator and UTC expiry.
    let human = run(&[]);
    // That run also seals the token a previous version left in the clear.
    #[cfg(windows)]
    assert!(!std::fs::read_to_string(&cfg_path).unwrap().contains(&token));
    assert!(human.contains("Status: ProAutoUpdate"), "{human}");
    assert!(human.contains("Tier: Personal"), "{human}");
    assert!(human.contains("In Grace Period: no"), "{human}");
    assert!(
        human.contains("Expires At: 2065-01-24 05:20:00 UTC"),
        "{human}"
    );
    assert!(
        human.contains("Account Email: al***@example.com"),
        "{human}"
    );
    assert!(!human.contains(&token), "raw token leaked in human output");
    assert!(!human.contains("alice.dev@example.com"));

    // JSON keeps the existing keys and adds the verified expiry without leaking secrets.
    let json_text = run(&["--json"]);
    let json: serde_json::Value = serde_json::from_str(&json_text).unwrap();
    assert_eq!(json["badge"], serde_json::json!("ProAutoUpdate"));
    assert_eq!(json["tier"], serde_json::json!("Personal"));
    assert_eq!(json["in_grace_period"], serde_json::json!(false));
    assert_eq!(json["expires_at_unix"], serde_json::json!(exp));
    assert_eq!(json["masked_email"], serde_json::json!("al***@example.com"));
    assert_eq!(json["update_channel"], serde_json::json!("ProAutoUpdate"));
    assert_eq!(json["auto_check_updates"], serde_json::json!(true));
    assert_eq!(json["token_configured"], serde_json::json!(true));
    assert!(!json_text.contains(&token));
    assert!(!json_text.contains("alice.dev@example.com"));

    // Persisted clock floor past expiry puts the same license in offline grace.
    cfg.account.last_seen_unix = exp + 86_400;
    cfg.save_atomic(&cfg_path).unwrap();
    let grace_human = run(&[]);
    assert!(grace_human.contains("Status: ProGrace"), "{grace_human}");
    assert!(grace_human.contains("Tier: Personal"), "{grace_human}");
    assert!(
        grace_human.contains("In Grace Period: yes"),
        "{grace_human}"
    );
    assert!(
        grace_human.contains("Expires At: 2065-01-24 05:20:00 UTC"),
        "{grace_human}"
    );
    assert!(!grace_human.contains(&token));
}

#[test]
fn cli_verify_update_manifest_fails_closed_to_manual_oss_without_verified_license() {
    use capink_license::{
        LicenseChannel, LicensePayload, LicenseTier, SignedUpdateManifest, public_key_from_seed,
        sign_manifest, sign_token,
    };

    let tmp = TempDirGuard::new("capink_cli_update_channel_failclosed");
    let cfg_path = tmp.0.join("config.json");
    let manifest_path = tmp.0.join("manifest.json");
    let seed = [73u8; 32];
    let pk = public_key_from_seed(&seed).unwrap();
    let pk_hex = pk.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();

    let payload = LicensePayload {
        license_id: "lic_cli_channel".to_owned(),
        holder_hash: "sha256:test".to_owned(),
        product: "capink".to_owned(),
        tier: LicenseTier::Personal,
        channels: vec![LicenseChannel::StripeWeb],
        issued_at_unix: now_unix.saturating_sub(60),
        expires_at_unix: Some(now_unix + 3_600),
        offline_grace_days: 7,
    };
    let token = sign_token(&payload, &seed).unwrap();
    let mut cfg = capink_core::AppConfig::default();
    cfg.account.license_token = token;
    cfg.account.update_channel = capink_core::UpdateChannel::ProAutoUpdate;
    cfg.save_atomic(&cfg_path).unwrap();

    let version = env!("CARGO_PKG_VERSION");
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let mut manifest = SignedUpdateManifest {
        version: version.to_owned(),
        channel: "pro-auto-update".to_owned(),
        platform,
        artifact_name: "capink-pro.zip".to_owned(),
        sha256_hex: "0".repeat(64),
        download_url: format!("https://capink.pro/releases/v{version}/capink-pro.zip"),
        issued_at_unix: now_unix.saturating_sub(30),
        signature_b64: String::new(),
    };
    sign_manifest(&mut manifest, &seed).unwrap();
    std::fs::write(&manifest_path, serde_json::to_string(&manifest).unwrap()).unwrap();

    // Without a verifying license key, config.account.update_channel=ProAutoUpdate must fail
    // closed to manual-oss for both --account-status and --verify-update-manifest.
    let status_out = capink_bin()
        .arg("--account-status")
        .arg("--config")
        .arg(&cfg_path)
        .env_remove("CAPINK_LICENSE_PUBKEY_HEX")
        .output()
        .expect("run --account-status without license key");
    assert!(status_out.status.success());
    let status_stdout = String::from_utf8(status_out.stdout).unwrap();
    assert!(
        status_stdout.contains("Update Channel: ManualOss"),
        "{status_stdout}"
    );
    assert!(
        status_stdout.contains("no background fetcher in this build"),
        "{status_stdout}"
    );

    let unverified_out = capink_bin()
        .arg("--verify-update-manifest")
        .arg(&manifest_path)
        .arg("--config")
        .arg(&cfg_path)
        .args(["--pubkey-hex", &pk_hex])
        .env_remove("CAPINK_LICENSE_PUBKEY_HEX")
        .output()
        .expect("run --verify-update-manifest without license key");
    assert!(
        !unverified_out.status.success(),
        "unverified token must not allow pro-auto-update channel by default"
    );
    let stderr = String::from_utf8_lossy(&unverified_out.stderr);
    assert!(stderr.contains("channel"), "unexpected stderr: {stderr}");

    // Explicit --channel override remains available for offline cross-channel audits.
    let override_out = capink_bin()
        .arg("--verify-update-manifest")
        .arg(&manifest_path)
        .arg("--config")
        .arg(&cfg_path)
        .args(["--pubkey-hex", &pk_hex, "--channel", "pro-auto-update"])
        .env_remove("CAPINK_LICENSE_PUBKEY_HEX")
        .output()
        .expect("run --verify-update-manifest with explicit --channel");
    assert!(
        override_out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&override_out.stderr)
    );

    // With a valid license key matching the stored token, pro-auto-update succeeds by default.
    let verified_out = capink_bin()
        .arg("--verify-update-manifest")
        .arg(&manifest_path)
        .arg("--config")
        .arg(&cfg_path)
        .args(["--pubkey-hex", &pk_hex])
        .env("CAPINK_LICENSE_PUBKEY_HEX", &pk_hex)
        .output()
        .expect("run --verify-update-manifest with verified license");
    assert!(
        verified_out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&verified_out.stderr)
    );
}

#[cfg(target_os = "windows")]
#[test]
fn windows_exe_is_gui_subsystem_with_embedded_icon_and_manifest() {
    let bytes = std::fs::read(env!("CARGO_BIN_EXE_capink")).expect("read built capink.exe");
    assert!(
        bytes.len() > 0x40 && &bytes[0..2] == b"MZ",
        "missing MZ header"
    );

    let pe_off = u32::from_le_bytes(bytes[0x3C..0x40].try_into().unwrap()) as usize;
    assert_eq!(
        &bytes[pe_off..pe_off + 4],
        b"PE\0\0",
        "missing PE signature"
    );

    let coff_off = pe_off + 4;
    let num_sections =
        u16::from_le_bytes(bytes[coff_off + 2..coff_off + 4].try_into().unwrap()) as usize;
    let opt_size =
        u16::from_le_bytes(bytes[coff_off + 16..coff_off + 18].try_into().unwrap()) as usize;
    let opt_off = coff_off + 20;
    let magic = u16::from_le_bytes(bytes[opt_off..opt_off + 2].try_into().unwrap());
    assert!(
        magic == 0x10B || magic == 0x20B,
        "unexpected PE optional header magic: {magic:#x}"
    );
    let subsystem = u16::from_le_bytes(bytes[opt_off + 68..opt_off + 70].try_into().unwrap());
    assert_eq!(
        subsystem, 2,
        "capink.exe must use IMAGE_SUBSYSTEM_WINDOWS_GUI (2), got {subsystem}"
    );

    let sec_table_off = opt_off + opt_size;
    let mut rsrc_raw_off = None;
    for i in 0..num_sections {
        let s_off = sec_table_off + i * 40;
        let name = &bytes[s_off..s_off + 8];
        if name.starts_with(b".rsrc\0") {
            let raw_ptr =
                u32::from_le_bytes(bytes[s_off + 20..s_off + 24].try_into().unwrap()) as usize;
            rsrc_raw_off = Some(raw_ptr);
            break;
        }
    }
    let rsrc = rsrc_raw_off.expect(".rsrc section missing from capink.exe");
    let named_entries =
        u16::from_le_bytes(bytes[rsrc + 12..rsrc + 14].try_into().unwrap()) as usize;
    let id_entries = u16::from_le_bytes(bytes[rsrc + 14..rsrc + 16].try_into().unwrap()) as usize;

    let mut type_ids = Vec::new();
    for i in 0..(named_entries + id_entries) {
        let e_off = rsrc + 16 + i * 8;
        let name_or_id = u32::from_le_bytes(bytes[e_off..e_off + 4].try_into().unwrap());
        if (name_or_id & 0x8000_0000) == 0 {
            type_ids.push(name_or_id);
        }
    }
    for required in [3u32, 14, 16, 24] {
        assert!(
            type_ids.contains(&required),
            "missing Win32 resource type ID {required} in .rsrc root directory: {type_ids:?}"
        );
    }
}
