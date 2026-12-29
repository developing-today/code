// Deploys the developing-today-backup Worker (github-backup webhook
// receiver) through the cf CLI versions flow, following the shape of
// the repo's Cloudflare Worker deployment standard
// (doc/2026-10-31T23-00-00Z_design_cloudflare_worker_deployment_standard.md):
// upload a version stamped with the git SHA first, then create a
// deployment at 100% as a separate step — so rollback is the same
// machinery run at an older version id (--deploy-version <id>).
//
// Converted from wrangler to cf under the wrangler ban (#35124). The
// Worker is configured by cloudflare.config.ts (cf/config); the
// VERSION text binding there stamps each version with GITHUB_SHA,
// which this script exports for its cf subprocesses. The runtime
// secrets ride the upload itself (--secrets-file on
// `cf workers versions create`, the atlas-search pattern), so a
// version is born configured — the old post-deploy `wrangler secret
// put` step, which created a successor version and made the uploaded
// version an unsound rollback target (#3475), no longer exists.
//
// Usage:
//   deploy.mjs [--dry-run]                 validate, upload + deploy HEAD
//   deploy.mjs --deploy-version <id>       deploy (or roll back to) an
//                                          existing version at 100%
//                                          (--dry-run is rejected with
//                                          --deploy-version, #3474)
//
// Needs CLOUDFLARE_ACCOUNT_ID and BWS_ACCESS_TOKEN; deploy.sh sets
// them. The API token comes from Bitwarden by name (default
// cloudflare.api-token-day-to-day; override with GHB_CF_TOKEN_SECRET).
// The Worker secrets are resolved from Bitwarden by name
// (see ../config.json) and passed to the upload as a --secrets-file:
// a mode-0600 temp file deleted as soon as the upload returns. No
// secret value is ever printed.
import { execFileSync } from "node:child_process";
import { existsSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
// Prefer the package-local cf (devDependency, what the deploy app
// installs); fall back to a cf on PATH (the operator seat's
// ~/tools/bin/cf).
const localCf = join(here, "node_modules", ".bin", "cf");
const cfBin = existsSync(localCf) ? localCf : "cf";
const WORKER = "developing-today-backup";
// [Worker binding name, Bitwarden secret name] pairs the Worker needs
// to serve authenticated endpoints. A version without these bindings
// is not a sound rollback target (#3475).
const WORKER_SECRETS = [
  ["DRAIN_BEARER", "github-app.backup-worker-bearer"],
  ["GITHUB_WEBHOOK_SECRET", "github-app.backup-webhook-secret"],
];
const WORKER_URL = "https://developing-today-backup.developing-today.workers.dev";

const args = process.argv.slice(2);
// Strict argument validation (#3287, phase 1 of #3352): every argument
// is accounted for before any bws/cf/git subprocess or deploy
// side effect. The only accepted invocations are `deploy.mjs`,
// `deploy.mjs --dry-run`, and `deploy.mjs --deploy-version <id>`.
// Anything else — a typo'd `--dry-rnu`, a stray positional, an unknown
// flag, a missing or flag-like --deploy-version value — aborts here
// with a usage error naming the offending argument (exit 2), following
// the sibling #3281 contract. The old `includes`/`indexOf` check
// silently treated every unrecognized argument as a request for the
// real deploy sequence (upload + secret put).
function usageError(message) {
  console.error(
    `${message}\nusage: deploy.mjs [--dry-run] | deploy.mjs --deploy-version <id>`
  );
  process.exit(2);
}
let dryRun = false;
let deployVersion = null;
for (let i = 0; i < args.length; i++) {
  const arg = args[i];
  if (arg === "--dry-run") {
    if (dryRun) usageError("duplicate argument: --dry-run");
    dryRun = true;
  } else if (arg === "--deploy-version") {
    if (deployVersion !== null) usageError("duplicate argument: --deploy-version");
    const value = args[i + 1];
    if (value === undefined || value === "") {
      usageError("--deploy-version needs a version id");
    }
    if (value.startsWith("-")) {
      usageError(`--deploy-version needs a version id, got flag-like value: ${value}`);
    }
    deployVersion = value;
    i++;
  } else if (arg.startsWith("-")) {
    usageError(`unrecognized argument: ${arg}`);
  } else {
    usageError(`unrecognized argument: ${arg}`);
  }
}
if (dryRun && deployVersion !== null) {
  // #3474: the deployVersion branch runs before the dryRun branch and
  // createDeployment() creates a real deployment with no dry-run
  // preview, so "--dry-run --deploy-version <id>" would perform a
  // real 100% deployment while looking like a preview. There is no
  // non-deploying preview of a versions deployment, so reject the
  // combination outright — before any bws/cf invocation.
  console.error(
    "--dry-run cannot be combined with --deploy-version: a dry run never deploys, " +
    "but --deploy-version always deploys at 100%. Drop --dry-run to roll back for real.\n" +
    "usage: deploy.mjs [--dry-run] | deploy.mjs --deploy-version <id>"
  );
  process.exit(2);
}

requireEnv("CLOUDFLARE_ACCOUNT_ID");
const tokenSecretName = process.env.GHB_CF_TOKEN_SECRET ?? "cloudflare.api-token-day-to-day";
const secrets = JSON.parse(execFileSync("bws", ["secret", "list", "-o", "json"], { encoding: "utf8" }));
const byName = (name) => secrets.find((secret) => secret.key === name)?.value;
const apiToken = byName(tokenSecretName);
if (!apiToken) {
  throw new Error(`no Bitwarden secret named ${tokenSecretName}`);
}
const env = { ...process.env, CLOUDFLARE_API_TOKEN: apiToken };
// env.GITHUB_SHA is set once the deploy SHA is known (below):
// cloudflare.config.ts reads it at build time to stamp the VERSION
// binding (#15793).

if (deployVersion !== null) {
  // #3475: deploying an existing version restores that version exactly,
  // bindings included, and the configuration cannot be added to an
  // existing version after the fact. Versions uploaded by the normal
  // flow are born configured (their secrets ride the upload), but a
  // version from any other path may lack the secret bindings — so
  // verify BEFORE switching traffic: refuse a target missing the
  // required secret bindings and name the remedy (roll forward through
  // the normal flow, which uploads a configured version and deploys
  // it). Configured versions deploy as-is.
  verifyVersionConfigured(deployVersion);
  createDeployment(deployVersion);
  reportLive();
  console.log(
    `live: ${WORKER_URL} at version ${deployVersion} ` +
    `(rollback; required runtime configuration verified on the version)`
  );
  process.exit(0);
}

if (dryRun) {
  // cf deploy --dry-run builds + validates the config and exits
  // without uploading anything.
  runCf(["deploy", "--dry-run"], { stdio: "inherit" });
  console.log("dry run: config builds, nothing uploaded");
  process.exit(0);
}

const sha = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
env.GITHUB_SHA = sha;
const tag = `git-${sha.slice(0, 12)}`;
const message = `deploy ${sha} via nix run .#developing-today-backup-deploy`;

// Bootstrap: versions upload needs an existing Worker. If this name
// has never been deployed (e.g. the 2026-10-31 rename from
// hatch-repo-backup-webhook), create it with a plain deploy first;
// the tagged versions flow below then proceeds as normal.
if (!workerExists()) {
  console.log(`worker ${WORKER} does not exist yet; bootstrapping with cf deploy`);
  // #15793: the VERSION text binding in cloudflare.config.ts stamps
  // the deployed commit from GITHUB_SHA, which runCf exports.
  runCf(["deploy"], { stdio: "inherit" });
}

console.log(`uploading version (tag ${tag})`);
const secretsFile = writeSecretsFile();
try {
  runCf(
    [
      "workers", "versions", "create",
      "--tag", tag,
      "--message", message,
      ...(secretsFile ? ["--secrets-file", secretsFile] : []),
    ],
    { stdio: "inherit" }
  );
} finally {
  if (secretsFile) rmSync(secretsFile, { force: true });
}

// Uploads are not deduplicated; pick the newest version with our tag.
const version = listVersions()
  .filter((v) => v.annotations?.["workers/tag"] === tag)
  .sort((a, b) => createdOn(b) - createdOn(a))[0];
if (!version) {
  throw new Error(`uploaded version with tag ${tag} not found in versions list`);
}
console.log(`uploaded version ${version.id}`);

const live = liveVersionIds();
if (live.includes(version.id)) {
  console.log(`version ${version.id} is already the live deployment (bootstrap)`);
} else {
  createDeployment(version.id);
}
reportLive();
// #3475/#6507: the uploaded version is born configured (its secrets
// rode the upload), so it is itself the sound rollback target — but
// only advertise it once the live deployment re-read confirms it is
// the version at 100%. If the re-read cannot name it (read/parse
// failure, empty deployments list, no version at 100%), do NOT
// advertise any rollback target: fail loudly instead.
const confirmedLive = liveVersionIds();
if (!confirmedLive.includes(version.id)) {
  console.error(
    `error: could not confirm the uploaded version ${version.id} (${tag}) as the live deployment ` +
    `(deployments list was empty, unreadable, or had no matching version at 100%). ` +
    `Rollback target UNKNOWN. Check \`cf workers deployments list --worker ${WORKER}\` and ` +
    `use the configured version it shows.`
  );
  process.exit(1);
}
console.log(`live: ${WORKER_URL} at version ${version.id} (${tag})`);

// cf's API-shaped list/get commands print the JSON body and then a
// trailing `result_info: {...}` human line on stdout. Extract the
// JSON document (first bracket to its matching close) before parsing.
function parseCfJson(out) {
  const start = out.search(/[[{]/);
  if (start < 0) throw new Error(`no JSON in cf output: ${out.slice(0, 200)}`);
  const open = out[start];
  const close = open === "[" ? "]" : "}";
  const end = out.lastIndexOf(close);
  if (end < start) throw new Error(`unterminated JSON in cf output: ${out.slice(0, 200)}`);
  return JSON.parse(out.slice(start, end + 1));
}

function workerExists() {
  try {
    execFileSync(cfBin, ["workers", "versions", "list", "--worker-id", WORKER], {
      cwd: here,
      env,
      encoding: "utf8",
      stdio: ["inherit", "pipe", "pipe"],
    });
    return true;
  } catch {
    return false;
  }
}

function listVersions() {
  const out = runCf(["workers", "versions", "list", "--worker-id", WORKER], { capture: true });
  const parsed = parseCfJson(out);
  if (!Array.isArray(parsed)) throw new Error(`unexpected versions list output: ${out.slice(0, 200)}`);
  return parsed;
}

function liveVersionIds() {
  try {
    const out = runCf(["workers", "deployments", "list", "--worker", WORKER], { capture: true });
    const parsed = parseCfJson(out);
    const deployments = Array.isArray(parsed) ? parsed : parsed?.deployments ?? [];
    const latest = deployments.sort((a, b) => createdOn(b) - createdOn(a))[0];
    return (latest?.versions ?? []).filter((v) => v.percentage === 100).map((v) => v.version_id);
  } catch {
    return [];
  }
}

// Refuse to make live a version that lacks the required secret
// bindings. Reads the version's bindings via `cf workers versions get`;
// secret values are never fetched, only binding names.
function verifyVersionConfigured(versionId) {
  const out = runCf(["workers", "versions", "get", versionId, "--worker-id", WORKER], { capture: true });
  const parsed = parseCfJson(out);
  const bindings = parsed?.resources?.bindings ?? parsed?.bindings ?? [];
  const secretNames = new Set(
    bindings.filter((b) => b?.type === "secret_text").map((b) => b.name)
  );
  const missing = WORKER_SECRETS.map(([envName]) => envName).filter((name) => !secretNames.has(name));
  if (missing.length > 0) {
    throw new Error(
      `version ${versionId} lacks required runtime configuration (${missing.join(", ")} secret binding(s) missing); ` +
      `refusing to roll back to an unconfigured version. Roll forward instead: check out the version's git tag and ` +
      `run the normal deploy, which uploads, deploys, and provisions the secrets, producing a configured version.`
    );
  }
  console.log(`version ${versionId} carries the required secret bindings (${[...secretNames].join(", ")})`);
}

function createDeployment(versionId) {
  console.log(`creating deployment at version ${versionId} (100%)`);
  runCf(
    [
      "workers", "deployments", "create",
      "--worker", WORKER,
      "--strategy", "percentage",
      "--versions", JSON.stringify([{ version_id: versionId, percentage: 100 }]),
    ],
    { stdio: "inherit" }
  );
}

// Resolve the Worker secrets from Bitwarden by name and write them
// to a mode-0600 temp file for `cf workers versions create
// --secrets-file`, so the uploaded version is born carrying the
// secret bindings (#3475). The caller deletes the file as soon as
// the upload returns. Values are never printed. A secret missing
// from Bitwarden is skipped with a warning, as before.
function writeSecretsFile() {
  const values = {};
  for (const [envName, secretName] of WORKER_SECRETS) {
    const value = byName(secretName);
    if (!value) {
      console.log(`warning: no Bitwarden secret named ${secretName}; skipping ${envName}`);
      continue;
    }
    values[envName] = value;
  }
  if (Object.keys(values).length === 0) return null;
  const path = join(tmpdir(), `ghb-deploy-secrets-${process.pid}.json`);
  writeFileSync(path, JSON.stringify(values), { mode: 0o600 });
  console.log(`uploading with runtime configuration for: ${Object.keys(values).join(", ")}`);
  return path;
}

function reportLive() {
  // Best-effort human report only: a read failure here must not mask
  // the confirmation logic that follows (liveVersionIds fails closed
  // on its own), so log and continue.
  try {
    const out = runCf(["workers", "deployments", "list", "--worker", WORKER], { capture: true });
    console.log(`deployments:\n${out.trim()}`);
  } catch (err) {
    console.log(`deployments: (could not read deployments list: ${err.message})`);
  }
}

function createdOn(entry) {
  const raw = entry?.metadata?.created_on ?? entry?.created_on ?? 0;
  const parsed = typeof raw === "number" ? raw : Date.parse(raw);
  return Number.isFinite(parsed) ? parsed : 0;
}

function runCf(cfArgs, { capture = false, stdio } = {}) {
  return execFileSync(cfBin, cfArgs, {
    cwd: here,
    env,
    encoding: "utf8",
    stdio: stdio ?? (capture ? ["inherit", "pipe", "inherit"] : "inherit"),
  });
}

function requireEnv(name) {
  if (!process.env[name]) throw new Error(`${name} is not set; run deploy.sh`);
}
