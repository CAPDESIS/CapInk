# CapInk — Plan Maestro de Arquitectura, Producto y Ejecución (v2.1)

**Fecha:** 2026-12-06 | **Estado:** v2.1 Implementado (Windows Native GPU Live; macOS/Linux Core/CLI Ready; Mobile FFI Ready) | **Organización:** `CAPDESIS` (`CAPDESIS S.A. de C.V.`, México)  
**Repositorio público primario:** `https://github.com/CAPDESIS/CapInk` (mirror automático a Bitbucket)  
**Sitio oficial y landing:** `https://capink.pro` | **Licencia:** Dual `MIT` OR `Apache-2.0`

> **Visión:** Convertir a **CapInk** en el estándar open source multiplataforma de anotación en pantalla para docencia en vivo, live coding, presentaciones y streaming — con latencia sub-10ms, arquitectura **100% Rust nativo**, cero falsos positivos, cero suscripciones y soporte real de tabletas/stylus profesionales en **Windows, macOS, Linux, Android e iOS/iPadOS**.

---

## 1. Decisiones de Marca y Verificación de Colisiones

- **Nombre elegido:** **`CapInk`** (consistente con la familia `CapTienda`, `CapValida`, `CapMenu`, `CapGym`, `CapLiving` de CAPDESIS).
- **Por qué se descartaron los candidatos anteriores:**
  - `Dralo` → colisión activa (app en Google Play, `Dralo Studio` en GitHub, `dralo.es`).
  - `Pizta` → colisión activa (`pizta.io` plataforma de datos).
  - `CapDraw`, `CapPen` (`cappen.app`), `CapSketch` (`capsketch.app`), `CapSlate` (`capslate.com`), `CapBoard` (`capboard.io`), `CapScribe`, `CapTrace`, `CapLayer`, `CapMarker`, `Cap` (`cap.so`) → colisiones activas en software/dominios/GitHub.
- **`CapInk`:** libre de colisiones en GitHub, `crates.io`, App Store y Google Play como software de anotación en pantalla, corto (6 letras), bilingüe natural para los mercados LATAM y EE. UU.

---

## 2. Arquitectura 100% Rust Nativo (v2.1 frente a Tauri 2 / Electron)

En la versión v1.0 del plan existía una contradicción crítica: se proponía Tauri 2 (WebView2/WebKitGTK) con una latencia inherente de 30–90 ms y se exigían presupuestos de `<25 ms p95` y `<150 MB RAM` multi-monitor.

**Arquitectura v2.1 (máximo rendimiento sin concesiones + suite docente completa):**
1. **Eliminación total del WebView en la capa de overlay y UI en vivo.**
   - *Justificación:* En Windows, cada ventana transparente fullscreen de WebView2 (Chromium multi-proceso) consume 80–180 MB base más superficies DWM; en configuraciones de 2–3 monitores supera fácilmente 250–500 MB en reposo y añade 2–4 frames de composición (30–90 ms).
   - Con **Rust nativo puro**, la app logra `<10 ms` en 120 Hz, `~20–45 MB` RAM total, `0%` CPU en reposo (`dirty_tiles == 0` -> 0 repaints) y un binario de `<15 MB` sin runtime externo.
