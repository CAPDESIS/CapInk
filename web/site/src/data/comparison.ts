import type { TranslationKey } from "./i18n";

export interface CompetitorColumn {
  id: string;
  name: string;
  highlight?: boolean;
  sublabel?: TranslationKey;
}

export interface ComparisonRow {
  featureKey: TranslationKey;
  cells: Record<string, TranslationKey>;
}

export const COMPETITORS: readonly CompetitorColumn[] = [
  { id: "capink", name: "CapInk", highlight: true, sublabel: "compare_capink_tag" },
  { id: "epic", name: "Epic Pen Pro" },
  { id: "zoomit", name: "ZoomIt" },
  { id: "presentify", name: "Presentify" },
  { id: "screenbrush", name: "ScreenBrush" },
  { id: "cursorpro", name: "Cursor Pro" },
  { id: "ppink", name: "ppInk / gInk" },
  { id: "flameshot", name: "Flameshot" },
  { id: "gromit", name: "Gromit-MPX" },
];

export const COMPARISON_ROWS: readonly ComparisonRow[] = [
  {
    featureKey: "compare_row_license",
    cells: {
      capink: "cmp_capink_license",
      epic: "cmp_epic_license",
      zoomit: "cmp_zoomit_license",
      presentify: "cmp_presentify_license",
      screenbrush: "cmp_screenbrush_license",
      cursorpro: "cmp_cursorpro_license",
      ppink: "cmp_ppink_license",
      flameshot: "cmp_flameshot_license",
      gromit: "cmp_gromit_license",
    },
  },
  {
    featureKey: "compare_row_hw",
    cells: {
      capink: "cmp_capink_hw",
      epic: "cmp_epic_hw",
      zoomit: "cmp_zoomit_hw",
      presentify: "cmp_presentify_hw",
      screenbrush: "cmp_screenbrush_hw",
      cursorpro: "cmp_cursorpro_hw",
      ppink: "cmp_ppink_hw",
      flameshot: "cmp_flameshot_hw",
      gromit: "cmp_gromit_hw",
    },
  },
  {
    featureKey: "compare_row_tiles",
    cells: {
      capink: "cmp_capink_tiles",
      epic: "cmp_epic_tiles",
      zoomit: "cmp_zoomit_tiles",
      presentify: "cmp_presentify_tiles",
      screenbrush: "cmp_screenbrush_tiles",
      cursorpro: "cmp_cursorpro_tiles",
      ppink: "cmp_ppink_tiles",
      flameshot: "cmp_flameshot_tiles",
      gromit: "cmp_gromit_tiles",
    },
  },
  {
    featureKey: "compare_row_superset",
    cells: {
      capink: "cmp_capink_superset",
      epic: "cmp_epic_superset",
      zoomit: "cmp_zoomit_superset",
      presentify: "cmp_presentify_superset",
      screenbrush: "cmp_screenbrush_superset",
      cursorpro: "cmp_cursorpro_superset",
      ppink: "cmp_ppink_superset",
      flameshot: "cmp_flameshot_superset",
      gromit: "cmp_gromit_superset",
    },
  },
  {
    featureKey: "compare_row_ripples",
    cells: {
      capink: "cmp_capink_ripples",
      epic: "cmp_epic_ripples",
      zoomit: "cmp_zoomit_ripples",
      presentify: "cmp_presentify_ripples",
      screenbrush: "cmp_screenbrush_ripples",
      cursorpro: "cmp_cursorpro_ripples",
      ppink: "cmp_ppink_ripples",
      flameshot: "cmp_flameshot_ripples",
      gromit: "cmp_gromit_ripples",
    },
  },
  {
    featureKey: "compare_row_stylus",
    cells: {
      capink: "cmp_capink_stylus",
      epic: "cmp_epic_stylus",
      zoomit: "cmp_zoomit_stylus",
      presentify: "cmp_presentify_stylus",
      screenbrush: "cmp_screenbrush_stylus",
      cursorpro: "cmp_cursorpro_stylus",
      ppink: "cmp_ppink_stylus",
      flameshot: "cmp_flameshot_stylus",
      gromit: "cmp_gromit_stylus",
    },
  },
  {
    featureKey: "compare_row_monitor",
    cells: {
      capink: "cmp_capink_monitor",
      epic: "cmp_epic_monitor",
      zoomit: "cmp_zoomit_monitor",
      presentify: "cmp_presentify_monitor",
      screenbrush: "cmp_screenbrush_monitor",
      cursorpro: "cmp_cursorpro_monitor",
      ppink: "cmp_ppink_monitor",
      flameshot: "cmp_flameshot_monitor",
      gromit: "cmp_gromit_monitor",
    },
  },
  {
    featureKey: "compare_row_obs",
    cells: {
      capink: "cmp_capink_obs",
      epic: "cmp_epic_obs",
      zoomit: "cmp_zoomit_obs",
      presentify: "cmp_presentify_obs",
      screenbrush: "cmp_screenbrush_obs",
      cursorpro: "cmp_cursorpro_obs",
      ppink: "cmp_ppink_obs",
      flameshot: "cmp_flameshot_obs",
      gromit: "cmp_gromit_obs",
    },
  },
  {
    featureKey: "compare_row_auto",
    cells: {
      capink: "cmp_capink_auto",
      epic: "cmp_epic_auto",
      zoomit: "cmp_zoomit_auto",
      presentify: "cmp_presentify_auto",
      screenbrush: "cmp_screenbrush_auto",
      cursorpro: "cmp_cursorpro_auto",
      ppink: "cmp_ppink_auto",
      flameshot: "cmp_flameshot_auto",
      gromit: "cmp_gromit_auto",
    },
  },
  {
    featureKey: "compare_row_ai",
    cells: {
      capink: "cmp_capink_ai",
      epic: "cmp_epic_ai",
      zoomit: "cmp_zoomit_ai",
      presentify: "cmp_presentify_ai",
      screenbrush: "cmp_screenbrush_ai",
      cursorpro: "cmp_cursorpro_ai",
      ppink: "cmp_ppink_ai",
      flameshot: "cmp_flameshot_ai",
      gromit: "cmp_gromit_ai",
    },
  },
];
