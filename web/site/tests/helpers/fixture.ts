import { translations, type Lang } from "../../src/data/i18n";
import {
  DEMO_FONTS,
  DEMO_SWATCHES,
  DEMO_TOOLS,
  WIDTH_PRESETS,
} from "../../src/data/demo";
import { ENGINEERING_TABS } from "../../src/data/engineering";
import type { RecordingContext } from "./canvas";

const en = translations.en;

export interface RectInit {
  left: number;
  top: number;
  width: number;
  height: number;
}

export const DEFAULT_CANVAS_RECT: RectInit = { left: 10, top: 20, width: 800, height: 600 };

export interface MountOptions {
  canvasRect?: RectInit;
  stageRect?: RectInit;
  /** Skip injecting the demo section (to test missing-canvas behavior). */
  omitDemo?: boolean;
  /** Skip injecting engineering section. */
  omitEngineering?: boolean;
  /** Skip injecting header controls. */
  omitHeader?: boolean;
}

export interface MountedPage {
  canvas: HTMLCanvasElement;
  stage: HTMLElement;
  demo: HTMLElement;
  textInput: HTMLInputElement;
  ctx: RecordingContext;
  canvasRect: RectInit;
  tools: HTMLButtonElement[];
  toolTrack: HTMLElement;
  toolPill: HTMLElement;
  themeButtons: HTMLButtonElement[];
  langButtons: HTMLButtonElement[];
  mobileToggle: HTMLButtonElement;
  mobileNav: HTMLElement;
  mobileLinks: HTMLAnchorElement[];
  engTabs: HTMLButtonElement[];
  engPanels: HTMLElement[];
  swatches: HTMLButtonElement[];
  widthPresets: HTMLButtonElement[];
}

