// Trusted, isolated private staging for the cold-store-rehydrator Worker.
// Strictly parse all arguments before any subprocess, request, or file write.
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { stagingConfig } from "./staging-config.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const STAGING_SCRIPT = "cold-store-rehydrator-staging";
const STAGING_D1_NAME = "cold-store-manifest-staging";
const STAGING_URL = `https://${STAGING_SCRIPT}.developing-today.workers.dev`;
const args = process.argv.slice(2);

function usageError(message) {
  console.error(`${message}\nusage: staging.mjs --bundle <path> --upload-run-id <run-id> --version-id <id> --worker-sha <sha>`);
  process.exit(2);
}

const options = new Map();
for (let i = 0; i < args.length; i += 1) {
  const key = args[i];
  if (!["--bundle", "--upload-run-id", "--version-id", "--worker-sha"].includes(key)) {
    usageError(`unrecognized argument: ${key}`);
  }
  if (options.has(key)) usageError(`duplicate argument: ${key}`);
  const value = args[i + 1];
  if (!value || value.startsWith("--")) usageError(`${key} needs a value`);
  options.set(key, value);
  i += 1;
}
for (const key of ["--bundle", "--upload-run-id", "--version-id", "--worker-sha"]) {
  if (!options.has(key)) usageError(`${key} is required`);
}
const bundlePath = options.get("--bundle");
const uploadRunId = options.get("--upload-run-id");
const versionId = options.get("--version-id");
const workerSha = options.get("--worker-sha");
if (!/^[0-9]+$/.test(uploadRunId)) usageError("--upload-run-id must be decimal digits");
if (!/^[0-9a-fA-F-]{36}$/.test(versionId)) usageError("--version-id must be a UUID");
if (!/^[0-9a-f]{40}$/.test(workerSha)) usageError("--worker-sha must be a 40-character lowercase git SHA");
if (process.env.GITHUB_ACTIONS !== "true") throw new Error("staging.mjs is restricted to GitHub Actions");
if (process.env.CSR_CHECK_ARGS_ONLY === "1") process.exit(0);
if (process.argv[1] && /(?:^|\/)deploy\.mjs$/.test(process.argv[1])) {
  throw new Error("refusing to run staging logic under the production deploy script name");
}
if (!existsSync(bundlePath)) throw new Error(`Worker bundle not found at ${bundlePath}`);

const apiToken = requireEnv("COLD_STORE_REHYDRATOR_STAGING_CF_API_TOKEN");
const accountId = requireEnv("COLD_STORE_REHYDRATOR_STAGING_CF_ACCOUNT_ID");
const cfModule = requireEnv("CSR_CF_MODULE");
const wranglerModule = requireEnv("CSR_WRANGLER_MODULE");
const stage = mkdtempSync(join(tmpdir(), `cold-store-rehydrator-staging-${process.env.GITHUB_RUN_ID}-`));
mkdirSync(join(stage, "dist"), { recursive: true });
mkdirSync(join(stage, "node_modules"), { recursive: true });
const bundle = join(stage, "dist", "worker.js");
copyFileSync(bundlePath, bundle);
const productionConfig = readFileSync(join(here, "cloudflare.config.ts"), "utf8");
for (const [name, target] of [["cf", cfModule], ["wrangler", wranglerModule]]) {
  if (!existsSync(target)) throw new Error(`${target} is missing from the pinned deploy-tool closure`);
  execFileSync("ln", ["-s", target, join(stage, "node_modules", name)]);
}
const pkg = JSON.parse(readFileSync(join(here, "package.json"), "utf8"));
const wranglerPkg = JSON.parse(readFileSync(join(wranglerModule, "package.json"), "utf8"));
pkg.devDependencies = { ...pkg.devDependencies, wrangler: wranglerPkg.version };
writeFileSync(join(stage, "package.json"), `${JSON.stringify(pkg, null, 2)}\n`);
const env = {
  ...process.env,
  CLOUDFLARE_API_TOKEN: apiToken,
  CLOUDFLARE_ACCOUNT_ID: accountId,
  DO_NOT_TRACK: "1",
};
const apiRoot = `https://api.cloudflare.com/client/v4/accounts/${accountId}`;
async function api(path, init = {}) {
  const response = await fetch(`${apiRoot}${path}`, {
    ...init,
    headers: {
      authorization: `Bearer ${apiToken}`,
      ...(init.body instanceof FormData ? {} : { "content-type": "application/json" }),
      ...init.headers,
    },
  });
  let body;
  try { body = await response.json(); } catch { throw new Error(`Cloudflare API returned non-JSON HTTP ${response.status}`); }
  if (!response.ok || body.success !== true) {
    const messages = (body.errors ?? []).map((error) => error.message).join("; ");
    throw new Error(`Cloudflare API request failed (HTTP ${response.status})${messages ? `: ${messages}` : ""}`);
  }
  return body.result;
}

async function ensureStagingDatabase() {
  const list = await api(`/d1/database?name=${encodeURIComponent(STAGING_D1_NAME)}`);
  const existing = Array.isArray(list) ? list.find((item) => item.name === STAGING_D1_NAME) : null;
  if (existing?.uuid) return existing.uuid;
  const created = await api("/d1/database", {
    method: "POST", body: JSON.stringify({ name: STAGING_D1_NAME }),
  });
  if (created?.uuid) return created.uuid;
  throw new Error("Cloudflare did not return the staging D1 database id");
}

