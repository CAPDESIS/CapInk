import assert from "node:assert/strict";
import test from "node:test";

import { checkWorkflowSecurity, loadWorkflowFiles } from "./check-workflow-security.mjs";

test("repository workflows enforce concurrency, persist-credentials: false, and PR cache scoping", () => {
  const workflows = loadWorkflowFiles();
  assert.deepEqual(checkWorkflowSecurity(workflows), []);
});

test("mirror.yml without concurrency or with cancel-in-progress: true fails", () => {
  const workflows = loadWorkflowFiles();
  const noConcurrency = {
    ...workflows,
    ".github/workflows/mirror.yml": workflows[".github/workflows/mirror.yml"].replace(
      /^concurrency:\n(?:[ \t]+.*\n)+/m,
      "",
    ),
  };
  assert.ok(
    checkWorkflowSecurity(noConcurrency).some((e) => e.includes("mirror.yml: missing top-level concurrency")),
  );

  const canceling = {
    ...workflows,
    ".github/workflows/mirror.yml": workflows[".github/workflows/mirror.yml"].replace(
      "cancel-in-progress: false",
      "cancel-in-progress: true",
    ),
  };
  assert.ok(
    checkWorkflowSecurity(canceling).some((e) => e.includes("mirror.yml: concurrency must set cancel-in-progress: false")),
  );
});

test("removing persist-credentials: false from any checkout fails", () => {
  const workflows = loadWorkflowFiles();
  const broken = {
    ...workflows,
    ".github/workflows/deploy-site.yml": workflows[".github/workflows/deploy-site.yml"].replace(
      "persist-credentials: false",
      "persist-credentials: true",
    ),
  };
  assert.ok(
    checkWorkflowSecurity(broken).some(
      (e) => e.includes("deploy-site.yml") && e.includes("persist-credentials: false"),
    ),
  );
});

test("unscoped rust-cache prefix-key or missing save-if in ci.yml fails", () => {
  const workflows = loadWorkflowFiles();
  const badPrefix = {
    ...workflows,
    ".github/workflows/ci.yml": workflows[".github/workflows/ci.yml"].replace(
      'prefix-key: "v2-msrv-${{ github.ref }}"',
      'prefix-key: "v2-msrv"',
    ),
  };
  assert.ok(
    checkWorkflowSecurity(badPrefix).some((e) => e.includes("prefix-key must include github.ref or github.sha")),
  );

  const badSaveIf = {
    ...workflows,
    ".github/workflows/ci.yml": workflows[".github/workflows/ci.yml"].replace(
      "save-if: ${{ github.event_name != 'pull_request' }}",
      "save-if: true",
    ),
  };
  assert.ok(
    checkWorkflowSecurity(badSaveIf).some((e) => e.includes("must set save-if")),
  );
});

test("unguarded setup-node npm cache in ci.yml fails", () => {
  const workflows = loadWorkflowFiles();
  const badNodeCache = {
    ...workflows,
    ".github/workflows/ci.yml": workflows[".github/workflows/ci.yml"].replace(
      "cache: ${{ github.event_name != 'pull_request' && 'npm' || '' }}",
      "cache: npm",
    ),
  };
  assert.ok(
    checkWorkflowSecurity(badNodeCache).some((e) => e.includes("setup-node cache must be disabled on pull_request")),
  );
});
