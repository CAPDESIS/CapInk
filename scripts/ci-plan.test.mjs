import { strict as assert } from "node:assert";
import { test } from "node:test";
import { plan, partition } from "./ci-plan.mjs";

function verify(legs, rosetta) {
  assert.equal(legs.length, 5);
  const mac = legs.filter((leg) => leg.os === "macos-latest");
  assert.equal(mac.length, 1);
  assert.equal(mac[0].target, "aarch64-apple-darwin");
  const targets = legs.flatMap((leg) => leg.extra ? [leg, leg.extra] : [leg]);
  assert.deepEqual(targets.map((leg) => leg.target).sort(), [
    "aarch64-apple-darwin", "aarch64-pc-windows-msvc", "aarch64-unknown-linux-gnu",
    ...(rosetta ? ["x86_64-apple-darwin"] : []),
    "x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu",
  ]);
  assert.equal(new Set(targets.map((leg) => leg.asset)).size, targets.length);
  assert.equal(new Set(targets.map((leg) => leg.label)).size, targets.length);
  if (rosetta) {
    assert.equal(mac[0].extra.label, "macos-x86_64");
    assert.equal(mac[0].extra.asset, "capink-macos-x86_64");
    assert.equal(mac[0].extra.rosetta, true);
  } else {
    assert.equal(mac[0].extra, undefined);
  }
}

test("push runs six targets using one Mac for both binaries", () => verify(plan("push"), true));
test("ordinary PR preserves all five existing targets", () => verify(plan("pull_request", ["app.rs"], "fix/app"), false));
test("PR modifying the execution plan exercises both binaries", () => {
  for (const path of [".github/workflows/ci.yml", ".github/actions/ci-build/action.yml", "scripts/ci-plan.mjs"]) {
    verify(plan("pull_request", ["app.rs", path], "ci/refactor"), true);
  }
});
test("promotion PRs test the same six binaries as push, even for docs only", () => {
  const release = "fleet-release/" + "a".repeat(40) + "-" + "b".repeat(40);
  for (const paths of [["AGENTS.md"], ["docs/manual.md"], ["app.rs"]]) {
    const legs = plan("pull_request", paths, release);
    verify(legs, true);
    assert.deepEqual(partition(legs), partition(plan("push")));
    verify(plan("pull_request", paths, "fix/" + release), false);
  }
});
test("a missing PR branch cannot silently drop the Intel target", () => {
  for (const ref of [undefined, "", " ", null]) {
    assert.throws(() => plan("pull_request", ["AGENTS.md"], ref));
  }
});
test("missing evidence cannot reduce the matrix", () => {
  assert.throws(() => plan("pull_request"));
  assert.throws(() => plan("other", []));
});

test("require actual benchmarks and all P01 through P09 checks, including the mixed DPI pair", async () => {
  const { verifyReport } = await import("../.github/actions/ci-build/check-report.mjs");
  const checks = ["P01", "P02", "P03", "P04_P08", "P05", "P06", "P07", "P09"]
    .map((key) => [key + "_fixture", true, "ok"]);
  const report = { passed: true, checks, bench_segments_per_sec: 4 };
  verifyReport(report);
  for (const invalid of [
    { passed: "true" }, { checks: [] }, { checks: checks.slice(1) },
    { checks: [...checks, ["extra", false]] }, { bench_segments_per_sec: 0 },
  ]) assert.throws(() => verifyReport({ ...report, ...invalid }));
});

test("one macOS worker carries all Apple targets, other workers are unchanged", () => {
  for (const event of ["push", "pull_request"]) {
    const expected = plan(event, ["app.rs"], "fix/app");
    const { matrix, mac } = partition(expected);
    assert.equal(matrix.length, 4);
    assert.ok(matrix.every((leg) => !leg.os.startsWith("macos-")));
    assert.deepEqual([...matrix, mac], expected);
    assert.equal(mac.extra?.rosetta === true, event === "push");
    for (const invalid of [matrix, [...expected, mac], expected.slice(1)]) {
      assert.throws(() => partition(invalid));
    }
  }
});
