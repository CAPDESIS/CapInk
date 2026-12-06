import { en } from "./en";
import { es } from "./es";
import type { Lang, TranslationDict, TranslationKey } from "./types";

export const translations: Record<Lang, TranslationDict> = {
  en,
  es,
};

export type { Lang, ThemePref, TranslationDict, TranslationKey } from "./types";
