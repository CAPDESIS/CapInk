import { beforeEach, describe, expect, it, vi } from "vitest";
import { translations, type Lang } from "../src/data/i18n";
import { DEMO_FONTS } from "../src/data/demo";
import type { RecordingContext } from "./helpers/canvas";
import {
  clickElement,
  canvasPoint,
  keyboardEvent,
  mountPage,
  pointerEvent,
  type MountedPage,
} from "./helpers/fixture";
import { useHarness } from "./helpers/env";

const h = useHarness();
let page: MountedPage;

interface DemoState {
  lang: Lang;
  resolved: "light" | "dark";
  mobileOpen: boolean;
}

interface DemoEnv {
  api: { syncThemeAndLang: () => void };
  deps: {
    getLang: () => Lang;
    getResolvedTheme: () => "light" | "dark";
    isMobileMenuOpen: () => boolean;
    closeMobileMenu: ReturnType<typeof vi.fn>;
  };
  state: DemoState;
  ctx: RecordingContext;
}

let current: DemoEnv;

function el<T extends HTMLElement = HTMLElement>(id: string): T {
  return document.getElementById(id) as T;
}

function toolButton(id: string): HTMLButtonElement {
  return document.querySelector<HTMLButtonElement>(`.demo-tool[data-tool="${id}"]`)!;
}

function styleButton(style: string): HTMLButtonElement {
  return document.querySelector<HTMLButtonElement>(`.demo-kc-style-btn[data-kc-style="${style}"]`)!;
}

function srText(): string {
  return el("demo-sr-status").textContent ?? "";
}

function hudObjects(): string {
  return el("hud-objects").textContent ?? "";
}

function latencyText(): string {
  return el("demo-latency").textContent ?? "";
}

async function initDemo(options: {
  reducedMotion?: boolean;
  theme?: "light" | "dark";
  lang?: Lang;
  omitDemo?: boolean;
} = {}): Promise<DemoEnv> {
  if (options.reducedMotion) h.setReducedMotion(true);
  page = mountPage({ omitDemo: options.omitDemo });
  const state: DemoState = {
    lang: options.lang ?? "en",
    resolved: options.theme ?? "light",
    mobileOpen: false,
  };
  const closeMobileMenu = vi.fn(() => {
    state.mobileOpen = false;
  });
  const deps = {
    getLang: () => state.lang,
    getResolvedTheme: () => state.resolved,
    isMobileMenuOpen: () => state.mobileOpen,
    closeMobileMenu,
  };
  const { initDemoController } = await import("../src/scripts/demoController");
  const api = initDemoController(deps);
  if (!options.omitDemo) h.flushRaf();
  current = { api, deps, state, ctx: page.ctx };
  return current;
}

function selectTool(id: string, advanceMs = 200): void {
  if (advanceMs > 0) h.advance(advanceMs);
  clickElement(toolButton(id));
}

function dispatchPointerOnCanvas(
  type: string,
  x: number,
  y: number,
  init: {
    pointerType?: string;
    isPrimary?: boolean;
    button?: number;
    pointerId?: number;
    pressure?: number;
  } = {},
): MouseEvent {
  const event = pointerEvent(type, {
    ...canvasPoint(x, y, page.canvasRect),
    pointerType: init.pointerType ?? "mouse",
    isPrimary: init.isPrimary ?? true,
    button: init.button ?? 0,
    pointerId: init.pointerId ?? 1,
    pressure: init.pressure ?? 0.5,
  });
  page.canvas.dispatchEvent(event);
  return event;
}

function dispatchRawPointer(
  type: string,
  clientX: number,
  clientY: number,
  init: { pointerType?: string; pressure?: number } = {},
): MouseEvent {
  const event = pointerEvent(type, {
    clientX,
    clientY,
    pointerType: init.pointerType ?? "mouse",
    isPrimary: true,
    button: 0,
    pointerId: 1,
    pressure: init.pressure ?? 0.5,
  });
  page.canvas.dispatchEvent(event);
  return event;
}

function pointerStroke(
  points: Array<{ x: number; y: number }>,
  options: { pointerType?: string; pressure?: number } = {},
): void {
  const first = points[0];
  const last = points[points.length - 1];
  dispatchPointerOnCanvas("pointerdown", first.x, first.y, options);
  for (let i = 1; i < points.length; i++) {
    dispatchPointerOnCanvas("pointermove", points[i].x, points[i].y, options);
  }
  dispatchPointerOnCanvas("pointerup", last.x, last.y, options);
}

function keyDownOn(target: EventTarget, key: string, init: Record<string, unknown> = {}) {
  const event = keyboardEvent("keydown", { key, ...init });
  target.dispatchEvent(event);
  return event;
}

function pressOnInput(target: HTMLElement, key: string, init: Record<string, unknown> = {}) {
  const event = keyboardEvent("keydown", { key, ...init });
  target.dispatchEvent(event);
  return event;
}

beforeEach(() => {
  page = mountPage();
});

describe("demoController: initialization and global sync", () => {
  it("returns a safe no-op controller when the demo canvas is absent", async () => {
    const env = await initDemo({ omitDemo: true });
    expect(document.getElementById("ink-canvas")).toBeNull();
    expect(typeof env.api.syncThemeAndLang).toBe("function");
    expect(() => env.api.syncThemeAndLang()).not.toThrow();
    expect(h.globalListenerCount()).toBe(0);
  });

  it("initializes DOM state, canvas sizing, tool slider and global listeners once", async () => {
    await initDemo();

    // Initial tool/width/board/fullscreen state.
    expect(page.canvas.width).toBe(800);
    expect(page.canvas.height).toBe(600);
    expect(el("demo-width-val").textContent).toBe("4 px");
    expect(el("hud-width").textContent).toBe("4 px");
    expect((el("demo-width-range") as HTMLInputElement).value).toBe("4");
    const preset4 = page.widthPresets.find((b) => b.dataset.widthPreset === "4")!;
    expect(preset4.getAttribute("aria-pressed")).toBe("true");
    expect(preset4.classList.contains("bg-[var(--accent)]")).toBe(true);
    expect(el("demo-board-label").textContent).toBe(translations.en.board_code);
    expect(page.stage.classList.contains("bg-[#0b101b]")).toBe(true);
    expect(el("code-backdrop").classList.contains("hidden")).toBe(false);
    expect(el("board-overlay-label").classList.contains("hidden")).toBe(true);
    expect(el("demo-fullscreen-label").textContent).toBe(translations.en.demo_fullscreen);
    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("false");
    expect(el("demo-fs-enter-icon").classList.contains("hidden")).toBe(false);
    expect(el("demo-fs-exit-icon").classList.contains("hidden")).toBe(true);
    expect(el("demo-keycast-bar").classList.contains("hidden")).toBe(true);
    expect(el("demo-camera-bubble").classList.contains("hidden")).toBe(true);
    expect(el("demo-halo-ring").classList.contains("hidden")).toBe(true);
    expect(srText()).toBe("");
    expect(toolButton("pen").getAttribute("aria-pressed")).toBe("true");
    expect(toolButton("pen").getAttribute("tabindex")).toBe("0");
    expect(toolButton("eraser").getAttribute("aria-pressed")).toBe("false");
    expect(toolButton("eraser").getAttribute("tabindex")).toBe("-1");

    // Tool slider pill was positioned after the initial rAF for the active pen.
    const pill = el("tool-active-pill");
    expect(pill.classList.contains("opacity-0")).toBe(false);
    expect(pill.classList.contains("opacity-100")).toBe(true);
    expect(pill.style.width).toBe("64px");
    expect(pill.style.height).toBe("36px");
    expect(pill.style.transform).toMatch(/^translate3d\(0px, 0px, 0(?:px)?\)$/);

    // Exactly one listener per global concern.
    expect(h.globalListenerCount()).toBe(3);
    const types = h.trackedGlobalListeners().map((l) => `${l.target}:${l.type}`).sort();
    expect(types).toEqual(["document:fullscreenchange", "window:keydown", "window:resize"]);
  });

  it("syncs language/theme changes across localized labels, keycast and fullscreen dialog", async () => {
    const env = await initDemo();
    const clearsBefore = env.ctx.calls("clearRect").length;
    clickElement(el("demo-fullscreen"));
    h.advance(200);
    h.flushRaf();
    expect(page.demo.getAttribute("role")).toBe("dialog");
    expect(page.demo.getAttribute("aria-label")).toBe(translations.en.demo_fs_dialog_aria);

    env.state.lang = "es";
    env.state.resolved = "dark";
    env.api.syncThemeAndLang();

    expect(el("demo-board-label").textContent).toBe(translations.es.board_code);
    // Still in fullscreen, so labels localize to the exit state.
    expect(el("demo-fullscreen-label").textContent).toBe(translations.es.demo_fullscreen_exit);
    expect(el("demo-fullscreen").getAttribute("title")).toBe(translations.es.demo_fullscreen_exit_title);
    expect(el("demo-keycast-pos-val").textContent).toBe(translations.es.demo_kc_pos_bottom_center);
    expect(el("demo-latency").textContent).toBe(translations.es.status_idle);
    expect(page.demo.getAttribute("aria-label")).toBe(translations.es.demo_fs_dialog_aria);
    expect(env.ctx.calls("clearRect").length).toBeGreaterThan(clearsBefore);
  });
});

