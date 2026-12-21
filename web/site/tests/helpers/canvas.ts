// A recording 2D canvas context used by the DOM tests.
// happy-dom has no real 2D rasterizer, so the tests install this lightweight
// context to observe the drawing commands and style state produced by the real
// CanvasEngine/DemoController modules. It is not a mock of app logic.

export interface CanvasStateSnapshot {
  fillStyle: string;
  strokeStyle: string;
  lineWidth: number;
  globalAlpha: number;
  font: string;
  textAlign: string;
  textBaseline: string;
  lineCap: string;
  lineJoin: string;
  shadowColor: string;
  shadowBlur: number;
}

export interface DrawOp {
  name: string;
  args: unknown[];
  state: CanvasStateSnapshot;
}

export interface RecordingContext {
  readonly canvas: HTMLCanvasElement;
  readonly ops: DrawOp[];
  clearOps(): void;
  calls(name?: string): DrawOp[];
  texts(): string[];
  fillStyle: string;
  strokeStyle: string;
  lineWidth: number;
  globalAlpha: number;
  font: string;
  textAlign: string;
  textBaseline: string;
  lineCap: string;
  lineJoin: string;
  shadowColor: string;
  shadowBlur: number;
  save(): void;
  restore(): void;
  beginPath(): void;
  closePath(): void;
  moveTo(x: number, y: number): void;
  lineTo(x: number, y: number): void;
  stroke(): void;
  fill(): void;
  arc(x: number, y: number, radius: number, startAngle: number, endAngle: number, counterclockwise?: boolean): void;
  rect(x: number, y: number, width: number, height: number): void;
  clip(): void;
  fillRect(x: number, y: number, width: number, height: number): void;
  strokeRect(x: number, y: number, width: number, height: number): void;
  clearRect(x: number, y: number, width: number, height: number): void;
  setTransform(a: number, b: number, c: number, d: number, e: number, f: number): void;
  setLineDash(segments: number[]): void;
  measureText(text: string): { width: number };
  roundRect(x: number, y: number, width: number, height: number, radii?: number | number[]): void;
  fillText(text: string, x: number, y: number, maxWidth?: number): void;
}

function initialSnapshot(): CanvasStateSnapshot {
  return {
    fillStyle: "#000000",
    strokeStyle: "#000000",
    lineWidth: 1,
    globalAlpha: 1,
    font: "10px sans-serif",
    textAlign: "start",
    textBaseline: "alphabetic",
    lineCap: "butt",
    lineJoin: "miter",
    shadowColor: "rgba(0, 0, 0, 0)",
    shadowBlur: 0,
  };
}

export function createRecordingContext(canvas: HTMLCanvasElement): RecordingContext {
  const ops: DrawOp[] = [];
  let state: CanvasStateSnapshot = initialSnapshot();
  const stack: CanvasStateSnapshot[] = [];

  const record = (name: string, args: unknown[]) => {
    ops.push({ name, args, state: { ...state } });
  };

  return {
    canvas,
    get ops() {
      return ops;
    },
    clearOps() {
      ops.length = 0;
    },
    calls(name?: string) {
      return name ? ops.filter((op) => op.name === name) : [...ops];
    },
    texts() {
      return ops.filter((op) => op.name === "fillText").map((op) => String(op.args[0]));
    },
    get fillStyle() {
      return state.fillStyle;
    },
    set fillStyle(value: string) {
      state.fillStyle = String(value);
    },
    get strokeStyle() {
      return state.strokeStyle;
    },
    set strokeStyle(value: string) {
      state.strokeStyle = String(value);
    },
    get lineWidth() {
      return state.lineWidth;
    },
    set lineWidth(value: number) {
      state.lineWidth = Number(value);
    },
    get globalAlpha() {
      return state.globalAlpha;
    },
    set globalAlpha(value: number) {
      state.globalAlpha = Number(value);
    },
    get font() {
      return state.font;
    },
    set font(value: string) {
      state.font = String(value);
    },
    get textAlign() {
      return state.textAlign;
    },
    set textAlign(value: string) {
      state.textAlign = String(value);
    },
    get textBaseline() {
      return state.textBaseline;
    },
    set textBaseline(value: string) {
      state.textBaseline = String(value);
    },
    get lineCap() {
      return state.lineCap;
    },
    set lineCap(value: string) {
      state.lineCap = String(value);
    },
    get lineJoin() {
      return state.lineJoin;
    },
    set lineJoin(value: string) {
      state.lineJoin = String(value);
    },
    get shadowColor() {
      return state.shadowColor;
    },
    set shadowColor(value: string) {
      state.shadowColor = String(value);
    },
    get shadowBlur() {
      return state.shadowBlur;
    },
    set shadowBlur(value: number) {
      state.shadowBlur = Number(value);
    },
    save() {
      stack.push({ ...state });
    },
    restore() {
      const previous = stack.pop();
      if (previous) state = previous;
      record("restore", []);
    },
    beginPath() {
      record("beginPath", []);
    },
    closePath() {
      record("closePath", []);
    },
    moveTo(x: number, y: number) {
      record("moveTo", [x, y]);
    },
    lineTo(x: number, y: number) {
      record("lineTo", [x, y]);
    },
    stroke() {
      record("stroke", []);
    },
    fill() {
      record("fill", []);
    },
    arc(x, y, radius, startAngle, endAngle, counterclockwise) {
      record("arc", [x, y, radius, startAngle, endAngle, counterclockwise]);
    },
    rect(x, y, width, height) {
      record("rect", [x, y, width, height]);
    },
    clip() {
      record("clip", []);
    },
    fillRect(x, y, width, height) {
      record("fillRect", [x, y, width, height]);
    },
    strokeRect(x, y, width, height) {
      record("strokeRect", [x, y, width, height]);
    },
    clearRect(x, y, width, height) {
      record("clearRect", [x, y, width, height]);
    },
    setTransform(a, b, c, d, e, f) {
      record("setTransform", [a, b, c, d, e, f]);
    },
    setLineDash(segments) {
      record("setLineDash", [segments]);
    },
    measureText(text) {
      record("measureText", [text]);
      return { width: String(text).length * 7 };
    },
    roundRect(x, y, width, height, radii) {
      record("roundRect", [x, y, width, height, radii]);
    },
    fillText(text, x, y, maxWidth) {
      record("fillText", [text, x, y, maxWidth]);
    },
  };
}
