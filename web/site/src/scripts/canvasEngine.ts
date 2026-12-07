import { translations, type Lang } from "../data/i18n";
import { DEMO_FONTS, type DemoFontId, type ToolId } from "../data/demo";
import { prefersReducedMotion } from "./preferences";

export type BoardMode = "code" | "whiteboard" | "blackboard" | "dotgrid";

export interface Point {
  x: number;
  y: number;
  p: number;
}

export interface BBox {
  minX: number;
  minY: number;
  maxX: number;
  maxY: number;
}

export type DrawItem =
  | { kind: "pen"; color: string; rainbow?: boolean; width: number; pts: Point[] }
  | { kind: "highlighter"; color: string; width: number; pts: Point[] }
  | { kind: "arrow"; color: string; width: number; x1: number; y1: number; x2: number; y2: number }
  | { kind: "rect"; color: string; width: number; x1: number; y1: number; x2: number; y2: number; filled?: boolean }
  | { kind: "redact"; width: number; x1: number; y1: number; x2: number; y2: number }
  | {
      kind: "text";
      color: string;
      x: number;
      y: number;
      text: string;
      fontFamily: string;
      bold: boolean;
      backgroundPill: boolean;
    }
  | { kind: "step"; color: string; width: number; x: number; y: number; num: number };

interface LaserStroke {
  pts: Point[];
  createdAt: number;
}

interface ClickRipple {
  x: number;
  y: number;
  color: string;
  createdAt: number;
}

interface DirtyTile {
  tx: number;
  ty: number;
}

const TILE_SIZE = 256;
const LASER_TTL_MS = 1200;
const RIPPLE_TTL_MS = 380;

export const BOARD_MODES: readonly BoardMode[] = ["code", "whiteboard", "blackboard", "dotgrid"];

export interface CanvasEngineHooks {
  getLang: () => Lang;
  getResolvedTheme: () => "light" | "dark";
  onStatusActive: (dtMs: number, pointerType: string) => void;
  onStatusIdle: () => void;
  onObjectsChanged: () => void;
}

export class CanvasEngine {
  readonly canvas: HTMLCanvasElement;
  readonly ctx: CanvasRenderingContext2D;
  readonly textInput: HTMLInputElement | null;
  readonly hooks: CanvasEngineHooks;

  activeTool: ToolId = "pen";
  activeColor = "#4F7CFF";
  activeStrokeWidth = 4;
  boardMode: BoardMode = "code";
  showDirtyTiles = false;
  rainbowMode = false;
  ripplesEnabled = false;
  shapeFilled = false;
  textFontId: DemoFontId = "sans";
  textFontFamily: string = DEMO_FONTS[0].stack;
  textBold = false;
  textBackdrop = false;
  timerActive = false;
  timerRemainingSecs = 900;

  items: DrawItem[] = [];
  laserStrokes: LaserStroke[] = [];
  clickRipples: ClickRipple[] = [];
  activeDirtyTiles: DirtyTile[] = [];
  drawing = false;
  currentStrokePts: Point[] = [];
  startPos: Point = { x: 0, y: 0, p: 0.6 };
  currentPos: Point = { x: 0, y: 0, p: 0.6 };

  private activeLaserStroke: LaserStroke | null = null;
  private animRafId: number | null = null;
  private pendingTextPos: { x: number; y: number } | null = null;
  private prevWidth = 0;
  private prevHeight = 0;

  constructor(
    canvas: HTMLCanvasElement,
    textInput: HTMLInputElement | null,
    hooks: CanvasEngineHooks
  ) {
    const context = canvas.getContext("2d");
    if (!context) {
      throw new Error("2D canvas context unavailable");
    }
    this.canvas = canvas;
    this.ctx = context;
    this.textInput = textInput;
    this.hooks = hooks;
  }

  isLightCanvasSurface(): boolean {
    return (
      this.boardMode === "whiteboard" ||
      (this.boardMode === "dotgrid" && this.hooks.getResolvedTheme() === "light")
    );
  }

  hasTransientEffects(): boolean {
    return this.drawing || this.laserStrokes.length > 0 || this.clickRipples.length > 0;
  }

  getObjectStats(): { objCount: number; pts: number } {
    let pts = this.currentStrokePts.length;
    for (const item of this.items) {
      if (item.kind === "pen" || item.kind === "highlighter") {
        pts += item.pts.length;
      } else {
        pts += 2;
      }
    }
    for (const ls of this.laserStrokes) {
      pts += ls.pts.length;
    }
    const objCount = this.items.length + (this.drawing && this.currentStrokePts.length > 0 ? 1 : 0);
    return { objCount, pts };
  }

