#!/usr/bin/env node
// Strict CLI for ID Launchpad publisher automation (#3352 contract).
// Every flag, option value, and subcommand is validated strictly against this
// grammar before touching the filesystem, reading env secrets, or calling fetch().
//
// Usage:
//   launchpad-publish.mjs publish [--endpoint URL] [--token-env VAR] --manifest FILE --file FILE [--primary-genre SLUG] [--genres LIST] [--dry-run]
//   launchpad-publish.mjs releases [--endpoint URL] [--token-env VAR] --id ID [--dry-run]
//   launchpad-publish.mjs rollback [--endpoint URL] [--token-env VAR] --id ID --seq N [--dry-run]
//   launchpad-publish.mjs tokens [--endpoint URL] [--cookie-env VAR] [--action list|create|revoke] [--label TEXT] [--scopes LIST] [--prefix PREFIX] [--dry-run]
//   launchpad-publish.mjs --help

import { readFileSync } from "node:fs";
import { basename } from "node:path";

const DEFAULT_ENDPOINT = "https://id-launchpad.developing-today.workers.dev";
const DEFAULT_TOKEN_ENV = "LAUNCHPAD_TOKEN";
const DEFAULT_COOKIE_ENV = "LAUNCHPAD_COOKIE";
const MAX_INLINE_BYTES = 1048576;
const GENRE_SLUG_RE = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const RESERVED_PROTO = new Set(["__proto__", "constructor", "prototype", "toString", "valueOf", "hasOwnProperty"]);

function isValidGenreSlug(value) {
  return typeof value === "string" && value.length >= 1 && value.length <= 32 &&
    GENRE_SLUG_RE.test(value) && !RESERVED_PROTO.has(value);
}

const SUBCOMMANDS = new Set(["publish", "releases", "rollback", "tokens"]);
const VALUE_OPTIONS = new Set([
  "--endpoint",
  "--token-env",
  "--cookie-env",
  "--manifest",
  "--file",
  "--primary-genre",
  "--genres",
  "--id",
  "--seq",
  "--action",
  "--label",
  "--scopes",
  "--prefix",
]);
const BOOL_FLAGS = new Set(["--dry-run", "--help", "-h"]);
const ALLOWED_BY_SUBCOMMAND = {
  publish: new Set(["--endpoint", "--token-env", "--manifest", "--file", "--primary-genre", "--genres", "--dry-run", "--help", "-h"]),
  releases: new Set(["--endpoint", "--token-env", "--id", "--dry-run", "--help", "-h"]),
  rollback: new Set(["--endpoint", "--token-env", "--id", "--seq", "--dry-run", "--help", "-h"]),
  tokens: new Set([
    "--endpoint",
    "--cookie-env",
    "--action",
    "--label",
    "--scopes",
    "--prefix",
    "--dry-run",
    "--help",
    "-h",
  ]),
};

export function usageText() {
  return [
    "Usage:",
    "  launchpad-publish.mjs publish [--endpoint URL] [--token-env VAR] --manifest FILE --file FILE [--primary-genre SLUG] [--genres LIST] [--dry-run]",
    "  launchpad-publish.mjs releases [--endpoint URL] [--token-env VAR] --id ID [--dry-run]",
    "  launchpad-publish.mjs rollback [--endpoint URL] [--token-env VAR] --id ID --seq N [--dry-run]",
    "  launchpad-publish.mjs tokens [--endpoint URL] [--cookie-env VAR] [--action list|create|revoke] [--label TEXT] [--scopes LIST] [--prefix PREFIX] [--dry-run]",
    "  launchpad-publish.mjs --help",
  ].join("\n");
}

function usageError(message) {
  const err = new Error(message);
  err.exitCode = 2;
  return err;
}

