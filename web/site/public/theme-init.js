(() => {
  try {
    const root = document.documentElement;
    let pref = "system";
    // Mark JS-capable clients so no-JS fallbacks (all panels visible) can be switched off.
    root.dataset.js = "1";

    // Resolve the page language before first paint so lang/og:locale match the chosen language.
    try {
      let lang = null;
      try {
        const savedLang = window.localStorage.getItem("capink-lang");
        if (savedLang === "en" || savedLang === "es") lang = savedLang;
      } catch {
        // Ignore restricted storage environments
      }
      if (!lang) {
        lang = String(navigator.language || "").toLowerCase().startsWith("es") ? "es" : "en";
      }
      root.lang = lang;
      const og = document.querySelector('meta[property="og:locale"]');
      if (og) og.setAttribute("content", lang === "es" ? "es_MX" : "en_US");
    } catch {
      // Keep the static lang when navigator/storage are unavailable
    }

    try {
      const saved = window.localStorage.getItem("capink-theme");
      if (saved === "system" || saved === "light" || saved === "dark") {
        pref = saved;
      }
    } catch {
      // Ignore restricted storage environments
    }

    let resolved = "dark";
    if (pref === "light" || pref === "dark") {
      resolved = pref;
    } else {
      try {
        resolved =
          window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches
            ? "dark"
            : "light";
      } catch {
        resolved = "dark";
      }
    }

    root.dataset.themePref = pref;
    root.dataset.theme = resolved;
    root.style.colorScheme = resolved;
  } catch {
    // Fail safely when DOM or storage APIs are restricted
  }
})();