  fitCanvas() {
    const rect = this.canvas.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    if (rect.width > 0 && rect.height > 0 && this.prevWidth > 0 && this.prevHeight > 0) {
      const sx = rect.width / this.prevWidth;
      const sy = rect.height / this.prevHeight;
      if (Math.abs(sx - 1) > 1e-4 || Math.abs(sy - 1) > 1e-4) {
        this.rescaleCoordinates(sx, sy);
      }
    }
    if (rect.width > 0 && rect.height > 0) {
      this.prevWidth = rect.width;
      this.prevHeight = rect.height;
    }
    this.canvas.width = Math.max(1, Math.round(rect.width * dpr));
    this.canvas.height = Math.max(1, Math.round(rect.height * dpr));
    this.ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    this.renderAll();
  }

  private rescaleCoordinates(sx: number, sy: number) {
    for (const item of this.items) {
      if (item.kind === "pen" || item.kind === "highlighter") {
        for (const pt of item.pts) {
          pt.x *= sx;
          pt.y *= sy;
        }
      } else if (item.kind === "arrow" || item.kind === "rect" || item.kind === "redact") {
        item.x1 *= sx;
        item.y1 *= sy;
        item.x2 *= sx;
        item.y2 *= sy;
      } else {
        item.x *= sx;
        item.y *= sy;
      }
    }
    for (const ls of this.laserStrokes) {
      for (const pt of ls.pts) {
        pt.x *= sx;
        pt.y *= sy;
      }
    }
    for (const cr of this.clickRipples) {
      cr.x *= sx;
      cr.y *= sy;
    }
    for (const pt of this.currentStrokePts) {
      pt.x *= sx;
      pt.y *= sy;
    }
    this.startPos = { x: this.startPos.x * sx, y: this.startPos.y * sy, p: this.startPos.p };
    this.currentPos = { x: this.currentPos.x * sx, y: this.currentPos.y * sy, p: this.currentPos.p };
    if (this.pendingTextPos) {
      this.pendingTextPos = { x: this.pendingTextPos.x * sx, y: this.pendingTextPos.y * sy };
      if (this.textInput && !this.textInput.classList.contains("hidden")) {
        this.textInput.style.left = `${this.pendingTextPos.x}px`;
        this.textInput.style.top = `${this.pendingTextPos.y}px`;
      }
    }
  }

  computeItemBBox(item: DrawItem): BBox {
    if (item.kind === "pen" || item.kind === "highlighter") {
      const pad = Math.max(14, item.width * 1.5);
      let minX = Infinity;
      let minY = Infinity;
      let maxX = -Infinity;
      let maxY = -Infinity;
      for (const pt of item.pts) {
        if (pt.x < minX) minX = pt.x;
        if (pt.y < minY) minY = pt.y;
        if (pt.x > maxX) maxX = pt.x;
        if (pt.y > maxY) maxY = pt.y;
      }
      return { minX: minX - pad, minY: minY - pad, maxX: maxX + pad, maxY: maxY + pad };
    }
    if (item.kind === "arrow" || item.kind === "rect" || item.kind === "redact") {
      const pad = Math.max(14, item.width + 6);
      return {
        minX: Math.min(item.x1, item.x2) - pad,
        minY: Math.min(item.y1, item.y2) - pad,
        maxX: Math.max(item.x1, item.x2) + pad,
        maxY: Math.max(item.y1, item.y2) + pad,
      };
    }
    if (item.kind === "step") {
      const r = 10 + Math.min(8, item.width * 0.25) + 4;
      return { minX: item.x - r, minY: item.y - r, maxX: item.x + r, maxY: item.y + r };
    }
    const width = Math.max(24, item.text.length * (item.bold ? 9.5 : 8.5));
    const pad = item.backgroundPill ? 8 : 4;
    return {
      minX: item.x - pad,
      minY: item.y - 18 - (item.backgroundPill ? 4 : 0),
      maxX: item.x + width + pad,
      maxY: item.y + 8 + (item.backgroundPill ? 4 : 0),
    };
  }

  updateDirtyTilesForBBox(bbox: BBox) {
    const rect = this.canvas.getBoundingClientRect();
    const maxTx = Math.max(0, Math.floor((rect.width - 1) / TILE_SIZE));
    const maxTy = Math.max(0, Math.floor((rect.height - 1) / TILE_SIZE));
    const tx0 = Math.max(0, Math.floor(bbox.minX / TILE_SIZE));
    const ty0 = Math.max(0, Math.floor(bbox.minY / TILE_SIZE));
    const tx1 = Math.min(maxTx, Math.floor(bbox.maxX / TILE_SIZE));
    const ty1 = Math.min(maxTy, Math.floor(bbox.maxY / TILE_SIZE));
    const tiles: DirtyTile[] = [];
    for (let ty = ty0; ty <= ty1; ty++) {
      for (let tx = tx0; tx <= tx1; tx++) {
        tiles.push({ tx, ty });
      }
    }
    this.activeDirtyTiles = tiles;
  }

