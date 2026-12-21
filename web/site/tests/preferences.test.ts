import { beforeEach, describe, expect, it, vi } from "vitest";
import { translations } from "../src/data/i18n";
import {
  clickElement,
  keyboardEvent,
  mountPage,
  type MountedPage,
} from "./helpers/fixture";
import { useHarness } from "./helpers/env";

const h = useHarness();
let page: MountedPage;

function loadPreferences() {
  return import("../src/scripts/preferences");
}

function mockNavigatorLanguage(getter: () => string) {
  return vi.spyOn(window.navigator, "language", "get").mockImplementation(getter);
}


beforeEach(() => {
  page = mountPage();
});

describe("preferences: safe storage and validation", () => {
  it("detects navigator language fallbacks and ignores invalid stored locale values", async () => {
    let navLang = "es-MX";
    mockNavigatorLanguage(() => navLang);
    const { detectInitialLang } = await loadPreferences();

    expect(detectInitialLang()).toBe("es");

    navLang = "en-US";
    expect(detectInitialLang()).toBe("en");

    navLang = "fr-FR";
    expect(detectInitialLang()).toBe("en");

    navLang = "es-ES";
    localStorage.setItem("capink-lang", "en");
    expect(detectInitialLang()).toBe("en");

    navLang = "en-US";
    localStorage.setItem("capink-lang", "es");
    expect(detectInitialLang()).toBe("es");

    for (const invalid of ["fr", "ES", " es", "de-DE", "null", "undefined", "", "{bad-json"]) {
      localStorage.setItem("capink-lang", invalid);
      navLang = "es-MX";
      expect(detectInitialLang(), `invalid stored lang ${JSON.stringify(invalid)}`).toBe("es");
      navLang = "en-US";
      expect(detectInitialLang(), `invalid stored lang ${JSON.stringify(invalid)}`).toBe("en");
    }
  });

  it("detects theme preference and rejects invalid/corrupt stored theme values", async () => {
    const { detectInitialThemePref } = await loadPreferences();
    expect(detectInitialThemePref()).toBe("system");

    for (const valid of ["light", "dark", "system"] as const) {
      localStorage.setItem("capink-theme", valid);
      expect(detectInitialThemePref()).toBe(valid);
    }

    for (const invalid of ["neon", "DARK", "auto", "null", "{}", "", " light"]) {
      localStorage.setItem("capink-theme", invalid);
      expect(detectInitialThemePref(), `invalid stored theme ${JSON.stringify(invalid)}`).toBe("system");
    }
  });

  it("survives blocked storage reads without throwing", async () => {
    mockNavigatorLanguage(() => "es-MX");
    h.blockStorage(["getItem"]);
    // Guard: prove the storage restriction is really active in this test.
    expect(() => localStorage.getItem("capink-theme")).toThrow();
    const { detectInitialLang, detectInitialThemePref } = await loadPreferences();
    expect(() => detectInitialLang()).not.toThrow();
    expect(detectInitialLang()).toBe("es");
    expect(() => detectInitialThemePref()).not.toThrow();
    expect(detectInitialThemePref()).toBe("system");
    expect(() => localStorage.getItem("capink-theme")).toThrow();
  });

  it("initPreferences tolerates blocked localStorage reads and writes", async () => {
    mockNavigatorLanguage(() => "es-MX");
    h.blockStorage(["getItem", "setItem"]);
    // Guard: prove both storage restrictions are really active in this test.
    expect(() => localStorage.getItem("capink-theme")).toThrow();
    expect(() => localStorage.setItem("capink-theme", "dark")).toThrow();
    const { initPreferences } = await loadPreferences();
    const hooks = { onThemeChanged: vi.fn(), onLanguageChanged: vi.fn() };

    let prefs!: ReturnType<typeof initPreferences>;
    expect(() => {
      prefs = initPreferences(hooks);
    }).not.toThrow();

    expect(prefs.getLang()).toBe("es");
    expect(prefs.getResolvedTheme()).toBe("light");
    expect(document.documentElement.dataset.themePref).toBe("system");
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(document.documentElement.lang).toBe("es");
    expect(document.title).toBe(translations.es.page_title);
    expect(hooks.onThemeChanged).toHaveBeenLastCalledWith("light");
    expect(hooks.onLanguageChanged).toHaveBeenLastCalledWith("es");

    const darkBtn = page.themeButtons.find((b) => b.dataset.themeBtn === "dark")!;
    expect(() => clickElement(darkBtn)).not.toThrow();
    expect(document.documentElement.dataset.themePref).toBe("dark");
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(darkBtn.getAttribute("aria-pressed")).toBe("true");

    const enBtn = page.langButtons.find((b) => b.dataset.langBtn === "en")!;
    expect(() => clickElement(enBtn)).not.toThrow();
    expect(document.documentElement.lang).toBe("en");
    expect(prefs.getLang()).toBe("en");
    expect(document.getElementById("meta-og-locale")?.getAttribute("content")).toBe("en_US");
    expect(hooks.onThemeChanged).toHaveBeenLastCalledWith("dark");
    expect(() => localStorage.getItem("capink-theme")).toThrow();
    expect(() => localStorage.setItem("capink-theme", "dark")).toThrow();
  });

  it("falls back to safe defaults for invalid stored values and unknown button values", async () => {
    mockNavigatorLanguage(() => "es-MX");
    localStorage.setItem("capink-lang", "de");
    localStorage.setItem("capink-theme", "sepia");
    const extraTheme = document.createElement("button");
    extraTheme.dataset.themeBtn = "sepia";
    extraTheme.setAttribute("aria-pressed", "false");
    const extraLang = document.createElement("button");
    extraLang.dataset.langBtn = "de";
    extraLang.setAttribute("aria-pressed", "false");
    document.body.append(extraTheme, extraLang);

    const { initPreferences } = await loadPreferences();
    const hooks = { onThemeChanged: vi.fn(), onLanguageChanged: vi.fn() };
    const prefs = initPreferences(hooks);

    expect(prefs.getLang()).toBe("es");
    expect(document.documentElement.lang).toBe("es");
    expect(document.documentElement.dataset.themePref).toBe("system");
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(localStorage.getItem("capink-lang")).toBe("es");

    h.advance(200);
    clickElement(extraTheme);
    expect(document.documentElement.dataset.themePref).toBe("system");
    expect(localStorage.getItem("capink-theme")).toBe("system");

    h.advance(200);
    clickElement(extraLang);
    expect(document.documentElement.lang).toBe("en");
    expect(prefs.getLang()).toBe("en");
    expect(localStorage.getItem("capink-lang")).toBe("en");
  });

  it("rate-limits action triggers by key with a cooldown window", async () => {
    const { canTriggerAction } = await loadPreferences();
    expect(canTriggerAction("alpha", 100)).toBe(true);
    expect(canTriggerAction("alpha", 100)).toBe(false);
    expect(canTriggerAction("beta", 100)).toBe(true);
    h.advance(99);
    expect(canTriggerAction("alpha", 100)).toBe(false);
    h.advance(1);
    expect(canTriggerAction("alpha", 100)).toBe(true);

    expect(canTriggerAction("default-cooldown")).toBe(true);
    h.advance(179);
    expect(canTriggerAction("default-cooldown")).toBe(false);
    h.advance(1);
    expect(canTriggerAction("default-cooldown")).toBe(true);
  });
});

