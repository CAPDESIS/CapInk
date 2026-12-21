import { translations, type Lang, type ThemePref } from "../data/i18n";

const LANG_STORAGE_KEY = "capink-lang";
const THEME_STORAGE_KEY = "capink-theme";

const actionCooldowns = new Map<string, number>();

export function canTriggerAction(key: string, cooldownMs = 180): boolean {
  const now = performance.now();
  const prev = actionCooldowns.get(key) ?? -Infinity;
  if (now - prev < cooldownMs) return false;
  actionCooldowns.set(key, now);
  return true;
}

const darkMediaQuery = window.matchMedia ? window.matchMedia("(prefers-color-scheme: dark)") : null;
const reducedMotionQuery = window.matchMedia ? window.matchMedia("(prefers-reduced-motion: reduce)") : null;

export function prefersReducedMotion(): boolean {
  return Boolean(reducedMotionQuery?.matches);
}

export interface AppPreferencesState {
  lang: Lang;
  themePref: ThemePref;
  mobileMenuOpen: boolean;
}

export function detectInitialThemePref(): ThemePref {
  try {
    const saved = localStorage.getItem(THEME_STORAGE_KEY);
    if (saved === "system" || saved === "light" || saved === "dark") return saved;
  } catch {
    // Ignore storage access restrictions
  }
  return "system";
}

export function getResolvedTheme(pref: ThemePref): "light" | "dark" {
  if (pref === "light" || pref === "dark") return pref;
  return darkMediaQuery?.matches ? "dark" : "light";
}

export function detectInitialLang(): Lang {
  try {
    const saved = localStorage.getItem(LANG_STORAGE_KEY);
    if (saved === "en" || saved === "es") return saved;
  } catch {
    // Ignore storage access restrictions
  }
  return navigator.language.toLowerCase().startsWith("es") ? "es" : "en";
}

