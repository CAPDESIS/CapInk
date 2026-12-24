import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

import {
  MIRRORED_PAIRS,
  buildIconAssets,
  checkIconAssets,
  generateIconAssets,
} from "./generate-icons.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "..");

test("repo icon assets match generate-icons.mjs (pixel/SVG parity and byte-identical mirrors)", () => {
  const assets = buildIconAssets();
  const result = checkIconAssets(ROOT, assets);
  assert.equal(result.ok, true, JSON.stringify(result.mismatches, null, 2));
  assert.ok(result.count >= 135, `expected >= 135 generated assets, got ${result.count}`);
  assert.equal(MIRRORED_PAIRS.length, 4);
  assert.deepEqual(result.mismatches, []);

  // Also test tampering detection in an isolated temp dir reusing `assets`.
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "capink-icons-test-"));
  try {
    const count = generateIconAssets(tmpDir, assets);
    assert.ok(count >= 135);

    const docsPdf = path.join(tmpDir, "docs/CapInk-User-Manual.pdf");
    const sitePdf = path.join(tmpDir, "web/site/public/CapInk-User-Manual.pdf");
    fs.mkdirSync(path.dirname(docsPdf), { recursive: true });
    fs.mkdirSync(path.dirname(sitePdf), { recursive: true });
    fs.copyFileSync(path.join(ROOT, "docs/CapInk-User-Manual.pdf"), docsPdf);
    fs.copyFileSync(path.join(ROOT, "web/site/public/CapInk-User-Manual.pdf"), sitePdf);

    assert.equal(checkIconAssets(tmpDir, assets).ok, true);

    const svgCopy = path.join(tmpDir, "web/site/public/favicon.svg");
    const svgBuf = fs.readFileSync(svgCopy);
    svgBuf[0] ^= 0x01;
    fs.writeFileSync(svgCopy, svgBuf);

    const pngCopy = path.join(
      tmpDir,
      "plugins/streamdeck/com.capdesis.capink.sdPlugin/icons/capink@2x.png"
    );
    const pngBuf = fs.readFileSync(pngCopy);
    pngBuf[pngBuf.length - 1] ^= 0x01;
    fs.writeFileSync(pngCopy, pngBuf);

    const pdfBuf = fs.readFileSync(sitePdf);
    pdfBuf[0] ^= 0x01;
    fs.writeFileSync(sitePdf, pdfBuf);

    const neg = checkIconAssets(tmpDir, assets);
    assert.equal(neg.ok, false);

    const paths = neg.mismatches.map((m) => m.path);
    assert.ok(paths.includes("web/site/public/favicon.svg"), `paths: ${paths}`);
    assert.ok(
      paths.includes(
        "plugins/streamdeck/com.capdesis.capink.sdPlugin/icons/capink@2x.png"
      ),
      `paths: ${paths}`
    );
    assert.ok(
      paths.some((p) => p.includes("CapInk-User-Manual.pdf")),
      `expected manual mirror mismatch: ${paths}`
    );
    assert.ok(
      neg.mismatches.some((m) => m.reason === "mirror_diverged"),
      `expected mirror_diverged reason: ${JSON.stringify(neg.mismatches)}`
    );
    for (const m of neg.mismatches) {
      assert.equal(typeof m.expected, "string");
      assert.equal(typeof m.actual, "string");
      assert.notEqual(m.expected, m.actual);
    }
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});
