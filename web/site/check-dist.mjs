// Asserts served-HTML contracts for accessibility/SEO regressions. Run after `astro build`.
import fs from "node:fs";
import assert from "node:assert/strict";
import "./check-touch-targets.mjs";

const html = fs.readFileSync(new URL("./dist/index.html", import.meta.url), "utf8");
const htaccessUrl = new URL("./dist/.htaccess", import.meta.url);
assert.ok(fs.existsSync(htaccessUrl), "dist/.htaccess must be emitted for Hostinger/Apache");
const htaccess = fs.readFileSync(htaccessUrl, "utf8");

const rewriteBlock = htaccess.match(/<IfModule mod_rewrite\.c>([\s\S]*?)<\/IfModule>/)?.[1];
assert.ok(rewriteBlock, ".htaccess must contain an active mod_rewrite block");
const rewriteDirectives = rewriteBlock
  .split(/\r?\n/)
  .map((line) => line.trim())
  .filter((line) => line.length > 0 && !line.startsWith("#"));
const engineIndex = rewriteDirectives.indexOf("RewriteEngine On");
assert.ok(engineIndex >= 0, ".htaccess must enable mod_rewrite with RewriteEngine On");
const wwwIndex = rewriteDirectives.indexOf("RewriteCond %{HTTP_HOST} ^www\\.capink\\.pro$ [NC]");
assert.ok(wwwIndex > engineIndex, ".htaccess must match the www.capink.pro host case-insensitively");
assert.equal(
  rewriteDirectives[wwwIndex + 1],
  "RewriteRule ^(.*)$ https://capink.pro/$1 [R=301,L]",
  "www.capink.pro must 301-redirect to https://capink.pro/ preserving path and query",
);
const httpsIndex = rewriteDirectives.indexOf("RewriteCond %{HTTPS} !=on");
assert.ok(httpsIndex > engineIndex, ".htaccess must force HTTPS for direct plain-HTTP requests");
assert.equal(
  rewriteDirectives[httpsIndex + 1],
  "RewriteCond %{HTTP:X-Forwarded-Proto} !https [NC]",
  "HTTPS redirect must respect Cloudflare's X-Forwarded-Proto header to avoid loops",
);
assert.equal(
  rewriteDirectives[httpsIndex + 2],
  "RewriteRule ^(.*)$ https://capink.pro/$1 [R=301,L]",
  "HTTP requests must 301-redirect to https://capink.pro/ preserving path and query",
);
for (const contract of [
  "Content-Security-Policy \"default-src 'self'",
  "frame-ancestors 'none'",
  "Content-Security-Policy \"default-src 'self'; object-src 'self'; frame-ancestors 'none'; upgrade-insecure-requests\"",
  "Strict-Transport-Security \"max-age=31536000; includeSubDomains; preload\"",
  "X-Content-Type-Options \"nosniff\"",
  "X-Frame-Options \"DENY\"",
  "Referrer-Policy \"strict-origin-when-cross-origin\"",
  "Permissions-Policy \"camera=(), microphone=(), geolocation=(), payment=(), usb=()\"",
  '<FilesMatch "^index\\.html$">',
  '<FilesMatch "\\.pdf$">',
  '<FilesMatch "\\.[A-Za-z0-9_-]{6,}\\.(css|js)$">',
  'Header set Cache-Control "no-cache, must-revalidate"',
  'Header set Cache-Control "public, max-age=3600"',
  'Header set Cache-Control "public, max-age=31536000, immutable"',
  'Header set Content-Disposition "inline"',
]) {
  assert.ok(htaccess.includes(contract), `.htaccess must preserve security/cache contract: ${contract}`);
}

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
console.log("check-dist: served HTML and .htaccess contracts OK");
