import { describe, expect, it, vi } from "vitest";
import { translations } from "../src/data/i18n";
import { DEMO_FONTS, type ToolId } from "../src/data/demo";
import type { CanvasEngine as CanvasEngineType, Point } from "../src/scripts/canvasEngine";
import type { RecordingContext } from "./helpers/canvas";
import {
  DEFAULT_CANVAS_RECT,
  installRect,
  mountPage,
  type MountedPage,
  type RectInit,
} from "./helpers/fixture";
import { useHarness } from "./helpers/env";

const h = useHarness();

interface EngineEnv {
  engine: CanvasEngineType;
  page: MountedPage;
  ctx: RecordingContext;
  hooks: {
    getLang: () => "en" | "es";
    getResolvedTheme: () => "light" | "dark";
    onStatusActive: ReturnType<typeof vi.fn>;
    onStatusIdle: ReturnType<typeof vi.fn>;
    onObjectsChanged: ReturnType<typeof vi.fn>;
  };
  state: { lang: "en" | "es"; theme: "light" | "dark" };
}

interface MakeEngineOptions {
  rect?: RectInit;
  noTextInput?: boolean;
  reducedMotion?: boolean;
  theme?: "light" | "dark";
  lang?: "en" | "es";
}

function pt(x: number, y: number, p = 0.6): Point {
  return { x, y, p };
}

async function makeEngine(options: MakeEngineOptions = {}): Promise<EngineEnv> {
  if (options.reducedMotion) h.setReducedMotion(true);
  const page = mountPage(
    options.rect ? { canvasRect: options.rect, stageRect: options.rect } : {},
  );
  const state = { lang: options.lang ?? "en", theme: options.theme ?? "light" } as {
    lang: "en" | "es";
    theme: "light" | "dark";
  };
  const hooks = {
    getLang: () => state.lang,
    getResolvedTheme: () => state.theme,
    onStatusActive: vi.fn(),
    onStatusIdle: vi.fn(),
    onObjectsChanged: vi.fn(),
  };
  const mod = await import("../src/scripts/canvasEngine");
  const engine = new mod.CanvasEngine(
    page.canvas,
    options.noTextInput ? null : page.textInput,
    hooks,
  );
  return { engine, page, ctx: page.ctx, hooks, state };
}

function drawStroke(
  env: EngineEnv,
  tool: ToolId,
  points: Point[],
  pointerType = "pen",
): void {
  env.engine.activeTool = tool;
  const first = points[0];
  env.engine.startStroke(first, pointerType);
  for (let i = 1; i < points.length - 1; i++) {
    env.engine.moveStroke(points[i], pointerType);
  }
  env.engine.finishStroke(points[points.length - 1], pointerType);
}

function penStroke(x1: number, y1: number, x2: number, y2: number): Point[] {
  return [pt(x1, y1), pt(x2, y2)];
}


