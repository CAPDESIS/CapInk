// Asserts served-HTML contracts for accessibility/SEO regressions. Run after `astro build`.
import { createHash } from "node:crypto";
import fs from "node:fs";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { runTouchTargetScenarios, withBrowserSession } from "./check-touch-targets.mjs";

const html = fs.readFileSync(new URL("./dist/index.html", import.meta.url), "utf8");

// The favicon and both visible logos must request the same published bytes.
const favicon = fs.readFileSync(new URL("./dist/favicon.svg", import.meta.url));
const iconURL = "/favicon.svg?v=" + createHash("sha256").update(favicon).digest("hex").slice(0, 12);
for (const page of ["index.html", "404.html"]) {
  const output = fs.readFileSync(new URL("./dist/" + page, import.meta.url), "utf8");
  assert.equal(output.split('href="' + iconURL + '"').length - 1, 1, page + " favicon URL");
  assert.equal(output.split('src="' + iconURL + '"').length - 1, 2, page + " header and footer logos");
  assert.ok(!output.includes('"/favicon.svg"'), page + " references a stale icon URL");
  // style-src-elem 'self' blocks inline <style>: the rules would be lost in production.
  assert.ok(!/<style[\s>]/i.test(output), page + " has an inline <style> that the CSP blocks");
}

// theme-init.js keeps a stable name, so only the content hash in its URL makes a
// change reach a client that already stored a copy. The tag must also stay a
// classic parser-blocking script ahead of the CSS, or the theme flashes.
const themeInit = fs.readFileSync(new URL("./dist/theme-init.js", import.meta.url));
const themeInitURL = "/theme-init.js?v=" + createHash("sha256").update(themeInit).digest("hex").slice(0, 12);
for (const page of ["index.html", "404.html"]) {
  const output = fs.readFileSync(new URL("./dist/" + page, import.meta.url), "utf8");
  const tag = `<script src="${themeInitURL}">`;
  assert.deepEqual(
    output.match(/<script\b[^>]*theme-init[^>]*>/g),
    [tag],
    page + " must load the served theme script once, by content hash and without async/defer",
  );
  const stylesheet = output.indexOf('rel="stylesheet"');
  assert.ok(stylesheet > -1 && output.indexOf(tag) < stylesheet, page + " theme script must precede the CSS");
}

// #199: the served .htaccess must canonicalize www -> apex with a 301
// (and enforce https without looping behind Cloudflare), or the same
// site ends up reachable under two origins splitting storage and SEO.
const htaccess = fs.readFileSync(new URL("./dist/.htaccess", import.meta.url), "utf8");
assert.match(htaccess, /RewriteEngine On/, "dist .htaccess must enable mod_rewrite");
assert.match(
  htaccess,
  /RewriteCond %\{HTTP_HOST\} \^www\\\.capink\\\.pro\$ \[NC\]/,
  "dist .htaccess must match the www host for canonicalization",
);
assert.match(
  htaccess,
  /RewriteRule \^\(\.\*\)\$ https:\/\/capink\.pro\/\$1 \[R=301,L\]/,
  "dist .htaccess must 301-redirect to the https apex",
);
assert.match(
  htaccess,
  /X-Forwarded-Proto/,
  "dist .htaccess https rule must respect X-Forwarded-Proto (no loop behind Cloudflare)",
);