describe("demoController: tools, color and width controls", () => {
  it("selects tools via click with slider/ARIA/status updates and debounces rapid clicks", async () => {
    await initDemo();

    clickElement(toolButton("highlighter"));
    expect(toolButton("highlighter").getAttribute("aria-pressed")).toBe("true");
    expect(toolButton("highlighter").getAttribute("tabindex")).toBe("0");
    expect(toolButton("highlighter").classList.contains("text-white")).toBe(true);
    expect(toolButton("highlighter").classList.contains("bg-[var(--accent)]")).toBe(false);
    expect(toolButton("pen").getAttribute("aria-pressed")).toBe("false");
    expect(toolButton("pen").getAttribute("tabindex")).toBe("-1");
    expect(toolButton("pen").classList.contains("text-[var(--text-secondary)]")).toBe(true);
    expect(el("tool-active-pill").style.transform).toMatch(/^translate3d\(64px, 0px, 0(?:px)?\)$/);
    // Announcement clears immediately and is delivered on the next frame.
    expect(srText()).toBe("");
    h.flushRaf();
    expect(srText()).toBe(`${translations.en.sr_tool_selected}: ${translations.en.tool_highlighter}`);

    // Rapid repeat click inside the 180ms cooldown is ignored.
    clickElement(toolButton("eraser"));
    expect(toolButton("highlighter").getAttribute("aria-pressed")).toBe("true");
    expect(toolButton("eraser").getAttribute("aria-pressed")).toBe("false");
    expect(srText()).toContain(translations.en.tool_highlighter);

    h.advance(200);
    clickElement(toolButton("eraser"));
    expect(toolButton("eraser").getAttribute("aria-pressed")).toBe("true");
    expect(toolButton("highlighter").getAttribute("aria-pressed")).toBe("false");
    expect(el("tool-active-pill").style.transform).toMatch(/^translate3d\(128px, 0px, 0(?:px)?\)$/);
  });

  it("navigates the toolbar with roving arrow/Home/End keys and ignores invalid keys", async () => {
    await initDemo();
    const track = el("tool-pill-track");

    toolButton("pen").focus();
    let right = keyboardEvent("keydown", { key: "ArrowRight" });
    toolButton("pen").dispatchEvent(right);
    expect(right.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(toolButton("highlighter"));
    expect(toolButton("highlighter").getAttribute("aria-pressed")).toBe("true");

    // Keyboard selection is not blocked by the click debounce and supports wrap.
    toolButton("pen").focus();
    toolButton("pen").dispatchEvent(keyboardEvent("keydown", { key: "ArrowLeft" }));
    expect(document.activeElement).toBe(toolButton("redact"));
    expect(toolButton("redact").getAttribute("aria-pressed")).toBe("true");

    toolButton("redact").dispatchEvent(keyboardEvent("keydown", { key: "ArrowRight" }));
    expect(document.activeElement).toBe(toolButton("pen"));
    expect(toolButton("pen").getAttribute("aria-pressed")).toBe("true");

    track.dispatchEvent(keyboardEvent("keydown", { key: "End" }));
    expect(document.activeElement).toBe(toolButton("redact"));
    expect(toolButton("redact").getAttribute("aria-pressed")).toBe("true");

    track.dispatchEvent(keyboardEvent("keydown", { key: "Home" }));
    expect(document.activeElement).toBe(toolButton("pen"));
    expect(toolButton("pen").getAttribute("aria-pressed")).toBe("true");

    // Invalid key is ignored without preventing default or moving focus.
    toolButton("pen").focus();
    const invalid = keyboardEvent("keydown", { key: "q" });
    track.dispatchEvent(invalid);
    expect(invalid.defaultPrevented).toBe(false);
    expect(document.activeElement).toBe(toolButton("pen"));
    expect(toolButton("pen").getAttribute("aria-pressed")).toBe("true");
  });

  it("updates active color from swatches and renders strokes/text with it", async () => {
    await initDemo();
    const red = page.swatches.find((b) => b.dataset.color === "#FF5C5C")!;
    const blue = page.swatches.find((b) => b.dataset.color === "#4F7CFF")!;
    clickElement(red);
    expect(red.getAttribute("aria-pressed")).toBe("true");
    expect(blue.getAttribute("aria-pressed")).toBe("false");

    // Pen stroke uses the active stroke color.
    pointerStroke([{ x: 10, y: 10 }, { x: 60, y: 30 }], { pressure: 0.5 });
    const stroke = current.ctx.calls("stroke").at(-1)!;
    expect(stroke.state.strokeStyle).toBe("#FF5C5C");

    // Live color change applies to a visible text input and committed text.
    selectTool("text");
    dispatchPointerOnCanvas("pointerdown", 100, 100);
    expect(page.textInput.classList.contains("hidden")).toBe(false);
    const green = page.swatches.find((b) => b.dataset.color === "#22C55E")!;
    clickElement(green);
    expect(green.getAttribute("aria-pressed")).toBe("true");
    expect(red.getAttribute("aria-pressed")).toBe("false");
    expect(page.textInput.style.color).toBe("#22C55E");
    page.textInput.value = "Green note";
    pressOnInput(page.textInput, "Enter");
    expect(page.textInput.classList.contains("hidden")).toBe(true);
    expect(current.ctx.calls("fillText").some((op) => op.args[0] === "Green note" && op.state.fillStyle === "#22C55E")).toBe(true);
  });

  it("clamps stroke width controls across presets, slider and buttons", async () => {
    const env = await initDemo();
    const presets = (width: number) => page.widthPresets.find((b) => Number(b.dataset.widthPreset) === width)!;
    const range = el<HTMLInputElement>("demo-width-range");

    clickElement(presets(14));
    expect(el("demo-width-val").textContent).toBe("14 px");
    expect(el("hud-width").textContent).toBe("14 px");
    expect(range.value).toBe("14");
    expect(presets(14).getAttribute("aria-pressed")).toBe("true");
    expect(presets(4).getAttribute("aria-pressed")).toBe("false");
    expect(presets(4).classList.contains("text-[var(--text-secondary)]")).toBe(true);
    expect(presets(14).classList.contains("bg-[var(--accent)]")).toBe(true);

    // Drawing uses the updated stroke width: 14 * (0.45 + 0.5*0.9) = 12.6.
    pointerStroke([{ x: 10, y: 10 }, { x: 50, y: 10 }], { pressure: 0.5 });
    expect(env.ctx.calls("stroke").at(-1)!.state.lineWidth).toBeCloseTo(12.6);

    // Slider input clamps out-of-range values to 1..28.
    range.value = "99";
    range.dispatchEvent(new Event("input", { bubbles: true }));
    expect(el("demo-width-val").textContent).toBe("28 px");
    expect(range.value).toBe("28");
    expect(presets(24).getAttribute("aria-pressed")).toBe("false");

    clickElement(el("demo-width-inc"));
    expect(el("demo-width-val").textContent).toBe("28 px");

    range.value = "0";
    range.dispatchEvent(new Event("input", { bubbles: true }));
    expect(el("demo-width-val").textContent).toBe("1 px");
    expect(range.value).toBe("1");
    expect(el("hud-width").textContent).toBe("1 px");

    clickElement(el("demo-width-dec"));
    expect(el("demo-width-val").textContent).toBe("1 px");

    clickElement(el("demo-width-inc"));
    expect(el("demo-width-val").textContent).toBe("2 px");
    expect(presets(2).getAttribute("aria-pressed")).toBe("true");

    clickElement(presets(8));
    expect(el("demo-width-val").textContent).toBe("8 px");
    expect(presets(8).getAttribute("aria-pressed")).toBe("true");
  });

  it("cycles board backgrounds with localized labels and theme-aware dot grid", async () => {
    const env = await initDemo();
    const board = el("demo-board");
    const label = el("demo-board-label");
    const overlay = el("board-overlay-label");
    const backdrop = el("code-backdrop");
    const clearsBefore = env.ctx.calls("clearRect").length;

    clickElement(board);
    h.flushRaf();
    expect(label.textContent).toBe(translations.en.board_whiteboard);
    expect(overlay.textContent).toBe(translations.en.board_label_whiteboard);
    expect(overlay.getAttribute("data-i18n")).toBe("board_label_whiteboard");
    expect(overlay.classList.contains("hidden")).toBe(false);
    expect(overlay.className).toContain("text-slate-700");
    expect(page.stage.classList.contains("bg-[#f8fafc]")).toBe(true);
    expect(backdrop.classList.contains("hidden")).toBe(true);
    expect(srText()).toBe(`${translations.en.sr_board_changed}: ${translations.en.board_whiteboard}`);
    expect(env.ctx.calls("clearRect").length).toBeGreaterThan(clearsBefore);

    h.advance(200);
    clickElement(board);
    expect(label.textContent).toBe(translations.en.board_blackboard);
    expect(overlay.textContent).toBe(translations.en.board_label_blackboard);
    expect(overlay.className).toContain("text-slate-300");
    expect(page.stage.classList.contains("bg-[#0b0f17]")).toBe(true);

    h.advance(200);
    clickElement(board);
    expect(label.textContent).toBe(translations.en.board_dotgrid);
    expect(overlay.textContent).toBe(translations.en.board_label_dotgrid);
    expect(page.stage.classList.contains("bg-slate-50")).toBe(true);
    expect(page.stage.style.backgroundImage).toContain("rgba(15, 23, 42, 0.22)");
    expect(page.stage.style.backgroundSize).toBe("20px 20px");

    // Dark theme sync re-applies dotgrid with dark tokens while staying in dotgrid.
    env.state.resolved = "dark";
    env.api.syncThemeAndLang();
    expect(label.textContent).toBe(translations.en.board_dotgrid);
    expect(overlay.className).toContain("text-slate-300");
    expect(page.stage.classList.contains("bg-[#0b101b]")).toBe(true);
    expect(page.stage.classList.contains("bg-slate-50")).toBe(false);
    expect(page.stage.style.backgroundImage).toContain("rgba(148, 163, 184, 0.3)");

    h.advance(200);
    clickElement(board);
    expect(label.textContent).toBe(translations.en.board_code);
    expect(overlay.classList.contains("hidden")).toBe(true);
    expect(backdrop.classList.contains("hidden")).toBe(false);
    expect(page.stage.classList.contains("bg-[#0b101b]")).toBe(true);
    expect(page.stage.classList.contains("bg-slate-50")).toBe(false);
    expect(page.stage.style.backgroundImage).toBe("");
  });
});

describe("demoController: pointer strokes, eraser, laser, step and bounds", () => {
  it("draws pen strokes via pointer events, updates HUD/latency and resets to idle", async () => {
    const env = await initDemo();
    expect(hudObjects()).toBe("0 · 0 pts");

    pointerStroke([{ x: 10, y: 10 }, { x: 50, y: 30 }], { pointerType: "mouse", pressure: 0.5 });
    expect(hudObjects()).toBe("1 · 2 pts");
    expect(latencyText()).toMatch(/^\d+\.\d{2} ms \(mouse\)$/);
    expect(el("hud-fps").textContent).toMatch(/FPS$/);
    expect(el("hud-frame-time").textContent).toMatch(/ms$/);
    expect(env.ctx.calls("clearRect").length).toBeGreaterThan(0);
    expect(env.ctx.calls("stroke").some((op) => op.args.length === 0 && op.state.strokeStyle === "#4F7CFF")).toBe(true);

    h.advance(650);
    expect(latencyText()).toBe(translations.en.status_idle);
    expect(el("hud-fps").textContent).toBe("0 FPS");
    expect(el("hud-frame-time").textContent).toBe("0.00 ms");
    expect(hudObjects()).toBe("1 · 2 pts");

    // Touch and pen pointer types are localized in status text.
    pointerStroke([{ x: 100, y: 100 }, { x: 140, y: 120 }], { pointerType: "touch" });
    expect(latencyText()).toContain(`(${translations.en.ptr_touch})`);
    expect(hudObjects()).toBe("2 · 4 pts");
    pointerStroke([{ x: 200, y: 100 }, { x: 240, y: 120 }], { pointerType: "pen" });
    expect(latencyText()).toContain(`(${translations.en.ptr_pen})`);
    expect(hudObjects()).toBe("3 · 6 pts");
  });

  it("ignores non-primary/right-mouse pointers and cancels strokes on pointercancel or lost capture", async () => {
    await initDemo();
    const baseClears = current.ctx.calls("clearRect").length;

    dispatchPointerOnCanvas("pointerdown", 20, 20, { isPrimary: false });
    expect(current.ctx.calls("clearRect").length).toBe(baseClears);
    expect(hudObjects()).toBe("0 · 0 pts");

    dispatchPointerOnCanvas("pointerdown", 20, 20, { pointerType: "mouse", button: 2 });
    expect(current.ctx.calls("clearRect").length).toBe(baseClears);

    // pointermove without an active stroke does nothing.
    dispatchPointerOnCanvas("pointermove", 50, 50);
    expect(current.ctx.calls("clearRect").length).toBe(baseClears);

    // pointercancel aborts the in-progress stroke.
    dispatchPointerOnCanvas("pointerdown", 10, 10);
    dispatchPointerOnCanvas("pointermove", 30, 30);
    dispatchPointerOnCanvas("pointercancel", 30, 30);
    dispatchPointerOnCanvas("pointerup", 30, 30);
    expect(hudObjects()).toBe("0 · 0 pts");

    // lostpointercapture cancels an active stroke too.
    dispatchPointerOnCanvas("pointerdown", 10, 10);
    dispatchPointerOnCanvas("pointermove", 40, 40);
    page.canvas.dispatchEvent(new Event("lostpointercapture"));
    dispatchPointerOnCanvas("pointerup", 40, 40);
    expect(hudObjects()).toBe("0 · 0 pts");

    // A completed stroke afterwards still commits normally.
    pointerStroke([{ x: 10, y: 10 }, { x: 30, y: 30 }]);
    expect(hudObjects()).toBe("1 · 2 pts");
  });

  it("erases strokes with the eraser pointer tool and returns to idle", async () => {
    await initDemo();
    pointerStroke([{ x: 20, y: 20 }, { x: 120, y: 20 }], { pressure: 0.5 });
    expect(hudObjects()).toBe("1 · 2 pts");

    selectTool("eraser");
    const clearsBefore = current.ctx.calls("clearRect").length;
    pointerStroke([{ x: 60, y: 20 }, { x: 80, y: 20 }], { pressure: 0.5 });
    expect(current.ctx.calls("clearRect").length).toBeGreaterThan(clearsBefore);
    expect(hudObjects()).toBe("0 · 0 pts");
    expect(latencyText()).toBe(translations.en.status_idle);

    // Negative: erasing empty space leaves the canvas idle and empty.
    const clearsAfterErase = current.ctx.calls("clearRect").length;
    pointerStroke([{ x: 700, y: 500 }, { x: 710, y: 510 }]);
    expect(hudObjects()).toBe("0 · 0 pts");
    expect(current.ctx.calls("clearRect").length).toBe(clearsAfterErase);
    expect(latencyText()).toBe(translations.en.status_idle);
  });

  it("animates laser strokes and expires them through the idle reset", async () => {
    const env = await initDemo();
    selectTool("laser");
    h.flushRaf();
    const clearBefore = env.ctx.calls("clearRect").length;
    dispatchPointerOnCanvas("pointerdown", 50, 50, { pointerType: "touch" });
    expect(h.pendingRafCount()).toBe(1);
    dispatchPointerOnCanvas("pointermove", 90, 70, { pointerType: "touch" });
    dispatchPointerOnCanvas("pointerup", 90, 70, { pointerType: "touch" });
    expect(hudObjects()).toMatch(/^0 · \d+ pts$/);
    // Laser rendering happens on the animation frame, coalesced across moves.
    const now = h.now();
    h.flushRaf(now + 16);
    expect(env.ctx.calls("clearRect").length).toBeGreaterThan(clearBefore);
    expect(h.pendingRafCount()).toBe(1);

    // Expire the laser TTL by flushing a frame far enough in the future.
    h.flushRaf(now + 1300);
    expect(h.pendingRafCount()).toBe(0);
    expect(latencyText()).toBe(translations.en.status_idle);
    expect(hudObjects()).toBe("0 · 0 pts");
  });

  it("places numbered steps with duplicate-click protection", async () => {
    await initDemo();
    selectTool("step");

    dispatchPointerOnCanvas("pointerdown", 100, 100);
    expect(hudObjects().startsWith("1 · ")).toBe(true);
    // Same spot within 220ms is ignored.
    dispatchPointerOnCanvas("pointerdown", 105, 105);
    expect(hudObjects().startsWith("2 · ")).toBe(false);
    h.flushRaf();
    expect(current.ctx.calls("fillText").map((op) => op.args[0])).toContain("1");

    // After 220ms the same spot places step 2.
    h.advance(221);
    dispatchPointerOnCanvas("pointerdown", 100, 100);
    h.flushRaf();
    expect(current.ctx.calls("fillText").map((op) => op.args[0])).toEqual(expect.arrayContaining(["1", "2"]));

    // A different spot is accepted immediately and gets the next number.
    dispatchPointerOnCanvas("pointerdown", 300, 260);
    h.flushRaf();
    expect(current.ctx.calls("fillText").map((op) => op.args[0])).toEqual(expect.arrayContaining(["1", "2", "3"]));
  });

  it("keeps out-of-bounds pointer coordinates finite and clamps dirty tile notes", async () => {
    await initDemo();
    // Enable dirty tile overlay so latency reports active tile count.
    clickElement(el("demo-tiles"));
    expect(el("demo-tiles").getAttribute("aria-pressed")).toBe("true");
    h.advance(200);

    // Far negative coordinates: stroke is still drawn, but no dirty tiles are
    // in the visible grid so latency must not report fake zones.
    dispatchRawPointer("pointerdown", -2000, -2000);
    dispatchRawPointer("pointermove", -1900, -1900);
    dispatchRawPointer("pointerup", -1900, -1900);
    expect(latencyText()).not.toContain("zone");
    expect(latencyText()).not.toMatch(/NaN|undefined/);
    expect(hudObjects()).toBe("1 · 2 pts");

    // Far positive coordinates: in-progress dirty bbox stays empty (no tile
    // outside the 4x3 grid) and HUD stats remain bounded.
    dispatchRawPointer("pointerdown", 5000, 5000);
    dispatchRawPointer("pointermove", 5100, 5100);
    dispatchRawPointer("pointerup", 5100, 5100);
    expect(latencyText()).not.toContain("zone");
    expect(latencyText()).not.toMatch(/NaN|undefined/);
    expect(hudObjects()).toBe("2 · 4 pts");

    // A stroke starting inside and ending far outside clamps its dirty bbox to
    // the visible 4x3 tile grid (12 zones) and never emits out-of-grid labels.
    current.ctx.clearOps();
    dispatchPointerOnCanvas("pointerdown", 10, 10);
    dispatchRawPointer("pointermove", 5000, 5000);
    dispatchRawPointer("pointerup", 5000, 5000);
    expect(latencyText()).toMatch(/\(mouse · 12 zones\)$/);
    expect(hudObjects()).toBe("3 · 6 pts");
    const tileLabels = current.ctx
      .texts()
      .filter((text) => text.includes(translations.en.tile_overlay_label))
      .map((text) => text.match(/\((\d+),(\d+)\)$/))
      .filter((match): match is RegExpMatchArray => Boolean(match));
    expect(tileLabels.length).toBeGreaterThanOrEqual(12);
    // The final renderAll after pointerup paints the full clamped 4x3 grid.
    const lastOverlayLabels = tileLabels.slice(-12);
    expect(new Set(lastOverlayLabels.map((m) => `${m[1]},${m[2]}`)).size).toBe(12);
    for (const match of lastOverlayLabels) {
      expect(Number(match[1])).toBeGreaterThanOrEqual(0);
      expect(Number(match[1])).toBeLessThanOrEqual(3);
      expect(Number(match[2])).toBeGreaterThanOrEqual(0);
      expect(Number(match[2])).toBeLessThanOrEqual(2);
    }
    const countedTiles = current.ctx
      .calls("fillRect")
      .filter((op) => op.state.fillStyle === "rgba(16, 185, 129, 0.12)");
    expect(countedTiles.length).toBeGreaterThanOrEqual(12);
    expect(countedTiles.slice(-12)).toHaveLength(12);

    for (const op of current.ctx.calls()) {
      for (const arg of op.args) {
        if (typeof arg === "number") expect(Number.isFinite(arg)).toBe(true);
      }
    }

    // A stroke near the origin reports a single dirty tile.
    pointerStroke([{ x: 10, y: 10 }, { x: 20, y: 20 }]);
    expect(latencyText()).toContain("1 zone)");
    expect(hudObjects()).toBe("4 · 8 pts");
  });

  it("clamps the text input inside the canvas for out-of-bounds clicks", async () => {
    await initDemo();
    selectTool("text");
    dispatchRawPointer("pointerdown", -5000, -5000);
    expect(page.textInput.classList.contains("hidden")).toBe(false);
    expect(page.textInput.style.left).toBe("8px");
    expect(page.textInput.style.top).toBe("8px");
    pressOnInput(page.textInput, "Escape");

    h.advance(250);
    dispatchRawPointer("pointerdown", 10000, 10000);
    expect(page.textInput.classList.contains("hidden")).toBe(false);
    expect(page.textInput.style.left).toBe("630px");
    expect(page.textInput.style.top).toBe("566px");
    pressOnInput(page.textInput, "Escape");
    expect(hudObjects()).toBe("0 · 0 pts");
  });
});

describe("demoController: text editing, styles and blur negatives", () => {
  it("opens text input on click, deduplicates rapid clicks, commits on Enter and renders text", async () => {
    const env = await initDemo();
    selectTool("text");

    dispatchPointerOnCanvas("pointerdown", 100, 100);
    expect(page.textInput.classList.contains("hidden")).toBe(false);
    expect(page.textInput.style.left).toBe("100px");
    expect(page.textInput.style.top).toBe("88px");
    expect(document.activeElement).toBe(page.textInput);

    // Typing followed by a rapid duplicate click preserves the draft.
    page.textInput.value = "Hola";
    dispatchPointerOnCanvas("pointerdown", 104, 102);
    expect(page.textInput.value).toBe("Hola");
    expect(page.textInput.classList.contains("hidden")).toBe(false);

    const enter = pressOnInput(page.textInput, "Enter");
    expect(enter.defaultPrevented).toBe(true);
    expect(page.textInput.classList.contains("hidden")).toBe(true);
    expect(page.textInput.value).toBe("");
    expect(hudObjects()).toBe("1 · 2 pts");
    expect(env.ctx.calls("fillText").map((op) => op.args[0])).toContain("Hola");
    const textOp = env.ctx.calls("fillText").filter((op) => op.args[0] === "Hola").at(-1)!;
    expect(textOp.state.fillStyle).toBe("#4F7CFF");
    expect(textOp.state.font).toContain(DEMO_FONTS[0].stack);

    // Negative: Enter on an empty draft closes the input without creating an item.
    h.advance(250);
    dispatchPointerOnCanvas("pointerdown", 200, 150);
    expect(page.textInput.classList.contains("hidden")).toBe(false);
    page.textInput.value = "   ";
    const emptyEnter = pressOnInput(page.textInput, "Enter");
    expect(emptyEnter.defaultPrevented).toBe(true);
    expect(page.textInput.classList.contains("hidden")).toBe(true);
    expect(hudObjects()).toBe("1 · 2 pts");
  });

  it("applies font, bold, backdrop and color styles to a pending text and commits them on tool switch", async () => {
    const env = await initDemo();
    selectTool("text");
    dispatchPointerOnCanvas("pointerdown", 120, 150);
    expect(page.textInput.classList.contains("hidden")).toBe(false);
    page.textInput.value = "Styled";

    const fontSelect = el<HTMLSelectElement>("demo-font");
    fontSelect.value = "mono";
    fontSelect.dispatchEvent(new Event("change", { bubbles: true }));
    expect(page.textInput.style.fontFamily).toBe(DEMO_FONTS.find((f) => f.id === "mono")!.stack);
    expect(document.activeElement).toBe(page.textInput);

    clickElement(el("demo-text-bold"));
    expect(el("demo-text-bold").getAttribute("aria-pressed")).toBe("true");
    expect(page.textInput.style.fontWeight).toBe("800");
    expect(document.activeElement).toBe(page.textInput);

    clickElement(el("demo-text-backdrop"));
    expect(el("demo-text-backdrop").getAttribute("aria-pressed")).toBe("true");
    expect(page.textInput.style.backgroundColor).toBe("rgba(15, 23, 42, 0.88)");
    expect(document.activeElement).toBe(page.textInput);

    const green = page.swatches.find((b) => b.dataset.color === "#22C55E")!;
    clickElement(green);
    expect(page.textInput.style.color).toBe("#22C55E");

    // Switching tools commits the pending text with the selected styles.
    selectTool("pen");
    expect(page.textInput.classList.contains("hidden")).toBe(true);
    expect(hudObjects()).toBe("1 · 2 pts");
    const op = env.ctx.calls("fillText").filter((o) => o.args[0] === "Styled").at(-1)!;
    expect(op).toBeTruthy();
    expect(op.state.fillStyle).toBe("#22C55E");
    expect(op.state.font).toContain(DEMO_FONTS.find((f) => f.id === "mono")!.stack);
    expect(op.state.font).toContain("800");
    expect(env.ctx.calls("roundRect").length).toBeGreaterThan(0);

    // Bold/backdrop toggle states are reflected in aria-pressed and can be turned off.
    h.advance(200);
    clickElement(el("demo-text-bold"));
    expect(el("demo-text-bold").getAttribute("aria-pressed")).toBe("false");
    h.advance(200);
    clickElement(el("demo-text-backdrop"));
    expect(el("demo-text-backdrop").getAttribute("aria-pressed")).toBe("false");
  });

  it("keeps pending text open when focus moves to style controls and supports Ctrl+B / Ctrl+K (#198)", async () => {
    const env = await initDemo();
    selectTool("text");
    dispatchPointerOnCanvas("pointerdown", 120, 150);
    page.textInput.value = "Shortcuts";

    // Moving focus to any text style control (bold, backdrop, font, color) must NOT commit on blur.
    for (const target of [
      el("demo-text-bold"),
      el("demo-text-backdrop"),
      el("demo-font"),
      page.swatches[0],
    ]) {
      page.textInput.dispatchEvent(new FocusEvent("blur", { relatedTarget: target }));
      expect(page.textInput.classList.contains("hidden")).toBe(false);
    }

    // Safari never focuses buttons, so mousedown itself must not move the focus.
    for (const target of [el("demo-text-bold"), el("demo-text-backdrop"), page.swatches[0]]) {
      const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
      target.dispatchEvent(down);
      expect(down.defaultPrevented).toBe(true);
    }

    // Ctrl+B toggles bold while typing.
    const ctrlB = new KeyboardEvent("keydown", { key: "b", ctrlKey: true, cancelable: true, bubbles: true });
    page.textInput.dispatchEvent(ctrlB);
    expect(ctrlB.defaultPrevented).toBe(true);
    expect(el("demo-text-bold").getAttribute("aria-pressed")).toBe("true");
    expect(page.textInput.style.fontWeight).toBe("800");

    // Ctrl+K toggles backdrop card while typing.
    const ctrlK = new KeyboardEvent("keydown", { key: "k", ctrlKey: true, cancelable: true, bubbles: true });
    page.textInput.dispatchEvent(ctrlK);
    expect(ctrlK.defaultPrevented).toBe(true);
    expect(el("demo-text-backdrop").getAttribute("aria-pressed")).toBe("true");
    expect(page.textInput.style.backgroundColor).toBe("rgba(15, 23, 42, 0.88)");

    // Blurring to an unrelated element still commits with the updated styles.
    page.textInput.dispatchEvent(new FocusEvent("blur", { relatedTarget: document.body }));
    expect(page.textInput.classList.contains("hidden")).toBe(true);
    const op = env.ctx.calls("fillText").filter((o) => o.args[0] === "Shortcuts").at(-1)!;
    expect(op).toBeTruthy();
    expect(op.state.font).toContain("800");
    expect(env.ctx.calls("roundRect").length).toBeGreaterThan(0);
  });

  it("cancels text with Escape without committing and stops shortcut propagation", async () => {
    await initDemo();
    selectTool("text");
    dispatchPointerOnCanvas("pointerdown", 100, 100);
    page.textInput.value = "discard me";

    const escape = pressOnInput(page.textInput, "Escape");
    expect(escape.defaultPrevented).toBe(true);
    expect(page.textInput.value).toBe("");
    expect(page.textInput.classList.contains("hidden")).toBe(true);
    expect(hudObjects()).toBe("0 · 0 pts");

    // Escape after cancel must not resurrect discarded text.
    page.textInput.blur();
    expect(hudObjects()).toBe("0 · 0 pts");
  });

  it("handles blur during text editing without phantom or duplicate items", async () => {
    await initDemo();
    selectTool("text");

    // Blur with whitespace-only draft: no phantom item is created.
    dispatchPointerOnCanvas("pointerdown", 100, 100);
    page.textInput.value = "   ";
    page.textInput.blur();
    expect(page.textInput.classList.contains("hidden")).toBe(true);
    expect(page.textInput.value).toBe("");
    expect(hudObjects()).toBe("0 · 0 pts");

    // Blur with real text commits exactly one item; repeated blur does not duplicate.
    h.advance(250);
    dispatchPointerOnCanvas("pointerdown", 140, 120);
    page.textInput.value = "Blurred";
    page.textInput.blur();
    expect(page.textInput.classList.contains("hidden")).toBe(true);
    expect(page.textInput.value).toBe("");
    expect(hudObjects()).toBe("1 · 2 pts");
    page.textInput.blur();
    expect(hudObjects()).toBe("1 · 2 pts");

    // Cancel via Escape then blur does not commit the canceled draft.
    h.advance(250);
    dispatchPointerOnCanvas("pointerdown", 180, 140);
    page.textInput.value = "Canceled";
    pressOnInput(page.textInput, "Escape");
    page.textInput.blur();
    expect(hudObjects()).toBe("1 · 2 pts");
  });

  it("commits the previous draft when a new text cursor opens elsewhere", async () => {
    await initDemo();
    selectTool("text");
    dispatchPointerOnCanvas("pointerdown", 100, 100);
    page.textInput.value = "First";
    h.advance(250);
    dispatchPointerOnCanvas("pointerdown", 220, 180);
    expect(hudObjects()).toBe("1 · 2 pts");
    expect(page.textInput.classList.contains("hidden")).toBe(false);
    expect(page.textInput.value).toBe("");
    expect(page.textInput.style.left).toBe("220px");
    page.textInput.value = "Second";
    pressOnInput(page.textInput, "Enter");
    expect(hudObjects()).toBe("2 · 4 pts");
  });
});

describe("demoController: toggles (fill, tiles, rainbow, ripples, halo, camera, timer, keycast)", () => {
  it("toggles fill, tiles, rainbow and ripples with observable canvas/DOM effects", async () => {
    const env = await initDemo();

    // Fill: rectangle draws translucent fill and keeps aria-pressed state.
    clickElement(el("demo-fill"));
    expect(el("demo-fill").getAttribute("aria-pressed")).toBe("true");
    expect(el("demo-fill").classList.contains("bg-[var(--accent-soft)]")).toBe(true);
    selectTool("rect");
    pointerStroke([{ x: 50, y: 50 }, { x: 120, y: 110 }], { pressure: 0.5 });
    expect(env.ctx.calls("fillRect").some((op) => op.state.globalAlpha === 0.16)).toBe(true);
    h.advance(200);
    clickElement(el("demo-fill"));
    expect(el("demo-fill").getAttribute("aria-pressed")).toBe("false");

    // Tiles: overlay is drawn and latency includes the active zone count.
    clickElement(el("demo-tiles"));
    selectTool("pen");
    pointerStroke([{ x: 10, y: 10 }, { x: 20, y: 20 }], { pressure: 0.5 });
    expect(latencyText()).toMatch(/1 zone\)$/);
    expect(env.ctx.texts().some((t) => t.includes(translations.en.tile_overlay_label))).toBe(true);

    // Rainbow: pen segments use hsl colors.
    h.advance(200);
    clickElement(el("demo-rainbow"));
    expect(el("demo-rainbow").getAttribute("aria-pressed")).toBe("true");
    pointerStroke([{ x: 100, y: 100 }, { x: 140, y: 130 }, { x: 180, y: 110 }], { pressure: 0.5 });
    expect(env.ctx.calls("stroke").some((op) => op.state.strokeStyle.startsWith("hsl("))).toBe(true);

    // Ripples: enabling schedules transient animation frame on pointerdown.
    h.advance(200);
    clickElement(el("demo-ripples"));
    expect(el("demo-ripples").getAttribute("aria-pressed")).toBe("true");
    h.flushRaf();
    dispatchPointerOnCanvas("pointerdown", 60, 60);
    expect(h.pendingRafCount()).toBe(1);
    dispatchPointerOnCanvas("pointerup", 60, 60);
    const now = h.now();
    h.flushRaf(now + 400);
    expect(h.pendingRafCount()).toBe(0);
    expect(latencyText()).toBe(translations.en.status_idle);
    h.advance(200);
    clickElement(el("demo-ripples"));
    expect(el("demo-ripples").getAttribute("aria-pressed")).toBe("false");
  });

  it("toggles cursor halo visibility/transform and camerabubble shape classes", async () => {
    await initDemo();

    // Halo follows stage pointermove and hides on pointerleave.
    clickElement(el("demo-halo"));
    expect(el("demo-halo").getAttribute("aria-pressed")).toBe("true");
    const stageMove = pointerEvent("pointermove", { clientX: 110, clientY: 70 });
    page.stage.dispatchEvent(stageMove);
    expect(el("demo-halo-ring").classList.contains("hidden")).toBe(false);
    expect(el("demo-halo-ring").style.transform).toBe("translate3d(72.0px, 22.0px, 0)");
    page.stage.dispatchEvent(pointerEvent("pointerleave", {}));
    expect(el("demo-halo-ring").classList.contains("hidden")).toBe(true);
    h.advance(200);
    clickElement(el("demo-halo"));
    expect(el("demo-halo").getAttribute("aria-pressed")).toBe("false");
    // Disabled halo ignores pointermove.
    page.stage.dispatchEvent(pointerEvent("pointermove", { clientX: 200, clientY: 120 }));
    expect(el("demo-halo-ring").classList.contains("hidden")).toBe(true);

    // Camera bubble visibility and 3-shape cycle with debounce.
    clickElement(el("demo-camera"));
    expect(el("demo-camera").getAttribute("aria-pressed")).toBe("true");
    const bubble = el("demo-camera-bubble");
    expect(bubble.classList.contains("hidden")).toBe(false);
    expect(bubble.className).toContain("rounded-full");
    clickElement(bubble);
    expect(bubble.className).toContain("rounded-2xl");
    expect(bubble.className).not.toContain("h-[78px]");
    // Rapid bubble click within cooldown ignored.
    clickElement(bubble);
    expect(bubble.className).not.toContain("h-[78px]");
    h.advance(200);
    clickElement(bubble);
    expect(bubble.className).toContain("h-[78px]");
    expect(bubble.className).toContain("w-[138px]");
    h.advance(200);
    clickElement(bubble);
    expect(bubble.className).toContain("rounded-full");
    h.advance(200);
    clickElement(el("demo-camera"));
    expect(el("demo-camera").getAttribute("aria-pressed")).toBe("false");
    expect(bubble.classList.contains("hidden")).toBe(true);
  });

  it("runs one interval for the break timer, resets to 15:00 and clears on toggle off", async () => {
    const env = await initDemo();
    const timerBtn = el("demo-timer");

    clickElement(timerBtn);
    expect(timerBtn.getAttribute("aria-pressed")).toBe("true");
    expect(env.ctx.texts().at(-1)).toContain(`${translations.en.timer_hud_prefix} 15:00`);

    // Rapid repeat click inside cooldown is ignored (timer stays enabled).
    clickElement(timerBtn);
    expect(timerBtn.getAttribute("aria-pressed")).toBe("true");

    // One tick decrements a single interval and renders once.
    const clearsBeforeTick = env.ctx.calls("clearRect").length;
    h.advance(1000);
    expect(env.ctx.calls("clearRect").length).toBe(clearsBeforeTick + 1);
    expect(env.ctx.texts().at(-1)).toContain(`${translations.en.timer_hud_prefix} 14:59`);

    h.advance(1000);
    expect(env.ctx.texts().at(-1)).toContain(`${translations.en.timer_hud_prefix} 14:58`);

    h.advance(200);
    clickElement(timerBtn);
    expect(timerBtn.getAttribute("aria-pressed")).toBe("false");
    const clearsAfterOff = env.ctx.calls("clearRect").length;
    h.advance(5000);
    expect(env.ctx.calls("clearRect").length).toBe(clearsAfterOff);

    // Re-enabling resets to 15:00 and still uses a single interval.
    h.advance(200);
    clickElement(timerBtn);
    expect(timerBtn.getAttribute("aria-pressed")).toBe("true");
    expect(env.ctx.texts().at(-1)).toContain(`${translations.en.timer_hud_prefix} 15:00`);
    const clearsBeforeSecondRun = env.ctx.calls("clearRect").length;
    h.advance(1000);
    expect(env.ctx.calls("clearRect").length).toBe(clearsBeforeSecondRun + 1);
    expect(env.ctx.texts().at(-1)).toContain(`${translations.en.timer_hud_prefix} 14:59`);
  });

  it("shows KeyCast HUD for repeated keys, caps rows, trims duplicates and clears on disable", async () => {
    await initDemo();
    h.flushRaf();
    const hud = el("demo-keycast-hud");
    const canvasContextMenu = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    page.canvas.dispatchEvent(canvasContextMenu);
    expect(canvasContextMenu.defaultPrevented).toBe(false);
    expect(hud.children.length).toBe(0);

    clickElement(el("demo-keycast"));
    expect(el("demo-keycast").getAttribute("aria-pressed")).toBe("true");
    expect(el("demo-keycast-bar").classList.contains("hidden")).toBe(false);
    expect(hud.children.length).toBe(1);
    expect(hud.textContent).toContain(translations.en.demo_kc_style_keycap3d);
    expect(hud.textContent).toContain("Ctrl");
    expect(hud.textContent).toContain("Shift");
    expect(hud.textContent).toContain("Alt");
    expect(hud.textContent).toContain("K");

    // Right click and wheel are captured only while KeyCast is enabled.
    const context = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    page.canvas.dispatchEvent(context);
    expect(context.defaultPrevented).toBe(true);
    expect(hud.children.length).toBe(2);
    expect(hud.textContent).toContain("Right Click");
    page.canvas.dispatchEvent(new WheelEvent("wheel", { deltaY: -5, bubbles: true }));
    expect(hud.textContent).toContain("Wheel");
    page.canvas.dispatchEvent(new WheelEvent("wheel", { deltaY: 5, bubbles: true }));
    // 5 distinct rows would exceed the cap of 4; oldest row is trimmed.
    expect(hud.children.length).toBeLessThanOrEqual(4);

    // Repeating the same key within 900ms increments a repeat badge on one row.
    page.canvas.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    const rowsAfterFirst = hud.children.length;
    page.canvas.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true }));
    expect(hud.children.length).toBeLessThanOrEqual(rowsAfterFirst);
    expect(hud.textContent).toContain("x2");

    // Zero-delta wheel is ignored.
    const childrenBefore = hud.children.length;
    page.canvas.dispatchEvent(new WheelEvent("wheel", { deltaY: 0, bubbles: true }));
    expect(hud.children.length).toBe(childrenBefore);

    // After 1600ms idle timers remove all rows.
    h.advance(1600);
    expect(hud.children.length).toBe(0);

    // Disabling clears HUD and re-enables native context menu.
    h.advance(200);
    clickElement(el("demo-keycast"));
    expect(el("demo-keycast").getAttribute("aria-pressed")).toBe("false");
    expect(el("demo-keycast-bar").classList.contains("hidden")).toBe(true);
    expect(hud.children.length).toBe(0);
    const afterDisable = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
    page.canvas.dispatchEvent(afterDisable);
    expect(afterDisable.defaultPrevented).toBe(false);
  });

  it("switches KeyCast styles, corners and compact symbols with localized labels", async () => {
    const env = await initDemo();
    const hud = el("demo-keycast-hud");
    clickElement(el("demo-keycast"));
    h.flushRaf();

    clickElement(styleButton("glass"));
    expect(styleButton("glass").getAttribute("aria-pressed")).toBe("true");
    expect(styleButton("glass").className).toContain("bg-[var(--accent)]");
    expect(styleButton("keycap3d").getAttribute("aria-pressed")).toBe("false");
    expect(hud.children.length).toBe(1);
    expect(hud.textContent).toContain(translations.en.demo_kc_style_glass);

    clickElement(el("demo-keycast-pos"));
    expect(el("demo-keycast-pos-val").textContent).toBe(translations.en.demo_kc_pos_bottom_left);
    expect(hud.className).toContain("bottom-3");
    expect(hud.className).toContain("left-3");

    for (let i = 0; i < 3; i++) {
      clickElement(el("demo-keycast-pos"));
    }
    expect(el("demo-keycast-pos-val").textContent).toBe(translations.en.demo_kc_pos_top_left);
    expect(hud.className).toContain("top-14");
    expect(hud.className).toContain("left-3");
    expect(hud.className).toContain("items-start");

    clickElement(el("demo-keycast-symbols"));
    expect(el("demo-keycast-symbols").getAttribute("aria-pressed")).toBe("true");
    expect(el("demo-keycast-symbols").classList.contains("bg-[var(--accent)]/15")).toBe(true);
    expect(hud.textContent).toContain("\u2303");
    expect(hud.textContent).toContain("\u21E7");
    expect(hud.textContent).toContain("\u2325");

    // Sync updates the localized corner label.
    env.state.lang = "es";
    env.api.syncThemeAndLang();
    expect(el("demo-keycast-pos-val").textContent).toBe(translations.es.demo_kc_pos_top_left);
  });
});