describe("preferences: theme, language and DOM persistence", () => {
  it("applies initial preferences to document, metadata, controls and hooks", async () => {
    const { initPreferences } = await loadPreferences();
    const hooks = { onThemeChanged: vi.fn(), onLanguageChanged: vi.fn() };
    const prefs = initPreferences(hooks);

    expect(document.documentElement.dataset.themePref).toBe("system");
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(document.documentElement.style.colorScheme).toBe("light");
    expect(document.documentElement.lang).toBe("en");
    expect(document.title).toBe(translations.en.page_title);
    expect(document.getElementById("meta-description")?.getAttribute("content")).toBe(translations.en.meta_description);
    expect(document.getElementById("meta-og-locale")?.getAttribute("content")).toBe("en_US");
    expect(document.getElementById("meta-og-locale-alt")?.getAttribute("content")).toBe("es_MX");
    expect(document.getElementById("demo-title")?.textContent).toBe(translations.en.demo_title);
    expect(document.getElementById("tool-pill-track")?.getAttribute("aria-label")).toBe(translations.en.toolbar_aria_label);
    expect(document.getElementById("logo-img")?.getAttribute("alt")).toBe(translations.en.logo_alt);
    expect(document.querySelector<HTMLButtonElement>('[data-tool="pen"]')?.getAttribute("title")).toBe(
      translations.en.tool_pen_title,
    );
    expect(page.textInput.placeholder).toBe(translations.en.text_placeholder);
    expect(document.getElementById("unknown-i18n-key")?.textContent).toBe("Untouched sentinel");
    expect(document.getElementById("unknown-i18n-aria")?.getAttribute("aria-label")).toBe("keep-aria");

    const systemBtn = page.themeButtons.find((b) => b.dataset.themeBtn === "system")!;
    expect(systemBtn.getAttribute("aria-pressed")).toBe("true");
    expect(systemBtn.classList.contains("bg-[var(--accent)]")).toBe(true);
    expect(page.themeButtons.find((b) => b.dataset.themeBtn === "dark")!.getAttribute("aria-pressed")).toBe("false");

    const enBtn = page.langButtons.find((b) => b.dataset.langBtn === "en")!;
    const esBtn = page.langButtons.find((b) => b.dataset.langBtn === "es")!;
    expect(enBtn.getAttribute("aria-pressed")).toBe("true");
    expect(enBtn.classList.contains("bg-[var(--accent)]")).toBe(true);
    expect(esBtn.getAttribute("aria-pressed")).toBe("false");
    expect(esBtn.classList.contains("text-[var(--text-secondary)]")).toBe(true);

    expect(hooks.onThemeChanged).toHaveBeenCalledTimes(1);
    expect(hooks.onThemeChanged).toHaveBeenCalledWith("light");
    expect(hooks.onLanguageChanged).toHaveBeenCalledTimes(1);
    expect(hooks.onLanguageChanged).toHaveBeenCalledWith("en");
    expect(prefs.getLang()).toBe("en");
    expect(prefs.getResolvedTheme()).toBe("light");
    expect(prefs.isMobileMenuOpen()).toBe(false);
  });

  it("persists theme button clicks, updates DOM state and respects the cooldown", async () => {
    const { initPreferences } = await loadPreferences();
    const hooks = { onThemeChanged: vi.fn(), onLanguageChanged: vi.fn() };
    const prefs = initPreferences(hooks);
    hooks.onThemeChanged.mockClear();

    const btn = (value: string) => page.themeButtons.find((b) => b.dataset.themeBtn === value)!;
    clickElement(btn("dark"));

    expect(document.documentElement.dataset.themePref).toBe("dark");
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(document.documentElement.style.colorScheme).toBe("dark");
    expect(localStorage.getItem("capink-theme")).toBe("dark");
    expect(prefs.getResolvedTheme()).toBe("dark");
    expect(btn("dark").getAttribute("aria-pressed")).toBe("true");
    expect(btn("dark").classList.contains("bg-[var(--accent)]")).toBe(true);
    expect(btn("dark").classList.contains("text-white")).toBe(true);
    expect(btn("system").getAttribute("aria-pressed")).toBe("false");
    expect(btn("system").classList.contains("text-[var(--text-secondary)]")).toBe(true);
    expect(hooks.onThemeChanged).toHaveBeenCalledTimes(1);
    expect(hooks.onThemeChanged).toHaveBeenLastCalledWith("dark");

    // Rapid click within cooldown is ignored (no duplicate state/hook callback).
    clickElement(btn("light"));
    expect(document.documentElement.dataset.themePref).toBe("dark");
    expect(hooks.onThemeChanged).toHaveBeenCalledTimes(1);

    h.advance(61);
    clickElement(btn("light"));
    expect(document.documentElement.dataset.themePref).toBe("light");
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(document.documentElement.style.colorScheme).toBe("light");
    expect(localStorage.getItem("capink-theme")).toBe("light");
    expect(hooks.onThemeChanged).toHaveBeenLastCalledWith("light");

    h.advance(61);
    clickElement(btn("system"));
    expect(document.documentElement.dataset.themePref).toBe("system");
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(localStorage.getItem("capink-theme")).toBe("system");
    expect(hooks.onThemeChanged).toHaveBeenLastCalledWith("light");
    expect(hooks.onThemeChanged).toHaveBeenCalledTimes(3);
  });

  it("validates click payloads and persists language changes across the DOM", async () => {
    const { initPreferences } = await loadPreferences();
    const hooks = { onThemeChanged: vi.fn(), onLanguageChanged: vi.fn() };
    const prefs = initPreferences(hooks);
    hooks.onLanguageChanged.mockClear();

    const langBtn = (value: string) => page.langButtons.find((b) => b.dataset.langBtn === value)!;
    clickElement(langBtn("es"));

    const es = translations.es;
    expect(prefs.getLang()).toBe("es");
    expect(document.documentElement.lang).toBe("es");
    expect(document.title).toBe(es.page_title);
    expect(document.getElementById("meta-description")?.getAttribute("content")).toBe(es.meta_description);
    expect(document.getElementById("meta-og-locale")?.getAttribute("content")).toBe("es_MX");
    expect(document.getElementById("meta-og-locale-alt")?.getAttribute("content")).toBe("en_US");
    expect(document.getElementById("demo-title")?.textContent).toBe(es.demo_title);
    expect(document.getElementById("tool-pill-track")?.getAttribute("aria-label")).toBe(es.toolbar_aria_label);
    expect(document.getElementById("logo-img")?.getAttribute("alt")).toBe(es.logo_alt);
    expect(document.querySelector<HTMLButtonElement>('[data-tool="pen"]')?.getAttribute("title")).toBe(es.tool_pen_title);
    expect(page.textInput.placeholder).toBe(es.text_placeholder);
    expect(localStorage.getItem("capink-lang")).toBe("es");
    expect(langBtn("es").getAttribute("aria-pressed")).toBe("true");
    expect(langBtn("es").classList.contains("bg-[var(--accent)]")).toBe(true);
    expect(langBtn("en").getAttribute("aria-pressed")).toBe("false");
    expect(langBtn("en").classList.contains("text-[var(--text-secondary)]")).toBe(true);
    expect(hooks.onLanguageChanged).toHaveBeenCalledTimes(1);
    expect(hooks.onLanguageChanged).toHaveBeenLastCalledWith("es");

    // Rapid repeat click is ignored by debounce.
    clickElement(langBtn("en"));
    expect(prefs.getLang()).toBe("es");
    expect(hooks.onLanguageChanged).toHaveBeenCalledTimes(1);

    h.advance(61);
    clickElement(langBtn("en"));
    expect(prefs.getLang()).toBe("en");
    expect(document.documentElement.lang).toBe("en");
    expect(document.title).toBe(translations.en.page_title);
    expect(document.getElementById("meta-og-locale")?.getAttribute("content")).toBe("en_US");
    expect(document.getElementById("meta-og-locale-alt")?.getAttribute("content")).toBe("es_MX");
    expect(localStorage.getItem("capink-lang")).toBe("en");
  });

  it("reacts to system color-scheme changes only while preference is system", async () => {
    const { initPreferences } = await loadPreferences();
    const hooks = { onThemeChanged: vi.fn(), onLanguageChanged: vi.fn() };
    const prefs = initPreferences(hooks);
    const darkQuery = h.systemThemeQuery();
    expect(darkQuery.listenerCount()).toBe(1);

    darkQuery.dispatchChange(true);
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(document.documentElement.style.colorScheme).toBe("dark");
    expect(prefs.getResolvedTheme()).toBe("dark");
    expect(hooks.onThemeChanged).toHaveBeenLastCalledWith("dark");

    darkQuery.dispatchChange(false);
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(hooks.onThemeChanged).toHaveBeenLastCalledWith("light");

    // Explicit preference ignores system changes.
    const lightBtn = page.themeButtons.find((b) => b.dataset.themeBtn === "light")!;
    clickElement(lightBtn);
    const hookCalls = hooks.onThemeChanged.mock.calls.length;
    darkQuery.dispatchChange(true);
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(hooks.onThemeChanged).toHaveBeenCalledTimes(hookCalls);

    // Returning to system resolves against the current media query state.
    h.advance(61);
    const systemBtn = page.themeButtons.find((b) => b.dataset.themeBtn === "system")!;
    clickElement(systemBtn);
    expect(document.documentElement.dataset.theme).toBe("dark");
    expect(prefs.getResolvedTheme()).toBe("dark");
  });

  it("reports reduced motion and resolved theme from media queries", async () => {
    const { getResolvedTheme, prefersReducedMotion } = await loadPreferences();
    const darkQuery = h.media("(prefers-color-scheme: dark)");
    const reducedQuery = h.media("(prefers-reduced-motion: reduce)");
    expect(getResolvedTheme("system")).toBe("light");
    expect(getResolvedTheme("light")).toBe("light");
    expect(getResolvedTheme("dark")).toBe("dark");
    darkQuery.setMatches(true);
    expect(getResolvedTheme("system")).toBe("dark");
    expect(getResolvedTheme("light")).toBe("light");
    expect(prefersReducedMotion()).toBe(false);
    reducedQuery.setMatches(true);
    expect(prefersReducedMotion()).toBe(true);
  });

  it("initializes with missing optional DOM controls without throwing", async () => {
    document.head.innerHTML = "";
    document.body.innerHTML = "";
    const { initPreferences } = await loadPreferences();
    const hooks = { onThemeChanged: vi.fn(), onLanguageChanged: vi.fn() };
    let prefs!: ReturnType<typeof initPreferences>;
    expect(() => {
      prefs = initPreferences(hooks);
    }).not.toThrow();
    expect(prefs.getLang()).toBe("en");
    expect(prefs.isMobileMenuOpen()).toBe(false);
    expect(document.title).toBe(translations.en.page_title);
    expect(() => prefs.closeMobileMenu()).not.toThrow();
    expect(hooks.onThemeChanged).toHaveBeenCalledWith("light");
    expect(hooks.onLanguageChanged).toHaveBeenCalledWith("en");
  });
});

