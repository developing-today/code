#!/usr/bin/env node
// Launchpad release census for code#24400.
//
// Usage: node release-census.mjs --candidate-sha SHA --roster JSON \
//   --bundled-catalog JSON --version-url HTTPS_URL --catalog-url HTTPS_URL
//
// Operator script argument contract (#3352): this is the entire CLI. Parse
// and validate every argument before file reads or network requests. Unknown,
// duplicate, missing, or positional arguments exit 2. Production requests are
// bounded read-only GETs; a 403/429 retries once with the documented browser
// User-Agent and the report records which path returned the data.

import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { DEFAULT_ALIASES } from "./src/default-aliases.mjs";

export const USAGE = `Usage: node release-census.mjs --candidate-sha SHA --roster JSON --bundled-catalog JSON --version-url HTTPS_URL --catalog-url HTTPS_URL

Compare the web-app roster and built catalog with the deployed Launchpad
revision and catalog. The JSON report includes alias collisions, aliasMappingsClean
and SHA-256 digests of both catalogs before JSON parsing.
--fail-on-drift exits 3 when revisions, ID sets, aliases or catalog bytes differ.
Read/parse failures exit 1, invalid arguments exit 2.`;

const REQUIRED = [
  "--candidate-sha",
  "--roster",
  "--bundled-catalog",
  "--version-url",
  "--catalog-url",
];
const FLAGS = ["--fail-on-drift"];

const BROWSER_USER_AGENT =
  "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

export class UsageError extends Error {}

export function parseArgs(argv) {
  if (argv.length === 1 && argv[0] === "--help") return { help: true };
  const values = {};
  const flags = new Set();
  for (let index = 0; index < argv.length; index += 1) {
    const option = argv[index];
    if (FLAGS.includes(option)) {
      if (flags.has(option)) throw new UsageError(`${option} was given more than once\n${USAGE}`);
      flags.add(option);
      continue;
    }
    if (!REQUIRED.includes(option)) {
      throw new UsageError(`unrecognised argument: ${option}\n${USAGE}`);
    }
    if (Object.hasOwn(values, option)) {
      throw new UsageError(`${option} was given more than once\n${USAGE}`);
    }
    const value = argv[index + 1];
    if (value === undefined || value.startsWith("--")) {
      throw new UsageError(`${option} requires a value\n${USAGE}`);
    }
    values[option] = value;
    index += 1;
  }
  for (const option of REQUIRED) {
    if (!Object.hasOwn(values, option)) {
      throw new UsageError(`${option} is required\n${USAGE}`);
    }
  }
  if (!/^[0-9a-f]{40}$/.test(values["--candidate-sha"])) {
    throw new UsageError(`--candidate-sha must be a 40-character lowercase Git SHA\n${USAGE}`);
  }
  for (const option of ["--version-url", "--catalog-url"]) {
    let url;
    try {
      url = new URL(values[option]);
    } catch {
      throw new UsageError(`${option} must be an HTTPS URL\n${USAGE}`);
    }
    if (url.protocol !== "https:") {
      throw new UsageError(`${option} must be an HTTPS URL\n${USAGE}`);
    }
  }
  return {
    candidateSha: values["--candidate-sha"],
    rosterPath: values["--roster"],
    bundledCatalogPath: values["--bundled-catalog"],
    versionUrl: values["--version-url"],
    catalogUrl: values["--catalog-url"],
    failOnDrift: flags.has("--fail-on-drift"),
  };
}

function ids(rows, label) {
  if (!Array.isArray(rows)) throw new TypeError(`${label} must be a JSON array`);
  const values = rows.map((row, index) => {
    if (!row || typeof row.id !== "string" || row.id.length === 0) {
      throw new TypeError(`${label}[${index}] has no stable app id`);
    }
    return row.id;
  });
  return {
    values,
    duplicates: [...new Set(values.filter((id, index) => values.indexOf(id) !== index))].sort(),
    set: new Set(values),
  };
}

function difference(left, right) {
  return [...left].filter((id) => !right.has(id)).sort();
}

function findAliasCollisions(rows) {
  const ids = new Set(rows.map((row) => row.id));
  const aliases = new Map(rows
    .filter((row) => typeof row.title === "string")
    .map((row) => [row.title.normalize("NFC"), row.id]));
  for (const [target, alias] of DEFAULT_ALIASES) {
    if (ids.has(target) && !aliases.has(alias)) aliases.set(alias, target);
  }
  return [...aliases]
    .filter(([alias, target]) => alias !== target && ids.has(alias))
    .map(([alias, target]) => ({ alias, target, stableId: alias }))
    .sort((a, b) => a.alias.localeCompare(b.alias));
}