export function initPreferences(hooks: {
  onThemeChanged: (resolved: "light" | "dark") => void;
  onLanguageChanged: (lang: Lang) => void;
}) {
  const state: AppPreferencesState = {
    lang: detectInitialLang(),
    themePref: detectInitialThemePref(),
    mobileMenuOpen: false,
  };

  const mobileToggle = document.getElementById("mobile-menu-toggle") as HTMLButtonElement | null;
  const mobileNav = document.getElementById("mobile-nav");
  const iconOpen = document.getElementById("mobile-menu-icon-open");
  const iconClose = document.getElementById("mobile-menu-icon-close");
  const textInput = document.getElementById("canvas-text-input") as HTMLInputElement | null;

  function applyTheme(pref: ThemePref, persist = true) {
    state.themePref = pref;
    const resolved = getResolvedTheme(pref);
    document.documentElement.dataset.themePref = pref;
    document.documentElement.dataset.theme = resolved;
    document.documentElement.style.colorScheme = resolved;

    document.querySelectorAll<HTMLButtonElement>("[data-theme-btn]").forEach((btn) => {
      const isActive = btn.dataset.themeBtn === pref;
      btn.setAttribute("aria-pressed", String(isActive));
      btn.classList.toggle("bg-[var(--accent)]", isActive);
      btn.classList.toggle("text-white", isActive);
      btn.classList.toggle("text-[var(--text-secondary)]", !isActive);
    });

    if (persist) {
      try {
        localStorage.setItem(THEME_STORAGE_KEY, pref);
      } catch {
        // Ignore storage restrictions
      }
    }
    hooks.onThemeChanged(resolved);
  }

  function applyLanguage(lang: Lang) {
    state.lang = lang;
    document.documentElement.lang = lang;
    const dict = translations[lang];
    // The 404 page keeps its own title and description when the language changes.
    const root = document.documentElement;
    const titleKey = (root.dataset.titleKey ?? "page_title") as keyof typeof dict;
    const descriptionKey = (root.dataset.descriptionKey ?? "meta_description") as keyof typeof dict;
    document.title = dict[titleKey] ?? dict.page_title;
    document
      .getElementById("meta-description")
      ?.setAttribute("content", dict[descriptionKey] ?? dict.meta_description);
    document
      .getElementById("meta-og-locale")
      ?.setAttribute("content", lang === "es" ? "es_MX" : "en_US");
    document
      .getElementById("meta-og-locale-alt")
      ?.setAttribute("content", lang === "es" ? "en_US" : "es_MX");

    document.querySelectorAll<HTMLElement>("[data-i18n]").forEach((el) => {
      const key = el.getAttribute("data-i18n") as keyof typeof dict | null;
      if (key && dict[key] !== undefined) {
        el.textContent = dict[key];
      }
    });

    document.querySelectorAll<HTMLElement>("[data-i18n-aria-label]").forEach((el) => {
      const key = el.getAttribute("data-i18n-aria-label") as keyof typeof dict | null;
      if (key && dict[key] !== undefined) {
        el.setAttribute("aria-label", dict[key]);
      }
    });

    document.querySelectorAll<HTMLElement>("[data-i18n-title]").forEach((el) => {
      const key = el.getAttribute("data-i18n-title") as keyof typeof dict | null;
      if (key && dict[key] !== undefined) {
        el.setAttribute("title", dict[key]);
      }
    });

    document.querySelectorAll<HTMLImageElement>("[data-i18n-alt]").forEach((el) => {
      const key = el.getAttribute("data-i18n-alt") as keyof typeof dict | null;
      if (key && dict[key] !== undefined) {
        el.setAttribute("alt", dict[key]);
      }
    });

    document.querySelectorAll<HTMLAnchorElement>("[data-i18n-href]").forEach((el) => {
      const key = el.getAttribute("data-i18n-href") as keyof typeof dict | null;
      if (key && dict[key] !== undefined) {
        el.setAttribute("href", dict[key]);
      }
    });

    if (textInput) {
      textInput.placeholder = dict.text_placeholder;
    }

    document.querySelectorAll<HTMLButtonElement>("[data-lang-btn]").forEach((btn) => {
      const isActive = btn.dataset.langBtn === lang;
      btn.setAttribute("aria-pressed", String(isActive));
      btn.classList.toggle("bg-[var(--accent)]", isActive);
      btn.classList.toggle("text-white", isActive);
      btn.classList.toggle("text-[var(--text-secondary)]", !isActive);
    });

    mobileToggle?.setAttribute("aria-label", state.mobileMenuOpen ? dict.nav_menu_close : dict.nav_menu_open);

    try {
      localStorage.setItem(LANG_STORAGE_KEY, lang);
    } catch {
      // Ignore storage restrictions
    }
    hooks.onLanguageChanged(lang);
  }

  function setMobileMenu(open: boolean) {
    state.mobileMenuOpen = open;
    mobileNav?.classList.toggle("hidden", !open);
    iconOpen?.classList.toggle("hidden", open);
    iconClose?.classList.toggle("hidden", !open);
    mobileToggle?.setAttribute("aria-expanded", String(open));
    mobileToggle?.setAttribute(
      "aria-label",
      open ? translations[state.lang].nav_menu_close : translations[state.lang].nav_menu_open
    );
  }

  document.querySelectorAll<HTMLButtonElement>("[data-lang-btn]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const next: Lang = btn.dataset.langBtn === "es" ? "es" : "en";
      if (next === state.lang || !canTriggerAction("lang-switch", 60)) return;
      applyLanguage(next);
    });
  });

  document.querySelectorAll<HTMLButtonElement>("[data-theme-btn]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const raw = btn.dataset.themeBtn;
      const next: ThemePref = raw === "light" || raw === "dark" ? raw : "system";
      if (!canTriggerAction("theme-switch", 60)) return;
      applyTheme(next, true);
    });
  });

  if (darkMediaQuery) {
    const onSysChange = () => {
      if (state.themePref === "system") {
        applyTheme("system", false);
      }
    };
    if (typeof darkMediaQuery.addEventListener === "function") {
      darkMediaQuery.addEventListener("change", onSysChange);
    }
  }

  mobileToggle?.addEventListener("click", () => {
    if (!canTriggerAction("mobile-menu")) return;
    setMobileMenu(!state.mobileMenuOpen);
  });

  document.querySelectorAll(".mobile-nav-link").forEach((link) => {
    link.addEventListener("click", () => {
      // #165: link-click close returns focus to the toggle, matching
      // the closeMobileMenu() API below. The timeout runs after the
      // anchor's default jump (which moves focus to the target section)
      // so the toggle keeps the final focus.
      setMobileMenu(false);
      setTimeout(() => mobileToggle?.focus(), 0);
    });
  });

  // #165: close on outside click (the toggle handles its own clicks via
  // the contains() guard) and when the viewport grows to desktop (xl:
  // 1280px), so the menu cannot resurrect open back on mobile widths.
  document.addEventListener("click", (event) => {
    if (!state.mobileMenuOpen) return;
    const target = event.target as Node;
    if (mobileNav?.contains(target) || mobileToggle?.contains(target)) return;
    setMobileMenu(false);
  });

  const desktopQuery = window.matchMedia ? window.matchMedia("(min-width: 1280px)") : null;
  if (desktopQuery && typeof desktopQuery.addEventListener === "function") {
    desktopQuery.addEventListener("change", () => {
      if (desktopQuery.matches && state.mobileMenuOpen) setMobileMenu(false);
    });
  }

  applyTheme(state.themePref, false);
  applyLanguage(state.lang);

  return {
    getLang: () => state.lang,
    getResolvedTheme: () => getResolvedTheme(state.themePref),
    isMobileMenuOpen: () => state.mobileMenuOpen,
    closeMobileMenu: () => {
      setMobileMenu(false);
      mobileToggle?.focus();
    },
  };
}

