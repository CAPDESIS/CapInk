import type { TranslationKey } from "./i18n";

export interface FeatureItem {
  id: string;
  icon: "pen" | "layers" | "monitor" | "cpu";
  titleKey: TranslationKey;
  descKey: TranslationKey;
}

export const FEATURES: readonly FeatureItem[] = [
  {
    id: "stylus",
    icon: "pen",
    titleKey: "feat1_title",
    descKey: "feat1_desc",
  },
  {
    id: "stealth",
    icon: "layers",
    titleKey: "feat2_title",
    descKey: "feat2_desc",
  },
  {
    id: "workspace",
    icon: "monitor",
    titleKey: "feat3_title",
    descKey: "feat3_desc",
  },
  {
    id: "efficiency",
    icon: "cpu",
    titleKey: "feat4_title",
    descKey: "feat4_desc",
  },
];
