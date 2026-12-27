#!/usr/bin/env node
// Read-only branch hygiene auditor for CAPDESIS/CapInk (#66).
// Classifies remote branches against pull request history and reports whether
// GitHub's `delete_branch_on_merge` setting is enabled. Never deletes branches
// or mutates repository settings.

import { execFileSync } from "node:child_process";
import { fileURLToPath } from "node:url";

export const DEFAULT_REPO = "CAPDESIS/CapInk";
export const DEFAULT_PROTECTED = Object.freeze(["main", "develop"]);

/**
 * Parses CLI flags for the read-only branch auditor.
 * @param {string[]} argv
 */
export function parseArgs(argv) {
  let repo = DEFAULT_REPO;
  let json = false;
  let strict = false;
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--json") {
      json = true;
    } else if (arg === "--strict") {
      strict = true;
    } else if (arg === "--repo") {
      const value = argv[i + 1];
      if (!value || value.startsWith("-")) {
        throw new Error("--repo requires an OWNER/REPO value");
      }
      if (!/^[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+$/.test(value)) {
        throw new Error(`Invalid repository slug: ${value}`);
      }
      repo = value;
      i += 1;
    } else {
      throw new Error(`Unknown argument: ${arg}`);
    }
  }
  return { repo, json, strict };
}

/**
 * Parses JSON output produced by `gh api --paginate` (one JSON array per line/page).
 * @param {string} raw
 * @returns {unknown[]}
 */
export function parsePaginatedJson(raw) {
  const trimmed = raw.trim();
  if (!trimmed) return [];
  const items = [];
  let depth = 0;
  let start = -1;
  let inString = false;
  let escaped = false;
  for (let i = 0; i < trimmed.length; i += 1) {
    const ch = trimmed[i];
    if (inString) {
      if (escaped) {
        escaped = false;
      } else if (ch === "\\") {
        escaped = true;
      } else if (ch === '"') {
        inString = false;
      }
      continue;
    }
    if (ch === '"') {
      inString = true;
    } else if (ch === "[") {
      if (depth === 0) start = i;
      depth += 1;
    } else if (ch === "]") {
      depth -= 1;
      if (depth === 0 && start !== -1) {
        const page = JSON.parse(trimmed.slice(start, i + 1));
        if (Array.isArray(page)) {
          items.push(...page);
        }
        start = -1;
      }
    }
  }
  if (depth !== 0) {
    throw new Error("Malformed paginated JSON array output");
  }
  return items;
}

/**
 * Classifies remote branches strictly without deleting anything.
 *
 * Buckets (mutually exclusive, priority order):
 * - `protected`: `main`, `develop`, or repo `defaultBranch`
 * - `open_pr`: has at least one open pull request
 * - `merged_residue`: no open PR, at least one merged PR
 * - `closed_unmerged_residue`: no open or merged PR, at least one closed PR
 * - `no_pr`: no associated pull request (never flagged for automatic cleanup)
 */