describe("canvasEngine: lifecycle, fitCanvas and rendering", () => {
  it("rejects construction when a 2D context is unavailable", async () => {
    const canvas = document.createElement("canvas");
    Object.defineProperty(canvas, "getContext", { configurable: true, value: () => null });
    const { CanvasEngine } = await import("../src/scripts/canvasEngine");
    expect(
      () =>
        new CanvasEngine(canvas, null, {
          getLang: () => "en",
          getResolvedTheme: () => "light",
          onStatusActive: vi.fn(),
          onStatusIdle: vi.fn(),
          onObjectsChanged: vi.fn(),
        }),
    ).toThrow("2D canvas context unavailable");
  });

  it("fits the canvas to the rect and devicePixelRatio and renders", async () => {
    const rect: RectInit = { left: 0, top: 0, width: 800, height: 600 };
    const env = await makeEngine({ rect });
    vi.spyOn(window, "devicePixelRatio", "get").mockReturnValue(2);

    env.ctx.clearOps();
    env.engine.fitCanvas();

    expect(env.page.canvas.width).toBe(1600);
    expect(env.page.canvas.height).toBe(1200);
    expect(env.ctx.calls("setTransform").at(-1)!.args).toEqual([2, 0, 0, 2, 0, 0]);
    expect(env.ctx.calls("clearRect").at(-1)!.args).toEqual([0, 0, 800, 600]);
  });

  it("rescales items, strokes, ripples and open text input when the canvas resizes", async () => {
    const rect: RectInit = { left: 0, top: 0, width: 800, height: 600 };
    const env = await makeEngine({ rect });
    env.engine.fitCanvas();
    env.engine.items = [
      { kind: "pen", color: "#f00", width: 4, pts: [pt(100, 50), pt(200, 100)] },
      { kind: "rect", color: "#0f0", width: 4, x1: 40, y1: 80, x2: 120, y2: 160 },
      { kind: "step", color: "#00f", width: 4, x: 300, y: 200, num: 1 },
    ];
    env.engine.laserStrokes = [{ pts: [pt(20, 40)], createdAt: h.now() }];
    env.engine.clickRipples = [{ x: 30, y: 60, color: "#fff", createdAt: h.now() }];
    env.engine.currentStrokePts = [pt(10, 20)];
    env.engine.startPos = pt(10, 20);
    env.engine.currentPos = pt(10, 20);
    env.engine.openTextInputAt(100, 100);
    env.page.textInput.value = "note";

    installRect(env.page.canvas, { left: 0, top: 0, width: 400, height: 300 });
    env.engine.fitCanvas();

    expect(env.page.canvas.width).toBe(400);
    expect(env.page.canvas.height).toBe(300);
    const pen = env.engine.items[0];
    expect(pen.kind === "pen" && pen.pts).toEqual([pt(50, 25), pt(100, 50)]);
    const rectItem = env.engine.items[1];
    expect(rectItem.kind === "rect" && [rectItem.x1, rectItem.y1, rectItem.x2, rectItem.y2]).toEqual([20, 40, 60, 80]);
    const step = env.engine.items[2];
    expect(step.kind === "step" && [step.x, step.y]).toEqual([150, 100]);
    expect(env.engine.laserStrokes[0].pts).toEqual([pt(10, 20)]);
    expect(env.engine.clickRipples[0]).toMatchObject({ x: 15, y: 30 });
    expect(env.engine.currentStrokePts).toEqual([pt(5, 10)]);
    expect(env.engine.startPos).toMatchObject({ x: 5, y: 10 });
    expect(env.engine.currentPos).toMatchObject({ x: 5, y: 10 });
    expect(env.page.textInput.style.left).toBe("50px");
    expect(env.page.textInput.style.top).toBe("44px");
    env.engine.commitPendingText();
    const textItem = env.engine.items.at(-1)!;
    expect(textItem.kind === "text" && [textItem.x, textItem.y]).toEqual([50, 56]);

    // Same-size fit must not rescale again.
    env.ctx.clearOps();
    env.engine.fitCanvas();
    expect(env.engine.items[0].kind === "pen" && env.engine.items[0].pts[0]).toEqual(pt(50, 25));
    expect(env.ctx.calls("clearRect").length).toBe(1);
  });

  it("keeps a 1x1 backing store and leaves coordinates untouched for zero-sized rects", async () => {
    const rect: RectInit = { left: 0, top: 0, width: 800, height: 600 };
    const env = await makeEngine({ rect });
    env.engine.fitCanvas();
    env.engine.items.push({ kind: "pen", color: "#f00", width: 4, pts: [pt(100, 50)] });

    installRect(env.page.canvas, { left: 0, top: 0, width: 0, height: 0 });
    env.ctx.clearOps();
    expect(() => env.engine.fitCanvas()).not.toThrow();

    expect(env.page.canvas.width).toBe(1);
    expect(env.page.canvas.height).toBe(1);
    expect(env.engine.items[0].kind === "pen" && env.engine.items[0].pts[0]).toEqual(pt(100, 50));
    expect(Number.isFinite(env.engine.items[0].kind === "pen" ? env.engine.items[0].pts[0].x : NaN)).toBe(true);
  });

  it("draws every item kind, transient effects, timer HUD and dirty-tile overlay", async () => {
    const env = await makeEngine({ rect: { left: 0, top: 0, width: 800, height: 600 } });
    const engine = env.engine;
    engine.items = [
      { kind: "pen", color: "#4F7CFF", rainbow: true, width: 4, pts: [pt(10, 10), pt(60, 30)] },
      { kind: "highlighter", color: "#FFB020", width: 8, pts: [pt(10, 50), pt(80, 50)] },
      { kind: "arrow", color: "#FF5C5C", width: 4, x1: 100, y1: 100, x2: 160, y2: 140 },
      { kind: "rect", color: "#22C55E", width: 4, x1: 200, y1: 200, x2: 260, y2: 250, filled: true },
      { kind: "redact", width: 8, x1: 300, y1: 300, x2: 340, y2: 330 },
      {
        kind: "text",
        color: "#111111",
        x: 400,
        y: 400,
        text: "Hello",
        fontFamily: DEMO_FONTS[0].stack,
        bold: true,
        backgroundPill: true,
      },
      { kind: "step", color: "#111111", width: 8, x: 500, y: 500, num: 3 },
    ];
    engine.laserStrokes = [{ pts: [pt(20, 20), pt(40, 40)], createdAt: 900 }];
    engine.clickRipples = [{ x: 70, y: 80, color: "#FF5C5C", createdAt: 900 }];
    engine.activeDirtyTiles = [{ tx: 0, ty: 0 }];
    engine.showDirtyTiles = true;
    engine.timerActive = true;
    engine.timerRemainingSecs = 899;
    env.ctx.clearOps();

    engine.renderAll(1000);

    // Rainbow pen segments use hsl colors; highlighter draws translucent stroke.
    const strokes = env.ctx.calls("stroke");
    expect(strokes.some((op) => op.state.strokeStyle.startsWith("hsl("))).toBe(true);
    expect(strokes.some((op) => op.state.globalAlpha === 0.35 && op.state.strokeStyle === "#FFB020")).toBe(true);
    // Filled rectangle uses translucent fillRect; redact mosaic clips and fills cells.
    expect(env.ctx.calls("fillRect").some((op) => op.state.globalAlpha === 0.16 && op.state.fillStyle === "#22C55E")).toBe(true);
    expect(env.ctx.calls("clip").length).toBe(1);
    expect(env.ctx.calls("fillRect").some((op) => op.state.fillStyle === "#0f172a")).toBe(true);
    // Text pill rounds a pill and draws the label; step badge draws its number.
    expect(env.ctx.calls("roundRect").length).toBeGreaterThanOrEqual(2);
    expect(env.ctx.calls("fillText").map((op) => op.args[0])).toEqual(
      expect.arrayContaining(["Hello", "3"]),
    );
    // Timer HUD is localized and uses remaining seconds.
    expect(env.ctx.texts()).toContain(`${translations.en.timer_hud_prefix} 14:59`);
    // Laser/ripple transient effects render while within TTL.
    expect(strokes.some((op) => op.state.strokeStyle === "#FF2D55")).toBe(true);
    expect(env.ctx.calls("arc").some((op) => op.args[0] === 70 && op.args[1] === 80)).toBe(true);
    // Dirty tile overlay draws grid label and fill.
    expect(env.ctx.texts().some((t) => t.includes(translations.en.tile_overlay_label) && t.includes("(0,0)"))).toBe(true);

    env.state.lang = "es";
    engine.timerRemainingSecs = 61;
    env.ctx.clearOps();
    engine.renderAll(1000);
    expect(env.ctx.texts()).toContain(`${translations.es.timer_hud_prefix} 01:01`);
  });

  it("respects reduced motion and resolves light canvas surfaces per board mode/theme", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    expect(engine.isLightCanvasSurface()).toBe(false);
    engine.boardMode = "whiteboard";
    expect(engine.isLightCanvasSurface()).toBe(true);
    engine.boardMode = "blackboard";
    expect(engine.isLightCanvasSurface()).toBe(false);
    engine.boardMode = "dotgrid";
    env.state.theme = "light";
    expect(engine.isLightCanvasSurface()).toBe(true);
    env.state.theme = "dark";
    expect(engine.isLightCanvasSurface()).toBe(false);

    // Step badge uses the light canvas stroke on whiteboard.
    engine.boardMode = "whiteboard";
    engine.items = [{ kind: "step", color: "#111111", width: 4, x: 100, y: 100, num: 1 }];
    env.ctx.clearOps();
    engine.renderAll();
    expect(env.ctx.calls("stroke").some((op) => op.state.strokeStyle === "#f8fafc")).toBe(true);
    engine.boardMode = "code";
    env.ctx.clearOps();
    engine.renderAll();
    expect(env.ctx.calls("stroke").some((op) => op.state.strokeStyle === "#090d16")).toBe(true);
  });
});

