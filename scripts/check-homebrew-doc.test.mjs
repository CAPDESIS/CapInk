import assert from "node:assert/strict";
import test from "node:test";

import {
  ALLOWED_FORMULA_COMMAND,
  checkHomebrewDoc,
  extractHomebrewSection,
  loadRepoFiles,
} from "./check-homebrew-doc.mjs";

test("repository README documents only the verified local Homebrew formula path", () => {
  const files = loadRepoFiles();
  assert.deepEqual(checkHomebrewDoc(files), []);
  const section = extractHomebrewSection(files.readme);
  assert.match(section, /brew install --formula distribution\/homebrew\/capink\.rb/);
  assert.doesNotMatch(section, /^\s*brew (?:tap|install capink)\b/m);
});

test("guard rejects reverting README to tap/brew-install capink instructions", () => {
  const files = loadRepoFiles();
  const mutatedReadme = files.readme.replace(
    `brew install --formula distribution/homebrew/capink.rb`,
    "brew tap CAPDESIS/capink\nbrew install capink",
  );
  assert.notEqual(mutatedReadme, files.readme);

  const errors = checkHomebrewDoc({ ...files, readme: mutatedReadme });
  assert.ok(
    errors.some((error) => error.includes("unsupported Homebrew command")),
    `expected unsupported command error, got: ${errors.join(" | ")}`,
  );
  assert.ok(
    errors.some((error) => error.includes(ALLOWED_FORMULA_COMMAND)),
    `expected missing local formula command error, got: ${errors.join(" | ")}`,
  );

  // Restoring the local path command makes the guard pass again.
  assert.deepEqual(checkHomebrewDoc(files), []);
});

test("guard rejects adding brew install capink next to the local formula command", () => {
  const files = loadRepoFiles();
  const mutatedReadme = files.readme.replace(
    `brew install --formula distribution/homebrew/capink.rb`,
    "brew install --formula distribution/homebrew/capink.rb\nbrew install capink",
  );
  assert.notEqual(mutatedReadme, files.readme);

  const errors = checkHomebrewDoc({ ...files, readme: mutatedReadme });
  assert.ok(
    errors.some(
      (error) =>
        error.includes("unsupported Homebrew command") && error.includes("brew install capink"),
    ),
    `expected brew install capink rejection, got: ${errors.join(" | ")}`,
  );
});

test("guard rejects dropping the no-public-tap warning", () => {
  const files = loadRepoFiles();
  const mutatedReadme = files.readme.replace(
    /There is no public Homebrew tap for CapInk[^\n]+\n/,
    "",
  );
  assert.notEqual(mutatedReadme, files.readme);

  const errors = checkHomebrewDoc({ ...files, readme: mutatedReadme });
  assert.ok(
    errors.some((error) => error.includes("no public Homebrew tap")),
    `expected missing no-public-tap warning, got: ${errors.join(" | ")}`,
  );
});

test("guard rejects a missing formula file", () => {
  const files = loadRepoFiles();
  const errors = checkHomebrewDoc({ ...files, formula: null });
  assert.ok(
    errors.some((error) => error.includes("Homebrew formula class not found")),
    `expected missing formula error, got: ${errors.join(" | ")}`,
  );
});
