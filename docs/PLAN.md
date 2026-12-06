# CapInk — Plan Maestro de Arquitectura, Producto y Ejecución (v2.0)

**Fecha:** 2026-12-06 | **Estado:** Aprobado para ejecución | **Organización:** `CAPDESIS` (`CAPDESIS S.A. de C.V.`, México)  
**Repositorio público primario:** `https://github.com/CAPDESIS/CapInk` (mirror automático a Bitbucket)  
**Sitio oficial y landing:** `https://capink.com` | **Licencia:** Dual `MIT` OR `Apache-2.0`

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

## 2. Arquitectura 100% Rust Nativo (Justificación frente a Tauri 2 / Electron)

En la versión v1.0 del plan existía una contradicción crítica: se proponía Tauri 2 (WebView2/WebKitGTK) con una latencia inherente de 30–90 ms y se exigían presupuestos de `<25 ms p95` y `<150 MB RAM` multi-monitor.

**Decisión v2.0 (máximo rendimiento sin concesiones):**
1. **Eliminación total del WebView en la capa de overlay y UI en vivo.**
   - *Justificación:* En Windows, cada ventana transparente fullscreen de WebView2 (Chromium multi-proceso) consume 80–180 MB base más superficies DWM; en configuraciones de 2–3 monitores supera fácilmente 250–500 MB en reposo y añade 2–4 frames de composición (30–90 ms).
   - Con **Rust nativo puro**, la app logra `<10 ms` en 120 Hz, `~20–45 MB` RAM total, `0%` CPU en reposo (`dirty_tiles == 0` -> 0 repaints) y un binario de `<15 MB` sin runtime externo.
2. **Motor único compartido entre 5 plataformas:**
   - `crates/capink-core` (`#![forbid(unsafe_code)]`): modelo vectorial normalizado, filtro One-Euro, teselación de presión/tilt, palm rejection estricto, dirty tiles `256×256`, controlador de calidad `Q3→Q0`, perfiles de hotkeys US/LATAM, Undo/Redo, export PDF 1.4 vectorial.
   - `crates/capink-ffi`: fachada C-ABI estable (`extern "C"`) lista para compilar a Android (`.so` vía `cargo-ndk` + JNI/UniFFI) e iOS/iPadOS (`.xcframework` + Swift/PencilKit).
   - `crates/capink-render`:
     - **Windows GPU:** `Direct2D 1.1 + Direct3D 11 + DirectComposition` con `DXGI_ALPHA_MODE_PREMULTIPLIED` (latencia mínima en Intel Arc 140V / NVIDIA / AMD, con fallback automático a WARP y al renderer tiled software si el driver falla).
     - **Fallback / Cross-OS / Headless:** `SoftwareTiledRenderer` incremental por dirty tiles `256×256` con cápsulas anti-aliased por presión, blending premultiplicado, fuente bitmap embebida nítida y export PNG.
   - `crates/capink-platform`: adaptadores nativos por OS (Win32 `WM_POINTER` + `Wintab32`, macOS `NSWindow`/`NSEvent`, Linux X11 `XShape` + Wayland `zwlr_layer_shell_v1`).
   - `crates/capink-license`: verificación **Ed25519 offline-first** unificada para Stripe, Microsoft Store, Apple IAP y Google Play.
   - `crates/capink-protocol`: parser/serializador **OSC 1.0**, protocolo JSON-RPC para Stream Deck / Bitfocus Companion / Mobile Companion LAN, y sanitizador estricto de packs SVG/PNG.
   - `crates/capink-diag`: telemetría en anillo (`p50/p95/p99`, `idle_repaints`), logger rotativo diario (7 días / 20 MB) y exportador `diag.zip` con scrubber de privacidad.
   - `apps/desktop`: binario `capink` con system tray, hotkeys globales, listeners OSC/TCP, modo overlay + mini-toolbar, y suite determinista `--smoke --bench --check-env --diag-zip`.

---

## 3. Correcciones Críticas por Sistema Operativo (con Justificación)

### 3.1 Windows 10 / 11 (Lab validado: ASUS Zenbook S 14 UX5406SA, 32 GB, Intel Arc 140V, ELAN9008 MPP + Touch + Wacom externa)
- **Ventana Overlay GPU transparente sin bugs DWM:**
  - *Corrección:* Se **elimina** la combinación `WS_EX_LAYERED + DwmEnableBlurBehindWindow` con `DirectComposition`, ya que mezclar ventanas layered GDI/legacy con DirectComposition flip-model provoca pantallas negras, flickering y bloqueos a 30 fps en Intel Arc / HDR.
  - *Solución correcta:* `WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` + `WS_EX_TRANSPARENT` (conmutable para click-through) + `DirectComposition` (`DXGI_ALPHA_MODE_PREMULTIPLIED`) + **`DWMWA_CLOAK`** para ocultar/mostrar sin parpadeos blancos.