export function compareReleaseCensus({ candidateSha, deployedSha, roster, bundled, deployed }) {
  if (!/^[0-9a-f]{40}$/.test(candidateSha) || !/^[0-9a-f]{40}$/.test(deployedSha)) {
    throw new TypeError("candidate and deployed revisions must be complete Git SHAs");
  }
  if (!Array.isArray(roster)) throw new TypeError("roster must be a JSON array");
  const allSource = ids(roster, "source roster");
  const webRoster = roster.filter((row) =>
    row && row.service !== true && Array.isArray(row.platforms) && row.platforms.includes("Web"),
  );
  const serviceIds = roster.filter((row) => row?.service === true).map((row) => row.id).sort();
  const previewIds = webRoster.filter((row) => row.preview === true).map((row) => row.id).sort();
  const previewDeclared = roster.some((row) => row && Object.hasOwn(row, "preview"));
  const nativeOnly = roster.filter((row) =>
    row && row.service !== true && (!Array.isArray(row.platforms) || !row.platforms.includes("Web")),
  );
  const source = ids(webRoster, "web roster");
  const bundle = ids(bundled, "bundled catalog");
  const release = ids(deployed, "deployed catalog");
  const duplicateIds = {
    source: allSource.duplicates,
    bundled: bundle.duplicates,
    deployed: release.duplicates,
  };
  const clean = Object.values(duplicateIds).every((values) => values.length === 0);
  const aliasCollisions = {
    source: findAliasCollisions(roster),
    bundled: findAliasCollisions(bundled),
    deployed: findAliasCollisions(deployed),
  };
  const hasAliasCollisions = Object.values(aliasCollisions).some((values) => values.length > 0);
  return {
    candidateSha,
    deployedSha,
    staleRelease: candidateSha !== deployedSha,
    sourceTotalCount: roster.length,
    sourceWebCount: source.values.length,
    bundledWebCount: bundle.values.length,
    deployedWebCount: release.values.length,
    serviceIds,
    nativeOnlyIds: nativeOnly.map((row) => row.id).sort(),
    previewIds,
    previewDisclosure: previewDeclared
      ? "preview ids are explicitly flagged in the source roster"
      : "source roster has no preview field; web previews are unclassified",
    duplicateIds,
    sourceMissingFromBundle: difference(source.set, bundle.set),
    bundleExtra: difference(bundle.set, source.set),
    deployedMissingFromBundle: difference(bundle.set, release.set),
    deployedExtra: difference(release.set, bundle.set),
    idSetsClean: clean,
    aliasCollisions,
    aliasMappingsClean: !hasAliasCollisions,
  };
}

// The player catalog is a static asset. Hash the original bytes, including
// whitespace and key order, for comparison with the independent rebuild.
function sha256(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

async function fetchJson(url) {
  const request = async (headers = {}) => {
    const response = await fetch(url, {
      method: "GET",
      cache: "no-store",
      headers: { accept: "application/json", ...headers },
      signal: AbortSignal.timeout(10_000),
    });
    if (!response.ok) return { status: response.status };
    const bytes = new Uint8Array(await response.arrayBuffer());
    return { status: response.status, sha256: sha256(bytes), value: JSON.parse(new TextDecoder().decode(bytes)) };
  };
  const initial = await request();
  if (initial.value !== undefined) return { ...initial, access: "default" };
  if (initial.status !== 403 && initial.status !== 429) {
    throw new Error(`${url} returned HTTP ${initial.status}`);
  }
  const fallback = await request({ "user-agent": BROWSER_USER_AGENT });
  if (fallback.value === undefined) {
    throw new Error(`${url} returned HTTP ${initial.status}, then ${fallback.status} with browser User-Agent`);
  }
  return { ...fallback, access: "browser-user-agent-fallback", initialStatus: initial.status };
}

// Use the same read and validation rules before and after publication.
function requireVersion(response) {
  const sha = response.value?.version;
  if (typeof sha !== "string" || !/^[0-9a-f]{40}$/.test(sha)) {
    throw new TypeError("deployed /version response has no complete Git SHA");
  }
  return sha;
}

export async function readLaunchpadVersion(read = fetchJson) {
  return requireVersion(await read("https://id-launchpad.developing-today.workers.dev/version"));
}

function readArray(bytes, label) {
  const value = JSON.parse(bytes.toString("utf8"));
  if (!Array.isArray(value)) throw new TypeError(`${label} must contain a JSON array`);
  return value;
}

export async function runCensus(options, { fetchJsonImpl = fetchJson, cwd = process.cwd() } = {}) {
  const rosterPath = path.resolve(cwd, options.rosterPath);
  const bundledCatalogPath = path.resolve(cwd, options.bundledCatalogPath);
  const roster = readArray(fs.readFileSync(rosterPath), "roster");
  const bytes = fs.readFileSync(bundledCatalogPath);
  const bundledCatalogSha256 = sha256(bytes);
  const bundled = readArray(bytes, "bundled catalog");
  const [versionResponse, catalogResponse] = await Promise.all([
    fetchJsonImpl(options.versionUrl),
    fetchJsonImpl(options.catalogUrl),
  ]);
  const deployedSha = requireVersion(versionResponse);
  const report = compareReleaseCensus({
    candidateSha: options.candidateSha,
    deployedSha,
    roster,
    bundled,
    deployed: catalogResponse.value,
  });
  return {
    ...report,
    bundledCatalogSha256,
    deployedCatalogSha256: catalogResponse.sha256 ?? null,
    catalogBytesMatch: bundledCatalogSha256 === catalogResponse.sha256,
    source: { rosterPath, bundledCatalogPath },
    retrieval: {
      version: versionResponse.access,
      catalog: catalogResponse.access,
    },
  };
}

async function main(argv) {
  const parsed = parseArgs(argv);
  if (parsed.help) {
    console.log(USAGE);
    return 0;
  }
  const report = await runCensus(parsed);
  console.log(JSON.stringify(report, null, 2));
  const drift = report.staleRelease || !report.catalogBytesMatch || !report.idSetsClean ||
    report.sourceMissingFromBundle.length || report.bundleExtra.length ||
    report.deployedMissingFromBundle.length || report.deployedExtra.length ||
    !report.aliasMappingsClean;
  return parsed.failOnDrift && drift ? 3 : 0;
}

const isMain = (() => {
  try {
    return Boolean(process.argv[1]) &&
      fs.realpathSync(process.argv[1]) === fs.realpathSync(fileURLToPath(import.meta.url));
  } catch {
    return false;
  }
})();

if (isMain) {
  main(process.argv.slice(2)).then(
    (code) => process.exit(code),
    (error) => {
      const usage = error instanceof UsageError;
      console.error(`[release-census] ${usage ? error.message : error?.message ?? error}`);
      process.exit(usage ? 2 : 1);
    },
  );
}