export function parseArgs(argv) {
  if (!Array.isArray(argv) || argv.length === 0) {
    throw usageError("Missing subcommand.\n" + usageText());
  }
  if (argv.length === 1 && (argv[0] === "--help" || argv[0] === "-h")) {
    return { help: true };
  }
  const subcommand = argv[0];
  if (subcommand.startsWith("-")) {
    throw usageError(`Unknown option before subcommand: ${subcommand}`);
  }
  if (!SUBCOMMANDS.has(subcommand)) {
    throw usageError(`Unknown subcommand: ${subcommand}`);
  }

  const parsed = {
    help: false,
    subcommand,
    endpoint: DEFAULT_ENDPOINT,
    tokenEnv: DEFAULT_TOKEN_ENV,
    cookieEnv: DEFAULT_COOKIE_ENV,
    dryRun: false,
    action: "list",
  };
  const seen = new Set();

  for (let i = 1; i < argv.length; i++) {
    const raw = argv[i];
    if (!raw.startsWith("-")) {
      throw usageError(`Unexpected positional argument: ${raw}`);
    }
    const eq = raw.indexOf("=");
    const flag = eq >= 0 ? raw.slice(0, eq) : raw;
    if (!VALUE_OPTIONS.has(flag) && !BOOL_FLAGS.has(flag)) {
      throw usageError(`Unknown option: ${raw}`);
    }
    if (!ALLOWED_BY_SUBCOMMAND[subcommand].has(flag)) {
      throw usageError(`Option ${flag} is not valid for subcommand ${subcommand}`);
    }
    if (seen.has(flag)) {
      throw usageError(`Duplicate option: ${flag}`);
    }
    seen.add(flag);

    if (BOOL_FLAGS.has(flag)) {
      if (eq >= 0) throw usageError(`Boolean flag ${flag} does not accept a value: ${raw}`);
      if (flag === "--help" || flag === "-h") parsed.help = true;
      if (flag === "--dry-run") parsed.dryRun = true;
      continue;
    }

    let val;
    if (eq >= 0) {
      val = raw.slice(eq + 1);
    } else {
      if (i + 1 >= argv.length) throw usageError(`Missing value for option ${flag}`);
      val = argv[++i];
      if (val.startsWith("-")) throw usageError(`Missing value for option ${flag} (got ${val})`);
    }
    if (!val.length) throw usageError(`Empty value for option ${flag}`);

    if (flag === "--endpoint") parsed.endpoint = val;
    else if (flag === "--token-env") parsed.tokenEnv = val;
    else if (flag === "--cookie-env") parsed.cookieEnv = val;
    else if (flag === "--manifest") parsed.manifest = val;
    else if (flag === "--file") parsed.file = val;
    else if (flag === "--primary-genre") parsed.primaryGenre = val;
    else if (flag === "--genres") parsed.genres = val;
    else if (flag === "--id") parsed.id = val;
    else if (flag === "--seq") parsed.seq = val;
    else if (flag === "--action") parsed.action = val;
    else if (flag === "--label") parsed.label = val;
    else if (flag === "--scopes") parsed.scopes = val;
    else if (flag === "--prefix") parsed.prefix = val;
  }

  if (parsed.help) return parsed;

  let base;
  try {
    base = new URL(parsed.endpoint);
  } catch {
    throw usageError(`Invalid --endpoint URL: ${parsed.endpoint}`);
  }
  if (base.protocol !== "https:" && base.hostname !== "localhost" && base.hostname !== "127.0.0.1") {
    throw usageError(`--endpoint must use https:// (got ${parsed.endpoint})`);
  }
  parsed.endpoint = base.origin;

  if (subcommand === "publish") {
    if (!parsed.manifest) throw usageError("publish requires --manifest FILE");
    if (!parsed.file) throw usageError("publish requires --file FILE");
    if (parsed.primaryGenre !== undefined) {
      if (!isValidGenreSlug(parsed.primaryGenre)) {
        throw usageError(`Invalid --primary-genre slug: ${parsed.primaryGenre}`);
      }
    }
    if (parsed.genres !== undefined) {
      const items = parsed.genres.split(",").map((s) => s.trim()).filter(Boolean);
      if (!items.length || !items.every(isValidGenreSlug)) {
        throw usageError(`Invalid --genres list: ${parsed.genres}`);
      }
      const unique = [...new Set(items)];
      if (unique.length > 8) {
        throw usageError(`--genres allows at most 8 unique slugs (got ${unique.length})`);
      }
      parsed.genreList = unique;
    }
  } else if (subcommand === "releases") {
    if (!parsed.id) throw usageError("releases requires --id ID");
  } else if (subcommand === "rollback") {
    if (!parsed.id) throw usageError("rollback requires --id ID");
    if (!parsed.seq) throw usageError("rollback requires --seq N");
    if (!/^[1-9]\d*$/.test(parsed.seq)) throw usageError(`Invalid --seq integer: ${parsed.seq}`);
    parsed.seqNumber = Number(parsed.seq);
  } else if (subcommand === "tokens") {
    if (!["list", "create", "revoke"].includes(parsed.action)) {
      throw usageError(`Invalid --action for tokens: ${parsed.action}`);
    }
    if (parsed.action === "create") {
      if (!parsed.label) throw usageError("tokens --action create requires --label TEXT");
      const rawScopes = (parsed.scopes || "read,publish").split(",").map((s) => s.trim()).filter(Boolean);
      if (!rawScopes.length || !rawScopes.every((s) => ["read", "publish", "rollback"].includes(s))) {
        throw usageError(`Invalid --scopes list: ${parsed.scopes}`);
      }
      parsed.scopeList = [...new Set(rawScopes)];
    } else if (parsed.action === "revoke") {
      if (!parsed.prefix || !/^idp_[a-f0-9]{8}$/.test(parsed.prefix)) {
        throw usageError("tokens --action revoke requires --prefix idp_<8hex>");
      }
    }
  }
  return parsed;
}

