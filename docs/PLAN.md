# CapInk (`v0.2.1`) — Plan Maestro de Arquitectura, Producto y Ejecución (Arquitectura v2.1)

**Versión pública:** `v0.2.1` | **Especificación interna:** `Architecture v2.1` | **Fecha:** 2026-12-08  
**Estado:** `v0.2.1` Implementado (Windows Native GPU Live; macOS/Linux Core, CLI & Headless Control Bridge Ready; Mobile FFI Ready) | **Organización:** `CAPDESIS` (`CAPDESIS S.A. de C.V.`, México)  
**Repositorio público primario:** `https://github.com/CAPDESIS/CapInk` (workflow de mirror a Bitbucket listo; opt-in vía `ENABLE_BITBUCKET_MIRROR`)  
**Sitio oficial y landing:** `https://capink.pro/` | **Licencia:** Dual `MIT` OR `Apache-2.0`

> **Visión:** Convertir a **CapInk** en el estándar open source multiplataforma de anotación en pantalla para docencia en vivo, live coding, presentaciones y streaming — con objetivo de overlay GPU en vivo `< 10 ms`, arquitectura **100% Rust nativo**, cero falsos positivos, cero suscripciones y soporte real de tabletas/stylus profesionales en **Windows, macOS, Linux, Android e iOS/iPadOS**.

---

## 1. Decisiones de Marca y Verificación de Colisiones

- **Nombre elegido:** **`CapInk`** (consistente con la familia `CapTienda`, `CapValida`, `CapMenu`, `CapGym`, `CapLiving` de CAPDESIS).
- **Por qué se descartaron los candidatos anteriores:**
  - `Dralo` → colisión activa (app en Google Play, `Dralo Studio` en GitHub, `dralo.es`).
  - `Pizta` → colisión activa (`pizta.io` plataforma de datos).
  - `CapDraw`, `CapPen` (`cappen.app`), `CapSketch` (`capsketch.app`), `CapSlate` (`capslate.com`), `CapBoard` (`capboard.io`), `CapScribe`, `CapTrace`, `CapLayer`, `CapMarker`, `Cap` (`cap.so`) → colisiones activas en software/dominios/GitHub.
- **`CapInk`:** libre de colisiones en GitHub, `crates.io`, App Store y Google Play como software de anotación en pantalla, corto (6 letras), bilingüe natural para los mercados LATAM y EE. UU.

---

## 2. Arquitectura 100% Rust Nativo (`Architecture v2.1` frente a Tauri 2 / Electron)

En la versión v1.0 del plan existía una contradicción crítica: se proponía Tauri 2 (WebView2/WebKitGTK) con una latencia inherente de 30–90 ms y se exigían presupuestos de `<25 ms p95` y `<150 MB RAM` multi-monitor.

**Arquitectura v2.1 (máximo rendimiento sin concesiones + suite docente completa para `v0.2.1`):**
1. **Eliminación total del WebView en la capa de overlay y UI en vivo.**
   - *Justificación:* En Windows, cada ventana transparente fullscreen de WebView2 (Chromium multi-proceso) consume 80–180 MB base más superficies DWM; en configuraciones de 2–3 monitores supera fácilmente 250–500 MB en reposo y añade 2–4 frames de composición (30–90 ms).
   - Con **Rust nativo puro**, la app logra `< 10 ms` como objetivo de overlay GPU interactivo en vivo (`60–480Hz+` refresco adaptativo por monitor + límite configurable en bandeja/`--max-fps` · entrada de lápiz `240Hz+` · `0` repintados en reposo / `0%` CPU en reposo; `p95 = 841 µs` / `p50 = 211 µs` (`32,014 seg/s`) en Zenbook Intel Arc 140V — `< 16 ms` gate CI, y `16 µs` p50 en frame incremental P07), `<= 24 MiB` RSS inicial en Windows (`11,196 KiB` medido) / `<= 16 MiB` en Unix con `~20–45 MB` de conjunto de trabajo GPU activo, y un binario single-arch de `2,493,440` bytes (`2.38 MiB`, techo duro CI `< 2.5 MiB` / `2,621,440` bytes; `3,172,656` bytes (`3.03 MiB`, gate `< 5,242,880` bytes) para `macos-universal`).
