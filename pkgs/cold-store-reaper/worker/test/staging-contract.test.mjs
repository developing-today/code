import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { stagingConfig } from "../staging-config.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const root = dirname(here);
const workflowRoot = join(root, "../../../.github/workflows");
const productionConfig = readFileSync(join(root, "cloudflare.config.ts"), "utf8");
const stagingSource = readFileSync(join(root, "staging.mjs"), "utf8");
const stagingWorkflow = readFileSync(join(workflowRoot, "cold-store-rehydrator-private-staging.yml"), "utf8");
const promoteWorkflow = readFileSync(join(workflowRoot, "cold-store-rehydrator-promote.yml"), "utf8");
const uploadWorkflow = readFileSync(join(workflowRoot, "cold-store-rehydrator-upload.yml"), "utf8");

test("staging evidence implements every field required by the promote jq contract", () => {
  const evidenceFields = [
    "schema_version", "upload_run_id", "version_id", "worker_sha", "result",
    "isolated_private_staging", "production_secrets_used", "production_resources_touched",
    "staging_script", "bundle_sha256", "checks", "staged_at",
  ];
  for (const field of evidenceFields) {
    assert.match(stagingSource, new RegExp(`\\b${field}(?::|,)`), `evidence object must include ${field}`);
  }
  for (const field of ["schema_version", "upload_run_id", "version_id", "worker_sha", "result", "isolated_private_staging", "production_secrets_used", "production_resources_touched"]) {
    assert.match(promoteWorkflow, new RegExp(`\\.${field}\\b`), `promote workflow must validate ${field}`);
  }
  assert.match(stagingSource, /schema_version:\s*1/);
  assert.match(stagingSource, /result:\s*"passed"/);
  assert.match(stagingSource, /isolated_private_staging:\s*true/);
  assert.match(stagingSource, /production_secrets_used:\s*false/);
  assert.match(stagingSource, /production_resources_touched:\s*false/);
});

test("generated staging config differs only at the private staging identity seams", () => {
  const databaseId = "01234567-89ab-cdef-0123-456789abcdef";
  const staged = stagingConfig(productionConfig, databaseId);
  const expected = productionConfig
    .replace('name: "cold-store-rehydrator"', 'name: "cold-store-rehydrator-staging"')
    .replace('id: "15d5f460-835c-4f24-b229-222908a5b30c",\n        name: "cold-store-manifest"', `id: "${databaseId}",\n        name: "cold-store-manifest-staging"`)
    .replace('worker: "cold-store-rehydrator"', 'worker: "cold-store-rehydrator-staging"')
    .replace(
      "// The CLI carries forward the deployed secret values into versions.\n      // Names are declared here; no secret values are committed or read by CI.",
      "// Staging secrets are synthetic, supplied in-process for private smoke checks.\n      // No production secret values are read, copied, or used.",
    );
  assert.equal(staged, expected);
  assert.match(staged, /name: "cold-store-rehydrator-staging"/);
  assert.match(staged, /name: "cold-store-manifest-staging"/);
  assert.match(staged, /id: "01234567-89ab-cdef-0123-456789abcdef"/);
  assert.match(staged, /worker: "cold-store-rehydrator-staging"/);
  assert.match(staged, /BundleFlight: exports\.durableObject\(\{ storage: "sqlite" \}\)/);
  assert.throws(() => stagingConfig(productionConfig, "not-an-id"), /invalid staging D1 id/);
});

test("workflows carry the bundle and use only the staging environment and concurrency group", () => {
  assert.match(uploadWorkflow, /name: cold-store-rehydrator-bundle/);
  assert.match(uploadWorkflow, /path: \$\{\{ runner\.temp \}\}\/cold-store-rehydrator-bundle\/worker\.js/);
  assert.match(stagingWorkflow, /environment: cold-store-rehydrator-staging/);
  assert.match(stagingWorkflow, /group: cold-store-rehydrator-cloudflare-staging/);
  assert.match(stagingWorkflow, /COLD_STORE_REHYDRATOR_STAGING_CF_API_TOKEN/);
  assert.match(stagingWorkflow, /COLD_STORE_REHYDRATOR_STAGING_CF_ACCOUNT_ID/);
  assert.match(stagingWorkflow, /cold-store-rehydrator-version/);
  assert.match(stagingWorkflow, /cold-store-rehydrator-bundle/);
  assert.doesNotMatch(stagingWorkflow, /environment: cold-store-rehydrator-production/);
});

test("staging script performs all four required smoke checks", () => {
  for (const check of ["health", "fetch_requires_auth", "unknown_hash", "synthetic_row_reaches_google_exchange"]) {
    assert.match(stagingSource, new RegExp(`check\\("${check}"`));
  }
  assert.match(stagingSource, /STAGING_SCRIPT = "cold-store-rehydrator-staging"/);
  assert.match(stagingSource, /STAGING_D1_NAME = "cold-store-manifest-staging"/);
  assert.match(stagingSource, /GITHUB_ACTIONS !== "true"/);
});
