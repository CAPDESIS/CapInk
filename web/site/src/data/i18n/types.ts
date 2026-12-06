import type { en } from "./en";

export type Lang = "en" | "es";
export type ThemePref = "system" | "light" | "dark";
export type TranslationKey = keyof typeof en;
export type TranslationDict = Record<TranslationKey, string>;
