import type { TranslationKey } from "./i18n";

export interface FeatureItem {
  id: string;
  icon: "pen" | "keycast" | "camera" | "redact" | "laser" | "text" | "board" | "timer";
  titleKey: TranslationKey;
  descKey: TranslationKey;
}

export const FEATURES: readonly FeatureItem[] = [
  {
    id: "drawing",
    icon: "pen",
    titleKey: "feat1_title",
    descKey: "feat1_desc",
  },
  {
    id: "keycast",
    icon: "keycast",
    titleKey: "feat2_title",
    descKey: "feat2_desc",
  },
  {
    id: "presenter",
    icon: "camera",
    titleKey: "feat3_title",
    descKey: "feat3_desc",
  },
  {
    id: "privacy",
    icon: "redact",
    titleKey: "feat4_title",
    descKey: "feat4_desc",
  },
  {
    id: "focus",
    icon: "laser",
    titleKey: "feat5_title",
    descKey: "feat5_desc",
  },
  {
    id: "text",
    icon: "text",
    titleKey: "feat6_title",
    descKey: "feat6_desc",
  },
  {
    id: "boards",
    icon: "board",
    titleKey: "feat7_title",
    descKey: "feat7_desc",
  },
  {
    id: "stealth",
    icon: "timer",
    titleKey: "feat8_title",
    descKey: "feat8_desc",
  },
];
