import assert from "node:assert/strict";
import test from "node:test";

import {
  checkDocsClaims,
  extractTestCounts,
  loadRepoFiles,
  parseCiCoverage,
} from "./check-docs-claims.mjs";

test("repository docs match ci.yml coverage matrix, floors, and Windows test count", () => {
  const files = loadRepoFiles();
  assert.deepEqual(checkDocsClaims(files), []);

  const ci = parseCiCoverage(files[".github/workflows/ci.yml"]);
  assert.ok(ci.osList.includes("macos-latest"));
  assert.equal(ci.threshold, "85");
  const floors = Object.fromEntries(ci.floors.map((f) => [f.suffix, f.floor]));
  assert.equal(floors["windows/overlay.rs"], 65);
  assert.equal(floors["windows/camera.rs"], 60);
  assert.equal(floors["capink-platform/src/macos.rs"], 85);

  const counts = extractTestCounts(files);
  assert.equal(counts["CONTRIBUTING.md"], 346);
  assert.equal(counts["CONTRIBUTING.md"], counts["README.md"]);
  assert.equal(counts["CONTRIBUTING.md"], counts["docs/PLAN.md"]);
});

test("omitting macOS from a coverage claim fails the check", () => {
  for (const file of [
    "docs/ARCHITECTURE.md",
    "docs/SECURITY_COMPLIANCE.md",
    "SECURITY.md",
    "README.md",
    "docs/PLAN.md",
  ]) {
    const files = loadRepoFiles();
    files[file] = files[file].replaceAll("macos-latest", "linux-latest");
    const errors = checkDocsClaims(files);
    assert.ok(
      errors.some((error) => error.startsWith(file) && error.includes("macos-latest")),
      `expected ${file} to report missing macos-latest, got: ${errors.join("; ")}`,
    );
  }
});

test("omitting a per-module floor fails the check", () => {
  const files = loadRepoFiles();
  files["docs/ARCHITECTURE.md"] = files["docs/ARCHITECTURE.md"].replace(
    "Windows `windows/overlay.rs` `>= 65%`",
    "Windows overlay",
  );
  assert.ok(
    checkDocsClaims(files).some(
      (error) =>
        error.startsWith("docs/ARCHITECTURE.md") &&
        error.includes("windows/overlay.rs") &&
        error.includes("65%"),
    ),
  );

  const files2 = loadRepoFiles();
  files2["SECURITY.md"] = files2["SECURITY.md"].replace(
    "macOS `capink-platform/src/macos.rs` `>= 85%`",
    "macOS platform module",
  );
  assert.ok(
    checkDocsClaims(files2).some(
      (error) =>
        error.startsWith("SECURITY.md") &&
        error.includes("capink-platform/src/macos.rs") &&
        error.includes("85%"),
    ),
  );
});

test("stale Windows test count in CONTRIBUTING.md fails the check", () => {
  const files = loadRepoFiles();
  files["CONTRIBUTING.md"] = files["CONTRIBUTING.md"].replace(
    /Windows \(`346` workspace tests/,
    "Windows (`326` workspace tests",
  );
  const errors = checkDocsClaims(files);
  assert.ok(
    errors.some(
      (error) =>
        error.startsWith("README.md") &&
        error.includes("CONTRIBUTING.md") &&
        error.includes("326"),
    ),
    `expected count mismatch against CONTRIBUTING.md, got: ${errors.join("; ")}`,
  );
});

test("new CI coverage floor or matrix OS must be reflected in docs", () => {
  const files = loadRepoFiles();
  files[".github/workflows/ci.yml"] = files[".github/workflows/ci.yml"].replace(
    'windows-latest) FLOORS="windows/overlay.rs:65 windows/camera.rs:60"',
    'windows-latest) FLOORS="windows/overlay.rs:65 windows/camera.rs:60 windows/new_module.rs:70"',
  );
  assert.ok(
    checkDocsClaims(files).some(
      (error) => error.includes("windows/new_module.rs") && error.includes("70%"),
    ),
  );

  const files2 = loadRepoFiles();
  files2[".github/workflows/ci.yml"] = files2[".github/workflows/ci.yml"].replace(
    "--fail-under-lines 85",
    "--fail-under-lines 90",
  );
  assert.ok(
    checkDocsClaims(files2).some((error) => error.includes("--fail-under-lines 90")),
  );
});

test("a header rule changed in .htaccess but not in the compliance doc fails the check", () => {
  const files = loadRepoFiles();
  const changed = files["web/site/public/.htaccess"].replace("max-age=31536000; includeSubDomains", "max-age=600");
  assert.notEqual(changed, files["web/site/public/.htaccess"]);
  files["web/site/public/.htaccess"] = changed;
  assert.ok(
    checkDocsClaims(files).some(
      (error) => error.startsWith("docs/SECURITY_COMPLIANCE.md") && error.includes("max-age=600"),
    ),
  );
});

test("a rule missing from the end of the documented apache block fails the check", () => {
  const files = loadRepoFiles();
  files["web/site/public/.htaccess"] += "\nOptions -Indexes\n";
  assert.ok(
    checkDocsClaims(files).some(
      (error) => error.includes("Options -Indexes") && error.includes("(end of block)"),
    ),
  );
});

test("a comment added to .htaccess does not require a doc change", () => {
  const files = loadRepoFiles();
  files["web/site/public/.htaccess"] += "\n# note for maintainers\n";
  assert.deepEqual(checkDocsClaims(files), []);
});
