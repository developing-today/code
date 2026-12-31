#!/usr/bin/env node
// Build deploy-time content-addressed provenance graph pack (id.graph-pack/v2)
// and JSON summary for Launchpad deployments (Finding #4 / Pass-1 D6).
//
// Operator Script Argument Contract (#3352):
// Every argument is declared and validated strictly before any filesystem I/O
// or subprocess execution. Both `--opt value` and `--opt=value` are accepted
// identically. Unknown flags, stray positionals, duplicate flags, missing or
// empty values, invalid 40-hex commit SHAs, non-https --dt-repo-url values, or
// invalid --deployed-at values fail with a usage error on stderr naming the
// offending argument and exit code 2.
//
// Usage:
//   build-deploy-provenance.mjs \
//     --commit <40-hex-sha> \
//     --dt-repo-url <https-url> \
//     --out-pack <path> \
//     --out-json <path> \
//     [--repo-root <path>] \
//     [--worker <name>] \
//     [--deployed-at <iso-or-ms>]
//   build-deploy-provenance.mjs --help

import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { codepointOrder } from "../graph/pack.mjs";
import {
  HOSTNAME_RE,
  PROVENANCE_RELATIONS,
  SHA40_RE,
  createProvenanceBuilder,
  parseSpdxTokens,
} from "../src/provenance-graph.mjs";

const SCRIPT_DIR = dirname(fileURLToPath(import.meta.url));
export const DEFAULT_REPO_ROOT = resolve(SCRIPT_DIR, "../../..");
export const DEFAULT_WORKER = "id-launchpad";
export const DEFAULT_DEPLOYED_AT = "1970-01-01T00:00:00.000Z";
export const REPO_FULL_NAME = "developing-today/code";
export const REPO_SPDX_EXPRESSION = "MIT OR Apache-2.0";

const LICENSE_SPECS = Object.freeze([
  { filename: "LICENSE-MIT", spdxIds: ["MIT"] },
  { filename: "LICENSE-APACHE-2.0", spdxIds: ["Apache-2.0"] },
  { filename: "NOTICE", spdxIds: ["MIT", "Apache-2.0"] },
]);

const WORKER_NAME_RE = /^[a-z0-9][a-z0-9._-]{0,63}$/i;
const INTEGER_MS_RE = /^\d{1,16}$/;

const VALUE_OPTIONS = new Set([
  "--commit",
  "--dt-repo-url",
  "--out-pack",
  "--out-json",
  "--repo-root",
  "--worker",
  "--deployed-at",
]);
const BOOL_FLAGS = new Set(["--help", "-h"]);

export function usageText() {
  return [
    "Usage:",
    "  build-deploy-provenance.mjs \\",
    "    --commit <40-hex-sha> \\",
    "    --dt-repo-url <https-url> \\",
    "    --out-pack <path> \\",
    "    --out-json <path> \\",
    "    [--repo-root <path>] \\",
    "    [--worker <name>] \\",
    "    [--deployed-at <iso-or-ms>]",
    "  build-deploy-provenance.mjs --help",
    "",
    "Options:",
    "  --commit <sha40>        Required 40-character lowercase hex git commit SHA.",
    "  --dt-repo-url <url>     Required https:// DT repo URL (e.g. https://git.security.cab/developing-today/code.git).",
    "  --out-pack <path>       Required output path for binary id.graph-pack/v2.",
    "  --out-json <path>       Required output path for JSON provenance summary.",
    `  --repo-root <path>      Optional repository root containing LICENSE-MIT, LICENSE-APACHE-2.0, NOTICE (default: ${DEFAULT_REPO_ROOT}).`,
    `  --worker <name>         Optional deployed worker name (default: ${DEFAULT_WORKER}).`,
    `  --deployed-at <ts>      Optional ISO-8601 timestamp or epoch ms (default: ${DEFAULT_DEPLOYED_AT}).`,
    "  -h, --help              Show this usage text and exit 0.",
  ].join("\n");
}