2. **Motor único compartido entre 5 plataformas:**
   - `crates/capink-core` (`#![forbid(unsafe_code)]`): modelo vectorial normalizado, filtro One-Euro, teselación de presión/tilt, palm rejection estricto, dirty tiles `256×256`, controlador de calidad `Q3→Q0`, figuras geométricas con restricción `Shift` y estilos **rellenos/punteados (filled/dashed)**, **Step callouts numerados (`1, 2, 3`)**, **fondos con cuadrícula (Grid backgrounds)**, multi-pizarra **`BoardDeck`**, perfiles de hotkeys US/LATAM, Undo/Redo y **exportación PDF 1.4 multipágina WinAnsi**.
   - `crates/capink-ffi`: fachada C-ABI estable (`extern "C"`) lista para compilar a Android (`.so` vía `cargo-ndk` + JNI/UniFFI) e iOS/iPadOS (`.xcframework` + Swift/PencilKit).
   - `crates/capink-render`:
     - **Windows GPU:** `Direct2D 1.1 + DirectWrite + Direct3D 11 + DirectComposition` con `DXGI_ALPHA_MODE_PREMULTIPLIED`, texto interactivo en pantalla y bloques Markdown/código vía **DirectWrite**, y **Freeze+Live Zoom real** (`ID2D1Bitmap1` + `Matrix3x2`), con fallback automático a WARP y al renderer tiled software.
     - **Fallback / Cross-OS / Headless:** `SoftwareTiledRenderer` incremental por dirty tiles `256×256` con cápsulas anti-aliased por presión, blending premultiplicado, fuente bitmap embebida nítida y export PNG.
   - `crates/capink-platform`: adaptadores nativos por OS (Win32 `GetPointerPenInfoHistory` + `Wintab32` + `WM_POINTERLEAVE`, `DWMWA_CLOAK`, `BitBlt`, `RegisterHotKey`, `Shell_NotifyIconW`, toolbar arrastrable DPI-aware con `WDA_EXCLUDEFROMCAPTURE`, y adaptadores base macOS/Linux).
   - `crates/capink-license`: verificador **RFC 8032 Ed25519 en tiempo constante en Rust puro** con **rechazo de puntos de orden pequeño (small-order rejection)**, offline-first para Stripe, Microsoft Store, Apple IAP y Google Play.
   - `crates/capink-protocol`: parser/serializador **OSC 1.0** endurecido, plano de control **TCP JSON-RPC** endurecido para Stream Deck / Bitfocus Companion / Mobile Companion LAN, y **sanitizador SVG por allowlist de AST XML**.
   - `crates/capink-diag`: telemetría en anillo (`p50/p95/p99`, `idle_repaints`), logger rotativo diario (7 días / 20 MB) y exportador `diag.zip` con scrubber de privacidad (**redacción de correos electrónicos y rutas JSON / tokens**).
   - `apps/desktop`: binario `capink` con **persistencia `AppConfig`**, system tray (`Shell_NotifyIconW`), hotkeys globales (`RegisterHotKey`), listeners OSC/TCP endurecidos, modo overlay + mini-toolbar arrastrable, y suite determinista `--smoke --bench --check-env --diag-zip`.

---

## 3. Correcciones Críticas y Estado Honesto por Sistema Operativo

### 3.1 Windows 10 / 11 — **Estado: Native GPU Live** (Lab validado: ASUS Zenbook S 14 UX5406SA, 32 GB, Intel Arc 140V, ELAN9008 MPP + Touch + Wacom externa)
- **Ventana Overlay GPU transparente sin bugs DWM:**
  - *Corrección:* Se **elimina** la combinación `WS_EX_LAYERED + DwmEnableBlurBehindWindow` con `DirectComposition`, ya que mezclar ventanas layered GDI/legacy con DirectComposition flip-model provoca pantallas negras, flickering y bloqueos a 30 fps en Intel Arc / HDR.
  - *Solución v2.1:* `WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` + `WS_EX_TRANSPARENT` (conmutable para click-through) + `Direct2D 1.1 + DirectWrite + DirectComposition` (`DXGI_ALPHA_MODE_PREMULTIPLIED`) + **`DWMWA_CLOAK`** para ocultar/mostrar sin parpadeos blancos.
- **Freeze + Live Zoom real (`BitBlt` + `ID2D1Bitmap1` + `Matrix3x2`):**
  - Captura real del escritorio vía `BitBlt` a buffer RGBA -> carga en `ID2D1Bitmap1` en GPU -> transformación conjunta de fondo congelado y anotaciones vectoriales mediante `Matrix3x2`.
- **Texto interactivo DirectWrite & Markdown/Código + Toolkit v2.1:**
  - Edición interactiva de texto en pantalla y bloques Markdown/código renderizados con DirectWrite; formas con restricción `Shift` (rellenas/punteadas), callouts numerados (`1, 2, 3`), fondos de cuadrícula (`Grid`) y `BoardDeck` multipágina.
- **Mini-Toolbar arrastrable DPI-aware + Modo Invisible en Captura + Tray + Global Hotkeys:**
  - Ventana independiente (`WS_EX_NOACTIVATE`), escalada por monitor (Per-Monitor DPI v2) y **arrastrable**, que cambia de color/herramienta/pizarra **sin robar foco a VS Code o PowerPoint**, con toggle `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE | WDA_NONE)` para OBS/Zoom/Teams.
  - Atajos globales reales vía **`RegisterHotKey`**, icono en bandeja del sistema vía **`Shell_NotifyIconW`**, y configuración persistente vía **`AppConfig`**.
- **Entrada dual de Lápiz (ELAN9008 MPP + Wacom externa) + Palm Rejection estricto:**
  - Captura nativa de `WM_POINTERDOWN/UPDATE/UP/LEAVE` vía `GetPointerInfo`, `GetPointerPenInfo` y **`GetPointerPenInfoHistory`** (alta frecuencia, presión y tilt).
  - Carga dinámica segura de `Wintab32.dll` (`WintabLoader`) para tabletas Wacom/Huion cuando el usuario desactiva Windows Ink.
  - **Fix `WM_POINTERLEAVE` de proximidad de palma:** al salir el lápiz del rango del digitalizador (`WM_POINTERLEAVE`), se limpia inmediatamente el estado de proximidad activa antes de aplicar la ventana de guardia (`350 ms`) para `PT_TOUCH`; respuesta a `WM_TABLET_QUERYSYSTEMGESTURESTATUS` y enrutamiento automático de `PEN_FLAG_ERASER` a `EraserStroke`.