function escText(value: string): string {
  return value.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

function escAttr(value: string): string {
  return escText(value).replace(/"/g, "&quot;");
}

function buildHeadHtml(): string {
  const dict = translations.en;
  return `
    <title>${escText(dict.page_title)}</title>
    <meta id="meta-description" name="description" content="${escAttr(dict.meta_description)}" />
    <meta id="meta-og-locale" property="og:locale" content="en_US" />
    <meta id="meta-og-locale-alt" property="og:locale:alternate" content="es_MX" />
  `;
}

function buildHeaderHtml(): string {
  const themeBtn = (value: "system" | "light" | "dark", active: boolean, labelKey: keyof typeof en) => `
    <button
      type="button"
      data-theme-btn="${value}"
      aria-pressed="${active ? "true" : "false"}"
      aria-label="${escAttr(en[labelKey])}"
      data-i18n-aria-label="${labelKey}"
      class="theme-btn inline-flex ${active ? "bg-[var(--accent)] text-white" : "text-[var(--text-secondary)]"}"
    >${value}</button>`;
  const langBtn = (value: Lang, active: boolean) => `
    <button
      type="button"
      data-lang-btn="${value}"
      aria-pressed="${active ? "true" : "false"}"
      aria-label="${escAttr(value === "en" ? en.lang_en_label : en.lang_es_label)}"
      class="lang-btn ${active ? "bg-[var(--accent)] text-white" : "text-[var(--text-secondary)]"}"
    >${value.toUpperCase()}</button>`;

  return `
    <header id="site-header" class="site-header sticky top-0 z-40">
      <a href="/" class="site-header-brand">
        <img id="logo-img" src="/favicon.svg" alt="${escAttr(en.logo_alt)}" data-i18n-alt="logo_alt" />
        <span data-i18n="brand_badge">${escText(en.brand_badge)}</span>
      </a>
      <nav id="desktop-nav" aria-label="${escAttr(en.primary_nav_label)}" data-i18n-aria-label="primary_nav_label">
        <a href="#demo" data-i18n="nav_demo">${escText(en.nav_demo)}</a>
        <a href="#features" data-i18n="nav_features">${escText(en.nav_features)}</a>
      </nav>
      <div role="group" aria-label="${escAttr(en.theme_selector_label)}" data-i18n-aria-label="theme_selector_label">
        ${themeBtn("system", true, "theme_system_label")}
        ${themeBtn("light", false, "theme_light_label")}
        ${themeBtn("dark", false, "theme_dark_label")}
      </div>
      <div role="group" aria-label="${escAttr(en.lang_selector_label)}" data-i18n-aria-label="lang_selector_label">
        ${langBtn("en", true)}
        ${langBtn("es", false)}
      </div>
      <a href="https://github.com/CAPDESIS/CapInk" target="_blank" rel="noopener noreferrer">
        <span data-i18n="nav_github">${escText(en.nav_github)}</span>
      </a>
      <button
        id="mobile-menu-toggle"
        type="button"
        aria-expanded="false"
        aria-controls="mobile-nav"
        aria-label="${escAttr(en.nav_menu_open)}"
        class="inline-flex min-h-9 min-w-9 items-center justify-center rounded-lg border"
      >
        <span id="mobile-menu-icon-open" class="h-5 w-5" aria-hidden="true">menu</span>
        <span id="mobile-menu-icon-close" class="hidden h-5 w-5" aria-hidden="true">close</span>
      </button>
      <nav
        id="mobile-nav"
        aria-label="${escAttr(en.mobile_nav_label)}"
        data-i18n-aria-label="mobile_nav_label"
        class="hidden border-t border-[var(--border-subtle)] bg-[var(--bg-page)] px-4 pb-4 pt-2 xl:hidden"
      >
        <a href="#demo" class="mobile-nav-link">${escText(en.nav_demo)}</a>
        <a href="#features" class="mobile-nav-link">${escText(en.nav_features)}</a>
        <a href="https://github.com/CAPDESIS/CapInk" class="mobile-nav-link">${escText(en.nav_github)}</a>
      </nav>
    </header>
  `;
}

function buildEngineeringHtml(): string {
  return `
    <section id="architecture">
      <div role="tablist" data-js-only aria-label="${escAttr(en.eng_tablist_label)}">
        ${ENGINEERING_TABS.map(
          (tab, idx) => `
          <button
            type="button"
            role="tab"
            id="eng-tab-${tab.id}"
            tabindex="${idx === 0 ? "0" : "-1"}"
            aria-controls="eng-panel-${tab.id}"
            aria-selected="${idx === 0 ? "true" : "false"}"
            data-eng-tab="${tab.id}"
            class="eng-tab-btn rounded-lg px-3.5 py-2 ${idx === 0 ? "bg-[var(--surface-elevated)] shadow-sm text-[var(--text-primary)]" : "text-[var(--text-muted)]"}"
          >
            <span data-i18n="${tab.labelKey}">${escText(en[tab.labelKey])}</span>
          </button>`,
        ).join("")}
      </div>
      ${ENGINEERING_TABS.map(
        (tab) => `
        <div
          id="eng-panel-${tab.id}"
          role="tabpanel"
          tabindex="0"
          aria-labelledby="eng-tab-${tab.id}"
          data-eng-panel="${tab.id}"
          class="mt-4"
        >
          <p data-i18n="${tab.rows[0].titleKey}">${escText(en[tab.rows[0].titleKey])}</p>
        </div>`,
      ).join("")}
    </section>
  `;
}

function buildDemoHtml(): string {
  const tools = DEMO_TOOLS.map(
    (tool) => `
      <button
        type="button"
        data-tool="${tool.id}"
        tabindex="${tool.active ? "0" : "-1"}"
        aria-pressed="${tool.active ? "true" : "false"}"
        title="${escAttr(en[tool.titleKey])}"
        data-i18n-title="${tool.titleKey}"
        class="demo-tool group inline-flex min-h-9 shrink-0 items-center whitespace-nowrap rounded-lg px-1.5 py-1.5 ${tool.active ? "bg-[var(--accent)] text-white" : "text-[var(--text-secondary)]"}"
      >
        <span class="tool-inner inline-flex items-center gap-1">
          <span data-i18n="${tool.labelKey}">${escText(en[tool.labelKey])}</span>
        </span>
      </button>`,
  ).join("");

  const swatches = DEMO_SWATCHES.map(
    (swatch) => `
      <button
        type="button"
        data-color="${swatch.color}"
        aria-label="${escAttr(en[swatch.labelKey])}"
        data-i18n-aria-label="${swatch.labelKey}"
        aria-pressed="${swatch.active ? "true" : "false"}"
        class="color-swatch-btn inline-flex h-8 w-8 items-center justify-center rounded-full"
      >
        <span class="color-swatch h-4 w-4 rounded-full" style="background-color: ${swatch.color};"></span>
      </button>`,
  ).join("");

  const widthPresets = WIDTH_PRESETS.map(
    (preset) => `
      <button
        type="button"
        data-width-preset="${preset.width}"
        aria-label="${escAttr(en[preset.labelKey])}"
        data-i18n-aria-label="${preset.labelKey}"
        aria-pressed="${preset.active ? "true" : "false"}"
        class="width-preset-btn min-h-7 rounded-md px-2 text-[11px] ${preset.active ? "bg-[var(--accent)] font-semibold text-white" : "font-medium text-[var(--text-secondary)]"}"
      >${preset.label}</button>`,
  ).join("");

  const fontOptions = DEMO_FONTS.map(
    (font) => `<option value="${font.id}"${font.id === "sans" ? " selected" : ""}>${escText(font.label)}</option>`,
  ).join("");

  const keycastStyles: Array<["keycap3d" | "glass" | "light" | "chat" | "minimal" | "contrast", keyof typeof en]> = [
    ["keycap3d", "demo_kc_style_keycap3d"],
    ["glass", "demo_kc_style_glass"],
    ["light", "demo_kc_style_light"],
    ["chat", "demo_kc_style_chat"],
    ["minimal", "demo_kc_style_minimal"],
    ["contrast", "demo_kc_style_contrast"],
  ];

  return `
    <section id="demo-section">
      <div id="demo" role="region" aria-labelledby="demo-title" tabindex="-1" class="demo-frame min-w-0 max-w-full overflow-hidden">
        <div class="demo-intro">
          <h2 id="demo-title" data-i18n="demo_title">${escText(en.demo_title)}</h2>
          <p data-i18n="demo_instruction">${escText(en.demo_instruction)}</p>
        </div>
        <div class="demo-controls">
          <div id="tool-pill-track" class="tool-pill-track relative flex" role="toolbar" aria-label="${escAttr(en.toolbar_aria_label)}" data-i18n-aria-label="toolbar_aria_label">
            <div id="tool-active-pill" class="tool-slider-pill opacity-0" aria-hidden="true"></div>
            ${tools}
          </div>
          <button id="demo-undo" type="button" aria-label="${escAttr(en.demo_undo_aria)}" title="${escAttr(en.demo_undo_title)}" data-i18n-aria-label="demo_undo_aria" data-i18n-title="demo_undo_title">
            <span data-i18n="demo_undo">${escText(en.demo_undo)}</span>
          </button>
          <button id="demo-clear" type="button" title="${escAttr(en.demo_clear_title)}" data-i18n-title="demo_clear_title">
            <span data-i18n="demo_clear">${escText(en.demo_clear)}</span>
          </button>
          <button id="demo-fullscreen" type="button" aria-pressed="false" title="${escAttr(en.demo_fullscreen_title)}" data-i18n-title="demo_fullscreen_title">
            <span id="demo-fs-enter-icon" class="h-3.5 w-3.5"></span>
            <span id="demo-fs-exit-icon" class="hidden h-3.5 w-3.5"></span>
            <span id="demo-fullscreen-label" data-i18n="demo_fullscreen">${escText(en.demo_fullscreen)}</span>
          </button>
          <div role="group" aria-label="${escAttr(en.palette_aria_label)}" aria-labelledby="palette-top" data-i18n-aria-label="palette_aria_label">
            ${swatches}
          </div>
          <button id="demo-fill" type="button" aria-pressed="false" title="${escAttr(en.demo_fill_title)}" data-i18n-title="demo_fill_title">
            <span data-i18n="demo_fill">${escText(en.demo_fill)}</span>
          </button>
          ${widthPresets}
          <button id="demo-width-dec" type="button" aria-label="${escAttr(en.demo_width_dec_aria)}" title="${escAttr(en.demo_width_dec_aria)}" data-i18n-aria-label="demo_width_dec_aria" data-i18n-title="demo_width_dec_aria">-</button>
          <input id="demo-width-range" type="range" min="1" max="28" step="1" value="4" aria-label="${escAttr(en.demo_width_slider_aria)}" data-i18n-aria-label="demo_width_slider_aria" />
          <button id="demo-width-inc" type="button" aria-label="${escAttr(en.demo_width_inc_aria)}" title="${escAttr(en.demo_width_inc_aria)}" data-i18n-aria-label="demo_width_inc_aria" data-i18n-title="demo_width_inc_aria">+</button>
          <span id="demo-width-val">4 px</span>
          <select id="demo-font" aria-label="${escAttr(en.demo_font_aria)}" title="${escAttr(en.demo_font_title)}" data-i18n-aria-label="demo_font_aria" data-i18n-title="demo_font_title">
            ${fontOptions}
          </select>
          <button id="demo-text-bold" type="button" aria-pressed="false" aria-label="${escAttr(en.demo_bold_aria)}" title="${escAttr(en.demo_bold_title)}" data-i18n-aria-label="demo_bold_aria" data-i18n-title="demo_bold_title">B</button>
          <button id="demo-text-backdrop" type="button" aria-pressed="false" title="${escAttr(en.demo_text_backdrop_title)}" data-i18n-title="demo_text_backdrop_title">
            <span data-i18n="demo_text_backdrop">${escText(en.demo_text_backdrop)}</span>
          </button>
          <button id="demo-halo" type="button" aria-pressed="false" title="${escAttr(en.demo_halo_title)}" data-i18n-title="demo_halo_title">
            <span data-i18n="demo_halo">${escText(en.demo_halo)}</span>
          </button>
          <button id="demo-camera" type="button" aria-pressed="false" title="${escAttr(en.demo_camera_title)}" data-i18n-title="demo_camera_title">
            <span data-i18n="demo_camera">${escText(en.demo_camera)}</span>
          </button>
          <button id="demo-keycast" type="button" aria-pressed="false" title="${escAttr(en.demo_keycast_title)}" data-i18n-title="demo_keycast_title">
            <span data-i18n="demo_keycast">${escText(en.demo_keycast)}</span>
          </button>
          <button id="demo-ripples" type="button" aria-pressed="false" title="${escAttr(en.demo_ripples_title)}" data-i18n-title="demo_ripples_title">
            <span data-i18n="demo_ripples">${escText(en.demo_ripples)}</span>
          </button>
          <button id="demo-timer" type="button" aria-pressed="false" title="${escAttr(en.demo_timer_title)}" data-i18n-title="demo_timer_title">
            <span data-i18n="demo_timer">${escText(en.demo_timer)}</span>
          </button>
          <button id="demo-rainbow" type="button" aria-pressed="false" title="${escAttr(en.demo_rainbow_title)}" data-i18n-title="demo_rainbow_title">
            <span data-i18n="demo_rainbow">${escText(en.demo_rainbow)}</span>
          </button>
          <button id="demo-board" type="button" title="${escAttr(en.board_cycle_title)}" data-i18n-title="board_cycle_title">
            <span id="demo-board-label" data-i18n="board_code">${escText(en.board_code)}</span>
          </button>
          <button id="demo-tiles" type="button" aria-pressed="false" title="${escAttr(en.tiles_toggle_title)}" data-i18n-title="tiles_toggle_title">
            <span data-i18n="demo_tiles">${escText(en.demo_tiles)}</span>
          </button>
        </div>
        <div id="demo-stage" class="relative h-[385px] w-full overflow-hidden bg-[#0b101b] sm:h-[445px]">
          <div id="code-backdrop" class="pointer-events-none absolute inset-0 flex" aria-hidden="true">
            <p data-i18n="demo_slide_title">${escText(en.demo_slide_title)}</p>
          </div>
          <div id="board-overlay-label" class="pointer-events-none absolute inset-x-0 top-0 hidden select-none p-5 font-mono text-xs font-medium text-slate-700" aria-hidden="true"></div>
          <canvas
            id="ink-canvas"
            tabindex="0"
            role="application"
            aria-label="${escAttr(en.canvas_aria_label)}"
            data-i18n-aria-label="canvas_aria_label"
            class="relative z-10 h-full w-full cursor-crosshair touch-none"
          ></canvas>
          <input
            id="canvas-text-input"
            type="text"
            maxlength="80"
            placeholder="${escAttr(en.text_placeholder)}"
            aria-label="${escAttr(en.text_input_aria_label)}"
            data-i18n-aria-label="text_input_aria_label"
            class="absolute z-20 hidden rounded border border-[#4F7CFF] bg-slate-900/95 px-2.5 py-1 text-sm font-medium text-white shadow-lg outline-none"
          />
          <div id="demo-halo-ring" class="pointer-events-none hidden absolute left-0 top-0 z-20 h-14 w-14 rounded-full" aria-hidden="true"></div>
          <button id="demo-camera-bubble" type="button" title="${escAttr(en.demo_camera_cycle_title)}" data-i18n-title="demo_camera_cycle_title" aria-label="${escAttr(en.demo_camera_cycle_title)}" data-i18n-aria-label="demo_camera_cycle_title" class="hidden absolute bottom-3 right-3 z-30 flex h-24 w-24 items-center justify-center rounded-full">
            <span>HD</span>
          </button>
          <div id="demo-keycast-bar" role="toolbar" aria-label="${escAttr(en.demo_kc_bar_aria)}" data-i18n-aria-label="demo_kc_bar_aria" class="hidden absolute left-1/2 top-2.5 z-30 flex items-center gap-1">
            ${keycastStyles
              .map(
                ([style, key]) =>
                  `<button type="button" data-kc-style="${style}" data-i18n="${key}" class="demo-kc-style-btn rounded-md px-2 py-0.5 text-[11px] font-semibold">${escText(en[key])}</button>`,
              )
              .join("")}
            <button id="demo-keycast-pos" type="button" title="${escAttr(en.demo_kc_pos_title)}" data-i18n-title="demo_kc_pos_title">
              <span data-i18n="demo_kc_pos_label">${escText(en.demo_kc_pos_label)}</span>
              <span id="demo-keycast-pos-val">${escText(en.demo_kc_pos_bottom_center)}</span>
            </button>
            <button id="demo-keycast-symbols" type="button" aria-pressed="false" title="${escAttr(en.demo_kc_symbols_title)}" data-i18n-title="demo_kc_symbols_title">
              ^v <span data-i18n="demo_kc_symbols_label">${escText(en.demo_kc_symbols_label)}</span>
            </button>
          </div>
          <div id="demo-keycast-hud" class="pointer-events-none absolute bottom-3 left-1/2 z-30 flex -translate-x-1/2 flex-col items-center gap-1.5" aria-hidden="true"></div>
        </div>
        <div class="demo-status">
          <span data-i18n="demo_hint">${escText(en.demo_hint)}</span>
          <span><span data-i18n="hud_frame_prefix">${escText(en.hud_frame_prefix)}</span> <strong id="hud-frame-time">0.00 ms</strong></span>
          <strong id="hud-fps">0 FPS</strong>
          <span id="hud-objects">0 · 0 <span data-i18n="hud_pts_unit">${escText(en.hud_pts_unit)}</span></span>
          <span><span data-i18n="hud_width_prefix">${escText(en.hud_width_prefix)}</span> <strong id="hud-width">4 px</strong></span>
          <span id="demo-latency" data-i18n="status_idle">${escText(en.status_idle)}</span>
        </div>
        <div id="demo-sr-status" class="sr-only" role="status" aria-live="polite" aria-atomic="true"></div>
        <span id="unknown-i18n-key" data-i18n="not_a_real_translation_key">Untouched sentinel</span>
        <span id="unknown-i18n-aria" data-i18n-aria-label="not_a_real_translation_key" aria-label="keep-aria">x</span>
      </div>
    </section>
  `;
}

export function installRect(el: Element, rect: RectInit): void {
  Object.defineProperty(el, "getBoundingClientRect", {
    configurable: true,
    writable: true,
    value: () => ({
      x: rect.left,
      y: rect.top,
      left: rect.left,
      top: rect.top,
      width: rect.width,
      height: rect.height,
      right: rect.left + rect.width,
      bottom: rect.top + rect.height,
      toJSON() {
        return { ...rect, x: rect.left, y: rect.top, right: rect.left + rect.width, bottom: rect.top + rect.height };
      },
    }),
  });
}

function defineOffset(el: HTMLElement, values: { width: number; height: number; left: number; top: number }): void {
  const props: Array<[string, number]> = [
    ["offsetWidth", values.width],
    ["offsetHeight", values.height],
    ["offsetLeft", values.left],
    ["offsetTop", values.top],
  ];
  for (const [key, value] of props) {
    try {
      Object.defineProperty(el, key, { configurable: true, get: () => value });
    } catch {
      /* ignore read-only in some DOM implementations */
    }
  }
}

export function mountPage(options: MountOptions = {}): MountedPage {
  document.head.innerHTML = buildHeadHtml();
  const headParts = [buildHeaderHtml()];
  const mainParts = [
    `<section id="use-cases"><h2 data-i18n="uc_title">${escText(en.uc_title)}</h2></section>`,
  ];
  if (!options.omitEngineering) mainParts.push(buildEngineeringHtml());
  if (!options.omitDemo) mainParts.push(buildDemoHtml());
  const bodyParts = [
    `<a href="#main-content" data-i18n="skip_to_content" class="sr-only">${escText(en.skip_to_content)}</a>`,
    ...(options.omitHeader ? [] : headParts),
    `<main id="main-content">${mainParts.join("")}</main>`,
    `<footer id="site-footer"><a href="https://github.com/CAPDESIS/CapInk" data-i18n="footer_github">${escText(en.footer_github)}</a></footer>`,
  ];
  document.body.innerHTML = bodyParts.join("\n");

  // Reset document element state changed by initPreferences.
  document.documentElement.lang = "en";
  document.documentElement.removeAttribute("style");
  delete document.documentElement.dataset.themePref;
  delete document.documentElement.dataset.theme;
  try {
    localStorage.clear();
  } catch {
    /* ignore */
  }

  if (options.omitDemo) {
    // Callers using this mode only need the non-demo page; return inert placeholders.
    const placeholder = document.createElement("div");
    const canvasPlaceholder = document.createElement("canvas");
    return {
      canvas: canvasPlaceholder,
      stage: placeholder,
      demo: placeholder,
      textInput: document.createElement("input"),
      ctx: {} as RecordingContext,
      canvasRect: DEFAULT_CANVAS_RECT,
      tools: [],
      toolTrack: placeholder,
      toolPill: placeholder,
      themeButtons: Array.from(document.querySelectorAll<HTMLButtonElement>("[data-theme-btn]")),
      langButtons: Array.from(document.querySelectorAll<HTMLButtonElement>("[data-lang-btn]")),
      mobileToggle: document.getElementById("mobile-menu-toggle") as HTMLButtonElement,
      mobileNav: document.getElementById("mobile-nav") as HTMLElement,
      mobileLinks: Array.from(document.querySelectorAll<HTMLAnchorElement>(".mobile-nav-link")),
      engTabs: Array.from(document.querySelectorAll<HTMLButtonElement>(".eng-tab-btn")),
      engPanels: Array.from(document.querySelectorAll<HTMLElement>("[data-eng-panel]")),
      swatches: [],
      widthPresets: [],
    };
  }

  const canvas = document.getElementById("ink-canvas") as HTMLCanvasElement;
  const stage = document.getElementById("demo-stage") as HTMLElement;
  const demo = document.getElementById("demo") as HTMLElement;
  const textInput = document.getElementById("canvas-text-input") as HTMLInputElement;
  const toolTrack = document.getElementById("tool-pill-track") as HTMLElement;
  const toolPill = document.getElementById("tool-active-pill") as HTMLElement;
  const canvasRect = options.canvasRect ?? { ...DEFAULT_CANVAS_RECT };
  installRect(canvas, canvasRect);
  installRect(stage, options.stageRect ?? { ...canvasRect });
  installRect(demo, { left: 0, top: 0, width: 1000, height: 900 });
  installRect(document.getElementById("demo-section") as HTMLElement, { left: 0, top: 0, width: 1000, height: 900 });

  const tools = Array.from(document.querySelectorAll<HTMLButtonElement>(".demo-tool"));
  tools.forEach((tool, idx) => {
    defineOffset(tool, { width: 64, height: 36, left: idx * 64, top: 0 });
  });

  const ctx = canvas.getContext("2d") as unknown as RecordingContext;
  return {
    canvas,
    stage,
    demo,
    textInput,
    ctx,
    canvasRect,
    tools,
    toolTrack,
    toolPill,
    themeButtons: Array.from(document.querySelectorAll<HTMLButtonElement>("[data-theme-btn]")),
    langButtons: Array.from(document.querySelectorAll<HTMLButtonElement>("[data-lang-btn]")),
    mobileToggle: document.getElementById("mobile-menu-toggle") as HTMLButtonElement,
    mobileNav: document.getElementById("mobile-nav") as HTMLElement,
    mobileLinks: Array.from(document.querySelectorAll<HTMLAnchorElement>(".mobile-nav-link")),
    engTabs: Array.from(document.querySelectorAll<HTMLButtonElement>(".eng-tab-btn")),
    engPanels: Array.from(document.querySelectorAll<HTMLElement>("[data-eng-panel]")),
    swatches: Array.from(document.querySelectorAll<HTMLButtonElement>(".color-swatch-btn")),
    widthPresets: Array.from(document.querySelectorAll<HTMLButtonElement>(".width-preset-btn")),
  };
}

export function pointerEvent(
  type: string,
  init: {
    clientX?: number;
    clientY?: number;
    pointerType?: string;
    isPrimary?: boolean;
    button?: number;
    pointerId?: number;
    pressure?: number;
  } = {},
): MouseEvent {
  const event = new MouseEvent(type, {
    bubbles: true,
    cancelable: true,
    clientX: init.clientX ?? 0,
    clientY: init.clientY ?? 0,
    button: init.button ?? 0,
  });
  const props: Record<string, unknown> = {
    pointerType: init.pointerType ?? "mouse",
    isPrimary: init.isPrimary ?? true,
    button: init.button ?? 0,
    pointerId: init.pointerId ?? 1,
    pressure: init.pressure ?? 0.5,
  };
  for (const [key, value] of Object.entries(props)) {
    Object.defineProperty(event, key, { configurable: true, enumerable: true, value });
  }
  return event;
}

export function keyboardEvent(
  type: string,
  init: {
    key: string;
    ctrlKey?: boolean;
    metaKey?: boolean;
    altKey?: boolean;
    shiftKey?: boolean;
    modifierState?: (key: string) => boolean;
  },
): KeyboardEvent {
  const event = new KeyboardEvent(type, {
    key: init.key,
    ctrlKey: init.ctrlKey ?? false,
    metaKey: init.metaKey ?? false,
    altKey: init.altKey ?? false,
    shiftKey: init.shiftKey ?? false,
    bubbles: true,
    cancelable: true,
  });
  // happy-dom maps AltGraph to altKey, which does not match browsers; provide a
  // browser-like implementation (AltGraph is only active when requested).
  Object.defineProperty(event, "getModifierState", {
    configurable: true,
    value: (modifier: string) => {
      if (init.modifierState) return init.modifierState(modifier);
      const key = modifier.toLowerCase();
      if (key === "altgraph" || key === "alt") return false;
      if (key === "control") return init.ctrlKey ?? false;
      if (key === "meta") return init.metaKey ?? false;
      if (key === "shift") return init.shiftKey ?? false;
      return false;
    },
  });
  return event;
}

export function clickElement(el: Element): MouseEvent {
  const event = new MouseEvent("click", { bubbles: true, cancelable: true });
  el.dispatchEvent(event);
  return event;
}

export function canvasPoint(x: number, y: number, rect: RectInit = DEFAULT_CANVAS_RECT) {
  return { clientX: rect.left + x, clientY: rect.top + y };
}