describe("preferences: mobile navigation menu", () => {
  it("toggles the mobile menu, closes on nav link click and restores focus via closeMobileMenu", async () => {
    const { initPreferences } = await loadPreferences();
    const prefs = initPreferences({ onThemeChanged: vi.fn(), onLanguageChanged: vi.fn() });
    const toggle = page.mobileToggle;
    const nav = page.mobileNav;
    const iconOpen = document.getElementById("mobile-menu-icon-open")!;
    const iconClose = document.getElementById("mobile-menu-icon-close")!;

    expect(nav.classList.contains("hidden")).toBe(true);
    expect(toggle.getAttribute("aria-expanded")).toBe("false");
    expect(toggle.getAttribute("aria-label")).toBe(translations.en.nav_menu_open);
    expect(iconOpen.classList.contains("hidden")).toBe(false);
    expect(iconClose.classList.contains("hidden")).toBe(true);

    clickElement(toggle);
    expect(prefs.isMobileMenuOpen()).toBe(true);
    expect(nav.classList.contains("hidden")).toBe(false);
    expect(toggle.getAttribute("aria-expanded")).toBe("true");
    expect(toggle.getAttribute("aria-label")).toBe(translations.en.nav_menu_close);
    expect(iconOpen.classList.contains("hidden")).toBe(true);
    expect(iconClose.classList.contains("hidden")).toBe(false);

    // Debounced repeat click is ignored.
    clickElement(toggle);
    expect(prefs.isMobileMenuOpen()).toBe(true);

    h.advance(181);
    clickElement(toggle);
    expect(prefs.isMobileMenuOpen()).toBe(false);
    expect(nav.classList.contains("hidden")).toBe(true);
    expect(toggle.getAttribute("aria-expanded")).toBe("false");

    h.advance(181);
    clickElement(toggle);
    expect(prefs.isMobileMenuOpen()).toBe(true);
    clickElement(page.mobileLinks[0]);
    expect(prefs.isMobileMenuOpen()).toBe(false);
    expect(toggle.getAttribute("aria-expanded")).toBe("false");

    h.advance(181);
    clickElement(toggle);
    expect(prefs.isMobileMenuOpen()).toBe(true);
    prefs.closeMobileMenu();
    expect(prefs.isMobileMenuOpen()).toBe(false);
    expect(nav.classList.contains("hidden")).toBe(true);
    expect(document.activeElement).toBe(toggle);
  });

  it("keeps the toggle aria-label localized while the menu is open", async () => {
    const { initPreferences } = await loadPreferences();
    // The outside-click handler closes the menu when the language button lives outside
    // #mobile-nav, so exercise the language switch from a button inside the open menu.
    const esBtn = document.createElement("button");
    esBtn.type = "button";
    esBtn.dataset.langBtn = "es";
    page.mobileNav.appendChild(esBtn);
    initPreferences({ onThemeChanged: vi.fn(), onLanguageChanged: vi.fn() });
    clickElement(page.mobileToggle);
    expect(page.mobileToggle.getAttribute("aria-label")).toBe(translations.en.nav_menu_close);
    clickElement(esBtn);
    expect(page.mobileToggle.getAttribute("aria-expanded")).toBe("true");
    expect(page.mobileToggle.getAttribute("aria-label")).toBe(translations.es.nav_menu_close);
    h.advance(181);
    clickElement(page.mobileToggle);
    expect(page.mobileToggle.getAttribute("aria-label")).toBe(translations.es.nav_menu_open);
    expect(document.getElementById("mobile-nav")?.getAttribute("aria-label")).toBe(translations.es.mobile_nav_label);
  });
});