describe("demoController: undo, clear and fullscreen", () => {
  it("undoes one stroke per click and clears all drawing content", async () => {
    const env = await initDemo();
    pointerStroke([{ x: 10, y: 10 }, { x: 30, y: 30 }]);
    pointerStroke([{ x: 40, y: 40 }, { x: 70, y: 70 }]);
    expect(hudObjects()).toBe("2 · 4 pts");

    clickElement(el("demo-undo"));
    h.flushRaf();
    expect(hudObjects()).toBe("1 · 2 pts");
    expect(srText()).toBe(translations.en.sr_undo_done);

    // Rapid repeat undo is debounced: second item survives inside 180ms.
    clickElement(el("demo-undo"));
    expect(hudObjects()).toBe("1 · 2 pts");
    h.advance(200);
    clickElement(el("demo-undo"));
    h.flushRaf();
    expect(hudObjects()).toBe("0 · 0 pts");

    // Undo on an empty canvas is a harmless no-op.
    h.advance(200);
    clickElement(el("demo-undo"));
    expect(hudObjects()).toBe("0 · 0 pts");

    // Draw two strokes, then clear everything.
    pointerStroke([{ x: 10, y: 10 }, { x: 30, y: 30 }]);
    pointerStroke([{ x: 50, y: 50 }, { x: 80, y: 80 }]);
    expect(hudObjects()).toBe("2 · 4 pts");
    const clearsBefore = env.ctx.calls("clearRect").length;
    clickElement(el("demo-clear"));
    h.flushRaf();
    expect(hudObjects()).toBe("0 · 0 pts");
    expect(env.ctx.calls("clearRect").length).toBeGreaterThan(clearsBefore);
    expect(srText()).toBe(translations.en.sr_canvas_cleared);
    expect(latencyText()).toBe(translations.en.status_idle);
  });

  it("enters fallback fullscreen with dialog semantics, inert siblings and Escape exit", async () => {
    const env = await initDemo();
    page.demo.requestFullscreen = vi.fn().mockRejectedValue(new DOMException("denied", "NotAllowedError"));
    const useCases = el("use-cases");
    const header = el("site-header");
    const footer = el("site-footer");
    useCases.inert = true; // pre-existing inert state must be restored on exit

    const clearsBefore = env.ctx.calls("clearRect").length;
    clickElement(el("demo-fullscreen"));
    await Promise.resolve();
    await Promise.resolve();

    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("true");
    expect(el("demo-fullscreen").getAttribute("title")).toBe(translations.en.demo_fullscreen_exit_title);
    expect(el("demo-fullscreen-label").textContent).toBe(translations.en.demo_fullscreen_exit);
    expect(el("demo-fs-enter-icon").classList.contains("hidden")).toBe(true);
    expect(el("demo-fs-exit-icon").classList.contains("hidden")).toBe(false);
    expect(page.demo.classList.contains("demo-fs-fallback")).toBe(true);
    expect(document.body.classList.contains("demo-fs-lock")).toBe(true);
    expect(page.demo.getAttribute("role")).toBe("dialog");
    expect(page.demo.getAttribute("aria-modal")).toBe("true");
    expect(page.demo.getAttribute("aria-label")).toBe(translations.en.demo_fs_dialog_aria);
    expect(page.demo.hasAttribute("aria-labelledby")).toBe(false);
    expect(header.inert).toBe(true);
    expect(footer.inert).toBe(true);
    expect(useCases.inert).toBe(true);
    h.flushRaf();
    expect(srText()).toBe(translations.en.sr_fs_entered);
    expect(env.ctx.calls("clearRect").length).toBeGreaterThan(clearsBefore);

    // Escape exits the fallback fullscreen and restores the underlying page state.
    const escape = keyboardEvent("keydown", { key: "Escape" });
    window.dispatchEvent(escape);
    expect(escape.defaultPrevented).toBe(true);
    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("false");
    expect(el("demo-fullscreen-label").textContent).toBe(translations.en.demo_fullscreen);
    expect(el("demo-fullscreen").getAttribute("title")).toBe(translations.en.demo_fullscreen_title);
    expect(page.demo.classList.contains("demo-fs-fallback")).toBe(false);
    expect(document.body.classList.contains("demo-fs-lock")).toBe(false);
    expect(page.demo.getAttribute("role")).toBe("region");
    expect(page.demo.getAttribute("aria-labelledby")).toBe("demo-title");
    expect(page.demo.hasAttribute("aria-modal")).toBe(false);
    expect(page.demo.hasAttribute("aria-label")).toBe(false);
    expect(header.inert).toBe(false);
    expect(footer.inert).toBe(false);
    expect(useCases.inert).toBe(true);
    h.flushRaf();
    expect(srText()).toBe(translations.en.sr_fs_exited);
    expect(document.activeElement).toBe(el("demo-fullscreen"));

    // Synchronous requestFullscreen exception still keeps the fallback active.
    page.demo.requestFullscreen = () => {
      throw new Error("fullscreen unavailable");
    };
    h.advance(200);
    expect(() => clickElement(el("demo-fullscreen"))).not.toThrow();
    expect(page.demo.classList.contains("demo-fs-fallback")).toBe(true);
    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("true");
  });

  it("debounces fullscreen toggles and closes mobile menu before exiting fullscreen on Escape", async () => {
    const env = await initDemo();
    page.demo.requestFullscreen = vi.fn().mockResolvedValue(undefined);

    clickElement(el("demo-fullscreen"));
    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("true");
    // Immediate second click within cooldown is ignored.
    clickElement(el("demo-fullscreen"));
    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("true");

    // With mobile menu open, first Escape closes the menu and leaves fullscreen.
    env.state.mobileOpen = true;
    const first = keyboardEvent("keydown", { key: "Escape" });
    window.dispatchEvent(first);
    expect(first.defaultPrevented).toBe(true);
    expect(env.deps.closeMobileMenu).toHaveBeenCalledTimes(1);
    expect(env.state.mobileOpen).toBe(false);
    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("true");

    // Second Escape exits fullscreen.
    const second = keyboardEvent("keydown", { key: "Escape" });
    window.dispatchEvent(second);
    expect(second.defaultPrevented).toBe(true);
    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("false");

    // Escape with menu closed and not fullscreen is not consumed.
    const idleEscape = keyboardEvent("keydown", { key: "Escape" });
    window.dispatchEvent(idleEscape);
    expect(idleEscape.defaultPrevented).toBe(false);

    // Button click exits after cooldown.
    h.advance(200);
    clickElement(el("demo-fullscreen"));
    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("true");
    h.advance(200);
    clickElement(el("demo-fullscreen"));
    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("false");
  });

  it("follows native fullscreenchange events entering and exiting", async () => {
    await initDemo();
    let fsElement: Element | null = null;
    Object.defineProperty(document, "fullscreenElement", {
      configurable: true,
      get: () => fsElement,
    });
    const fullscreenBtn = el("demo-fullscreen");

    fsElement = page.demo;
    document.dispatchEvent(new Event("fullscreenchange"));
    h.flushRaf();
    expect(fullscreenBtn.getAttribute("aria-pressed")).toBe("true");
    expect(fullscreenBtn.getAttribute("title")).toBe(translations.en.demo_fullscreen_exit_title);
    expect(page.demo.classList.contains("demo-fs-fallback")).toBe(false);
    expect(document.body.classList.contains("demo-fs-lock")).toBe(false);
    expect(srText()).toBe("");

    fsElement = null;
    const clearsBefore = current.ctx.calls("clearRect").length;
    document.dispatchEvent(new Event("fullscreenchange"));
    h.flushRaf();
    expect(fullscreenBtn.getAttribute("aria-pressed")).toBe("false");
    expect(fullscreenBtn.getAttribute("title")).toBe(translations.en.demo_fullscreen_title);
    expect(srText()).toBe(translations.en.sr_fs_exited);
    expect(document.activeElement).toBe(fullscreenBtn);
    expect(current.ctx.calls("clearRect").length).toBeGreaterThan(clearsBefore);
  });

  it("traps Tab focus inside the fallback fullscreen dialog", async () => {
    await initDemo();
    page.demo.requestFullscreen = vi.fn().mockResolvedValue(undefined);
    clickElement(el("demo-fullscreen"));
    h.flushRaf();

    const focusables = Array.from(
      page.demo.querySelectorAll<HTMLElement>(
        'button:not([disabled]):not([tabindex="-1"]), input:not([disabled]):not(.hidden), [tabindex="0"]',
      ),
    ).filter((node) => node.offsetParent !== null);
    expect(focusables.length).toBeGreaterThan(1);
    const first = focusables[0];
    const last = focusables[focusables.length - 1];

    // Tab on last wraps to first.
    last.focus();
    const tabLast = keyboardEvent("keydown", { key: "Tab" });
    window.dispatchEvent(tabLast);
    expect(tabLast.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(first);

    // Shift+Tab on first wraps to last.
    first.focus();
    const shiftTabFirst = keyboardEvent("keydown", { key: "Tab", shiftKey: true });
    window.dispatchEvent(shiftTabFirst);
    expect(shiftTabFirst.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(last);

    // Focus outside the dialog (body) with Shift+Tab pulls it to the last focusable.
    (document.activeElement as HTMLElement | null)?.blur();
    expect(document.activeElement).toBe(document.body);
    const shiftTabOutside = keyboardEvent("keydown", { key: "Tab", shiftKey: true });
    window.dispatchEvent(shiftTabOutside);
    expect(shiftTabOutside.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(last);
  });
});

describe("demoController: keyboard and shortcuts", () => {
  it("draws with arrow keys and Space/Enter, clamps at canvas bounds and announces state", async () => {
    const env = await initDemo();
    const canvas = page.canvas;
    canvas.focus();

    // Move virtual pen to the top-left boundary; further movement clamps at 0.
    for (let i = 0; i < 100; i++) canvas.dispatchEvent(keyboardEvent("keydown", { key: "ArrowLeft" }));
    for (let i = 0; i < 100; i++) canvas.dispatchEvent(keyboardEvent("keydown", { key: "ArrowUp" }));

    const space = keyboardEvent("keydown", { key: " " });
    canvas.dispatchEvent(space);
    expect(space.defaultPrevented).toBe(true);
    h.flushRaf();
    expect(srText()).toBe(translations.en.sr_kb_pen_down);
    env.ctx.clearOps();

    // Move right while drawing; then lift with Enter.
    for (let i = 0; i < 3; i++) canvas.dispatchEvent(keyboardEvent("keydown", { key: "ArrowRight" }));
    const enter = keyboardEvent("keydown", { key: "Enter" });
    canvas.dispatchEvent(enter);
    expect(enter.defaultPrevented).toBe(true);
    h.flushRaf();
    expect(srText()).toBe(translations.en.sr_kb_pen_up);

    expect(hudObjects()).toBe("1 · 4 pts");
    const lineOps = env.ctx.calls().filter((op) => op.name === "lineTo" || op.name === "moveTo");
    expect(lineOps.length).toBeGreaterThan(0);
    for (const op of lineOps) {
      expect(op.args[0] as number).toBeGreaterThanOrEqual(0);
      expect(op.args[1] as number).toBeGreaterThanOrEqual(0);
    }
    expect(lineOps.some((op) => op.args[0] === 0 && op.args[1] === 0)).toBe(true);
    expect(lineOps.some((op) => op.args[0] === 36 && op.args[1] === 0)).toBe(true);
  });

  it("supports Shift+arrow large steps and cancels keyboard strokes on Escape or canvas blur", async () => {
    const env = await initDemo();
    const canvas = page.canvas;
    canvas.focus();

    // Shift+ArrowRight moves 48px from center (400,300) to (448,300).
    canvas.dispatchEvent(keyboardEvent("keydown", { key: "ArrowRight", shiftKey: true }));
    canvas.dispatchEvent(keyboardEvent("keydown", { key: " " }));
    canvas.dispatchEvent(keyboardEvent("keydown", { key: "Enter" }));
    expect(env.ctx.calls("arc").some((op) => op.args[0] === 448 && op.args[1] === 300)).toBe(true);

    // Escape cancels a held keyboard stroke without committing.
    h.advance(20);
    canvas.dispatchEvent(keyboardEvent("keydown", { key: " " }));
    canvas.dispatchEvent(keyboardEvent("keydown", { key: "ArrowRight" }));
    const escape = keyboardEvent("keydown", { key: "Escape" });
    canvas.dispatchEvent(escape);
    expect(escape.defaultPrevented).toBe(true);
    expect(hudObjects()).toBe("1 · 1 pts");

    // Canvas blur cancels a held keyboard stroke too.
    canvas.focus();
    canvas.dispatchEvent(keyboardEvent("keydown", { key: " " }));
    canvas.dispatchEvent(keyboardEvent("keydown", { key: "ArrowDown" }));
    canvas.blur();
    expect(hudObjects()).toBe("1 · 1 pts");

    // Modifier+arrow keys are ignored (invalid shortcut on canvas).
    canvas.focus();
    const ctrlArrow = keyboardEvent("keydown", { key: "ArrowRight", ctrlKey: true });
    canvas.dispatchEvent(ctrlArrow);
    expect(ctrlArrow.defaultPrevented).toBe(false);
  });

  it("supports keyboard text/step placement and announces placements", async () => {
    await initDemo();
    const canvas = page.canvas;
    selectTool("text");
    canvas.focus();
    canvas.dispatchEvent(keyboardEvent("keydown", { key: "ArrowRight" }));
    const space = keyboardEvent("keydown", { key: " " });
    canvas.dispatchEvent(space);
    expect(space.defaultPrevented).toBe(true);
    expect(page.textInput.classList.contains("hidden")).toBe(false);
    expect(document.activeElement).toBe(page.textInput);
    expect(page.textInput.style.left).toBe("412px");
    page.textInput.value = "Von";
    pressOnInput(page.textInput, "Enter");
    expect(hudObjects()).toBe("1 · 2 pts");
    expect(current.ctx.calls("fillText").some((op) => op.args[0] === "Von")).toBe(true);

    selectTool("step");
    canvas.focus();
    canvas.dispatchEvent(keyboardEvent("keydown", { key: "ArrowDown" }));
    canvas.dispatchEvent(keyboardEvent("keydown", { key: "Enter" }));
    h.flushRaf();
    expect(srText()).toBe(translations.en.sr_kb_placed);
    expect(current.ctx.calls("fillText").map((op) => op.args[0])).toContain("1");

    // Invalid key on canvas does not prevent default or alter content.
    const textsBefore = current.ctx.texts().length;
    const invalid = keyboardEvent("keydown", { key: "x" });
    canvas.dispatchEvent(invalid);
    expect(invalid.defaultPrevented).toBe(false);
    expect(current.ctx.texts().length).toBe(textsBefore);
  });

  it("handles width Chinese bracket shortcuts, AltGr and Ctrl/Cmd+Z inside the demo only", async () => {
    const env = await initDemo();
    const canvas = page.canvas;

    // Shortcuts are ignored when focus is outside #demo and not fullscreen.
    page.themeButtons[0].focus();
    for (const event of [
      keyboardEvent("keydown", { key: "]" }),
      keyboardEvent("keydown", { key: "[" }),
      keyboardEvent("keydown", { key: "f" }),
      keyboardEvent("keydown", { key: "z", ctrlKey: true }),
    ]) {
      window.dispatchEvent(event);
      expect(event.defaultPrevented).toBe(false);
    }
    expect(el("demo-width-val").textContent).toBe("4 px");
    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("false");

    // Draw a stroke then test valid and invalid undo variants from inside demo.
    pointerStroke([{ x: 10, y: 10 }, { x: 40, y: 40 }]);
    expect(hudObjects()).toBe("1 · 2 pts");
    canvas.focus();

    const ctrlShiftZ = keyboardEvent("keydown", { key: "z", ctrlKey: true, shiftKey: true });
    window.dispatchEvent(ctrlShiftZ);
    expect(ctrlShiftZ.defaultPrevented).toBe(false);
    expect(hudObjects()).toBe("1 · 2 pts");

    const plainZ = keyboardEvent("keydown", { key: "z" });
    window.dispatchEvent(plainZ);
    expect(plainZ.defaultPrevented).toBe(false);
    expect(hudObjects()).toBe("1 · 2 pts");

    const ctrlZ = keyboardEvent("keydown", { key: "z", ctrlKey: true });
    window.dispatchEvent(ctrlZ);
    expect(ctrlZ.defaultPrevented).toBe(true);
    expect(hudObjects()).toBe("0 · 0 pts");

    // Meta+Z also undoes, and a fresh stroke lets us verify it.
    pointerStroke([{ x: 10, y: 10 }, { x: 50, y: 50 }]);
    canvas.focus();
    const metaZ = keyboardEvent("keydown", { key: "z", metaKey: true });
    window.dispatchEvent(metaZ);
    expect(metaZ.defaultPrevented).toBe(true);
    expect(hudObjects()).toBe("0 · 0 pts");

    // Width shortcuts: ] / [ adjust within 1..28.
    const right = keyboardEvent("keydown", { key: "]" });
    window.dispatchEvent(right);
    expect(right.defaultPrevented).toBe(true);
    expect(el("demo-width-val").textContent).toBe("5 px");
    const down = keyboardEvent("keydown", { key: "[" });
    window.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
    expect(el("demo-width-val").textContent).toBe("4 px");

    // Modifier combinations are invalid shortcuts, except AltGr on [ / ].
    for (const event of [
      keyboardEvent("keydown", { key: "[", altKey: true }),
      keyboardEvent("keydown", { key: "]", ctrlKey: true }),
      keyboardEvent("keydown", { key: "]", metaKey: true }),
      keyboardEvent("keydown", { key: "f", shiftKey: true }),
      keyboardEvent("keydown", { key: "f", ctrlKey: true }),
      keyboardEvent("keydown", { key: "z", ctrlKey: true, shiftKey: true }),
    ]) {
      window.dispatchEvent(event);
      expect(event.defaultPrevented).toBe(false);
    }
    expect(el("demo-width-val").textContent).toBe("4 px");
    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("false");

    // AltGr (Ctrl+Alt+AltGraph) is treated as clean text input, so [ / ] work.
    const altGrOpen = keyboardEvent("keydown", {
      key: "[",
      ctrlKey: true,
      altKey: true,
      modifierState: (m) => m === "AltGraph",
    });
    window.dispatchEvent(altGrOpen);
    expect(altGrOpen.defaultPrevented).toBe(true);
    expect(el("demo-width-val").textContent).toBe("3 px");

    // Focus inside select/textarea/input suppresses single-key shortcuts.
    el<HTMLSelectElement>("demo-font").focus();
    const selectRight = keyboardEvent("keydown", { key: "]" });
    window.dispatchEvent(selectRight);
    expect(selectRight.defaultPrevented).toBe(false);
    expect(el("demo-width-val").textContent).toBe("3 px");
  });

  it("does not intercept Ctrl+Z while typing in the text input", async () => {
    await initDemo();
    pointerStroke([{ x: 10, y: 10 }, { x: 40, y: 40 }]);
    expect(hudObjects()).toBe("1 · 2 pts");
    selectTool("text");
    dispatchPointerOnCanvas("pointerdown", 100, 100);
    page.textInput.value = "typing";
    expect(document.activeElement).toBe(page.textInput);

    const ctrlZ = keyboardEvent("keydown", { key: "z", ctrlKey: true });
    window.dispatchEvent(ctrlZ);
    expect(ctrlZ.defaultPrevented).toBe(false);
    expect(hudObjects()).toBe("1 · 2 pts");
    pressOnInput(page.textInput, "Escape");
    expect(hudObjects()).toBe("1 · 2 pts");
  });

  it("toggles fullscreen with the f key only when clean modifiers and focus in demo", async () => {
    await initDemo();
    page.demo.requestFullscreen = vi.fn().mockResolvedValue(undefined);
    el("demo-board").focus();

    const f = keyboardEvent("keydown", { key: "f" });
    window.dispatchEvent(f);
    expect(f.defaultPrevented).toBe(true);
    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("true");
    expect(page.demo.getAttribute("role")).toBe("dialog");

    const escape = keyboardEvent("keydown", { key: "Escape" });
    window.dispatchEvent(escape);
    expect(el("demo-fullscreen").getAttribute("aria-pressed")).toBe("false");
  });

  it("coalesces resize events into one rAF and performs fitCanvas once", async () => {
    const env = await initDemo();
    h.flushRaf();
    const clearsBefore = env.ctx.calls("clearRect").length;
    for (let i = 0; i < 10; i++) {
      window.dispatchEvent(new Event("resize"));
    }
    expect(h.pendingRafCount()).toBe(1);
    h.flushRaf();
    expect(h.pendingRafCount()).toBe(0);
    expect(env.ctx.calls("clearRect").length).toBe(clearsBefore + 1);

    window.dispatchEvent(new Event("resize"));
    expect(h.pendingRafCount()).toBe(1);
    h.flushRaf();
    expect(h.pendingRafCount()).toBe(0);
  });

  it("handles repeated events without listener growth or duplicate handlers", async () => {
    const env = await initDemo();
    const baselineListeners = h.globalListenerCount();
    const baselineEls = env.ctx.calls("clearRect").length;

    // Many repeated strokes each produce exactly one item.
    for (let i = 0; i < 15; i++) {
      pointerStroke([{ x: 10 + i, y: 10 }, { x: 30 + i, y: 25 }]);
    }
    expect(hudObjects()).toBe("15 · 30 pts");

    // A single Ctrl+Z removes exactly one item (not one per repeated event).
    page.canvas.focus();
    window.dispatchEvent(keyboardEvent("keydown", { key: "z", ctrlKey: true }));
    expect(hudObjects()).toBe("14 · 28 pts");

    // Repeated clicks/toggles and key events never add global listeners.
    for (let i = 0; i < 5; i++) {
      selectTool(i % 2 === 0 ? "pen" : "highlighter");
      clickElement(el("demo-width-inc"));
      window.dispatchEvent(keyboardEvent("keydown", { key: "]" }));
      window.dispatchEvent(new Event("resize"));
      h.flushRaf();
    }
    // Each iteration increments once via the button and once via "]".
    expect(el("demo-width-val").textContent).toBe("14 px");
    expect(h.globalListenerCount()).toBe(baselineListeners);
    expect(h.trackedGlobalListeners().map((l) => `${l.target}:${l.type}`).sort()).toEqual([
      "document:fullscreenchange",
      "window:keydown",
      "window:resize",
    ]);
    expect(env.ctx.calls("clearRect").length).toBeGreaterThan(baselineEls);
  });
});