- **Ventana separada para Mini-Toolbar + Modo Invisible en Captura:**
  - *Justificación:* Si el overlay está en click-through (`WS_EX_TRANSPARENT`), la mini-toolbar no recibiría clics si compartiera HWND. Además, con una ventana independiente (`WS_EX_NOACTIVATE`) se cambia de color/herramienta **sin robar foco a VS Code o PowerPoint**, y se habilita el toggle **Visible / Invisible en OBS/Zoom/Teams** mediante `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE | WDA_NONE)`.
- **Entrada dual de Lápiz (ELAN9008 MPP + Wacom externa) + Palm Rejection estricto:**
  - Captura nativa de `WM_POINTERDOWN/UPDATE/UP` vía `GetPointerInfo`, `GetPointerPenInfo` y `GetPointerFramePenInfoHistory` (alta frecuencia, presión y tilt).
  - Carga dinámica segura de `Wintab32.dll` (`WintabLoader`) para tabletas Wacom/Huion cuando el usuario desactiva Windows Ink.
  - **Palm Rejection estricto:** solo dibuja `PT_PEN` por defecto; `PT_TOUCH` queda bloqueado durante proximidad + ventana de guardia configurable (`350 ms` tras levantar el lápiz). Respuesta a `WM_TABLET_QUERYSYSTEMGESTURESTATUS` para suprimir gestos/hold-right-click del sistema durante el trazo.
  - Enrutamiento automático del extremo borrador (`PEN_FLAG_ERASER`) a `EraserStroke`.

### 3.2 Teclados US ANSI + LATAM (`AltGr`)
- *Corrección crítica:* En Windows con distribución Español/LATAM, `AltGr` genera internamente `Ctrl + RightAlt`. Usar `Alt` solo como modificador de click-through por defecto bloquea escribir `{ } [ ] @ \ | ~` en vivo durante clases de programación y choca con `Alt+Click` / `Alt+Flechas` de VS Code.
- *Solución:* Perfiles separados **US ANSI** y **LATAM (`AltGr`-safe)** con validador automático en `capink-core::hotkeys` que rechaza combinaciones que colisionen con `AltGr` en distribución LATAM; 100% remapeables e importables/exportables en JSON.

### 3.3 macOS (Validación física en Mac Apple Silicon / Intel)
- `NSApplicationActivationPolicyAccessory` + `collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]` para dibujar sobre apps en Fullscreen Spaces (Keynote, VS Code) sin robar foco.
- `NSWindow.sharingType = .none` para ocultar la mini-toolbar en Zoom/OBS/ScreenCaptureKit manteniendo visibles los trazos.
- Lectura nativa de `NSEvent` tablet (`pressure`, `tilt`, `pointingDeviceType`) para Wacom/Sidecar.
- Cumplimiento de **App Sandbox (Mac App Store)**: hotkeys vía `RegisterEventHotKey` (sin `CGEventTap`) y sin auto-updater interno en el build de App Store.

### 3.4 Linux (Validación física en Linux + compilación en WSL2)
- *Corrección:* **KDE Plasma 6 (KWin) SÍ soporta `zwlr_layer_shell_v1`** junto con `wl_surface.set_input_region` vacío para click-through nativo real.
- *Postura oficial:* Soporte de primera clase para **X11** (`XShape` + `XInput2` Wacom/libinput) y **Wayland KDE Plasma / wlroots (Hyprland/Sway)** con `zwp_tablet_manager_v2`. En **GNOME (Mutter)** —que rechaza `wlr-layer-shell` por diseño— se documenta explícitamente la sesión vía XWayland o extensión puente de GNOME Shell sin promesas falsas.
- *WSL2:* Se usa únicamente para compilación cruzada/headless Linux y `cargo test`; toda validación de latencia GPU, Wacom y compositor va en el equipo Linux físico.

### 3.5 Android e iOS / iPadOS (Compartiendo `capink-core` vía `capink-ffi`)
- **Android:** Soporta overlay real del sistema (`SYSTEM_ALERT_WINDOW` / `TYPE_APPLICATION_OVERLAY` + `FLAG_NOT_TOUCHABLE` conmutable + `MotionEvent.TOOL_TYPE_STYLUS` con palm rejection estricto) + modo **Companion inalámbrico** → Desktop + Pizarra local.
- **iOS / iPadOS:** Apple prohíbe overlays sobre apps de terceros con APIs públicas; por ello ofrece:
  1. **Companion inalámbrico 120 Hz con Apple Pencil (`PencilKit` → `capink-protocol`)** para controlar y dibujar en baja latencia sobre el Desktop.
  2. **Pizarra y anotador de PDFs/slides** para presentar por AirPlay, HDMI o Zoom.

---

## 4. Modelo Open Source, Cobros (Stripe MX + Tiendas) y Firma Digital

