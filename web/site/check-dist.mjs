// Asserts served-HTML contracts for accessibility/SEO regressions. Run after `astro build`.
import fs from "node:fs";
import assert from "node:assert/strict";
import "./check-touch-targets.mjs";

const html = fs.readFileSync(new URL("./dist/index.html", import.meta.url), "utf8");

const panelTags = html.match(/<div[^>]*data-eng-panel="[^"]+"[^>]*>/g) ?? [];
assert.ok(panelTags.length >= 4, "engineering panels must be rendered");
for (const tag of panelTags) {
  assert.ok(!/\shidden(\s|=|>)/.test(tag), `panel must not be hidden in served HTML: ${tag}`);
}
assert.ok(/data-js-only/.test(html), "tablist must be marked JS-only");
assert.ok(!/<a[^>]*\shref="#"[^>]*>/.test(html), 'no anchors with empty fragment href="#"');
assert.ok(/<a[^>]*href="\/"/.test(html), "logo links to the site root");
assert.ok(!/<h3[^>]*data-i18n="footer_col_/.test(html), "footer column headings are not h3 under an h2 section");
for (const key of ["xs", "s", "m", "l", "xl"]) {
  assert.ok(
    new RegExp(`data-i18n-aria-label="demo_width_${key}_aria"`).test(html),
    `width preset ${key} needs a localized aria-label`,
  );
}
assert.ok(/hreflang="es"/.test(html) && /hreflang="x-default"/.test(html), "hreflang alternates present");
assert.ok(/id="meta-og-locale"/.test(html), "og:locale is script-updatable");
assert.ok(/<canvas[^>]*id="ink-canvas"[^>]*role="application"/s.test(html) || /<canvas[^>]*role="application"[^>]*id="ink-canvas"/s.test(html), "canvas has an interactive role");
const demo = html.match(/<div[^>]*id="demo"[^>]*>/)?.[0];
assert.ok(/<a[^>]*href="#demo"/.test(html), "the interactive canvas is linked");
assert.ok(demo?.includes('tabindex="-1"'), "the jump link needs a focusable region");
assert.ok(demo.includes('role="region"') && demo.includes('aria-labelledby="demo-title"'), "the canvas region has a heading");
assert.match(html, /<h2[^>]*id="demo-title"[^>]*data-i18n="demo_title"[^>]*>[^<]*\S[^<]*<\/h2>/, "a localized heading labels the demo");
const mobileLinks = html.match(/<a[^>]*class="[^"]*mobile-nav-link[^"]*"[^>]*>/g) ?? [];
assert.ok(mobileLinks.length > 0 && mobileLinks.every((t) => t.includes("focus-visible:ring-2")), "mobile nav links have focus-visible styles");
// #191: legal/support links must live inside the <footer> with the
// destination following the active language, and the visible Pro-card
// price must agree with the CapInk Pro JSON-LD offer. Scoping to the
// footer / pricing article keeps stray copies in metadata, competitor
// rows, or translation blobs from satisfying the guard. The bundle-text
// checks below only prove the dictionaries and runtime hook shipped;
// they do not prove the runtime actually switches language — that
// behavior requires a real browser interaction, not text search.
const escapeRegExp = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const footer = html.match(/<footer[\s>][\s\S]*?<\/footer>/)?.[0];
assert.ok(footer, "served HTML must render a <footer>");
const astroAssetsDir = new URL("./dist/_astro/", import.meta.url);
let bundle = "";
try {
  for (const name of fs.readdirSync(astroAssetsDir).filter((n) => n.endsWith(".js"))) {
    bundle += `${fs.readFileSync(new URL(name, astroAssetsDir), "utf8")}\n`;
  }
} catch {
  bundle = "";
}
assert.ok(bundle.length > 0, "built JS assets must exist under dist/_astro");
assert.ok(bundle.includes("data-i18n-href"), "built bundle must ship the data-i18n-href runtime hook (runtime switching itself needs a browser check)");
const LEGAL_LINKS = [
  ["footer_privacy", "footer_privacy_url", "https://capdesis.com/en/software/privacy/", "https://capdesis.com/software/privacidad/"],
  ["footer_terms", "footer_terms_url", "https://capdesis.com/en/software/terms/", "https://capdesis.com/software/terminos/"],
  ["footer_refunds", "footer_refunds_url", "https://capdesis.com/en/software/refunds/", "https://capdesis.com/software/reembolsos/"],
];
const footerAnchors = [...footer.matchAll(/<a\b[^>]*>/g)].map((m) => m[0]);
for (const [labelKey, urlKey, enUrl, esUrl] of LEGAL_LINKS) {
  const tag = footerAnchors.find((t) => t.includes(`data-i18n="${labelKey}"`));
  assert.ok(tag, `footer legal link missing inside <footer>: ${labelKey}`);
  assert.ok(tag.includes(`data-i18n-href="${urlKey}"`), `footer link must follow the active language: ${labelKey}`);
  assert.ok(tag.includes(`href="${enUrl}"`), `default (en) footer href for ${labelKey} must be ${enUrl}`);
  for (const url of [enUrl, esUrl]) {
    const bound = new RegExp(`["'\u0060]?${urlKey}["'\u0060]?\\s*[:=]\\s*["'\u0060]${escapeRegExp(url)}["'\u0060]`);
    assert.ok(bound.test(bundle), `built bundle must bind ${urlKey} to ${url}`);
  }
}
const supportTag = footerAnchors.find((t) => t.includes('data-i18n="footer_support"'));
assert.ok(supportTag?.includes('href="mailto:contacto@capdesis.com"'), "footer support mailto missing inside <footer>");
const responsible = footer.match(/<p[^>]*data-i18n="footer_responsible"[^>]*>([^<]*)<\/p>/)?.[1];
assert.ok(responsible?.includes("CAPDESIS S.A. de C.V."), "responsible operator line missing inside <footer>");
const ldBlocks = [...html.matchAll(/<script[^>]*type="application\/ld\+json"[^>]*>([\s\S]*?)<\/script>/g)].map((m) => JSON.parse(m[1]));
const offers = [];
const collectOffers = (node) => {
  if (Array.isArray(node)) node.forEach(collectOffers);
  else if (node && typeof node === "object") {
    if (Array.isArray(node.offers)) offers.push(...node.offers);
    Object.values(node).forEach(collectOffers);
  }
};
ldBlocks.forEach(collectOffers);
const proOffer = offers.find((o) => /\bPro\b/.test(o?.name ?? ""));
assert.ok(proOffer?.price && proOffer?.priceCurrency, "JSON-LD must declare a CapInk Pro offer with price and priceCurrency");
// Pin the accepted #191 price: alignment alone would let a simultaneous
// HTML + both-dictionaries + JSON-LD change to MXN (or another amount)
// pass. Currency and amount are contractual, not derived.
assert.strictEqual(proOffer.priceCurrency, "USD", "JSON-LD Pro offer must declare priceCurrency USD (#191)");
assert.strictEqual(String(proOffer.price), "19", "JSON-LD Pro offer must declare price 19 (#191)");
const expectedPrice = `$${proOffer.price} ${proOffer.priceCurrency}`;
assert.strictEqual(expectedPrice, "$19 USD", "Pro price must stay $19 USD (#191)");
const articles = [...html.matchAll(/<article[\s\S]*?<\/article>/g)].map((m) => m[0]);
const proCard = articles.find((a) => a.includes('data-i18n="tier2_name"'));
assert.ok(proCard, "Pro pricing card (tier2_name) must be rendered");
const visiblePrice = proCard.match(/<span[^>]*data-i18n="tier2_price"[^>]*>([^<]*)<\/span>/)?.[1]?.trim();
assert.strictEqual(visiblePrice, expectedPrice, `visible Pro price must match the JSON-LD offer (${expectedPrice})`);
const priceBindings = bundle.match(new RegExp(`["'\u0060]?tier2_price["'\u0060]?\\s*[:=]\\s*["'\u0060]${escapeRegExp(expectedPrice)}["'\u0060]`, "g")) ?? [];
assert.ok(priceBindings.length >= 2, "both locale dictionaries must bind tier2_price to the JSON-LD-derived price");
console.log("check-dist: served HTML contracts OK");
