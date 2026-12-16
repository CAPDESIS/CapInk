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
// Paid Pro tier must show the USD currency and ship legal/support footer
// links (#191): schema.org declares priceCurrency USD, the visible price
// must not be ambiguous with MXN in the Spanish view.
assert.ok(html.includes("$19 USD"), "Pro tier price must show USD currency");
for (const href of [
  "https://capdesis.com/software/privacidad/",
  "https://capdesis.com/software/terminos/",
  "https://capdesis.com/software/reembolsos/",
]) {
  assert.ok(html.includes(`href="${href}"`), `footer legal link missing: ${href}`);
}
assert.ok(
  html.includes('href="mailto:contacto@capdesis.com"'),
  "footer support mailto missing",
);
assert.ok(
  html.includes("CAPDESIS S.A. de C.V."),
  "responsible operator identification missing from footer",
);
console.log("check-dist: served HTML contracts OK");