// Issue 157: every content file in dist must carry an explicit Cache-Control
// rule in public/_headers (Cloudflare Pages) and a matching FilesMatch in
// public/.htaccess (Apache fallback); no heuristic TTLs. The server config
// files themselves (_headers, .htaccess) are not content.
{
  const headersSrc = fs.readFileSync(new URL("./public/_headers", import.meta.url), "utf8");
  const ccPatterns = [];
  let current = null;
  for (const line of headersSrc.split("\n")) {
    if (line && !/^\s/.test(line) && !line.startsWith("#")) {
      current = { pattern: line.trim(), cache: false };
      ccPatterns.push(current);
    } else if (current && line.includes("Cache-Control:")) {
      current.cache = true;
    }
  }
  const patterns = ccPatterns.filter((r) => r.cache).map((r) => r.pattern);
  const escapeRe = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const matches = (pattern, path) => {
    if (pattern === path) return true;
    if (pattern.endsWith("/*")) return path.startsWith(pattern.slice(0, -1));
    if (pattern.includes("*")) return new RegExp(`^${escapeRe(pattern).replace(/\\\*/g, ".*")}$`).test(path);
    return false;
  };
  const distDir = fileURLToPath(new URL("./dist", import.meta.url));
  const walk = (dir, prefix) =>
    fs.readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
      e.isDirectory() ? walk(`${dir}/${e.name}`, `${prefix}/${e.name}`) : [`${prefix}/${e.name}`]);
  const distFiles = walk(distDir, "").filter((f) => f !== "/_headers" && f !== "/.htaccess");
  const uncovered = distFiles.filter((f) => !patterns.some((p) => matches(p, f)));
  assert.deepEqual(uncovered, [], `dist files without Cache-Control rule (issue 157): ${uncovered.join(", ")}`);

  const htaccess = fs.readFileSync(new URL("./public/.htaccess", import.meta.url), "utf8");
  for (const needle of ["\\.html$", "^theme-init", "\\.pdf$", "\\.(xml|txt)$", "\\.(ico|svg|png)$", "immutable"]) {
    assert.ok(htaccess.includes(needle), `.htaccess missing Cache-Control coverage: ${needle}`);
  }
}

