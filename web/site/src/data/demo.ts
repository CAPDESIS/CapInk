import type { TranslationKey } from "./i18n";

export type ToolId =
  | "pen"
  | "highlighter"
  | "eraser"
  | "arrow"
  | "rect"
  | "text"
  | "step"
  | "laser"
  | "redact";

export interface DemoToolDef {
  id: ToolId;
  icon: ToolId;
  labelKey: TranslationKey;
  titleKey: TranslationKey;
  active?: boolean;
}

export interface DemoSwatchDef {
  color: string;
  labelKey: TranslationKey;
  active?: boolean;
}

export interface WidthPresetDef {
  label: "XS" | "S" | "M" | "L" | "XL";
  width: number;
  labelKey: TranslationKey;
  active?: boolean;
}

export const DEMO_TOOLS: readonly DemoToolDef[] = [
  { id: "pen", icon: "pen", labelKey: "tool_pen", titleKey: "tool_pen_title", active: true },
  { id: "highlighter", icon: "highlighter", labelKey: "tool_highlighter", titleKey: "tool_highlighter_title" },
  { id: "eraser", icon: "eraser", labelKey: "tool_eraser", titleKey: "tool_eraser_title" },
  { id: "arrow", icon: "arrow", labelKey: "tool_arrow", titleKey: "tool_arrow_title" },
  { id: "rect", icon: "rect", labelKey: "tool_rect", titleKey: "tool_rect_title" },
  { id: "text", icon: "text", labelKey: "tool_text", titleKey: "tool_text_title" },
  { id: "step", icon: "step", labelKey: "tool_step", titleKey: "tool_step_title" },
  { id: "laser", icon: "laser", labelKey: "tool_laser", titleKey: "tool_laser_title" },
  { id: "redact", icon: "redact", labelKey: "tool_redact", titleKey: "tool_redact_title" },
];

export const DEMO_SWATCHES: readonly DemoSwatchDef[] = [
  { color: "#4F7CFF", labelKey: "color_blue", active: true },
  { color: "#FF5C5C", labelKey: "color_red" },
  { color: "#FFB020", labelKey: "color_amber" },
  { color: "#22C55E", labelKey: "color_green" },
  { color: "#A855F7", labelKey: "color_purple" },
  { color: "#22D3EE", labelKey: "color_cyan" },
];

export const WIDTH_PRESETS: readonly WidthPresetDef[] = [
  { label: "XS", width: 2, labelKey: "demo_width_xs_aria" },
  { label: "S", width: 4, labelKey: "demo_width_s_aria", active: true },
  { label: "M", width: 8, labelKey: "demo_width_m_aria" },
  { label: "L", width: 14, labelKey: "demo_width_l_aria" },
  { label: "XL", width: 24, labelKey: "demo_width_xl_aria" },
];

export type DemoFontId = "sans" | "mono" | "serif" | "hand" | "impact";

export interface DemoFontDef {
  id: DemoFontId;
  label: string;
  stack: string;
}

export const DEMO_FONTS: readonly DemoFontDef[] = [
  {
    id: "sans",
    label: "Segoe UI / Sans",
    stack: '"Segoe UI", Inter, ui-sans-serif, system-ui, sans-serif',
  },
  {
    id: "mono",
    label: "Consolas / Mono",
    stack: '"Cascadia Code", Consolas, ui-monospace, SFMono-Regular, Menlo, monospace',
  },
  {
    id: "serif",
    label: "Georgia / Serif",
    stack: 'Georgia, "Times New Roman", ui-serif, serif',
  },
  {
    id: "hand",
    label: "Segoe Print / Hand",
    stack: '"Segoe Print", "Comic Sans MS", cursive',
  },
  {
    id: "impact",
    label: "Impact / Display",
    stack: 'Impact, "Arial Black", sans-serif',
  },
];
