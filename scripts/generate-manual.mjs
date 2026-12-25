#!/usr/bin/env node
/**
 * Deterministic generator and verifier for CapInk's complete User Manual:
 *   1) docs/USER_MANUAL.md
 *   2) docs/CapInk-User-Manual.pdf
 *   3) web/site/public/CapInk-User-Manual.pdf
 *
 * Usage:
 *   node scripts/generate-manual.mjs          # Generate/update all 3 files
 *   node scripts/generate-manual.mjs --check  # Verify byte-identical sync & PDF validity
 *   node scripts/generate-manual.mjs --bundle-dir dist  # Stage manuals at the Cargo workspace version
 */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const ROOT = path.resolve(__dirname, "..");

const MD_PATH = path.join(ROOT, "docs", "USER_MANUAL.md");
const DOCS_PDF_PATH = path.join(ROOT, "docs", "CapInk-User-Manual.pdf");
const SITE_PDF_PATH = path.join(ROOT, "web", "site", "public", "CapInk-User-Manual.pdf");

const PUBLISHED_VERSION = "0.2.1";
const isDirectRun =
  process.argv[1] !== undefined && path.resolve(process.argv[1]) === __filename;
const options = isDirectRun
  ? parseArgs({ options: { check: { type: "boolean" }, "bundle-dir": { type: "string" } } }).values
  : {};
const bundleDir = options["bundle-dir"];
if (bundleDir !== undefined && (!bundleDir.trim() || options.check)) {
  throw new Error("--bundle-dir requires a non-empty path and cannot be combined with --check");
}