2. **Motor único compartido entre 5 plataformas:**
   - `crates/capink-core` (`#![forbid(unsafe_code)]`): modelo vectorial normalizado, filtro One-Euro, teselación de presión/tilt, palm rejection estricto, dirty tiles `256×256`, controlador de calidad adaptativo con histéresis `Q3→Q0` (`target_frame_budget_us = 16_000`), **Presenter Studio Pack** (**Halo de Cursor persistente** `Ctrl+Shift+Alt+H`, **Cámara Flotante Windows Media Foundation** `Ctrl+Shift+Alt+V`, **KeyCast HUD multi-cápsula sin keylogging** `Ctrl+Shift+Alt+K`), **Privacy Redact/Mosaic**, **Break Timer (`MM:SS`)**, **Click Ripples**, **Zoom Loupe**, **Rainbow Ink**, **Action HUD sin keylogging**, figuras geométricas con restricción `Shift` y estilos **rellenos/punteados (filled/dashed)**, **Step callouts numerados (`1, 2, 3`)**, **fondos con cuadrícula (`Blank`, `Dots`, `Ruled`, `Grid`)**, multi-pizarra **`BoardDeck`**, **`ToolbarConfig` Compact Mode** (`compact: true` por defecto + `compact_items` / `full_items` con `34` ítems por defecto, personalizables hasta `36` ítems con ancho de trazo `XS..XL`), perfiles de hotkeys US/LATAM (`41` acciones), Undo/Redo y **exportación PDF 1.4 multipágina WinAnsi**.
   - `crates/capink-ffi`: fachada C-ABI estable (`extern "C"`, 40 funciones exportadas) con encabezado `crates/capink-ffi/include/capink.h` lista para enlazarse con wrappers móviles downstream en Android (`.so` vía `cargo-ndk` + JNI) e iOS/iPadOS (`.xcframework` + Swift/PencilKit).
   - `crates/capink-render`:
     - **Windows GPU (`WindowsD2dSurface`):** `Direct2D 1.1 + DirectWrite + Direct3D 11 + DirectComposition` con `DXGI_ALPHA_MODE_PREMULTIPLIED`, composición incremental de caché completo O(1) (`committed_cache` para tinta confirmada `!stroke.fading` + pasada dinámica de tinta efímera/láser + anillo de cursor GPU encima), rejilla cached por brush (`Dots`/`Ruled`/`Grid`), texto interactivo y bloques Markdown/código vía **DirectWrite** con idioma dinámico, y **Freeze+Live Zoom real** con captura BGRA directa (`ID2D1Bitmap1` + `Matrix3x2` pan/zoom).
     - **Fallback / Cross-OS / Headless:** `SoftwareTiledRenderer` incremental por dirty tiles `256×256` con pool de hilos persistente cero-alloc (`RenderWorkerPool`), aritmética exacta `div255_round` + `UNPREMUL_RECIP` LUT, **recorte por tile (per-tile clipping)**, cápsulas anti-aliased por presión, blending premultiplicado, fuente bitmap embebida nítida y export PNG.
   - `crates/capink-platform`: adaptadores nativos por OS (Win32 `GetPointerPenInfoHistory` + `Wintab32` + `WM_POINTERLEAVE`, coalescing `PM_NOREMOVE`, `GetSystemPowerStatus` + `WM_POWERBROADCAST`, `DWMWA_CLOAK`, `BitBlt` BGRA directo, `RegisterHotKey`, `Shell_NotifyIconW` con icono 48px escalado por DPI, toolbar DPI-aware `Horizontal`/`Vertical` arrastrable con `Auto-Hide While Drawing` y `WDA_EXCLUDEFROMCAPTURE`, autostart HKCU `Run`, export async single-flight, y adaptadores base macOS/Linux).
   - `crates/capink-license`: verificador **RFC 8032 Ed25519 en tiempo constante en Rust puro** con **rechazo de puntos de orden pequeño (small-order rejection)**, offline-first (`CAPINK1.*`); las integraciones comerciales con Stripe MX, Microsoft Store, Apple App Store y Google Play están **planificadas (`Planned`) para `v0.3+`**.
   - `crates/capink-protocol`: parser/serializador **OSC 1.0** endurecido (`127.0.0.1:9001`), plano de control **TCP JSON-RPC** endurecido (`127.0.0.1:9002`, `require_auth: true` por defecto), y **sanitizador SVG por allowlist de AST XML**.
   - `crates/capink-diag`: telemetría en anillo (`p50/p95/p99`, `idle_repaints`), logger rotativo diario (7 días / 20 MB) y exportador `diag.zip` con scrubber de privacidad (**redacción de rutas de usuario, correos electrónicos, tokens `CAPINK1.*` y `network.auth_token`**).
   - `apps/desktop`: binario `capink` con **persistencia `AppConfig`**, system tray (`Shell_NotifyIconW`), hotkeys globales (`RegisterHotKey`), listeners OSC/TCP endurecidos, modo overlay + mini-toolbar arrastrable en el monitor activo, y suite determinista `P01–P09` (`--smoke --bench --check-env --diag-zip`).