  renderAll(now = performance.now()) {
    const ctx = this.ctx;
    const rect = this.canvas.getBoundingClientRect();
    ctx.clearRect(0, 0, rect.width, rect.height);

    for (const item of this.items) {
      if (item.kind === "pen") this.drawPenStroke(item.pts, item.color, Boolean(item.rainbow), item.width);
      else if (item.kind === "highlighter") this.drawHighlighterStroke(item.pts, item.color, item.width);
      else if (item.kind === "arrow") this.drawArrow(item.x1, item.y1, item.x2, item.y2, item.color, item.width);
      else if (item.kind === "rect") this.drawRect(item.x1, item.y1, item.x2, item.y2, item.color, item.width, Boolean(item.filled));
      else if (item.kind === "redact") this.drawRedactRect(item.x1, item.y1, item.x2, item.y2, item.width);
      else if (item.kind === "text") {
        this.drawTextItem(
          item.x,
          item.y,
          item.text,
          item.color,
          item.fontFamily,
          item.bold,
          item.backgroundPill,
        );
      }
      else if (item.kind === "step") this.drawStepBadge(item.x, item.y, item.num, item.color, item.width);
    }

    if (this.drawing) {
      const w = this.activeStrokeWidth;
      if (this.activeTool === "pen") this.drawPenStroke(this.currentStrokePts, this.activeColor, this.rainbowMode, w);
      else if (this.activeTool === "highlighter") this.drawHighlighterStroke(this.currentStrokePts, this.activeColor, w);
      else if (this.activeTool === "arrow") this.drawArrow(this.startPos.x, this.startPos.y, this.currentPos.x, this.currentPos.y, this.activeColor, w);
      else if (this.activeTool === "rect") this.drawRect(this.startPos.x, this.startPos.y, this.currentPos.x, this.currentPos.y, this.activeColor, w, this.shapeFilled);
      else if (this.activeTool === "redact") this.drawRedactRect(this.startPos.x, this.startPos.y, this.currentPos.x, this.currentPos.y, w);
    }

    const reduced = prefersReducedMotion();
    for (const ls of this.laserStrokes) {
      const age = now - ls.createdAt;
      const alpha = reduced ? (this.drawing ? 0.95 : 0) : Math.max(0, 1 - age / LASER_TTL_MS);
      if (alpha <= 0 || ls.pts.length === 0) continue;
      ctx.save();
      ctx.globalAlpha = alpha;
      ctx.strokeStyle = "#FF2D55";
      ctx.shadowColor = "#FF2D55";
      ctx.shadowBlur = reduced ? 0 : 10;
      ctx.lineWidth = 4.5;
      ctx.lineCap = "round";
      ctx.lineJoin = "round";
      ctx.beginPath();
      ctx.moveTo(ls.pts[0].x, ls.pts[0].y);
      for (let i = 1; i < ls.pts.length; i++) {
        ctx.lineTo(ls.pts[i].x, ls.pts[i].y);
      }
      ctx.stroke();
      ctx.restore();
    }

    for (const cr of this.clickRipples) {
      const age = now - cr.createdAt;
      if (age < 0 || age >= RIPPLE_TTL_MS) continue;
      const progress = age / RIPPLE_TTL_MS;
      const alpha = (1 - progress) * 0.78;
      const radius = 8 + progress * 24;
      ctx.save();
      ctx.globalAlpha = alpha;
      ctx.strokeStyle = cr.color;
      ctx.lineWidth = 2.2;
      ctx.beginPath();
      ctx.arc(cr.x, cr.y, radius, 0, Math.PI * 2);
      ctx.stroke();
      ctx.restore();
    }

    this.drawTimerHud(rect.width);
    this.drawDirtyTilesOverlay(rect.width, rect.height);
  }

  ensureAnimLoop() {
    if (prefersReducedMotion()) {
      this.renderAll();
      return;
    }
    if (this.animRafId === null) {
      this.animRafId = requestAnimationFrame((ts) => this.tickTransientEffects(ts));
    }
  }

  undoLast() {
    const popped = this.items.pop();
    if (!popped) return;
    this.updateDirtyTilesForBBox(this.computeItemBBox(popped));
    this.renderAll();
    this.hooks.onObjectsChanged();
  }

  clearAll() {
    this.cancelPendingText();
    this.drawing = false;
    this.currentStrokePts = [];
    this.activeLaserStroke = null;
    this.items = [];
    this.laserStrokes = [];
    this.clickRipples = [];
    this.activeDirtyTiles = [];
    if (this.animRafId !== null) {
      cancelAnimationFrame(this.animRafId);
      this.animRafId = null;
    }
    this.renderAll();
    this.hooks.onStatusIdle();
  }

  setTextFont(fontId: DemoFontId) {
    const matched = DEMO_FONTS.find((f) => f.id === fontId) ?? DEMO_FONTS[0];
    this.textFontId = matched.id;
    this.textFontFamily = matched.stack;
    if (this.textInput && !this.textInput.classList.contains("hidden")) {
      this.textInput.style.fontFamily = matched.stack;
    }
  }