describe("canvasEngine: stroke tools and input contracts", () => {
  it("records a pen stroke with active color/width/pressure and emits status hooks", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    engine.activeColor = "#FF5C5C";
    engine.activeStrokeWidth = 6;

    engine.startStroke(pt(10, 20, 0.5), "pen");
    expect(engine.drawing).toBe(true);
    expect(engine.currentStrokePts).toEqual([pt(10, 20, 0.5)]);
    expect(engine.activeDirtyTiles.length).toBeGreaterThan(0);
    const arc = env.ctx.calls("arc").at(-1)!;
    expect(arc.args.slice(0, 3)).toEqual([10, 20, 2.7]);

    engine.moveStroke(pt(30, 20, 0.5), "pen");
    expect(engine.currentStrokePts).toHaveLength(2);
    const stroke = env.ctx.calls("stroke").at(-1)!;
    expect(stroke.state.strokeStyle).toBe("#FF5C5C");
    expect(stroke.state.lineWidth).toBeCloseTo(5.4);
    expect(env.ctx.calls("moveTo").at(-1)!.args).toEqual([10, 20]);
    expect(env.ctx.calls("lineTo").at(-1)!.args).toEqual([30, 20]);
    expect(env.hooks.onStatusActive).toHaveBeenLastCalledWith(expect.any(Number), "pen");

    engine.finishStroke(pt(30, 20, 0.5), "pen");
    expect(engine.drawing).toBe(false);
    expect(engine.currentStrokePts).toEqual([]);
    expect(engine.items).toHaveLength(1);
    expect(engine.items[0]).toMatchObject({
      kind: "pen",
      color: "#FF5C5C",
      width: 6,
      rainbow: false,
      pts: [pt(10, 20, 0.5), pt(30, 20, 0.5)],
    });
    expect(engine.items[0].kind === "pen" && engine.items[0].pts).not.toBe(engine.currentStrokePts);
    expect(engine.getObjectStats()).toEqual({ objCount: 1, pts: 2 });
    expect(env.hooks.onStatusActive).toHaveBeenLastCalledWith(expect.any(Number), "pen");

    // Repeated finish without a new stroke is a no-op.
    const activeCalls = env.hooks.onStatusActive.mock.calls.length;
    const clearCalls = env.ctx.calls("clearRect").length;
    engine.finishStroke(pt(99, 99), "pen");
    expect(engine.items).toHaveLength(1);
    expect(env.hooks.onStatusActive.mock.calls.length).toBe(activeCalls);
    expect(env.ctx.calls("clearRect").length).toBe(clearCalls);
  });

  it("records highlighter strokes with translucent drawing width", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    engine.activeTool = "highlighter";
    engine.activeColor = "#FFB020";
    engine.activeStrokeWidth = 8;
    engine.startStroke(pt(10, 50), "touch");
    engine.moveStroke(pt(80, 50), "touch");
    engine.finishStroke(pt(80, 50), "touch");

    expect(engine.items).toHaveLength(1);
    expect(engine.items[0]).toMatchObject({ kind: "highlighter", color: "#FFB020", width: 8 });
    const ops = env.ctx.ops.filter((op) => op.name === "stroke" && op.state.globalAlpha === 0.35);
    expect(ops.length).toBeGreaterThan(0);
    expect(ops.at(-1)!.state.lineWidth).toBe(20);
    expect(env.hooks.onStatusActive).toHaveBeenLastCalledWith(expect.any(Number), "touch");
  });

  it("tracks rainbow pen mode and shape fill flag", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    engine.rainbowMode = true;
    engine.activeColor = "#4F7CFF";
    engine.activeTool = "pen";
    engine.startStroke(pt(0, 0), "pen");
    engine.moveStroke(pt(10, 10), "pen");
    engine.finishStroke(pt(10, 10), "pen");
    expect(engine.items[0]).toMatchObject({ kind: "pen", rainbow: true });
    expect(env.ctx.calls("stroke").some((op) => op.state.strokeStyle.startsWith("hsl("))).toBe(true);

    engine.shapeFilled = true;
    drawStroke(env, "rect", [pt(100, 100), pt(140, 150)]);
    expect(engine.items.at(-1)).toMatchObject({ kind: "rect", filled: true, x1: 100, y1: 100, x2: 140, y2: 150 });
  });

  it("rejects click-sized arrows, rectangles and redactions while accepting valid drags", async () => {
    const env = await makeEngine();
    const engine = env.engine;

    drawStroke(env, "arrow", [pt(10, 10), pt(12, 10)]);
    expect(engine.items).toHaveLength(0);

    drawStroke(env, "rect", [pt(10, 10), pt(13, 30)]);
    drawStroke(env, "rect", [pt(10, 10), pt(30, 13)]);
    expect(engine.items).toHaveLength(0);

    drawStroke(env, "redact", [pt(10, 10), pt(12, 40)]);
    expect(engine.items).toHaveLength(0);

    drawStroke(env, "arrow", [pt(10, 10), pt(20, 14)]);
    drawStroke(env, "rect", [pt(50, 50), pt(70, 70)]);
    drawStroke(env, "redact", [pt(100, 100), pt(130, 140)]);
    expect(engine.items.map((item) => item.kind)).toEqual(["arrow", "rect", "redact"]);
    expect(engine.items[0]).toMatchObject({ kind: "arrow", x1: 10, y1: 10, x2: 20, y2: 14, width: 4 });
    expect(engine.items[1]).toMatchObject({ kind: "rect", x1: 50, y1: 50, x2: 70, y2: 70, filled: false });
    expect(engine.items[2]).toMatchObject({ kind: "redact", x1: 100, y1: 100, x2: 130, y2: 140 });
    // Shape finishes leave currentStrokePts holding the start sample; clear it to
    // assert the persisted-items accounting contract independently.
    engine.currentStrokePts = [];
    expect(engine.getObjectStats()).toEqual({ objCount: 3, pts: 6 });

    // Repeated finish does not duplicate the shape.
    engine.finishStroke(pt(20, 14), "pen");
    expect(engine.items).toHaveLength(3);
  });

  it("erases hit items, leaves misses untouched and returns to idle", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    engine.items = [
      { kind: "pen", color: "#f00", width: 4, pts: [pt(50, 50), pt(150, 50)] },
      { kind: "rect", color: "#0f0", width: 4, x1: 200, y1: 200, x2: 260, y2: 260 },
      { kind: "text", color: "#00f", x: 400, y: 100, text: "Hi", fontFamily: DEMO_FONTS[0].stack, bold: false, backgroundPill: false },
    ];
    engine.activeTool = "eraser";

    engine.startStroke(pt(100, 50), "mouse");
    expect(engine.drawing).toBe(true);
    expect(engine.items.map((item) => item.kind)).toEqual(["rect", "text"]);
    expect(env.hooks.onStatusActive).toHaveBeenLastCalledWith(expect.any(Number), "mouse");
    engine.moveStroke(pt(200, 200), "mouse");
    expect(engine.items.map((item) => item.kind)).toEqual(["text"]);
    expect(engine.items).toHaveLength(1);

    engine.finishStroke(pt(200, 200), "mouse");
    expect(engine.drawing).toBe(false);
    expect(engine.items).toHaveLength(1);
    expect(env.hooks.onStatusIdle).toHaveBeenCalledTimes(1);

    // Negative: erasing an empty region does not remove anything or render.
    engine.items.push({ kind: "step", color: "#111", width: 4, x: 700, y: 500, num: 1 });
    env.ctx.clearOps();
    engine.startStroke(pt(10, 10), "mouse");
    expect(engine.items).toHaveLength(2);
    expect(env.ctx.calls("clearRect")).toHaveLength(0);
    engine.finishStroke(pt(10, 10), "mouse");
    expect(engine.items).toHaveLength(2);
    expect(env.hooks.onStatusIdle).toHaveBeenCalledTimes(2);

    // Text hit box erasure.
    engine.startStroke(pt(410, 100), "mouse");
    expect(engine.items.map((item) => item.kind)).toEqual(["step"]);
  });

  it("animates laser strokes and expires them after the TTL", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    engine.activeTool = "laser";
    engine.startStroke(pt(10, 10), "touch");
    expect(engine.drawing).toBe(true);
    expect(engine.laserStrokes).toHaveLength(1);
    expect(engine.laserStrokes[0].pts).toEqual([pt(10, 10)]);
    expect(h.pendingRafCount()).toBe(1);

    engine.moveStroke(pt(40, 40), "touch");
    expect(engine.laserStrokes[0].pts).toHaveLength(2);
    expect(h.pendingRafCount()).toBe(1);
    expect(env.hooks.onStatusActive).toHaveBeenLastCalledWith(expect.any(Number), "touch");

    engine.finishStroke(pt(40, 40), "touch");
    expect(engine.drawing).toBe(false);
    expect(engine.laserStrokes).toHaveLength(1);
    expect(h.pendingRafCount()).toBe(1);

    const createdAt = engine.laserStrokes[0].createdAt;
    const activeCalls = env.hooks.onStatusIdle.mock.calls.length;
    // Still alive just before TTL: schedules another frame and stays active.
    h.flushRaf(createdAt + 1199);
    expect(engine.laserStrokes).toHaveLength(1);
    expect(h.pendingRafCount()).toBe(1);
    expect(env.hooks.onStatusIdle.mock.calls.length).toBe(activeCalls);

    // Past TTL: laser disappears, no more frames, idle hook fires.
    h.flushRaf(createdAt + 1201);
    expect(engine.laserStrokes).toHaveLength(0);
    expect(h.pendingRafCount()).toBe(0);
    expect(env.hooks.onStatusIdle).toHaveBeenCalledTimes(activeCalls + 1);
  });

  it("renders laser immediately and cleans up on finish under prefers-reduced-motion", async () => {
    const env = await makeEngine({ reducedMotion: true });
    const engine = env.engine;
    engine.activeTool = "laser";
    const clearsBefore = env.ctx.calls("clearRect").length;
    engine.startStroke(pt(10, 10), "pen");
    expect(h.pendingRafCount()).toBe(0);
    expect(env.ctx.calls("clearRect").length).toBe(clearsBefore + 1);
    engine.moveStroke(pt(30, 30), "pen");
    expect(h.pendingRafCount()).toBe(0);
    engine.finishStroke(pt(30, 30), "pen");
    expect(engine.laserStrokes).toHaveLength(0);
    expect(h.pendingRafCount()).toBe(0);
    expect(env.hooks.onStatusIdle).toHaveBeenCalled();
  });

  it("cancels an in-progress stroke or laser without committing items", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    // Negative: cancel with no active stroke is a no-op.
    env.ctx.clearOps();
    engine.cancelStroke();
    expect(env.hooks.onStatusIdle).not.toHaveBeenCalled();
    expect(env.ctx.calls("clearRect")).toHaveLength(0);

    engine.activeTool = "pen";
    engine.startStroke(pt(10, 10), "pen");
    engine.moveStroke(pt(20, 20), "pen");
    engine.cancelStroke();
    expect(engine.drawing).toBe(false);
    expect(engine.currentStrokePts).toEqual([]);
    expect(engine.items).toHaveLength(0);
    expect(env.hooks.onStatusIdle).toHaveBeenCalledTimes(1);

    engine.activeTool = "laser";
    engine.startStroke(pt(10, 10), "touch");
    expect(engine.laserStrokes).toHaveLength(1);
    engine.cancelStroke();
    expect(engine.drawing).toBe(false);
    expect(engine.laserStrokes).toHaveLength(0);
    expect(h.pendingRafCount()).toBeLessThanOrEqual(1);
    expect(env.hooks.onStatusIdle).toHaveBeenCalledTimes(2);
    // Flushing the single coalesced frame clears the loop without leaking it.
    h.flushRaf();
    expect(h.pendingRafCount()).toBe(0);
  });

  it("emits click ripples only when enabled and coalesces animation frames", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    engine.emitClickRipple(pt(10, 10));
    expect(engine.clickRipples).toHaveLength(0);
    expect(h.pendingRafCount()).toBe(0);
    expect(engine.hasTransientEffects()).toBe(false);

    engine.ripplesEnabled = true;
    engine.emitClickRipple(pt(10, 10));
    engine.emitClickRipple(pt(20, 20));
    expect(engine.clickRipples).toHaveLength(2);
    expect(engine.hasTransientEffects()).toBe(true);
    expect(h.pendingRafCount()).toBe(1);

    const createdAt = engine.clickRipples[0].createdAt;
    h.flushRaf(createdAt + 381);
    expect(engine.clickRipples).toHaveLength(0);
    expect(h.pendingRafCount()).toBe(0);
    expect(engine.hasTransientEffects()).toBe(false);
    expect(env.hooks.onStatusIdle).toHaveBeenCalledTimes(1);
  });
});

