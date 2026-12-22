#!/usr/bin/env node
// Guards the README Homebrew instructions against implying a public tap or a
// `brew install capink` flow that does not exist; the only verified install is
// the local formula path in distribution/homebrew/capink.rb.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const README_PATH = "README.md";
const FORMULA_PATH = "distribution/homebrew/capink.rb";
export const ALLOWED_FORMULA_COMMAND = "brew install --formula distribution/homebrew/capink.rb";

export function extractHomebrewSection(readme) {
  const lines = readme.split(/\r?\n/);
  const start = lines.findIndex((line) => /^###\s+Homebrew\b/i.test(line));
  if (start === -1) {
    throw new Error(`${README_PATH}: Homebrew section heading not found`);
  }
  let end = lines.findIndex(
    (line, index) => index > start && /^#{1,3}\s+/.test(line),
  );
  if (end === -1) end = lines.length;
  return lines.slice(start, end).join("\n");
}

export function extractFencedBlocks(markdown) {
  const blocks = [];
  let current = null;
  for (const rawLine of markdown.split(/\r?\n/)) {
    if (/^\s*```/.test(rawLine)) {
      if (current) {
        blocks.push(current);
        current = null;
      } else {
        current = [];
      }
      continue;
    }
    if (current) current.push(rawLine);
  }
  if (current) blocks.push(current);
  return blocks;
}

export function checkHomebrewDoc({ readme, formula }) {
  const errors = [];
  if (typeof formula !== "string" || !/class\s+Capink\s*<\s*Formula\b/.test(formula)) {
    errors.push(`${FORMULA_PATH}: Homebrew formula class not found`);
  }

  let section;
  try {
    section = extractHomebrewSection(readme);
  } catch (error) {
    return [...errors, error.message];
  }

  if (!/no public Homebrew tap/i.test(section)) {
    errors.push(
      `${README_PATH}: Homebrew section must state that there is no public Homebrew tap`,
    );
  }
  if (!/local checkout|repository root|local formula path/i.test(section)) {
    errors.push(
      `${README_PATH}: Homebrew section must document installation from the local checkout/repository path`,
    );
  }
  if (!section.includes(FORMULA_PATH)) {
    errors.push(`${README_PATH}: Homebrew section must reference ${FORMULA_PATH}`);
  }
  if (!/brew tap CAPDESIS\/capink/i.test(section) || !/brew install capink/i.test(section)) {
    errors.push(
      `${README_PATH}: Homebrew section must warn that brew tap CAPDESIS/capink and brew install capink do not resolve`,
    );
  }

  const brewLines = extractFencedBlocks(section)
    .flat()
    .map((line) => line.trim())
    .filter((line) => /^brew(?:\s|$)/.test(line));

  if (!brewLines.includes(ALLOWED_FORMULA_COMMAND)) {
    errors.push(
      `${README_PATH}: Homebrew commands must include exactly "${ALLOWED_FORMULA_COMMAND}"`,
    );
  }
  for (const line of brewLines) {
    if (line !== ALLOWED_FORMULA_COMMAND) {
      errors.push(
        `${README_PATH}: unsupported Homebrew command suggested: "${line}" (only "${ALLOWED_FORMULA_COMMAND}" is verified)`,
      );
    }
  }

  return errors;
}

export function loadRepoFiles(root = REPO_ROOT) {
  const readme = fs.readFileSync(path.join(root, README_PATH), "utf8");
  const formulaPath = path.join(root, FORMULA_PATH);
  const formula = fs.existsSync(formulaPath)
    ? fs.readFileSync(formulaPath, "utf8")
    : null;
  return { readme, formula };
}

export function run(root = REPO_ROOT) {
  try {
    return checkHomebrewDoc(loadRepoFiles(root));
  } catch (error) {
    return [error.message];
  }
}

const isMain =
  process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const errors = run();
  if (errors.length > 0) {
    for (const error of errors) console.error(`ERROR: ${error}`);
    process.exit(1);
  }
  console.log(
    "OK: README Homebrew section documents local formula path only and warns that no public tap resolves.",
  );
}