function workspaceVersion() {
  const manifest = fs.readFileSync(path.join(ROOT, "Cargo.toml"), "utf8");
  const workspace = manifest.split(/^\[workspace\.package\]\s*$/m)[1]?.split(/^\[/m)[0];
  const version = workspace?.match(/^version\s*=\s*"([0-9]+\.[0-9]+\.[0-9]+)"\s*$/m)?.[1];
  if (!version) throw new Error("Expected a workspace version in Cargo.toml");
  return version;
}

const VERSION = bundleDir ? workspaceVersion() : PUBLISHED_VERSION;
const OVERLAY_ROADMAP = bundleDir ? "previsto" : "en v0.3+";
const ARCH_VERSION = "2.1";
const DOC_TITLE = `CapInk v${VERSION} - Manual Oficial de Usuario`;
const DOC_SUBTITLE =
  "Anotación en pantalla en tiempo real sobre Rust nativo · Windows Direct2D GPU · macOS / Linux Core & CLI · FFI Móvil · Stream Deck SDK v2";

const SECTIONS = [
  {
    id: "01",
    title: "1. Introducción, Arquitectura y Plataformas",
    paragraphs: [
      "CapInk es una suite de anotación en pantalla de latencia ultrabaja diseñada para clases en vivo de programación, matemáticas, arquitectura de sistemas, tutoriales y transmisiones técnicas. Está programada en Rust nativo sin WebView, Chromium ni Electron, lo que permite un binario compacto (< 2.5 MiB por arquitectura; el binario universal de macOS contiene dos y pesa unos 3.0 MiB) y cero repintados en reposo (0% CPU cuando no estás dibujando).",
      "En Windows 10 y Windows 11 (x86_64 y arm64), CapInk utiliza Direct2D 1.1, DirectWrite y DirectComposition con respaldo de renderizador tiled multi-núcleo en CPU (hasta 64 hilos lógicos) para garantizar trazos fluidos desde 60 Hz hasta 480 Hz+.",
    ],
    table: {
      headers: ["Plataforma / Módulo", `Estado actual (v${VERSION})`, "Capacidades principales"],
      rows: [
        [
          "Windows 10/11 (x64 & ARM64)",
          "Nativo GPU en vivo",
          "Overlay transparente Direct2D/DirectComposition, Freeze+Zoom, lápiz 240Hz+, Barra Sigilosa OBS, Bandeja y Ventana de Configuración.",
        ],
        [
          "macOS (Universal / ARM64 / x64)",
          "Core / CLI / Bridge listos",
          `Motor vectorial, exportador PDF/PNG, OSC/TCP Stream Deck, licencia Ed25519 y suite P01-P09. Overlay Cocoa/Metal ${OVERLAY_ROADMAP}.`,
        ],
        [
          "Linux (x86_64 & ARM64)",
          "Core / CLI / Bridge listos",
          `Mismas capacidades Core/CLI/OSC/PDF/PNG compiladas con Full RELRO. Overlay nativo Wayland/XShape ${OVERLAY_ROADMAP}.`,
        ],
        [
          "Android & iOS / iPadOS",
          "FFI C-ABI listo (40 exports)",
          "Biblioteca compartida capink-ffi + encabezado include/capink.h listos para Kotlin/JNI y Swift/PencilKit.",
        ],
      ],
    },
    callout:
      `En v${VERSION}, el overlay interactivo de pantalla completa se ejecuta de forma nativa en Windows 10/11; macOS y Linux ejecutan el motor Core, exportación PDF/PNG, puente remoto Stream Deck y benchmark P01-P09 mientras los shells nativos de ventana ${bundleDir ? "siguen en desarrollo" : "completan su desarrollo para v0.3+"}.`,
  },
  {
    id: "02",
    title: "2. Instalación, Primer Arranque y Modo Ratón Normal",
    paragraphs: [
      "El ejecutable capink.exe compila con subsistema GUI de Windows (PE Subsystem = 2), por lo que al abrirlo desde el Explorador, menú Inicio o acceso directo inicia directamente sin mostrar una consola de terminal detrás.",
      "Para alternar entre dibujar en pantalla y usar tu computadora normalmente con el ratón (clic en ventanas, código o navegador) sin tener que cerrar y volver a abrir CapInk, usa cualquiera de estas tres vías:",
    ],
    bullets: [
      "Atajo rápido para usar el mouse normal (Clic Transparente): Ctrl + Shift + Space. Púlsalo una vez para pasar clics al escritorio manteniendo tus trazos visibles; púlsalo otra vez para volver a dibujar al instante.",
      "Tecla Esc mientras el lienzo está activo: activa el modo clic transparente o sale del modo dibujo según tu herramienta activa.",
      "Mostrar u ocultar todo el overlay: Ctrl + Shift + D (o clic en el icono de bandeja del sistema / botón Mostrar/Ocultar de la barra flotante).",
      "Si prefieres modo portable, descomprime el archivo ZIP de GitHub Releases en cualquier carpeta (por ejemplo C:\\Herramientas\\CapInk\\) junto con este manual PDF y ejecuta capink.exe.",
    ],
  },
  {
    id: "03",
    title: "3. Las 13 Herramientas de Anotación y Control de Grosor",
    paragraphs: [
      "CapInk incluye 13 herramientas diseñadas para explicar código, diagramas y flujos complejos sobre cualquier ventana o pizarra.",
    ],
    table: {
      headers: ["Herramienta", "Atajo por defecto", "Uso recomendado"],
      rows: [
        ["Pluma (Pen)", "Ctrl+Shift+P", "Dibujo libre con suavizado One-Euro 240Hz+ y sensibilidad de presión/inclinación."],
        ["Resaltador (Highlighter)", "Ctrl+Shift+H", "Subrayado translúcido para destacar líneas de código o párrafos."],
        ["Borrador de trazo", "Ctrl+Shift+E", "Elimina trazos o figuras tocadas de forma precisa."],
        ["Borrador de área (EraserArea)", "Menú / Barra / OSC", "Limpia trazos, figuras y texto dentro de un radio ampliado de barrido."],
        ["Flecha (Arrow)", "Ctrl+Shift+A", "Conecta componentes, llamadas entre funciones y diagramas."],
        ["Rectángulo (Rect)", "Ctrl+Shift+R", "Encierra bloques o módulos. Con contorno limpio por defecto (relleno opcional)."],
        ["Óvalo / Elipse (Ellipse)", "Ctrl+Shift+O", "Rodea nodos o conceptos clave; soporta fondo activable."],
        ["Línea recta (Line)", "Ctrl+Shift+Alt+L", "Trazos rectos precisos o diagramas técnicos."],
        ["Bloque de Texto / Markdown", "Ctrl+Shift+T", "Anota notas multi-línea o código con fuentes del sistema (DirectWrite), Negrita (Ctrl+B), Cursiva (Ctrl+I), Tarjeta de contraste (Ctrl+K), pegado Ctrl+V y doble clic para re-editar con Undo/Redo."],
        ["Paso numerado (1, 2, 3)", "Ctrl+Shift+1", "Inserta insignias secuenciales automáticas para explicar algoritmos paso a paso."],
        ["Puntero Láser (Laser)", "Ctrl+Shift+L", "Trazo temporal que se desvanece solo tras unos segundos."],
        ["Foco (Spotlight)", "Ctrl+Shift+S", "Oscurece el resto de la pantalla dejando iluminada el área bajo el cursor."],
        ["Mosaico Privacidad (Redact)", "Ctrl+Shift+Alt+R", "Censura al instante tokens, contraseñas o datos sensibles en vivo (captura automática al primer trazo) y en PDF."],
      ],
    },
    bullets: [
      "Ajuste continuo de grosor: usa Ctrl + Shift + [ para adelgazar el trazo y Ctrl + Shift + ] para engrosarlo en tiempo real.",
      "También puedes girar la rueda del ratón sobre el lienzo (o usar la barra flotante / submenú XS..XL en la bandeja del sistema) para ajustar el tamaño de cada herramienta, el radio del Spotlight o el diámetro de la Lupa.",
    ],
  },
  {
    id: "04",
    title: "4. Figuras: Relleno Opcional, Estilo de Trazo y Tecla Shift",
    paragraphs: [
      "A diferencia de herramientas donde los rectángulos y elipses tapan el contenido con un fondo fijo, en CapInk las figuras inician solo con contorno (shape_filled = false) tanto en la aplicación Windows como en la demo interactiva de capink.pro.",
    ],
    bullets: [
      "Activar o quitar fondo en figuras: presiona Ctrl + Shift + F, haz clic en el botón Relleno (ToggleFill) de la barra expandida, selecciona Relleno en Figuras en el menú de la bandeja o marca la casilla dentro de Configuración y Atajos.",
      "Invertir relleno por trazo (Alt + Arrastrar): mantén presionada la tecla Alt mientras dibujas un rectángulo o elipse para invertir temporalmente su relleno.",
      "Estilo de borde (Sólido / Guiones / Punteado): presiona Ctrl + Shift + Alt + D, haz clic en el botón Estilo de trazo de la barra o elígelo en el submenú de la bandeja.",
      "Restricción geométrica con Shift: mantén presionada la tecla Shift mientras arrastras para dibujar cuadrados perfectos, círculos exactos o líneas y flechas alineadas cada 15 grados.",
    ],
  },
  {
    id: "05",
    title: "5. Pizarras, Multi-Página (BoardDeck), Congelar+Zoom y Efectos",
    paragraphs: [
      "Convierte cualquier clase o demo en un pizarrón multi-página sin salir de tu flujo de trabajo:",
    ],
    bullets: [
      "Modos de pizarra y cuadrículas: alterna Transparente, Pizarra Blanca (Ctrl+Shift+W), Pizarra Negra (Ctrl+Shift+B), Pizarra Color Personalizado (Slate, Navy, Forest, Studio, Paper o color hex propio) y fondos de cuadrícula (Lisa, Puntos, Renglones, Cuadrícula) desde la barra, bandeja o Ajustes.",
      "Múltiples páginas (BoardDeck) y Auto-Guardado PNG: crea páginas nuevas (Ctrl+Shift+N), navega entre ellas (Ctrl+Shift+PgUp / Ctrl+Shift+PgDn) con historial independiente y activa el auto-guardado PNG automático antes de limpiar u ocultar el lienzo.",
      "Congelar + Zoom en vivo (Freeze+Zoom) y Difuminar en 1 clic: pulsa Ctrl+Shift+Alt+Z para congelar vía BitBlt GDI, hacer zoom y moverte con el botón central; con Privacidad (Redact) el primer trazo captura el fondo automáticamente sin tener que congelar antes.",
      "Lupa 2.5x, Foco Inteligente y Temporizador: activa la Lupa (Ctrl+Shift+M), el Foco (Spotlight) con modo Foco Sigue al Cursor y oscurecimiento 35%-85%, y el Temporizador MM:SS (Ctrl+Shift+Alt+T) con 0% CPU entre ticks.",
      "Presenter Studio Pack (Presentify + FaceScreen + KeyScreen): Halo de Cursor click-through (Ctrl+Shift+Alt+H; forma Círculo o Cuadrado Suave, borde sólido o punteado, 4 colores y 3 tamaños); Cámara Flotante Media Foundation con apagado inmediato del LED físico (Ctrl+Shift+Alt+V; 6 formas: Círculo, Cuadrado, Cuadrado Suave, Óvalo Vertical, Retrato 3:4 y 16:9; zoom 1.0x-3.0x por Ctrl+Rueda/menú/OSC; 5 filtros de color incluyendo B&N y Contraste Estudio; 4 aros de luz virtual; sombra suave; etiqueta de nombre; opacidad 35%-100%; y exclusión de captura WDA_EXCLUDEFROMCAPTURE para OBS); y KeyCast / KeyScreen (Ctrl+Shift+Alt+K) con 6 formatos visuales (Teclas 3D, Cápsula Cristal, Tarjeta Clara, Burbuja Chat, Cinta Minimal y Alto Contraste), 6 posiciones, escala 75%-160%, opacidad 45%-100%, 1-5 filas visibles, símbolos compactos, repeticiones x2 y clics izq./der./central + rueda del ratón.",
      "Alcance privado de KeyScreen y efectos universales: KeyScreen muestra atajos globales acotados de CapInk, navegación y escritura sobre texto/lienzo activo, clics/rueda en el lienzo y comandos Stream Deck/OSC sin instalar ningún keylogger global (cero APIs bloqueadas por MITRE T1056.001). Además, Auto-Borrado / Vaporizar (Ctrl+Shift+Alt+F, 1.5s-8.0s) desvanece trazos, figuras, bloques de texto e insignias de pasos, junto con Tinta Arcoíris (Ctrl+Shift+Alt+C), Ondas en clics izq./der./central y exportación a Portapapeles, PNG o PDF.",
    ],
  },
  {
    id: "06",
    title: "6. Ventana Nativa de Configuración y Atajos (EN / ES)",
    paragraphs: [
      "CapInk integra una ventana nativa Win32 de Configuración y Atajos (CapInkSettingsWindow) que aplica cambios en vivo sin necesidad de reiniciar la aplicación.",
    ],
    bullets: [
      "Cómo abrirla: haz clic en el icono de Ajustes (engranaje) en la barra expandida, haz clic derecho sobre la barra -> Configuración y Atajos..., o abre el menú de bandeja del sistema -> Configuración y Atajos...",
      "Opciones generales, Cámara Flotante y KeyScreen (diseño de 3 columnas sin solapamientos): configura en vivo Relleno, Estilo de trazo, Idioma (EN/ES), Tema, Fuentes DirectWrite, Auto-Borrado y duración (1.5s-8.0s), Tinta Arcoíris, Auto-Guardado PNG, Foco Sigue al Cursor y oscurecimiento, Cuadrícula, Pizarra de color propio, Halo (forma Círculo/Cuadrado Suave, punteado, color), la suite completa de Cámara Flotante (6 formas, 5 filtros, 4 aros de luz, zoom 1x-3x, opacidad, tamaño, sombra, etiqueta personalizada y ocultar de OBS) y KeyScreen (6 formatos con vista previa redondeada 3D en vivo, posición, escala, opacidad y filas).",
      "Configuración de texto y tipografía: elige cualquier fuente instalada en Windows vía DirectWrite (o entre 10 presets instantáneos como Segoe UI, Consolas, Cascadia Code, Georgia y Calibri), ajusta tamaño en DIP, y activa Negrita, Cursiva o Tarjeta de fondo contrastada en tiempo real.",
      "Edición avanzada y re-edición de texto: mientras escribes usa Ctrl+V (pegar), Arriba/Abajo (navegar líneas), Ctrl+Retroceso (borrar palabra), Ctrl+B/I (Negrita/Cursiva), Ctrl+F (ciclar fuente) y Ctrl+K (tarjeta de contraste). Haz doble clic sobre cualquier texto ya fijado para editarlo de nuevo con soporte completo Undo/Redo.",
      "Editor visual de atajos: elige tu distribución (US ANSI o LATAM AltGr-Safe), selecciona cualquiera de las 41 acciones configurables, haz clic en el cuadro de captura y presiona la nueva combinación (54 teclas soportadas).",
      "Validación en tiempo real: mientras editas atajos en Configuración, los hotkeys globales del overlay se pausan automáticamente y CapInk bloquea colisiones con AltGr (Ctrl+RAlt en LATAM) o duplicados antes de guardar de forma atómica en config.json.",
    ],
  },
  {
    id: "07",
    title: "7. Referencia Completa de Atajos Mnemotécnicos por Defecto",
    paragraphs: [
      "Todos los atajos por defecto usan Ctrl+Shift (o Ctrl+Shift+Alt para acciones secundarias) para seguir iniciales fáciles de recordar, respetar los atajos de editores como VS Code y evitar cualquier conflicto con AltGr en teclados de Latinoamérica.",
    ],
    table: {
      headers: ["Acción", "Atajo por defecto", "Grupo"],
      rows: [
        ["Mostrar / Ocultar Overlay", "Ctrl+Shift+D", "Overlay"],
        ["Modo clic transparente (usar ratón normal)", "Ctrl+Shift+Space", "Overlay"],
        ["Ocultar / Mostrar barra en captura OBS", "Ctrl+Shift+V", "Overlay"],
        ["Congelar pantalla + Zoom", "Ctrl+Shift+Alt+Z", "Overlay"],
        ["Pluma (Pen)", "Ctrl+Shift+P", "Herramientas"],
        ["Resaltador (Highlighter)", "Ctrl+Shift+H", "Herramientas"],
        ["Borrador de trazo (Eraser)", "Ctrl+Shift+E", "Herramientas"],
        ["Flecha (Arrow)", "Ctrl+Shift+A", "Herramientas"],
        ["Rectángulo (Rectangle)", "Ctrl+Shift+R", "Herramientas"],
        ["Óvalo / Elipse (Ellipse)", "Ctrl+Shift+O", "Herramientas"],
        ["Línea (Line)", "Ctrl+Shift+Alt+L", "Herramientas"],
        ["Bloque de Texto / Markdown", "Ctrl+Shift+T", "Herramientas"],
        ["Paso numerado (Step 1-2-3)", "Ctrl+Shift+1", "Herramientas"],
        ["Puntero Láser (Laser)", "Ctrl+Shift+L", "Herramientas"],
        ["Foco (Spotlight)", "Ctrl+Shift+S", "Herramientas"],
        ["Mosaico Privacidad (Redact)", "Ctrl+Shift+Alt+R", "Herramientas"],
        ["Alternar relleno en figuras", "Ctrl+Shift+F", "Estilo / Efectos"],
        ["Ciclar fuente de texto (10 presets + sistema)", "Ctrl+Shift+Alt+A", "Estilo / Efectos"],
        ["Alternar tarjeta de fondo en texto", "Ctrl+Shift+Alt+B", "Estilo / Efectos"],
        ["Ciclar estilo de trazo (Sólido/Guión/Punto)", "Ctrl+Shift+Alt+D", "Estilo / Efectos"],
        ["Siguiente color de paleta", "Ctrl+Shift+C", "Estilo / Efectos"],
        ["Alternar tinta desvaneciente", "Ctrl+Shift+Alt+F", "Estilo / Efectos"],
        ["Alternar tinta arcoíris", "Ctrl+Shift+Alt+C", "Estilo / Efectos"],
        ["Alternar Lupa 2.5x", "Ctrl+Shift+M", "Estilo / Efectos"],
        ["Alternar Temporizador", "Ctrl+Shift+Alt+T", "Estilo / Efectos"],
        ["Alternar Halo de Cursor", "Ctrl+Shift+Alt+H", "Presenter Studio"],
        ["Alternar Cámara Flotante", "Ctrl+Shift+Alt+V", "Presenter Studio"],
        ["Alternar Visualizador KeyCast", "Ctrl+Shift+Alt+K", "Presenter Studio"],
        ["Alternar Pizarra Blanca", "Ctrl+Shift+W", "Pizarra y Páginas"],
        ["Alternar Pizarra Negra", "Ctrl+Shift+B", "Pizarra y Páginas"],
        ["Deshacer (Undo)", "Ctrl+Shift+Z", "Pizarra y Páginas"],
        ["Rehacer (Redo)", "Ctrl+Shift+Y", "Pizarra y Páginas"],
        ["Limpiar pizarra actual", "Ctrl+Shift+X", "Pizarra y Páginas"],
        ["Nueva página en blanco", "Ctrl+Shift+N", "Pizarra y Páginas"],
        ["Página anterior", "Ctrl+Shift+PgUp", "Pizarra y Páginas"],
        ["Página siguiente", "Ctrl+Shift+PgDn", "Pizarra y Páginas"],
        ["Captura al portapapeles", "Ctrl+Shift+Alt+S", "Captura y Export"],
        ["Guardar instantánea PNG", "Ctrl+Shift+Alt+P", "Captura y Export"],
        ["Exportar PDF multipágina", "Ctrl+Shift+Alt+E", "Captura y Export"],
        ["Reducir grosor de trazo", "Ctrl+Shift+[", "Grosor"],
        ["Aumentar grosor de trazo", "Ctrl+Shift+]", "Grosor"],
      ],
    },
  },
  {
    id: "08",
    title: "8. Rendimiento 60-480Hz+, Multi-Monitor y Barra Sigilosa",
    paragraphs: [
      "CapInk detecta automáticamente la frecuencia nativa de refresco de cada monitor mediante EnumDisplaySettingsW/DEVMODEW para adaptarse tanto a monitores estándar de 60 Hz como a paneles de 120 Hz, 144 Hz, 240 Hz, 360 Hz y 480 Hz+.",
    ],
    bullets: [
      "Refresco configurable (Frecuencia / FPS): elige Auto (coincide con los Hz del monitor activo), 60, 120, 144, 240, 360 o Sin límite desde el menú de bandeja o con el argumento --max-fps.",
      "Perfiles de hardware: Auto (recomendado), Eco, Balanced, Performance y Ultra escalando el RenderWorkerPool paralelo según núcleos CPU, RAM, batería y adaptador DXGI (NVIDIA / AMD / Intel / WARP).",
      "Multi-monitor y pantallas ultrawide: modo Todo el Escritorio (AllMonitors), Seguir Monitor Activo (ActiveMonitor) o Monitor Específico con márgenes ergonómicos automáticos en resoluciones 3440x1440 / 5120x1440.",
      "Stylus y Palm Rejection: soporta GetPointerPenInfoHistory y carga dinámica de Wintab32.dll con enrutado automático de borrador trasero (PEN_FLAG_ERASER) y bloqueo de palma de 350 ms tras levantar el lápiz.",
      "Barra Sigilosa (WDA_EXCLUDEFROMCAPTURE): la barra de herramientas puede ocultarse ante OBS Studio, Zoom, Discord y Teams mientras tus trazos siguen visibles para tu audiencia.",
    ],
  },
  {
    id: "09",
    title: "9. CLI, Automatización OSC/TCP y Stream Deck SDK v2",
    paragraphs: [
      "Además de la interfaz gráfica, capink.exe ofrece opciones de línea de comandos para verificación reproducible, diagnóstico seguro y automatización.",
    ],
    table: {
      colRatios: [0.46, 0.54],
      headers: ["Parámetro CLI / Endpoint", "Función"],
      rows: [
        ["capink --smoke --bench --json", "Ejecuta la suite determinista P01-P09 (memoria RSS, latencia p50/p95/p99, PDF, Ed25519, SVG, OSC) y reporta JSON."],
        ["capink --json", "Con --smoke, --bench, --check-env, --activate, --account-status o --verify-update-manifest imprime el resultado como JSON. Los modos --check-env, --diag-zip, --activate, --account-status y --verify-update-manifest son excluyentes entre si y con --smoke/--bench: combinarlos devuelve un error."],
        ["capink --check-env [--json]", "Inspecciona monitores, escalas DPI, frecuencia Hz, Wintab32, GPU Direct2D y perfil de hardware recomendado."],
        ["capink --config <ruta.json>", "Especifica una ruta personalizada de config.json para perfiles independientes o portables."],
        ["capink --lang es --theme dark --profile auto --max-fps 240 --monitor active", "Sobreescribe idioma, tema, perfil de rendimiento, FPS y monitor al arrancar."],
        ["capink --diag-zip <ruta.zip>", "Exporta diagnóstico comprimido tras limpiar rutas de usuario, correos, auth_token y tokens CAPINK1.*."],
        ["OSC 1.0 (127.0.0.1:9001)", "Rutas /capink/tool, /capink/cursor_highlight, /capink/camera/{toggle,shape,mirror}, /capink/keycast/toggle, /capink/keycast/style, /capink/keycast, /capink/timer/*, /capink/loupe/toggle, etc."],
        ["TCP JSON-RPC (127.0.0.1:9002)", "Canal local endurecido (8 KiB/línea, require_auth: true por defecto con SHA-256 en tiempo constante) para Stream Deck."],
        ["Plugin Stream Deck SDK v2 (23 acciones)", "Paquete com.capdesis.capink.sdPlugin listo para Elgato Stream Deck con soporte Node 20 RFC 6455."],
      ],
    },
  },
  {
    id: "10",
    title: "10. Descarga, Compra de CapInk Pro, Activación y Auto-Updates",
    paragraphs: [
      "CapInk opera bajo un modelo open-core honesto: todas las herramientas de dibujo, exportación PDF/PNG, atajos y API FFI son Open Source (MIT / Apache-2.0) sin funciones bloqueadas. Tanto las descargas gratuitas como las compras de CapInk Pro entregan el paquete completo con la aplicación junto con este Manual de Usuario (CapInk-User-Manual.pdf + USER_MANUAL.md).",
    ],
    table: {
      headers: ["Modalidad", "Qué incluye la descarga / compra", "Canal de actualizaciones"],
      rows: [
        [
          "Open Source ($0 · MIT / Apache-2.0)",
          "Archivo portátil ZIP/TAR.GZ con binario nativo capink, CapInk-User-Manual.pdf, USER_MANUAL.md, README.md, licencias y SHA256SUMS.txt.",
          "Actualizaciones manuales desde GitHub Releases o compilando desde el código fuente.",
        ],
        [
          "CapInk Pro ($19 pago único)",
          "Paquete completo App + CapInk-User-Manual.pdf + licencia offline-first Ed25519 CAPINK1 + soporte prioritario.",
          "Canal continuo de auto-actualizaciones firmadas CAPINK-UPDATE-V1 verificadas con Ed25519 + SHA-256 en tiempo constante.",
        ],
      ],
    },
    bullets: [
      "Activar licencia Pro en el equipo: capink --activate <TOKEN_CAPINK1> [--email tu@correo.com].",
      "Consultar estado sin exponer tu token: capink --account-status --json (nunca imprime el token completo).",
      "Verificar manifiesto de actualización firmado: capink --verify-update-manifest manifest.json [--artifact paquete.zip]. Por omisión se exige versión >= la versión del binario (anti-downgrade), plataforma del host (`<so>-<arquitectura>`, p. ej. windows-x86_64, macos-aarch64) y canal configurado (`manual-oss` o `pro-auto-update`); para auditorías offline cruzadas se pueden indicar explícitamente `--min-version <semver>`, `--platform <tag>` y `--channel <canal>`.",
      "Clave pública de verificación: las builds release verifican licencias y manifiestos únicamente contra la clave pública Ed25519 embebida en el binario al compilar; no se indica ninguna clave por línea de comandos y una build sin clave embebida falla cerrada (sin Pro). El flag --pubkey-hex (y las variables CAPINK_LICENSE_PUBKEY_HEX / CAPINK_UPDATE_PUBKEY_HEX) solo se aceptan en builds debug para desarrollo y pruebas; en release --pubkey-hex se rechaza con error y las variables de entorno se ignoran.",
      `Hoja de ruta${bundleDir ? "" : " v0.3+"}: Portal web en capink.pro con Checkout de Stripe, inicio de sesión en Cloudflare y distribución en Microsoft Store (MSIX), Apple App Store y Google Play entregando el mismo paquete App + Manual PDF.`,
    ],
  },
  {
    id: "11",
    title: "11. Seguridad (MITRE T1056.001), Privacidad y Solución de Problemas",
    paragraphs: [
      "Cada cambio en CAPDESIS/CapInk pasa por escaneo de secretos (Gitleaks), auditoría de dependencias sin CVEs (cargo-audit y npm audit), validación de rutas seguras (bloqueo de symlinks y reparse points en config.json) y cumplimiento verificable.",
    ],
    bullets: [
      "Cero keyloggers globales (MITRE T1056.001 + T1125 limpio): CapInk tiene prohibidas a nivel de CI las APIs SetWindowsHookEx, GetAsyncKeyState, GetKeyboardState y RegisterRawInputDevices. Todos los atajos globales usan RegisterHotKey acotado; KeyCast HUD muestra solo tus atajos propios de CapInk y rutas explícitas OSC.",
      "Cámara Flotante con privacidad estricta (MITRE T1125): la cámara nunca se enciende automáticamente al abrir la app, rechaza comandos OSC /capink/camera/toggle sin token cuando require_auth está activo y cierra la sesión Media Foundation (apagando el LED físico de webcam) antes de destruir la ventana.",
      "Scrubber de privacidad en 3 capas: ni Debug logs, ni diag.zip ni la salida de consola exponen rutas de usuario, correos electrónicos, auth_token ni tokens CAPINK1.*.",
      "Si una figura tapa el fondo: verifica en Configuración -> Relleno de figuras o pulsa Ctrl+Shift+F para volver al contorno limpio por defecto.",
      "Si el ratón queda atrapado dibujando: pulsa Ctrl+Shift+Space (o Esc) para volver al modo clic transparente y operar tus ventanas con normalidad.",
      "Si necesitas soporte: abre el Manual de Usuario (PDF) desde la bandeja del sistema o adjunta un archivo generado con capink --diag-zip reporte.zip en el repositorio oficial https://github.com/CAPDESIS/CapInk.",
    ],
  },
];

function buildMarkdown() {
  const lines = [];
  lines.push(`# CapInk \`v${VERSION}\` *(Arquitectura v${ARCH_VERSION})* - Manual Oficial de Usuario`);
  lines.push("");
  lines.push(`> **${DOC_SUBTITLE}**`);
  lines.push(`> Versión PDF descargable incluida en cada release y en \`https://capink.pro/CapInk-User-Manual.pdf\``);
  lines.push("");
  lines.push("## Índice rápido");
  lines.push("");
  for (const sec of SECTIONS) {
    const anchor = sec.title
      .toLowerCase()
      .replace(/[^\p{L}\p{N}\s-]/gu, "")
      .trim()
      .replace(/\s/g, "-");
    lines.push(`- [${sec.title}](#${anchor})`);
  }
  lines.push("");
  lines.push("---");
  lines.push("");

  for (const sec of SECTIONS) {
    lines.push(`## ${sec.title}`);
    lines.push("");
    for (const p of sec.paragraphs ?? []) {
      lines.push(p);
      lines.push("");
    }
    if (sec.bullets && sec.bullets.length > 0) {
      for (const b of sec.bullets) {
        lines.push(`- ${b}`);
      }
      lines.push("");
    }
    if (sec.table) {
      const { headers, rows } = sec.table;
      lines.push(`| ${headers.join(" | ")} |`);
      lines.push(`| ${headers.map(() => "---").join(" | ")} |`);
      for (const row of rows) {
        lines.push(`| ${row.join(" | ")} |`);
      }
      lines.push("");
    }
    if (sec.callout) {
      lines.push(`> **Nota:** ${sec.callout}`);
      lines.push("");
    }
    lines.push("---");
    lines.push("");
  }

  lines.push("## Licencia y Contacto");
  lines.push("");
  lines.push("- **Autor:** CAPDESIS S.A. de C.V.");
  lines.push("- **Sitio web y demo interactiva:** https://capink.pro/");
  lines.push("- **Repositorio y Releases:** https://github.com/CAPDESIS/CapInk");
  lines.push("- **Licencia:** Dual **MIT** o **Apache-2.0** (`LICENSE-MIT` / `LICENSE-APACHE`).");
  lines.push("");
  return lines.join("\n").replace(/\r\n/g, "\n");
}

// ---------- Deterministic WinAnsi PDF 1.4 Writer ----------

function toWinAnsiBytes(str) {
  let out = "";
  for (const ch of str) {
    const code = ch.codePointAt(0);
    if (code === undefined) continue;
    if (code >= 0x20 && code <= 0x7e) {
      out += ch;
    } else if (code >= 0xa0 && code <= 0xff) {
      out += String.fromCharCode(code);
    } else if (code === 0x2014 || code === 0x2013) {
      out += "-";
    } else if (code === 0x2018 || code === 0x2019) {
      out += "'";
    } else if (code === 0x201c || code === 0x201d) {
      out += '"';
    } else if (code === 0x2022) {
      out += String.fromCharCode(0x95); // bullet in WinAnsi
    } else if (code === 0x20ac) {
      out += String.fromCharCode(0x80); // euro in WinAnsi
    } else if (code === 0x2192 || code === 0x2190) {
      out += "->";
    } else {
      out += "?";
    }
  }
  return out;
}

function pdfStrLiteral(text) {
  const win = toWinAnsiBytes(text);
  let escaped = "";
  for (let i = 0; i < win.length; i++) {
    const c = win[i];
    if (c === "\\" || c === "(" || c === ")") {
      escaped += `\\${c}`;
    } else {
      escaped += c;
    }
  }
  return `(${escaped})`;
}

// Approximate character width ratio for Helvetica / Courier in points
function estimateTextWidth(text, fontSize, isMono = false) {
  if (isMono) return text.length * fontSize * 0.6;
  let w = 0;
  for (const ch of text) {
    if ("ilI.,:;!'| ".includes(ch)) w += 0.28;
    else if ("mwMW".includes(ch)) w += 0.82;
    else if (ch >= "A" && ch <= "Z") w += 0.66;
    else w += 0.52;
  }
  return w * fontSize;
}

function wrapText(text, maxWidthPt, fontSize, isMono = false) {
  const words = text.trim().split(/\s+/);
  const lines = [];
  let current = "";
  for (const word of words) {
    const candidate = current ? `${current} ${word}` : word;
    if (estimateTextWidth(candidate, fontSize, isMono) <= maxWidthPt) {
      current = candidate;
    } else {
      if (current) lines.push(current);
      if (estimateTextWidth(word, fontSize, isMono) <= maxWidthPt) {
        current = word;
      } else {
        // Hard-break long tokens like URLs/CLI flags
        let chunk = "";
        for (const ch of word) {
          if (estimateTextWidth(chunk + ch, fontSize, isMono) > maxWidthPt && chunk) {
            lines.push(chunk);
            chunk = ch;
          } else {
            chunk += ch;
          }
        }
        current = chunk;
      }
    }
  }
  if (current) lines.push(current);
  return lines.length > 0 ? lines : [""];
}

function buildPdfBytes() {
  const PAGE_W = 612; // US Letter width (pt)
  const PAGE_H = 792; // US Letter height (pt)
  const MARGIN_X = 46;
  const CONTENT_W = PAGE_W - MARGIN_X * 2; // 520 pt
  const TOP_Y = PAGE_H - 54;
  const BOTTOM_Y = 56;

  const pages = [];
  let ops = [];
  let y = TOP_Y;

  function flushPage() {
    if (ops.length > 0) {
      pages.push(ops);
    }
    ops = [];
    y = TOP_Y;
  }

  function ensureSpace(neededPt) {
    if (y - neededPt < BOTTOM_Y) {
      flushPage();
    }
  }

  function drawRectFill(rx, ry, rw, rh, rgb) {
    ops.push(`${rgb[0]} ${rgb[1]} ${rgb[2]} rg`);
    ops.push(`${rx.toFixed(2)} ${ry.toFixed(2)} ${rw.toFixed(2)} ${rh.toFixed(2)} re f`);
  }

  function drawRectStroke(rx, ry, rw, rh, rgb, lw = 0.7) {
    ops.push(`${lw.toFixed(2)} w`);
    ops.push(`${rgb[0]} ${rgb[1]} ${rgb[2]} RG`);
    ops.push(`${rx.toFixed(2)} ${ry.toFixed(2)} ${rw.toFixed(2)} ${rh.toFixed(2)} re S`);
  }

  function drawText(fontKey, size, x, ty, rgb, text) {
    ops.push("BT");
    ops.push(`/${fontKey} ${size.toFixed(1)} Tf`);
    ops.push(`${rgb[0]} ${rgb[1]} ${rgb[2]} rg`);
    ops.push(`1 0 0 1 ${x.toFixed(2)} ${ty.toFixed(2)} Tm`);
    ops.push(`${pdfStrLiteral(text)} Tj`);
    ops.push("ET");
  }

  // Palette (normalized 0..1 RGB matching CapInk #4F7CFF accent & dark slate inks)
  const INK_PRIMARY = [0.09, 0.12, 0.18];
  const INK_BODY = [0.20, 0.24, 0.31];
  const INK_MUTED = [0.43, 0.48, 0.56];
  const ACCENT_BLUE = [0.31, 0.49, 1.00];
  const HEADER_BG = [0.06, 0.09, 0.16];
  const TINT_BLUE_BG = [0.94, 0.96, 1.00];
  const TINT_ROW_BG = [0.97, 0.98, 0.995];
  const BORDER_LIGHT = [0.85, 0.88, 0.93];
  const WHITE = [1, 1, 1];

  // Cover Header Banner on Page 1
  const bannerH = 92;
  drawRectFill(MARGIN_X, TOP_Y - bannerH + 14, CONTENT_W, bannerH, HEADER_BG);
  drawRectFill(MARGIN_X, TOP_Y - bannerH + 14, 6, bannerH, ACCENT_BLUE);
  drawText("F2", 20, MARGIN_X + 20, TOP_Y - 16, WHITE, DOC_TITLE);
  drawText(
    "F1",
    9.5,
    MARGIN_X + 20,
    TOP_Y - 36,
    [0.82, 0.87, 0.96],
    "Anotación en pantalla en tiempo real · Rust nativo sin WebView · < 2.5 MiB · 60-480Hz+",
  );
  drawText(
    "F3",
    8.5,
    MARGIN_X + 20,
    TOP_Y - 56,
    [0.65, 0.77, 1.0],
    `Versión ${VERSION} (Arquitectura v${ARCH_VERSION}) · https://capink.pro · CAPDESIS S.A. de C.V.`,
  );
  y = TOP_Y - bannerH - 6;

  // Quick package box
  const pkgBoxH = 44;
  drawRectFill(MARGIN_X, y - pkgBoxH + 10, CONTENT_W, pkgBoxH, TINT_BLUE_BG);
  drawRectStroke(MARGIN_X, y - pkgBoxH + 10, CONTENT_W, pkgBoxH, ACCENT_BLUE, 0.8);
  drawText(
    "F2",
    9.5,
    MARGIN_X + 12,
    y - 4,
    INK_PRIMARY,
    "Incluido en cada descarga y compra de CapInk Pro:",
  );
  drawText(
    "F1",
    9.0,
    MARGIN_X + 12,
    y - 20,
    INK_BODY,
    "Ejecutable nativo capink (Windows / macOS / Linux) + CapInk-User-Manual.pdf + USER_MANUAL.md + Licencias.",
  );
  y -= pkgBoxH + 14;

  // Render Sections
  for (const sec of SECTIONS) {
    ensureSpace(58);
    y -= 6;
    drawText("F2", 13.0, MARGIN_X, y, INK_PRIMARY, sec.title);
    y -= 6;
    drawRectFill(MARGIN_X, y, CONTENT_W, 1.4, ACCENT_BLUE);
    y -= 14;

    for (const p of sec.paragraphs ?? []) {
      const wrapped = wrapText(p, CONTENT_W, 9.8);
      for (const line of wrapped) {
        ensureSpace(15);
        drawText("F1", 9.8, MARGIN_X, y, INK_BODY, line);
        y -= 13.5;
      }
      y -= 4;
    }

    if (sec.bullets && sec.bullets.length > 0) {
      for (const b of sec.bullets) {
        const wrapped = wrapText(b, CONTENT_W - 16, 9.5);
        for (let idx = 0; idx < wrapped.length; idx++) {
          ensureSpace(15);
          if (idx === 0) {
            drawText("F2", 9.5, MARGIN_X + 4, y, ACCENT_BLUE, "•");
          }
          drawText("F1", 9.5, MARGIN_X + 15, y, INK_BODY, wrapped[idx]);
          y -= 13.0;
        }
        y -= 2;
      }
      y -= 4;
    }

    if (sec.table) {
      const { headers, rows, colRatios } = sec.table;
      const ratios =
        Array.isArray(colRatios) && colRatios.length === headers.length
          ? colRatios
          : headers.length === 2
            ? [0.36, 0.64]
            : [0.30, 0.23, 0.47];
      const colWidths = ratios.map((r) => CONTENT_W * r);

      const renderTableHeader = () => {
        const hdrH = 20;
        drawRectFill(MARGIN_X, y - hdrH + 13, CONTENT_W, hdrH, HEADER_BG);
        let cx = MARGIN_X + 6;
        for (let c = 0; c < headers.length; c++) {
          drawText("F2", 8.8, cx, y - 1, WHITE, headers[c]);
          cx += colWidths[c];
        }
        y -= hdrH + 2;
      };

      const firstRowLines = rows.length
        ? Math.max(
            ...rows[0].map((cell, c) =>
              wrapText(cell, colWidths[c] - 12, 8.6, c === 1 && headers[c].includes("Atajo")).length,
            ),
          )
        : 1;
      const firstRowH = firstRowLines * 11.5 + 7;
      ensureSpace(22 + firstRowH);
      renderTableHeader();

      for (let rIdx = 0; rIdx < rows.length; rIdx++) {
        const row = rows[rIdx];
        const cellLines = row.map((cell, c) =>
          wrapText(cell, colWidths[c] - 12, 8.6, c === 1 && headers[c].includes("Atajo")),
        );
        const maxLines = Math.max(...cellLines.map((l) => l.length));
        const rowH = maxLines * 11.5 + 7;

        if (y - rowH < BOTTOM_Y) {
          flushPage();
          renderTableHeader();
        }

        if (rIdx % 2 === 1) {
          drawRectFill(MARGIN_X, y - rowH + 11, CONTENT_W, rowH, TINT_ROW_BG);
        }
        drawRectStroke(MARGIN_X, y - rowH + 11, CONTENT_W, rowH, BORDER_LIGHT, 0.4);

        let cx = MARGIN_X + 6;
        for (let c = 0; c < row.length; c++) {
          const isShortcut = c === 1 && row[c].includes("Ctrl+");
          const fontKey = isShortcut ? "F3" : c === 0 ? "F2" : "F1";
          const color = c === 0 ? INK_PRIMARY : INK_BODY;
          for (let li = 0; li < cellLines[c].length; li++) {
            drawText(fontKey, 8.6, cx, y - li * 11.5, color, cellLines[c][li]);
          }
          cx += colWidths[c];
        }
        y -= rowH;
      }
      y -= 10;
    }

    if (sec.callout) {
      const wrapped = wrapText(sec.callout, CONTENT_W - 22, 9.1);
      const boxH = wrapped.length * 12.5 + 12;
      ensureSpace(boxH + 8);
      drawRectFill(MARGIN_X, y - boxH + 11, CONTENT_W, boxH, TINT_BLUE_BG);
      drawRectFill(MARGIN_X, y - boxH + 11, 3.5, boxH, ACCENT_BLUE);
      for (let i = 0; i < wrapped.length; i++) {
        drawText("F1", 9.1, MARGIN_X + 11, y - 2 - i * 12.5, INK_PRIMARY, wrapped[i]);
      }
      y -= boxH + 10;
    }
  }

  flushPage();

  // Add running headers & footers with exact page numbers
  const totalPages = pages.length;
  for (let i = 0; i < totalPages; i++) {
    const pOps = pages[i];
    if (i > 0) {
      pOps.unshift(
        "0.85 0.88 0.93 RG 0.5 w " +
          `${MARGIN_X} ${(PAGE_H - 36).toFixed(2)} m ${(PAGE_W - MARGIN_X).toFixed(2)} ${(PAGE_H - 36).toFixed(2)} l S`,
        `BT /F1 8.0 Tf 0.43 0.48 0.56 rg 1 0 0 1 ${MARGIN_X} ${(PAGE_H - 29).toFixed(2)} Tm ${pdfStrLiteral(`CapInk v${VERSION} - Manual Oficial de Usuario`)} Tj ET`,
        `BT /F3 8.0 Tf 0.31 0.49 1.00 rg 1 0 0 1 ${(PAGE_W - MARGIN_X - 90).toFixed(2)} ${(PAGE_H - 29).toFixed(2)} Tm ${pdfStrLiteral("https://capink.pro")} Tj ET`,
      );
    }
    pOps.push(
      `0.85 0.88 0.93 RG 0.5 w ${MARGIN_X} 38.00 m ${(PAGE_W - MARGIN_X).toFixed(2)} 38.00 l S`,
      `BT /F1 8.0 Tf ${INK_MUTED[0]} ${INK_MUTED[1]} ${INK_MUTED[2]} rg 1 0 0 1 ${MARGIN_X} 26.00 Tm ${pdfStrLiteral("CAPDESIS S.A. de C.V. · Open Source MIT/Apache-2.0 · Bundle App + Manual")} Tj ET`,
      `BT /F2 8.0 Tf ${INK_MUTED[0]} ${INK_MUTED[1]} ${INK_MUTED[2]} rg 1 0 0 1 ${(PAGE_W - MARGIN_X - 58).toFixed(2)} 26.00 Tm ${pdfStrLiteral(`Página ${i + 1} / ${totalPages}`)} Tj ET`,
    );
  }

  // Assemble PDF objects
  // 1: Catalog, 2: Pages, 3: F1 Helvetica, 4: F2 Helvetica-Bold, 5: F3 Courier, 6..: Page + Content pairs
  const objects = [];
  const pageObjNums = [];
  let nextObj = 6;
  for (let i = 0; i < pages.length; i++) {
    pageObjNums.push(nextObj);
    nextObj += 2;
  }

  objects.push(`1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n`);
  objects.push(
    `2 0 obj\n<< /Type /Pages /Kids [${pageObjNums.map((n) => `${n} 0 R`).join(" ")}] /Count ${pageObjNums.length} >>\nendobj\n`,
  );
  objects.push(
    `3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>\nendobj\n`,
  );
  objects.push(
    `4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>\nendobj\n`,
  );
  objects.push(
    `5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>\nendobj\n`,
  );

  for (let i = 0; i < pages.length; i++) {
    const pageId = pageObjNums[i];
    const contentId = pageId + 1;
    const stream = pages[i].join("\n") + "\n";
    const streamLen = Buffer.byteLength(stream, "latin1");
    objects.push(
      `${pageId} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${PAGE_W} ${PAGE_H}] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents ${contentId} 0 R >>\nendobj\n`,
    );
    objects.push(
      `${contentId} 0 obj\n<< /Length ${streamLen} >>\nstream\n${stream}endstream\nendobj\n`,
    );
  }

  // Deterministic Info object
  const infoId = nextObj;
  objects.push(
    `${infoId} 0 obj\n<< /Title ${pdfStrLiteral(DOC_TITLE)} /Author (CAPDESIS S.A. de C.V.) /Creator (CapInk Manual Generator) /Producer (CapInk Deterministic PDF 1.4) >>\nendobj\n`,
  );

  const chunks = ["%PDF-1.4\n%\xE2\xE3\xCF\xD3\n"];
  let offset = Buffer.byteLength(chunks[0], "latin1");
  const xrefOffsets = [0];

  for (const objStr of objects) {
    xrefOffsets.push(offset);
    chunks.push(objStr);
    offset += Buffer.byteLength(objStr, "latin1");
  }

  const startXref = offset;
  const totalObjs = objects.length + 1;
  chunks.push(`xref\n0 ${totalObjs}\n`);
  chunks.push("0000000000 65535 f \n");
  for (let i = 1; i < xrefOffsets.length; i++) {
    chunks.push(`${String(xrefOffsets[i]).padStart(10, "0")} 00000 n \n`);
  }
  chunks.push(
    `trailer\n<< /Size ${totalObjs} /Root 1 0 R /Info ${infoId} 0 R >>\nstartxref\n${startXref}\n%%EOF\n`,
  );

  const pdfText = chunks.join("");
  return {
    buffer: Buffer.from(pdfText, "latin1"),
    pageCount: pages.length,
  };
}

function validatePdfBuffer(buf) {
  const head = buf.subarray(0, 8).toString("latin1");
  if (!head.startsWith("%PDF-1.4")) {
    throw new Error(`Invalid PDF header: ${head}`);
  }
  const text = buf.toString("latin1");
  if (!text.trimEnd().endsWith("%%EOF")) {
    throw new Error("PDF missing trailing %%EOF marker");
  }
  const match = /startxref\s+(\d+)\s+%%EOF/.exec(text);
  if (!match) {
    throw new Error("PDF missing valid startxref");
  }
  const xrefOffset = Number(match[1]);
  if (!text.slice(xrefOffset, xrefOffset + 4).startsWith("xref")) {
    throw new Error(`startxref offset ${xrefOffset} does not point to xref table`);
  }
  // Verify every object offset points to `<id> 0 obj`
  const xrefBlock = text.slice(xrefOffset);
  const entryRegex = /^(\d{10}) 00000 n $/gm;
  let objIndex = 1;
  let entryMatch;
  while ((entryMatch = entryRegex.exec(xrefBlock)) !== null) {
    const objOff = Number(entryMatch[1]);
    const prefix = text.slice(objOff, objOff + 20);
    if (!prefix.startsWith(`${objIndex} 0 obj`)) {
      throw new Error(`xref entry ${objIndex} at ${objOff} points to "${prefix}"`);
    }
    objIndex++;
  }
}

/**
 * Guards the user-facing manual against regressing to release commands that pass `--pubkey-hex`.
 * Release binaries reject that flag (only debug builds honor it), so any command line invoking
 * `capink --...` with `--pubkey-hex` is a documentation defect.
 */
function validateManualMarkdown(mdText) {
  const violations = [];
  const lines = mdText.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (/capink(?:\.exe)?\s+--/.test(line) && line.includes("--pubkey-hex")) {
      violations.push(
        `line ${i + 1}: end-user CLI command must not pass --pubkey-hex (release builds reject it): ${line.trim()}`,
      );
    }
  }
  if (violations.length > 0) {
    throw new Error(`Invalid User Manual CLI instructions:\n${violations.join("\n")}`);
  }
  const normalized = mdText.replace(/`/g, "").toLowerCase();
  if (!normalized.includes("--pubkey-hex")) {
    throw new Error(
      "Invalid User Manual: missing the debug-only documentation for --pubkey-hex",
    );
  }
  if (!/(clave pública|public key)[^.]*embebida|(clave pública|public key)[^.]*embedded/.test(normalized)) {
    throw new Error(
      "Invalid User Manual: must document that release builds use only the embedded public key",
    );
  }
  if (!/--pubkey-hex[^.]*solo se aceptan? en builds debug|--pubkey-hex[^.]*only honored in debug/.test(normalized)) {
    throw new Error(
      "Invalid User Manual: must document that --pubkey-hex is accepted only in debug builds",
    );
  }
}

function main() {
  const mdText = buildMarkdown();
  validateManualMarkdown(mdText);
  const mdBuf = Buffer.from(mdText, "utf8");
  const { buffer: pdfBuf, pageCount } = buildPdfBytes();
  validatePdfBuffer(pdfBuf);

  if (pageCount < 4) {
    throw new Error(`Expected >= 4 pages in User Manual PDF, got ${pageCount}`);
  }

  if (bundleDir) {
    fs.mkdirSync(bundleDir, { recursive: true });
    fs.writeFileSync(path.join(bundleDir, "USER_MANUAL.md"), mdBuf);
    fs.writeFileSync(path.join(bundleDir, "CapInk-User-Manual.pdf"), pdfBuf);
    console.log(`MANUAL_STAGED: v${VERSION}, ${pageCount} pages, PDF ${pdfBuf.length} B, Markdown ${mdBuf.length} B`);
    return;
  }

  if (options.check) {
    for (const [label, filePath, expected] of [
      ["USER_MANUAL.md", MD_PATH, mdBuf],
      ["docs/CapInk-User-Manual.pdf", DOCS_PDF_PATH, pdfBuf],
      ["web/site/public/CapInk-User-Manual.pdf", SITE_PDF_PATH, pdfBuf],
    ]) {
      if (!fs.existsSync(filePath)) {
        console.error(`ERROR: missing ${label} at ${filePath}`);
        process.exit(1);
      }
      const actual = fs.readFileSync(filePath);
      if (!actual.equals(expected)) {
        console.error(
          `ERROR: ${label} is out of sync with scripts/generate-manual.mjs (run node scripts/generate-manual.mjs)`,
        );
        process.exit(1);
      }
    }
    console.log(
      `MANUAL_CHECK_OK: ${pageCount} pages, PDF ${pdfBuf.length} B, Markdown ${mdBuf.length} B (byte-identical across docs/ and web/site/public/)`,
    );
    return;
  }

  fs.mkdirSync(path.dirname(MD_PATH), { recursive: true });
  fs.mkdirSync(path.dirname(SITE_PDF_PATH), { recursive: true });
  fs.writeFileSync(MD_PATH, mdBuf);
  fs.writeFileSync(DOCS_PDF_PATH, pdfBuf);
  fs.writeFileSync(SITE_PDF_PATH, pdfBuf);
  console.log(
    `MANUAL_GENERATED: ${pageCount} pages, PDF ${pdfBuf.length} B, Markdown ${mdBuf.length} B`,
  );
}

if (isDirectRun) {
  main();
}

export {
  SECTIONS,
  buildMarkdown,
  buildPdfBytes,
  validateManualMarkdown,
  validatePdfBuffer,
};