  setTextBold(bold: boolean) {
    this.textBold = bold;
    if (this.textInput && !this.textInput.classList.contains("hidden")) {
      this.textInput.style.fontWeight = bold ? "800" : "600";
    }
  }

  setTextBackdrop(enabled: boolean) {
    this.textBackdrop = enabled;
    if (this.textInput && !this.textInput.classList.contains("hidden")) {
      this.syncTextInputStyle();
    }
  }

  private syncTextInputStyle() {
    if (!this.textInput) return;
    this.textInput.style.color = this.activeColor;
    this.textInput.style.fontFamily = this.textFontFamily;
    this.textInput.style.fontWeight = this.textBold ? "800" : "600";
    if (this.textBackdrop) {
      const darkInk = this.isDarkColor(this.activeColor);
      this.textInput.style.backgroundColor = darkInk
        ? "rgba(248, 250, 252, 0.92)"
        : "rgba(15, 23, 42, 0.88)";
    } else {
      this.textInput.style.backgroundColor = "";
    }
  }

  private isDarkColor(hex: string): boolean {
    const clean = hex.replace("#", "");
    if (clean.length !== 6) return false;
    const r = Number.parseInt(clean.slice(0, 2), 16);
    const g = Number.parseInt(clean.slice(2, 4), 16);
    const b = Number.parseInt(clean.slice(4, 6), 16);
    return 0.299 * r + 0.587 * g + 0.114 * b < 110;
  }

  commitPendingText() {
    if (!this.textInput || !this.pendingTextPos) return;
    const val = this.textInput.value.trim();
    if (val.length > 0) {
      const item: DrawItem = {
        kind: "text",
        color: this.activeColor,
        x: this.pendingTextPos.x,
        y: this.pendingTextPos.y + 12,
        text: val,
        fontFamily: this.textFontFamily,
        bold: this.textBold,
        backgroundPill: this.textBackdrop,
      };
      this.items.push(item);
      this.updateDirtyTilesForBBox(this.computeItemBBox(item));
      this.renderAll();
      this.hooks.onObjectsChanged();
    }
    this.textInput.value = "";
    this.textInput.style.backgroundColor = "";
    this.textInput.classList.add("hidden");
    this.pendingTextPos = null;
  }

  cancelPendingText() {
    if (!this.textInput) return;
    this.textInput.value = "";
    this.textInput.style.backgroundColor = "";
    this.textInput.classList.add("hidden");
    this.pendingTextPos = null;
  }

  openTextInputAt(x: number, y: number) {
    if (!this.textInput) return;
    this.commitPendingText();
    const rect = this.canvas.getBoundingClientRect();
    const clampedX = Math.max(8, Math.min(rect.width - 170, x));
    const clampedY = Math.max(8, Math.min(rect.height - 34, y - 12));
    this.pendingTextPos = { x: clampedX, y: clampedY };
    this.textInput.style.left = `${clampedX}px`;
    this.textInput.style.top = `${clampedY}px`;
    this.syncTextInputStyle();
    this.textInput.value = "";
    this.textInput.classList.remove("hidden");
    this.textInput.focus();
  }

  nextStepNumber(): number {
    let max = 0;
    for (const item of this.items) {
      if (item.kind === "step" && item.num > max) max = item.num;
    }
    return max + 1;
  }

  emitClickRipple(pos: Point) {
    if (!this.ripplesEnabled) return;
    this.clickRipples.push({ x: pos.x, y: pos.y, color: this.activeColor, createdAt: performance.now() });
    this.ensureAnimLoop();
  }

  startStroke(pos: Point, pointerType: string) {
    const t0 = performance.now();
    this.drawing = true;
    this.startPos = pos;
    this.currentPos = pos;

    if (this.activeTool === "eraser") {
      if (this.eraseAt(pos.x, pos.y)) this.renderAll();
      this.hooks.onStatusActive(performance.now() - t0, pointerType);
      return;
    }
    if (this.activeTool === "laser") {
      this.activeLaserStroke = { pts: [pos], createdAt: performance.now() };
      this.laserStrokes.push(this.activeLaserStroke);
      this.ensureAnimLoop();
      this.hooks.onStatusActive(0.4, pointerType);
      return;
    }
    this.currentStrokePts = [pos];
    if (this.activeTool === "pen" || this.activeTool === "highlighter") {
      this.updateDirtyTilesForBBox({ minX: pos.x - 10, minY: pos.y - 10, maxX: pos.x + 10, maxY: pos.y + 10 });
      this.renderAll();
    }
  }

