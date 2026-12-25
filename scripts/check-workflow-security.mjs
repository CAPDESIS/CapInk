#!/usr/bin/env node
// Guards workflow security invariants (#90, #91, #94):
// 1. Every workflow declares top-level concurrency (and mirror.yml serializes with cancel-in-progress: false).
// 2. Every actions/checkout step sets persist-credentials: false.
// 3. Every Swatinem/rust-cache step in ci.yml scopes prefix-key by github.ref/sha and skips saving on pull_request.
// 4. Every actions/setup-node step in ci.yml using cache: guards caching off on pull_request.
// 5. deploy-site.yml never relaxes FTPS TLS verification: the certificate identity is pinned
//    separately from the TCP address (#49) and every lftp/netrc use takes that identity.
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

const FTPS_TLS_HOSTNAME = "capink-upload.hstgr.io";

// FTP_SERVER is an IPv4 literal that no certificate can match. The fleet pattern keeps TLS
// verification always on and separates identity from address: the certificate name is pinned to the
// secret IP in /etc/hosts and lftp/.netrc use that name.
export function checkFtpsTls(rel, yml) {
  const errors = [];
  if (/\bSSL_(?:VERIFY|CHECK_HOST)=["']?no\b/.test(yml) || /ssl:(?:verify-certificate|check-hostname)\s+no\b/.test(yml)) {
    errors.push(`${rel}: FTPS TLS verification must never be disabled (ssl:verify-certificate / ssl:check-hostname)`);
  }
  if (!/SSL_VERIFY="yes"/.test(yml) || !/SSL_CHECK_HOST="yes"/.test(yml)) {
    errors.push(`${rel}: FTPS must set SSL_VERIFY="yes" and SSL_CHECK_HOST="yes" unconditionally`);
  }
  const pin = yml.match(/printf '%s %s\\n' "\$FTP_SERVER" "\$FTP_TLS_HOST" \| sudo tee -a \/etc\/hosts > \/dev\/null/);
  if (!pin || !yml.includes(`FTP_TLS_HOST="${FTPS_TLS_HOSTNAME}"`)) {
    errors.push(`${rel}: FTPS must pin ${FTPS_TLS_HOSTNAME} to the secret IP in /etc/hosts without printing it`);
  }
  const opens = [...yml.matchAll(/open -p \$\{PORT\} (\S+?);/g)].map((m) => m[1]);
  if (opens.length === 0 || opens.some((target) => target !== "${FTP_TLS_HOST}")) {
    errors.push(`${rel}: every lftp open must target \${FTP_TLS_HOST}, never the raw FTP_SERVER address`);
  }
  if (!/printf 'machine %s\\n' "\$FTP_TLS_HOST"/.test(yml)) {
    errors.push(`${rel}: .netrc machine must be the TLS identity \$FTP_TLS_HOST`);
  }
  if (/FTP_SERVER is an IPv4 literal and cannot be TLS-verified/.test(yml)) {
    errors.push(`${rel}: an IPv4 FTP_SERVER must be pinned to the certificate name, not abort every deploy`);
  }
  const firstOpen = yml.indexOf("open -p ${PORT}");
  const pinAt = pin ? pin.index : -1;
  if (pinAt < 0 || firstOpen < 0 || pinAt > firstOpen) {
    errors.push(`${rel}: the /etc/hosts pin must happen before the first lftp connection`);
  }
  if (!/nothing was uploaded/.test(yml)) {
    errors.push(`${rel}: a TLS failure on first contact must abort with an explicit message before any upload`);
  }
  return errors;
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

    if (rel.endsWith("deploy-site.yml")) {
      errors.push(...checkFtpsTls(rel, yml));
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
