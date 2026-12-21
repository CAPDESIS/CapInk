import { afterEach, beforeEach, vi } from "vitest";
import { createRecordingContext, type RecordingContext } from "./canvas";
import type { MockMediaQueryList } from "../setup";

interface TrackedListener {
  target: "window" | "document";
  type: string;
  listener: EventListenerOrEventListenerObject;
  options?: boolean | AddEventListenerOptions;
  remove: (type: string, listener: any, options?: boolean | EventListenerOptions) => void;
}

export interface TestHarness {
  /** Advance fake timers (setTimeout/setInterval/performance.now/Date). rAF is manual. */
  advance(ms: number): void;
  /** Execute currently queued rAF callbacks once and clear them. */
  flushRaf(timestamp?: number): number;
  pendingRafCount(): number;
  now(): number;
  media(query: string): MockMediaQueryList;
  setReducedMotion(value: boolean): void;
  setDarkScheme(value: boolean): void;
  systemThemeQuery(): MockMediaQueryList;
  reducedMotionQuery(): MockMediaQueryList;
  /** Window/document listeners currently registered by app code since test start. */
  globalListenerCount(): number;
  trackedGlobalListeners(): ReadonlyArray<{ target: string; type: string }>;
  contextFor(canvas: HTMLCanvasElement): RecordingContext | undefined;
  /** Number of queued fake timers (setTimeout/setInterval) if supported by Vitest. */
  timerCount(): number;
  /**
   * Simulate restricted browser storage by installing throwing Storage methods.
   * happy-dom's Storage is a Proxy with lazily bound methods, so spies on its
   * prototype are bypassed after the first access; overriding the instance
   * methods and restoring them at teardown keeps every test isolation-safe.
   */
  blockStorage(methods: Array<"getItem" | "setItem">): void;
}

interface HarnessState extends TestHarness {
  start(): void;
  teardown(): void;
}

