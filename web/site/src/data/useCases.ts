import type { TranslationKey } from "./i18n";

export interface UseCaseItem {
  id: string;
  icon: "graduation" | "code" | "video" | "presentation";
  tagKey: TranslationKey;
  titleKey: TranslationKey;
  descKey: TranslationKey;
}

export const USE_CASES: readonly UseCaseItem[] = [
  {
    id: "teaching",
    icon: "graduation",
    tagKey: "uc1_tag",
    titleKey: "uc1_title",
    descKey: "uc1_desc",
  },
  {
    id: "demos",
    icon: "presentation",
    tagKey: "uc2_tag",
    titleKey: "uc2_title",
    descKey: "uc2_desc",
  },
  {
    id: "streaming",
    icon: "video",
    tagKey: "uc3_tag",
    titleKey: "uc3_title",
    descKey: "uc3_desc",
  },
  {
    id: "coding",
    icon: "code",
    tagKey: "uc4_tag",
    titleKey: "uc4_title",
    descKey: "uc4_desc",
  },
];
