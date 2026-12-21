import { beforeEach, describe, expect, it } from "vitest";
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

beforeEach(() => {
  page = mountPage();
});

describe("main: initApp wiring", () => {
  it("boots preferences, engineering tabs and the demo controller together", async () => {
    const { initApp } = await import("../src/scripts/main");
    expect(() => initApp()).not.toThrow();

    // Preferences applied.
    expect(document.documentElement.dataset.themePref).toBe("system");
    expect(document.documentElement.dataset.theme).toBe("light");
    expect(document.documentElement.lang).toBe("en");
    expect(document.title).toBe(translations.en.page_title);

    // Engineering tabs initialized: only first panel visible.
    expect(page.engPanels[0].hidden).toBe(false);
    expect(page.engPanels[1].hidden).toBe(true);
    clickElement(page.engTabs[1]);
    expect(page.engTabs[1].getAttribute("aria-selected")).toBe("true");
    expect(page.engPanels[1].hidden).toBe(false);
    expect(page.engPanels[0].hidden).toBe(true);

    // Demo initialized: canvas sized, width/board/labels applied, HUD updated.
    expect(page.canvas.width).toBe(800);
    expect(page.canvas.height).toBe(600);
    expect(document.getElementById("demo-width-val")?.textContent).toBe("4 px");
    expect(document.getElementById("hud-width")?.textContent).toBe("4 px");
    expect(document.getElementById("demo-board-label")?.textContent).toBe(translations.en.board_code);
    expect(document.getElementById("demo-fullscreen-label")?.textContent).toBe(translations.en.demo_fullscreen);
    expect(document.getElementById("demo-latency")?.textContent).toBe(translations.en.status_idle);
    expect(page.stage.classList.contains("bg-[#0b101b]")).toBe(true);
    expect(document.getElementById("code-backdrop")?.classList.contains("hidden")).toBe(false);

    // Demo registered its global listeners exactly once.
    expect(h.globalListenerCount()).toBeGreaterThanOrEqual(3);
    expect(h.trackedGlobalListeners().filter((l) => l.type === "keydown" && l.target === "window").length).toBe(1);
  });

  it("propagates language and theme changes from preferences into the demo", async () => {
    const { initApp } = await import("../src/scripts/main");
    initApp();

    const esBtn = page.langButtons.find((b) => b.dataset.langBtn === "es")!;
    const enBtn = page.langButtons.find((b) => b.dataset.langBtn === "en")!;
    clickElement(esBtn);

    expect(document.documentElement.lang).toBe("es");
    expect(document.getElementById("demo-board-label")?.textContent).toBe(translations.es.board_code);
    expect(document.getElementById("demo-fullscreen-label")?.textContent).toBe(translations.es.demo_fullscreen);
    expect(document.getElementById("demo-latency")?.textContent).toBe(translations.es.status_idle);
    expect(document.getElementById("hud-objects")?.textContent).toContain(translations.es.hud_pts_unit);

    // Cycle the board to dot grid and verify theme-driven sync through getResolvedTheme.
    const boardBtn = document.getElementById("demo-board")!;
    for (let i = 0; i < 3; i++) {
      h.advance(200);
      clickElement(boardBtn);
    }
    expect(document.getElementById("demo-board-label")?.textContent).toBe(translations.es.board_dotgrid);
    // System theme resolves light because the dark media query is false.
    expect(page.stage.style.backgroundImage).toContain("rgba(15, 23, 42, 0.22)");
    expect(page.stage.classList.contains("bg-slate-50")).toBe(true);

    const darkBtn = page.themeButtons.find((b) => b.dataset.themeBtn === "dark")!;
    const lightBtn = page.themeButtons.find((b) => b.dataset.themeBtn === "light")!;
    h.advance(200);
    clickElement(darkBtn);
    expect(page.stage.style.backgroundImage).toContain("rgba(148, 163, 184, 0.3)");
    expect(page.stage.classList.contains("bg-[#0b101b]")).toBe(true);

    h.advance(200);
    clickElement(lightBtn);
    expect(page.stage.style.backgroundImage).toContain("rgba(15, 23, 42, 0.22)");
    expect(page.stage.classList.contains("bg-slate-50")).toBe(true);

    h.advance(200);
    clickElement(enBtn);
    expect(document.getElementById("demo-board-label")?.textContent).toBe(translations.en.board_dotgrid);
  });

  it("closes an open mobile menu on Escape and restores focus to the toggle", async () => {
    const { initApp } = await import("../src/scripts/main");
    initApp();
    h.flushRaf();

    clickElement(page.mobileToggle);
    expect(document.getElementById("mobile-menu-toggle")?.getAttribute("aria-expanded")).toBe("true");
    expect(document.getElementById("mobile-nav")?.classList.contains("hidden")).toBe(false);

    // Focus inside the demo so the shortcut handler is active for this key event.
    page.engTabs[0].focus();
    const escape = keyboardEvent("keydown", { key: "Escape" });
    window.dispatchEvent(escape);
    expect(escape.defaultPrevented).toBe(true);
    expect(document.getElementById("mobile-menu-toggle")?.getAttribute("aria-expanded")).toBe("false");
    expect(document.getElementById("mobile-nav")?.classList.contains("hidden")).toBe(true);
    expect(document.activeElement).toBe(page.mobileToggle);
    expect(document.getElementById("demo")?.classList.contains("demo-fs-fallback")).toBe(false);
  });

  it("boots without a demo canvas and keeps preferences/tabs functional", async () => {
    page = mountPage({ omitDemo: true });
    const { initApp } = await import("../src/scripts/main");
    expect(() => initApp()).not.toThrow();

    const esBtn = page.langButtons.find((b) => b.dataset.langBtn === "es")!;
    expect(() => clickElement(esBtn)).not.toThrow();
    expect(document.documentElement.lang).toBe("es");
    expect(document.title).toBe(translations.es.page_title);

    clickElement(page.engTabs[2]);
    expect(page.engPanels[2].hidden).toBe(false);
    expect(page.engPanels[0].hidden).toBe(true);

    // No demo means no demo listeners; the only global listener left is the mobile menu
    // outside-click handler registered by preferences.
    expect(h.trackedGlobalListeners()).toEqual([{ target: "document", type: "click" }]);
  });
});