  moveStroke(pos: Point, pointerType: string) {
    if (!this.drawing) return;
    const t0 = performance.now();
    this.currentPos = pos;

    if (this.activeTool === "eraser") {
      if (this.eraseAt(pos.x, pos.y)) this.renderAll();
      this.hooks.onStatusActive(performance.now() - t0, pointerType);
      return;
    }
    if (this.activeTool === "laser" && this.activeLaserStroke) {
      this.activeLaserStroke.pts.push(pos);
      this.activeLaserStroke.createdAt = performance.now();
      this.ensureAnimLoop();
      this.hooks.onStatusActive(performance.now() - t0, pointerType);
      return;
    }
    if (this.activeTool === "pen" || this.activeTool === "highlighter") {
      this.currentStrokePts.push(pos);
      const tempItem: DrawItem =
        this.activeTool === "pen"
          ? { kind: "pen", color: this.activeColor, rainbow: this.rainbowMode, width: this.activeStrokeWidth, pts: this.currentStrokePts }
          : { kind: "highlighter", color: this.activeColor, width: this.activeStrokeWidth, pts: this.currentStrokePts };
      this.updateDirtyTilesForBBox(this.computeItemBBox(tempItem));
      this.renderAll();
      this.hooks.onStatusActive(performance.now() - t0, pointerType);
      return;
    }
    if (this.activeTool === "arrow" || this.activeTool === "rect" || this.activeTool === "redact") {
      this.updateDirtyTilesForBBox({
        minX: Math.min(this.startPos.x, pos.x) - 14,
        minY: Math.min(this.startPos.y, pos.y) - 14,
        maxX: Math.max(this.startPos.x, pos.x) + 14,
        maxY: Math.max(this.startPos.y, pos.y) + 14,
      });
      this.renderAll();
      this.hooks.onStatusActive(performance.now() - t0, pointerType);
    }
  }

  finishStroke(pos: Point, pointerType: string) {
    if (!this.drawing) return;
    this.drawing = false;
    const t0 = performance.now();

    if (this.activeTool === "pen" || this.activeTool === "highlighter") {
      if (this.currentStrokePts.length > 0) {
        const item: DrawItem =
          this.activeTool === "pen"
            ? { kind: "pen", color: this.activeColor, rainbow: this.rainbowMode, width: this.activeStrokeWidth, pts: [...this.currentStrokePts] }
            : { kind: "highlighter", color: this.activeColor, width: this.activeStrokeWidth, pts: [...this.currentStrokePts] };
        this.items.push(item);
        this.updateDirtyTilesForBBox(this.computeItemBBox(item));
      }
      this.currentStrokePts = [];
      this.renderAll();
      this.hooks.onStatusActive(performance.now() - t0, pointerType);
    } else if (this.activeTool === "arrow") {
      if (Math.hypot(pos.x - this.startPos.x, pos.y - this.startPos.y) >= 4) {
        const item: DrawItem = { kind: "arrow", color: this.activeColor, width: this.activeStrokeWidth, x1: this.startPos.x, y1: this.startPos.y, x2: pos.x, y2: pos.y };
        this.items.push(item);
        this.updateDirtyTilesForBBox(this.computeItemBBox(item));
      }
      this.renderAll();
      this.hooks.onStatusActive(performance.now() - t0, pointerType);
    } else if (this.activeTool === "rect") {
      if (Math.abs(pos.x - this.startPos.x) >= 4 && Math.abs(pos.y - this.startPos.y) >= 4) {
        const item: DrawItem = { kind: "rect", color: this.activeColor, width: this.activeStrokeWidth, x1: this.startPos.x, y1: this.startPos.y, x2: pos.x, y2: pos.y, filled: this.shapeFilled };
        this.items.push(item);
        this.updateDirtyTilesForBBox(this.computeItemBBox(item));
      }
      this.renderAll();
      this.hooks.onStatusActive(performance.now() - t0, pointerType);
    } else if (this.activeTool === "redact") {
      if (Math.abs(pos.x - this.startPos.x) >= 4 && Math.abs(pos.y - this.startPos.y) >= 4) {
        const item: DrawItem = { kind: "redact", width: this.activeStrokeWidth, x1: this.startPos.x, y1: this.startPos.y, x2: pos.x, y2: pos.y };
        this.items.push(item);
        this.updateDirtyTilesForBBox(this.computeItemBBox(item));
      }
      this.renderAll();
      this.hooks.onStatusActive(performance.now() - t0, pointerType);
    } else if (this.activeTool === "eraser") {
      if (!this.hasTransientEffects()) {
        this.hooks.onStatusIdle();
      }
    } else if (this.activeTool === "laser") {
      this.activeLaserStroke = null;
      if (prefersReducedMotion()) {
        this.tickTransientEffects(performance.now());
      }
    }
  }

  cancelStroke() {
    if (!this.drawing) return;
    this.drawing = false;
    this.currentStrokePts = [];
    if (this.activeTool === "laser" && this.activeLaserStroke) {
      const activeRef = this.activeLaserStroke;
      this.laserStrokes = this.laserStrokes.filter((ls) => ls !== activeRef);
      this.activeLaserStroke = null;
    }
    this.renderAll();
    if (this.laserStrokes.length === 0) {
      this.hooks.onStatusIdle();
    }
  }