describe("canvasEngine: text editing state machine", () => {
  it("clamps the text input inside the canvas and focuses it", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    const input = env.page.textInput;

    engine.openTextInputAt(-100, -100);
    expect(input.classList.contains("hidden")).toBe(false);
    expect(input.style.left).toBe("8px");
    expect(input.style.top).toBe("8px");
    expect(document.activeElement).toBe(input);

    engine.openTextInputAt(2000, 2000);
    expect(input.style.left).toBe(`${DEFAULT_CANVAS_RECT.width - 170}px`);
    expect(input.style.top).toBe(`${DEFAULT_CANVAS_RECT.height - 34}px`);

    engine.openTextInputAt(100, 100);
    expect(input.style.left).toBe("100px");
    expect(input.style.top).toBe("88px");
  });

  it("commits trimmed text with active styling, ignores whitespace and cancels cleanly", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    const input = env.page.textInput;

    engine.openTextInputAt(100, 100);
    input.value = "   ";
    engine.commitPendingText();
    expect(engine.items).toHaveLength(0);
    expect(env.hooks.onObjectsChanged).not.toHaveBeenCalled();
    expect(input.value).toBe("");
    expect(input.classList.contains("hidden")).toBe(true);

    engine.activeColor = "#FF5C5C";
    engine.activeStrokeWidth = 8;
    engine.setTextFont("serif");
    engine.setTextBold(true);
    engine.setTextBackdrop(true);
    engine.openTextInputAt(120, 80);
    input.value = "  Hola mundo  ";
    engine.commitPendingText();

    expect(engine.items).toHaveLength(1);
    expect(engine.items[0]).toMatchObject({
      kind: "text",
      color: "#FF5C5C",
      x: 120,
      y: 80,
      text: "Hola mundo",
      fontFamily: DEMO_FONTS.find((f) => f.id === "serif")!.stack,
      bold: true,
      backgroundPill: true,
    });
    expect(env.hooks.onObjectsChanged).toHaveBeenCalledTimes(1);
    expect(engine.activeDirtyTiles.length).toBeGreaterThan(0);
    expect(input.value).toBe("");
    expect(input.classList.contains("hidden")).toBe(true);
    expect(input.style.backgroundColor).toBe("");

    // Repeated commit with no pending text does not duplicate or notify.
    engine.commitPendingText();
    expect(engine.items).toHaveLength(1);
    expect(env.hooks.onObjectsChanged).toHaveBeenCalledTimes(1);

    // Cancel discards typed content and hides the input.
    engine.openTextInputAt(200, 200);
    input.value = "discard me";
    engine.cancelPendingText();
    expect(engine.items).toHaveLength(1);
    expect(input.value).toBe("");
    expect(input.classList.contains("hidden")).toBe(true);
    expect(engine.getObjectStats()).toEqual({ objCount: 1, pts: 2 });
  });

  it("commits the previous text when opening a new editor and treats markup as plain text", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    const input = env.page.textInput;

    engine.openTextInputAt(100, 100);
    input.value = "first";
    engine.openTextInputAt(200, 200);
    expect(engine.items).toHaveLength(1);
    expect(engine.items[0]).toMatchObject({ kind: "text", text: "first", x: 100, y: 100 });
    expect(input.classList.contains("hidden")).toBe(false);
    expect(input.value).toBe("");

    const payload = '<img src=x onerror="alert(1)"> & <script>alert(1)</script>';
    input.value = payload;
    engine.commitPendingText();
    const item = engine.items.at(-1)!;
    expect(item).toMatchObject({ kind: "text", text: payload });
    env.ctx.clearOps();
    engine.renderAll();
    expect(env.ctx.texts()).toContain(payload);
    expect(document.querySelectorAll("script")).toHaveLength(0);
    expect(document.querySelectorAll("img[src='x']")).toHaveLength(0);
  });

  it("falls back to the first font for unknown ids and updates live input styles", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    const input = env.page.textInput;

    engine.openTextInputAt(50, 50);
    engine.setTextFont("does-not-exist" as any);
    expect(engine.textFontId).toBe(DEMO_FONTS[0].id);
    expect(engine.textFontFamily).toBe(DEMO_FONTS[0].stack);
    expect(input.style.fontFamily).toBe(DEMO_FONTS[0].stack);

    engine.setTextBold(true);
    expect(input.style.fontWeight).toBe("800");
    engine.setTextBold(false);
    expect(input.style.fontWeight).toBe("600");

    engine.activeColor = "#4F7CFF";
    engine.setTextBackdrop(true);
    expect(input.style.backgroundColor).toBe("rgba(15, 23, 42, 0.88)");
    engine.activeColor = "#111111";
    engine.setTextBackdrop(false);
    engine.setTextBackdrop(true);
    expect(input.style.backgroundColor).toBe("rgba(248, 250, 252, 0.92)");
    expect(input.style.color).toBe("#111111");

    // Unknown font falls back; hidden input does not need style updates to throw.
    engine.cancelPendingText();
    expect(() => {
      engine.setTextFont("mono");
      engine.setTextBold(true);
      engine.setTextBackdrop(false);
    }).not.toThrow();
    expect(engine.textFontId).toBe("mono");
  });

  it("handles a missing text input gracefully for all text APIs", async () => {
    const env = await makeEngine({ noTextInput: true });
    const engine = env.engine;
    expect(engine.textInput).toBeNull();
    expect(() => {
      engine.openTextInputAt(50, 50);
      engine.commitPendingText();
      engine.cancelPendingText();
      engine.setTextFont("hand");
      engine.setTextBold(true);
      engine.setTextBackdrop(true);
    }).not.toThrow();
    expect(engine.items).toHaveLength(0);
    engine.startStroke(pt(10, 10), "pen");
    expect(engine.items).toHaveLength(0);
  });
});