- **Licencia:** Dual `MIT` OR `Apache-2.0` (`CAPDESIS S.A. de C.V.`). Todo el motor, UI y grabador usan librerías compatibles; grabación MP4 vía **encoders hardware del OS** (`Windows.Graphics.Capture` + Media Foundation, macOS `ScreenCaptureKit` + VideoToolbox, Linux PipeWire + GStreamer/VAAPI) para no introducir `libx264` GPL.
- **Modelo comercial sin suscripciones:**
  - Código abierto gratuito para compilar desde fuente (`cargo build --release`).
  - Binarios oficiales firmados, instaladores y actualizaciones: **pago único** sin suscripción.
  - **Canales de cobro:**
    - **Web Direct (LATAM + EE. UU.):** **Stripe** desde México (`CAPDESIS S.A. de C.V.`, MXN/USD, Stripe Tax / Managed Payments) conectado a la infraestructura CAPDESIS (`capdesis-billing` / `capdesis-auth` / `capdesis-r2`).
    - **Microsoft Store:** MSIX firmado gratis por Microsoft (0% comisión en apps non-gaming con checkout propio o 15% con MS Commerce).
    - **Apple App Store (macOS / iOS) y Google Play (Android):** Apple StoreKit 2 / Google Play Billing (IAP obligatorio dentro de apps móviles).
  - **Licencias offline-first:** Token firmado con **Ed25519** (`CAPINK1.<payload>.<sig>`) guardado localmente; un docente nunca queda bloqueado en clase sin internet.
- **Firma digital en Windows:**
  - *Corrección:* Azure Trusted Signing no acepta cuentas individuales/organizaciones en México para Public Trust, y SignPath Foundation gratuito prohíbe software con distribución comercial paga.
  - *Estrategia:* Canal Store vía **Microsoft Store (MSIX firmado por Microsoft sin costo)**; canal descarga directa Stripe con certificado **OV/EV en cloud HSM** a nombre de `CAPDESIS S.A. de C.V.` (y builds comunitarios reproducibles en GitHub Actions con attestations + SHA-256).

---

## 5. Presupuestos de Rendimiento y Matriz Anti Falsos-Positivos (P01–P08)

| Métrica | Presupuesto Máximo (Tier Bajo 4GB → Tier Alto 120Hz+) | Verificación |
|---|---|---|
| Latencia pen → píxel (render incremental) | `p50 < 8 ms`, `p95 < 16 ms` (`< 25 ms` Celeron) | `capink --bench` + `TelemetryRing` |
| Repaints en reposo (idle) | **`0` repaints**, `< 1%` CPU | Test P01 (`dirty_tiles == 0`) |
| Stress 10,000 segmentos | `< 16 ms` último batch incremental, `< 250 MB` RAM | Test P03 (`--smoke --bench`) |
| Multi-monitor DPI mixto (150% + 100%) | Error geométrico `< 0.5 px` en conversión DIP/norm | Test P04 + P08 |
| Cambio de calidad adaptativo (`Q3 → Q0`) | Histéresis sin oscilación + modo batería forzado | Test P06 |
| Palm rejection estricto | 100% bloqueo `Touch` durante `Pen` + guarda 350 ms | Tests `capink-core::palm` |
| Teclado LATAM `AltGr` | 0 colisiones con `Ctrl+RAlt` en perfil por defecto | Tests `capink-core::hotkeys` |
| Export PDF 1.4 / PNG / `diag.zip` | Estructura válida verificada + scrubbing de secretos | Tests `export_pdf`, `software`, `diag` |
| Tamaño binario release | `< 15 MB` | Build `--release` medido |

---

## 6. Estructura del Monorepo `CAPDESIS/CapInk`

```text
CapInk/
├── Cargo.toml                  # Workspace Rust (resolver = "2")
├── rust-toolchain.toml         # rustc 1.100.1 + rustfmt + clippy
├── LICENSE-MIT / LICENSE-APACHE
├── README.md / AGENTS.md / CONTRIBUTING.md / CODE_OF_CONDUCT.md / SECURITY.md
├── .github/
│   ├── FUNDING.yml
│   ├── ISSUE_TEMPLATE/
│   └── workflows/              # ci.yml, release.yml, mirror.yml
├── crates/
│   ├── capink-core/            # Motor vectorial, One-Euro, palm, dirty tiles, PDF, hotkeys
│   ├── capink-render/          # Direct2D+DirectComposition (Win) + SoftwareTiledRenderer (256px)
│   ├── capink-platform/        # Win32 WM_POINTER/Wintab/DWM/Toolbar + adapters macOS/Linux
│   ├── capink-license/         # Verificador Ed25519 offline-first multi-canal
│   ├── capink-protocol/        # OSC 1.0, Stream Deck/Companion JSON-RPC, Mobile sync, SVG sanitizer
│   ├── capink-diag/            # Telemetría p50/p95/p99, logger rotativo, diag.zip scrubbed
│   └── capink-ffi/             # C-ABI estable para Android (JNI/UniFFI) e iOS (XCFramework)
├── apps/
│   └── desktop/                # Binario `capink` (tray, hotkeys, OSC/TCP, --smoke --bench --check-env)
├── plugins/
│   └── streamdeck/             # com.capdesis.capink.sdPlugin (manifest v2 + iconos + bridge)
├── web/
│   └── site/                   # Landing oficial https://capink.com (Astro + Tailwind v4 + demo canvas)
└── docs/
    ├── PLAN.md                 # Este plan maestro v2.0
    ├── ARCHITECTURE.md         # Detalle técnico de pipelines
    └── MOBILE_FFI.md           # Integración Android Overlay/Companion e iOS PencilKit
```