export function initEngineeringTabs() {
  const tabs = Array.from(document.querySelectorAll<HTMLButtonElement>(".eng-tab-btn"));
  const panels = Array.from(document.querySelectorAll<HTMLElement>("[data-eng-panel]"));
  if (tabs.length === 0) return;

  // Panels are all visible in the served HTML (no-JS readers get every panel); hide the
  // inactive ones only once the tab controls are live.
  const initiallyActive = tabs.find((t) => t.getAttribute("aria-selected") === "true") ?? tabs[0];
  for (const panel of panels) {
    panel.hidden = panel.dataset.engPanel !== initiallyActive.dataset.engTab;
  }

  function selectTab(target: HTMLButtonElement) {
    const tabId = target.dataset.engTab;
    for (const tab of tabs) {
      const active = tab === target;
      tab.setAttribute("aria-selected", String(active));
      tab.setAttribute("tabindex", active ? "0" : "-1");
      tab.classList.toggle("bg-[var(--surface-elevated)]", active);
      tab.classList.toggle("shadow-sm", active);
      tab.classList.toggle("text-[var(--text-primary)]", active);
      tab.classList.toggle("text-[var(--text-muted)]", !active);
    }
    for (const panel of panels) {
      panel.hidden = panel.dataset.engPanel !== tabId;
    }
  }

  tabs.forEach((tab, idx) => {
    tab.addEventListener("click", () => selectTab(tab));
    tab.addEventListener("keydown", (e) => {
      let nextIdx = -1;
      if (e.key === "ArrowRight") nextIdx = (idx + 1) % tabs.length;
      else if (e.key === "ArrowLeft") nextIdx = (idx - 1 + tabs.length) % tabs.length;
      else if (e.key === "Home") nextIdx = 0;
      else if (e.key === "End") nextIdx = tabs.length - 1;
      if (nextIdx >= 0) {
        e.preventDefault();
        tabs[nextIdx].focus();
        selectTab(tabs[nextIdx]);
      }
    });
  });
}