---

## 3. Correcciones Críticas y Estado Honesto por Sistema Operativo

### 3.1 Windows 10 / 11 (`x86_64` y `arm64`) — **Estado: Native GPU Live**
- **Ventana Overlay GPU transparente sin bugs DWM:**
  - *Corrección:* Se **elimina** la combinación `WS_EX_LAYERED + DwmEnableBlurBehindWindow` con `DirectComposition`, ya que mezclar ventanas layered GDI/legacy con DirectComposition flip-model provoca pantallas negras, flickering y bloqueos a 30 fps en Intel Arc / HDR.
  - *Solución (Architecture v2.1):* `WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` + `WS_EX_TRANSPARENT` (conmutable para click-through) + `Direct2D 1.1 + DirectWrite + DirectComposition` (`DXGI_ALPHA_MODE_PREMULTIPLIED`, caché `committed_cache`) + **`DWMWA_CLOAK`** para ocultar/mostrar sin parpadeos blancos.
- **Freeze + Live Zoom real (`BitBlt` + `ID2D1Bitmap1` + `Matrix3x2`):**
  - Captura real del escritorio vía `BitBlt` a buffer RGBA -> carga en `ID2D1Bitmap1` en GPU -> transformación conjunta de fondo congelado y anotaciones vectoriales mediante `Matrix3x2`.
- **Texto interactivo DirectWrite & Markdown/Código + Toolkit completo:**
  - Edición interactiva de texto en pantalla y bloques Markdown/código renderizados con DirectWrite; formas con restricción `Shift` (rellenas/punteadas), callouts numerados (`1, 2, 3`), fondos de cuadrícula (`Grid`) y `BoardDeck` multipágina.
- **Mini-Toolbar Compact Mode arrastrable en el monitor activo + Modo Invisible en Captura + Tray + Global Hotkeys:**
  - Ventana independiente (`WS_EX_NOACTIVATE`), escalada por monitor (Per-Monitor DPI v2) y **arrastrable dentro del monitor activo** (con cambio de monitor vía submenú `Switch Monitor` del System Tray), con `ToolbarConfig` en **Compact Mode** (`compact: true` por defecto y listas personalizables `compact_items` / `full_items`) para cambiar de color/herramienta/pizarra **sin robar foco a VS Code o PowerPoint**, con toggle `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE | WDA_NONE)` para OBS/Zoom/Teams.
  - Atajos globales reales vía **`RegisterHotKey`**, icono en bandeja del sistema vía **`Shell_NotifyIconW`** (incluyendo cambio de `Board Mode`, `Switch Monitor` y `Export Diagnostics (diag.zip)...`), y configuración persistente vía **`AppConfig`**.