const hex = (bytes) => Array.from(new Uint8Array(bytes), (b) => b.toString(16).padStart(2, "0")).join("");

export async function runCli(argv, { fetchImpl = globalThis.fetch, env = process.env, readFile = readFileSync, stdout = console.log } = {}) {
  const opts = parseArgs(argv);
  if (opts.help) {
    stdout(usageText());
    return { ok: true, help: true };
  }

  const apiUrl = opts.endpoint + "/try/store/api";
  if (opts.subcommand === "publish") {
    const manifestObj = JSON.parse(readFile(opts.manifest, "utf8"));
    if (opts.primaryGenre !== undefined) {
      manifestObj.primaryGenre = opts.primaryGenre;
    }
    if (opts.genreList !== undefined) {
      const primary = opts.primaryGenre ?? manifestObj.primaryGenre;
      if (primary && isValidGenreSlug(primary)) {
        const merged = [primary, ...opts.genreList.filter((g) => g !== primary)];
        if (merged.length > 8) {
          throw usageError(`Combined primaryGenre and --genres allows at most 8 unique slugs (got ${merged.length})`);
        }
        manifestObj.genres = merged;
      } else {
        manifestObj.genres = opts.genreList;
      }
    } else if (opts.primaryGenre !== undefined && Array.isArray(manifestObj.genres)) {
      const merged = [opts.primaryGenre, ...manifestObj.genres.filter((g) => g !== opts.primaryGenre)];
      if (merged.length > 8) {
        throw usageError(`Combined --primary-genre and manifest.genres allows at most 8 unique slugs (got ${merged.length})`);
      }
      manifestObj.genres = merged;
    }
    const bytes = readFile(opts.file);
    const filename = basename(opts.file);
    const sha256 = hex(await crypto.subtle.digest("SHA-256", bytes));
    const useMultipartR2 = bytes.byteLength > MAX_INLINE_BYTES;
    if (opts.dryRun) {
      const plan = {
        dryRun: true,
        subcommand: "publish",
        endpoint: apiUrl,
        filename,
        size: bytes.byteLength,
        sha256,
        mode: useMultipartR2 ? "prepare+put" : "inline-publish",
        listing: manifestObj,
      };
      stdout(JSON.stringify(plan, null, 2));
      return plan;
    }
    const token = env[opts.tokenEnv];
    if (!token) throw new Error(`Missing publisher token in environment variable ${opts.tokenEnv}`);
    const authHeaders = { Authorization: `Bearer ${token}`, "Content-Type": "application/json" };
    if (!useMultipartR2) {
      const res = await fetchImpl(apiUrl, {
        method: "POST",
        headers: authHeaders,
        body: JSON.stringify({
          op: "publish",
          listing: manifestObj,
          filename,
          base64: Buffer.from(bytes).toString("base64"),
        }),
      });
      const out = await res.json();
      if (!res.ok) throw new Error(out.error || `HTTP ${res.status}`);
      stdout(JSON.stringify(out, null, 2));
      return out;
    }
    const prepRes = await fetchImpl(apiUrl, {
      method: "POST",
      headers: authHeaders,
      body: JSON.stringify({ op: "prepare", listing: manifestObj, filename, size: bytes.byteLength, sha256 }),
    });
    const prep = await prepRes.json();
    if (!prepRes.ok) throw new Error(prep.error || `HTTP ${prepRes.status}`);
    const putRes = await fetchImpl(apiUrl + "?upload=" + encodeURIComponent(prep.upload), {
      method: "PUT",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/octet-stream" },
      body: bytes,
    });
    const putOut = await putRes.json();
    if (!putRes.ok) throw new Error(putOut.error || `HTTP ${putRes.status}`);
    stdout(JSON.stringify(putOut, null, 2));
    return putOut;
  }

  if (opts.subcommand === "releases" || opts.subcommand === "rollback") {
    const payload = opts.subcommand === "releases"
      ? { op: "releases", id: opts.id }
      : { op: "rollback", id: opts.id, seq: opts.seqNumber };
    if (opts.dryRun) {
      const plan = { dryRun: true, subcommand: opts.subcommand, endpoint: apiUrl, body: payload };
      stdout(JSON.stringify(plan, null, 2));
      return plan;
    }
    const token = env[opts.tokenEnv];
    if (!token) throw new Error(`Missing publisher token in environment variable ${opts.tokenEnv}`);
    const res = await fetchImpl(apiUrl, {
      method: "POST",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      body: JSON.stringify(payload),
    });
    const out = await res.json();
    if (!res.ok) throw new Error(out.error || `HTTP ${res.status}`);
    stdout(JSON.stringify(out, null, 2));
    return out;
  }

  // tokens management (session cookie required by Launchpad)
  const payload = opts.action === "list"
    ? { op: "token_list" }
    : opts.action === "create"
      ? { op: "token_create", label: opts.label, scopes: opts.scopeList }
      : { op: "token_revoke", prefix: opts.prefix };
  if (opts.dryRun) {
    const plan = { dryRun: true, subcommand: "tokens", endpoint: apiUrl, body: payload };
    stdout(JSON.stringify(plan, null, 2));
    return plan;
  }
  const cookie = env[opts.cookieEnv];
  if (!cookie) throw new Error(`Missing Launchpad session cookie in environment variable ${opts.cookieEnv}`);
  const res = await fetchImpl(apiUrl, {
    method: "POST",
    headers: { Cookie: cookie, Origin: opts.endpoint, "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  const out = await res.json();
  if (!res.ok) throw new Error(out.error || `HTTP ${res.status}`);
  stdout(JSON.stringify(out, null, 2));
  return out;
}

if (import.meta.url === `file://${process.argv[1]}`) {
  runCli(process.argv.slice(2)).catch((error) => {
    console.error(error?.message || String(error));
    process.exit(error?.exitCode || 1);
  });
}
