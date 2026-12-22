#!/usr/bin/env node
// Guards documentation claims about CI line-coverage gates and Windows test counts
// against the source of truth in .github/workflows/ci.yml and the sibling docs.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

// Each doc entry selects the lines that make the coverage-gate claim, so unrelated
// mentions of an OS or a percentage elsewhere in the file cannot satisfy the check.
export const COVERAGE_DOC_MARKERS = [
  ["docs/ARCHITECTURE.md", /Coverage Job/i],
  ["docs/SECURITY_COMPLIANCE.md", /cargo-llvm-cov/],
  ["SECURITY.md", /line coverage gates/i],
  ["README.md", /Test Suite & Code Coverage/i],
  ["docs/PLAN.md", /cargo-llvm-cov|CI gates/i],
];

export function parseCiCoverage(ciYml) {
  const lines = ciYml.split(/\r?\n/);
  const start = lines.findIndex((line) => /^ {2}coverage:\s*$/.test(line));
  if (start === -1) {
    throw new Error(".github/workflows/ci.yml: coverage job not found");
  }
  let end = lines.findIndex(
    (line, index) => index > start && /^ {2}[A-Za-z0-9_-]+:\s*$/.test(line),
  );
  if (end === -1) end = lines.length;
  const body = lines.slice(start, end).join("\n");

  const osMatch = body.match(/^\s*os:\s*\[([^\]]+)\]/m);
  const osList = osMatch
    ? osMatch[1].split(",").map((item) => item.trim()).filter(Boolean)
    : [];

  const thresholdMatch = body.match(/--fail-under-lines\s+(\d+)/);
  const floors = [];
  for (const match of body.matchAll(
    /^\s*([A-Za-z0-9-]+)\)\s+FLOORS="([^"]*)"/gm,
  )) {
    const os = match[1];
    for (const spec of match[2].trim().split(/\s+/).filter(Boolean)) {
      const [suffix, floor] = spec.split(":");
      floors.push({ os, suffix, floor: Number(floor) });
    }
  }

  if (osList.length === 0) {
    throw new Error(".github/workflows/ci.yml: coverage matrix OS list not found");
  }
  if (!thresholdMatch) {
    throw new Error(".github/workflows/ci.yml: --fail-under-lines threshold not found");
  }
  if (floors.length === 0) {
    throw new Error(".github/workflows/ci.yml: per-module FLOORS not found");
  }
  return { osList, threshold: thresholdMatch[1], floors };
}

export function extractTestCounts(files) {
  const patterns = {
    "CONTRIBUTING.md": /Windows \(`?(\d+)`?\s+workspace tests/,
    "README.md": /`?(\d+)`?\s+passing workspace tests on Windows/,
    "docs/PLAN.md": /`?(\d+)`?\s+tests Windows/,
  };
  const counts = {};
  for (const [file, pattern] of Object.entries(patterns)) {
    const match = files[file]?.match(pattern);
    counts[file] = match ? Number(match[1]) : null;
  }
  return counts;
}

export function checkDocsClaims(files) {
  const errors = [];
  let ci;
  try {
    ci = parseCiCoverage(files[".github/workflows/ci.yml"] ?? "");
  } catch (error) {
    return [error.message];
  }

  for (const [file, marker] of COVERAGE_DOC_MARKERS) {
    const content = files[file];
    if (typeof content !== "string") {
      errors.push(`${file}: missing from documentation set`);
      continue;
    }
    const claim = content.split(/\r?\n/).filter((line) => marker.test(line)).join("\n");
    if (!claim) {
      errors.push(`${file}: coverage-gate claim line not found (${marker})`);
      continue;
    }
    for (const os of ci.osList) {
      if (!claim.includes(os)) {
        errors.push(`${file}: coverage claim omits CI runner ${os}`);
      }
    }
    const thresholdToken = `--fail-under-lines ${ci.threshold}`;
    if (!claim.includes(thresholdToken)) {
      errors.push(`${file}: coverage claim omits ${thresholdToken}`);
    }
    for (const { os, suffix, floor } of ci.floors) {
      const floorPattern = new RegExp(`(^|[^0-9])${floor}%`);
      const mentionsFloor = claim
        .split(/\r?\n/)
        .some((line) => line.includes(suffix) && floorPattern.test(line));
      if (!mentionsFloor) {
        errors.push(
          `${file}: coverage claim omits per-module floor ${suffix} >= ${floor}% (${os})`,
        );
      }
    }
  }

  const counts = extractTestCounts(files);
  for (const [file, count] of Object.entries(counts)) {
    if (count === null) {
      errors.push(`${file}: Windows workspace test count not found`);
    }
  }
  const canonicalFile = counts["CONTRIBUTING.md"] !== null ? "CONTRIBUTING.md" : presentFirst(counts);
  if (canonicalFile) {
    const expected = counts[canonicalFile];
    for (const [file, count] of Object.entries(counts)) {
      if (count !== null && file !== canonicalFile && count !== expected) {
        errors.push(
          `${file}: Windows test count ${count} disagrees with ${canonicalFile} (${expected})`,
        );
      }
    }
  }
  return errors;
}

function presentFirst(counts) {
  return Object.entries(counts).find(([, count]) => count !== null)?.[0] ?? null;
}

export function loadRepoFiles(root = REPO_ROOT) {
  const paths = [
    ".github/workflows/ci.yml",
    "CONTRIBUTING.md",
    "README.md",
    "SECURITY.md",
    "docs/ARCHITECTURE.md",
    "docs/SECURITY_COMPLIANCE.md",
    "docs/PLAN.md",
  ];
  const files = {};
  for (const rel of paths) {
    files[rel] = fs.readFileSync(path.join(root, rel), "utf8");
  }
  return files;
}

function main() {
  const errors = checkDocsClaims(loadRepoFiles());
  if (errors.length > 0) {
    for (const error of errors) console.error(`ERROR: ${error}`);
    process.exit(1);
  }
  const ci = parseCiCoverage(loadRepoFiles()[".github/workflows/ci.yml"]);
  const counts = extractTestCounts(loadRepoFiles());
  console.log(
    `Docs claims match ci.yml: coverage [${ci.osList.join(", ")}] --fail-under-lines ${ci.threshold}, ` +
      `${ci.floors.length} per-module floor(s), Windows tests ${counts["CONTRIBUTING.md"]}.`,
  );
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}