### 3.2 Teclados US ANSI + LATAM (`AltGr`)
- *Corrección crítica:* En Windows con distribución Español/LATAM, `AltGr` genera internamente `Ctrl + RightAlt`. Usar `Alt` solo como modificador de click-through por defecto bloquea escribir `{ } [ ] @ \ | ~` en vivo durante clases de programación y choca con `Alt+Click` / `Alt+Flechas` de VS Code.
- *Solución:* Perfiles separados **US ANSI** y **LATAM (`AltGr`-safe)** con validador automático en `capink-core::hotkeys` que rechaza combinaciones que colisionen con `AltGr` en distribución LATAM; vinculados en Windows a `RegisterHotKey` y 100% remapeables/persistentes en `AppConfig`.

### 3.3 macOS — **Estado: Core / CLI Ready · Native Overlay In Progress**
- *Estado actual:* `capink-core`, `capink-render::software`, `capink-license`, `capink-protocol`, `capink-diag`, `AppConfig`, exportación PDF multipágina/PNG y la suite `--smoke --bench --json` compilan y pasan en CI (`macos-latest`).
- *En progreso (capa nativa `NSWindow` / `NSEvent`):* `NSApplicationActivationPolicyAccessory` + `collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]`, `NSWindow.sharingType = .none`, lectura `NSEvent` tablet para Wacom/Sidecar, y hotkeys App-Sandbox vía `RegisterEventHotKey` (sin `CGEventTap`).

### 3.4 Linux — **Estado: Core / CLI Ready · Native Overlay In Progress**
- *Estado actual:* `capink-core`, `capink-render::software`, `capink-license`, `capink-protocol`, `capink-diag`, `AppConfig`, exportación PDF multipágina/PNG y `--smoke --bench --json` compilan y pasan en CI (`ubuntu-latest`).
- *En progreso (capa nativa X11 / Wayland):* Soporte para **X11** (`XShape` + `XInput2` Wacom/libinput) y **Wayland KDE Plasma 6 / wlroots** (`zwlr_layer_shell_v1` + `wl_surface.set_input_region` + `zwp_tablet_manager_v2`), documentando explícitamente XWayland/extensión puente para GNOME (Mutter). *WSL2* se restringe a compilación y pruebas headless.

### 3.5 Android e iOS / iPadOS — **Estado: FFI Ready**
- *Estado actual:* `crates/capink-ffi` expone la fachada C-ABI estable lista para enlazarse con wrappers móviles.
- **Android:** Overlay del sistema (`SYSTEM_ALERT_WINDOW` / `TYPE_APPLICATION_OVERLAY` + `FLAG_NOT_TOUCHABLE` + `MotionEvent.TOOL_TYPE_STYLUS`) + Companion inalámbrico + Pizarra local.
- **iOS / iPadOS:** Companion inalámbrico 120 Hz con Apple Pencil (`PencilKit` → `capink-protocol`) + Pizarra y anotador de PDFs/slides para AirPlay/HDMI/Zoom.

---

## 4. Modelo Open Source, Cobros (Stripe MX + Tiendas), Seguridad y Firma Digital

- **Licencia:** Dual `MIT` OR `Apache-2.0` (`CAPDESIS S.A. de C.V.`). Grabación futura vía **encoders hardware del OS** (`Windows.Graphics.Capture` + Media Foundation, macOS `ScreenCaptureKit` + VideoToolbox, Linux PipeWire + GStreamer/VAAPI) sin dependencias GPL.
- **Endurecimiento de Seguridad v2.1:**
  - **Criptografía Ed25519 (`capink-license`):** Implementación RFC 8032 en Rust puro, tiempo constante (`subtle`/`zeroize`) con rechazo explícito de puntos de orden pequeño (`small-order rejection`) en verificación de tokens `CAPINK1.<payload>.<sig>`.
  - **Sanitización SVG (`capink-protocol`):** Parser XML-AST con allowlist estricta de elementos y atributos seguros (bloqueo de `<script>`, atributos `on*`, `<foreignObject>` y URIs externas).
  - **Control Plane TCP/OSC (`capink-protocol` + `apps/desktop`):** Límites de trama, validación de PIN en `PairingChallenge`, y bindings locales seguros.
  - **Scrubber `diag.zip` (`capink-diag`):** Redacción automática de correos electrónicos, rutas JSON sensibles y tokens/secretos.
