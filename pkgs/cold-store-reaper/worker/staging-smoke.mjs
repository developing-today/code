// Private-staging smoke + evidence writer for the cold-store-rehydrator
// Worker (issue #14565). Used by
// .github/workflows/cold-store-rehydrator-private-staging.yml against the
// ISOLATED staging Worker (cold-store-rehydrator-staging) only.
//
// The evidence shape written here is the exact contract that PR #12569's
// cold-store-rehydrator-promote workflow binds before promotion:
//   schema_version == 1, upload_run_id / version_id / worker_sha bound to
//   the upload run, result == "passed", isolated_private_staging == true,
//   production_secrets_used == false, production_resources_touched == false.
// test/staging-evidence.test.mjs pins that contract.
//
// Smoke scope is deliberate: /health, /version (must answer the exact
// worker_sha being staged), an unauthenticated /fetch (401), and an
// authenticated /fetch miss against the staging D1 (404). None of these
// reach Google Drive, and the only D1 touched is the staging database.

export const EVIDENCE_SCHEMA_VERSION = 1;

const HEX64 = "0".repeat(64);

export function buildEvidence({ uploadRunId, versionId, workerSha, stagingWorker, checks }) {
  const allPassed = checks.every((c) => c.ok);
  return {
    schema_version: EVIDENCE_SCHEMA_VERSION,
    upload_run_id: String(uploadRunId),
    version_id: versionId,
    worker_sha: workerSha,
    result: allPassed ? "passed" : "failed",
    isolated_private_staging: true,
    production_secrets_used: false,
    production_resources_touched: false,
    staging_worker: stagingWorker,
    checks,
  };
}

// Mirror of the promote workflow's jq predicates (PR #12569,
// cold-store-rehydrator-promote.yml, "Bind staging evidence to the exact
// uploaded version"). Keep the two in step; the contract test fails if
// buildEvidence output stops satisfying these checks.
export function checkEvidence(evidence, { uploadRunId, versionId, workerSha }) {
  const problems = [];
  if (evidence.schema_version !== 1) problems.push("schema_version != 1");
  if (evidence.upload_run_id !== String(uploadRunId)) problems.push("upload_run_id mismatch");
  if (evidence.version_id !== versionId) problems.push("version_id mismatch");
  if (evidence.worker_sha !== workerSha) problems.push("worker_sha mismatch");
  if (evidence.result !== "passed") problems.push("result != passed");
  if (evidence.isolated_private_staging !== true) problems.push("isolated_private_staging != true");
  if (evidence.production_secrets_used !== false) problems.push("production_secrets_used != false");
  if (evidence.production_resources_touched !== false) {
    problems.push("production_resources_touched != false");
  }
  return problems;
}

export async function runSmoke({ baseUrl, apiKey, workerSha, fetchImpl = fetch }) {
  const checks = [];
  const record = (name, ok, detail) => checks.push({ name, ok, detail });

  const health = await fetchImpl(`${baseUrl}/health`);
  const healthBody = await health.json().catch(() => ({}));
  record("health", health.status === 200 && healthBody.ok === true, `status=${health.status}`);

  const version = await fetchImpl(`${baseUrl}/version`);
  const versionBody = await version.json().catch(() => ({}));
  record(
    "version_matches_worker_sha",
    version.status === 200 && versionBody.ok === true && versionBody.version === workerSha,
    `status=${version.status} version=${versionBody.version ?? "?"}`,
  );

  const unauth = await fetchImpl(`${baseUrl}/fetch/${HEX64}`);
  record("fetch_requires_auth", unauth.status === 401, `status=${unauth.status}`);

  const miss = await fetchImpl(`${baseUrl}/fetch/${HEX64}`, {
    headers: { Authorization: `Bearer ${apiKey}` },
  });
  record("fetch_authenticated_miss_is_404", miss.status === 404, `status=${miss.status}`);

  return checks;
}

async function main() {
  const required = (name) => {
    const value = process.env[name];
    if (!value) throw new Error(`${name} is required`);
    return value;
  };
  const baseUrl = required("STAGING_BASE_URL").replace(/\/$/, "");
  const apiKey = required("STAGING_API_KEY");
  const workerSha = required("WORKER_SHA");
  const uploadRunId = required("UPLOAD_RUN_ID");
  const versionId = required("VERSION_ID");
  const stagingWorker = process.env.STAGING_WORKER ?? "cold-store-rehydrator-staging";
  const outPath = process.env.EVIDENCE_PATH ?? "evidence.json";

  const checks = await runSmoke({ baseUrl, apiKey, workerSha });
  const evidence = buildEvidence({ uploadRunId, versionId, workerSha, stagingWorker, checks });
  const problems = checkEvidence(evidence, { uploadRunId, versionId, workerSha });
  if (evidence.result !== "passed" || problems.length > 0) {
    console.error(JSON.stringify({ evidence, problems }, null, 2));
    process.exit(1);
  }
  const { writeFile } = await import("node:fs/promises");
  await writeFile(outPath, `${JSON.stringify(evidence, null, 2)}\n`);
  console.log(`staging evidence written to ${outPath}: result=passed checks=${checks.length}`);
}

if (import.meta.url === `file://${process.argv[1]}`) {
  main().catch((err) => {
    console.error(err.message);
    process.exit(1);
  });
}
