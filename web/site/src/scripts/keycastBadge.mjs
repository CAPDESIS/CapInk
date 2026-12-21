// KeyCast repeat-badge (x2..xN) color tokens and Tailwind class strings.
// Cobalt #2563EB matches native ToolbarPalette::active_accent and keeps white 10px text
// at 5.17:1 (>= 4.5:1 WCAG 2.1 AA), whereas the previous #4F7CFF was only 3.71:1.
export const KEYCAST_REPEAT_BADGE_BG = "#2563EB";
export const KEYCAST_REPEAT_BADGE_FG = "#FFFFFF";
export const KEYCAST_REPEAT_BADGE_CLASS =
  "ml-1 rounded-full bg-[#2563EB] px-1.5 py-0.5 font-mono text-[10px] font-bold text-white";
export const KEYCAST_REPEAT_BADGE_CONTRAST_CLASS =
  "ml-1 rounded-full bg-white px-1.5 py-0.5 font-mono text-[10px] font-extrabold text-black";