describe("canvasEngine: bounding boxes, dirty tiles, undo/clear and stats", () => {
  it("computes deterministic bounding boxes for every item kind", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    expect(
      engine.computeItemBBox({
        kind: "pen",
        color: "#f00",
        width: 4,
        pts: [pt(10, 20), pt(30, 40)],
      }),
    ).toEqual({ minX: -4, minY: 6, maxX: 44, maxY: 54 });
    expect(
      engine.computeItemBBox({
        kind: "highlighter",
        color: "#f00",
        width: 20,
        pts: [pt(10, 20), pt(30, 40)],
      }),
    ).toEqual({ minX: -20, minY: -10, maxX: 60, maxY: 70 });
    expect(
      engine.computeItemBBox({
        kind: "arrow",
        color: "#f00",
        width: 8,
        x1: 100,
        y1: 100,
        x2: 50,
        y2: 40,
      }),
    ).toEqual({ minX: 36, minY: 26, maxX: 114, maxY: 114 });
    expect(
      engine.computeItemBBox({
        kind: "rect",
        color: "#f00",
        width: 4,
        x1: 50,
        y1: 60,
        x2: 100,
        y2: 120,
      }),
    ).toEqual({ minX: 36, minY: 46, maxX: 114, maxY: 134 });
    expect(
      engine.computeItemBBox({ kind: "redact", width: 4, x1: 0, y1: 0, x2: 20, y2: 20 }),
    ).toEqual({ minX: -14, minY: -14, maxX: 34, maxY: 34 });
    expect(
      engine.computeItemBBox({ kind: "step", color: "#f00", width: 8, x: 100, y: 100, num: 1 }),
    ).toEqual({ minX: 84, minY: 84, maxX: 116, maxY: 116 });
    expect(
      engine.computeItemBBox({
        kind: "text",
        color: "#f00",
        x: 100,
        y: 100,
        text: "Hi",
        fontFamily: DEMO_FONTS[0].stack,
        bold: false,
        backgroundPill: false,
      }),
    ).toEqual({ minX: 96, minY: 82, maxX: 128, maxY: 108 });
    expect(
      engine.computeItemBBox({
        kind: "text",
        color: "#f00",
        x: 100,
        y: 100,
        text: "Hello",
        fontFamily: DEMO_FONTS[0].stack,
        bold: true,
        backgroundPill: true,
      }),
    ).toEqual({ minX: 92, minY: 78, maxX: 155.5, maxY: 112 });
  });

  it("clamps dirty tiles to the visible tile grid for out-of-bounds boxes", async () => {
    const env = await makeEngine({ rect: { left: 0, top: 0, width: 800, height: 600 } });
    const engine = env.engine;

    engine.updateDirtyTilesForBBox({ minX: 0, minY: 0, maxX: 1, maxY: 1 });
    expect(engine.activeDirtyTiles).toEqual([{ tx: 0, ty: 0 }]);

    engine.updateDirtyTilesForBBox({ minX: -50, minY: -20, maxX: 300, maxY: 300 });
    expect(engine.activeDirtyTiles).toEqual([
      { tx: 0, ty: 0 },
      { tx: 1, ty: 0 },
      { tx: 0, ty: 1 },
      { tx: 1, ty: 1 },
    ]);

    engine.updateDirtyTilesForBBox({ minX: -9999, minY: -9999, maxX: 99999, maxY: 99999 });
    // 800x600 => columns 0..3, rows 0..2 => 12 tiles, all inside the grid.
    expect(engine.activeDirtyTiles).toHaveLength(12);
    for (const tile of engine.activeDirtyTiles) {
      expect(tile.tx).toBeGreaterThanOrEqual(0);
      expect(tile.tx).toBeLessThanOrEqual(3);
      expect(tile.ty).toBeGreaterThanOrEqual(0);
      expect(tile.ty).toBeLessThanOrEqual(2);
    }

    engine.updateDirtyTilesForBBox({ minX: -1000, minY: -1000, maxX: -500, maxY: -500 });
    expect(engine.activeDirtyTiles).toEqual([]);
    engine.updateDirtyTilesForBBox({ minX: 2000, minY: 2000, maxX: 2100, maxY: 2100 });
    expect(engine.activeDirtyTiles).toEqual([]);
    engine.updateDirtyTilesForBBox({ minX: 790, minY: 590, maxX: 900, maxY: 700 });
    expect(engine.activeDirtyTiles).toEqual([{ tx: 3, ty: 2 }]);
  });

  it("undoes the last item only when one exists and notifies once per undo", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    env.ctx.clearOps();
    engine.undoLast();
    expect(engine.items).toHaveLength(0);
    expect(env.hooks.onObjectsChanged).not.toHaveBeenCalled();
    expect(env.ctx.calls("clearRect")).toHaveLength(0);

    drawStroke(env, "pen", penStroke(10, 10, 20, 20));
    drawStroke(env, "pen", penStroke(30, 30, 40, 40));
    expect(engine.items).toHaveLength(2);
    env.ctx.clearOps();

    engine.undoLast();
    expect(engine.items).toHaveLength(1);
    expect(env.hooks.onObjectsChanged).toHaveBeenCalledTimes(1);
    expect(env.ctx.calls("clearRect").length).toBeGreaterThan(0);
    engine.undoLast();
    expect(engine.items).toHaveLength(0);
    expect(env.hooks.onObjectsChanged).toHaveBeenCalledTimes(2);

    const clears = env.ctx.calls("clearRect").length;
    engine.undoLast();
    expect(engine.items).toHaveLength(0);
    expect(env.hooks.onObjectsChanged).toHaveBeenCalledTimes(2);
    expect(env.ctx.calls("clearRect").length).toBe(clears);
  });

  it("clearAll resets state, cancels animation frames and pending text", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    engine.items = [{ kind: "pen", color: "#f00", width: 4, pts: [pt(10, 10)] }];
    engine.laserStrokes = [{ pts: [pt(5, 5)], createdAt: h.now() }];
    engine.clickRipples = [{ x: 1, y: 2, color: "#fff", createdAt: h.now() }];
    engine.openTextInputAt(100, 100);
    env.page.textInput.value = "pending";
    engine.activeTool = "laser";
    engine.startStroke(pt(10, 10), "touch");
    expect(h.pendingRafCount()).toBe(1);
    expect(engine.drawing).toBe(true);

    env.ctx.clearOps();
    engine.clearAll();

    expect(engine.items).toEqual([]);
    expect(engine.laserStrokes).toEqual([]);
    expect(engine.clickRipples).toEqual([]);
    expect(engine.activeDirtyTiles).toEqual([]);
    expect(engine.drawing).toBe(false);
    expect(engine.currentStrokePts).toEqual([]);
    expect(h.pendingRafCount()).toBe(0);
    expect(env.page.textInput.value).toBe("");
    expect(env.page.textInput.classList.contains("hidden")).toBe(true);
    expect(env.ctx.calls("clearRect").length).toBe(1);
    expect(env.hooks.onStatusIdle).toHaveBeenCalledTimes(1);
    engine.commitPendingText();
    expect(engine.items).toHaveLength(0);
  });

  it("counts objects and points across items, in-progress strokes and laser strokes", async () => {
    const env = await makeEngine();
    const engine = env.engine;
    expect(engine.getObjectStats()).toEqual({ objCount: 0, pts: 0 });
    engine.items = [
      { kind: "pen", color: "#f00", width: 4, pts: [pt(0, 0), pt(1, 1), pt(2, 2)] },
      { kind: "highlighter", color: "#f00", width: 4, pts: [pt(0, 0), pt(1, 1)] },
      { kind: "arrow", color: "#f00", width: 4, x1: 0, y1: 0, x2: 5, y2: 5 },
      { kind: "step", color: "#f00", width: 4, x: 10, y: 10, num: 1 },
    ];
    engine.laserStrokes = [{ pts: [pt(0, 0), pt(2, 2)], createdAt: h.now() }];
    expect(engine.getObjectStats()).toEqual({ objCount: 4, pts: 3 + 2 + 2 + 2 + 2 });
    engine.drawing = true;
    engine.currentStrokePts = [pt(1, 1), pt(3, 3)];
    expect(engine.getObjectStats()).toEqual({ objCount: 5, pts: 13 });
    engine.drawing = false;
    engine.laserStrokes = [];
    engine.clickRipples = [{ x: 0, y: 0, color: "#fff", createdAt: h.now() }];
    expect(engine.hasTransientEffects()).toBe(true);
    engine.clickRipples = [];
    expect(engine.hasTransientEffects()).toBe(false);
  });
});
