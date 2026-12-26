// #148: a failed run after merge must end up in an issue. The reporter is run
// for real against a fake gh that records what it was asked to write.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { chmodSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const REPO = "CAPDESIS/CapInk";

const FAKE_GH = `#!/usr/bin/env node
const fs = require("fs");
const args = process.argv.slice(2);
if (args.join(" ").startsWith(process.env.FAKE_FAIL || "(none)")) process.exit(1);
if (args[0] === "api" && args[1].endsWith("/jobs")) console.log(JSON.stringify({ jobs: JSON.parse(process.env.FAKE_JOBS) }));
else if (args[0] === "api") {
  // The list honours the label filter, as the REST API does.
  const label = new URL(args[1], "https://api.github.com/").searchParams.get("labels");
  const issues = JSON.parse(process.env.FAKE_ISSUES);
  console.log(JSON.stringify(issues.filter((issue) => !label || (issue.labels || []).includes(label))));
} else if (args[0] !== "label") fs.appendFileSync(process.env.FAKE_WRITES, JSON.stringify(args) + "\\n");
`;

function report(t, run = {}, { issues = [], jobs = [], fail = "" } = {}) {
  const work = mkdtempSync(path.join(tmpdir(), "capink-report-"));
  t.after(() => rmSync(work, { recursive: true, force: true }));
  writeFileSync(path.join(work, "gh"), FAKE_GH);
  chmodSync(path.join(work, "gh"), 0o755);
  const writes = path.join(work, "writes");
  writeFileSync(writes, "");
  const result = spawnSync("bash", ["scripts/report-failed-run.sh"], {
    cwd: ROOT,
    encoding: "utf8",
    timeout: 15000,
    env: {
      PATH: `${work}:${path.dirname(process.execPath)}:${process.env.PATH}`,
      GITHUB_REPOSITORY: REPO,
      RUN_ID: "7",
      RUN_NAME: "Deploy Landing (capink.pro)",
      RUN_URL: "https://github.com/CAPDESIS/CapInk/actions/runs/7",
      RUN_SHA: "a".repeat(40),
      RUN_BRANCH: "main",
      RUN_EVENT: "push",
      RUN_CONCLUSION: "failure",
      RUN_REPOSITORY: REPO,
      ...run,
      FAKE_ISSUES: JSON.stringify(issues),
      FAKE_JOBS: JSON.stringify(jobs),
      FAKE_WRITES: writes,
      FAKE_FAIL: fail,
    },
  });
  const calls = readFileSync(writes, "utf8").split("\n").filter(Boolean).map((line) => JSON.parse(line));
  return { code: result.status, calls };
}

test("a failed deploy opens an issue that links the run", (t) => {
  const issues = [
    { number: 3, title: "CI failure: Release", labels: ["ci-failure"] },
    // Same title, but not opened by the reporter.
    { number: 4, title: "CI failure: Deploy Landing (capink.pro)" },
  ];
  const { code, calls } = report(t, {}, { issues });
  assert.equal(code, 0);
  assert.equal(calls.length, 1);
  assert.deepEqual(calls[0].slice(0, 2), ["issue", "create"]);
  assert.equal(calls[0][calls[0].indexOf("--title") + 1], "CI failure: Deploy Landing (capink.pro)");
  assert.equal(calls[0][calls[0].indexOf("--label") + 1], "ci-failure");
  assert.match(calls[0].at(-1), /actions\/runs\/7/);
});

test("the next failure comments on the open issue instead of opening another", (t) => {
  const issues = [{ number: 12, title: "CI failure: Deploy Landing (capink.pro)", labels: ["ci-failure"] }];
  const { calls } = report(t, {}, { issues });
  assert.deepEqual(calls.map((call) => call.slice(0, 3)), [["issue", "comment", "12"]]);
});

test("a run that timed out or could not start is reported too", (t) => {
  for (const conclusion of ["timed_out", "startup_failure"]) {
    const { code, calls } = report(t, { RUN_CONCLUSION: conclusion });
    assert.equal(code, 0, conclusion);
    assert.deepEqual(calls.map((call) => call.slice(0, 2)), [["issue", "create"]], conclusion);
  }
});

test("success, pull requests and forks write nothing", (t) => {
  for (const run of [
    { RUN_CONCLUSION: "success" },
    { RUN_CONCLUSION: "skipped" },
    { RUN_EVENT: "pull_request" },
    { RUN_REPOSITORY: "someone/CapInk" },
  ]) {
    assert.deepEqual(report(t, run), { code: 0, calls: [] }, JSON.stringify(run));
  }
});

test("a job stopped half way is reported, a run replaced while waiting is not", (t) => {
  const run = { RUN_CONCLUSION: "cancelled" };
  const stopped = report(t, run, { jobs: [{ conclusion: "cancelled", steps: [{ name: "lftp" }] }] });
  assert.deepEqual(stopped.calls.map((call) => call[1]), ["create"]);
  assert.deepEqual(report(t, run, { jobs: [{ conclusion: "cancelled", steps: [] }] }), { code: 0, calls: [] });
});

test("the reporter fails when it cannot read the open issues", (t) => {
  const { code, calls } = report(t, {}, { fail: `api repos/${REPO}/issues` });
  assert.notEqual(code, 0);
  assert.deepEqual(calls, []);
});

// workflow_run matches by name: a renamed or new workflow would go unreported.
test("every workflow that runs on a push is watched by name", () => {
  const dir = path.join(ROOT, ".github/workflows");
  const read = (file) => readFileSync(path.join(dir, file), "utf8");
  const reporter = readdirSync(dir).find((file) => /^ {2}workflow_run:/m.test(read(file)));
  assert.ok(reporter, "no workflow reports failed runs");
  const watched = JSON.parse(read(reporter).match(/^ {4}workflows: (\[.*\])$/m)[1]);
  const pushed = readdirSync(dir)
    .filter((file) => /^ {2}push:/m.test(read(file)))
    .map((file) => read(file).match(/^name: (.+)$/m)[1].trim());
  assert.deepEqual([...watched].sort(), pushed.sort());
});
