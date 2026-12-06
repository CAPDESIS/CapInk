import { initEngineeringTabs, initPreferences } from "./preferences";
import { initDemoController } from "./demoController";

export function initApp() {
  let demoApi: { syncThemeAndLang: () => void } | null = null;

  const prefs = initPreferences({
    onThemeChanged: () => demoApi?.syncThemeAndLang(),
    onLanguageChanged: () => demoApi?.syncThemeAndLang(),
  });

  initEngineeringTabs();

  demoApi = initDemoController({
    getLang: prefs.getLang,
    getResolvedTheme: prefs.getResolvedTheme,
    isMobileMenuOpen: prefs.isMobileMenuOpen,
    closeMobileMenu: prefs.closeMobileMenu,
  });
}