- **Entrada dual de Lápiz (`240Hz+` MPP + Wacom externa) + Palm Rejection estricto + Batería:**
  - Captura nativa de `WM_POINTERDOWN/UPDATE/UP/LEAVE` vía `GetPointerInfo`, `GetPointerPenInfo` y **`GetPointerPenInfoHistory`** (alta frecuencia, presión y tilt).
  - Carga dinámica segura de `Wintab32.dll` (`WintabLoader`) para tabletas Wacom/Huion cuando el usuario desactiva Windows Ink.
  - **Fix `WM_POINTERLEAVE` de proximidad de palma:** al salir el lápiz del rango del digitalizador (`WM_POINTERLEAVE`), se limpia inmediatamente el estado de proximidad activa antes de aplicar la ventana de guardia (`350 ms`) para `PT_TOUCH`; respuesta a `WM_TABLET_QUERYSYSTEMGESTURESTATUS` y enrutamiento automático de `PEN_FLAG_ERASER` a `EraserStroke`.
  - **Detección de batería (`GetSystemPowerStatus` + `WM_POWERBROADCAST`):** fuerza `Q0LowLatency` inmediatamente al operar en batería cuando `force_q0_on_battery: true`.

### 3.2 Teclados US ANSI + LATAM (`AltGr`)
- *Corrección crítica:* En Windows con distribución Español/LATAM, `AltGr` genera internamente `Ctrl + RightAlt`. Usar `Alt` solo como modificador de click-through por defecto bloquea escribir `{ } [ ] @ \ | ~` en vivo durante clases de programación y choca con `Alt+Click` / `Alt+Flechas` de VS Code.
- *Solución:* Perfiles separados **US ANSI** y **LATAM (`AltGr`-safe)** con validador automático en `capink-core::hotkeys` que rechaza combinaciones que colisionen con `AltGr` en distribución LATAM; vinculados en Windows a `RegisterHotKey` y 100% remapeables/persistentes en `AppConfig`.

### 3.3 macOS (`arm64`, `x86_64`, `universal`) — **Estado: Core / CLI / Headless Control Bridge Ready · Native Overlay In Progress**
- *Estado actual:* `capink-core`, `capink-render::software`, `capink-license`, `capink-protocol` (control bridge headless OSC/TCP), `capink-diag`, `AppConfig`, exportación PDF multipágina/PNG y la suite `P01–P09` (`--smoke --bench --json`) compilan y pasan en CI (`macos-latest` nativo `arm64`, `x86_64` vía Rosetta y binario `capink-macos-universal` creado con `lipo` y ejecutado en ambos arcos).
- *En progreso (capa nativa `NSWindow` / `NSEvent`):* `NSApplicationActivationPolicyAccessory` + `collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]`, `NSWindow.sharingType = .none`, lectura `NSEvent` tablet para Wacom/Sidecar, y hotkeys App-Sandbox vía `RegisterEventHotKey` (sin `CGEventTap`).

### 3.4 Linux (`x86_64` y `arm64`) — **Estado: Core / CLI / Headless Control Bridge Ready · Native Overlay In Progress**
- *Estado actual:* `capink-core`, `capink-render::software`, `capink-license`, `capink-protocol` (control bridge headless OSC/TCP), `capink-diag`, `AppConfig`, exportación PDF multipágina/PNG y `P01–P09` (`--smoke --bench --json`) compilan y pasan en CI (`ubuntu-latest` y runner ARM64 `ubuntu-24.04-arm`).
- *En progreso (capa nativa X11 / Wayland):* Soporte para **X11** (`XShape` + `XInput2` Wacom/libinput) y **Wayland KDE Plasma 6 / wlroots** (`zwlr_layer_shell_v1` + `wl_surface.set_input_region` + `zwp_tablet_manager_v2`), documentando explícitamente XWayland/extensión puente para GNOME (Mutter). *WSL2* se restringe a compilación y pruebas headless.

