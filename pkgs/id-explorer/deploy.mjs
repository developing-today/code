// Deploys the id-explorer Worker (the container image is built and
// pushed separately by .github/workflows/id-explorer-deploy.yml —
// wrangler.jsonc references the pre-pushed registry image, so no
// Docker daemon is involved here).
//
// Wrangler-ban status (#35124): the `secret` verb is converted to cf
// (cf workers secrets update). The deploy verb is BLOCKED on cf
// 1.3.0's containers config: cf migrate refuses containers outright
// ("Containers require manual review and were not migrated"), and a
// hand-written top-level `containers` entry fails cf's build-output
// validation. CI now supplies the pushed image digest directly,
// but the container↔Durable-Object linkage shape remains unsettled.
// Evidence and detail are recorded on #35124. The deploy verb stays
// on wrangler until cf can express this Worker; do not half-convert
// it — a deploy that drops the container binding breaks the Worker.
//
// Usage (the whole command line; anything else is a usage error,
// #3352 — the strict pattern copied from pkgs/cf-container-hello):
//   deploy.mjs [--dry-run] [--json] [--dt-repo-url <url>]
//                                     deploy (validate only with --dry-run)
//   deploy.mjs status [--json]        what the public routes answer now
//   deploy.mjs secret [--json]        set the ID_WEB_TOKEN Worker secret
//                                     from $ID_WEB_TOKEN_VALUE (deploy.sh
//                                     resolves it by name; never printed)
//
// Needs CLOUDFLARE_ACCOUNT_ID and CLOUDFLARE_API_TOKEN in the
// environment; deploy.sh sets both (the token by secret name only).
//
// The deploy verb also resolves the Worker's ACCESS_AUD var at
// release time from the "ID Explorer" Access application record
// (ACCESS_AUD_OVERRIDE in the environment wins, for an operator who
// cannot use the API route). The audience tag is read from its
// source of truth on every deploy instead of being copied into the
// repo; if it cannot be resolved the deploy fails rather than
// shipping a Worker that cannot verify Access identities (the
// Worker itself also fails closed without it).
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));

// The checked-in JSONC uses full-line comments. Parse the remaining
// JSON strictly and validate the entire target before binding a digest.
export function pinExplorerImage(configSource, account, digest) {
  if (typeof digest !== "string" || !/^sha256:[0-9a-f]{64}$/.test(digest) || /^sha256:0+$/.test(digest)) {
    throw new Error("Expected the SHA-256 image digest from this release");
  }
  if (typeof account !== "string" || !/^[0-9a-f]{32}$/.test(account)) {
    throw new Error("Expected the Explorer registry account");
  }
  const config = JSON.parse(configSource.replace(/^[ \t]*\/\/.*$/gm, ""));
  const repository = `registry.cloudflare.com/${account}/id-explorer`;
  const [container] = config.containers ?? [];
  if (config.name !== WORKER || config.containers?.length !== 1 ||
      container?.class_name !== "IdExplorerContainer" || container.image !== `${repository}:v1`) {
    throw new Error("Unexpected Explorer image target");
  }
  container.image = `${repository}@${digest}`;
  return JSON.stringify(config);
}

// Prefer the package-local wrangler (devDependency, what CI installs);
// fall back to a wrangler on PATH (the operator seat's ~/tools/bin).
const localWrangler = join(here, "node_modules", ".bin", "wrangler");
const wranglerBin = existsSync(localWrangler) ? localWrangler : "wrangler";
// The `secret` verb converted to cf under the wrangler ban (#35124);
// the deploy verb is still wrangler — see the blocker note at the top
// of this file.
const localCf = join(here, "node_modules", ".bin", "cf");
const cfBin = existsSync(localCf) ? localCf : "cf";
const WORKER = "id-explorer";
const DEFAULT_ORG = "developing-today";
const DEFAULT_REPO = "code";
const PUBLIC_BASE = "https://id-explorer.developing-today.workers.dev";
// The Cloudflare Access application in front of the Worker; its
// record carries the audience tag the Worker verifies JWTs against.
const ACCESS_APP_ID = "4ccb47c9-0137-41ab-8c82-3306fc06a135";
const SHA40_RE = /^[0-9a-f]{40}$/;
const REPO_SLUG_RE = /^[A-Za-z0-9._-]+$/;