- **Canales de cobro y firma digital:**
  - Código abierto gratuito desde fuente; binarios oficiales firmados de pago único (sin suscripción) vía **Stripe MX** (`CAPDESIS S.A. de C.V.`), **Microsoft Store (MSIX)**, **Apple App Store** y **Google Play**.
  - Builds reproducibles y verificados en GitHub Actions (`ci.yml`, `release.yml` con `--smoke --bench --json` previo al empaquetado + SHA-256).

---

## 5. Presupuestos de Rendimiento y Matriz Anti Falsos-Positivos (P01–P08)

| Métrica | Presupuesto Máximo (Tier Bajo 4GB → Tier Alto 120Hz+) | Verificación |
|---|---|---|
| Latencia pen → píxel (render incremental) | `p50 < 8 ms`, `p95 < 16 ms` (`< 25 ms` Celeron) | `capink --bench` + `TelemetryRing` |
| Repaints en reposo (idle) | **`0` repaints**, `< 1%` CPU | Test P01 (`dirty_tiles == 0`) |
| Stress 10,000 segmentos | `< 16 ms` último batch incremental, `< 250 MB` RAM | Test P03 (`--smoke --bench`) |
| Multi-monitor DPI mixto (150% + 100%) | Error geométrico `< 0.5 px` en conversión DIP/norm | Test P04 + P08 |
| Cambio de calidad adaptativo (`Q3 → Q0`) | Histéresis sin oscilación + modo batería forzado | Test P06 |
| Palm rejection estricto | 100% bloqueo `Touch` durante `Pen` + `WM_POINTERLEAVE` + guarda 350 ms | Tests `capink-core::palm` |
| Teclado LATAM `AltGr` | 0 colisiones con `Ctrl+RAlt` en perfil por defecto | Tests `capink-core::hotkeys` |
| Export PDF 1.4 multipágina / PNG / `diag.zip` | WinAnsi + `BoardDeck` multipágina + scrubbing email/JSON-path | Tests `export_pdf`, `software`, `diag` |
| Ed25519 & SVG AST | Tiempo constante + rechazo small-order + allowlist XML-AST | Tests `capink-license`, `capink-protocol` |
| Tamaño binario release | `< 15 MB` | Build `--release` medido |

---

## 6. Estructura del Monorepo `CAPDESIS/CapInk`

```text
CapInk/
├── Cargo.toml                  # Workspace Rust (resolver = "2")
├── rust-toolchain.toml         # stable + rustfmt + clippy (MSRV 1.90)
├── LICENSE-MIT / LICENSE-APACHE
├── README.md / AGENTS.md / CONTRIBUTING.md / CODE_OF_CONDUCT.md / SECURITY.md
├── .github/
│   ├── FUNDING.yml
│   ├── ISSUE_TEMPLATE/
│   └── workflows/              # ci.yml (clippy Win+Linux), release.yml (smoke+bench gate), mirror.yml
├── crates/
│   ├── capink-core/            # BoardDeck, One-Euro, palm, dirty tiles, shapes/callouts/grid, PDF multipágina, hotkeys
│   ├── capink-render/          # Direct2D+DirectWrite+DirectComposition+FreezeZoom (Win) + SoftwareTiledRenderer
│   ├── capink-platform/        # Win32 GetPointerPenInfoHistory/Wintab/WM_POINTERLEAVE/Tray/Hotkeys/Toolbar + macOS/Linux
│   ├── capink-license/         # Verificador RFC 8032 Ed25519 tiempo constante + small-order rejection
│   ├── capink-protocol/        # OSC 1.0 & TCP JSON-RPC endurecidos, Mobile sync, sanitizador SVG XML-AST
│   ├── capink-diag/            # Telemetría p50/p95/p99, logger rotativo, diag.zip (scrubber email + JSON-path)
│   └── capink-ffi/             # C-ABI estable para Android (JNI/UniFFI) e iOS (XCFramework)
├── apps/
│   └── desktop/                # Binario `capink` (AppConfig, tray, hotkeys, OSC/TCP, --smoke --bench --check-env)
├── plugins/
│   └── streamdeck/             # com.capdesis.capink.sdPlugin (manifest v2 + iconos + bridge)
├── web/
│   └── site/                   # Landing oficial https://capink.pro (Astro + Tailwind v4 + demo canvas)
└── docs/
    ├── PLAN.md                 # Este plan maestro v2.1
    ├── ARCHITECTURE.md         # Detalle técnico de pipelines y matriz de estado por plataforma
    └── MOBILE_FFI.md           # Integración Android Overlay/Companion e iOS PencilKit
```
