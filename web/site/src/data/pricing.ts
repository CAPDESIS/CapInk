import { SITE } from "./site";
import type { TranslationKey } from "./i18n";

export interface PricingTier {
  id: string;
  featured: boolean;
  nameKey: TranslationKey;
  badgeKey?: TranslationKey;
  priceKey: TranslationKey;
  unitKey: TranslationKey;
  descKey: TranslationKey;
  listLeadKey: TranslationKey;
  features: readonly TranslationKey[];
  ctaKey: TranslationKey;
  href: string;
}

export const PRICING_TIERS: readonly PricingTier[] = [
  {
    id: "oss",
    featured: true,
    nameKey: "tier1_name",
    priceKey: "tier1_price",
    unitKey: "tier1_price_unit",
    descKey: "tier1_desc",
    listLeadKey: "tier1_list_lead",
    features: ["tier1_f1", "tier1_f2", "tier1_f3", "tier1_f4"],
    ctaKey: "tier1_cta",
    href: SITE.releasesUrl,
  },
  {
    id: "pro",
    featured: false,
    nameKey: "tier2_name",
    badgeKey: "tier2_badge",
    priceKey: "tier2_price",
    unitKey: "tier2_price_unit",
    descKey: "tier2_desc",
    listLeadKey: "tier2_list_lead",
    features: ["tier2_f1", "tier2_f2", "tier2_f3", "tier2_f4"],
    ctaKey: "tier2_cta",
    href: SITE.sponsorUrl,
  },
];
