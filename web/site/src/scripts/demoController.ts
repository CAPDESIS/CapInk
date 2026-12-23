import { translations, type Lang } from "../data/i18n";
import type { ToolId } from "../data/demo";
import { BOARD_MODES, CanvasEngine, type BoardMode, type DrawItem, type Point } from "./canvasEngine";
import {
  KEYCAST_REPEAT_BADGE_CLASS,
  KEYCAST_REPEAT_BADGE_CONTRAST_CLASS,
} from "./keycastBadge.mjs";
import { canTriggerAction, prefersReducedMotion } from "./preferences";

export interface DemoControllerDeps {
  getLang: () => Lang;
  getResolvedTheme: () => "light" | "dark";
  isMobileMenuOpen: () => boolean;
  closeMobileMenu: () => void;
}

export function initDemoController(deps: DemoControllerDeps) {
  const demoEl = document.getElementById("demo");
  const canvasEl = document.getElementById("ink-canvas") as HTMLCanvasElement | null;
  if (!canvasEl) return { syncThemeAndLang: () => {} };

  const textInput = document.getElementById("canvas-text-input") as HTMLInputElement | null;
  const stageEl = document.getElementById("demo-stage");
  const backdropEl = document.getElementById("code-backdrop");
  const boardLabelEl = document.getElementById("board-overlay-label");
  const boardBtn = document.getElementById("demo-board") as HTMLButtonElement | null;
  const boardBtnLabelEl = document.getElementById("demo-board-label");
  const tilesBtn = document.getElementById("demo-tiles") as HTMLButtonElement | null;
  const fillBtn = document.getElementById("demo-fill") as HTMLButtonElement | null;
  const fontSelect = document.getElementById("demo-font") as HTMLSelectElement | null;
  const textBoldBtn = document.getElementById("demo-text-bold") as HTMLButtonElement | null;
  const textBackdropBtn = document.getElementById("demo-text-backdrop") as HTMLButtonElement | null;
  const rainbowBtn = document.getElementById("demo-rainbow") as HTMLButtonElement | null;
  const ripplesBtn = document.getElementById("demo-ripples") as HTMLButtonElement | null;
  const haloBtn = document.getElementById("demo-halo") as HTMLButtonElement | null;
  const cameraBtn = document.getElementById("demo-camera") as HTMLButtonElement | null;
  const keycastBtn = document.getElementById("demo-keycast") as HTMLButtonElement | null;
  const keycastBarEl = document.getElementById("demo-keycast-bar");
  const keycastStyleBtns = Array.from(document.querySelectorAll<HTMLButtonElement>(".demo-kc-style-btn"));
  const keycastPosBtn = document.getElementById("demo-keycast-pos") as HTMLButtonElement | null;
  const keycastPosValEl = document.getElementById("demo-keycast-pos-val");
  const keycastSymbolsBtn = document.getElementById("demo-keycast-symbols") as HTMLButtonElement | null;
  const haloRingEl = document.getElementById("demo-halo-ring");
  const cameraBubbleEl = document.getElementById("demo-camera-bubble") as HTMLButtonElement | null;
  const keycastHudEl = document.getElementById("demo-keycast-hud");
  const timerBtn = document.getElementById("demo-timer") as HTMLButtonElement | null;
  const fullscreenBtn = document.getElementById("demo-fullscreen") as HTMLButtonElement | null;
  const fullscreenLabelEl = document.getElementById("demo-fullscreen-label");
  const fsEnterIconEl = document.getElementById("demo-fs-enter-icon");
  const fsExitIconEl = document.getElementById("demo-fs-exit-icon");
  const widthRange = document.getElementById("demo-width-range") as HTMLInputElement | null;
  const widthValEl = document.getElementById("demo-width-val");
  const widthDecBtn = document.getElementById("demo-width-dec") as HTMLButtonElement | null;
  const widthIncBtn = document.getElementById("demo-width-inc") as HTMLButtonElement | null;
  const latencyEl = document.getElementById("demo-latency");
  const hudFrameEl = document.getElementById("hud-frame-time");
  const hudFpsEl = document.getElementById("hud-fps");
  const hudObjectsEl = document.getElementById("hud-objects");
  const hudWidthEl = document.getElementById("hud-width");
  const srStatusEl = document.getElementById("demo-sr-status");
  const toolTrack = document.getElementById("tool-pill-track");
  const toolSliderPill = document.getElementById("tool-active-pill");

  let demoFullscreen = false;
  let nativeFsActive = false;
  let fsSeq = 0;
  let dialogModeActive = false;
  let savedSiblingInert: { el: HTMLElement; prevInert: boolean }[] = [];
  let lastFrameStamp = 0;
  let idleResetTimerId: number | null = null;
  let timerIntervalId: number | null = null;
  let lastTextOpen = { time: 0, x: -999, y: -999 };
  let lastStepPlace = { time: 0, x: -999, y: -999 };
  let haloEnabled = false;
  let cameraEnabled = false;
  let cameraShapeIdx = 0;
  let keycastEnabled = false;
  type KeyCastStyleId = "keycap3d" | "glass" | "light" | "chat" | "minimal" | "contrast";
  type KeyCastPosId =
    | "bottom-center"
    | "bottom-left"
    | "bottom-right"
    | "top-center"
    | "top-left"
    | "top-right";
  const KEYCAST_POSITIONS: readonly KeyCastPosId[] = [
    "bottom-center",
    "bottom-left",
    "bottom-right",
    "top-center",
    "top-left",
    "top-right",
  ];
  let keycastStyle: KeyCastStyleId = "keycap3d";
  let keycastPosIdx = 0;
  let keycastCompactSymbols = false;
  let lastKcEntry: {
    keys: string;
    label: string;
    stamp: number;
    repeat: number;
    el: HTMLDivElement;
    repEl: HTMLSpanElement | null;
    timerId: number;
  } | null = null;

  const CAMERA_SHAPE_CLASSES = [
    ["h-24", "w-24", "rounded-full"],
    ["h-24", "w-24", "rounded-2xl"],
    ["h-[78px]", "w-[138px]", "rounded-2xl"],
  ] as const;

  const KC_TOKEN_SYMBOLS: Record<string, string> = {
    ctrl: "\u2303",
    control: "\u2303",
    shift: "\u21E7",
    alt: "\u2325",
    esc: "\u238B",
    escape: "\u238B",
    enter: "\u21B5",
    click: "LMB",
    "right click": "RMB",
    "middle click": "MMB",
  };

  function formatKcToken(tok: string): string {
    const clean = tok.trim();
    if (!keycastCompactSymbols) return clean;
    return KC_TOKEN_SYMBOLS[clean.toLowerCase()] ?? clean;
  }

  function kcStyleLabel(style: KeyCastStyleId): string {
    const dict = translations[deps.getLang()];
    if (style === "glass") return dict.demo_kc_style_glass;
    if (style === "light") return dict.demo_kc_style_light;
    if (style === "chat") return dict.demo_kc_style_chat;
    if (style === "minimal") return dict.demo_kc_style_minimal;
    if (style === "contrast") return dict.demo_kc_style_contrast;
    return dict.demo_kc_style_keycap3d;
  }

  function kcPosLabel(pos: KeyCastPosId): string {
    const dict = translations[deps.getLang()];
    if (pos === "bottom-left") return dict.demo_kc_pos_bottom_left;
    if (pos === "bottom-right") return dict.demo_kc_pos_bottom_right;
    if (pos === "top-center") return dict.demo_kc_pos_top_center;
    if (pos === "top-left") return dict.demo_kc_pos_top_left;
    if (pos === "top-right") return dict.demo_kc_pos_top_right;
    return dict.demo_kc_pos_bottom_center;
  }

  function syncKeyCastUi() {
    keycastBarEl?.classList.toggle("hidden", !keycastEnabled);
    keycastStyleBtns.forEach((btn) => {
      const active = btn.getAttribute("data-kc-style") === keycastStyle;
      btn.setAttribute("aria-pressed", active ? "true" : "false");
      btn.className = active
        ? "demo-kc-style-btn rounded-md bg-[var(--accent)] px-2 py-0.5 text-[11px] font-semibold text-white shadow-sm transition focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--accent)]"
        : "demo-kc-style-btn rounded-md px-2 py-0.5 text-[11px] font-semibold text-[var(--text-secondary)] transition hover:bg-[var(--surface-control-hover)] hover:text-[var(--text-primary)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--accent)]";
    });
    const pos = KEYCAST_POSITIONS[keycastPosIdx] ?? "bottom-center";
    if (keycastPosValEl) {
      keycastPosValEl.textContent = kcPosLabel(pos);
    }
    if (keycastSymbolsBtn) {
      keycastSymbolsBtn.setAttribute("aria-pressed", keycastCompactSymbols ? "true" : "false");
      keycastSymbolsBtn.classList.toggle("bg-[var(--accent)]/15", keycastCompactSymbols);
      keycastSymbolsBtn.classList.toggle("text-[var(--accent-text)]", keycastCompactSymbols);
    }
    if (keycastHudEl) {
      const topRow = pos.startsWith("top-");
      const baseTop = keycastEnabled && topRow ? "top-14" : "top-3";
      const xPos = pos.endsWith("-center")
        ? "left-1/2 -translate-x-1/2 items-center"
        : pos.endsWith("-left")
          ? "left-3 items-start"
          : "right-3 items-end";
      const yPos = topRow ? baseTop : "bottom-3";
      keycastHudEl.className = `pointer-events-none absolute z-30 flex flex-col gap-1.5 ${yPos} ${xPos}`;
    }
  }

  function buildKeyCapRow(keys: string, label: string | undefined, repeatCount: number): {
    row: HTMLDivElement;
    repEl: HTMLSpanElement | null;
  } {
    const row = document.createElement("div");
    if (keycastStyle === "light") {
      row.className =
        "flex items-center gap-1.5 rounded-xl border border-slate-300 bg-white/95 px-2.5 py-1.5 text-xs font-semibold text-slate-900 shadow-lg";
    } else if (keycastStyle === "glass") {
      row.className =
        "flex items-center gap-1.5 rounded-full border border-blue-400/45 bg-slate-950/85 px-3 py-1.5 text-xs font-semibold text-slate-100 shadow-lg backdrop-blur";
    } else if (keycastStyle === "chat") {
      row.className =
        "flex items-center gap-1.5 rounded-2xl border border-[#4F7CFF]/55 bg-gray-900/95 px-3 py-1.5 text-xs font-semibold text-gray-50 shadow-xl";
    } else if (keycastStyle === "minimal") {
      row.className =
        "flex items-center gap-1 rounded-md border border-slate-600/60 bg-slate-900/80 px-2 py-0.5 text-[11px] font-medium text-slate-100 shadow";
    } else if (keycastStyle === "contrast") {
      row.className =
        "flex items-center gap-1.5 rounded-lg border-2 border-yellow-400 bg-black px-2.5 py-1.5 text-xs font-bold text-white shadow-xl";
    } else {
      row.className =
        "flex items-center gap-1.5 rounded-xl border border-slate-600/80 bg-slate-950/95 px-2.5 py-1.5 text-xs font-semibold text-slate-100 shadow-xl";
    }

    if (keycastStyle === "glass" || keycastStyle === "chat") {
      const bar = document.createElement("span");
      bar.className =
        keycastStyle === "chat"
          ? "mr-0.5 h-4 w-1 rounded-full bg-emerald-400"
          : "mr-0.5 h-4 w-1 rounded-full bg-[#4F7CFF]";
      row.appendChild(bar);
    }

    const tokens = keys
      .split("+")
      .map((t) => t.trim())
      .filter(Boolean);
    tokens.forEach((rawTok, idx) => {
      if (idx > 0 && keycastStyle === "minimal") {
        const plus = document.createElement("span");
        plus.className = "font-mono text-[10px] text-slate-400";
        plus.textContent = "+";
        row.appendChild(plus);
      }
      const kbd = document.createElement("kbd");
      if (keycastStyle === "light") {
        kbd.className =
          "rounded-md border border-slate-300 border-b-2 bg-slate-50 px-1.5 py-0.5 font-mono text-[11px] font-bold text-slate-900 shadow-sm";
      } else if (keycastStyle === "glass") {
        kbd.className =
          "rounded-full border border-blue-400/50 bg-blue-950/90 px-2 py-0.5 font-mono text-[11px] font-semibold text-blue-100";
      } else if (keycastStyle === "chat") {
        kbd.className =
          "rounded-md border border-slate-600 border-b-2 bg-gray-800 px-1.5 py-0.5 font-mono text-[11px] font-semibold text-white";
      } else if (keycastStyle === "minimal") {
        kbd.className =
          "rounded border border-slate-700 bg-slate-800/90 px-1 py-0.5 font-mono text-[10.5px] font-semibold text-slate-100";
      } else if (keycastStyle === "contrast") {
        kbd.className =
          "rounded border border-white border-b-2 bg-yellow-400 px-1.5 py-0.5 font-mono text-[11px] font-extrabold text-black";
      } else {
        kbd.className =
          "rounded-md border border-slate-500 border-b-2 border-b-slate-950 bg-slate-800 px-1.5 py-0.5 font-mono text-[11px] font-bold text-white shadow-inner";
      }
      kbd.textContent = formatKcToken(rawTok);
      row.appendChild(kbd);
    });

    if (label) {
      const labelSpan = document.createElement("span");
      labelSpan.className =
        keycastStyle === "light"
          ? "pl-1 text-[11px] font-medium text-slate-600"
          : keycastStyle === "contrast"
            ? "pl-1 text-[11px] font-semibold text-white"
            : "pl-1 text-[11px] font-medium text-slate-300";
      labelSpan.textContent = label;
      row.appendChild(labelSpan);
    }

    let repEl: HTMLSpanElement | null = null;
    if (repeatCount > 1) {
      repEl = document.createElement("span");
      repEl.className =
        keycastStyle === "contrast"
          ? KEYCAST_REPEAT_BADGE_CONTRAST_CLASS
          : KEYCAST_REPEAT_BADGE_CLASS;
      repEl.textContent = `x${repeatCount}`;
      row.appendChild(repEl);
    }
    return { row, repEl };
  }

  function pushDemoKeyCap(keys: string, label?: string) {
    if (!keycastEnabled || !keycastHudEl) return;
    const now = performance.now();
    const normLabel = label ?? "";
    if (
      lastKcEntry &&
      lastKcEntry.el.isConnected &&
      lastKcEntry.keys === keys &&
      lastKcEntry.label === normLabel &&
      now - lastKcEntry.stamp <= 900
    ) {
      window.clearTimeout(lastKcEntry.timerId);
      lastKcEntry.repeat += 1;
      lastKcEntry.stamp = now;
      if (!lastKcEntry.repEl) {
        const rep = document.createElement("span");
        rep.className =
          keycastStyle === "contrast"
            ? KEYCAST_REPEAT_BADGE_CONTRAST_CLASS
            : KEYCAST_REPEAT_BADGE_CLASS;
        lastKcEntry.el.appendChild(rep);
        lastKcEntry.repEl = rep;
      }
      lastKcEntry.repEl.textContent = `x${lastKcEntry.repeat}`;
      const stale = lastKcEntry.el;
      lastKcEntry.timerId = window.setTimeout(() => {
        stale.remove();
        if (lastKcEntry?.el === stale) lastKcEntry = null;
      }, 1600);
      return;
    }

    while (keycastHudEl.children.length >= 4) {
      keycastHudEl.firstElementChild?.remove();
    }
    const { row, repEl } = buildKeyCapRow(keys, label, 1);
    keycastHudEl.appendChild(row);
    const timerId = window.setTimeout(() => {
      row.remove();
      if (lastKcEntry?.el === row) lastKcEntry = null;
    }, 1600);
    lastKcEntry = {
      keys,
      label: normLabel,
      stamp: now,
      repeat: 1,
      el: row,
      repEl,
      timerId,
    };
  }

  function announceStatus(message: string) {
    if (!srStatusEl || !message) return;
    srStatusEl.textContent = "";
    requestAnimationFrame(() => {
      if (srStatusEl) srStatusEl.textContent = message;
    });
  }

  function updateObjectsHud(engineRef: CanvasEngine) {
    if (!hudObjectsEl) return;
    const { objCount, pts } = engineRef.getObjectStats();
    const unit = translations[deps.getLang()].hud_pts_unit;
    hudObjectsEl.textContent = `${objCount} · ${pts} ${unit}`;
  }

  function localizePointerType(pointerType: string): string {
    const dict = translations[deps.getLang()];
    if (pointerType === "pen") return dict.ptr_pen;
    if (pointerType === "touch") return dict.ptr_touch;
    return dict.ptr_mouse;
  }

  function setIdleStatus(engineRef: CanvasEngine) {
    if (idleResetTimerId !== null) {
      clearTimeout(idleResetTimerId);
      idleResetTimerId = null;
    }
    lastFrameStamp = 0;
    if (latencyEl) latencyEl.textContent = translations[deps.getLang()].status_idle;
    if (hudFpsEl) hudFpsEl.textContent = "0 FPS";
    if (hudFrameEl) hudFrameEl.textContent = "0.00 ms";
    updateObjectsHud(engineRef);
  }

  function scheduleIdleReset(engineRef: CanvasEngine) {
    if (idleResetTimerId !== null) clearTimeout(idleResetTimerId);
    idleResetTimerId = window.setTimeout(() => {
      idleResetTimerId = null;
      if (!engineRef.hasTransientEffects()) {
        setIdleStatus(engineRef);
      }
    }, 650);
  }

  const engine = new CanvasEngine(canvasEl, textInput, {
    getLang: deps.getLang,
    getResolvedTheme: deps.getResolvedTheme,
    onObjectsChanged: () => updateObjectsHud(engine),
    onStatusIdle: () => setIdleStatus(engine),
    onStatusActive: (dtMs, pointerType) => {
      const now = performance.now();
      if (hudFrameEl) hudFrameEl.textContent = `${dtMs.toFixed(2)} ms`;
      if (hudFpsEl) {
        if (lastFrameStamp > 0) {
          const interval = Math.max(1, now - lastFrameStamp);
          hudFpsEl.textContent = `${Math.min(1000, Math.round(1000 / interval))} FPS`;
        } else {
          hudFpsEl.textContent = "60 FPS";
        }
      }
      lastFrameStamp = now;
      updateObjectsHud(engine);
      if (latencyEl) {
        const dict = translations[deps.getLang()];
        const count = engine.activeDirtyTiles.length;
        const unit = count === 1 ? dict.tile_unit_one : dict.tile_unit_many;
        const tileNote = engine.showDirtyTiles && count > 0 ? ` · ${count} ${unit}` : "";
        latencyEl.textContent = `${dtMs.toFixed(2)} ms (${localizePointerType(pointerType)}${tileNote})`;
      }
      if (!engine.hasTransientEffects()) {
        scheduleIdleReset(engine);
      }
    },
  });

  function updateToolSlider(immediate = false) {
    if (!toolTrack || !toolSliderPill) return;
    const activeBtn = toolTrack.querySelector<HTMLButtonElement>('.demo-tool[aria-pressed="true"]');
    if (!activeBtn) return;
    toolTrack.querySelectorAll<HTMLButtonElement>(".demo-tool").forEach((b) => {
      b.classList.remove("bg-[var(--accent)]");
    });
    const skipTransition = immediate || prefersReducedMotion();
    if (skipTransition) toolSliderPill.style.transition = "none";
    toolSliderPill.style.width = `${activeBtn.offsetWidth}px`;
    toolSliderPill.style.height = `${activeBtn.offsetHeight}px`;
    toolSliderPill.style.transform = `translate3d(${activeBtn.offsetLeft}px, ${activeBtn.offsetTop}px, 0)`;
    toolSliderPill.classList.remove("opacity-0");
    toolSliderPill.classList.add("opacity-100");
    if (skipTransition) {
      void toolSliderPill.offsetWidth;
      toolSliderPill.style.transition = "";
    }
  }

  function applyStrokeWidth(nextWidth: number) {
    const clamped = Math.max(1, Math.min(28, Math.round(nextWidth)));
    engine.activeStrokeWidth = clamped;
    if (widthRange) widthRange.value = String(clamped);
    if (widthValEl) widthValEl.textContent = `${clamped} px`;
    if (hudWidthEl) hudWidthEl.textContent = `${clamped} px`;
    document.querySelectorAll<HTMLButtonElement>(".width-preset-btn").forEach((btn) => {
      const preset = Number(btn.dataset.widthPreset || "0");
      const active = preset === clamped;
      btn.setAttribute("aria-pressed", String(active));
      btn.classList.toggle("bg-[var(--accent)]", active);
      btn.classList.toggle("text-white", active);
      btn.classList.toggle("font-semibold", active);
      btn.classList.toggle("text-[var(--text-secondary)]", !active);
      btn.classList.toggle("font-medium", !active);
    });
  }

  function syncFullscreenButtonLabels() {
    const dict = translations[deps.getLang()];
    if (fullscreenBtn) {
      fullscreenBtn.setAttribute("aria-pressed", String(demoFullscreen));
      fullscreenBtn.setAttribute(
        "title",
        demoFullscreen ? dict.demo_fullscreen_exit_title : dict.demo_fullscreen_title
      );
    }
    if (fullscreenLabelEl) {
      fullscreenLabelEl.textContent = demoFullscreen ? dict.demo_fullscreen_exit : dict.demo_fullscreen;
    }
    fsEnterIconEl?.classList.toggle("hidden", demoFullscreen);
    fsExitIconEl?.classList.toggle("hidden", !demoFullscreen);
  }

  function setFallbackDialogState(active: boolean) {
    if (!demoEl || active === dialogModeActive) return;
    dialogModeActive = active;
    const dict = translations[deps.getLang()];
    if (active) {
      demoEl.setAttribute("role", "dialog");
      demoEl.removeAttribute("aria-labelledby");
      demoEl.setAttribute("aria-modal", "true");
      demoEl.setAttribute("aria-label", dict.demo_fs_dialog_aria);
      savedSiblingInert = [];
      let cur: HTMLElement | null = demoEl;
      while (cur && cur.parentElement && cur.parentElement !== document.documentElement) {
        const parent = cur.parentElement;
        for (const sib of Array.from(parent.children)) {
          if (sib instanceof HTMLElement && sib !== cur && sib !== demoEl) {
            savedSiblingInert.push({ el: sib, prevInert: sib.inert });
            sib.inert = true;
          }
        }
        cur = parent;
      }
    } else {
      demoEl.setAttribute("role", "region");
      demoEl.setAttribute("aria-labelledby", "demo-title");
      demoEl.removeAttribute("aria-modal");
      demoEl.removeAttribute("aria-label");
      for (const { el, prevInert } of savedSiblingInert) {
        el.inert = prevInert;
      }
      savedSiblingInert = [];
    }
  }

  function enterDemoFullscreen() {
    if (!demoEl || demoFullscreen) return;
    const seq = ++fsSeq;
    demoEl.classList.add("demo-fs-fallback");
    document.body.classList.add("demo-fs-lock");
    demoFullscreen = true;
    setFallbackDialogState(true);
    syncFullscreenButtonLabels();
    announceStatus(translations[deps.getLang()].sr_fs_entered);
    requestAnimationFrame(() => {
      if (seq !== fsSeq) return;
      engine.fitCanvas();
      updateToolSlider(true);
    });
    if (typeof demoEl.requestFullscreen === "function") {
      try {
        const p = demoEl.requestFullscreen();
        if (p && typeof p.catch === "function") {
          p.catch(() => {
            // Keep dialog fallback active cleanly if native requestFullscreen is rejected
          });
        }
      } catch {
        // Fallback fullscreen + dialog mode already active above
      }
    }
  }

  function exitDemoFullscreen() {
    if (!demoEl || !demoFullscreen) return;
    const seq = ++fsSeq;
    const wasNative = document.fullscreenElement === demoEl;
    demoFullscreen = false;
    nativeFsActive = false;
    demoEl.classList.remove("demo-fs-fallback");
    document.body.classList.remove("demo-fs-lock");
    setFallbackDialogState(false);
    syncFullscreenButtonLabels();
    announceStatus(translations[deps.getLang()].sr_fs_exited);
    requestAnimationFrame(() => {
      if (seq !== fsSeq) return;
      engine.fitCanvas();
      updateToolSlider(true);
      fullscreenBtn?.focus();
    });
    if (wasNative && typeof document.exitFullscreen === "function") {
      try {
        const p = document.exitFullscreen();
        if (p && typeof p.catch === "function") p.catch(() => {});
      } catch {
        // Fallback cleanup already completed
      }
    }
  }

  function toggleDemoFullscreen() {
    if (demoFullscreen) exitDemoFullscreen();
    else enterDemoFullscreen();
  }

  function applyBoardMode() {
    if (!stageEl || !backdropEl || !boardLabelEl) return;
    const dict = translations[deps.getLang()];
    const keyMap: Record<BoardMode, keyof typeof dict> = {
      code: "board_code",
      whiteboard: "board_whiteboard",
      blackboard: "board_blackboard",
      dotgrid: "board_dotgrid",
    };
    const activeKey = keyMap[engine.boardMode];
    if (boardBtnLabelEl) {
      boardBtnLabelEl.setAttribute("data-i18n", activeKey);
      boardBtnLabelEl.textContent = dict[activeKey];
    }

    stageEl.classList.remove("bg-[#0b101b]", "bg-[#f8fafc]", "bg-[#0b0f17]", "bg-slate-50");
    stageEl.style.backgroundImage = "";
    stageEl.style.backgroundSize = "";

    if (engine.boardMode === "code") {
      stageEl.classList.add("bg-[#0b101b]");
      backdropEl.classList.remove("hidden");
      boardLabelEl.classList.add("hidden");
    } else if (engine.boardMode === "whiteboard") {
      stageEl.classList.add("bg-[#f8fafc]");
      backdropEl.classList.add("hidden");
      boardLabelEl.className = "pointer-events-none absolute inset-x-0 top-0 select-none p-5 font-mono text-xs font-medium text-slate-700";
      boardLabelEl.setAttribute("data-i18n", "board_label_whiteboard");
      boardLabelEl.textContent = dict.board_label_whiteboard;
    } else if (engine.boardMode === "blackboard") {
      stageEl.classList.add("bg-[#0b0f17]");
      backdropEl.classList.add("hidden");
      boardLabelEl.className = "pointer-events-none absolute inset-x-0 top-0 select-none p-5 font-mono text-xs font-medium text-slate-300";
      boardLabelEl.setAttribute("data-i18n", "board_label_blackboard");
      boardLabelEl.textContent = dict.board_label_blackboard;
    } else if (deps.getResolvedTheme() === "light") {
      stageEl.classList.add("bg-slate-50");
      stageEl.style.backgroundImage = "radial-gradient(rgba(15, 23, 42, 0.22) 1px, transparent 1px)";
      stageEl.style.backgroundSize = "20px 20px";
      backdropEl.classList.add("hidden");
      boardLabelEl.className = "pointer-events-none absolute inset-x-0 top-0 select-none p-5 font-mono text-xs font-medium text-slate-700";
      boardLabelEl.setAttribute("data-i18n", "board_label_dotgrid");
      boardLabelEl.textContent = dict.board_label_dotgrid;
    } else {
      stageEl.classList.add("bg-[#0b101b]");
      stageEl.style.backgroundImage = "radial-gradient(rgba(148, 163, 184, 0.3) 1px, transparent 1px)";
      stageEl.style.backgroundSize = "20px 20px";
      backdropEl.classList.add("hidden");
      boardLabelEl.className = "pointer-events-none absolute inset-x-0 top-0 select-none p-5 font-mono text-xs font-medium text-slate-300";
      boardLabelEl.setAttribute("data-i18n", "board_label_dotgrid");
      boardLabelEl.textContent = dict.board_label_dotgrid;
    }
  }

  function setToggleVisual(btn: HTMLButtonElement, active: boolean) {
    btn.setAttribute("aria-pressed", String(active));
    btn.classList.toggle("bg-[var(--accent-soft)]", active);
    btn.classList.toggle("text-[var(--accent-text)]", active);
    btn.classList.toggle("text-[var(--text-secondary)]", !active);
  }

  function selectToolButton(btn: HTMLButtonElement) {
    engine.commitPendingText();
    engine.activeTool = (btn.dataset.tool as ToolId) || "pen";
    document.querySelectorAll<HTMLButtonElement>(".demo-tool").forEach((b) => {
      const active = b === btn;
      b.setAttribute("aria-pressed", String(active));
      b.setAttribute("tabindex", active ? "0" : "-1");
      b.classList.remove("bg-[var(--accent)]");
      b.classList.toggle("text-white", active);
      b.classList.toggle("text-[var(--text-secondary)]", !active);
    });
    updateToolSlider(prefersReducedMotion());
    const labelText = btn.querySelector("span[data-i18n]")?.textContent?.trim() || engine.activeTool;
    announceStatus(`${translations[deps.getLang()].sr_tool_selected}: ${labelText}`);
    pushDemoKeyCap(labelText);
    btn.scrollIntoView({
      inline: "nearest",
      block: "nearest",
      behavior: prefersReducedMotion() ? "auto" : "smooth",
    });
  }

  document.querySelectorAll<HTMLButtonElement>(".demo-tool").forEach((btn) => {
    btn.addEventListener("click", () => {
      if (!canTriggerAction("demo-tool")) return;
      selectToolButton(btn);
    });
  });

  toolTrack?.addEventListener("keydown", (e) => {
    if (e.key !== "ArrowRight" && e.key !== "ArrowLeft" && e.key !== "Home" && e.key !== "End") return;
    const toolButtons = Array.from(toolTrack.querySelectorAll<HTMLButtonElement>(".demo-tool"));
    if (toolButtons.length === 0) return;
    const currentIdx = toolButtons.indexOf(document.activeElement as HTMLButtonElement);
    let nextIdx = currentIdx >= 0 ? currentIdx : toolButtons.findIndex((b) => b.getAttribute("aria-pressed") === "true");
    if (nextIdx < 0) nextIdx = 0;
    if (e.key === "ArrowRight") nextIdx = (nextIdx + 1) % toolButtons.length;
    else if (e.key === "ArrowLeft") nextIdx = (nextIdx - 1 + toolButtons.length) % toolButtons.length;
    else if (e.key === "Home") nextIdx = 0;
    else if (e.key === "End") nextIdx = toolButtons.length - 1;
    e.preventDefault();
    toolButtons[nextIdx].focus();
    selectToolButton(toolButtons[nextIdx]);
  });

  document.querySelectorAll<HTMLButtonElement>(".color-swatch-btn").forEach((btn) => {
    btn.addEventListener("click", () => {
      engine.activeColor = btn.dataset.color || "#4F7CFF";
      document.querySelectorAll<HTMLButtonElement>(".color-swatch-btn").forEach((b) => {
        b.setAttribute("aria-pressed", String(b === btn));
      });
      if (textInput && !textInput.classList.contains("hidden")) {
        textInput.style.color = engine.activeColor;
        textInput.focus();
      }
    });
  });

  boardBtn?.addEventListener("click", () => {
    if (!canTriggerAction("demo-board")) return;
    const idx = BOARD_MODES.indexOf(engine.boardMode);
    engine.boardMode = BOARD_MODES[(idx + 1) % BOARD_MODES.length];
    applyBoardMode();
    engine.renderAll();
    announceStatus(`${translations[deps.getLang()].sr_board_changed}: ${boardBtnLabelEl?.textContent || engine.boardMode}`);
  });

  tilesBtn?.addEventListener("click", () => {
    if (!canTriggerAction("demo-tiles")) return;
    engine.showDirtyTiles = !engine.showDirtyTiles;
    setToggleVisual(tilesBtn, engine.showDirtyTiles);
    engine.renderAll();
  });

  fillBtn?.addEventListener("click", () => {
    if (!canTriggerAction("demo-fill")) return;
    engine.shapeFilled = !engine.shapeFilled;
    setToggleVisual(fillBtn, engine.shapeFilled);
    engine.renderAll();
  });

  fontSelect?.addEventListener("change", () => {
    const val = fontSelect.value as import("../data/demo").DemoFontId;
    engine.setTextFont(val);
    if (textInput && !textInput.classList.contains("hidden")) {
      textInput.focus();
    }
  });

  textBoldBtn?.addEventListener("click", () => {
    if (!canTriggerAction("demo-text-bold")) return;
    const next = !engine.textBold;
    engine.setTextBold(next);
    setToggleVisual(textBoldBtn, next);
    if (textInput && !textInput.classList.contains("hidden")) {
      textInput.focus();
    }
  });

  textBackdropBtn?.addEventListener("click", () => {
    if (!canTriggerAction("demo-text-backdrop")) return;
    const next = !engine.textBackdrop;
    engine.setTextBackdrop(next);
    setToggleVisual(textBackdropBtn, next);
    if (textInput && !textInput.classList.contains("hidden")) {
      textInput.focus();
    }
  });

  rainbowBtn?.addEventListener("click", () => {
    if (!canTriggerAction("demo-rainbow")) return;
    engine.rainbowMode = !engine.rainbowMode;
    setToggleVisual(rainbowBtn, engine.rainbowMode);
  });

  ripplesBtn?.addEventListener("click", () => {
    if (!canTriggerAction("demo-ripples")) return;
    engine.ripplesEnabled = !engine.ripplesEnabled;
    setToggleVisual(ripplesBtn, engine.ripplesEnabled);
  });

  haloBtn?.addEventListener("click", () => {
    if (!canTriggerAction("demo-halo")) return;
    haloEnabled = !haloEnabled;
    setToggleVisual(haloBtn, haloEnabled);
    if (!haloEnabled) {
      haloRingEl?.classList.add("hidden");
    }
    pushDemoKeyCap("Ctrl+Shift+Alt+H", translations[deps.getLang()].demo_halo);
  });

  cameraBtn?.addEventListener("click", () => {
    if (!canTriggerAction("demo-camera")) return;
    cameraEnabled = !cameraEnabled;
    setToggleVisual(cameraBtn, cameraEnabled);
    cameraBubbleEl?.classList.toggle("hidden", !cameraEnabled);
    pushDemoKeyCap("Ctrl+Shift+Alt+V", translations[deps.getLang()].demo_camera);
  });

  cameraBubbleEl?.addEventListener("click", () => {
    if (!canTriggerAction("demo-camera-bubble")) return;
    for (const clsGroup of CAMERA_SHAPE_CLASSES) {
      clsGroup.forEach((cls) => cameraBubbleEl.classList.remove(cls));
    }
    cameraShapeIdx = (cameraShapeIdx + 1) % CAMERA_SHAPE_CLASSES.length;
    CAMERA_SHAPE_CLASSES[cameraShapeIdx].forEach((cls) => cameraBubbleEl.classList.add(cls));
    const shapeNames = ["Circle", "Square", "16:9"];
    pushDemoKeyCap(translations[deps.getLang()].demo_camera, shapeNames[cameraShapeIdx]);
  });

  keycastBtn?.addEventListener("click", () => {
    if (!canTriggerAction("demo-keycast")) return;
    keycastEnabled = !keycastEnabled;
    setToggleVisual(keycastBtn, keycastEnabled);
    syncKeyCastUi();
    if (keycastEnabled) {
      pushDemoKeyCap("Ctrl+Shift+Alt+K", kcStyleLabel(keycastStyle));
    } else if (keycastHudEl) {
      lastKcEntry = null;
      keycastHudEl.replaceChildren();
    }
  });

  keycastStyleBtns.forEach((btn) => {
    btn.addEventListener("click", () => {
      const next = btn.getAttribute("data-kc-style") as KeyCastStyleId | null;
      if (!next) return;
      keycastStyle = next;
      keycastHudEl?.replaceChildren();
      lastKcEntry = null;
      syncKeyCastUi();
      pushDemoKeyCap("Ctrl+Shift+Alt+K", kcStyleLabel(keycastStyle));
    });
  });

  keycastPosBtn?.addEventListener("click", () => {
    keycastPosIdx = (keycastPosIdx + 1) % KEYCAST_POSITIONS.length;
    syncKeyCastUi();
    const pos = KEYCAST_POSITIONS[keycastPosIdx] ?? "bottom-center";
    pushDemoKeyCap("Ctrl+Shift+Alt+K", kcPosLabel(pos));
  });

  keycastSymbolsBtn?.addEventListener("click", () => {
    keycastCompactSymbols = !keycastCompactSymbols;
    keycastHudEl?.replaceChildren();
    lastKcEntry = null;
    syncKeyCastUi();
    pushDemoKeyCap("Ctrl+Shift+Alt+K", kcStyleLabel(keycastStyle));
  });

  timerBtn?.addEventListener("click", () => {
    if (!canTriggerAction("demo-timer")) return;
    engine.timerActive = !engine.timerActive;
    if (engine.timerActive) {
      engine.timerRemainingSecs = 900;
      if (timerIntervalId === null) {
        timerIntervalId = window.setInterval(() => {
          if (engine.timerRemainingSecs > 1) {
            engine.timerRemainingSecs -= 1;
            engine.renderAll();
          } else {
            engine.timerRemainingSecs = 0;
            if (timerIntervalId !== null) {
              clearInterval(timerIntervalId);
              timerIntervalId = null;
            }
            engine.renderAll();
            announceStatus(translations[deps.getLang()].sr_timer_done);
          }
        }, 1000);
      }
    } else if (timerIntervalId !== null) {
      clearInterval(timerIntervalId);
      timerIntervalId = null;
    }
    setToggleVisual(timerBtn, engine.timerActive);
    engine.renderAll();
  });

  document.getElementById("demo-undo")?.addEventListener("click", () => {
    if (!canTriggerAction("demo-undo")) return;
    engine.undoLast();
    pushDemoKeyCap("Ctrl+Z");
    announceStatus(translations[deps.getLang()].sr_undo_done);
  });

  document.getElementById("demo-clear")?.addEventListener("click", () => {
    if (!canTriggerAction("demo-clear")) return;
    engine.clearAll();
    pushDemoKeyCap("Ctrl+Shift+X");
    announceStatus(translations[deps.getLang()].sr_canvas_cleared);
  });

  fullscreenBtn?.addEventListener("click", () => {
    if (!canTriggerAction("demo-fullscreen")) return;
    toggleDemoFullscreen();
  });

  document.addEventListener("fullscreenchange", () => {
    const seq = ++fsSeq;
    const fsNow = document.fullscreenElement === demoEl;
    if (fsNow) {
      nativeFsActive = true;
      demoFullscreen = true;
      setFallbackDialogState(false);
      demoEl?.classList.remove("demo-fs-fallback");
      document.body.classList.remove("demo-fs-lock");
    } else if (nativeFsActive) {
      nativeFsActive = false;
      demoFullscreen = false;
      setFallbackDialogState(false);
      demoEl?.classList.remove("demo-fs-fallback");
      document.body.classList.remove("demo-fs-lock");
      announceStatus(translations[deps.getLang()].sr_fs_exited);
      fullscreenBtn?.focus();
    }
    syncFullscreenButtonLabels();
    requestAnimationFrame(() => {
      if (seq !== fsSeq) return;
      engine.fitCanvas();
      updateToolSlider(true);
    });
  });

  widthRange?.addEventListener("input", () => applyStrokeWidth(Number(widthRange.value)));
  document.querySelectorAll<HTMLButtonElement>(".width-preset-btn").forEach((btn) => {
    btn.addEventListener("click", () => applyStrokeWidth(Number(btn.dataset.widthPreset || "4")));
  });
  widthDecBtn?.addEventListener("click", () => applyStrokeWidth(engine.activeStrokeWidth - 1));
  widthIncBtn?.addEventListener("click", () => applyStrokeWidth(engine.activeStrokeWidth + 1));

  const isTextStyleControl = (target: EventTarget | null): boolean =>
    target instanceof Element &&
    target.closest(".color-swatch-btn, #demo-font, #demo-text-bold, #demo-text-backdrop") !== null;

  textInput?.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      engine.commitPendingText();
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      engine.cancelPendingText();
    } else if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "b") {
      e.preventDefault();
      e.stopPropagation();
      const next = !engine.textBold;
      engine.setTextBold(next);
      if (textBoldBtn) setToggleVisual(textBoldBtn, next);
    } else if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "k") {
      e.preventDefault();
      e.stopPropagation();
      const next = !engine.textBackdrop;
      engine.setTextBackdrop(next);
      if (textBackdropBtn) setToggleVisual(textBackdropBtn, next);
    }
  });
  // Safari does not focus buttons on click, so relatedTarget is null there and
  // the blur guard below cannot see them. Keep the focus in the text input.
  document
    .querySelectorAll<HTMLElement>(".color-swatch-btn, #demo-text-bold, #demo-text-backdrop")
    .forEach((control) => {
      control.addEventListener("mousedown", (e) => {
        if (textInput && !textInput.classList.contains("hidden")) e.preventDefault();
      });
    });

  textInput?.addEventListener("blur", (e) => {
    if (isTextStyleControl(e.relatedTarget)) return;
    engine.commitPendingText();
  });

  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && deps.isMobileMenuOpen()) {
      e.preventDefault();
      deps.closeMobileMenu();
      return;
    }
    if (e.key === "Escape" && demoFullscreen) {
      e.preventDefault();
      exitDemoFullscreen();
      return;
    }
    if (e.key === "Tab" && demoFullscreen && demoEl && dialogModeActive) {
      const focusables = Array.from(
        demoEl.querySelectorAll<HTMLElement>(
          'button:not([disabled]):not([tabindex="-1"]), input:not([disabled]):not(.hidden), [tabindex="0"]'
        )
      ).filter((el) => el.offsetParent !== null);
      if (focusables.length > 0) {
        const first = focusables[0];
        const last = focusables[focusables.length - 1];
        if (e.shiftKey && (document.activeElement === first || !demoEl.contains(document.activeElement))) {
          e.preventDefault();
          last.focus();
          return;
        }
        if (!e.shiftKey && document.activeElement === last) {
          e.preventDefault();
          first.focus();
          return;
        }
      }
    }

    // WCAG 2.1.4 Character Key Shortcuts: only activate demo shortcuts while focus is inside #demo or fullscreen
    const focusInDemo = Boolean(demoFullscreen || (demoEl && demoEl.contains(document.activeElement)));
    if (!focusInDemo) return;

    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && e.key.toLowerCase() === "z") {
      if (document.activeElement === textInput && textInput?.value) return;
      e.preventDefault();
      engine.undoLast();
      pushDemoKeyCap("Ctrl+Z");
      announceStatus(translations[deps.getLang()].sr_undo_done);
      return;
    }
    if (document.activeElement === textInput) return;

    const tag = (document.activeElement as HTMLElement | null)?.tagName;
    if (tag === "INPUT" && document.activeElement !== widthRange) return;
    if (tag === "TEXTAREA" || tag === "SELECT") return;

    const altGr = typeof e.getModifierState === "function" && e.getModifierState("AltGraph");
    const cleanMods = !(e.ctrlKey || e.metaKey || e.altKey) || altGr;
    if (cleanMods && e.key === "[") {
      e.preventDefault();
      applyStrokeWidth(engine.activeStrokeWidth - 1);
      pushDemoKeyCap("[");
      return;
    }
    if (cleanMods && e.key === "]") {
      e.preventDefault();
      applyStrokeWidth(engine.activeStrokeWidth + 1);
      pushDemoKeyCap("]");
      return;
    }
    if (
      !(e.ctrlKey || e.metaKey || e.altKey || e.shiftKey) &&
      e.key.toLowerCase() === "f" &&
      document.activeElement !== widthRange
    ) {
      e.preventDefault();
      pushDemoKeyCap("F");
      toggleDemoFullscreen();
    }
  });

  function relPos(e: PointerEvent): Point {
    const rect = canvasEl.getBoundingClientRect();
    return { x: e.clientX - rect.left, y: e.clientY - rect.top, p: e.pressure > 0 ? e.pressure : 0.6 };
  }

  canvasEl.addEventListener("dblclick", (e) => {
    if (engine.activeTool === "step" || engine.activeTool === "text") e.preventDefault();
  });

  canvasEl.addEventListener("contextmenu", (e) => {
    if (!keycastEnabled) return;
    e.preventDefault();
    pushDemoKeyCap("Right Click");
  });

  canvasEl.addEventListener(
    "wheel",
    (e) => {
      if (!keycastEnabled || Math.abs(e.deltaY) < 1) return;
      pushDemoKeyCap(e.deltaY < 0 ? "Wheel \u2191" : "Wheel \u2193");
    },
    { passive: true },
  );

  canvasEl.addEventListener("pointerdown", (e) => {
    if (!e.isPrimary) return;
    if (e.button !== 0 && e.pointerType === "mouse") return;
    const pos = relPos(e);
    const now = performance.now();

    engine.emitClickRipple(pos);
    pushDemoKeyCap("Click");

    if (engine.activeTool === "text") {
      e.preventDefault();
      if (now - lastTextOpen.time < 220 && Math.hypot(pos.x - lastTextOpen.x, pos.y - lastTextOpen.y) < 16) return;
      lastTextOpen = { time: now, x: pos.x, y: pos.y };
      engine.openTextInputAt(pos.x, pos.y);
      return;
    }
    engine.commitPendingText();

    if (engine.activeTool === "step") {
      if (now - lastStepPlace.time < 220 && Math.hypot(pos.x - lastStepPlace.x, pos.y - lastStepPlace.y) < 16) return;
      lastStepPlace = { time: now, x: pos.x, y: pos.y };
      const item: DrawItem = {
        kind: "step",
        color: engine.activeColor,
        width: engine.activeStrokeWidth,
        x: pos.x,
        y: pos.y,
        num: engine.nextStepNumber(),
      };
      engine.items.push(item);
      engine.updateDirtyTilesForBBox(engine.computeItemBBox(item));
      engine.renderAll();
      engine.hooks.onStatusActive(performance.now() - now, e.pointerType);
      return;
    }

    try {
      canvasEl.setPointerCapture(e.pointerId);
    } catch {
      /* ignore synthetic or detached pointer capture failures */
    }
    engine.startStroke(pos, e.pointerType);
  });

  // Keyboard drawing (WCAG 2.1.1): arrows move a virtual pen, Space/Enter puts it down or lifts it.
  const kb = { x: 0, y: 0, active: false, down: false };
  const KB_STEP = 12;
  function kbPos(): Point {
    return { x: kb.x, y: kb.y, p: 0.6 };
  }
  canvasEl.addEventListener("focus", () => {
    if (!kb.active) {
      const rect = canvasEl.getBoundingClientRect();
      kb.x = rect.width / 2;
      kb.y = rect.height / 2;
      kb.active = true;
    }
  });
  canvasEl.addEventListener("blur", () => {
    if (kb.down) {
      engine.cancelStroke();
      kb.down = false;
    }
  });
  canvasEl.addEventListener("keydown", (e) => {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const rect = canvasEl.getBoundingClientRect();
    const step = e.shiftKey ? KB_STEP * 4 : KB_STEP;
    let dx = 0;
    let dy = 0;
    if (e.key === "ArrowLeft") dx = -step;
    else if (e.key === "ArrowRight") dx = step;
    else if (e.key === "ArrowUp") dy = -step;
    else if (e.key === "ArrowDown") dy = step;
    if (dx !== 0 || dy !== 0) {
      e.preventDefault();
      kb.x = Math.min(Math.max(kb.x + dx, 0), rect.width);
      kb.y = Math.min(Math.max(kb.y + dy, 0), rect.height);
      if (kb.down) engine.moveStroke(kbPos(), "keyboard");
      return;
    }
    if (e.key === "Escape" && kb.down) {
      e.preventDefault();
      e.stopPropagation();
      engine.cancelStroke();
      kb.down = false;
      return;
    }
    if (e.key !== " " && e.key !== "Enter") return;
    e.preventDefault();
    const lang = translations[deps.getLang()];
    if (engine.activeTool === "text") {
      engine.openTextInputAt(kb.x, kb.y);
      return;
    }
    if (engine.activeTool === "step") {
      const item: DrawItem = {
        kind: "step",
        color: engine.activeColor,
        width: engine.activeStrokeWidth,
        x: kb.x,
        y: kb.y,
        num: engine.nextStepNumber(),
      };
      engine.items.push(item);
      engine.updateDirtyTilesForBBox(engine.computeItemBBox(item));
      engine.renderAll();
      announceStatus(lang.sr_kb_placed);
      return;
    }
    if (kb.down) {
      engine.finishStroke(kbPos(), "keyboard");
      kb.down = false;
      announceStatus(lang.sr_kb_pen_up);
    } else {
      engine.commitPendingText();
      engine.startStroke(kbPos(), "keyboard");
      kb.down = true;
      announceStatus(lang.sr_kb_pen_down);
    }
  });

  canvasEl.addEventListener("pointermove", (e) => {
    if (!e.isPrimary || !engine.drawing) return;
    engine.moveStroke(relPos(e), e.pointerType);
  });

  stageEl?.addEventListener("pointermove", (e) => {
    if (!haloEnabled || !haloRingEl) return;
    const rect = stageEl.getBoundingClientRect();
    const x = e.clientX - rect.left - 28;
    const y = e.clientY - rect.top - 28;
    haloRingEl.classList.remove("hidden");
    haloRingEl.style.transform = `translate3d(${x.toFixed(1)}px, ${y.toFixed(1)}px, 0)`;
  });

  stageEl?.addEventListener("pointerleave", () => {
    haloRingEl?.classList.add("hidden");
  });

  canvasEl.addEventListener("pointerup", (e) => {
    if (!e.isPrimary) return;
    try {
      if (canvasEl.hasPointerCapture?.(e.pointerId)) {
        canvasEl.releasePointerCapture(e.pointerId);
      }
    } catch {
      /* ignore */
    }
    engine.finishStroke(relPos(e), e.pointerType);
  });

  canvasEl.addEventListener("pointercancel", (e) => {
    if (!e.isPrimary) return;
    try {
      if (canvasEl.hasPointerCapture?.(e.pointerId)) {
        canvasEl.releasePointerCapture(e.pointerId);
      }
    } catch {
      /* ignore */
    }
    engine.cancelStroke();
  });

  canvasEl.addEventListener("lostpointercapture", () => {
    if (engine.drawing) {
      engine.cancelStroke();
    }
  });

  let resizeRafId: number | null = null;
  window.addEventListener("resize", () => {
    if (resizeRafId !== null) return;
    resizeRafId = requestAnimationFrame(() => {
      resizeRafId = null;
      engine.fitCanvas();
      updateToolSlider(true);
    });
  });

  if (toolTrack && typeof ResizeObserver !== "undefined") {
    new ResizeObserver(() => updateToolSlider(true)).observe(toolTrack);
  }
  if (stageEl && typeof ResizeObserver !== "undefined") {
    new ResizeObserver(() => {
      engine.fitCanvas();
      updateToolSlider(true);
    }).observe(stageEl);
  }
  document.fonts?.ready.then(() => updateToolSlider(true));

  applyStrokeWidth(4);
  applyBoardMode();
  syncKeyCastUi();
  syncFullscreenButtonLabels();
  engine.fitCanvas();
  requestAnimationFrame(() => updateToolSlider(true));

  return {
    syncThemeAndLang: () => {
      if (!engine.hasTransientEffects() && latencyEl) {
        latencyEl.textContent = translations[deps.getLang()].status_idle;
      }
      if (dialogModeActive && demoEl) {
        demoEl.setAttribute("aria-label", translations[deps.getLang()].demo_fs_dialog_aria);
      }
      updateObjectsHud(engine);
      applyBoardMode();
      syncKeyCastUi();
      syncFullscreenButtonLabels();
      engine.renderAll();
      requestAnimationFrame(() => updateToolSlider(true));
    },
  };
}
