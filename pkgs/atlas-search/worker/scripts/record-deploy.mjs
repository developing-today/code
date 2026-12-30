#!/usr/bin/env node
/**
 * Record one atlas-search deploy in the atlas_versions registry
 * (G4, #18610; design #9099 §6.1). The deploy step runs this once per
 * upload, promotion and rollback, right after the cf versions step it
 * records (see README.md "Deploy"). It appends the same row
 * `VersionRegistry.recordWorkerDeploy` writes (src/version_registry.ts):
 * kind `worker`, name the Worker, version the Cloudflare version id,
 * digest SHA-256 of `worker<TAB>name<TAB>version-id<TAB>commit`, and
 * the event detail as JSON in `source`.
 *
 * Command line (the whole contract; anything else is a usage error):
 *   node scripts/record-deploy.mjs --version-id <id> --commit <sha>
 *     --event upload|promotion|rollback [--tag <tag>]
 *     [--rollback-of <version-id>] [--at-ms <unix-ms>]
 *     [--cf-bin <path>]
 * --rollback-of is required for --event rollback and rejected
 * otherwise. The insert runs through `cf d1 query` against the
 * atlas-hot-cache database (the Worker's HOT_CACHE D1, whose
 * migrations include 0007_atlas_versions.sql); cf addresses D1
 * databases by id, taken from HOT_CACHE_DATABASE_ID with the same
 * default cloudflare.config.ts uses.
 */
import { createHash } from "node:crypto";
import { accessSync, constants } from "node:fs";
import { execFileSync } from "node:child_process";

const WORKER_NAME = "atlas-search";
const DATABASE_ID = process.env.HOT_CACHE_DATABASE_ID ?? "38a3e95d-163b-49f9-abf4-eeea4cf77cbb";
const EVENTS = ["upload", "promotion", "rollback"];

function usageError(message) {
  console.error(`record-deploy: ${message}`);
  console.error(
    "usage: node scripts/record-deploy.mjs --version-id <id> --commit <sha> " +
      "--event upload|promotion|rollback [--tag <tag>] [--rollback-of <version-id>] " +
      "[--at-ms <unix-ms>] [--cf-bin <path>]",
  );
  process.exit(2);
}

function parseArgs(argv) {
  const args = {};
  const known = new Set([
    "--version-id",
    "--commit",
    "--event",
    "--tag",
    "--rollback-of",
    "--at-ms",
    "--cf-bin",
  ]);
  for (let i = 0; i < argv.length; i += 2) {
    const flag = argv[i];
    const value = argv[i + 1];
    if (!known.has(flag) || value === undefined || value.startsWith("--")) {
      usageError(`unaccounted argument: ${flag ?? ""} ${value ?? ""}`.trim());
    }
    if (args[flag] !== undefined) usageError(`repeated argument: ${flag}`);
    args[flag] = value;
  }
  return args;
}

// Version ids, commits and tags are stamped by the deploy tooling;
// keep them to characters that need no SQL escaping beyond doubling
// single quotes, and reject anything else outright.
function token(value, flag) {
  if (!/^[A-Za-z0-9][A-Za-z0-9._-]*$/.test(value)) {
    usageError(`${flag} has characters outside [A-Za-z0-9._-]: ${value}`);
  }
  return value;
}

const args = parseArgs(process.argv.slice(2));
const versionId = token(args["--version-id"] ?? usageError("missing --version-id"), "--version-id");
const commit = token(args["--commit"] ?? usageError("missing --commit"), "--commit");
const event = args["--event"] ?? usageError("missing --event");
if (!EVENTS.includes(event)) usageError(`--event must be one of ${EVENTS.join("|")}`);
const tag = args["--tag"] === undefined ? null : token(args["--tag"], "--tag");
const rollbackOf = args["--rollback-of"] === undefined ? null : token(args["--rollback-of"], "--rollback-of");
if (event === "rollback" && rollbackOf === null) usageError("--event rollback requires --rollback-of");
if (event !== "rollback" && rollbackOf !== null) usageError("--rollback-of is only for --event rollback");
const cfBin = args["--cf-bin"] ?? "cf";
if (args["--cf-bin"] !== undefined) {
  try {
    accessSync(cfBin, constants.X_OK);
  } catch {
    usageError("--cf-bin must name an executable file");
  }
}
const atMs = args["--at-ms"] === undefined ? Date.now() : Number(args["--at-ms"]);
if (!Number.isInteger(atMs) || atMs <= 0) usageError("--at-ms must be a positive integer (unix ms)");

const digest = createHash("sha256").update(`worker\t${WORKER_NAME}\t${versionId}\t${commit}`).digest("hex");
const source = JSON.stringify({ commit, tag, event, rollback_of: rollbackOf });
const sql =
  "INSERT INTO atlas_versions (kind, name, version, digest, applied_at_ms, source) VALUES " +
  `('worker', '${WORKER_NAME}', '${versionId}', '${digest}', ${atMs}, '${source.replaceAll("'", "''")}');`;

execFileSync(cfBin, ["d1", "query", DATABASE_ID, "--sql", sql], { stdio: "inherit" });
console.log(`recorded ${event} of ${WORKER_NAME} version ${versionId} (commit ${commit}) in atlas_versions`);
