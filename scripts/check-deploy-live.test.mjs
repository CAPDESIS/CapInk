import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

// #158: the deploy live-verification step must prove the canonical-host
// and cache contract, not just that the apex serves 200. Without these
// assertions a www host serving duplicate content, a plain-http apex,
// or regressed Cache-Control headers would deploy green.
test("deploy-site live check covers www redirect, http->https and cache headers", () => {
  const yml = readFileSync(new URL("../.github/workflows/deploy-site.yml", import.meta.url), "utf8");
  const liveStep = yml.slice(yml.indexOf("Verify live site"));
  assert.ok(liveStep.length > 0, "live verification step must exist");

  // Canonical host: www must 301 to the https apex, never serve 200.
  assert.match(liveStep, /https:\/\/www\.capink\.pro\//, "live check must probe the www host");
  assert.match(liveStep, /%\{redirect_url\}/, "live check must assert the redirect target, not just the code");
  assert.match(liveStep, /301 https:\/\/capink\.pro\//, "www must 301 to the https apex");

  // Scheme: plain http on the apex must land on https.
  assert.match(liveStep, /http:\/\/capink\.pro\//, "live check must probe plain http apex");
  assert.match(liveStep, /must 301 to the https apex/, "http probe must require the https redirect");

  // Cache contract from .htaccess: hashed assets immutable for a year,
  // the HTML shell revalidates.
  assert.match(liveStep, /cache-control:.*immutable/i, "hashed CSS/JS must be verified immutable");
  assert.match(liveStep, /cache-control:.*max-age=31536000/i, "immutable assets must carry the one-year max-age");
  assert.match(liveStep, /cache-control:.*no-cache/i, "HTML shell must be verified no-cache");
});
