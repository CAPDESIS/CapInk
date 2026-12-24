#!/usr/bin/env node
// Guards workflow security invariants (#90, #91, #94):
// 1. Every workflow declares top-level concurrency (and mirror.yml serializes with cancel-in-progress: false).
// 2. Every actions/checkout step sets persist-credentials: false.
// 3. Every Swatinem/rust-cache step in ci.yml scopes prefix-key by github.ref/sha and skips saving on pull_request.
// 4. Every actions/setup-node step in ci.yml using cache: guards caching off on pull_request.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

function collectStepBlocks(yml, usesPrefix) {
  const lines = yml.split(/\r?\n/);
  const blocks = [];
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const match = line.match(/^(\s*)(?:-\s+)?uses:\s*([^\s#]+)/);
    if (!match || !match[2].startsWith(usesPrefix)) continue;
    const baseIndent = line.search(/\S/);
    const isListItem = /^\s*-\s+/.test(line);
    const bodyLines = [line];
    for (let j = i + 1; j < lines.length; j++) {
      const next = lines[j];
      if (!next.trim() || next.trim().startsWith("#")) {
        bodyLines.push(next);
        continue;
      }
      const nextIndent = next.search(/\S/);
      if (isListItem && nextIndent <= baseIndent) break;
      if (!isListItem && (nextIndent < baseIndent || /^\s*-\s+/.test(next) && nextIndent === baseIndent)) break;
      if (/^\s*-\s+uses:/.test(next) || /^\s*-\s+name:/.test(next) || /^\s*-\s+run:/.test(next)) {
        if (nextIndent <= baseIndent + 2) break;
      }
      bodyLines.push(next);
    }
    blocks.push({ line: i + 1, uses: match[2], text: bodyLines.join("\n") });
  }
  return blocks;
}

export function checkWorkflowSecurity(workflows) {
  const errors = [];
  const names = Object.keys(workflows).sort();
  if (names.length === 0) {
    return ["No workflow files found"];
  }

  for (const rel of names) {
    const yml = workflows[rel];
    const concurrencyMatch = yml.match(/^concurrency:\s*(?:\n(?:[ \t]+.*\n?)*)/m);
    if (!concurrencyMatch) {
      errors.push(`${rel}: missing top-level concurrency block`);
    } else if (rel.endsWith("mirror.yml")) {
      if (!/cancel-in-progress:\s*false\b/.test(concurrencyMatch[0])) {
        errors.push(`${rel}: concurrency must set cancel-in-progress: false`);
      }
    }

    const checkouts = collectStepBlocks(yml, "actions/checkout@");
    for (const step of checkouts) {
      if (!/persist-credentials:\s*false\b/.test(step.text)) {
        errors.push(`${rel}:${step.line}: actions/checkout missing persist-credentials: false`);
      }
    }

    if (rel.endsWith("ci.yml")) {
      const rustCaches = collectStepBlocks(yml, "Swatinem/rust-cache@");
      for (const step of rustCaches) {
        const prefixMatch = step.text.match(/prefix-key:\s*(.+)/);
        if (!prefixMatch || !/github\.(?:ref|sha)/.test(prefixMatch[1])) {
          errors.push(
            `${rel}:${step.line}: Swatinem/rust-cache prefix-key must include github.ref or github.sha`,
          );
        }
        if (!/save-if:\s*\$\{\{\s*github\.event_name\s*!=\s*'pull_request'\s*\}\}/.test(step.text)) {
          errors.push(
            `${rel}:${step.line}: Swatinem/rust-cache must set save-if: \${{ github.event_name != 'pull_request' }}`,
          );
        }
      }

      const setupNodes = collectStepBlocks(yml, "actions/setup-node@");
      for (const step of setupNodes) {
        const cacheMatch = step.text.match(/^\s*cache:\s*(.+)$/m);
        if (cacheMatch && !/github\.event_name\s*!=\s*'pull_request'/.test(cacheMatch[1])) {
          errors.push(
            `${rel}:${step.line}: actions/setup-node cache must be disabled on pull_request`,
          );
        }
      }
    }
  }

  return errors;
}

export function loadWorkflowFiles(root = REPO_ROOT) {
  const dir = path.join(root, ".github", "workflows");
  const files = {};
  for (const entry of fs.readdirSync(dir).sort()) {
    if (!entry.endsWith(".yml") && !entry.endsWith(".yaml")) continue;
    const rel = `.github/workflows/${entry}`;
    files[rel] = fs.readFileSync(path.join(root, rel), "utf8");
  }
  return files;
}

function main() {
  const workflows = loadWorkflowFiles();
  const errors = checkWorkflowSecurity(workflows);
  if (errors.length > 0) {
    for (const error of errors) console.error(`ERROR: ${error}`);
    process.exit(1);
  }
  const checkoutCount = Object.values(workflows).reduce(
    (sum, yml) => sum + collectStepBlocks(yml, "actions/checkout@").length,
    0,
  );
  console.log(
    `Workflow security checks passed across ${Object.keys(workflows).length} workflow(s) and ${checkoutCount} checkout step(s).`,
  );
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main();
}
