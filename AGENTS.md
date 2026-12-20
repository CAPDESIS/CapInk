<!-- fleet-develop:start -->
## Integración de cambios

Comprueba `gh variable get FLEET_DEVELOP --repo CAPDESIS/CapInk` y las ramas remotas.
En modo `active`, crea tu rama desde `origin/develop` y dirige allí cada PR ordinario.
Prueba localmente el cambio y la regresión. Adjunta comandos y resultados al PR.
Espera el job `Verify integration diff` correcto para la base y cabecera vigentes.
Usa `safe-merge.sh` con squash para entrar a develop. Nunca despliegues desde esa rama.

El supervisor forma un lote diario o al reunir diez cambios. Reserva
`fleet-release/` para el supervisor. La promoción requiere la suite completa sobre
el candidato, merge con historial, CI del push exacto y comprobación de la entrega.
Corrige en develop con una regresión. Ante un fallo persistente detén la promoción.
No relajes pruebas, no compres capacidad y no publiques en tiendas por este flujo.

Durante el piloto conserva la ruta de entrega anterior para el trabajo ordinario.
Si el estado es desconocido o contradictorio, consulta al supervisor antes de integrar.
<!-- fleet-develop:end -->

# CapInk Agent & Contributor Engineering Guide

> **Repository:** [`CAPDESIS/CapInk`](https://github.com/CAPDESIS/CapInk) · **Canonical Website:** [`https://capink.pro/`](https://capink.pro/) · **License:** `MIT OR Apache-2.0` · **Rust MSRV:** `1.95` (Edition `2024`)

This guide defines the non-negotiable architecture, safety, localization, theming, hardware-scaling, web CSP, and verification rules for human contributors and AI coding agents working on CapInk.

---

## 1. Workspace Architecture & Safety Boundaries

| Path | Responsibility | Safety Policy |
|---|---|---|
| `crates/capink-core` | Vector ink model (`BoardDeck`, `BoardDocument`, `Stroke`, `ShapeItem`, `TextItem`, `StepBadgeItem`), `OneEuroFilter2D`, `PalmRejectionState`, `256×256` `TileGrid` bitset, `QualityController` (`Q3Ultra`→`Q0LowLatency`), `HardwareProfileSpec` / `PerformanceProfile`, `i18n` (`Locale`, `UiKey`, `tr`), `ToolbarPalette` / `ResponsiveToolbarLayout`, `ActionDebouncer`, US/LATAM hotkeys, `AppConfig`, WinAnsi PDF 1.4 export | **`#![forbid(unsafe_code)]`** |
| `crates/capink-license` | Pure-Rust constant-time RFC 8032 Ed25519 offline verifier (`CAPINK1.<payload>.<sig>`, small-order point rejection, `subtle` + `zeroize`) & `CAPINK-UPDATE-V1` manifest + constant-time SHA-256 verification | **`#![forbid(unsafe_code)]`** |
| `crates/capink-protocol` | Hardened OSC 1.0 UDP parser (`127.0.0.1:9001`), TCP JSON-RPC bridge (`127.0.0.1:9002`), LAN Mobile Companion stroke packets, XML-AST allowlist `sanitize_svg` | **`#![forbid(unsafe_code)]`** |
| `crates/capink-diag` | `TelemetryRing` (`p50/p95/p99`), daily `RollingLogger`, `scrub_sensitive` (home paths, emails, `CAPINK1.*`, `auth_token`, `license_token`), pure-Rust `diag.zip` builder | **`#![forbid(unsafe_code)]`** |
| `apps/desktop` | `capink` binary: CLI (`--smoke`, `--bench`, `--json`, `--check-env`, `--diag-zip`, `--config`, `--activate`, `--account-status`, `--verify-update-manifest`), `AppConfig` persistence, OSC/TCP listeners, overlay + tray + hotkeys launch | **`#![forbid(unsafe_code)]`** (`apps/desktop/src/main.rs`) |
| `crates/capink-render` | `SoftwareTiledRenderer` (`256×256` per-tile clipping, PNG encoder) + `WindowsD2dSurface` (`Direct2D 1.1 + DirectWrite + DirectComposition`, `committed_cache`, Freeze+Zoom) | Safe CPU; Win32/COM `unsafe` isolated to `windows_d2d.rs` with `// SAFETY:` |
| `crates/capink-platform` | Cross-platform traits (`traits.rs`: `DisplayProbe`, `PlatformMonitorProbe`) + OS modules (`windows/`, `macos.rs`, `linux.rs`) | OS-isolated `unsafe` with `// SAFETY:` |
| `crates/capink-ffi` | Stable 40-function C-ABI bridge + `include/capink.h` for Android (`.so`) and iOS/iPadOS (`.xcframework`) | C-ABI `unsafe` with `// SAFETY:` |
| `plugins/streamdeck` | `com.capdesis.capink.sdPlugin` Stream Deck SDK v2 manifest (23 actions) + Node.js TCP JSON-RPC bridge (`bridge.js`) | JS/JSON |
| `web/site` | Static Astro + Tailwind v4 landing page & interactive HTML5 canvas demo for `https://capink.pro/` | Strict CSP (`script-src 'self'`) |

### Hard Invariants
1. **Never remove `#![forbid(unsafe_code)]`** from `capink-core`, `capink-license`, `capink-protocol`, `capink-diag`, or `apps/desktop/src/main.rs`.
2. **Every `unsafe` block** in `capink-render`, `capink-platform`, or `capink-ffi` **must** carry an immediately preceding `// SAFETY:` comment explaining the upheld invariants.
3. **Cross-Platform Trait Pattern vs. Windows Impl:** New OS capabilities must be modeled behind pure-Rust traits or platform-agnostic structs (e.g., `crates/capink-platform/src/traits.rs` with `DisplayProbe`, and `crates/capink-core/src/hardware.rs` with `HardwareProfileSpec`), with OS-specific implementations isolated under `crates/capink-platform/src/windows/`, `macos.rs`, and `linux.rs`. Never leak `windows::*` Win32 types into `capink-core` or `apps/desktop`.
4. **Banned Heavy Crates:** Never add `tracing-subscriber`, `tokio`, `winit`, `egui`, or WebView/Chromium crates to `capink`. CI verifies `cargo tree --locked -p capink --edges normal --prefix none`.

---

## 2. Performance Budgets (`P01–P09`) & Binary Ceiling

- **Zero WebView / Zero Idle Repaints:** Never allocate full-screen clears or run animations when idle. All canvas updates flow through `256×256` dirty tiles (`capink_core::tiles::TileGrid`).
- **Release Binary Ceiling:** Every single-arch `capink` release binary **must remain strictly `< 2.5 MiB` (`2,621,440` bytes)**.
- **Deterministic Anti-False-Positive Suite (`P01–P09`):**

| Check | Budget / Invariant | Verification |
|---|---|---|
| **P01** | `0` idle repaints (`dirty_tiles == 0`, `engine.tick(10_000) == false`) | `capink --smoke` |
| **P02** | Strict palm rejection (`Touch` dropped during `Pen` + `350 ms` guard), `60 Hz` stroke, `EraserTip` erasure, PNG pixel decode | `capink --smoke` |
| **P03** | 10,000-segment incremental CPU benchmark (`p95 < 16 ms` & `p99 < 16 ms` release; `207 µs p50`, `595 µs p95`, `42,046 seg/s` observed Zenbook Intel Arc 140V) | `capink --smoke --bench` |
| **P04 + P08** | Multi-monitor non-zero origins + mixed DPI (`150%`, `100%`, `175%`) + live `150% → 200%` switch (`< 0.5 dip` roundtrip error) | `capink --smoke` |
| **P05** | Cold init (`CapInkEngine` + `SoftwareTiledRenderer`) + `AppConfig` JSON roundtrip/sanitize `< 50 ms` release | `capink --smoke` |
| **P06** | Battery forces `Q0LowLatency`; load hysteresis degrades `Q3 → Q0` (3 frames `> 16 ms`) & recovers `Q0 → Q3` (12 frames `< 8 ms`) | `capink --smoke` |
| **P07** | 120 Hz single-segment incremental frame budget (`p50 < 8_333 µs` and `p95 < 8_333 µs` release) | `capink --smoke` |
| **P09** | Startup RSS `<= 24 MiB` (`24,576 KiB`) Windows / `<= 16 MiB` (`16,384 KiB`) Unix; post-engine delta `<= 4 MiB` release | `capink --smoke` |

---

## 3. Hardware Profiles & Multi-Core Tile Parallelism

- Hardware capability classification lives in `crates/capink-core/src/hardware.rs` (`HardwareProfileSpec`, `GpuAdapterInfo`, `GpuVendor`, `GpuClass`, `SimdTier`, `PowerSource`, `PerformanceProfile`, `recommend_profile`).
- **Profile Tiers:** `Auto` (default), `Eco`, `Balanced`, `Performance`, `Ultra`.
  - **Worker / Tile Parallelism:** `recommend_profile` scales `max_worker_threads` from `1`–`2` (`Eco`), `cores / 2` clamped `1..=16` (`Balanced`), `cores - 1` clamped `1..=32` (`Performance`, targeting up to 32-core tile parallelism), and `cores.clamp(1, 64)` (`Ultra`). `PerformanceConfig::max_worker_threads = 0` means auto-scaled; explicit overrides sanitize up to `64`.
  - **Non-Blocking Overrides:** Explicit user selection above the hardware-recommended tier **is always honored** and emits a localized non-blocking `ProfileAdvisory` (`ProfileAdvisoryCode::{OnBattery, LowRam, SoftwareGpuOnly, IntegratedGpuForUltra, LowCoreCount}`).
- See [`docs/HARDWARE_PROFILES.md`](docs/HARDWARE_PROFILES.md) for full details.

---

## 4. Localization (`i18n`), Themes, Accessibility & Keyboard Safety

1. **Zero Hardcoded User-Facing Strings (`UiKey` Rule):**
   - All toolbar tooltips, tray/context menu labels, window titles, GDI fallback labels, and hardware advisories **must** use `capink_core::i18n::{Locale, LanguageSetting, UiKey, tr}`.
   - Every new `UiKey` variant **must** be added to `UiKey::ALL` and translated for both `Locale::En` and `Locale::Es` (verified by `every_ui_key_has_non_empty_en_and_es_translations`).
2. **Theme Rule (`ToolbarPalette` — `System` / `Dark` / `Light` / `HighContrast`):**
   - Never hardcode obsidian/dark colors in toolbar, tooltip, or UI rendering paths. Resolve `ToolbarTheme::{System, Dark, Light, HighContrast}` into `ResolvedTheme::{Dark, Light, HighContrast}` and read colors exclusively from `ToolbarPalette::for_theme(resolved_theme)`.
   - Support Windows high-contrast (`HighContrast` AAA palette) and `MotionPreference::{System, Reduced, Full}` (`ToolbarAnimState::set_reduced_motion`).
3. **Click Debounce & Responsive Multi-Monitor Layout:**
   - Guard discrete toggle/export actions with `ActionDebouncer` (`DebounceKey`) to suppress accidental double-clicks/single-flight races.
   - Compute toolbar geometry with `compute_responsive_toolbar_layout` + `compute_toolbar_origin_responsive` so ultrawide (`>= 2560 px`) and narrow displays stay ergonomic and never clip off-screen.
4. **LATAM `AltGr` Hotkey Safety:**
   - Default hotkeys (`HotkeyProfile::default_for`) must pass `Modifiers::collides_with_alt_gr()` checks (`Ctrl+RightAlt` without `Shift`/`Meta`) so LATAM Spanish `{ } [ ] @ \ | ~` typing is never hijacked.

---

## 5. Security, MITRE `T1056.001`, Stream Deck Bridge & Diagnostics

1. **Banned Keylogger / Hook APIs (`MITRE T1056.001`):**
   - **Never** use `SetWindowsHookEx`, `SetWindowsHookExA`, `SetWindowsHookExW`, `GetAsyncKeyState`, `GetKeyboardState`, `RegisterRawInputDevices`, or `GetRawInputData` anywhere in `crates/` or `apps/`. Use scoped `RegisterHotKey` only.
2. **Windows DLL Search-Order Hardening (`MITRE T1574.001`):**
   - Keep `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` at startup and `LOAD_LIBRARY_SEARCH_SYSTEM32` for dynamic loads (`Wintab32.dll`).
3. **Stream Deck Bridge Rules (`plugins/streamdeck/com.capdesis.capink.sdPlugin/`):**
   - `bridge.js` must enforce loopback-only defaults (`127.0.0.1:9002`), refuse sending `auth_token` to non-loopback hosts unless `allowRemote: true` / `CAPINK_ALLOW_REMOTE=1` is explicitly set, validate ports (`1..=65535`), and cap responses at `MAX_RESPONSE_BYTES = 8192`.
   - `apps/desktop` keeps `tcp_enabled = false`, `osc_enabled = false`, and `require_auth = true` by default with constant-time SHA-256 token verification and bounded frames (`8192` TCP / `8192` OSC).
   - Validate changes with `node -c plugins/streamdeck/com.capdesis.capink.sdPlugin/bridge.js` and `JSON.parse` on `manifest.json`.
4. **Privacy-Scrubbed Diagnostics & Secrets:**
   - Never log pointer coordinates, stroke payloads, screenshots, emails, `CAPINK1.*` tokens, or `auth_token`. All diagnostic exports must flow through `capink_diag::scrub_sensitive`.
   - Keep `.gitleaks.toml` clean; never commit live secrets or unallowlisted token literals.

---

## 6. Web (`web/site`) & Canonical Domain Rules

1. **Canonical Domain:** Always use **`https://capink.pro/`**. **Zero deprecated `.com` domain** references (`capink[.]com`) anywhere in the repository (enforced by CI).
2. **Stack:** `web/site` uses **Astro + Tailwind v4** (`@tailwindcss/vite` + `@import "tailwindcss";`, `@astrojs/sitemap`).
3. **Strict CSP (`script-src 'self'`):**
   - `web/site/src/layouts/BaseLayout.astro` (and `web/site/public/_headers`) enforces `<meta http-equiv="Content-Security-Policy" content="default-src 'self'; script-src 'self'; ... upgrade-insecure-requests">`.
   - **No inline executable scripts:** Never add executable inline `<script>` blocks (`<script is:inline>` without `src=` or `<script set:html>` without `type="application/ld+json"`), inline `onclick=`/`onload=`/`onerror=` attributes, `eval()`, or `innerHTML` sinks. External `<script is:inline src="/...">` assets from `public/`, JSON-LD `<script type="application/ld+json">`, and bundled Astro `<script>` modules (`/ _astro/*.js`) comply with `script-src 'self'`. Use `.textContent` for dynamic DOM text and enforce `prefers-reduced-motion`.

---

## 7. Exact Verification Commands

Run these before committing or opening a PR:

```bash
# Rust formatting, strict clippy, C11 FFI header check, and workspace tests
cargo fmt --all -- --check
cc -std=c11 -Wall -Wextra -Werror -fsyntax-only crates/capink-ffi/include/capink.h
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace

# Release build + P01-P09 smoke & benchmark suite + < 2.5 MiB binary ceiling check
cargo build --locked --release -p capink
./target/release/capink --smoke --bench --json
./target/release/capink --check-env

# Security & domain checks (also enforced in CI)
cargo tree --locked -p capink --edges normal --prefix none

# Stream Deck plugin & web/site verification (when touching plugins/ or web/site/)
node -c plugins/streamdeck/com.capdesis.capink.sdPlugin/bridge.js
node -e 'JSON.parse(require("fs").readFileSync("plugins/streamdeck/com.capdesis.capink.sdPlugin/manifest.json","utf8"))'
cd web/site && npm ci && npm run build
```

Offline / local sandbox variant (when `--locked` offline cache is active): use `cargo test --offline --workspace` and `cargo clippy --offline --workspace --all-targets -- -D warnings`.

## CLAUDE.md — contenido específico movido (D1)

# CLAUDE.md — CapInk Workspace Guide

This file is the concise entrypoint for **Claude Code**, **OpenCode**, and autonomous coding agents working in `CAPDESIS/CapInk`. Read [`AGENTS.md`](AGENTS.md) for the complete specification.

## Essential Verification Commands

For `web/site` or `plugins/streamdeck`:

## Workspace Map

- `crates/capink-core` (`#![forbid(unsafe_code)]`): Vector model (`BoardDeck`), `OneEuroFilter2D`, `PalmRejectionState`, `256×256` `TileGrid`, `QualityController` (`Q3Ultra`→`Q0LowLatency`), `HardwareProfileSpec`/`PerformanceProfile`, `i18n` (`Locale::{En, Es}`, `UiKey`, `tr`), `ToolbarPalette` (`Dark`/`Light`/`HighContrast`), `ActionDebouncer`, US/LATAM hotkeys, `AppConfig`, WinAnsi PDF 1.4 export.
- `crates/capink-license` (`#![forbid(unsafe_code)]`): Pure-Rust constant-time RFC 8032 Ed25519 offline verifier (`CAPINK1.*`, small-order rejection) + `CAPINK-UPDATE-V1` manifest verification.
- `crates/capink-protocol` (`#![forbid(unsafe_code)]`): OSC 1.0 UDP (`127.0.0.1:9001`), TCP JSON-RPC (`127.0.0.1:9002`), LAN mobile packets, XML-AST `sanitize_svg`.
- `crates/capink-diag` (`#![forbid(unsafe_code)]`): `TelemetryRing`, `RollingLogger`, `scrub_sensitive` (`CAPINK1.*`, `auth_token`, `license_token`), `diag.zip` generator.
- `crates/capink-render`: `SoftwareTiledRenderer` (`256×256` per-tile clipping, PNG export) + `WindowsD2dSurface` (`Direct2D 1.1 + DirectWrite + DirectComposition`, `committed_cache`, Freeze+Zoom).
- `crates/capink-platform`: Trait adapters (`traits.rs`: `DisplayProbe`) + `windows/`, `macos.rs`, `linux.rs`.
- `crates/capink-ffi`: 40-function C-ABI bridge (`include/capink.h`).
- `apps/desktop` (`#![forbid(unsafe_code)]` in `src/main.rs`): `capink` binary (`< 2.5 MiB` / `2,621,440` bytes release ceiling), `P01–P09` suite.
- `plugins/streamdeck/com.capdesis.capink.sdPlugin`: Stream Deck SDK v2 `manifest.json` (23 actions) + `bridge.js`.
- `web/site`: Astro + Tailwind v4 landing page & interactive canvas demo (`https://capink.pro/`).

## Non-Negotiable Safety & Policy Invariants

1. **Unsafe Isolation:** Keep `#![forbid(unsafe_code)]` on `capink-core`, `capink-license`, `capink-protocol`, `capink-diag`, and `apps/desktop/src/main.rs`. Every `unsafe` block in `capink-render`, `capink-platform`, or `capink-ffi` requires a `// SAFETY:` comment.
2. **MITRE `T1056.001` Ban:** Never call `SetWindowsHookEx`, `GetAsyncKeyState`, or `GetKeyboardState`. Use `RegisterHotKey` with LATAM `AltGr`-safe defaults.
3. **Banned Crates:** Never add `tokio`, `winit`, `egui`, `tracing-subscriber`, or WebView dependencies.
4. **Zero Hardcoded Strings/Colors:** Route all UI strings through `capink_core::i18n::tr(locale, UiKey::...)` (both `Locale::En` and `Locale::Es` in `UiKey::ALL`) and all toolbar/tooltip colors through `ToolbarPalette::for_theme`.
5. **Web CSP & Canonical Domain:** Use `https://capink.pro/` (zero deprecated `.com` domain references). Keep `web/site` compliant with `script-src 'self'` (no executable `<script is:inline>` without `src=`, no `<script set:html>` without `type="application/ld+json"`, no `on*=` attributes, no `innerHTML`).

## Step-by-Step Recipe for Extending CapInk Cleanly

1. **Model & Pure Logic First (`capink-core`):** Add config fields to `AppConfig` with `sanitize()` bounds, UI keys to `UiKey` + `UiKey::ALL` + `tr(En|Es)`, colors to `ToolbarPalette`, and unit tests covering edge/negative cases.
2. **Platform Abstraction (`capink-platform`):** Define or extend a trait in `crates/capink-platform/src/traits.rs` before adding Win32/macOS/Linux implementations. Document every Win32/COM `unsafe` call with `// SAFETY:`.
3. **Rendering (`capink-render`):** Keep `256×256` dirty-tile incremental rendering and `0` idle repaints intact; maintain parity between `WindowsD2dSurface` and `SoftwareTiledRenderer`.
4. **Verify Full Gate:** Run `cargo fmt --all -- --check`, `cargo clippy`, `cargo test --workspace`, and `capink --smoke --bench --json` (confirming `P01–P09` pass and release size `< 2,621,440` bytes).

<!-- capdesis-modulos:inicio -->
## Módulos compartidos CAPDESIS - no reimplementar
Fuente única: `CAPDESIS/capdesis-fleet-modularization` `docs/fleet-modularization/MODULOS-COMPARTIDOS.md` (ADR 212). Si una capacidad no está aquí, no existe módulo: no inventes bloque. Este bloque lo regenera `scripts/modulos/sync_bloque_modulos.py`; no lo edites a mano.
- **Pagos** `CAPDESIS/capdesis-billing` (`v0.18.0` («v0.18.0 - adoptable»; un solo tag para los cuatro ejes)): Go `github.com/CAPDESIS/capdesis-billing` (`billing`, `billing/stripe`, `billing/iap`, `billing/pricecheck`, `billing/webhookledger`); Dart `capdesis_billing` (`flutter/`); TS `@capdesis/billing-ts` (`ts/`); PHP `capdesis/capdesis-billing` (Composer VCS, raíz). Prohibido: Cliente HTTP propio contra Stripe, verificación de webhook propia, IAP propio, cálculo de precio en cliente. G2: `api.stripe.com`/`stripe-go`/`stripe-php` fuera de `capdesis-billing` falla en `enforce`.
- **Correo** `CAPDESIS/capdesis-email` (`go/v0.1.0`; TS `ts-v0.1.1`): Go `github.com/CAPDESIS/capdesis-email/go` (`resend`, `emailx`, `svix`); TS `@capdesis/email` (`ts/`); PHP: sin eje (sin consumidor medido, D9). Prohibido: Cliente Resend propio, SMTP cliente en producción, verificador Svix propio, envío sin `Idempotency-Key`. G2: `api.resend.com`/`net/smtp`/`gomail`/`PHPMailer`/`nodemailer` fuera de `capdesis-email` falla en `enforce`.
- **Almacenamiento** `CAPDESIS/capdesis-storage` (Go `go/v0.7.0`; Dart `v0.0.8` (tag sin prefijo `dart-`, medido así)): Go `github.com/CAPDESIS/capdesis-storage/go` (`r2`); Dart `capdesis_storage` (raíz, `lib/`). Prohibido: SDK S3/MinIO crudo, presign/firma SigV4 propios, archivos de usuario en disco local del contenedor. G2: `aws-sdk-go-v2/service/s3`/`minio-go`/`@aws-sdk/client-s3`/`aws-sdk-php` fuera de `capdesis-storage` falla en `enforce`.
- **Autenticación** `CAPDESIS/capdesis-auth` (Go `go/v0.1.0`; Dart `dart-v0.0.3`; TS `ts-v0.1.1`): Go `github.com/CAPDESIS/capdesis-auth/go` (`jwt`, `lockout`, `socialauth`); Dart `capdesis_auth` (`dart/`); TS `@capdesis/auth` (`ts/`). Prohibido: Emisor/verificador JWT propio, lockout propio, social login propio, almacén de tokens Flutter propio (el de `capdesis-storage/lib` quedó deprecado). G2 no vigila auth por host de proveedor; la vigencia es `CONSUMERS.md` + revisión de PR (§7 doc 213).
- **IA** `CAPDESIS/capdesis-ai` (Go `go/v0.2.0`; TS `ts-v0.1.1`): Go `github.com/CAPDESIS/capdesis-ai/go` (`openrouter`, `costguard`); TS `@capdesis/ai` (`ts/`). Prohibido: Cliente OpenRouter propio, cadena de modelos o `costguard` propios; la política (retención ZDR, fail-fast) se inyecta, no se codifica en la app. G2: `openrouter.ai` fuera de `capdesis-ai` falla en `enforce`.
- **Red saliente** `CAPDESIS/capdesis-net` (Go `go/v0.1.0`; Dart `dart-v0.2.0`): Go `github.com/CAPDESIS/capdesis-net/go` (`httpx`); Dart `capdesis_net` (`dart/`). Prohibido: Pila HTTP saliente propia (timeouts, reintento, refresh 401 con cola, errores tipados) en Go o Dart. G2 no vigila red por host; vigencia por `CONSUMERS.md` + revisión de PR.
- **Borde de servidor** `CAPDESIS/capdesis-go-kit` (`v0.14.0`): Go `github.com/CAPDESIS/capdesis-go-kit` (`envconfig`, `clientip`, `ratelimit`, `corsx`, `secheaders`, `turnstile`, `internalonly`, `csvsafe`); los paquetes `resend`/`emailx`/`svix`/`socialauth`/`lockout` son reenvíos `Deprecated` hacia `capdesis-email`/`capdesis-auth`. Prohibido: Reimplementar config por entorno, IP de cliente, rate limit, CORS, cabeceras de seguridad o Turnstile; importar los reenvíos deprecados en código nuevo. G2 no vigila el borde; vigencia por `CONSUMERS.md` + revisión de PR. Un solo PR abierto a la vez en este repo (doc 213 §4.0).
- **TS edge** `CAPDESIS/capdesis-kit-ts` (`v1.0.0`): TS `@capdesis/kit` (`src/clientip`, `src/ratelimit`, `src/turnstile`). Prohibido: Reimplementar IP de cliente, rate limit o Turnstile en TS; correo/auth/IA en TS van a su repo de capacidad, no aquí. G2 no vigila TS edge; vigencia por `CONSUMERS.md` + revisión de PR.
- **UI** `CAPDESIS/capdesis-ui` (Dart `flutter-v0.12.3` (sin release adoptable: solo tag, el eje Dart no publica GitHub Release); TS `v0.4.0` (ejes separados: una adoptable Dart no mueve el eje TS)): Dart `capdesis_ui` (`packages/ui-flutter`); TS `@capdesis/ui-astro` (`packages/ui-astro`), `@capdesis/ui-react` (`packages/ui-react`) y tokens (`packages/tokens-*`). Prohibido: Fork local de widgets/tokens de la flota; la UI de producto se queda en cada app, los primitivos compartidos no. G2 no vigila UI; vigencia por `CONSUMERS.md`/`CONSUMPTION.md` del repo + revisión de PR.
- **Observabilidad** `CAPDESIS/capdesis-observability` (`v0.2.1` (sin release adoptable: solo tag; el repo no publica GitHub Releases)): Dart `capdesis_observability` (raíz, `lib/`). Prohibido: Bootstrap propio de Crashlytics/errores por app cuando existe el compartido. G2 no vigila observabilidad; vigencia por `CONSUMERS.md` + revisión de PR.
Nunca pinnear `main`, SHA suelto ni `file:`/`path:` en producción: release adoptable del eje de cada lenguaje (constitución X). Un tag sin release adoptable nunca se fija como si lo fuera.
Adopción por app: ver el `CONSUMERS.md` de cada módulo, no este bloque.
<!-- capdesis-modulos:fin -->
