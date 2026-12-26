# CapInk `v0.2.1` *(Arquitectura v2.1)* - Manual Oficial de Usuario

> **Anotación en pantalla en tiempo real sobre Rust nativo · Windows Direct2D GPU · macOS / Linux Core & CLI · FFI Móvil · Stream Deck SDK v2**
> Versión PDF descargable incluida en cada release y en `https://capink.pro/CapInk-User-Manual.pdf`

## Índice rápido

- [1. Introducción, Arquitectura y Plataformas](#1-introducción-arquitectura-y-plataformas)
- [2. Instalación, Primer Arranque y Modo Ratón Normal](#2-instalación-primer-arranque-y-modo-ratón-normal)
- [3. Las 13 Herramientas de Anotación y Control de Grosor](#3-las-13-herramientas-de-anotación-y-control-de-grosor)
- [4. Figuras: Relleno Opcional, Estilo de Trazo y Tecla Shift](#4-figuras-relleno-opcional-estilo-de-trazo-y-tecla-shift)
- [5. Pizarras, Multi-Página (BoardDeck), Congelar+Zoom y Efectos](#5-pizarras-multi-página-boarddeck-congelarzoom-y-efectos)
- [6. Ventana Nativa de Configuración y Atajos (EN / ES)](#6-ventana-nativa-de-configuración-y-atajos-en--es)
- [7. Referencia Completa de Atajos Mnemotécnicos por Defecto](#7-referencia-completa-de-atajos-mnemotécnicos-por-defecto)
- [8. Rendimiento 60-480Hz+, Multi-Monitor y Barra Sigilosa](#8-rendimiento-60-480hz-multi-monitor-y-barra-sigilosa)
- [9. CLI, Automatización OSC/TCP y Stream Deck SDK v2](#9-cli-automatización-osctcp-y-stream-deck-sdk-v2)
- [10. Descarga, Compra de CapInk Pro, Activación y Auto-Updates](#10-descarga-compra-de-capink-pro-activación-y-auto-updates)
- [11. Seguridad (MITRE T1056.001), Privacidad y Solución de Problemas](#11-seguridad-mitre-t1056001-privacidad-y-solución-de-problemas)

---

## 1. Introducción, Arquitectura y Plataformas

CapInk es una suite de anotación en pantalla de latencia ultrabaja diseñada para clases en vivo de programación, matemáticas, arquitectura de sistemas, tutoriales y transmisiones técnicas. Está programada en Rust nativo sin WebView, Chromium ni Electron, lo que permite un binario compacto (< 2.5 MiB por arquitectura; el binario universal de macOS contiene dos y pesa unos 3.0 MiB) y cero repintados en reposo (0% CPU cuando no estás dibujando).

En Windows 10 y Windows 11 (x86_64 y arm64), CapInk utiliza Direct2D 1.1, DirectWrite y DirectComposition con respaldo de renderizador tiled multi-núcleo en CPU (hasta 64 hilos lógicos) para garantizar trazos fluidos desde 60 Hz hasta 480 Hz+.

| Plataforma / Módulo | Estado actual (v0.2.1) | Capacidades principales |
| --- | --- | --- |
| Windows 10/11 (x64 & ARM64) | Nativo GPU en vivo | Overlay transparente Direct2D/DirectComposition, Freeze+Zoom, lápiz 240Hz+, Barra Sigilosa OBS, Bandeja y Ventana de Configuración. |
| macOS (Universal / ARM64 / x64) | Core / CLI / Bridge listos | Motor vectorial, exportador PDF/PNG, OSC/TCP Stream Deck, licencia Ed25519 y suite P01-P09. Overlay Cocoa/Metal en v0.3+. |
| Linux (x86_64 & ARM64) | Core / CLI / Bridge listos | Mismas capacidades Core/CLI/OSC/PDF/PNG compiladas con Full RELRO. Overlay nativo Wayland/XShape en v0.3+. |
| Android & iOS / iPadOS | FFI C-ABI listo (40 exports) | Biblioteca compartida capink-ffi + encabezado include/capink.h listos para Kotlin/JNI y Swift/PencilKit. |

> **Nota:** En v0.2.1, el overlay interactivo de pantalla completa se ejecuta de forma nativa en Windows 10/11; macOS y Linux ejecutan el motor Core, exportación PDF/PNG, puente remoto Stream Deck y benchmark P01-P09 mientras los shells nativos de ventana completan su desarrollo para v0.3+.

---

## 2. Instalación, Primer Arranque y Modo Ratón Normal

El ejecutable capink.exe compila con subsistema GUI de Windows (PE Subsystem = 2), por lo que al abrirlo desde el Explorador, menú Inicio o acceso directo inicia directamente sin mostrar una consola de terminal detrás.

Para alternar entre dibujar en pantalla y usar tu computadora normalmente con el ratón (clic en ventanas, código o navegador) sin tener que cerrar y volver a abrir CapInk, usa cualquiera de estas tres vías:

- Atajo rápido para usar el mouse normal (Clic Transparente): Ctrl + Shift + Space. Púlsalo una vez para pasar clics al escritorio manteniendo tus trazos visibles; púlsalo otra vez para volver a dibujar al instante.
- Tecla Esc mientras el lienzo está activo: activa el modo clic transparente o sale del modo dibujo según tu herramienta activa.
- Mostrar u ocultar todo el overlay: Ctrl + Shift + D (o clic en el icono de bandeja del sistema / botón Mostrar/Ocultar de la barra flotante).
- Si prefieres modo portable, descomprime el archivo ZIP de GitHub Releases en cualquier carpeta (por ejemplo C:\Herramientas\CapInk\) junto con este manual PDF y ejecuta capink.exe.

---

## 3. Las 13 Herramientas de Anotación y Control de Grosor

CapInk incluye 13 herramientas diseñadas para explicar código, diagramas y flujos complejos sobre cualquier ventana o pizarra.

- Ajuste continuo de grosor: usa Ctrl + Shift + [ para adelgazar el trazo y Ctrl + Shift + ] para engrosarlo en tiempo real.
- También puedes girar la rueda del ratón sobre el lienzo (o usar la barra flotante / submenú XS..XL en la bandeja del sistema) para ajustar el tamaño de cada herramienta, el radio del Spotlight o el diámetro de la Lupa.

| Herramienta | Atajo por defecto | Uso recomendado |
| --- | --- | --- |
| Pluma (Pen) | Ctrl+Shift+P | Dibujo libre con suavizado One-Euro 240Hz+ y sensibilidad de presión/inclinación. |
| Resaltador (Highlighter) | Ctrl+Shift+H | Subrayado translúcido para destacar líneas de código o párrafos. |
| Borrador de trazo | Ctrl+Shift+E | Elimina trazos o figuras tocadas de forma precisa. |
| Borrador de área (EraserArea) | Menú / Barra / OSC | Limpia trazos, figuras y texto dentro de un radio ampliado de barrido. |
| Flecha (Arrow) | Ctrl+Shift+A | Conecta componentes, llamadas entre funciones y diagramas. |
| Rectángulo (Rect) | Ctrl+Shift+R | Encierra bloques o módulos. Con contorno limpio por defecto (relleno opcional). |
| Óvalo / Elipse (Ellipse) | Ctrl+Shift+O | Rodea nodos o conceptos clave; soporta fondo activable. |
| Línea recta (Line) | Ctrl+Shift+Alt+L | Trazos rectos precisos o diagramas técnicos. |
| Bloque de Texto / Markdown | Ctrl+Shift+T | Anota notas multi-línea o código con fuentes del sistema (DirectWrite), Negrita (Ctrl+B), Cursiva (Ctrl+I), Tarjeta de contraste (Ctrl+K), pegado Ctrl+V y doble clic para re-editar con Undo/Redo. |
| Paso numerado (1, 2, 3) | Ctrl+Shift+1 | Inserta insignias secuenciales automáticas para explicar algoritmos paso a paso. |
| Puntero Láser (Laser) | Ctrl+Shift+L | Trazo temporal que se desvanece solo tras unos segundos. |
| Foco (Spotlight) | Ctrl+Shift+S | Oscurece el resto de la pantalla dejando iluminada el área bajo el cursor. |
| Mosaico Privacidad (Redact) | Ctrl+Shift+Alt+R | Censura al instante tokens, contraseñas o datos sensibles en vivo (captura automática al primer trazo) y en PDF. |

---

## 4. Figuras: Relleno Opcional, Estilo de Trazo y Tecla Shift

A diferencia de herramientas donde los rectángulos y elipses tapan el contenido con un fondo fijo, en CapInk las figuras inician solo con contorno (shape_filled = false) tanto en la aplicación Windows como en la demo interactiva de capink.pro.

- Activar o quitar fondo en figuras: presiona Ctrl + Shift + F, haz clic en el botón Relleno (ToggleFill) de la barra expandida, selecciona Relleno en Figuras en el menú de la bandeja o marca la casilla dentro de Configuración y Atajos.
- Invertir relleno por trazo (Alt + Arrastrar): mantén presionada la tecla Alt mientras dibujas un rectángulo o elipse para invertir temporalmente su relleno.
- Estilo de borde (Sólido / Guiones / Punteado): presiona Ctrl + Shift + Alt + D, haz clic en el botón Estilo de trazo de la barra o elígelo en el submenú de la bandeja.
- Restricción geométrica con Shift: mantén presionada la tecla Shift mientras arrastras para dibujar cuadrados perfectos, círculos exactos o líneas y flechas alineadas cada 15 grados.

---

## 5. Pizarras, Multi-Página (BoardDeck), Congelar+Zoom y Efectos

Convierte cualquier clase o demo en un pizarrón multi-página sin salir de tu flujo de trabajo:

- Modos de pizarra y cuadrículas: alterna Transparente, Pizarra Blanca (Ctrl+Shift+W), Pizarra Negra (Ctrl+Shift+B), Pizarra Color Personalizado (Slate, Navy, Forest, Studio, Paper o color hex propio) y fondos de cuadrícula (Lisa, Puntos, Renglones, Cuadrícula) desde la barra, bandeja o Ajustes.
- Múltiples páginas (BoardDeck) y Auto-Guardado PNG: crea páginas nuevas (Ctrl+Shift+N), navega entre ellas (Ctrl+Shift+PgUp / Ctrl+Shift+PgDn) con historial independiente y activa el auto-guardado PNG automático antes de limpiar u ocultar el lienzo.
- Aviso al salir: las anotaciones viven solo en memoria. En versiones posteriores a la 0.2.1, si al salir queda alguna que no está en un PDF o PNG exportado, CapInk pregunta antes de cerrar. Un cierre forzado, un fallo o el apagado de Windows las pierde, así que exporta lo que quieras conservar.
- Congelar + Zoom en vivo (Freeze+Zoom) y Difuminar en 1 clic: pulsa Ctrl+Shift+Alt+Z para congelar vía BitBlt GDI, hacer zoom y moverte con el botón central; con Privacidad (Redact) el primer trazo captura el fondo automáticamente sin tener que congelar antes.
- Lupa 2.5x, Foco Inteligente y Temporizador: activa la Lupa (Ctrl+Shift+M), el Foco (Spotlight) con modo Foco Sigue al Cursor y oscurecimiento 35%-85%, y el Temporizador MM:SS (Ctrl+Shift+Alt+T) con 0% CPU entre ticks.
- Presenter Studio Pack (Presentify + FaceScreen + KeyScreen): Halo de Cursor click-through (Ctrl+Shift+Alt+H; forma Círculo o Cuadrado Suave, borde sólido o punteado, 4 colores y 3 tamaños); Cámara Flotante Media Foundation con apagado inmediato del LED físico (Ctrl+Shift+Alt+V; 6 formas: Círculo, Cuadrado, Cuadrado Suave, Óvalo Vertical, Retrato 3:4 y 16:9; zoom 1.0x-3.0x por Ctrl+Rueda/menú/OSC; 5 filtros de color incluyendo B&N y Contraste Estudio; 4 aros de luz virtual; sombra suave; etiqueta de nombre; opacidad 35%-100%; y exclusión de captura WDA_EXCLUDEFROMCAPTURE para OBS); y KeyCast / KeyScreen (Ctrl+Shift+Alt+K) con 6 formatos visuales (Teclas 3D, Cápsula Cristal, Tarjeta Clara, Burbuja Chat, Cinta Minimal y Alto Contraste), 6 posiciones, escala 75%-160%, opacidad 45%-100%, 1-5 filas visibles, símbolos compactos, repeticiones x2 y clics izq./der./central + rueda del ratón.
- Alcance privado de KeyScreen y efectos universales: KeyScreen muestra atajos globales acotados de CapInk, navegación y escritura sobre texto/lienzo activo, clics/rueda en el lienzo y comandos Stream Deck/OSC sin instalar ningún keylogger global (cero APIs bloqueadas por MITRE T1056.001). Además, Auto-Borrado / Vaporizar (Ctrl+Shift+Alt+F, 1.5s-8.0s) desvanece trazos, figuras, bloques de texto e insignias de pasos, junto con Tinta Arcoíris (Ctrl+Shift+Alt+C), Ondas en clics izq./der./central y exportación a Portapapeles, PNG o PDF.

---

## 6. Ventana Nativa de Configuración y Atajos (EN / ES)

CapInk integra una ventana nativa Win32 de Configuración y Atajos (CapInkSettingsWindow) que aplica cambios en vivo sin necesidad de reiniciar la aplicación.

- Cómo abrirla: haz clic en el icono de Ajustes (engranaje) en la barra expandida, haz clic derecho sobre la barra -> Configuración y Atajos..., o abre el menú de bandeja del sistema -> Configuración y Atajos...
- Opciones generales, Cámara Flotante y KeyScreen (diseño de 3 columnas sin solapamientos): configura en vivo Relleno, Estilo de trazo, Idioma (EN/ES), Tema, Fuentes DirectWrite, Auto-Borrado y duración (1.5s-8.0s), Tinta Arcoíris, Auto-Guardado PNG, Foco Sigue al Cursor y oscurecimiento, Cuadrícula, Pizarra de color propio, Halo (forma Círculo/Cuadrado Suave, punteado, color), la suite completa de Cámara Flotante (6 formas, 5 filtros, 4 aros de luz, zoom 1x-3x, opacidad, tamaño, sombra, etiqueta personalizada y ocultar de OBS) y KeyScreen (6 formatos con vista previa redondeada 3D en vivo, posición, escala, opacidad y filas).
- Configuración de texto y tipografía: elige cualquier fuente instalada en Windows vía DirectWrite (o entre 10 presets instantáneos como Segoe UI, Consolas, Cascadia Code, Georgia y Calibri), ajusta tamaño en DIP, y activa Negrita, Cursiva o Tarjeta de fondo contrastada en tiempo real.
- Edición avanzada y re-edición de texto: mientras escribes usa Ctrl+V (pegar), Arriba/Abajo (navegar líneas), Ctrl+Retroceso (borrar palabra), Ctrl+B/I (Negrita/Cursiva), Ctrl+F (ciclar fuente) y Ctrl+K (tarjeta de contraste). Haz doble clic sobre cualquier texto ya fijado para editarlo de nuevo con soporte completo Undo/Redo.
- Editor visual de atajos: elige tu distribución (US ANSI o LATAM AltGr-Safe), selecciona cualquiera de las 41 acciones configurables, haz clic en el cuadro de captura y presiona la nueva combinación (54 teclas soportadas).
- Validación en tiempo real: mientras editas atajos en Configuración, los hotkeys globales del overlay se pausan automáticamente y CapInk bloquea colisiones con AltGr (Ctrl+RAlt en LATAM) o duplicados antes de guardar de forma atómica en config.json.

---

## 7. Referencia Completa de Atajos Mnemotécnicos por Defecto

Todos los atajos por defecto usan Ctrl+Shift (o Ctrl+Shift+Alt para acciones secundarias) para seguir iniciales fáciles de recordar, respetar los atajos de editores como VS Code y evitar cualquier conflicto con AltGr en teclados de Latinoamérica.

| Acción | Atajo por defecto | Grupo |
| --- | --- | --- |
| Mostrar / Ocultar Overlay | Ctrl+Shift+D | Overlay |
| Modo clic transparente (usar ratón normal) | Ctrl+Shift+Space | Overlay |
| Ocultar / Mostrar barra en captura OBS | Ctrl+Shift+V | Overlay |
| Congelar pantalla + Zoom | Ctrl+Shift+Alt+Z | Overlay |
| Pluma (Pen) | Ctrl+Shift+P | Herramientas |
| Resaltador (Highlighter) | Ctrl+Shift+H | Herramientas |
| Borrador de trazo (Eraser) | Ctrl+Shift+E | Herramientas |
| Flecha (Arrow) | Ctrl+Shift+A | Herramientas |
| Rectángulo (Rectangle) | Ctrl+Shift+R | Herramientas |
| Óvalo / Elipse (Ellipse) | Ctrl+Shift+O | Herramientas |
| Línea (Line) | Ctrl+Shift+Alt+L | Herramientas |
| Bloque de Texto / Markdown | Ctrl+Shift+T | Herramientas |
| Paso numerado (Step 1-2-3) | Ctrl+Shift+1 | Herramientas |
| Puntero Láser (Laser) | Ctrl+Shift+L | Herramientas |
| Foco (Spotlight) | Ctrl+Shift+S | Herramientas |
| Mosaico Privacidad (Redact) | Ctrl+Shift+Alt+R | Herramientas |
| Alternar relleno en figuras | Ctrl+Shift+F | Estilo / Efectos |
| Ciclar fuente de texto (10 presets + sistema) | Ctrl+Shift+Alt+A | Estilo / Efectos |
| Alternar tarjeta de fondo en texto | Ctrl+Shift+Alt+B | Estilo / Efectos |
| Ciclar estilo de trazo (Sólido/Guión/Punto) | Ctrl+Shift+Alt+D | Estilo / Efectos |
| Siguiente color de paleta | Ctrl+Shift+C | Estilo / Efectos |
| Alternar tinta desvaneciente | Ctrl+Shift+Alt+F | Estilo / Efectos |
| Alternar tinta arcoíris | Ctrl+Shift+Alt+C | Estilo / Efectos |
| Alternar Lupa 2.5x | Ctrl+Shift+M | Estilo / Efectos |
| Alternar Temporizador | Ctrl+Shift+Alt+T | Estilo / Efectos |
| Alternar Halo de Cursor | Ctrl+Shift+Alt+H | Presenter Studio |
| Alternar Cámara Flotante | Ctrl+Shift+Alt+V | Presenter Studio |
| Alternar Visualizador KeyCast | Ctrl+Shift+Alt+K | Presenter Studio |
| Alternar Pizarra Blanca | Ctrl+Shift+W | Pizarra y Páginas |
| Alternar Pizarra Negra | Ctrl+Shift+B | Pizarra y Páginas |
| Deshacer (Undo) | Ctrl+Shift+Z | Pizarra y Páginas |
| Rehacer (Redo) | Ctrl+Shift+Y | Pizarra y Páginas |
| Limpiar pizarra actual | Ctrl+Shift+X | Pizarra y Páginas |
| Nueva página en blanco | Ctrl+Shift+N | Pizarra y Páginas |
| Página anterior | Ctrl+Shift+PgUp | Pizarra y Páginas |
| Página siguiente | Ctrl+Shift+PgDn | Pizarra y Páginas |
| Captura al portapapeles | Ctrl+Shift+Alt+S | Captura y Export |
| Guardar instantánea PNG | Ctrl+Shift+Alt+P | Captura y Export |
| Exportar PDF multipágina | Ctrl+Shift+Alt+E | Captura y Export |
| Reducir grosor de trazo | Ctrl+Shift+[ | Grosor |
| Aumentar grosor de trazo | Ctrl+Shift+] | Grosor |

---

## 8. Rendimiento 60-480Hz+, Multi-Monitor y Barra Sigilosa

CapInk detecta automáticamente la frecuencia nativa de refresco de cada monitor mediante EnumDisplaySettingsW/DEVMODEW para adaptarse tanto a monitores estándar de 60 Hz como a paneles de 120 Hz, 144 Hz, 240 Hz, 360 Hz y 480 Hz+.

- Refresco configurable (Frecuencia / FPS): elige Auto (coincide con los Hz del monitor activo), 60, 120, 144, 240, 360 o Sin límite desde el menú de bandeja o con el argumento --max-fps.
- Perfiles de hardware: Auto (recomendado), Eco, Balanced, Performance y Ultra escalando el RenderWorkerPool paralelo según núcleos CPU, RAM, batería y adaptador DXGI (NVIDIA / AMD / Intel / WARP).
- Multi-monitor y pantallas ultrawide: modo Todo el Escritorio (AllMonitors), Seguir Monitor Activo (ActiveMonitor) o Monitor Específico con márgenes ergonómicos automáticos en resoluciones 3440x1440 / 5120x1440.
- Stylus y Palm Rejection: soporta GetPointerPenInfoHistory y carga dinámica de Wintab32.dll con enrutado automático de borrador trasero (PEN_FLAG_ERASER) y bloqueo de palma de 350 ms tras levantar el lápiz.
- Barra Sigilosa (WDA_EXCLUDEFROMCAPTURE): la barra de herramientas puede ocultarse ante OBS Studio, Zoom, Discord y Teams mientras tus trazos siguen visibles para tu audiencia.

---

## 9. CLI, Automatización OSC/TCP y Stream Deck SDK v2

Además de la interfaz gráfica, capink.exe ofrece opciones de línea de comandos para verificación reproducible, diagnóstico seguro y automatización.

| Parámetro CLI / Endpoint | Función |
| --- | --- |
| capink --smoke --bench --json | Ejecuta la suite determinista P01-P09 (memoria RSS, latencia p50/p95/p99, PDF, Ed25519, SVG, OSC) y reporta JSON. |
| capink --json | Con --smoke, --bench, --check-env, --activate, --account-status o --verify-update-manifest imprime el resultado como JSON. Los modos --check-env, --diag-zip, --activate, --account-status y --verify-update-manifest son excluyentes entre si y con --smoke/--bench: combinarlos devuelve un error. |
| capink --check-env [--json] | Inspecciona monitores, escalas DPI, frecuencia Hz, Wintab32, GPU Direct2D y perfil de hardware recomendado. |
| capink --config <ruta.json> | Especifica una ruta personalizada de config.json para perfiles independientes o portables. |
| capink --lang es --theme dark --profile auto --max-fps 240 --monitor active | Sobreescribe idioma, tema, perfil de rendimiento, FPS y monitor al arrancar. |
| capink --diag-zip <ruta.zip> | Exporta diagnóstico comprimido tras limpiar rutas de usuario, correos, auth_token y tokens CAPINK1.*. |
| OSC 1.0 (127.0.0.1:9001) | Rutas /capink/tool, /capink/cursor_highlight, /capink/camera/{toggle,shape,mirror}, /capink/keycast/toggle, /capink/keycast/style, /capink/keycast, /capink/timer/*, /capink/loupe/toggle, etc. |
| TCP JSON-RPC (127.0.0.1:9002) | Canal local endurecido (8 KiB/línea, require_auth: true por defecto con SHA-256 en tiempo constante) para Stream Deck. |
| Plugin Stream Deck SDK v2 (23 acciones) | Paquete com.capdesis.capink.sdPlugin listo para Elgato Stream Deck con soporte Node 20 RFC 6455. |

---

## 10. Descarga, Compra de CapInk Pro, Activación y Auto-Updates

CapInk opera bajo un modelo open-core honesto: todas las herramientas de dibujo, exportación PDF/PNG, atajos y API FFI son Open Source (MIT / Apache-2.0) sin funciones bloqueadas. Tanto las descargas gratuitas como las compras de CapInk Pro entregan el paquete completo con la aplicación junto con este Manual de Usuario (CapInk-User-Manual.pdf + USER_MANUAL.md).

- Activar licencia Pro en el equipo: capink --activate <TOKEN_CAPINK1> [--email tu@correo.com].
- Activar en Windows sin consola (versiones posteriores a la 0.2.1): copia el token CAPINK1, abre Configuración y Atajos (también desde la fila de licencia del menú de bandeja) y pulsa Pegar licencia y activar.
- Consultar estado sin exponer tu token: capink --account-status --json (nunca imprime el token completo).
- Verificar manifiesto de actualización firmado: capink --verify-update-manifest manifest.json [--artifact paquete.zip]. Por omisión se exige versión >= la versión del binario (anti-downgrade), plataforma del host (`<so>-<arquitectura>`, p. ej. windows-x86_64, macos-aarch64) y canal configurado (`manual-oss` o `pro-auto-update`); para auditorías offline cruzadas se pueden indicar explícitamente `--min-version <semver>`, `--platform <tag>` y `--channel <canal>`.
- Clave pública de verificación: las builds release verifican licencias y manifiestos únicamente contra la clave pública Ed25519 embebida en el binario al compilar; no se indica ninguna clave por línea de comandos y una build sin clave embebida falla cerrada (sin Pro). El flag --pubkey-hex (y las variables CAPINK_LICENSE_PUBKEY_HEX / CAPINK_UPDATE_PUBKEY_HEX) solo se aceptan en builds debug para desarrollo y pruebas; en release --pubkey-hex se rechaza con error y las variables de entorno se ignoran.
- Hoja de ruta v0.3+: Portal web en capink.pro con Checkout de Stripe, inicio de sesión en Cloudflare y distribución en Microsoft Store (MSIX), Apple App Store y Google Play entregando el mismo paquete App + Manual PDF.

| Modalidad | Qué incluye la descarga / compra | Canal de actualizaciones |
| --- | --- | --- |
| Open Source ($0 · MIT / Apache-2.0) | Archivo portátil ZIP/TAR.GZ con binario nativo capink, CapInk-User-Manual.pdf, USER_MANUAL.md, README.md, licencias y SHA256SUMS.txt. | Actualizaciones manuales desde GitHub Releases o compilando desde el código fuente. |
| CapInk Pro ($19 pago único) | Paquete completo App + CapInk-User-Manual.pdf + licencia offline-first Ed25519 CAPINK1 + soporte prioritario. | Canal continuo de auto-actualizaciones firmadas CAPINK-UPDATE-V1 verificadas con Ed25519 + SHA-256 en tiempo constante. |

---

## 11. Seguridad (MITRE T1056.001), Privacidad y Solución de Problemas

Cada cambio en CAPDESIS/CapInk pasa por escaneo de secretos (Gitleaks), auditoría de dependencias sin CVEs (cargo-audit y npm audit), validación de rutas seguras (bloqueo de symlinks y reparse points en config.json) y cumplimiento verificable.

- Cero keyloggers globales (MITRE T1056.001 + T1125 limpio): CapInk tiene prohibidas a nivel de CI las APIs SetWindowsHookEx, GetAsyncKeyState, GetKeyboardState y RegisterRawInputDevices. Todos los atajos globales usan RegisterHotKey acotado; KeyCast HUD muestra solo tus atajos propios de CapInk y rutas explícitas OSC.
- Cámara Flotante con privacidad estricta (MITRE T1125): la cámara nunca se enciende automáticamente al abrir la app, rechaza comandos OSC /capink/camera/toggle sin token cuando require_auth está activo y cierra la sesión Media Foundation (apagando el LED físico de webcam) antes de destruir la ventana.
- Scrubber de privacidad en 3 capas: ni Debug logs, ni diag.zip ni la salida de consola exponen rutas de usuario, correos electrónicos, auth_token ni tokens CAPINK1.*.
- Si una figura tapa el fondo: verifica en Configuración -> Relleno de figuras o pulsa Ctrl+Shift+F para volver al contorno limpio por defecto.
- Si el ratón queda atrapado dibujando: pulsa Ctrl+Shift+Space (o Esc) para volver al modo clic transparente y operar tus ventanas con normalidad.
- Si necesitas soporte: abre el Manual de Usuario (PDF) desde la bandeja del sistema o adjunta un archivo generado con capink --diag-zip reporte.zip en el repositorio oficial https://github.com/CAPDESIS/CapInk.

---

## Licencia y Contacto

- **Autor:** CAPDESIS S.A. de C.V.
- **Sitio web y demo interactiva:** https://capink.pro/
- **Repositorio y Releases:** https://github.com/CAPDESIS/CapInk
- **Licencia:** Dual **MIT** o **Apache-2.0** (`LICENSE-MIT` / `LICENSE-APACHE`).