### 3.5 Android e iOS / iPadOS — **Estado: FFI Ready (app shells downstream)**
- *Estado actual:* `crates/capink-ffi` expone la fachada C-ABI estable (40 funciones en `crates/capink-ffi/include/capink.h`) lista para enlazarse con shells móviles downstream (`android/` e `ios/` viven fuera del workspace Rust central).
- **Android (downstream):** Overlay del sistema (`SYSTEM_ALERT_WINDOW` / `TYPE_APPLICATION_OVERLAY` + `FLAG_NOT_TOUCHABLE` + `MotionEvent.TOOL_TYPE_STYLUS`) + Companion inalámbrico + Pizarra local.
- **iOS / iPadOS (downstream):** Companion inalámbrico de alta frecuencia con Apple Pencil (`PencilKit` → `capink-protocol`) + Pizarra y anotador de PDFs/slides para AirPlay/HDMI/Zoom.

---

## 4. Modelo Open Source, Monetización (Planned v0.3+), Seguridad y CI/CD

- **Licencia:** Dual `MIT` OR `Apache-2.0` (`CAPDESIS S.A. de C.V.`). Grabación futura vía **encoders hardware del OS** (`Windows.Graphics.Capture` + Media Foundation, macOS `ScreenCaptureKit` + VideoToolbox, Linux PipeWire + GStreamer/VAAPI) sin dependencias GPL.
- **Endurecimiento de Seguridad:**
  - **Criptografía Ed25519 (`capink-license`):** Implementación RFC 8032 en Rust puro, tiempo constante (`subtle`/`zeroize`) con rechazo explícito de puntos de orden pequeño (`small-order rejection`) en verificación de tokens `CAPINK1.<payload>.<sig>`.
  - **Sanitización SVG (`capink-protocol`):** Parser XML-AST con allowlist estricta de elementos y atributos seguros (bloqueo de `<script>`, atributos `on*`, `<foreignObject>` y URIs externas).
  - **Control Plane TCP/OSC (`capink-protocol` + `apps/desktop`):** Límites de trama, validación de PIN en `PairingChallenge`, `require_auth: true` por defecto (verificación constante SHA-256 de `auth_token` en TCP JSON-RPC y rechazo de comandos OSC con efectos secundarios `ExportPdf`, `ScreenshotClipboard`, `SaveSnapshotPng`, `ToggleToolbarCapture`, `ToggleFreezeZoom`, `ToggleLoupe` y `ToggleCameraBubble` cuando no están autenticados), y bindings locales seguros (`127.0.0.1:9002` TCP / `9001` UDP).
  - **Scrubber `diag.zip` (`capink-diag`):** Redacción automática de rutas de usuario, correos electrónicos, tokens `CAPINK1.*` y `network.auth_token`.
  - **Escaneo de secretos, cumplimiento y árbol de dependencias en CI:** `gitleaks` con `.gitleaks.toml` (`[[allowlists]]` con `condition = "AND"`), gates de cero CVEs (`cargo audit` + `npm audit --audit-level=moderate`), verificación `cargo tree --locked -p capink --edges normal --prefix none` contra crates pesados prohibidos (`tracing-subscriber`, `tokio`, `winit`, `egui`), chequeo `capink[.]com` -> `https://capink.pro/`, endurecimiento binario/DLL (`SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`, MSVC `/guard:cf` + `/CETCOMPAT` en Windows, Full RELRO en Linux), `<meta>` CSP estricto en `https://capink.pro/` y matriz de trazabilidad **NIST SP 800-218 (SSDF)**, **MITRE ATT&CK** y **OWASP Top 10 / ASVS** en [`docs/SECURITY_COMPLIANCE.md`](SECURITY_COMPLIANCE.md).