  private tickTransientEffects(now: number) {
    if (prefersReducedMotion()) {
      if (!this.drawing) this.laserStrokes = [];
      this.clickRipples = [];
      this.renderAll(now);
      this.animRafId = null;
      if (!this.drawing && this.laserStrokes.length === 0) {
        this.hooks.onStatusIdle();
      }
      return;
    }

    this.laserStrokes = this.laserStrokes.filter((ls) => now - ls.createdAt < LASER_TTL_MS);
    this.clickRipples = this.clickRipples.filter((cr) => now - cr.createdAt < RIPPLE_TTL_MS);
    this.renderAll(now);
    if (this.laserStrokes.length > 0 || this.clickRipples.length > 0 || (this.drawing && this.activeTool === "laser")) {
      this.animRafId = requestAnimationFrame((ts) => this.tickTransientEffects(ts));
    } else {
      this.animRafId = null;
      if (!this.drawing) this.hooks.onStatusIdle();
    }
  }

  private eraseAt(px: number, py: number): boolean {
    const removed: DrawItem[] = [];
    this.items = this.items.filter((item) => {
      if (this.hitsItem(item, px, py)) {
        removed.push(item);
        return false;
      }
      return true;
    });
    if (removed.length > 0) {
      let union = this.computeItemBBox(removed[0]);
      for (let i = 1; i < removed.length; i++) {
        const b = this.computeItemBBox(removed[i]);
        union = {
          minX: Math.min(union.minX, b.minX),
          minY: Math.min(union.minY, b.minY),
          maxX: Math.max(union.maxX, b.maxX),
          maxY: Math.max(union.maxY, b.maxY),
        };
      }
      this.updateDirtyTilesForBBox(union);
      return true;
    }
    return false;
  }

  private distToSegment(px: number, py: number, x1: number, y1: number, x2: number, y2: number): number {
    const dx = x2 - x1;
    const dy = y2 - y1;
    const lenSq = dx * dx + dy * dy;
    if (lenSq === 0) return Math.hypot(px - x1, py - y1);
    const t = Math.max(0, Math.min(1, ((px - x1) * dx + (py - y1) * dy) / lenSq));
    return Math.hypot(px - (x1 + t * dx), py - (y1 + t * dy));
  }

  private hitsItem(item: DrawItem, px: number, py: number, radius = 14): boolean {
    if (item.kind === "pen" || item.kind === "highlighter") {
      const hitR = item.kind === "highlighter" ? radius + 6 : radius;
      if (item.pts.length === 1) return Math.hypot(px - item.pts[0].x, py - item.pts[0].y) <= hitR;
      for (let i = 1; i < item.pts.length; i++) {
        if (this.distToSegment(px, py, item.pts[i - 1].x, item.pts[i - 1].y, item.pts[i].x, item.pts[i].y) <= hitR) {
          return true;
        }
      }
      return false;
    }
    if (item.kind === "arrow") return this.distToSegment(px, py, item.x1, item.y1, item.x2, item.y2) <= radius;
    if (item.kind === "rect") {
      const minX = Math.min(item.x1, item.x2);
      const maxX = Math.max(item.x1, item.x2);
      const minY = Math.min(item.y1, item.y2);
      const maxY = Math.max(item.y1, item.y2);
      return (
        this.distToSegment(px, py, minX, minY, maxX, minY) <= radius ||
        this.distToSegment(px, py, maxX, minY, maxX, maxY) <= radius ||
        this.distToSegment(px, py, maxX, maxY, minX, maxY) <= radius ||
        this.distToSegment(px, py, minX, maxY, minX, minY) <= radius
      );
    }
    if (item.kind === "redact") {
      const minX = Math.min(item.x1, item.x2) - radius;
      const maxX = Math.max(item.x1, item.x2) + radius;
      const minY = Math.min(item.y1, item.y2) - radius;
      const maxY = Math.max(item.y1, item.y2) + radius;
      return px >= minX && px <= maxX && py >= minY && py <= maxY;
    }
    if (item.kind === "step") return Math.hypot(px - item.x, py - item.y) <= 18;
    const w = Math.max(24, item.text.length * (item.bold ? 9.5 : 8.5));
    const pad = item.backgroundPill ? 10 : 8;
    return px >= item.x - pad && px <= item.x + w + pad && py >= item.y - 22 && py <= item.y + 10;
  }

