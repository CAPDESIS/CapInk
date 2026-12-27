import assert from "node:assert/strict";
import test from "node:test";
import {
  DEFAULT_REPO,
  classifyBranches,
  evaluateStrictStatus,
  formatReportText,
  parseArgs,
  parsePaginatedJson,
} from "./audit-stale-branches.mjs";

test("parseArgs accepts defaults, --json, --strict, and valid --repo", () => {
  assert.deepEqual(parseArgs([]), { repo: DEFAULT_REPO, json: false, strict: false });
  assert.deepEqual(parseArgs(["--repo", "CAPDESIS/CapInk", "--json", "--strict"]), {
    repo: "CAPDESIS/CapInk",
    json: true,
    strict: true,
  });
  assert.throws(() => parseArgs(["--repo"]), /requires an OWNER\/REPO/);
  assert.throws(() => parseArgs(["--repo", "bad slug"]), /Invalid repository slug/);
  assert.throws(() => parseArgs(["--delete"]), /Unknown argument/);
});

test("parsePaginatedJson concatenates multiple JSON array pages and handles empty input", () => {
  assert.deepEqual(parsePaginatedJson(""), []);
  const raw = '[{"name":"a","note":"x[y]"}]\n[{"name":"b"}]\n[]';
  assert.deepEqual(parsePaginatedJson(raw), [
    { name: "a", note: "x[y]" },
    { name: "b" },
  ]);
  assert.throws(() => parsePaginatedJson('[{"name":"a"}'), /Malformed paginated JSON/);
});

test("classifyBranches enforces priority and never marks protected/open/no_pr for deletion", () => {
  const report = classifyBranches({
    branches: [
      "main",
      "develop",
      "release-base",
      "feat/open",
      "fix/merged",
      "chore/closed",
      "wip/no-pr",
      "fix/merged",
    ],
    pullRequests: [
      { number: 1, state: "closed", merged_at: "2026-12-01T00:00:00Z", head: { ref: "main" } },
      { number: 2, state: "closed", merged_at: "2026-12-02T00:00:00Z", head: { ref: "feat/open" } },
      { number: 3, state: "open", merged_at: null, head: { ref: "feat/open" } },
      { number: 4, state: "closed", merged_at: null, head: { ref: "fix/merged" } },
      { number: 5, state: "closed", merged_at: "2026-12-03T00:00:00Z", head: { ref: "fix/merged" } },
      { number: 6, state: "closed", merged_at: null, head: { ref: "chore/closed" } },
    ],
    defaultBranch: "release-base",
    deleteBranchOnMerge: false,
  });

  assert.equal(report.delete_branch_on_merge, false);
  assert.deepEqual(report.counts, {
    total: 7,
    protected: 3,
    open_pr: 1,
    merged_residue: 1,
    closed_unmerged_residue: 1,
    no_pr: 1,
  });
  assert.deepEqual(report.buckets.protected, ["develop", "main", "release-base"]);
  assert.deepEqual(report.buckets.open_pr, ["feat/open"]);
  assert.deepEqual(report.buckets.merged_residue, ["fix/merged"]);
  assert.deepEqual(report.buckets.closed_unmerged_residue, ["chore/closed"]);
  assert.deepEqual(report.buckets.no_pr, ["wip/no-pr"]);
  assert.deepEqual(report.safe_to_delete_candidates, ["fix/merged"]);
});

test("evaluateStrictStatus flags disabled auto-delete and residue branches", () => {
  const clean = classifyBranches({
    branches: ["main", "develop", "feat/live"],
    pullRequests: [{ number: 10, state: "open", merged_at: null, head: { ref: "feat/live" } }],
    deleteBranchOnMerge: true,
  });
  assert.deepEqual(evaluateStrictStatus(clean), { ok: true, issues: [] });

  const dirty = classifyBranches({
    branches: ["main", "fix/old", "fix/abandoned"],
    pullRequests: [
      { number: 11, state: "closed", merged_at: "2026-12-01T00:00:00Z", head: { ref: "fix/old" } },
      { number: 12, state: "closed", merged_at: null, head: { ref: "fix/abandoned" } },
    ],
    deleteBranchOnMerge: false,
  });
  const status = evaluateStrictStatus(dirty);
  assert.equal(status.ok, false);
  assert.equal(status.issues.length, 3);
  const text = formatReportText(DEFAULT_REPO, dirty);
  assert.match(text, /delete_branch_on_merge: false/);
  assert.match(text, /- fix\/old/);
});