- **Canales comerciales, distribución y firma digital (`Planned` para `v0.3+`):**
  - Código abierto gratuito en `v0.2.1` con release público en GitHub (`42` artefactos) y fórmula Homebrew (`distribution/homebrew/capink.rb`) con checksums `sha256` verificados desde `SHA256SUMS.txt`. La venta de binarios oficiales firmados de pago único (sin suscripción) vía **Stripe MX** (`CAPDESIS S.A. de C.V.`), **Microsoft Store (MSIX)**, **Apple App Store** y **Google Play** está marcada honestamente como **`Planned` para `v0.3+`**.
  - Builds reproducibles y verificados en GitHub Actions (`ci.yml`, `release.yml`, `deploy-site.yml`, `mirror.yml`) en **6 objetivos OS × arquitectura**: `windows-latest` (`x86_64`), `windows-11-arm` (`arm64`), `ubuntu-latest` (`x86_64`), `ubuntu-24.04-arm` (`arm64`), `macos-latest` (`arm64` + `x86_64` Rosetta + `macos-universal`), más cobertura `cargo-llvm-cov` (`--fail-under-lines 85` en `ubuntu-latest`, `windows-latest` y `macos-latest`, con pisos por módulo: Windows `windows/overlay.rs` `>= 65%` y `windows/camera.rs` `>= 60%`; macOS `capink-platform/src/macos.rs` `>= 85%`).

---

## 5. Presupuestos de Rendimiento, Cobertura y Matriz Anti Falsos-Positivos (P01–P09)

| Métrica | Presupuesto / Medición Verificada (`v0.2.1`) | Verificación |
|---|---|---|
| Responsividad overlay GPU en vivo (Windows D2D) | **`< 10 ms`** objetivo interactivo en vivo (`240Hz+` stylus input) | `TelemetryRing` + D2D `committed_cache` |
| Benchmark sintético 10k segmentos (CPU incremental) | **`p95 = 841 µs`** (`p50 = 211 µs`, `32,014 seg/s` Win x64 / `< 16 ms` gate CI) | `capink --smoke --bench --json` (P03) |
| Repaints en reposo (idle) | **`0` repaints**, `0%` CPU en reposo | Test P01 (`dirty_tiles == 0`) |
| Multi-monitor DPI mixto (150% + 100%) | Error geométrico `< 0.5 px` en conversión DIP/norm | Test P04 + P08 |
| Cambio de calidad adaptativo (`Q3 → Q0`) | Histéresis (`3` frames `> 16 ms` bajan, `12` frames `< 8 ms` suben) + batería forzada | Test P06 |
| Palm rejection estricto | 100% bloqueo `Touch` durante `Pen` + `WM_POINTERLEAVE` + guarda 350 ms | Tests `capink-core::palm` + P02 |
| Teclado LATAM `AltGr` | 0 colisiones con `Ctrl+RAlt` en perfil por defecto | Tests `capink-core::hotkeys` |
| Memoria RSS inicial (P09) y working set GPU | **`<= 24 MiB` Win (`11,196 KiB` medido) / `<= 16 MiB` Unix RSS inicial**; `~20–45 MB` working set GPU | Test P09 (`--smoke`) |
| Export PDF 1.4 multipágina / PNG / `diag.zip` | WinAnsi + `BoardDeck` multipágina + scrubbing paths/email/tokens | Tests `export_pdf`, `software`, `diag` |
| Suite de pruebas y cobertura | **`346` tests Windows / `200+` Linux & macOS** · (`>= 85%` en Linux, Windows y macOS vía `cargo-llvm-cov`; pisos por módulo: `windows/overlay.rs` `>= 65%`, `windows/camera.rs` `>= 60%`, `capink-platform/src/macos.rs` `>= 85%`) | `cargo test` + `cargo-llvm-cov` |
| Tamaño binario release | **Techo `< 2.5 MiB` (`2,621,440` B)** (`2,493,440` B = `2.38 MiB` Win x64 medido, `3,172,656` B = `3.03 MiB` universal v0.2.1) | Gate CI en `ci.yml` y `release.yml` |

---

## 6. Estructura del Monorepo `CAPDESIS/CapInk`

