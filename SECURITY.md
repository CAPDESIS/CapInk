# Security Policy

## Supported Versions

Only the current release branch is actively supported with security updates:

| Version | Supported |
|---|---|
| `0.2.x` | Yes |
| `< 0.2.0` | No |

## Reporting a Vulnerability

Please report security vulnerabilities **privately** instead of opening a public GitHub issue:

- **Preferred (GitHub Private Vulnerability Reporting):** [https://github.com/CAPDESIS/CapInk/security/advisories/new](https://github.com/CAPDESIS/CapInk/security/advisories/new)
- **Email:** `security@capdesis.com`

Include reproduction steps, affected OS/architecture/version, and potential impact. Maintainers acknowledge reports within **48 hours** and coordinate responsible disclosure once a fix is verified.

## Security Architecture & Privacy Guarantees

### `diag.zip` Diagnostics Privacy (`capink-diag`)

Diagnostic archives generated via `capink --diag-zip` (or the system tray) pass through `capink_diag::scrub_sensitive` before archiving:

- **User home paths redacted:** Windows (`:\Users\<name>`, `:\\Users\\<name>`, `:/users/<name>`) and Unix (`/home/<name>`, `/Users/<name>`) paths are scrubbed to `<USER>`.
- **Email addresses redacted:** Valid email addresses are scrubbed to `<EMAIL>`.
- **License tokens redacted:** `CAPINK1.*` tokens are scrubbed to `CAPINK1.<REDACTED>`.
- **Control-plane auth tokens redacted:** `AppConfig.network.auth_token` is replaced with `<REDACTED>` in diagnostic snapshots.
- **Zero raw content logging:** CapInk never writes pointer coordinates, stroke payloads, or screen captures into telemetry logs or `diag.zip`.

### Cryptographic, Protocol & Sanitization Boundaries

- **Ed25519 Offline Licensing (`capink-license`, `#![forbid(unsafe_code)]`):** Constant-time pure-Rust RFC 8032 Ed25519 verification (`subtle` / `zeroize`) with canonical scalar checks and explicit small-order torsion point rejection.
- **SVG Sticker Sanitizer (`capink-protocol`, `#![forbid(unsafe_code)]`):** Strict XML-AST allowlist rejecting `<script>`, `on*` event handlers, `<foreignObject>`, external URIs, and malformed XML.
- **Local Control Plane (`capink-protocol` + `apps/desktop` + Stream Deck bridge):** TCP JSON-RPC (`127.0.0.1:9002`) and OSC 1.0 UDP (`127.0.0.1:9001`) listeners are disabled by default, bind to loopback by default, and enforce frame size limits (`MAX_RESPONSE_BYTES` / packet ceilings) plus request rate limiting. When `require_auth: true` (default), TCP JSON-RPC enforces constant-time SHA-256 `auth_token` checks, unauthenticated side-effect OSC commands (`ExportPdf`, `ScreenshotClipboard`, `SaveSnapshotPng`, `ToggleToolbarCapture`, `ToggleFreezeZoom`, `ToggleLoupe`, and `ToggleCameraBubble`) are rejected, and the Stream Deck bridge refuses to transmit `auth_token` to non-loopback hosts without explicit `allowRemote` opt-in.
- **OS & Binary Hardening:** Windows startup restricts DLL resolution via `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` and loads `Wintab32.dll` exclusively from `System32` (`LOAD_LIBRARY_SEARCH_SYSTEM32`), avoiding global keyboard hook / keylogger APIs (`SetWindowsHookEx`, `GetAsyncKeyState`, `GetKeyboardState`, `RegisterRawInputDevices`, `GetRawInputData`). Release builds apply MSVC Control Flow Guard (`/guard:cf`) + CET Shadow Stack (`/CETCOMPAT`) on Windows and Full RELRO (`-Wl,-z,relro,-z,now`) on Linux.
- **CI/CD Supply-Chain & CVE Gates:** Pull requests and pushes to `main` run `gitleaks` (verified against a pinned SHA-256 checksum using `.gitleaks.toml`), `cargo audit`, `npm audit --audit-level=moderate`, a MITRE T1056.001 keylogger API guard, and `cargo-llvm-cov` `--fail-under-lines 85` line coverage gates on Linux, Windows, and macOS (`ubuntu-latest`, `windows-latest`, `macos-latest`), with per-module floors: Windows `windows/overlay.rs` `>= 65%` and `windows/camera.rs` `>= 60%`; macOS `capink-platform/src/macos.rs` `>= 85%`. Releases ship `Cargo.lock` and `package-lock.json` alongside `SHA256SUMS.txt`.
- **Web Landing (`capink.pro`):** Enforces a strict `<meta http-equiv="Content-Security-Policy">` + `_headers` policy (`default-src 'self'; script-src 'self'; connect-src 'none'; object-src 'none'; form-action 'none'; upgrade-insecure-requests`), `Referrer-Policy` (`strict-origin-when-cross-origin`), and input length bounds (`maxlength="80"`).

## Compliance Mapping

See [Security Compliance Mapping (`docs/SECURITY_COMPLIANCE.md`)](docs/SECURITY_COMPLIANCE.md) for detailed mappings to **NIST SP 800-218 (SSDF)**, **MITRE ATT&CK**, **OWASP Top 10 / ASVS & API Top 10**, and Hostinger `.htaccess` HTTP response header hardening.
