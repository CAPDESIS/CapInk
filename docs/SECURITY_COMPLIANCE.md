# CapInk Security & Compliance Mapping

This document maps CapInk's implemented technical controls across desktop, protocol, plugin, CI/CD, and web surfaces to **NIST SP 800-218 (SSDF)**, **MITRE ATT&CK**, and **OWASP Top 10 / ASVS / API Security Top 10**, and provides edge HTTP header hardening for `capink.pro`.

---

## 1. NIST SP 800-218 (SSDF) Mapping

| SSDF Practice | Description | CapInk Control & Evidence |
|---|---|---|
| **PO.3** | Implement supporting toolchains for reproducible, automated security checks | `.github/workflows/ci.yml` enforces `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --locked`, `cargo-llvm-cov` (`--fail-under-lines 85` on Linux, Windows & macOS via `ubuntu-latest`, `windows-latest`, and `macos-latest`, plus per-module floors: Windows `windows/overlay.rs` `>= 65%` and `windows/camera.rs` `>= 60%`; macOS `capink-platform/src/macos.rs` `>= 85%`), `gitleaks` (pinned SHA-256), `cargo audit`, and `npm audit --audit-level=moderate`. |
| **PS.1** | Protect all forms of code from unauthorized access and tampering | Branch CI gates on `main`, pinned release tool checksums (`gitleaks_8.30.1_linux_x64.tar.gz` verified via hardcoded SHA-256), and `permissions: contents: read` by default across workflows. |
| **PS.2** | Provide a mechanism for verifying software release integrity | `.github/workflows/release.yml` publishes per-asset `.sha256` digests, a combined `SHA256SUMS.txt`, and locked dependency manifests (`Cargo.lock`, `package-lock.json`). |
| **PW.4** | Reuse existing, well-secured software components and memory-safe boundaries | `#![forbid(unsafe_code)]` enforced on `capink-core`, `capink-license`, `capink-protocol`, and `capink-diag`; pure-Rust RFC 8032 Ed25519 verification (`subtle`, `zeroize`); banned heavy-crate exclusion (`tokio`, `winit`, `egui`, `tracing-subscriber`). |
| **PW.7** | Review and analyze human-readable code to identify vulnerabilities and verify compliance | Automated `clippy -D warnings`, C11 FFI header syntax verification (`cc -std=c11 -Wall -Wextra -Werror -fsyntax-only`), and CI MITRE `T1056.001` API guard preventing global keyboard hook regressions. |
| **PW.8** | Configure compilation and build processes to improve executable security | MSVC Control Flow Guard (`/guard:cf`) on Windows; CET Shadow Stack (`/CETCOMPAT`) on Windows x86_64 only (`x86_64-pc-windows-msvc`, [`.cargo/config.toml`](../.cargo/config.toml)); the published `windows-arm64` asset `capink-windows-arm64.exe` (`aarch64-pc-windows-msvc`, [`.github/workflows/release.yml`](../.github/workflows/release.yml)) uses Control Flow Guard only and is built without `/CETCOMPAT` (MSVC's `/CETCOMPAT` linker option applies only to x64); Full RELRO (`-Wl,-z,relro,-z,now`) on Linux; Windows DLL hardening via `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`. |
| **RV.1** | Identify and confirm vulnerabilities on an ongoing basis | Continuous CVE scanning via `cargo audit` and `npm audit --audit-level=moderate` on every `ci.yml` run (pushes and pull requests to `main`); site deployments (`deploy-site.yml`) run `npm audit` again, not `cargo audit`. Private GitHub Security Advisories (`SECURITY.md`). |

---

## 2. MITRE ATT&CK Mapping

| Technique ID | Technique Name | CapInk Mitigation |
|---|---|---|
| **T1574.001** | Hijack Execution Flow: DLL Search Order Hijacking | Windows initialization enforces `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`, and dynamic tablet loading uses `LoadLibraryExW("Wintab32.dll", ..., LOAD_LIBRARY_SEARCH_SYSTEM32)`. |
| **T1056.001** | Input Capture: Keylogging | CapInk uses scoped `RegisterHotKey` registrations rather than global hooks; KeyCast HUD only renders CapInk hotkeys, active canvas text keys, mouse clicks, and explicit OSC `/capink/keycast`; CI `security` job fails if `SetWindowsHookEx[AW]?`, `GetAsyncKeyState`, `GetKeyboardState`, `RegisterRawInputDevices`, or `GetRawInputData` appears in `crates/` or `apps/`. |
| **T1113** | Screen Capture | Unauthenticated OSC UDP commands that capture or expose screen state (`ExportPdf`, `ScreenshotClipboard`, `SaveSnapshotPng`, `ToggleToolbarCaptureVisibility`, `ToggleFreezeZoom`, `ToggleLoupe`) are rejected when `require_auth: true` (default). |
| **T1125** | Video Capture (Camera Privacy) | Floating Camera Bubble starts **closed** on startup (`camera_bubble_active = false`), exposes explicit tray/shortcut toggle (`Ctrl+Shift+Alt+V`), rejects unauthenticated OSC `/capink/camera/toggle` when `require_auth: true`, enforces side-effect cooldowns on TCP/OSC, and drops Media Foundation capture sessions BEFORE `DestroyWindow` so the hardware LED turns off immediately. |
| **T1552.001** | Unsecured Credentials: Credentials In Files | The stored license token is sealed with DPAPI on Windows (no clear-text fallback) and lives in a `0600` file elsewhere (including preserved unusable `.bak` copies). `auth_token` is not sealed. `capink_diag::scrub_sensitive` redacts `auth_token`, `license_token`, `CAPINK1.*` tokens, emails, and user home paths from `diag.zip`; Stream Deck `bridge.js` refuses to transmit `auth_token` to non-loopback hosts without explicit `allowRemote` opt-in; CI runs `gitleaks`. |
| **T1195.002** | Supply Chain Compromise: Compromise Software Supply Chain | `--locked` Cargo builds, `npm ci`, hardcoded Gitleaks SHA-256 verification, `cargo audit`, `npm audit --audit-level=moderate`, and release-archived `Cargo.lock` + `package-lock.json`. |
| **T1499** | Endpoint Denial of Service | Local control listeners enforce bounded frame/packet sizes, connection/command rate limiting, and `MAX_RESPONSE_BYTES` (`8192`) caps in both the desktop server and Stream Deck WebSocket/TCP bridge. |

---

## 3. OWASP Top 10 / ASVS & API Security Top 10 Mapping

| Category | Standard | CapInk Control |
|---|---|---|
| **A01** | Broken Access Control (OWASP Top 10) | TCP JSON-RPC and OSC UDP listeners are disabled by default (`tcp_enabled: false`, `osc_enabled: false`), bind to `127.0.0.1`, require constant-time SHA-256 `auth_token` validation (`require_auth: true`), and block side-effect OSC commands (`ExportPdf`, `ScreenshotClipboard`, `SaveSnapshotPng`, `ToggleToolbarCaptureVisibility`, `ToggleFreezeZoom`, `ToggleLoupe`, `ToggleCameraBubble`) when auth is required. |
| **A02** | Cryptographic Failures (OWASP Top 10) | Constant-time RFC 8032 Ed25519 signature verification (`capink-license`) with canonical scalar checks and small-order torsion point rejection; constant-time SHA-256 token comparison; `zeroize` key material hygiene; FTPS (`ssl-force`, `ssl-protect-data`) for site deployment. |
| **A03 / XSS / SVG** | Injection & Cross-Site Scripting (OWASP Top 10 / ASVS V5) | No SVG or sticker loading ships in the product (no parser, loader, or sanitizer surface; the former dead `sanitize_svg` subsystem was removed in #213). Landing page uses `.textContent` (zero `innerHTML`) and bounds canvas text input via `maxlength="80"`. |
| **A05 / CSP** | Security Misconfiguration & Content Security Policy (OWASP Top 10 / ASVS V14) | `web/site/src/layouts/BaseLayout.astro` (`<meta>` tag), `web/site/public/.htaccess` (the header for Hostinger) and `web/site/public/_headers` (Cloudflare Pages) set a strict CSP (`default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; style-src-elem 'self'; img-src 'self' data:; font-src 'self'; connect-src 'none'; object-src 'none'; base-uri 'self'; form-action 'none'; upgrade-insecure-requests`); the two header files add `frame-ancestors 'none'`, which a `<meta>` tag cannot enforce. `BaseLayout.astro` also sets `<meta name="referrer" content="strict-origin-when-cross-origin" />`. CI checks that the built home page carries the CSP `<meta>` tag, and the deploy checks the live tag and `frame-ancestors 'none'` in the live header; neither compares the whole policy string. |
| **A06 / CVE** | Vulnerable and Outdated Components (OWASP Top 10) | `cargo audit` and `npm audit --audit-level=moderate` run in CI (`ci.yml`); the production web deploy (`deploy-site.yml`) runs `npm audit` only. |
| **API4 / RateLimit** | Unrestricted Resource Consumption (OWASP API Top 10) | Control-plane listeners enforce request rate limiting, bounded socket timeouts, and payload caps (`MAX_RESPONSE_BYTES = 8192` in `bridge.js` and bounded TCP/OSC buffers in `apps/desktop`). |

---

## 4. Hostinger `.htaccess` & Cloudflare Pages `_headers` HTTP Hardening (`capink.pro`)

### How the landing is published

`npm run build` copies `web/site/public/` (with `.htaccess` and `_headers`) into `web/site/dist/`. `.github/workflows/deploy-site.yml` publishes that folder to Hostinger over FTPS on pushes to `main` that touch the site, its delivery scripts or the workflow itself, and on manual runs from `main`.

The upload does not write over the live files. `scripts/site-release-lftp.sh` uploads everything to `.capink-staging/` inside the site folder and then renames the files into place: `_astro/` assets first, then the other files, `.htaccess`, the HTML pages, `index.html` and `version.json` last. Files are swapped one by one, so the release as a whole is not atomic. Assets that the previously online pages use stay until the next deploy. If those pages cannot be read, the deploy logs a warning and old assets may be removed.

### What the repository file sets

These are the directives of `web/site/public/.htaccess`, without its comments. `scripts/check-docs-claims.mjs` fails CI when this copy and the file differ.

```apache
ErrorDocument 404 /404.html

<IfModule mod_rewrite.c>
  RewriteEngine On
  RewriteCond %{HTTP_HOST} ^www\.capink\.pro$ [NC]
  RewriteRule ^(.*)$ https://capink.pro/$1 [R=301,L]
  RewriteCond %{HTTPS} !=on
  RewriteCond %{HTTP:X-Forwarded-Proto} !https [NC]
  RewriteRule ^(.*)$ https://capink.pro/$1 [R=301,L]
</IfModule>

<IfModule mod_headers.c>
  Header always set Content-Security-Policy "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; style-src-elem 'self'; img-src 'self' data:; font-src 'self'; connect-src 'none'; object-src 'none'; base-uri 'self'; form-action 'none'; frame-ancestors 'none'; upgrade-insecure-requests"
  Header always set Strict-Transport-Security "max-age=31536000; includeSubDomains; preload"
  Header always set X-Content-Type-Options "nosniff"
  Header always set X-Frame-Options "DENY"
  Header always set Referrer-Policy "strict-origin-when-cross-origin"
  Header always set Permissions-Policy "camera=(), microphone=(), geolocation=(), payment=(), usb=()"

  <FilesMatch "\.html$">
    Header set Cache-Control "public, max-age=0, must-revalidate, no-transform"
  </FilesMatch>

  <FilesMatch "^theme-init\.js$">
    Header set Cache-Control "public, max-age=0, must-revalidate"
  </FilesMatch>

  <FilesMatch "^version\.json$">
    Header set Cache-Control "no-store, no-cache, must-revalidate, max-age=0"
  </FilesMatch>

  <FilesMatch "\.pdf$">
    Header always set Content-Security-Policy "default-src 'self'; object-src 'self'; frame-ancestors 'none'; upgrade-insecure-requests"
    Header set Content-Disposition "inline"
    Header set Cache-Control "public, max-age=3600"
  </FilesMatch>

  <FilesMatch "\.(xml|txt)$">
    Header set Cache-Control "public, max-age=3600, must-revalidate"
  </FilesMatch>

  <FilesMatch "\.(ico|svg|png)$">
    Header set Cache-Control "public, max-age=86400, must-revalidate"
  </FilesMatch>

  <FilesMatch "\.[A-Za-z0-9_-]{6,}\.(css|js|png)$">
    Header set Cache-Control "public, max-age=31536000, immutable"
  </FilesMatch>
</IfModule>
```

`web/site/public/_headers` repeats the security headers and sets its own per-path cache rules for Cloudflare Pages; it has no redirect or error page directives. No workflow in this repository deploys to Cloudflare Pages, so its behaviour there is **not verified**.

### What the deploy checks on the live site

After publishing, `deploy-site.yml` fails if any of these do not hold:

- An unknown path answers `404` with the CapInk error page.
- The home and 404 pages carry no injected analytics script, are served with `Cache-Control: no-transform` and are compressed (`scripts/check-live-html.sh`).
- `https://www.capink.pro/` and `http://capink.pro/` answer `301` to the HTTPS apex.
- A hashed stylesheet is `immutable` for one year, and the home page revalidates.
- The home page sends `Strict-Transport-Security`, `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: strict-origin-when-cross-origin`, a `Permissions-Policy` and a CSP with `frame-ancestors 'none'`.
- The PDF manual sends `X-Content-Type-Options: nosniff`.

**Not checked on the live site:** the full CSP header, the `Strict-Transport-Security` and `Permissions-Policy` values, the PDF `Content-Security-Policy` and `Content-Disposition`, and the cache rules for scripts, the PDF, `theme-init.js`, `version.json`, XML, text and image files. This document alone does not prove what `capink.pro` serves today.

---

## 5. Cloudflare Edge Configuration (`capink.pro`)

When `capink.pro` is proxied behind Cloudflare in front of Hostinger or deployed to Cloudflare Pages:

- **SSL/TLS Mode:** Set **SSL/TLS → Overview** to **`Full (Strict)`** so Cloudflare validates the origin TLS certificate.
- **Security Headers:** Apply the equivalent Transform Rule headers on Cloudflare Edge (or deploy `web/site/dist` including `web/site/public/_headers` directly on Cloudflare Pages).
- **Web Analytics vs. Strict `script-src 'self'` CSP:** The site enforces `script-src 'self'; connect-src 'none'`, so Cloudflare's automatic Web Analytics script (`static.cloudflareinsights.com/beacon.min.js`) is blocked and must not be added to the page. The HTML responses carry `Cache-Control: no-transform` (`web/site/public/.htaccess` and `_headers`), which [Cloudflare documents](https://developers.cloudflare.com/web-analytics/faq/) as stopping the automatic injection. The same directive turns off other edge rewrites of the HTML, such as email address obfuscation, and makes the edge forward the compression chosen by the origin instead of compressing again. `scripts/check-live-html.sh` checks the served home and 404 pages after every deploy.
- **Required CI Cache Purge:** Configure `CLOUDFLARE_ZONE_ID` and `CLOUDFLARE_API_TOKEN` (scoped to `Zone:Cache Purge`) as GitHub Actions secrets so `.github/workflows/deploy-site.yml` can purge the edge cache on every `main` deploy. If either secret is missing or `CLOUDFLARE_ZONE_ID` is not a 32-character hex string, the deploy fails before uploading anything.

**Not verifiable from this repository:** whether the proxy is enabled, which SSL/TLS mode and Transform Rules the Cloudflare zone uses, and whether the two purge secrets are set.