describe("preferences: engineering tabs", () => {
  it("does nothing when there are no tab controls", async () => {
    document.body.innerHTML = '<div data-eng-panel="arch">visible</div>';
    const { initEngineeringTabs } = await loadPreferences();
    expect(() => initEngineeringTabs()).not.toThrow();
    expect(document.querySelector<HTMLElement>("[data-eng-panel]")!.hidden).toBe(false);
  });

  it("hides inactive panels initially and switches tabs on click", async () => {
    const { initEngineeringTabs } = await loadPreferences();
    initEngineeringTabs();
    const tabs = page.engTabs;
    const panels = page.engPanels;
    expect(tabs.length).toBe(4);
    expect(panels.length).toBe(4);

    expect(tabs[0].getAttribute("aria-selected")).toBe("true");
    expect(tabs[0].getAttribute("tabindex")).toBe("0");
    expect(tabs[0].classList.contains("bg-[var(--surface-elevated)]")).toBe(true);
    expect(tabs[0].classList.contains("shadow-sm")).toBe(true);
    expect(tabs[1].getAttribute("aria-selected")).toBe("false");
    expect(tabs[1].getAttribute("tabindex")).toBe("-1");
    expect(panels[0].hidden).toBe(false);
    expect(panels[1].hidden).toBe(true);
    expect(panels[2].hidden).toBe(true);
    expect(panels[3].hidden).toBe(true);

    clickElement(tabs[2]);
    expect(tabs[2].getAttribute("aria-selected")).toBe("true");
    expect(tabs[2].getAttribute("tabindex")).toBe("0");
    expect(tabs[2].classList.contains("bg-[var(--surface-elevated)]")).toBe(true);
    expect(tabs[2].classList.contains("text-[var(--text-primary)]")).toBe(true);
    expect(tabs[0].getAttribute("aria-selected")).toBe("false");
    expect(tabs[0].getAttribute("tabindex")).toBe("-1");
    expect(tabs[0].classList.contains("text-[var(--text-muted)]")).toBe(true);
    expect(panels[0].hidden).toBe(true);
    expect(panels[2].hidden).toBe(false);
    expect(panels[3].hidden).toBe(true);
  });

  it("supports roving keyboard navigation and ignores invalid keys", async () => {
    const { initEngineeringTabs } = await loadPreferences();
    initEngineeringTabs();
    const tabs = page.engTabs;

    tabs[0].focus();
    let right = keyboardEvent("keydown", { key: "ArrowRight" });
    tabs[0].dispatchEvent(right);
    expect(right.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(tabs[1]);
    expect(tabs[1].getAttribute("aria-selected")).toBe("true");
    expect(page.engPanels[1].hidden).toBe(false);

    tabs[1].dispatchEvent(keyboardEvent("keydown", { key: "ArrowLeft" }));
    expect(document.activeElement).toBe(tabs[0]);
    expect(tabs[0].getAttribute("aria-selected")).toBe("true");

    tabs[0].dispatchEvent(keyboardEvent("keydown", { key: "ArrowLeft" }));
    expect(document.activeElement).toBe(tabs[3]);
    expect(tabs[3].getAttribute("aria-selected")).toBe("true");

    tabs[3].dispatchEvent(keyboardEvent("keydown", { key: "ArrowRight" }));
    expect(document.activeElement).toBe(tabs[0]);
    expect(tabs[0].getAttribute("aria-selected")).toBe("true");

    tabs[0].dispatchEvent(keyboardEvent("keydown", { key: "End" }));
    expect(document.activeElement).toBe(tabs[3]);
    expect(page.engPanels[3].hidden).toBe(false);

    tabs[3].dispatchEvent(keyboardEvent("keydown", { key: "Home" }));
    expect(document.activeElement).toBe(tabs[0]);
    expect(page.engPanels[0].hidden).toBe(false);

    // Invalid key must be neither prevented nor trigger a tab change.
    tabs[0].focus();
    const invalid = keyboardEvent("keydown", { key: "a" });
    tabs[0].dispatchEvent(invalid);
    expect(invalid.defaultPrevented).toBe(false);
    expect(document.activeElement).toBe(tabs[0]);
    expect(tabs[0].getAttribute("aria-selected")).toBe("true");
    expect(page.engPanels[0].hidden).toBe(false);
    expect(page.engPanels[1].hidden).toBe(true);
  });
});