// #156: the branded 404 page must be built (host serves its own generic
// error otherwise) and must not be indexable.
const notFound = fs.readFileSync(new URL("./dist/404.html", import.meta.url), "utf8");
assert.ok(notFound.includes("Page not found | CapInk"), "dist/404.html must carry the CapInk 404 title");
assert.ok(notFound.includes('content="noindex, follow"'), "404 page must be noindex");
assert.ok(/<a[^>]*href="\/"[^>]*data-i18n="nf_home_label"/.test(notFound), "404 page must link home");
assert.match(
  fs.readFileSync(new URL("./public/.htaccess", import.meta.url), "utf8"),
  /^ErrorDocument 404 \/404\.html$/m,
  ".htaccess must serve the branded 404 page (#156)",
);
const notFoundHeaderLinks = notFound.match(/<nav[^>]*data-i18n-aria-label="primary_nav_label"[\s\S]*?<\/nav>/)?.[0] ?? "";
assert.ok(
  notFoundHeaderLinks.includes('href="/#demo"') && !/href="#/.test(notFoundHeaderLinks),
  "404 header links must be rooted (/#section) so they reach the home page sections",
);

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
// #193: hreflang alternates must never map two languages to the same URL
// (the site serves one English SSR document; Spanish is client-side, so an
// es alternate to the same href was a contract violation). x-default is
// exempt: pairing it with the default language URL is the standard form.
const hreflangByLang = new Map(
  [...html.matchAll(/<link\b[^>]*>/g)]
    .map((m) => m[0])
    .filter((tag) => /rel="alternate"/.test(tag) && /hreflang="[^"]+"/.test(tag))
    .map((tag) => [
      tag.match(/hreflang="([^"]+)"/)[1],
      tag.match(/href="([^"]+)"/)[1],
    ]),
);
assert.ok(hreflangByLang.has("en") && hreflangByLang.has("x-default"), "hreflang en + x-default present");
for (const [lang, href] of hreflangByLang) {
  if (lang === "x-default") continue;
  for (const [other, otherHref] of hreflangByLang) {
    if (other === "x-default" || other === lang) continue;
    assert.ok(href !== otherHref, `hreflang ${lang} and ${other} must not share href ${href}`);
  }
}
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
// rows, or translation blobs from satisfying the guard. The SSR href
// guard requires a whitespace-delimited href attribute, so a
// `data-href` attribute cannot satisfy it. Whether the runtime hook
// actually switches language (and writes href, not some other
// attribute, with the right per-language destinations) is proven by
// the real-browser es/en/es scenario below in the same Chromium
// session as the touch-target checks, not by bundle text search.
const escapeRegExp = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const footer = html.match(/<footer[\s>][\s\S]*?<\/footer>/)?.[0];
assert.ok(footer, "served HTML must render a <footer>");
const LEGAL_LINKS = [
  ["footer_privacy", "footer_privacy_url", "https://capdesis.com/en/software/privacy/", "https://capdesis.com/software/privacidad/"],
  ["footer_terms", "footer_terms_url", "https://capdesis.com/en/software/terms/", "https://capdesis.com/software/terminos/"],
  ["footer_refunds", "footer_refunds_url", "https://capdesis.com/en/software/refunds/", "https://capdesis.com/software/reembolsos/"],
];
const footerAnchors = [...footer.matchAll(/<a\b[^>]*>/g)].map((m) => m[0]);
for (const [labelKey, urlKey, enUrl, esUrl] of LEGAL_LINKS) {
  const tag = footerAnchors.find((t) => t.includes(`data-i18n="${labelKey}"`));
  assert.ok(tag, `footer legal link missing inside <footer>: ${labelKey}`);
  assert.ok(
    new RegExp(`\\sdata-i18n-href="${escapeRegExp(urlKey)}"`).test(tag),
    `footer link must follow the active language: ${labelKey}`,
  );
  assert.ok(
    new RegExp(`\\shref="${escapeRegExp(enUrl)}"`).test(tag),
    `default (en) footer href for ${labelKey} must be a whitespace-delimited href attribute: ${enUrl}`,
  );
}
const supportTag = footerAnchors.find((t) => t.includes('data-i18n="footer_support"'));
assert.ok(
  supportTag !== undefined && /\shref="mailto:contacto@capdesis\.com"/.test(supportTag),
  "footer support mailto missing inside <footer>",
);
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
// Currency is contractual (USD). The amount derives from the JSON-LD
// offer itself instead of duplicating the quantity literal here.
assert.strictEqual(proOffer.priceCurrency, "USD", "JSON-LD Pro offer must declare priceCurrency USD (#191)");
const expectedPrice = `$${proOffer.price} ${proOffer.priceCurrency}`;
const articles = [...html.matchAll(/<article[\s\S]*?<\/article>/g)].map((m) => m[0]);
const proCard = articles.find((a) => a.includes('data-i18n="tier2_name"'));
assert.ok(proCard, "Pro pricing card (tier2_name) must be rendered");
const visiblePrice = proCard.match(/<span[^>]*data-i18n="tier2_price"[^>]*>([^<]*)<\/span>/)?.[1]?.trim();
assert.strictEqual(visiblePrice, expectedPrice, `visible Pro price must match the JSON-LD offer (${expectedPrice})`);