const USAGE = `usage: deploy.mjs [--dry-run] [--json] [--dt-repo-url <url>]
       deploy.mjs status [--json]
       deploy.mjs secret [--json]`;

function validateRepoSlug(value, label) {
  const trimmed = typeof value === "string" ? value.trim() : "";
  if (!trimmed || !REPO_SLUG_RE.test(trimmed) || trimmed === "." || trimmed === "..") {
    throw new TypeError(`Invalid ${label} slug: ${value}`);
  }
  return trimmed;
}

function hasDotPathSegment(rawUrl) {
  if (rawUrl.includes("\\")) return true;
  const afterScheme = rawUrl.replace(/^https:\/\/[^/?#]*/i, "");
  const rawPath = afterScheme.split(/[?#]/, 1)[0];
  for (const seg of rawPath.split("/")) {
    if (seg === "." || seg === "..") return true;
    try {
      const dec1 = decodeURIComponent(seg);
      if (dec1 === "." || dec1 === ".." || dec1.includes("/") || dec1.includes("\\")) return true;
      const dec2 = decodeURIComponent(dec1);
      if (dec2 === "." || dec2 === ".." || dec2.includes("/") || dec2.includes("\\")) return true;
    } catch {
      return true;
    }
  }
  return false;
}

function parseDtRepoUrl(rawUrl, fallbackOrg, fallbackRepo) {
  const trimmed = typeof rawUrl === "string" ? rawUrl.trim() : "";
  if (!trimmed) return null;
  if (hasDotPathSegment(trimmed)) {
    throw new TypeError(`dtRepoUrl must not contain dot-segment path traversal: ${rawUrl}`);
  }
  let parsed;
  try {
    parsed = new URL(trimmed);
  } catch {
    throw new TypeError(`Invalid dtRepoUrl: ${rawUrl}`);
  }
  if (parsed.protocol !== "https:" || !parsed.hostname || parsed.username || parsed.password) {
    throw new TypeError(`dtRepoUrl must be a clean https:// URL without credentials: ${rawUrl}`);
  }
  const normalizedUrl = parsed.toString().replace(/\/+$/, "");
  const segments = parsed.pathname.split("/").filter(Boolean);
  const dtOrg = validateRepoSlug(segments.length >= 2 ? segments[0] : fallbackOrg, "dtRepo.org");
  const dtRepo = validateRepoSlug(
    segments.length >= 2 ? segments[1].replace(/\.git$/i, "") : fallbackRepo,
    "dtRepo.repo",
  );
  return {
    schema: "id.dt-repo/v1",
    url: normalizedUrl,
    org: dtOrg,
    repo: dtRepo,
    host: parsed.hostname.toLowerCase(),
    provider: "cloudflare-r2",
  };
}

/**
 * Build deterministic deploy provenance records and directed links
 * (`Repo` -> `GitHubRepo` + optional `DtRepo` <- `GitCommit` <- `DeployRecord`).
 */
export function buildDeployProvenance({
  commit,
  org = DEFAULT_ORG,
  repo = DEFAULT_REPO,
  dtRepoUrl = process.env.DT_REPO_URL || null,
  worker = WORKER,
  deployedAt = new Date().toISOString(),
} = {}) {
  const cleanSha = typeof commit === "string" ? commit.trim() : "";
  if (!SHA40_RE.test(cleanSha)) {
    throw new TypeError(`buildDeployProvenance requires a 40-char lowercase hex commit SHA, got: ${commit}`);
  }
  const cleanOrg = validateRepoSlug(org === undefined || org === null ? DEFAULT_ORG : org, "org");
  const cleanRepo = validateRepoSlug(repo === undefined || repo === null ? DEFAULT_REPO : repo, "repo");
  const fullName = `${cleanOrg}/${cleanRepo}`;
  const githubUrl = `https://github.com/${fullName}`;
  const dtRepo = dtRepoUrl ? parseDtRepoUrl(dtRepoUrl, cleanOrg, cleanRepo) : null;

  const links = [
    { from: "repo", relation: "github-repo", to: "githubRepo" },
    { from: "gitCommit", relation: "in-repo", to: "githubRepo" },
    { from: "gitCommit", relation: "commit-of", to: "repo" },
    { from: "deployRecord", relation: "deployed-commit", to: "gitCommit" },
  ];
  if (dtRepo) {
    links.push({ from: "repo", relation: "dt-repo", to: "dtRepo" });
    links.push({ from: "gitCommit", relation: "in-dt-repo", to: "dtRepo" });
  }

  const provenance = {
    schema: "id.deploy-provenance/v1",
    worker,
    deployedAt,
    repo: {
      schema: "id.repo/v1",
      fullName,
      org: cleanOrg,
      name: cleanRepo,
    },
    githubRepo: {
      schema: "id.github-repo/v1",
      url: githubUrl,
      org: cleanOrg,
      repo: cleanRepo,
      host: "github.com",
    },
    gitCommit: {
      schema: "id.git-commit/v1",
      sha: cleanSha,
      url: `${githubUrl}/commit/${cleanSha}`,
      repoFullName: fullName,
    },
    deployRecord: {
      schema: "id.deploy-record/v1",
      worker,
      commitSha: cleanSha,
      deployedAt,
    },
    links,
  };
  if (dtRepo) {
    provenance.dtRepo = dtRepo;
  }
  return provenance;
}

function usageError(message) {
  console.error(`${message}\n${USAGE}`);
  process.exit(2);
}

async function runCli(rawArgs) {
  let verb = "deploy";
  let dryRun = false;
  let json = false;
  let dtRepoUrl = null;
  let sawDtRepoUrl = false;
  const positional = [];
  for (let i = 0; i < rawArgs.length; i++) {
    const arg = rawArgs[i];
    if (arg === "--dry-run") {
      if (dryRun) usageError("duplicate argument: --dry-run");
      dryRun = true;
    } else if (arg === "--json") {
      if (json) usageError("duplicate argument: --json");
      json = true;
    } else if (arg === "--dt-repo-url") {
      if (sawDtRepoUrl) usageError("duplicate argument: --dt-repo-url");
      if (i + 1 >= rawArgs.length || rawArgs[i + 1].startsWith("-")) {
        usageError("missing value for --dt-repo-url");
      }
      dtRepoUrl = rawArgs[++i];
      sawDtRepoUrl = true;
    } else if (arg.startsWith("--dt-repo-url=")) {
      if (sawDtRepoUrl) usageError("duplicate argument: --dt-repo-url");
      const val = arg.slice("--dt-repo-url=".length);
      if (!val) usageError("missing value for --dt-repo-url");
      dtRepoUrl = val;
      sawDtRepoUrl = true;
    } else if (arg.startsWith("-")) {
      usageError(`unrecognized argument: ${arg}`);
    } else {
      positional.push(arg);
    }
  }
  if (positional.length > 1) usageError(`unrecognized arguments: ${positional.join(" ")}`);
  if (positional.length === 1) {
    verb = positional[0];
    if (!["status", "secret"].includes(verb)) usageError(`unknown verb: ${verb}`);
  }
  if (dryRun && verb !== "deploy") usageError("--dry-run only applies to deploy");
  if (sawDtRepoUrl && verb !== "deploy") usageError("--dt-repo-url only applies to deploy");

  const effectiveDtRepoUrl = sawDtRepoUrl ? dtRepoUrl : (process.env.DT_REPO_URL || null);
  if (effectiveDtRepoUrl) {
    try {
      parseDtRepoUrl(effectiveDtRepoUrl, DEFAULT_ORG, DEFAULT_REPO);
    } catch (err) {
      usageError(err.message);
    }
  }

  function out(obj, human) {
    if (json) console.log(JSON.stringify(obj));
    else console.log(human);
  }

  function wrangler(args, input) {
    return execFileSync(wranglerBin, args, {
      cwd: here,
      input,
      stdio: input === undefined ? "inherit" : ["pipe", "inherit", "inherit"],
    });
  }

  if (verb === "status") {
    const report = {};
    for (const path of ["/version", "/worker-marker"]) {
      try {
        const res = await fetch(`${PUBLIC_BASE}${path}`);
        report[path] = { status: res.status, body: (await res.text()).trim().slice(0, 200) };
      } catch (err) {
        report[path] = { error: String(err) };
      }
    }
    out({ worker: WORKER, routes: report }, JSON.stringify(report, null, 2));
  } else if (verb === "secret") {
    const value = process.env.ID_WEB_TOKEN_VALUE;
    if (!value) {
      console.error("ID_WEB_TOKEN_VALUE is not set (deploy.sh resolves it by secret name)");
      process.exit(2);
    }
    // cf workers secrets update is the cf equivalent of wrangler
    // secret put (census map, #35124): it creates a new version
    // carrying the secret. cf has no stdin mode, so the value travels
    // via argv — the census's recorded minor gap; deploy.sh resolves
    // the value by secret name and it is never printed here.
    try {
      execFileSync(
        cfBin,
        ["workers", "secrets", "update", "ID_WEB_TOKEN", "--worker", WORKER, "--type", "secret_text", "--text", value],
        { cwd: here, stdio: "inherit" },
      );
    } catch {
      // Never let the thrown error propagate: execFileSync's message
      // embeds the full command line, value included.
      console.error("cf workers secrets update failed for ID_WEB_TOKEN (value withheld)");
      process.exit(1);
    }
    out({ worker: WORKER, secret: "ID_WEB_TOKEN", set: true }, "ID_WEB_TOKEN secret set");
  } else {
    const commit = execFileSync("git", ["rev-parse", "HEAD"], {
      cwd: here,
      encoding: "utf8",
    }).trim();
    const digest = process.env.EXPLORER_IMAGE_DIGEST;
    const pinned = digest !== undefined || (!dryRun && process.env.GITHUB_ACTIONS === "true")
      ? pinExplorerImage(readFileSync(join(here, "wrangler.jsonc"), "utf8"), process.env.CLOUDFLARE_ACCOUNT_ID, digest)
      : null;
    const args = [
      "deploy",
      "--var",
      `VERSION:${commit}`,
      "--tag",
      `git-${commit.slice(0, 12)}`,
      "--message",
      `git ${commit}`,
    ];

    // Resolve ACCESS_AUD (see the header comment). An env override
    // wins; otherwise read the Access app record with the deploy's own
    // API credentials. Failure to resolve aborts a real deploy; a dry
    // run only warns, since it ships nothing.
    let accessAud = process.env.ACCESS_AUD_OVERRIDE || null;
    if (!accessAud) {
      const account = process.env.CLOUDFLARE_ACCOUNT_ID;
      const token = process.env.CLOUDFLARE_API_TOKEN;
      if (account && token) {
        try {
          const res = await fetch(
            `https://api.cloudflare.com/client/v4/accounts/${account}/access/apps/${ACCESS_APP_ID}`,
            { headers: { Authorization: `Bearer ${token}` } },
          );
          if (!res.ok) throw new Error(`HTTP ${res.status}`);
          const body = await res.json();
          const aud = body?.result?.aud;
          if (typeof aud !== "string" || aud === "") {
            throw new Error("the app record carried no aud");
          }
          accessAud = aud;
        } catch (err) {
          console.error(`could not resolve ACCESS_AUD from the Access app record: ${err.message ?? err}`);
          if (!dryRun) process.exit(1);
        }
      }
    }
    if (accessAud) {
      args.push("--var", `ACCESS_AUD:${accessAud}`);
    } else if (!dryRun) {
      console.error(
        "ACCESS_AUD is unresolvable (no ACCESS_AUD_OVERRIDE, no usable CLOUDFLARE_API_TOKEN): refusing to deploy an unverifiable Worker",
      );
      process.exit(1);
    } else {
      console.error("warning: dry run without ACCESS_AUD; a real deploy would refuse");
    }

    if (dryRun) args.push("--dry-run");
    if (pinned !== null) {
      // Keep relative entrypoint and asset paths rooted beside wrangler.jsonc.
      const configPath = join(here, `.wrangler-release-${process.pid}.json`);
      writeFileSync(configPath, pinned, { flag: "wx", mode: 0o600 });
      try {
        wrangler([...args, "--config", configPath]);
      } finally {
        unlinkSync(configPath);
      }
    } else {
      wrangler(args);
    }
    const provenance = buildDeployProvenance({
      commit,
      worker: WORKER,
      dtRepoUrl: effectiveDtRepoUrl,
    });
    out(
      { worker: WORKER, version: commit, dryRun, provenance },
      dryRun ? `dry run ok (commit ${commit})` : `deployed ${WORKER} at commit ${commit}`,
    );
  }
}

const isDirectRun = Boolean(
  process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url),
);
if (isDirectRun) {
  await runCli(process.argv.slice(2));
}