async function runSql(databaseId, sql, params = []) {
  await api(`/d1/database/${databaseId}/query`, {
    method: "POST", body: JSON.stringify({ sql, params }),
  });
}

const d1Id = await ensureStagingDatabase();
const resolvedConfig = stagingConfig(productionConfig, d1Id);
writeFileSync(join(stage, "cloudflare.config.ts"), resolvedConfig);
// Rebuild after resolving the staging-only D1 binding; no production config is used.
execFileSync("cf", ["-q", "build"], { cwd: stage, env, stdio: "inherit" });

const schema = readFileSync(join(here, "../../schema.sql"), "utf8")
  .split("\n").map((line) => line.replace(/--.*$/, "")).join("\n");
for (const statement of schema.split(";").map((part) => part.trim()).filter(Boolean)) {
  await runSql(d1Id, statement);
}
const seededSha = "a".repeat(64);
const seededBundle = "b_0123456789abcdef";
await runSql(d1Id, "INSERT OR REPLACE INTO objects (hash, size, state) VALUES (?, ?, 'cold')", [seededSha, 1]);
await runSql(d1Id, "INSERT OR REPLACE INTO bundles (bundle_id, drive_file_id, sha256, bytes, member_count, live_bytes, uploaded_at, state) VALUES (?, ?, ?, ?, ?, ?, datetime('now'), 'verified')", [seededBundle, "staging-no-drive-request", "c".repeat(64), 1, 1, 1]);
await runSql(d1Id, "INSERT OR REPLACE INTO members (bundle_id, object_hash, offset, length) VALUES (?, ?, ?, ?)", [seededBundle, seededSha, 0, 1]);

const stagingKey = `private-staging-${process.env.GITHUB_RUN_ID}-${process.env.GITHUB_RUN_ATTEMPT}`;
const secrets = {
  REHYDRATOR_API_KEY: stagingKey,
  GOOGLE_CLIENT_ID: "private-staging-invalid-client",
  GOOGLE_CLIENT_SECRET: "private-staging-invalid-secret",
  GOOGLE_REFRESH_TOKEN: "private-staging-invalid-refresh-token",
};
const bindings = [
  { type: "d1", name: "MANIFEST", id: d1Id },
  { type: "durable_object_namespace", name: "BUNDLE_FLIGHT", class_name: "BundleFlight" },
  ...Object.entries(secrets).map(([name, text]) => ({ type: "secret_text", name, text })),
];
const metadata = {
  main_module: "worker.js",
  compatibility_date: "2026-10-25",
  bindings,
  migrations: [{ tag: "v1", new_sqlite_classes: ["BundleFlight"] }],
  annotations: { "workers/tag": `private-staging-${uploadRunId}`, "workers/message": `isolated staging of upload ${uploadRunId}` },
};

async function uploadVersion() {
  const form = new FormData();
  form.set("metadata", new Blob([JSON.stringify(metadata)], { type: "application/json" }), "metadata.json");
  form.set("worker.js", new Blob([readFileSync(bundle)], { type: "application/javascript+module" }), "worker.js");
  return api(`/workers/scripts/${STAGING_SCRIPT}/versions`, { method: "POST", body: form });
}

// Creating a staging version initializes only the private staging script; the
// matching deployment call routes traffic only to that script's workers.dev URL.
const uploaded = await uploadVersion();
if (!uploaded?.id) throw new Error("Cloudflare did not return a staging Worker version id");
await api(`/workers/scripts/${STAGING_SCRIPT}/deployments`, {
  method: "POST",
  body: JSON.stringify({ strategy: "percentage", versions: [{ version_id: uploaded.id, percentage: 100 }] }),
});

const checks = [];
async function check(name, url, expectedStatus, init) {
  const response = await fetch(`${STAGING_URL}${url}`, init);
  if (response.status !== expectedStatus) {
    throw new Error(`${name}: expected HTTP ${expectedStatus}, got ${response.status}`);
  }
  checks.push({ name, status: response.status, passed: true });
}
await check("health", "/health", 200);
await check("fetch_requires_auth", `/fetch/${seededSha}`, 401);
await check("unknown_hash", `/fetch/${"d".repeat(64)}`, 404, { headers: { authorization: `Bearer ${stagingKey}` } });
await check("synthetic_row_reaches_google_exchange", `/fetch/${seededSha}`, 502, { headers: { authorization: `Bearer ${stagingKey}` } });

const evidence = {
  schema_version: 1,
  upload_run_id: uploadRunId,
  version_id: versionId,
  worker_sha: workerSha,
  result: "passed",
  isolated_private_staging: true,
  production_secrets_used: false,
  production_resources_touched: false,
  staging_script: STAGING_SCRIPT,
  bundle_sha256: createHash("sha256").update(readFileSync(bundle)).digest("hex"),
  checks,
  staged_at: new Date().toISOString(),
};
const evidencePath = join(process.env.RUNNER_TEMP ?? tmpdir(), "evidence.json");
writeFileSync(evidencePath, `${JSON.stringify(evidence, null, 2)}\n`, { mode: 0o600 });
console.log(`Private staging passed; evidence written to ${evidencePath}`);

function requireEnv(name) {
  if (!process.env[name]) throw new Error(`${name} is not set`);
  return process.env[name];
}