  private drawPenStroke(pts: Point[], color: string, rainbow: boolean, baseWidth: number) {
    if (pts.length === 0) return;
    const ctx = this.ctx;
    ctx.save();
    ctx.strokeStyle = rainbow ? "hsl(210, 92%, 62%)" : color;
    ctx.fillStyle = rainbow ? "hsl(210, 92%, 62%)" : color;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    if (pts.length === 1) {
      const r = Math.max(0.75, (baseWidth * (0.45 + pts[0].p * 0.9)) / 2);
      ctx.beginPath();
      ctx.arc(pts[0].x, pts[0].y, r, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
      return;
    }
    let hue = 0;
    for (let i = 1; i < pts.length; i++) {
      const prev = pts[i - 1];
      const curr = pts[i];
      if (rainbow) {
        const dist = Math.hypot(curr.x - prev.x, curr.y - prev.y);
        hue = (hue + Math.max(4, dist * 1.4)) % 360;
        ctx.strokeStyle = `hsl(${Math.round(hue)}, 92%, 60%)`;
      }
      ctx.lineWidth = Math.max(1, baseWidth * (0.45 + ((prev.p + curr.p) * 0.5) * 0.9));
      ctx.beginPath();
      ctx.moveTo(prev.x, prev.y);
      ctx.lineTo(curr.x, curr.y);
      ctx.stroke();
    }
    ctx.restore();
  }

  private drawHighlighterStroke(pts: Point[], color: string, baseWidth: number) {
    if (pts.length === 0) return;
    const ctx = this.ctx;
    ctx.save();
    ctx.globalAlpha = 0.35;
    ctx.strokeStyle = color;
    ctx.lineWidth = Math.max(8, baseWidth * 2.5);
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.beginPath();
    ctx.moveTo(pts[0].x, pts[0].y);
    if (pts.length === 1) ctx.lineTo(pts[0].x + 0.01, pts[0].y + 0.01);
    else {
      for (let i = 1; i < pts.length; i++) ctx.lineTo(pts[i].x, pts[i].y);
    }
    ctx.stroke();
    ctx.restore();
  }

  private drawArrow(x1: number, y1: number, x2: number, y2: number, color: string, baseWidth: number) {
    const ctx = this.ctx;
    const lw = Math.max(1.5, baseWidth * 0.75);
    ctx.save();
    ctx.strokeStyle = color;
    ctx.fillStyle = color;
    ctx.lineWidth = lw;
    ctx.lineCap = "round";
    ctx.lineJoin = "round";
    ctx.beginPath();
    ctx.moveTo(x1, y1);
    ctx.lineTo(x2, y2);
    ctx.stroke();
    const angle = Math.atan2(y2 - y1, x2 - x1);
    const head = Math.max(10, lw * 3.8);
    ctx.beginPath();
    ctx.moveTo(x2, y2);
    ctx.lineTo(x2 - head * Math.cos(angle - Math.PI / 6), y2 - head * Math.sin(angle - Math.PI / 6));
    ctx.lineTo(x2 - head * Math.cos(angle + Math.PI / 6), y2 - head * Math.sin(angle + Math.PI / 6));
    ctx.closePath();
    ctx.fill();
    ctx.restore();
  }

  private drawRect(x1: number, y1: number, x2: number, y2: number, color: string, baseWidth: number, filled = false) {
    const ctx = this.ctx;
    const x = Math.min(x1, x2);
    const y = Math.min(y1, y2);
    const w = Math.abs(x2 - x1);
    const h = Math.abs(y2 - y1);
    ctx.save();
    ctx.strokeStyle = color;
    ctx.lineWidth = Math.max(1.25, baseWidth * 0.65);
    ctx.lineJoin = "round";
    if (filled) {
      ctx.fillStyle = color;
      ctx.globalAlpha = 0.16;
      ctx.fillRect(x, y, w, h);
      ctx.globalAlpha = 1;
    }
    ctx.strokeRect(x, y, w, h);
    ctx.restore();
  }

  private drawRedactRect(x1: number, y1: number, x2: number, y2: number, baseWidth: number) {
    const ctx = this.ctx;
    const x = Math.min(x1, x2);
    const y = Math.min(y1, y2);
    const w = Math.abs(x2 - x1);
    const h = Math.abs(y2 - y1);
    if (w < 2 || h < 2) return;
    ctx.save();
    ctx.beginPath();
    ctx.rect(x, y, w, h);
    ctx.clip();
    const cell = Math.max(6, Math.min(40, Math.round(baseWidth * 1.5)));
    const cols = Math.ceil(w / cell);
    const rows = Math.ceil(h / cell);
    for (let r = 0; r < rows; r++) {
      for (let c = 0; c < cols; c++) {
        const shade = (r + c) % 3 === 0 ? "#0f172a" : (r + c) % 3 === 1 ? "#1e293b" : "#334155";
        ctx.fillStyle = shade;
        ctx.fillRect(x + c * cell, y + r * cell, cell, cell);
      }
    }
    ctx.restore();
    ctx.save();
    ctx.strokeStyle = "rgba(148, 163, 184, 0.7)";
    ctx.lineWidth = 1.5;
    ctx.strokeRect(x, y, w, h);
    ctx.restore();
  }

  private drawTimerHud(width: number) {
    if (!this.timerActive) return;
    const ctx = this.ctx;
    const mins = Math.floor(this.timerRemainingSecs / 60);
    const secs = this.timerRemainingSecs % 60;
    const timeStr = `${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
    const label = `${translations[this.hooks.getLang()].timer_hud_prefix} ${timeStr}`;
    ctx.save();
    ctx.font = "700 13px ui-monospace, SFMono-Regular, Menlo, monospace";
    const boxW = Math.max(108, ctx.measureText(label).width + 24);
    const bx = Math.max(12, width - boxW - 14);
    const by = 14;
    ctx.fillStyle = "rgba(15, 23, 42, 0.9)";
    ctx.strokeStyle = "#22D3EE";
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.roundRect(bx, by, boxW, 30, 8);
    ctx.fill();
    ctx.stroke();
    ctx.fillStyle = "#F8FAFC";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(label, bx + boxW / 2, by + 15);
    ctx.restore();
  }

  private drawTextItem(
    x: number,
    y: number,
    text: string,
    color: string,
    fontFamily = DEMO_FONTS[0].stack,
    bold = false,
    backgroundPill = false,
  ) {
    const ctx = this.ctx;
    ctx.save();
    const weight = bold ? 800 : 600;
    ctx.font = `${weight} 15px ${fontFamily}`;
    ctx.textBaseline = "alphabetic";
    if (backgroundPill) {
      const m = ctx.measureText(text);
      const padX = 8;
      const padY = 5;
      const boxW = Math.max(18, m.width) + padX * 2;
      const boxH = 20 + padY * 2;
      const bx = x - padX;
      const by = y - 15 - padY;
      const darkInk = this.isDarkColor(color);
      ctx.fillStyle = darkInk ? "rgba(248, 250, 252, 0.92)" : "rgba(15, 23, 42, 0.84)";
      ctx.strokeStyle = darkInk ? "rgba(100, 116, 139, 0.65)" : "rgba(148, 163, 184, 0.55)";
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.roundRect(bx, by, boxW, boxH, 6);
      ctx.fill();
      ctx.stroke();
    }
    ctx.fillStyle = color;
    ctx.fillText(text, x, y);
    ctx.restore();
  }

  private drawStepBadge(x: number, y: number, num: number, color: string, baseWidth: number) {
    const ctx = this.ctx;
    const rPx = 10 + Math.min(8, baseWidth * 0.25);
    ctx.save();
    ctx.beginPath();
    ctx.arc(x, y, rPx, 0, Math.PI * 2);
    ctx.fillStyle = color;
    ctx.fill();
    ctx.lineWidth = 2;
    ctx.strokeStyle = this.isLightCanvasSurface() ? "#f8fafc" : "#090d16";
    ctx.stroke();
    const hex = color.replace("#", "");
    const r = parseInt(hex.slice(0, 2), 16) || 0;
    const g = parseInt(hex.slice(2, 4), 16) || 0;
    const b = parseInt(hex.slice(4, 6), 16) || 0;
    const luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    ctx.fillStyle = luma > 152 ? "#0f172a" : "#ffffff";
    ctx.font = "700 12px Inter, ui-sans-serif, system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(String(num), x, y + 0.5);
    ctx.restore();
  }

  private drawDirtyTilesOverlay(width: number, height: number) {
    if (!this.showDirtyTiles) return;
    const ctx = this.ctx;
    const lightSurface = this.isLightCanvasSurface();
    const tileLabel = translations[this.hooks.getLang()].tile_overlay_label;
    ctx.save();
    ctx.strokeStyle = lightSurface ? "rgba(36, 84, 216, 0.25)" : "rgba(147, 180, 255, 0.2)";
    ctx.lineWidth = 1;
    ctx.setLineDash([4, 4]);
    for (let x = TILE_SIZE; x < width; x += TILE_SIZE) {
      ctx.beginPath();
      ctx.moveTo(x, 0);
      ctx.lineTo(x, height);
      ctx.stroke();
    }
    for (let y = TILE_SIZE; y < height; y += TILE_SIZE) {
      ctx.beginPath();
      ctx.moveTo(0, y);
      ctx.lineTo(width, y);
      ctx.stroke();
    }
    ctx.setLineDash([]);
    for (const tile of this.activeDirtyTiles) {
      const rx = tile.tx * TILE_SIZE;
      const ry = tile.ty * TILE_SIZE;
      const rw = Math.min(TILE_SIZE, width - rx);
      const rh = Math.min(TILE_SIZE, height - ry);
      if (rw <= 0 || rh <= 0) continue;
      ctx.fillStyle = "rgba(16, 185, 129, 0.12)";
      ctx.fillRect(rx, ry, rw, rh);
      ctx.strokeStyle = "rgba(16, 185, 129, 0.75)";
      ctx.lineWidth = 1.5;
      ctx.strokeRect(rx + 0.75, ry + 0.75, rw - 1.5, rh - 1.5);
      ctx.fillStyle = lightSurface ? "#047857" : "#6ee7b7";
      ctx.font = "600 10px ui-monospace, SFMono-Regular, Menlo, monospace";
      ctx.fillText(`${tileLabel} (${tile.tx},${tile.ty})`, rx + 8, ry + 16);
    }
    ctx.restore();
  }
}