await withBrowserSession(async ({ cdp, baseUrl }) => {
  const lines = await runTouchTargetScenarios(cdp, baseUrl);
  for (const line of lines) console.log(`  ${line}`);
  console.log("check-touch-targets: >=44x44 targets and zero 320px/360px overflow OK");

  // Single real-browser scenario: click ES, then EN, then ES again and
  // verify lang, all three footer hrefs, and the visible Pro price at
  // every step. This catches swapped per-language destinations and a
  // runtime hook that writes some other attribute instead of href.
  const loaded = cdp.once("Page.loadEventFired");
  await cdp.send("Page.navigate", { url: `${baseUrl}?scenario=language` });
  await loaded;
  for (const lang of ["es", "en", "es"]) {
    const evaluated = await cdp.send("Runtime.evaluate", {
      awaitPromise: true,
      returnByValue: true,
      expression: `(async () => {
        const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
        const btn = document.querySelector('[data-lang-btn="${lang}"]');
        if (!btn) throw new Error("language button missing: ${lang}");
        btn.click();
        await sleep(150);
        const hrefOf = (key) => document.querySelector('footer a[data-i18n="' + key + '"]')?.getAttribute("href") ?? null;
        const proArticle = [...document.querySelectorAll("article")].find((a) => a.querySelector('[data-i18n="tier2_name"]'));
        const priceEl = proArticle?.querySelector('[data-i18n="tier2_price"]');
        const rect = priceEl?.getBoundingClientRect();
        const style = priceEl ? getComputedStyle(priceEl) : null;
        return {
          lang: document.documentElement.lang,
          themeScriptRan: document.documentElement.dataset.js === "1",
          hrefs: {
            footer_privacy: hrefOf("footer_privacy"),
            footer_terms: hrefOf("footer_terms"),
            footer_refunds: hrefOf("footer_refunds"),
          },
          price: priceEl?.textContent?.trim() ?? null,
          priceVisible: Boolean(priceEl && rect && rect.width > 0 && rect.height > 0 && style.display !== "none" && style.visibility !== "hidden"),
        };
      })()`,
    });
    if (evaluated.exceptionDetails) {
      throw new Error(`language scenario evaluation failed (${lang}): ${JSON.stringify(evaluated.exceptionDetails.exception ?? evaluated.exceptionDetails)}`);
    }
    const state = evaluated.result.value;
    assert.strictEqual(state.lang, lang, `document lang must follow the ${lang} selection`);
    assert.strictEqual(state.themeScriptRan, true, "the versioned theme script must run under the page CSP");
    for (const [labelKey, , enUrl, esUrl] of LEGAL_LINKS) {
      assert.strictEqual(state.hrefs[labelKey], lang === "es" ? esUrl : enUrl, `footer href for ${labelKey} must follow the ${lang} selection`);
    }
    assert.strictEqual(state.priceVisible, true, "visible Pro price element must be rendered in the browser");
    assert.strictEqual(state.price, expectedPrice, `visible Pro price must match the JSON-LD offer (${expectedPrice}) after selecting ${lang}`);
  }

  // #156: the 404 page keeps its own title and description after a language change
  // (the language switcher used to overwrite them with the home page ones).
  for (const [lang, title] of [
    ["es", "Página no encontrada | CapInk"],
    ["en", "Page not found | CapInk"],
  ]) {
    const nfLoaded = cdp.once("Page.loadEventFired");
    await cdp.send("Page.navigate", { url: `${baseUrl}404.html?scenario=nf-${lang}` });
    await nfLoaded;
    const nf = await cdp.send("Runtime.evaluate", {
      awaitPromise: true,
      returnByValue: true,
      expression: `(async () => {
        const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
        document.querySelector('[data-lang-btn="${lang}"]')?.click();
        await sleep(150);
        return {
          title: document.title,
          description: document.getElementById("meta-description")?.getAttribute("content") ?? null,
        };
      })()`,
    });
    if (nf.exceptionDetails) {
      throw new Error(`404 scenario failed (${lang}): ${JSON.stringify(nf.exceptionDetails.exception ?? nf.exceptionDetails)}`);
    }
    assert.strictEqual(nf.result.value.title, title, `404 title must stay localized (${lang})`);
    assert.ok(
      nf.result.value.description && !nf.result.value.description.includes("Draw, highlight") && nf.result.value.description.length > 10,
      `404 description must not be replaced by the home description (${lang})`,
    );
    const expectedDescription = lang === "es"
      ? "Esta página de CapInk no existe o se movió. Vuelve al inicio."
      : "This CapInk page does not exist or has moved. Head back home.";
    assert.strictEqual(nf.result.value.description, expectedDescription, `404 meta description (${lang})`);
  }

  // #165: the mobile menu must close on an outside click and when the
  // viewport grows to desktop (xl), stay closed when shrinking back to
  // mobile, and a link-click close must return focus to the toggle.
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 360, height: 640, deviceScaleFactor: 1, mobile: true,
  });
  const menuLoaded = cdp.once("Page.loadEventFired");
  await cdp.send("Page.navigate", { url: `${baseUrl}?scenario=menu165` });
  await menuLoaded;
  const menuPhase1 = await cdp.send("Runtime.evaluate", {
    awaitPromise: true,
    returnByValue: true,
    expression: `(async () => {
      const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
      const toggle = document.getElementById("mobile-menu-toggle");
      const nav = document.getElementById("mobile-nav");
      const expanded = () => toggle?.getAttribute("aria-expanded");
      if (!toggle || !nav) throw new Error("mobile menu markup missing");
      toggle.click(); await sleep(250);
      const opened = expanded();
      document.querySelector("main")?.click(); await sleep(50);
      const afterOutsideClick = expanded();
      toggle.click(); await sleep(250);
      const reopened = expanded();
      nav.querySelector(".mobile-nav-link")?.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true }));
      await sleep(50);
      return {
        opened,
        afterOutsideClick,
        reopened,
        afterLinkClick: expanded(),
        focusAfterLink: document.activeElement === toggle,
      };
    })()`,
  });
  if (menuPhase1.exceptionDetails) {
    throw new Error(`menu scenario (phase 1) failed: ${JSON.stringify(menuPhase1.exceptionDetails.exception ?? menuPhase1.exceptionDetails)}`);
  }
  const m1 = menuPhase1.result.value;
  assert.strictEqual(m1.opened, "true", "#165 menu opens from the toggle");
  assert.strictEqual(m1.afterOutsideClick, "false", "#165 outside click closes the menu");
  assert.strictEqual(m1.reopened, "true", "#165 menu reopens from the toggle");
  assert.strictEqual(m1.afterLinkClick, "false", "#165 link click closes the menu");
  assert.strictEqual(m1.focusAfterLink, true, "#165 link-click close returns focus to the toggle");

  const reopen = await cdp.send("Runtime.evaluate", {
    awaitPromise: true,
    returnByValue: true,
    expression: `(async () => {
      const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
      const toggle = document.getElementById("mobile-menu-toggle");
      await sleep(250);
      toggle?.click();
      await sleep(50);
      return toggle?.getAttribute("aria-expanded");
    })()`,
  });
  if (reopen.exceptionDetails) {
    throw new Error(`menu scenario (reopen) failed: ${JSON.stringify(reopen.exceptionDetails.exception ?? reopen.exceptionDetails)}`);
  }
  assert.strictEqual(reopen.result.value, "true", "#165 menu opens again before resize");
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 1280, height: 800, deviceScaleFactor: 1, mobile: false,
  });
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: 360, height: 640, deviceScaleFactor: 1, mobile: true,
  });
  const afterResize = await cdp.send("Runtime.evaluate", {
    awaitPromise: true,
    returnByValue: true,
    expression: `(async () => {
      const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
      await sleep(150);
      const toggle = document.getElementById("mobile-menu-toggle");
      const nav = document.getElementById("mobile-nav");
      return {
        expanded: toggle?.getAttribute("aria-expanded"),
        navHidden: nav?.classList.contains("hidden"),
      };
    })()`,
  });
  if (afterResize.exceptionDetails) {
    throw new Error(`menu scenario (resize) failed: ${JSON.stringify(afterResize.exceptionDetails.exception ?? afterResize.exceptionDetails)}`);
  }
  assert.strictEqual(afterResize.result.value.expanded, "false", "#165 growing to desktop xl closes the menu");
  assert.strictEqual(afterResize.result.value.navHidden, true, "#165 menu stays closed back on mobile width");
  await cdp.send("Emulation.clearDeviceMetricsOverride", {});
  console.log("check-mobile-menu: outside-click/resize close + toggle focus restore OK");
});
console.log("check-dist: served HTML contracts OK");
