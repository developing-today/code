// Deploys the id-explorer Worker (the container image is built and
// pushed separately by .github/workflows/id-explorer-deploy.yml —
// wrangler.jsonc references the pre-pushed registry image, so no
// Docker daemon is involved here).
//
// Usage (the whole command line; anything else is a usage error,
// #3352 — the strict pattern copied from pkgs/cf-container-hello):
//   deploy.mjs [--dry-run] [--json]   deploy (validate only with --dry-run)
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
import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
// Prefer the package-local wrangler (devDependency, what CI installs);
// fall back to a wrangler on PATH (the operator seat's ~/tools/bin).
const localWrangler = join(here, "node_modules", ".bin", "wrangler");
const wranglerBin = existsSync(localWrangler) ? localWrangler : "wrangler";
const WORKER = "id-explorer";
const PUBLIC_BASE = "https://id-explorer.developing-today.workers.dev";
// The Cloudflare Access application in front of the Worker; its
// record carries the audience tag the Worker verifies JWTs against.
const ACCESS_APP_ID = "4ccb47c9-0137-41ab-8c82-3306fc06a135";

const USAGE = `usage: deploy.mjs [--dry-run] [--json]
       deploy.mjs status [--json]
       deploy.mjs secret [--json]`;

function usageError(message) {
  console.error(`${message}\n${USAGE}`);
  process.exit(2);
}

const rawArgs = process.argv.slice(2);
let verb = "deploy";
let dryRun = false;
let json = false;
const positional = [];
for (let i = 0; i < rawArgs.length; i++) {
  const arg = rawArgs[i];
  if (arg === "--dry-run") {
    if (dryRun) usageError("duplicate argument: --dry-run");
    dryRun = true;
  } else if (arg === "--json") {
    if (json) usageError("duplicate argument: --json");
    json = true;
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
  wrangler(["secret", "put", "ID_WEB_TOKEN"], value);
  out({ worker: WORKER, secret: "ID_WEB_TOKEN", set: true }, "ID_WEB_TOKEN secret set");
} else {
  const commit = execFileSync("git", ["rev-parse", "HEAD"], {
    cwd: here,
    encoding: "utf8",
  }).trim();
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
  wrangler(args);
  out(
    { worker: WORKER, version: commit, dryRun },
    dryRun ? `dry run ok (commit ${commit})` : `deployed ${WORKER} at commit ${commit}`,
  );
}
