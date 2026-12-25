import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { versionedURL } from "../src/data/versionedAsset";

describe("versionedURL", () => {
  const dir = mkdtempSync(join(tmpdir(), "capink-versioned-"));
  afterEach(() => rmSync(dir, { recursive: true, force: true }));

  it("keeps the URL while the bytes are the same and changes it when they change", () => {
    const file = join(dir, "theme-init.js");
    writeFileSync(file, "one");
    const first = versionedURL("theme-init.js", dir);
    expect(first).toMatch(/^\/theme-init\.js\?v=[0-9a-f]{12}$/);
    expect(versionedURL("theme-init.js", dir)).toBe(first);

    writeFileSync(file, "two");
    expect(versionedURL("theme-init.js", dir)).not.toBe(first);
  });
});
