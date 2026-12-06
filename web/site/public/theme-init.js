(() => {
  try {
    const root = document.documentElement;
    let pref = "system";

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
