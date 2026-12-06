import type { TranslationKey } from "./i18n";

export interface EngineeringStat {
  valKey: TranslationKey;
  lblKey: TranslationKey;
}

export interface EngineeringTabItem {
  id: "arch" | "bench" | "sec" | "plat";
  labelKey: TranslationKey;
  rows: readonly { titleKey: TranslationKey; descKey: TranslationKey }[];
}

export const ENGINEERING_STATS: readonly EngineeringStat[] = [
  { valKey: "eng_stat1_val", lblKey: "eng_stat1_lbl" },
  { valKey: "eng_stat2_val", lblKey: "eng_stat2_lbl" },
  { valKey: "eng_stat3_val", lblKey: "eng_stat3_lbl" },
  { valKey: "eng_stat4_val", lblKey: "eng_stat4_lbl" },
];

export const ENGINEERING_TABS: readonly EngineeringTabItem[] = [
  {
    id: "arch",
    labelKey: "eng_tab_arch",
    rows: [
      { titleKey: "eng_arch_1_t", descKey: "eng_arch_1_d" },
      { titleKey: "eng_arch_2_t", descKey: "eng_arch_2_d" },
      { titleKey: "eng_arch_3_t", descKey: "eng_arch_3_d" },
    ],
  },
  {
    id: "bench",
    labelKey: "eng_tab_bench",
    rows: [
      { titleKey: "eng_bench_1_t", descKey: "eng_bench_1_d" },
      { titleKey: "eng_bench_2_t", descKey: "eng_bench_2_d" },
      { titleKey: "eng_bench_3_t", descKey: "eng_bench_3_d" },
    ],
  },
  {
    id: "sec",
    labelKey: "eng_tab_sec",
    rows: [
      { titleKey: "eng_sec_1_t", descKey: "eng_sec_1_d" },
      { titleKey: "eng_sec_2_t", descKey: "eng_sec_2_d" },
      { titleKey: "eng_sec_3_t", descKey: "eng_sec_3_d" },
    ],
  },
  {
    id: "plat",
    labelKey: "eng_tab_plat",
    rows: [
      { titleKey: "eng_plat_1_t", descKey: "eng_plat_1_d" },
      { titleKey: "eng_plat_2_t", descKey: "eng_plat_2_d" },
      { titleKey: "eng_plat_3_t", descKey: "eng_plat_3_d" },
    ],
  },
];