function usageError(message) {
  const err = new Error(message);
  err.exitCode = 2;
  return err;
}

function validateNonEmptyPath(value, flag) {
  if (typeof value !== "string" || value.trim().length === 0 || value.includes("\0")) {
    throw usageError(`Invalid value for ${flag}: expected a non-empty file path.`);
  }
  return value.trim();
}

function hasRawDotPathSegment(rawUrl) {
  if (rawUrl.includes("\\")) return true;
  const afterScheme = rawUrl.replace(/^https:\/\/[^/?#]*/i, "");
  const rawPath = afterScheme.split(/[?#]/, 1)[0];
  for (const seg of rawPath.split(/[\\/]/)) {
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

function validateHttpsUrl(rawUrl, flag) {
  if (typeof rawUrl !== "string" || rawUrl.trim().length === 0) {
    throw usageError(`Invalid value for ${flag}: expected an https:// URL.`);
  }
  const trimmed = rawUrl.trim();
  if (/[\x00-\x1f\x7f]/.test(trimmed)) {
    throw usageError(`Invalid value for ${flag}: URL must not contain control characters.`);
  }
  if (/^https:\/\//i.test(trimmed) && hasRawDotPathSegment(trimmed)) {
    throw usageError(`Invalid value for ${flag}: URL must not contain path traversal segments.`);
  }
  let parsed;
  try {
    parsed = new URL(trimmed);
  } catch {
    throw usageError(`Invalid value for ${flag}: "${trimmed}" is not a valid URL.`);
  }
  if (parsed.protocol !== "https:" || !parsed.hostname) {
    throw usageError(`Invalid value for ${flag}: must use https:// scheme, got "${trimmed}".`);
  }
  if (!HOSTNAME_RE.test(parsed.hostname.toLowerCase())) {
    throw usageError(`Invalid value for ${flag}: "${parsed.hostname}" is not a valid hostname.`);
  }
  if (parsed.username || parsed.password) {
    throw usageError(`Invalid value for ${flag}: URL must not include credentials.`);
  }
  if (parsed.port) {
    throw usageError(`Invalid value for ${flag}: URL must not specify a non-default port.`);
  }
  if (parsed.search || parsed.hash) {
    throw usageError(`Invalid value for ${flag}: URL must not include query or fragment.`);
  }
  if (hasRawDotPathSegment(trimmed) || parsed.pathname.split("/").some((seg) => seg === "." || seg === "..")) {
    throw usageError(`Invalid value for ${flag}: URL must not contain path traversal segments.`);
  }
  const normPath = parsed.pathname.replace(/\/+$/, "").replace(/\.git$/i, "");
  if (normPath.toLowerCase() !== `/${REPO_FULL_NAME.toLowerCase()}`) {
    throw usageError(
      `Invalid value for ${flag}: URL path "${parsed.pathname}" must match /${REPO_FULL_NAME} (optional .git).`,
    );
  }
  return parsed.toString().replace(/\/+$/, "");
}

function parseDeployedAt(rawValue) {
  const trimmed = rawValue.trim();
  if (!trimmed) {
    throw usageError("Invalid value for --deployed-at: expected an ISO-8601 timestamp or epoch milliseconds.");
  }
  if (INTEGER_MS_RE.test(trimmed)) {
    const ms = Number(trimmed);
    if (!Number.isSafeInteger(ms)) {
      throw usageError(`Invalid value for --deployed-at: "${trimmed}" is out of safe integer range.`);
    }
    const d = new Date(ms);
    if (!Number.isFinite(d.getTime())) {
      throw usageError(`Invalid value for --deployed-at: "${trimmed}" is not a valid timestamp.`);
    }
    return d.toISOString();
  }
  const ms = Date.parse(trimmed);
  if (!Number.isFinite(ms)) {
    throw usageError(`Invalid value for --deployed-at: "${trimmed}" is not a valid ISO-8601 timestamp or epoch ms.`);
  }
  return new Date(ms).toISOString();
}

export function parseArgs(argv) {
  if (!Array.isArray(argv) || argv.length === 0) {
    throw usageError("Missing required arguments.\n" + usageText());
  }

  const parsed = {
    help: false,
    commit: null,
    dtRepoUrl: null,
    outPack: null,
    outJson: null,
    repoRoot: DEFAULT_REPO_ROOT,
    worker: DEFAULT_WORKER,
    deployedAt: DEFAULT_DEPLOYED_AT,
  };
  const seen = new Set();

  for (let i = 0; i < argv.length; i += 1) {
    const raw = argv[i];
    if (typeof raw !== "string") {
      throw usageError("Invalid argument type.");
    }
    if (!raw.startsWith("-") || raw === "-") {
      throw usageError(`Unexpected positional argument: ${raw}`);
    }
    if (raw === "--") {
      throw usageError("Unexpected argument separator: --");
    }

    const eqIdx = raw.indexOf("=");
    const flag = eqIdx === -1 ? raw : raw.slice(0, eqIdx);
    const hasInlineValue = eqIdx !== -1;
    const inlineValue = hasInlineValue ? raw.slice(eqIdx + 1) : null;

    if (BOOL_FLAGS.has(flag)) {
      if (hasInlineValue) {
        throw usageError(`Flag ${flag} does not accept a value.`);
      }
      if (seen.has(flag)) {
        throw usageError(`Duplicate flag: ${flag}`);
      }
      seen.add(flag);
      parsed.help = true;
      continue;
    }

    if (!VALUE_OPTIONS.has(flag)) {
      throw usageError(`Unknown option: ${flag}`);
    }
    if (seen.has(flag)) {
      throw usageError(`Duplicate option: ${flag}`);
    }
    seen.add(flag);

    let value;
    if (hasInlineValue) {
      value = inlineValue;
    } else {
      if (i + 1 >= argv.length) {
        throw usageError(`Missing value for option: ${flag}`);
      }
      value = argv[i + 1];
      if (typeof value === "string" && value.startsWith("-")) {
        throw usageError(`Missing value for option ${flag} (unexpected flag-like token: ${value}).`);
      }
      i += 1;
    }

    if (typeof value !== "string" || value.trim().length === 0) {
      throw usageError(`Missing value for option: ${flag}`);
    }

    switch (flag) {
      case "--commit": {
        const trimmed = value.trim();
        if (!SHA40_RE.test(trimmed)) {
          throw usageError(`Invalid value for --commit: expected 40-character lowercase hex SHA, got "${value}".`);
        }
        parsed.commit = trimmed;
        break;
      }
      case "--dt-repo-url":
        parsed.dtRepoUrl = validateHttpsUrl(value, "--dt-repo-url");
        break;
      case "--out-pack":
        parsed.outPack = validateNonEmptyPath(value, "--out-pack");
        break;
      case "--out-json":
        parsed.outJson = validateNonEmptyPath(value, "--out-json");
        break;
      case "--repo-root":
        parsed.repoRoot = resolve(validateNonEmptyPath(value, "--repo-root"));
        break;
      case "--worker": {
        const trimmed = value.trim();
        if (!WORKER_NAME_RE.test(trimmed)) {
          throw usageError(`Invalid value for --worker: "${value}".`);
        }
        parsed.worker = trimmed;
        break;
      }
      case "--deployed-at":
        parsed.deployedAt = parseDeployedAt(value);
        break;
      default:
        throw usageError(`Unknown option: ${flag}`);
    }
  }

  if (parsed.help) {
    return parsed;
  }

  for (const [key, flag] of [
    ["commit", "--commit"],
    ["dtRepoUrl", "--dt-repo-url"],
    ["outPack", "--out-pack"],
    ["outJson", "--out-json"],
  ]) {
    if (!parsed[key]) {
      throw usageError(`Missing required option: ${flag}`);
    }
  }

  return parsed;
}

export function buildDeployProvenance({
  commit,
  dtRepoUrl,
  repoRoot = DEFAULT_REPO_ROOT,
  worker = DEFAULT_WORKER,
  deployedAt = DEFAULT_DEPLOYED_AT,
}) {
  const b = createProvenanceBuilder();

  const repoRes = b.addRepo({
    fullName: REPO_FULL_NAME,
    dtRepoUrl,
  });
  const { commitId } = b.addGitCommit({
    sha: commit,
    repo: {
      fullName: REPO_FULL_NAME,
      dtRepoUrl,
    },
  });
  const deployId = b.addDeployRecord({
    worker,
    commitSha: commit,
    deployedAt,
    commitId,
  });

  const spdxMap = {};
  for (const tok of parseSpdxTokens(REPO_SPDX_EXPRESSION)) {
    const spdxId = b.addSpdxLicense(tok);
    spdxMap[tok] = spdxId;
    b.addLink(deployId, PROVENANCE_RELATIONS.SPDX_LICENSE, spdxId, "");
    b.addLink(repoRes.repoId, PROVENANCE_RELATIONS.SPDX_LICENSE, spdxId, "");
  }

  const licenseFileIds = [];
  for (const spec of LICENSE_SPECS) {
    const absPath = join(repoRoot, spec.filename);
    const bytes = new Uint8Array(readFileSync(absPath));
    const res = b.addLicenseFile({
      bytes,
      filename: spec.filename,
      spdxIds: spec.spdxIds,
    });
    for (const [tok, oid] of Object.entries(res.spdxLicenseIds)) {
      spdxMap[tok] = oid;
    }
    b.addLink(deployId, PROVENANCE_RELATIONS.LICENSE_FILE, res.id, spec.filename);
    b.addLink(repoRes.repoId, PROVENANCE_RELATIONS.LICENSE_FILE, res.id, spec.filename);
    licenseFileIds.push({
      filename: spec.filename,
      id: res.id,
      hash: res.hash,
      size: bytes.byteLength,
      spdxIds: Object.keys(res.spdxLicenseIds).sort(codepointOrder),
    });
  }

  const { objects, blobs, packBytes } = b.build();
  const packSha256 = createHash("sha256").update(packBytes).digest("hex");
  const sortedSpdxTokens = Object.keys(spdxMap).sort(codepointOrder);

  const ids = {
    repoId: repoRes.repoId,
    githubRepoId: repoRes.githubRepoId,
    dtRepoId: repoRes.dtRepoId,
    commitId,
    deployId,
    spdxIds: spdxMap,
    licenseFileIds,
  };

  const summary = {
    ok: true,
    commitSha: commit,
    worker,
    dtRepoUrl,
    deployedAt,
    ids,
    licenseFileIds,
    spdxIds: sortedSpdxTokens,
    objectCount: objects.size,
    blobCount: blobs.size,
    packBytes: packBytes.byteLength,
    packSha256,
  };

  return { packBytes, objects, blobs, summary };
}

export function main(argv = process.argv.slice(2)) {
  const args = parseArgs(argv);
  if (args.help) {
    process.stdout.write(usageText() + "\n");
    return 0;
  }

  const { packBytes, summary } = buildDeployProvenance({
    commit: args.commit,
    dtRepoUrl: args.dtRepoUrl,
    repoRoot: args.repoRoot,
    worker: args.worker,
    deployedAt: args.deployedAt,
  });

  const outPackAbs = resolve(args.outPack);
  const outJsonAbs = resolve(args.outJson);
  mkdirSync(dirname(outPackAbs), { recursive: true });
  mkdirSync(dirname(outJsonAbs), { recursive: true });
  writeFileSync(outPackAbs, packBytes);
  writeFileSync(outJsonAbs, JSON.stringify(summary, null, 2) + "\n", "utf8");
  process.stdout.write(JSON.stringify(summary) + "\n");
  return 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (err) {
    const code = typeof err?.exitCode === "number" ? err.exitCode : 1;
    process.stderr.write((err instanceof Error ? err.message : String(err)) + "\n");
    process.exitCode = code;
  }
}
