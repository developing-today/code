// Contract test for the private-staging evidence (issue #14565).
//
// Oracle: the jq predicates in PR #12569's promote workflow
// (cold-store-rehydrator-promote.yml) that bind staging evidence to the
// exact uploaded version before promotion. checkEvidence() in
// staging-smoke.mjs mirrors those predicates; this test proves the
// evidence the staging workflow emits satisfies them, that a wrong
// binding is rejected, and that the smoke checks pass against a stub
// staging Worker answering like src/index.js does.
//
// Run: node test/staging-evidence.test.mjs

import assert from "node:assert/strict";
import { buildEvidence, checkEvidence, runSmoke } from "../staging-smoke.mjs";

const binding = {
  uploadRunId: "12345678901",
  versionId: "123e4567-e89b-12d3-a456-426614174000",
  workerSha: "5e2641cb8e33c3651536c0dd00284faba02d8b9f",
};

const passingChecks = [
  { name: "health", ok: true, detail: "status=200" },
  { name: "version_matches_worker_sha", ok: true, detail: "status=200" },
];

// 1. Evidence built from passing checks satisfies the promote contract.
const evidence = buildEvidence({ ...binding, stagingWorker: "cold-store-rehydrator-staging", checks: passingChecks });
assert.deepEqual(checkEvidence(evidence, binding), []);
assert.equal(evidence.result, "passed");
assert.equal(evidence.isolated_private_staging, true);
assert.equal(evidence.production_secrets_used, false);
assert.equal(evidence.production_resources_touched, false);

// 2. A failed check flips result and breaks the contract.
const failed = buildEvidence({
  ...binding,
  stagingWorker: "cold-store-rehydrator-staging",
  checks: [{ name: "health", ok: false, detail: "status=500" }],
});
assert.equal(failed.result, "failed");
assert.ok(checkEvidence(failed, binding).length > 0);

// 3. Evidence bound to a different upload is rejected.
assert.ok(checkEvidence(evidence, { ...binding, uploadRunId: "999" }).length > 0);
assert.ok(checkEvidence(evidence, { ...binding, versionId: "123e4567-e89b-12d3-a456-426614174999" }).length > 0);
assert.ok(checkEvidence(evidence, { ...binding, workerSha: "0".repeat(40) }).length > 0);

// 4. Smoke against a stub Worker with src/index.js's behaviour passes,
//    including the exact-SHA /version answer.
const stubFetch = async (url, init = {}) => {
  const path = new URL(url).pathname;
  const json = (status, body) => ({ status, json: async () => body });
  if (path === "/health") return json(200, { ok: true });
  if (path === "/version") return json(200, { ok: true, service: "cold-store-rehydrator", version: binding.workerSha });
  if (path.startsWith("/fetch/")) {
    if (init.headers?.Authorization !== "Bearer staging-key") return json(401, { ok: false });
    return json(404, { ok: false });
  }
  return json(404, { ok: false });
};
const checks = await runSmoke({
  baseUrl: "https://cold-store-rehydrator-staging.example.workers.dev",
  apiKey: "staging-key",
  workerSha: binding.workerSha,
  fetchImpl: stubFetch,
});
assert.equal(checks.length, 4);
assert.ok(checks.every((c) => c.ok), JSON.stringify(checks));

// 5. A staging Worker serving a different commit fails the smoke.
const wrongShaChecks = await runSmoke({
  baseUrl: "https://cold-store-rehydrator-staging.example.workers.dev",
  apiKey: "staging-key",
  workerSha: "0".repeat(40),
  fetchImpl: stubFetch,
});
assert.ok(wrongShaChecks.some((c) => c.name === "version_matches_worker_sha" && !c.ok));

console.log("staging-evidence.test.mjs: all assertions passed");
