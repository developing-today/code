// Deploys the message-bridge Worker through the cf versions flow, the
// same one pkgs/pkarr-worker uses:
//
//   cf workers versions create     upload a new version tagged with the
//                                  git SHA (git-<sha12>, full SHA in the
//                                  message); nothing goes live yet
//   GET .../versions?deployable=true
//                                  pre-check the new version is deployable
//                                  and still has its ACCESS_TOKEN
//   cf workers deployments create  keep the live version at 100% and add
//                                  the candidate at 0%
//   version override probes        require /version == the merge SHA and
//                                  /healthz == this candidate and live token
//   cf workers deployments create  promote the verified candidate to 100%
//   PUT .../workers/domains        keep PUBLIC_URL's host (bridge.security.cab)
//                                  attached to the Worker as a custom domain
//
// Every deploy leaves the previous versions in place, so a rollback is
// a deployment at an older version id (--deploy-version <id>), with no
// upload.
//
// The one exception is the very first deploy into an account: `cf
// workers versions create` can't create a Worker, so when the API says
// message-bridge doesn't exist yet (deploy-probe.mjs), a full deploy
// bootstraps with `cf deploy` (same tag, message and ACCESS_TOKEN),
// which uploads and deploys in one step. --code-only refuses there,
// since it has no access token to give the new Worker.
//
// Usage:
//   deploy.mjs                        full deploy from a checkout: upload
//                                     a version with ACCESS_TOKEN from
//                                     Bitwarden, deploy it
//   deploy.mjs --dry-run              build and check; upload nothing
//   deploy.mjs --code-only            the repo's deploy (the
//                                     message-bridge-deploy workflow):
//                                     CLOUDFLARE_API_TOKEN and
//                                     CLOUDFLARE_ACCOUNT_ID from the env,
//                                     no Bitwarden; the new version keeps
//                                     the deployed ACCESS_TOKEN, so the
//                                     connector URL doesn't change
//   deploy.mjs --deploy-version <id> [--allow-secret-change] [--dry-run]
//                                     deploy (roll back to) an existing
//                                     version at 100%; --dry-run previews.
//                                     Cloudflare blocks an older version
//                                     whose secrets have since changed;
//                                     --allow-secret-change deploys it
//                                     anyway (with that version's token)
//   deploy.mjs --print-urls           print the Claude and ChatGPT
//                                     connector, page and API URLs (they
//                                     contain the tokens)
//
// Credentials: CLOUDFLARE_API_TOKEN from the env for --code-only and in
// GitHub Actions, otherwise from Bitwarden (MB_CF_TOKEN_SECRET, default
// cloudflare.api-token-day-to-day); CLOUDFLARE_ACCOUNT_ID from the env
// (deploy.sh decrypts it with sops). The access token is Bitwarden's
// message-bridge.access-token (MB_ACCESS_TOKEN_SECRET), created on the
// first full deploy (32 random bytes, base64url) in project
// MB_BWS_PROJECT. The ChatGPT connector's token, CHATGPT_TOKEN, is
// message-bridge.chatgpt-token (MB_CHATGPT_TOKEN_SECRET), created the
// same way. They reach cf through --secrets-file, a 0600 file on
// /dev/shm (memory) that is removed as soon as the upload returns. To rotate it, edit or delete that secret and run a full
// deploy. The backup Drive leg's grant (backup.js) is read from
// Bitwarden under its own names — google.cold-store-reaper.client-id
// / -client-secret and google.backup-0x111dev.refresh-token (the
// MB_DRIVE_*_SECRET overrides) — never created here; when all three
// are present they join the same secrets file, and when any is
// missing the deploy logs it and ships without the Drive leg.
import { execFileSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import {
  chmodSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs, USAGE } from "./deploy-args.mjs";
import {
  CODE_ONLY_MARK,
  VersionListGap,
  classifyWorkerProbe,
  codeOnlyFingerprint,
  describeVersions,
  healthVersionProblem,
  isStagedDeployment,
  isOwnDeployment,
  promoteOrRollBack,
  replacedOtherThan,
  stagedDeploymentVersions,
  strayBeforeCodeOnly,
  uploadedVersionId,
  verifyStagedCandidate,
} from "./deploy-probe.mjs";
import { tokenFingerprint } from "./src/auth.js";

const here = dirname(fileURLToPath(import.meta.url));
const WORKER = "message-bridge";
const MIN_TOKEN_LENGTH = 32;
// How long to wait out a versions list that hasn't caught up with an
// upload: 24 reads, 2.5 s apart, about a minute.
const LIST_LAG_ATTEMPTS = 24;
const LIST_LAG_DELAY_MS = 2500;
// Declared before the deploy runs: listVersions is called from the
// top-level flow above its own definition.
const VERSIONS_PER_PAGE = 100;

let args;
try {
  args = parseArgs(process.argv.slice(2));
} catch (err) {
  console.error(`deploy.mjs: ${err.message}\n${USAGE}`);
  process.exit(2);
}
// deploy.sh checks the arguments this way before it touches Bitwarden.
if (process.env.MB_CHECK_ARGS_ONLY === "1") process.exit(0);

const names = {
  cf: process.env.MB_CF_TOKEN_SECRET ?? "cloudflare.api-token-day-to-day",
  access: process.env.MB_ACCESS_TOKEN_SECRET ?? "message-bridge.access-token",
  chatgpt: process.env.MB_CHATGPT_TOKEN_SECRET ?? "message-bridge.chatgpt-token",
  driveClientId: process.env.MB_DRIVE_CLIENT_ID_SECRET ?? "google.cold-store-reaper.client-id",
  driveClientSecret: process.env.MB_DRIVE_CLIENT_SECRET_SECRET ?? "google.cold-store-reaper.client-secret",
  driveRefreshToken: process.env.MB_DRIVE_REFRESH_TOKEN_SECRET ?? "google.backup-0x111dev.refresh-token",
};
const project = process.env.MB_BWS_PROJECT ?? "d370cd10-3d67-4b34-b61a-b4dc00753f97";

const pkgDir = process.env.MESSAGE_BRIDGE_PKG ?? here;
const wranglerConfig = readFileSync(join(pkgDir, "wrangler.jsonc"), "utf8");
const configUrl = (name) =>
  (wranglerConfig.match(new RegExp(`"${name}"\\s*:\\s*"([^"]+)"`))?.[1] ?? "").replace(/\/+$/, "");
// PUBLIC_URL is the custom domain the connectors use; deploy checks run
// against workers.dev, which answers as soon as a version is live.
const publicUrl = configUrl("PUBLIC_URL");
const healthUrl = configUrl("WORKERS_DEV_URL") || publicUrl;
const versionUrl = `${healthUrl}/version`;
const customDomain = publicUrl && !publicUrl.endsWith(".workers.dev") ? new URL(publicUrl).hostname : null;

let vault = null;
function fromVault(name) {
  vault ??= JSON.parse(execFileSync("bws", ["secret", "list", "-o", "json"], { encoding: "utf8" }));
  return vault.find((s) => s.key === name)?.value?.replace(/\r?\n$/, "");
}

function tokenFromVault(name) {
  const token = fromVault(name);
  if (token && token.length < MIN_TOKEN_LENGTH) {
    throw new Error(`Bitwarden secret ${name} is shorter than ${MIN_TOKEN_LENGTH} characters; the Worker would refuse it`);
  }
  return token;
}
const accessTokenFromVault = () => tokenFromVault(names.access);

// Reads a path token from Bitwarden, creating it (32 random bytes,
// base64url) the first time. Its value never reaches stdout.
function vaultTokenOrCreate(name, note) {
  let token = tokenFromVault(name);
  if (token) return token;
  token = randomBytes(32).toString("base64url");
  execFileSync("bws", ["secret", "create", "--note", note, "-o", "none", "--", name, token, project], {
    stdio: ["ignore", "ignore", "inherit"],
  });
  console.log(`created Bitwarden secret ${name}`);
  return token;
}

if (args.mode === "print-urls") {
  const token = accessTokenFromVault();
  if (!token) throw new Error(`no Bitwarden secret named ${names.access}; deploy once to create it`);
  if (!publicUrl) throw new Error("no PUBLIC_URL in wrangler.jsonc");
  const chatgpt = tokenFromVault(names.chatgpt);
  console.log(`claude connector:  ${publicUrl}/mcp/${token}`);
  console.log(`chatgpt connector: ${chatgpt ? `${publicUrl}/mcp/${chatgpt}` : "(none yet; a full deploy creates it)"}`);
  console.log(`owner link:        ${publicUrl}/p/${token} (sets the owner cookie, redirects to the console)`);
  console.log(`console:           ${configUrl("CONSOLE_URL") || "https://pm.security.cab/console/#more/messages"}`);
  console.log(`api:               ${publicUrl}/api/${token}/messages`);
  process.exit(0);
}

// Credentials. --code-only, and any run in GitHub Actions, takes the API
// token from the environment and never reads Bitwarden. Everything else
// uses Bitwarden's token even when the shell has another
// CLOUDFLARE_API_TOKEN set, so a local deploy always runs with the
// token this script names.
const tokenFromEnv = args.mode === "code-only" || process.env.GITHUB_ACTIONS === "true";
if (tokenFromEnv && !process.env.CLOUDFLARE_API_TOKEN) {
  throw new Error("CLOUDFLARE_API_TOKEN is not set; --code-only and CI read it from the environment");
}
const accountId = process.env.CLOUDFLARE_ACCOUNT_ID;
if (!accountId) throw new Error("CLOUDFLARE_ACCOUNT_ID is not set; run deploy.sh");
const apiToken = tokenFromEnv ? process.env.CLOUDFLARE_API_TOKEN : fromVault(names.cf);
if (!apiToken) throw new Error(`no CLOUDFLARE_API_TOKEN and no Bitwarden secret named ${names.cf}`);
const env = { ...process.env, CLOUDFLARE_API_TOKEN: apiToken, CLOUDFLARE_ACCOUNT_ID: accountId };
const api = `https://api.cloudflare.com/client/v4/accounts/${accountId}/workers/scripts/${WORKER}`;

if (args.mode === "deploy-version") {
  const id = args.deployVersion;
  await assertDeployable(id);
  if (args.dryRun) {
    console.log(`dry run: would deploy ${WORKER} at version ${id} (100%); nothing changed`);
    process.exit(0);
  }
  const stage = stagePackage();
  try {
    createDeployment(stage, [{ version_id: id, percentage: 100 }], { bypassChecks: args.allowSecretChange });
  } catch (err) {
    if (args.allowSecretChange) throw err;
    throw new Error(
      `Cloudflare refused to deploy version ${id} (cf's error is above). If ACCESS_TOKEN or another secret changed ` +
        `since that version was uploaded, Cloudflare blocks rolling back to it; rerun with --allow-secret-change to ` +
        `deploy it anyway, knowing the connector then uses that version's token.`,
    );
  }
  await verifyLive(id);
  await ensureCustomDomain(id);
  console.log(`live: ${publicUrl} at version ${id}`);
  process.exit(0);
}

const stage = stagePackage();
const sha = process.env.GITHUB_SHA || execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
// cloudflare.config.ts reads VERSION when cf builds the Worker. Stamp the
// same commit this release gate will require, including local full deploys.
env.GITHUB_SHA = sha;
const tag = `git-${sha.slice(0, 12)}`;
const via = args.mode === "code-only" ? CODE_ONLY_MARK.slice("via ".length) : "nix run .#message-bridge-deploy";
// The run id makes this upload's message unique, so the version found
// after the upload is this run's and never another upload of the same
// SHA (a local deploy and the workflow can share a tag).
const runId = randomBytes(6).toString("hex");
const message = `deploy ${sha} via ${via} (run ${runId})`;
const annotate = ["--tag", tag, "--message", message];
const exists = await workerExists();
if (!exists && args.mode === "code-only") {
  throw new Error(
    `worker ${WORKER} does not exist yet; run the first deploy from a checkout (nix run .#message-bridge-deploy) so it gets its ACCESS_TOKEN`,
  );
}
if (exists && args.mode === "code-only") await assertTokenInheritsFromLive();
const uploadArgs = exists
  ? ["workers", "versions", "create", ...annotate]
  : ["deploy", "--worker", WORKER, ...annotate];

if (args.dryRun) {
  if (!exists) console.log(`worker ${WORKER} does not exist yet; a real deploy would bootstrap it with cf deploy`);
  runCf(stage, [...uploadArgs, "--dry-run"]);
  console.log("dry run: config builds, nothing uploaded");
  process.exit(0);
}

let secretsDir = null;
let expectFingerprint = null;
if (args.mode === "deploy") {
  const token = vaultTokenOrCreate(
    names.access,
    "message-bridge Worker path token (guards /mcp, /p, /api). Rotate by editing and redeploying.",
  );
  const chatgptToken = vaultTokenOrCreate(
    names.chatgpt,
    "message-bridge ChatGPT connector token (opens /mcp on the ChatGPT channel only). Rotate by editing and redeploying.",
  );
  if (chatgptToken === token) throw new Error(`${names.chatgpt} must differ from ${names.access}`);
  // cf reads secrets only from a regular file (not /dev/stdin), so the
  // token goes in a 0600 file inside a 0700 directory on /dev/shm
  // (memory, not disk), removed as soon as the upload returns.
  secretsDir = mkdtempSync(join(existsSync("/dev/shm") ? "/dev/shm" : tmpdir(), "message-bridge-secrets-"));
  chmodSync(secretsDir, 0o700);
  const secretsFile = join(secretsDir, "secrets.json");
  const secrets = { ACCESS_TOKEN: token, CHATGPT_TOKEN: chatgptToken };
  // The backup Drive grant (backup.js): the 0x111dev grant, read from
  // Bitwarden under its own names and never created by this deploy.
  // A full deploy replaces the version's secrets with this file, so
  // the trio must ride along whenever it exists. Since the R2 backup
  // leg was removed (2026-12-24) the Drive grant is the bridge's
  // only backup path: refuse to deploy without it rather than ship
  // a version whose backups all fail closed.
  const driveSecrets = {
    GOOGLE_CLIENT_ID: fromVault(names.driveClientId),
    GOOGLE_CLIENT_SECRET: fromVault(names.driveClientSecret),
    GOOGLE_REFRESH_TOKEN: fromVault(names.driveRefreshToken),
  };
  if (driveSecrets.GOOGLE_CLIENT_ID && driveSecrets.GOOGLE_CLIENT_SECRET && driveSecrets.GOOGLE_REFRESH_TOKEN) {
    Object.assign(secrets, driveSecrets);
  } else {
    throw new Error("deploy: Drive backup grant incomplete in Bitwarden; refusing to deploy without the bridge's only backup path");
  }
  writeFileSync(secretsFile, JSON.stringify(secrets), {
    mode: 0o600,
  });
  expectFingerprint = await tokenFingerprint(token);
  uploadArgs.push("--secrets-file", secretsFile);
}

console.log(
  exists
    ? `uploading version (tag ${tag})`
    : `worker ${WORKER} does not exist yet; bootstrapping with cf deploy (tag ${tag})`,
);
let uploadOutput = "";
try {
  uploadOutput = runCf(stage, uploadArgs, { capture: true });
} finally {
  if (secretsDir) rmSync(secretsDir, { recursive: true, force: true });
}

// cf prints the new version's id; read that version directly and check
// it carries this run's message. The versions list is only the fallback
// (bootstrap output may not print an id), since it can lag an upload.
const printedId = uploadedVersionId(uploadOutput);
let version = null;
if (printedId) {
  for (let attempt = 1; attempt <= LIST_LAG_ATTEMPTS && !version; attempt++) {
    if (attempt > 1) await new Promise((r) => setTimeout(r, LIST_LAG_DELAY_MS));
    const got = await cfApiOrNull(`/versions/${printedId}`);
    if (got) {
      const msg = got.annotations?.["workers/message"];
      if (msg !== undefined && msg !== message) {
        throw new Error(`version ${printedId} carries another run's message (${msg}), not ${message}`);
      }
      version = { id: got.id ?? printedId, number: got.number, annotations: got.annotations };
    }
  }
}
if (!version) {
  let matches = [];
  for (let attempt = 1; attempt <= LIST_LAG_ATTEMPTS && matches.length === 0; attempt++) {
    if (attempt > 1) await new Promise((r) => setTimeout(r, LIST_LAG_DELAY_MS));
    matches = (await listVersions()).filter((v) => v.annotations?.["workers/message"] === message);
  }
  if (matches.length !== 1) {
    console.error(describeVersions(await listVersions(), printedId));
    throw new Error(`expected exactly one version with this run's message, found ${matches.length}: ${message}`);
  }
  version = matches[0];
}
console.log(`uploaded version ${version.id}`);
if (args.mode === "code-only") await assertTokenInheritsFromLive(version.id);
await assertDeployable(version.id);
// Read what is live right before promoting: its version is the one to
// put back if the new one fails verification or carries a different
// token, and a code-only version must keep its token fingerprint.
let previousId = null;
if (exists) {
  previousId = (await liveVersions())[0]?.version_id ?? null;
  if (args.mode === "code-only") {
    try {
      expectFingerprint = codeOnlyFingerprint(await readHealth());
    } catch (err) {
      err.message += `; version ${version.id} was left undeployed (a full deploy from a checkout fixes this)`;
      throw err;
    }
  }
}
if (exists) {
  if (!previousId) throw new Error("could not tell which version is live; refusing to stage a candidate");
  let staged = null;
  try {
    createDeployment(stage, stagedDeploymentVersions(previousId, version.id));
    staged = await waitForStagedDeployment(previousId, version.id);
    await verifyStagedVersion(version.id, sha, expectFingerprint);
    const newest = (await deploymentsNewestFirst())[0];
    if (!isStagedDeployment(newest, version.id, previousId, staged.id ?? null)) {
      throw new Error("the staged deployment changed before promotion; leaving the current deployment untouched");
    }
  } catch (err) {
    const newest = await deploymentsNewestFirst().then((rows) => rows[0]).catch(() => null);
    if (isStagedDeployment(newest, version.id, previousId, staged?.id ?? null)) {
      try {
        createDeployment(stage, [{ version_id: previousId, percentage: 100 }], { bypassChecks: true });
        err.message += `; staged candidate removed and previous version ${previousId} restored at 100%`;
      } catch (rollbackErr) {
        err.message += `; restoring previous version ${previousId} failed too (${rollbackErr.message}); inspect the active deployment`;
      }
    } else {
      err.message += "; candidate was not promoted; a different or unreadable deployment is now active, so it was left untouched";
    }
    throw err;
  }
  // Filled in once verification sees this run's deployment, so a later
  // deployment of the same version (someone else's) isn't mistaken for it.
  const own = { deploymentId: null };
  await promoteOrRollBack({
    newId: version.id,
    previousId,
    promote: () => createDeployment(stage, [{ version_id: version.id, percentage: 100 }]),
    verify: () => verifyLive(version.id, {
      expectFingerprint,
      requireVersion: true,
      expectedCommit: sha,
      replaced: previousId,
      stagedId: staged.id ?? null,
      own,
    }),
    stillNewest: async () => isOwnDeployment((await deploymentsNewestFirst())[0], version.id, own.deploymentId),
    rollback: (id) => {
      console.error(`verification failed; putting version ${id} back live`);
      createDeployment(stage, [{ version_id: id, percentage: 100 }], { bypassChecks: true });
    },
  });
} else {
  // cf deploy already put the bootstrap version live; nothing to go back to.
  await verifyLive(version.id, { expectFingerprint, requireVersion: true, expectedCommit: sha });
  const deployed = await readVersion();
  if (deployed?.version !== sha) throw new Error(`bootstrap /version did not report merge commit ${sha}`);
}
await ensureCustomDomain(version.id);
console.log(`live: ${publicUrl} at version ${version.id} (${tag})`);
console.log(`roll back with: nix run .#message-bridge-deploy -- --deploy-version <older version id>`);

// --- helpers ---

// Keeps PUBLIC_URL's host attached to this Worker as a Workers custom
// domain (Cloudflare manages its DNS record and certificate), then waits
// for it to answer from the live version. The zone must be in this
// account. A host already attached to another Worker is left alone.
// The version is live either way; a domain failure fails the run so
// someone looks, but nothing is rolled back for it.
async function ensureCustomDomain(versionId) {
  if (!customDomain) return;
  const accountApi = `https://api.cloudflare.com/client/v4/accounts/${accountId}`;
  const auth = { authorization: `Bearer ${apiToken}` };
  const listed = await fetch(`${accountApi}/workers/domains?hostname=${encodeURIComponent(customDomain)}`, { headers: auth });
  if (!listed.ok) throw new Error(`Cloudflare API /workers/domains returned HTTP ${listed.status}`);
  const current = ((await listed.json()).result ?? []).find((d) => d.hostname === customDomain);
  if (current && current.service !== WORKER) {
    throw new Error(`${customDomain} is attached to the Worker ${current.service}, not ${WORKER}; move it by hand`);
  }
  if (!current) {
    const zoneName = customDomain.split(".").slice(-2).join(".");
    const zones = await fetch(`https://api.cloudflare.com/client/v4/zones?name=${encodeURIComponent(zoneName)}`, {
      headers: auth,
    });
    const zone = zones.ok ? (await zones.json()).result?.[0] : null;
    if (!zone) throw new Error(`no Cloudflare zone ${zoneName} visible to this API token; can't attach ${customDomain}`);
    const put = await fetch(`${accountApi}/workers/domains`, {
      method: "PUT",
      headers: { ...auth, "content-type": "application/json" },
      body: JSON.stringify({ hostname: customDomain, service: WORKER, zone_id: zone.id, environment: "production" }),
    });
    if (!put.ok) {
      const errors = JSON.stringify((await put.json().catch(() => ({})))?.errors ?? []);
      throw new Error(`attaching ${customDomain} to ${WORKER} failed with HTTP ${put.status} ${errors}`);
    }
    console.log(`attached custom domain ${customDomain}`);
  }
  // A new custom domain needs a certificate first, so give it time.
  let health = null;
  for (let attempt = 1; attempt <= 40; attempt++) {
    if (attempt > 1) await new Promise((r) => setTimeout(r, 3000));
    try {
      const res = await fetch(`${publicUrl}/healthz`, { cache: "no-store" });
      health = res.ok ? await res.json() : null;
    } catch {
      health = null;
    }
    if (health?.version === versionId || (health?.ok && health?.version == null)) break;
  }
  if (!health?.ok || (health.version != null && health.version !== versionId)) {
    throw new Error(`${publicUrl}/healthz isn't answering from version ${versionId} yet; version ${versionId} is live on ${healthUrl}`);
  }
}

// A code-only upload keeps ACCESS_TOKEN by inheriting it from the newest
// uploaded version, which is not always the live one: a full deploy that
// uploaded a rotated token and then failed before promotion leaves a
// newer version with a different token. So every version between the
// live one and this upload must itself be a code-only upload (which only
// ever carries a token forward), or this refuses. It runs before the
// upload (so a doomed upload never happens) and again after it, over the
// versions numbered before this run's version, so a full deploy that
// slipped in between the check and the upload can't be inherited
// either; then this run's version is left undeployed. Versions are
// numbered in upload order, so the check knows exactly which versions it
// must see and waits until the list shows them all.
async function assertTokenInheritsFromLive(uploadedId = null) {
  const liveId = (await liveVersions())[0]?.version_id;
  if (!liveId) throw new Error("could not find the live version; refusing a code-only deploy");
  // Retry while the list is missing a version number in the range: it
  // can lag an upload, and an unlisted version could be a full deploy.
  let stray = null;
  for (let attempt = 1; ; attempt++) {
    try {
      stray = strayBeforeCodeOnly(await listVersions(), liveId, uploadedId);
      break;
    } catch (err) {
      if (!(err instanceof VersionListGap) || attempt >= LIST_LAG_ATTEMPTS) {
        if (uploadedId && err instanceof VersionListGap) err.message += ` (version ${uploadedId} was uploaded but not deployed)`;
        throw err;
      }
      await new Promise((r) => setTimeout(r, LIST_LAG_DELAY_MS));
    }
  }
  if (stray) {
    throw new Error(
      `version ${stray.id} sits between the live version ${liveId} and this upload and isn't a code-only ` +
        `upload, so a code-only deploy could carry a different ACCESS_TOKEN` +
        (uploadedId ? ` (version ${uploadedId} was uploaded but not deployed)` : "") +
        `; run a full deploy from a checkout (nix run .#message-bridge-deploy), which uploads the Bitwarden ` +
        `token and makes it live`,
    );
  }
}

async function deploymentsNewestFirst() {
  const deployments = (await cfApi("/deployments"))?.deployments ?? [];
  return [...deployments].sort((a, b) => Date.parse(b.created_on) - Date.parse(a.created_on));
}

async function liveVersions() {
  return (await deploymentsNewestFirst())[0]?.versions ?? [];
}

async function workerExists() {
  const res = await fetch(`${api}/settings`, { headers: { authorization: `Bearer ${apiToken}` } });
  let body = null;
  try {
    body = await res.json();
  } catch {
    body = null;
  }
  return classifyWorkerProbe(res.status, body);
}

function stagePackage() {
  // A writable copy (the store path is read-only; cf and wrangler write
  // build state next to the config) with node_modules pointing at the
  // flake's cf and wrangler, which cf needs to resolve cf/config and to
  // delegate the build. deploy.nix sets both paths.
  const cfModule = process.env.MB_CF_MODULE;
  const wranglerModule = process.env.MB_WRANGLER_MODULE;
  if (!cfModule || !wranglerModule) {
    throw new Error("MB_CF_MODULE and MB_WRANGLER_MODULE are not set; run through nix run .#message-bridge-deploy");
  }
  const dir = mkdtempSync(join(tmpdir(), "message-bridge-deploy-"));
  cpSync(pkgDir, dir, { recursive: true, filter: (src) => !src.includes("/node_modules") });
  execFileSync("chmod", ["-R", "u+w", dir]);
  if (!existsSync(join(dir, "cloudflare.config.ts"))) {
    throw new Error(`no cloudflare.config.ts in the staged Worker package from ${pkgDir}`);
  }
  mkdirSync(join(dir, "node_modules"));
  symlinkSync(cfModule, join(dir, "node_modules", "cf"));
  symlinkSync(wranglerModule, join(dir, "node_modules", "wrangler"));
  chmodSync(dir, 0o700);
  return dir;
}

function runCf(cwd, cfArgs, { capture = false } = {}) {
  if (!capture) return execFileSync("cf", ["-q", ...cfArgs], { cwd, env, stdio: ["ignore", "inherit", "inherit"] });
  // Keep the output on screen and hand it back, for the version id.
  const out = execFileSync("cf", ["-q", ...cfArgs], {
    cwd,
    env,
    stdio: ["ignore", "pipe", "inherit"],
    encoding: "utf8",
    maxBuffer: 16 * 1024 * 1024,
  });
  process.stdout.write(out);
  return out;
}

async function cfApi(path) {
  const res = await fetch(`${api}${path}`, { headers: { authorization: `Bearer ${apiToken}` } });
  if (!res.ok) throw new Error(`Cloudflare API ${path} returned HTTP ${res.status}`);
  return (await res.json()).result;
}

/** Like cfApi, but a 404 (not visible yet) is null. */
async function cfApiOrNull(path) {
  const res = await fetch(`${api}${path}`, { headers: { authorization: `Bearer ${apiToken}` } });
  if (res.status === 404) return null;
  if (!res.ok) throw new Error(`Cloudflare API ${path} returned HTTP ${res.status}`);
  return (await res.json()).result;
}

// Every version, across pages (the API pages 10 at a time by default).
// Pages until one brings nothing new, deduplicating by id, rather than
// trusting result_info (which the API may leave out) to say when to stop.
async function listVersions(params = {}) {
  const byId = new Map();
  for (let page = 1; page <= 50; page++) {
    const qs = new URLSearchParams({ ...params, page: String(page), per_page: String(VERSIONS_PER_PAGE) });
    const res = await fetch(`${api}/versions?${qs}`, { headers: { authorization: `Bearer ${apiToken}` } });
    if (!res.ok) throw new Error(`Cloudflare API /versions returned HTTP ${res.status}`);
    const body = await res.json();
    const items = Array.isArray(body.result) ? body.result : (body.result?.items ?? []);
    const before = byId.size;
    for (const v of items) byId.set(v.id, v);
    const total = body.result_info?.total_count;
    const done =
      items.length === 0 ||
      byId.size === before ||
      (typeof total === "number" && byId.size >= total) ||
      (typeof total !== "number" && items.length < VERSIONS_PER_PAGE);
    if (done || params.deployable) return [...byId.values()];
  }
  throw new Error("Cloudflare API /versions kept paging past 50 pages");
}


// The version must be deployable and must carry ACCESS_TOKEN: without it
// the Worker answers 404 everywhere, which would take the connector down.
async function assertDeployable(id) {
  const deployable = (await listVersions({ deployable: "true" })).map((v) => v.id);
  if (!deployable.includes(id)) throw new Error(`version ${id} is not deployable; refusing to deploy it`);
  const detail = await cfApi(`/versions/${id}`);
  const hasToken = hasSecret(detail, "ACCESS_TOKEN");
  if (!hasToken) {
    throw new Error(`version ${id} has no ACCESS_TOKEN secret; refusing to deploy it (run a full deploy from a checkout)`);
  }
  // Versions from before the ChatGPT channel have no CHATGPT_TOKEN and
  // no channel filter, so once ChatGPT rows exist they would show them,
  // and let them be acknowledged, on Claude's connector. Never roll the
  // live channel-aware Worker back to one of those.
  const liveId = (await liveVersions())[0]?.version_id;
  if (liveId && liveId !== id && hasSecret(await cfApi(`/versions/${liveId}`), "CHATGPT_TOKEN") && !hasSecret(detail, "CHATGPT_TOKEN")) {
    throw new Error(
      `version ${id} predates the ChatGPT channel and would mix ChatGPT's messages into Claude's connector; refusing to deploy it`,
    );
  }
}

function hasSecret(detail, name) {
  return (detail?.resources?.bindings ?? []).some((b) => b.name === name && b.type === "secret_text");
}

function createDeployment(cwd, versions, { bypassChecks = false } = {}) {
  console.log(`deploying ${versions.map((v) => `${v.version_id}@${v.percentage}%`).join(", ")}${bypassChecks ? " (bypassing deployment checks)" : ""}`);
  runCf(cwd, [
    "workers",
    "deployments",
    "create",
    "--worker",
    WORKER,
    "--strategy",
    "percentage",
    "--versions",
    JSON.stringify(versions),
    ...(bypassChecks ? ["--bypass-deployment-checks"] : []),
  ]);
}

// Checks the deployment API serves `id`, then waits for /healthz to answer
// from that version and checks its token. A code-only version must
// answer with the live token's fingerprint: whatever the versions list
// showed, this compares the token itself. On any failure after a
// promotion, promoteOrRollBack puts the previous live version (which had
// the right token) back at once and the deploy fails.
async function verifyLive(id, {
  expectFingerprint = null,
  requireVersion = false,
  expectedCommit = null,
  replaced = null,
  stagedId = null,
  own = null,
} = {}) {
  // The deployments list can lag a just-created deployment by a few seconds.
  let newest;
  for (let attempt = 1; attempt <= 10 && !isOwnDeployment(newest, id); attempt++) {
    if (attempt > 1) await new Promise((r) => setTimeout(r, 3000));
    newest = (await deploymentsNewestFirst())[0];
  }
  if (!isOwnDeployment(newest, id)) {
    throw new Error(`newest deployment does not serve version ${id} at 100%; check the dashboard`);
  }
  if (own) own.deploymentId = newest.id ?? null;
  // The token fingerprint was read from the version live before the
  // promote; it only describes what this replaced if no other deployment
  // went live in between.
  if (replaced) {
    const other = replacedOtherThan(await deploymentsNewestFirst(), id, replaced, stagedId);
    if (other) {
      const err = new Error(
        `another deployment (version ${other}) went live between this deploy's checks and its promotion, ` +
          `so its token check no longer applies`,
      );
      err.rollbackTo = other;
      throw err;
    }
  }
  // An older version (a rollback target) may not report its version id;
  // then the configured check is all there is.
  let health = null;
  for (let attempt = 1; attempt <= 20; attempt++) {
    if (attempt > 1) await new Promise((r) => setTimeout(r, 3000));
    health = await readHealth();
    if (health?.version === id) break;
    if (!requireVersion && attempt >= 5 && health?.configured && health?.version == null) break;
  }
  const versionProblem = healthVersionProblem(health, id, { requireVersion });
  if (versionProblem) {
    throw new Error(`${healthUrl}/healthz ${versionProblem}; check the dashboard`);
  }
  if (!health?.ok || !health?.configured) {
    throw new Error(`${healthUrl}/healthz does not report an access token after deploying ${id}; roll back with --deploy-version`);
  }
  if (expectFingerprint && health.token_fingerprint !== expectFingerprint) {
    throw new Error(
      `version ${id} went live with a different ACCESS_TOKEN than expected; ` +
        `run a full deploy from a checkout (nix run .#message-bridge-deploy)`,
    );
  }
  if (expectedCommit) {
    let answer = null;
    for (let attempt = 1; attempt <= 10; attempt++) {
      if (attempt > 1) await new Promise((r) => setTimeout(r, 3000));
      answer = await readVersion();
      if (answer?.version === expectedCommit) break;
    }
    if (answer?.version !== expectedCommit) {
      throw new Error(`${versionUrl} did not report merge commit ${expectedCommit}; check the dashboard`);
    }
  }
}

async function readVersion(versionOverride = null) {
  try {
    const headers = versionOverride
      ? { "Cloudflare-Workers-Version-Overrides": `${WORKER}="${versionOverride}"` }
      : undefined;
    const res = await fetch(versionUrl, { cache: "no-store", headers });
    return res.ok ? await res.json() : null;
  } catch {
    return null;
  }
}

async function readHealth(versionOverride = null) {
  try {
    const headers = versionOverride
      ? { "Cloudflare-Workers-Version-Overrides": `${WORKER}="${versionOverride}"` }
      : undefined;
    const res = await fetch(`${healthUrl}/healthz`, { cache: "no-store", headers });
    return res.ok ? await res.json() : null;
  } catch {
    return null;
  }
}

async function waitForStagedDeployment(previousId, candidateId) {
  for (let attempt = 1; attempt <= 10; attempt++) {
    if (attempt > 1) await new Promise((r) => setTimeout(r, 3000));
    const newest = (await deploymentsNewestFirst())[0];
    if (isStagedDeployment(newest, candidateId, previousId)) return newest;
  }
  throw new Error(`newest deployment did not keep ${previousId} at 100% and stage ${candidateId} at 0%`);
}

async function verifyStagedVersion(versionId, commit, fingerprint) {
  let problem = "candidate endpoints were unreadable";
  for (let attempt = 1; attempt <= 20; attempt++) {
    if (attempt > 1) await new Promise((r) => setTimeout(r, 3000));
    const [version, health] = await Promise.all([readVersion(versionId), readHealth(versionId)]);
    problem = verifyStagedCandidate({ commit, versionId, fingerprint, version, health }) ?? "";
    if (!problem) return;
  }
  throw new Error(`candidate ${versionId} failed its staged health gate: ${problem}; previous version remains at 100%`);
}