```text
CapInk/
├── Cargo.toml                  # Workspace Rust (resolver = "2")
├── Cargo.lock                  # Lockfile determinista del workspace
├── rust-toolchain.toml         # stable + rustfmt + clippy (MSRV 1.95)
├── LICENSE-MIT / LICENSE-APACHE
├── README.md / CHANGELOG.md / AGENTS.md / CONTRIBUTING.md / CODE_OF_CONDUCT.md / SECURITY.md
├── .gitleaks.toml              # Allowlists estrictas (condition = "AND") para vectores RFC 8032 y fixtures
├── .github/
│   ├── FUNDING.yml
│   ├── PULL_REQUEST_TEMPLATE.md
│   ├── dependabot.yml
│   ├── ISSUE_TEMPLATE/         # bug_report.yml, feature_request.yml, performance_or_hardware.yml, config.yml
│   └── workflows/              # ci.yml, release.yml, deploy-site.yml, pr-review.yml, mirror.yml
├── assets/
│   └── icons/                  # capink-icon.svg, capink.ico, capink.icns, PNGs 16..1024
├── scripts/
│   └── generate-icons.mjs      # Generador reproducible de iconos PNG/ICO/ICNS
├── distribution/
│   └── homebrew/
│       └── capink.rb           # Fórmula Homebrew v0.2.1 con digests sha256 verificados (`using: :nounzip`, --smoke)
├── crates/
│   ├── capink-core/            # BoardDeck, One-Euro, palm, dirty tiles, toolbar.rs, session.rs, PDF multipágina, hotkeys
│   ├── capink-render/          # Direct2D+DirectWrite+DirectComposition+FreezeZoom (Win) + SoftwareTiledRenderer
│   ├── capink-platform/        # Win32 GetPointerPenInfoHistory/Wintab/WM_POINTERLEAVE/Power/Tray/Hotkeys/Toolbar + macOS/Linux
│   ├── capink-license/         # Verificador RFC 8032 Ed25519 tiempo constante + small-order rejection
│   ├── capink-protocol/        # OSC 1.0 & TCP JSON-RPC endurecidos, Mobile sync, sanitizador SVG XML-AST
│   ├── capink-diag/            # Telemetría p50/p95/p99, logger rotativo, diag.zip (scrubber path/email/token)
│   └── capink-ffi/
│       ├── Cargo.toml
│       ├── include/capink.h    # Encabezado C-ABI estable (40 exports) para Android (JNI) e iOS (Swift/XCFramework)
│       └── src/lib.rs
├── apps/
│   └── desktop/                # Binario `capink` (AppConfig, tray, hotkeys, OSC/TCP, P01–P09 --smoke --bench --check-env)
├── plugins/
│   └── streamdeck/             # com.capdesis.capink.sdPlugin (manifest v2: 23 acciones + States + pi.html/pi.js + bridge.js puerto 9002)
├── web/
│   └── site/                   # Landing oficial https://capink.pro/ (Astro + Tailwind v4 + demo canvas + og-preview.png)
└── docs/
    ├── PLAN.md                 # Este plan maestro (v0.2.1 · Arquitectura v2.1)
    ├── ARCHITECTURE.md         # Detalle técnico de pipelines, QualityTier, AppConfig, CI/CD y matriz por plataforma
    ├── HARDWARE_PROFILES.md    # Especificación de perfiles de hardware, núcleos CPU y selección GPU DXGI
    ├── COMPARISON.md           # Comparativa técnica transparente de 9 herramientas frente a competidores
    ├── MONETIZATION_AND_UPDATES.md # Modelo OSS manual vs. Pro Account + verificador firmado CAPINK-UPDATE-V1 (portal v0.3+)
    ├── SECURITY_COMPLIANCE.md  # Mapeo NIST SP 800-218 SSDF, MITRE ATT&CK, OWASP Top 10 / ASVS y headers CSP/TLS
    ├── USER_MANUAL.md          # Manual de usuario generado por scripts/generate-manual.mjs (incluido en cada descarga)
    ├── CapInk-User-Manual.pdf  # Manual de usuario PDF generado desde docs/USER_MANUAL.md
    └── MOBILE_FFI.md           # Integración downstream Android Overlay/Companion e iOS PencilKit (40 exports)
```