export function classifyBranches({
  branches,
  pullRequests,
  protectedBranches = DEFAULT_PROTECTED,
  defaultBranch = "main",
  deleteBranchOnMerge = false,
}) {
  const protectedSet = new Set([...protectedBranches, defaultBranch].filter(Boolean));
  const byHead = new Map();
  for (const pr of pullRequests) {
    const head = pr?.head?.ref ?? pr?.head;
    if (typeof head !== "string" || !head) continue;
    if (!byHead.has(head)) byHead.set(head, []);
    byHead.get(head).push({
      number: pr.number,
      state: pr.state,
      merged: Boolean(pr.merged ?? pr.merged_at),
    });
  }

  const buckets = {
    protected: [],
    open_pr: [],
    merged_residue: [],
    closed_unmerged_residue: [],
    no_pr: [],
  };

  const uniqueBranches = [...new Set(branches)].sort();
  for (const name of uniqueBranches) {
    if (protectedSet.has(name)) {
      buckets.protected.push(name);
      continue;
    }
    const prs = byHead.get(name) ?? [];
    if (prs.length === 0) {
      buckets.no_pr.push(name);
    } else if (prs.some((p) => p.state === "open")) {
      buckets.open_pr.push(name);
    } else if (prs.some((p) => p.merged)) {
      buckets.merged_residue.push(name);
    } else {
      buckets.closed_unmerged_residue.push(name);
    }
  }

  return {
    delete_branch_on_merge: Boolean(deleteBranchOnMerge),
    counts: {
      total: uniqueBranches.length,
      protected: buckets.protected.length,
      open_pr: buckets.open_pr.length,
      merged_residue: buckets.merged_residue.length,
      closed_unmerged_residue: buckets.closed_unmerged_residue.length,
      no_pr: buckets.no_pr.length,
    },
    buckets,
    // Only merged PR residue is safe for maintainer-approved cleanup without inspecting commit loss.
    safe_to_delete_candidates: [...buckets.merged_residue],
  };
}

/**
 * Evaluates whether `--strict` mode should fail.
 * @param {ReturnType<typeof classifyBranches>} report
 */
export function evaluateStrictStatus(report) {
  const issues = [];
  if (!report.delete_branch_on_merge) {
    issues.push("delete_branch_on_merge is disabled");
  }
  if (report.counts.merged_residue > 0) {
    issues.push(`${report.counts.merged_residue} merged residue branch(es) remain`);
  }
  if (report.counts.closed_unmerged_residue > 0) {
    issues.push(
      `${report.counts.closed_unmerged_residue} closed-unmerged residue branch(es) remain`,
    );
  }
  return { ok: issues.length === 0, issues };
}

/**
 * Formats a concise human-readable report.
 * @param {string} repo
 * @param {ReturnType<typeof classifyBranches>} report
 */
export function formatReportText(repo, report) {
  const lines = [
    `Branch hygiene audit (read-only): ${repo}`,
    `  delete_branch_on_merge: ${report.delete_branch_on_merge}`,
    `  total: ${report.counts.total}`,
    `  protected: ${report.counts.protected}`,
    `  open_pr: ${report.counts.open_pr}`,
    `  merged_residue: ${report.counts.merged_residue}`,
    `  closed_unmerged_residue: ${report.counts.closed_unmerged_residue}`,
    `  no_pr: ${report.counts.no_pr}`,
  ];
  if (report.safe_to_delete_candidates.length > 0) {
    lines.push("  merged residue candidates (maintainer review before deleting):");
    for (const name of report.safe_to_delete_candidates) {
      lines.push(`    - ${name}`);
    }
  }
  return lines.join("\n");
}

function ghApi(endpoint, paginate = false) {
  const args = ["api", endpoint];
  if (paginate) args.push("--paginate");
  return execFileSync("gh", args, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
}

function main() {
  const opts = parseArgs(process.argv.slice(2));
  const repoMeta = JSON.parse(ghApi(`repos/${opts.repo}`));
  const branches = parsePaginatedJson(ghApi(`repos/${opts.repo}/branches`, true)).map(
    (item) => item.name,
  );
  const pullRequests = parsePaginatedJson(
    ghApi(`repos/${opts.repo}/pulls?state=all`, true),
  );
  const report = classifyBranches({
    branches,
    pullRequests,
    defaultBranch: repoMeta.default_branch,
    deleteBranchOnMerge: repoMeta.delete_branch_on_merge,
  });

  if (opts.json) {
    process.stdout.write(`${JSON.stringify({ repo: opts.repo, ...report }, null, 2)}\n`);
  } else {
    process.stdout.write(`${formatReportText(opts.repo, report)}\n`);
  }

  if (opts.strict) {
    const status = evaluateStrictStatus(report);
    if (!status.ok) {
      process.stderr.write(`Branch hygiene check failed: ${status.issues.join("; ")}\n`);
      process.exitCode = 1;
    }
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main();
}
