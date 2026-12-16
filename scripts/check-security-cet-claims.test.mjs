import assert from "node:assert/strict";
import test from "node:test";

import {
  checkCetClaim,
  extractPw8Row,
  loadRepoFiles,
  parseCargoCetTargets,
  parseWindowsReleaseAssets,
} from "./check-security-cet-claims.mjs";

test("repository PW.8 claim matches Cargo flags and release assets", () => {
  const files = loadRepoFiles();
  assert.deepEqual(checkCetClaim(files), []);
});

test("Cargo parser finds /CETCOMPAT only on x86_64-pc-windows-msvc", () => {
  const { windowsTargets, cetTargets } = parseCargoCetTargets(loadRepoFiles().cargoConfig);
  assert.deepEqual(windowsTargets.sort(), [
    "aarch64-pc-windows-msvc",
    "x86_64-pc-windows-msvc",
  ]);
  assert.deepEqual([...cetTargets], ["x86_64-pc-windows-msvc"]);
});

test("release parser finds x86_64 and arm64 Windows assets", () => {
  const assets = parseWindowsReleaseAssets(loadRepoFiles().releaseYml);
  assert.deepEqual(assets, [
    {
      label: "windows-x86_64",
      target: "x86_64-pc-windows-msvc",
      asset: "capink-windows-x86_64.exe",
    },
    {
      label: "windows-arm64",
      target: "aarch64-pc-windows-msvc",
      asset: "capink-windows-arm64.exe",
    },
  ]);
});

test("guard rejects reverting PW.8 to the unqualified Windows CETCOMPAT claim", () => {
  const files = loadRepoFiles();
  const oldRow =
    "| **PW.8** | Configure compilation and build processes to improve executable security | MSVC Control Flow Guard (`/guard:cf`) + CET Shadow Stack (`/CETCOMPAT`) on Windows; Full RELRO (`-Wl,-z,relro,-z,now`) on Linux; Windows DLL hardening via `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)`. |";
  const currentRow = extractPw8Row(files.securityDoc);
  const mutated = {
    ...files,
    securityDoc: files.securityDoc.replace(currentRow, oldRow),
  };
  assert.notEqual(mutated.securityDoc, files.securityDoc);

  const errors = checkCetClaim(mutated);
  assert.ok(
    errors.some((error) => error.includes("Windows x86_64 only")),
    `expected x86_64 qualification error, got: ${errors.join(" | ")}`,
  );
  assert.ok(
    errors.some((error) => error.includes("aarch64-pc-windows-msvc")),
    `expected arm64 exclusion error, got: ${errors.join(" | ")}`,
  );
  assert.ok(
    errors.some((error) => error.includes("capink-windows-arm64.exe")),
    `expected arm64 asset error, got: ${errors.join(" | ")}`,
  );

  // Restoring the qualification makes the guard pass again.
  assert.deepEqual(checkCetClaim(files), []);
});

test("guard rejects enabling /CETCOMPAT on arm64 unless the doc qualification follows", () => {
  const files = loadRepoFiles();
  const mutatedCargo = files.cargoConfig.replace(
    '[target.aarch64-pc-windows-msvc]\nrustflags = ["-C", "control-flow-guard=yes"]',
    '[target.aarch64-pc-windows-msvc]\nrustflags = ["-C", "control-flow-guard=yes", "-C", "link-arg=/CETCOMPAT"]',
  );
  assert.notEqual(mutatedCargo, files.cargoConfig);

  const errors = checkCetClaim({ ...files, cargoConfig: mutatedCargo });
  assert.ok(
    errors.some((error) => error.includes("Windows x86_64 only")),
    `expected stale x86_64-only qualification to fail, got: ${errors.join(" | ")}`,
  );
});

test("guard rejects claiming the arm64 release asset has /CETCOMPAT", () => {
  const files = loadRepoFiles();
  const mutatedDoc = files.securityDoc.replace(
    "uses Control Flow Guard only and is built without `/CETCOMPAT`",
    "uses Control Flow Guard and also uses `/CETCOMPAT`",
  );
  assert.notEqual(mutatedDoc, files.securityDoc);

  const errors = checkCetClaim({ ...files, securityDoc: mutatedDoc });
  assert.ok(
    errors.some(
      (error) =>
        error.includes("without `/CETCOMPAT`") ||
        error.includes("incorrectly claims aarch64-pc-windows-msvc uses /CETCOMPAT"),
    ),
    `expected arm64 CETCOMPAT overclaim error, got: ${errors.join(" | ")}`,
  );
});
