#!/usr/bin/env node
// Guards the PW.8 CET Shadow Stack claim in docs/SECURITY_COMPLIANCE.md against
// the source of truth in .cargo/config.toml and the Windows release assets in
// .github/workflows/release.yml.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const DOC_PATH = "docs/SECURITY_COMPLIANCE.md";
const CARGO_CONFIG_PATH = ".cargo/config.toml";
const RELEASE_WORKFLOW_PATH = ".github/workflows/release.yml";

export function parseCargoCetTargets(cargoConfig) {
  const targetFlags = new Map();
  let section = null;
  for (const rawLine of cargoConfig.split(/\r?\n/)) {
    const line = rawLine.replace(/#.*$/, "").trim();
    if (!line) continue;
    const targetSection = line.match(/^\[target\.(.+)\]$/);
    if (targetSection) {
      section = targetSection[1].trim().replace(/^"|"$/g, "");
      if (!targetFlags.has(section)) targetFlags.set(section, []);
      continue;
    }
    if (line.startsWith("[")) {
      section = null;
      continue;
    }
    if (section) targetFlags.get(section).push(line);
  }

  const windowsTargets = [];
  const cetTargets = new Set();
  for (const [target, lines] of targetFlags) {
    if (!target.includes("windows")) continue;
    windowsTargets.push(target);
    if (lines.some((line) => /\/CETCOMPAT(?!:NO)\b/.test(line))) {
      cetTargets.add(target);
    }
  }
  return { windowsTargets, cetTargets };
}

export function parseWindowsReleaseAssets(releaseYml) {
  const entries = [];
  let current = null;
  for (const rawLine of releaseYml.split(/\r?\n/)) {
    const line = rawLine.trimEnd();
    const labelMatch = line.match(/^\s*-\s+label:\s*(\S+)\s*$/);
    if (labelMatch) {
      current = { label: labelMatch[1], target: null, asset: null };
      entries.push(current);
      continue;
    }
    if (!current) continue;
    const targetMatch = line.match(/^\s+target:\s*(\S+)\s*$/);
    if (targetMatch) {
      current.target = targetMatch[1];
      continue;
    }
    const assetMatch = line.match(/^\s+asset:\s*(\S+)\s*$/);
    if (assetMatch) current.asset = assetMatch[1];
  }
  return entries.filter((entry) => entry.target && entry.target.includes("windows"));
}

export function extractPw8Row(securityDoc) {
  const row = securityDoc
    .split(/\r?\n/)
    .find((line) => /^\|\s*\*\*PW\.8\*\*\s*\|/.test(line));
  if (!row) {
    throw new Error(`${DOC_PATH}: PW.8 table row not found`);
  }
  return row;
}

export function checkCetClaim({ cargoConfig, releaseYml, securityDoc }) {
  const errors = [];
  const { windowsTargets, cetTargets } = parseCargoCetTargets(cargoConfig);
  if (windowsTargets.length === 0) {
    return [`${CARGO_CONFIG_PATH}: no Windows target sections found`];
  }

  let row;
  try {
    row = extractPw8Row(securityDoc);
  } catch (error) {
    return [error.message];
  }

  const releaseWindows = parseWindowsReleaseAssets(releaseYml);
  if (releaseWindows.length === 0) {
    errors.push(`${RELEASE_WORKFLOW_PATH}: no Windows release assets found`);
  }

  if (!row.includes(CARGO_CONFIG_PATH)) {
    errors.push(`${DOC_PATH}: PW.8 must cite ${CARGO_CONFIG_PATH} as the source of /CETCOMPAT flags`);
  }
  if (!row.includes(RELEASE_WORKFLOW_PATH)) {
    errors.push(`${DOC_PATH}: PW.8 must cite ${RELEASE_WORKFLOW_PATH} for the published Windows assets`);
  }

  const x64Cet = cetTargets.has("x86_64-pc-windows-msvc");
  const arm64Cet = cetTargets.has("aarch64-pc-windows-msvc");
  if (!x64Cet && !arm64Cet) {
    errors.push(`${CARGO_CONFIG_PATH}: no Windows target enables /CETCOMPAT`);
  }

  if (x64Cet && !arm64Cet) {
    const qualified = "CET Shadow Stack (`/CETCOMPAT`) on Windows x86_64 only";
    if (!row.includes(qualified)) {
      errors.push(
        `${DOC_PATH}: PW.8 must qualify CETCOMPAT as "on Windows x86_64 only" because ${CARGO_CONFIG_PATH} enables /CETCOMPAT only for x86_64-pc-windows-msvc`,
      );
    }
  }
  if (arm64Cet && /Windows x86_64 only/i.test(row)) {
    errors.push(
      `${DOC_PATH}: PW.8 says "Windows x86_64 only" but ${CARGO_CONFIG_PATH} enables /CETCOMPAT for aarch64-pc-windows-msvc`,
    );
  }

  const hasWithoutCetClaim = /without\s+`\/CETCOMPAT`/i.test(row);
  for (const entry of releaseWindows) {
    const hasCet = cetTargets.has(entry.target);
    if (!row.includes(entry.target)) {
      errors.push(
        hasCet
          ? `${DOC_PATH}: PW.8 must name release target ${entry.target} as /CETCOMPAT-enabled`
          : `${DOC_PATH}: PW.8 must name release target ${entry.target} excluded from /CETCOMPAT`,
      );
    }
    if (entry.asset && !hasCet && !row.includes(entry.asset)) {
      errors.push(
        `${DOC_PATH}: PW.8 must name excluded arm64 asset ${entry.asset} for ${entry.target}`,
      );
    }
    if (!hasCet) {
      if (!hasWithoutCetClaim) {
        errors.push(
          `${DOC_PATH}: PW.8 must state that ${entry.target} (${entry.asset}) is built without \`/CETCOMPAT\``,
        );
      }
      const armOnlyCet = new RegExp(
        `\`?${entry.target.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\`?[^.;|]*uses\\s+\`?/CETCOMPAT`,
        "i",
      );
      if (armOnlyCet.test(row)) {
        errors.push(
          `${DOC_PATH}: PW.8 incorrectly claims ${entry.target} uses /CETCOMPAT but ${CARGO_CONFIG_PATH} disables it`,
        );
      }
    }
  }

  return errors;
}

export function loadRepoFiles(root = REPO_ROOT) {
  const read = (relative) => fs.readFileSync(path.join(root, relative), "utf8");
  return {
    cargoConfig: read(CARGO_CONFIG_PATH),
    releaseYml: read(RELEASE_WORKFLOW_PATH),
    securityDoc: read(DOC_PATH),
  };
}

export function run(root = REPO_ROOT) {
  try {
    return checkCetClaim(loadRepoFiles(root));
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
    "OK: PW.8 /CETCOMPAT claim matches .cargo/config.toml and release.yml (x86_64 only, arm64 asset excluded).",
  );
}