export function createHarnessState(): HarnessState {
  let trackedListeners: TrackedListener[] = [];
  let rafCounter = 0;
  let rafQueue = new Map<number, FrameRequestCallback>();
  let contextMap = new WeakMap<HTMLCanvasElement, RecordingContext>();
  let canvasGetContextSpy: ReturnType<typeof vi.spyOn> | null = null;
  let trackedOriginals: Array<{ target: EventTarget; remove: TrackedListener["remove"] }> = [];
  let storageRestores: Array<() => void> = [];
  let active = false;

  const requestRaf = (cb: FrameRequestCallback): number => {
    const id = ++rafCounter;
    rafQueue.set(id, cb);
    return id;
  };
  const cancelRaf = (id: number) => {
    rafQueue.delete(id);
  };

  const state: HarnessState = {
    start() {
      active = true;
      trackedListeners = [];
      trackedOriginals = [];
      storageRestores = [];
      rafCounter = 0;
      rafQueue = new Map();
      contextMap = new WeakMap();

      vi.resetModules();
      vi.useFakeTimers({
        toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval", "performance", "Date"],
      });

      const mediaRegistry = (globalThis as any).__capinkTestMedia;
      mediaRegistry.reset();
      mediaRegistry.install();

      // Deterministic, manually flushed requestAnimationFrame.
      const rafTargets: Array<{ target: any }> = [
        { target: globalThis },
        { target: window },
      ];
      for (const { target } of rafTargets) {
        try {
          Object.defineProperty(target, "requestAnimationFrame", {
            configurable: true,
            writable: true,
            value: requestRaf,
          });
          Object.defineProperty(target, "cancelAnimationFrame", {
            configurable: true,
            writable: true,
            value: cancelRaf,
          });
        } catch {
          /* ignore non-configurable alias */
        }
      }

      // Recording 2D context shared per canvas element.
      canvasGetContextSpy = vi
        .spyOn(HTMLCanvasElement.prototype, "getContext")
        .mockImplementation(function (this: HTMLCanvasElement, contextId: string) {
          if (contextId !== "2d") return null as any;
          let ctx = contextMap.get(this);
          if (!ctx) {
            ctx = createRecordingContext(this);
            contextMap.set(this, ctx);
          }
          return ctx as unknown as CanvasRenderingContext2D;
        }) as any;

      // Track app listeners on window/document so tests can detect leaks and
      // tear down global listeners between tests (the site boots once in prod).
      const targets: Array<{ target: EventTarget; name: "window" | "document" }> = [
        { target: window, name: "window" },
        { target: document, name: "document" },
      ];
      for (const { target, name } of targets) {
        const originalAdd = target.addEventListener.bind(target);
        const originalRemove = target.removeEventListener.bind(target);
        trackedOriginals.push({ target, remove: originalRemove as TrackedListener["remove"] });
        vi.spyOn(target, "addEventListener").mockImplementation(
          ((type: string, listener: EventListenerOrEventListenerObject | null, options?: boolean | AddEventListenerOptions) => {
            if (listener) {
              trackedListeners.push({
                target: name,
                type,
                listener,
                options,
                remove: originalRemove as TrackedListener["remove"],
              });
            }
            return originalAdd(type, listener as any, options as any);
          }) as any,
        );
      }

      // Browser APIs used by focus handling/scroll in the demo.
      if (typeof HTMLElement.prototype.scrollIntoView !== "function") {
        Object.defineProperty(HTMLElement.prototype, "scrollIntoView", {
          configurable: true,
          writable: true,
          value: () => {},
        });
      }
      try {
        Object.defineProperty(HTMLElement.prototype, "offsetParent", {
          configurable: true,
          get(this: HTMLElement) {
            return this.isConnected ? document.body : null;
          },
        });
      } catch {
        /* ignore if happy-dom defines a non-configurable offsetParent */
      }
    },

    teardown() {
      if (!active) return;
      active = false;
      // Remove listeners added by app code during the test.
      for (const entry of trackedListeners) {
        const capture = typeof entry.options === "object" ? entry.options?.capture : entry.options;
        try {
          entry.remove(entry.type, entry.listener, capture);
        } catch {
          /* ignore */
        }
      }
      trackedListeners = [];
      trackedOriginals = [];
      for (const restore of storageRestores.splice(0).reverse()) {
        try {
          restore();
        } catch {
          /* ignore */
        }
      }
      rafQueue.clear();
      vi.clearAllTimers();
      vi.useRealTimers();
      vi.restoreAllMocks();
      canvasGetContextSpy = null;
    },

    advance(ms: number) {
      vi.advanceTimersByTime(ms);
    },

    flushRaf(timestamp = performance.now()) {
      const entries = Array.from(rafQueue.entries());
      rafQueue.clear();
      for (const [, callback] of entries) {
        callback(timestamp);
      }
      return entries.length;
    },

    pendingRafCount() {
      return rafQueue.size;
    },

    now() {
      return performance.now();
    },

    media(query: string) {
      return (globalThis as any).__capinkTestMedia.get(query) as MockMediaQueryList;
    },

    systemThemeQuery() {
      return state.media("(prefers-color-scheme: dark)");
    },

    reducedMotionQuery() {
      return state.media("(prefers-reduced-motion: reduce)");
    },

    setReducedMotion(value: boolean) {
      state.reducedMotionQuery().setMatches(value);
    },

    setDarkScheme(value: boolean) {
      state.systemThemeQuery().setMatches(value);
    },

    globalListenerCount() {
      return trackedListeners.length;
    },

    trackedGlobalListeners() {
      return trackedListeners.map(({ target, type }) => ({ target, type }));
    },

    contextFor(canvas: HTMLCanvasElement) {
      return contextMap.get(canvas);
    },

    timerCount() {
      try {
        return vi.getTimerCount();
      } catch {
        return -1;
      }
    },

    blockStorage(methods) {
      const storage = window.localStorage as unknown as Record<string, (...args: unknown[]) => unknown>;
      const originals = new Map<string, unknown>();
      for (const method of methods) {
        // Read first so happy-dom binds its original method before we override it.
        const original = storage[method];
        originals.set(method, original);
        Object.defineProperty(storage, method, {
          configurable: true,
          writable: true,
          value: () => {
            throw new DOMException("blocked", "SecurityError");
          },
        });
      }
      const restore = () => {
        for (const [method, original] of originals) {
          Object.defineProperty(storage, method, {
            configurable: true,
            writable: true,
            value: original,
          });
        }
      };
      storageRestores.push(restore);
    },
  };
  return state;
}

/**
 * Call once at the top of a test module. Installs a fresh deterministic DOM
 * harness (fake timers, controllable matchMedia, manual rAF, recording canvas
 * context, global listener tracking) before each test and tears it down after.
 */
export function useHarness(): TestHarness {
  const state = createHarnessState();
  beforeEach(() => {
    state.start();
  });
  afterEach(() => {
    state.teardown();
  });
  return state;
}

export function getMediaQuery(query: string): MockMediaQueryList {
  return (globalThis as any).__capinkTestMedia.get(query) as MockMediaQueryList;
}
