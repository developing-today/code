// Content-addressed License/SPDX & Repo/Commit/Source Provenance Graph (F15, F16, F17).
//
// Built strictly on top of id.graph-pack/v2 (../graph/pack.mjs) with zero wire-format changes.
// Every node is a canonical `file` descriptor addressed by BLAKE3-256:
//   - SpdxLicense (`id.spdx-license/v1`): one immutable object ID per SPDX identifier.
//   - LicenseFile (`id.license-file/v1`): exact UTF-8 bytes with fixed label and empty sources,
//     so identical bytes (e.g. LICENSE-MIT and NOTICE, or any two apps sharing LICENSE-MIT)
//     deduplicate to the exact same descriptor ID and blob hash. Filenames live on link notes.
//   - Repo (`id.repo/v1`) -> GitHubRepo (`id.github-repo/v1`) + extensible DtRepo (`id.dt-repo/v1`).
//   - GitCommit (`id.git-commit/v1`) -> GitHubRepo / Repo / optional DtRepo.
//   - SourceBundle (`id.source-bundle/v1`), SourceBuild (`id.source-build/v1`), DeployRecord (`id.deploy-record/v1`).

import { codepointOrder, descriptor, digest, pack, unpack } from "../graph/pack.mjs";
import { putChunkedPack, resolveGraphShard } from "./graph.mjs";
import { checkSpdxPolicy } from "../platforms/system-registry.mjs";

const utf8 = new TextEncoder();

export const SHA40_RE = /^[0-9a-f]{40}$/;
export const REPO_SLUG_RE = /^[A-Za-z0-9._-]+$/;
export const HOSTNAME_RE = /^[a-z0-9](?:[a-z0-9-]*[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9-]*[a-z0-9])?)+$/i;
export const DEFAULT_DT_REPO_PROVIDER = "cloudflare-r2";

export const PROVENANCE_SCHEMAS = Object.freeze({
  SPDX_LICENSE: "id.spdx-license/v1",
  LICENSE_FILE: "id.license-file/v1",
  REPO: "id.repo/v1",
  GITHUB_REPO: "id.github-repo/v1",
  DT_REPO: "id.dt-repo/v1",
  GIT_COMMIT: "id.git-commit/v1",
  SOURCE_BUNDLE: "id.source-bundle/v1",
  SOURCE_BUILD: "id.source-build/v1",
  DEPLOY_RECORD: "id.deploy-record/v1",
});

export const PROVENANCE_RELATIONS = Object.freeze({
  LICENSE_FILE: "license-file",
  SPDX_LICENSE: "spdx-license",
  GITHUB_REPO: "github-repo",
  DT_REPO: "dt-repo",
  IN_REPO: "in-repo",
  COMMIT_OF: "commit-of",
  IN_DT_REPO: "in-dt-repo",
  SOURCE_REPO: "source-repo",
  SOURCE_COMMIT: "source-commit",
  DEPLOYED_COMMIT: "deployed-commit",
  DEPLOYED_ARTIFACT: "deployed-artifact",
  COMPILED_FROM: "compiled-from",
  BUILT_BY: "built-by",
  BUILT_FROM: "built-from",
  CONTAINS_FILE: "contains-file",
});

function requireNonEmptyString(value, name) {
  if (typeof value !== "string" || !value.trim()) {
    throw new TypeError(`${name} must be a non-empty string`);
  }
  return value.trim();
}

function requireValidHostname(value, name) {
  const host = requireNonEmptyString(value, name).toLowerCase();
  if (!HOSTNAME_RE.test(host)) {
    throw new TypeError(`${name} must be a valid hostname, got: ${value}`);
  }
  return host;
}

function isSafeRelativePath(p) {
  if (typeof p !== "string" || !p || p.length > 240) return false;
  if (p.startsWith("/") || p.endsWith("/") || p.includes("\\") || /[\x00-\x1f\x7f]/.test(p)) {
    return false;
  }
  const parts = p.split("/");
  for (const part of parts) {
    if (!part || part === "." || part === "..") return false;
  }
  return true;
}

function toBytes(input, name = "bytes") {
  if (input instanceof Uint8Array) return input;
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  if (ArrayBuffer.isView(input)) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  if (typeof input === "string") return utf8.encode(input);
  throw new TypeError(`${name} must be a Uint8Array, ArrayBuffer, or string`);
}

function canonicalizeValue(value) {
  if (value === null || typeof value !== "object") return value;
  if (Array.isArray(value)) return value.map(canonicalizeValue);
  const out = {};
  const keys = Object.keys(value).sort(codepointOrder);
  for (const key of keys) {
    if (value[key] === undefined) continue;
    out[key] = canonicalizeValue(value[key]);
  }
  return out;
}

export function canonicalJsonBytes(value) {
  return utf8.encode(JSON.stringify(canonicalizeValue(value)));
}

function makeFileNode(bytes, { format, label, sources = [], schema = label, record = null }) {
  const raw = toBytes(bytes, label);
  const sortedSources = [...new Set(sources)].sort(codepointOrder);
  const hash = digest(raw);
  const obj = {
    format,
    hash,
    kind: "file",
    label,
    size: raw.length,
    sources: sortedSources,
  };
  const id = descriptor(obj);
  return { id, descriptor: obj, hash, bytes: raw, schema, record };
}

function makeRecordNode(schema, payload) {
  const record = canonicalizeValue({ ...payload, schema });
  const bytes = canonicalJsonBytes(record);
  return makeFileNode(bytes, { format: "record", label: schema, sources: [], schema, record });
}

function isValidRepoSlug(value) {
  return typeof value === "string" && REPO_SLUG_RE.test(value) && value !== "." && value !== "..";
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

function parseRepoIdentity({ fullName, org, name, repo } = {}) {
  let resolvedOrg = typeof org === "string" ? org.trim() : "";
  let resolvedName = typeof name === "string" ? name.trim() : typeof repo === "string" ? repo.trim() : "";
  if (typeof fullName === "string" && fullName.trim()) {
    const parts = fullName.trim().split("/");
    if (parts.length !== 2 || !parts[0] || !parts[1]) {
      throw new TypeError(`Invalid repo fullName: ${fullName}`);
    }
    if (!resolvedOrg) resolvedOrg = parts[0];
    if (!resolvedName) resolvedName = parts[1];
    if (resolvedOrg !== parts[0] || resolvedName !== parts[1]) {
      throw new TypeError(`Conflicting repo fullName (${fullName}) and org/name (${resolvedOrg}/${resolvedName})`);
    }
  }
  if (!isValidRepoSlug(resolvedOrg) || !isValidRepoSlug(resolvedName)) {
    throw new TypeError(`Invalid repo org/name: ${resolvedOrg}/${resolvedName}`);
  }
  return {
    org: resolvedOrg,
    name: resolvedName,
    fullName: `${resolvedOrg}/${resolvedName}`,
  };
}

function assertSubRepoIdentityMatches(baseRecord, subRepo, label) {
  if (!subRepo || typeof subRepo !== "object") return;
  if (subRepo.fullName !== undefined && subRepo.fullName !== null) {
    const subFullName = parseRepoIdentity({ fullName: subRepo.fullName }).fullName;
    if (subFullName.toLowerCase() !== baseRecord.fullName.toLowerCase()) {
      throw new TypeError(
        `Conflicting ${label}.fullName ("${subFullName}") and repo ("${baseRecord.fullName}")`,
      );
    }
  }
  if (subRepo.org !== undefined && subRepo.org !== null) {
    const subOrg = requireNonEmptyString(subRepo.org, `${label}.org`);
    if (subOrg.toLowerCase() !== baseRecord.org.toLowerCase()) {
      throw new TypeError(
        `Conflicting ${label}.org ("${subOrg}") and repo.org ("${baseRecord.org}")`,
      );
    }
  }
  if (subRepo.repo !== undefined && subRepo.repo !== null) {
    const subName = requireNonEmptyString(subRepo.repo, `${label}.repo`);
    if (subName.toLowerCase() !== baseRecord.name.toLowerCase()) {
      throw new TypeError(
        `Conflicting ${label}.repo ("${subName}") and repo.name ("${baseRecord.name}")`,
      );
    }
  }
  if (subRepo.name !== undefined && subRepo.name !== null) {
    const subName = requireNonEmptyString(subRepo.name, `${label}.name`);
    if (subName.toLowerCase() !== baseRecord.name.toLowerCase()) {
      throw new TypeError(
        `Conflicting ${label}.name ("${subName}") and repo.name ("${baseRecord.name}")`,
      );
    }
  }
}

function parseHttpsUrl(rawUrl, name) {
  const trimmed = requireNonEmptyString(rawUrl, name);
  if (hasDotPathSegment(trimmed)) {
    throw new TypeError(`${name} must not contain dot-segment path traversal: ${rawUrl}`);
  }
  let parsed;
  try {
    parsed = new URL(trimmed);
  } catch {
    throw new TypeError(`Invalid URL for ${name}: ${rawUrl}`);
  }
  if (parsed.protocol !== "https:" || !parsed.hostname || parsed.username || parsed.password) {
    throw new TypeError(`${name} must be a clean https:// URL without credentials: ${rawUrl}`);
  }
  if (parsed.port) {
    throw new TypeError(`${name} must not specify a non-default port: ${rawUrl}`);
  }
  return parsed;
}

/**
 * Validate an SPDX expression via commercial-safe policy and return sorted unique leaf SPDX IDs.
 * @param {string} expression
 * @returns {string[]}
 */
export function parseSpdxTokens(expression) {
  const check = checkSpdxPolicy(expression);
  if (!check.ok) {
    throw new TypeError(`SPDX policy rejected "${expression}": ${check.reason}`);
  }
  const tokens = expression.match(/\(|\)|[^\s()]+/g) || [];
  const leaves = new Set();
  for (const tok of tokens) {
    if (tok === "(" || tok === ")" || tok === "AND" || tok === "OR") continue;
    leaves.add(tok);
  }
  return [...leaves].sort(codepointOrder);
}

/**
 * Build a canonical `id.spdx-license/v1` record node (deterministic BLAKE3 ID per SPDX ID).
 * @param {string} spdxId
 */
export function spdxLicenseNode(spdxId) {
  const idStr = requireNonEmptyString(spdxId, "spdxId");
  const tokens = parseSpdxTokens(idStr);
  if (tokens.length !== 1 || tokens[0] !== idStr) {
    throw new TypeError(`spdxLicenseNode expects a single canonical SPDX identifier, got: ${spdxId}`);
  }
  return makeRecordNode(PROVENANCE_SCHEMAS.SPDX_LICENSE, { spdxId: idStr });
}

/**
 * Build a canonical `id.license-file/v1` text node addressed strictly by exact file bytes.
 * Identical bytes (e.g. LICENSE-MIT and NOTICE) always produce the exact same descriptor ID and hash.
 * Filenames belong on edge notes, never in this descriptor's label or sources.
 * @param {Uint8Array | ArrayBuffer | string} rawBytes
 */
export function licenseFileNode(rawBytes) {
  const bytes = toBytes(rawBytes, "licenseFile bytes");
  if (bytes.length === 0 || new TextDecoder().decode(bytes).trim().length === 0) {
    throw new TypeError("licenseFileNode requires non-empty license bytes");
  }
  return makeFileNode(bytes, {
    format: "text",
    label: PROVENANCE_SCHEMAS.LICENSE_FILE,
    sources: [],
    schema: PROVENANCE_SCHEMAS.LICENSE_FILE,
  });
}

/**
 * Build a canonical `id.repo/v1` node (`<org>/<name>`).
 * @param {{ fullName?: string, org?: string, name?: string, repo?: string }} opts
 */
export function repoNode(opts) {
  const { fullName, org, name } = parseRepoIdentity(opts);
  return makeRecordNode(PROVENANCE_SCHEMAS.REPO, { fullName, org, name });
}

/**
 * Build a canonical `id.github-repo/v1` node.
 * @param {{ org?: string, repo?: string, name?: string, fullName?: string, url?: string, host?: string }} opts
 */
export function githubRepoNode(opts) {
  const { org, name: repo } = parseRepoIdentity(opts);
  const host = opts?.host ? requireValidHostname(opts.host, "githubRepo.host") : "github.com";
  let url;
  if (opts?.url) {
    const parsed = parseHttpsUrl(opts.url, "githubRepo.url");
    if (parsed.hostname.toLowerCase() !== host) {
      throw new TypeError(`githubRepo.url hostname "${parsed.hostname}" must match host "${host}"`);
    }
    if (parsed.search || parsed.hash) {
      throw new TypeError(`githubRepo.url must not include query or fragment: ${opts.url}`);
    }
    const normPath = parsed.pathname.replace(/\/+$/, "").replace(/\.git$/i, "");
    if (normPath.toLowerCase() !== `/${org}/${repo}`.toLowerCase()) {
      throw new TypeError(`githubRepo.url path "${parsed.pathname}" must match /${org}/${repo}`);
    }
    url = parsed.toString().replace(/\/+$/, "");
  } else {
    url = `https://${host}/${org}/${repo}`;
  }
  return makeRecordNode(PROVENANCE_SCHEMAS.GITHUB_REPO, { host, org, repo, url });
}

/**
 * Build a canonical `id.dt-repo/v1` node (Cloudflare R2 git rehost, e.g. https://git.security.cab/<org>/<repo>.git).
 * @param {{ org?: string, repo?: string, name?: string, fullName?: string, url: string, host?: string, provider?: string }} opts
 */
export function dtRepoNode(opts) {
  const parsed = parseHttpsUrl(opts?.url, "dtRepo.url");
  if (parsed.search || parsed.hash) {
    throw new TypeError(`dtRepo.url must not include query or fragment: ${opts?.url}`);
  }
  const normalizedUrl = parsed.toString().replace(/\/+$/, "");
  const host = opts?.host
    ? requireValidHostname(opts.host, "dtRepo.host")
    : requireValidHostname(parsed.hostname, "dtRepo.url hostname");
  if (parsed.hostname.toLowerCase() !== host) {
    throw new TypeError(`dtRepo.url hostname "${parsed.hostname}" must match host "${host}"`);
  }
  const provider = opts?.provider
    ? requireNonEmptyString(opts.provider, "dtRepo.provider")
    : DEFAULT_DT_REPO_PROVIDER;

  let org = opts?.org;
  let repo = opts?.repo ?? opts?.name;
  if ((!org || !repo) && opts?.fullName) {
    const id = parseRepoIdentity({ fullName: opts.fullName });
    org = org || id.org;
    repo = repo || id.name;
  }
  if (!org || !repo) {
    const segments = parsed.pathname.split("/").filter(Boolean);
    if (segments.length >= 2) {
      org = org || segments[0];
      repo = repo || segments[1].replace(/\.git$/i, "");
    }
  }
  const identity = parseRepoIdentity({ fullName: opts?.fullName, org, name: repo });
  const normPath = parsed.pathname.replace(/\/+$/, "").replace(/\.git$/i, "");
  if (normPath.toLowerCase() !== `/${identity.org}/${identity.name}`.toLowerCase()) {
    throw new TypeError(`dtRepo.url path "${parsed.pathname}" must match /${identity.org}/${identity.name}`);
  }
  return makeRecordNode(PROVENANCE_SCHEMAS.DT_REPO, {
    host,
    org: identity.org,
    provider,
    repo: identity.name,
    url: normalizedUrl,
  });
}

/**
 * Build a canonical `id.git-commit/v1` node (strictly requires a 40-char lowercase hex SHA).
 * @param {{ sha: string, repoFullName: string, url?: string, host?: string, allowedHosts?: string[] }} opts
 */
export function gitCommitNode({ sha, repoFullName, url, host = null, allowedHosts = null } = {}) {
  const cleanSha = typeof sha === "string" ? sha.trim() : "";
  if (!SHA40_RE.test(cleanSha)) {
    throw new TypeError(`gitCommitNode requires a 40-char lowercase hex SHA, got: ${sha}`);
  }
  const { org, name: repo, fullName } = parseRepoIdentity({ fullName: repoFullName });
  const permittedHosts = new Set();
  if (host) {
    permittedHosts.add(requireValidHostname(host, "gitCommit.host"));
  }
  if (Array.isArray(allowedHosts)) {
    for (const h of allowedHosts) {
      if (h) permittedHosts.add(requireValidHostname(h, "gitCommit.allowedHosts[]"));
    }
  }
  if (permittedHosts.size === 0) {
    permittedHosts.add("github.com");
  }
  let commitUrl;
  if (url) {
    const parsed = parseHttpsUrl(url, "gitCommit.url");
    if (parsed.search || parsed.hash) {
      throw new TypeError(`gitCommit.url must not include query or fragment: ${url}`);
    }
    const urlHost = parsed.hostname.toLowerCase();
    if (!permittedHosts.has(urlHost)) {
      throw new TypeError(
        `gitCommit.url hostname "${parsed.hostname}" is not in allowed hosts (${[...permittedHosts].join(", ")})`,
      );
    }
    const segments = parsed.pathname.split("/").filter(Boolean);
    const repoSeg = segments[1] ? segments[1].replace(/\.git$/i, "") : "";
    if (
      segments.length < 3 ||
      segments[0].toLowerCase() !== org.toLowerCase() ||
      repoSeg.toLowerCase() !== repo.toLowerCase()
    ) {
      throw new TypeError(`gitCommit.url path "${parsed.pathname}" must start with /${org}/${repo}/`);
    }
    if (!segments.slice(2).includes(cleanSha)) {
      throw new TypeError(`gitCommit.url path must contain commit SHA ${cleanSha} as a path segment: ${parsed.toString()}`);
    }
    commitUrl = parsed.toString();
  } else {
    const defaultHost = host ? requireValidHostname(host, "gitCommit.host") : "github.com";
    commitUrl = `https://${defaultHost}/${fullName}/commit/${cleanSha}`;
  }
  return makeRecordNode(PROVENANCE_SCHEMAS.GIT_COMMIT, {
    repoFullName: fullName,
    sha: cleanSha,
    url: commitUrl,
  });
}

/**
 * Build a canonical `id.source-bundle/v1` node describing uploaded source files.
 * @param {{ targetKind: string, systemId?: string | null, entry?: string | null, files: Array<{ path: string, hash?: string, size?: number, bytes?: Uint8Array | string }> }} opts
 */
export function sourceBundleNode({ targetKind, systemId = null, entry = null, files = [] } = {}) {
  const kind = requireNonEmptyString(targetKind, "sourceBundle.targetKind");
  if (!Array.isArray(files) || files.length === 0) {
    throw new TypeError("sourceBundleNode requires a non-empty files array");
  }
  const manifest = files
    .map((f) => {
      const filePath = requireNonEmptyString(f?.path, "sourceBundle.files[].path");
      if (!isSafeRelativePath(filePath)) {
        throw new TypeError(`sourceBundle.files[].path must be a safe relative path, got: ${filePath}`);
      }
      if (f.hash && Number.isSafeInteger(f.size)) {
        return { hash: f.hash, path: filePath, size: f.size };
      }
      const raw = toBytes(f?.bytes ?? f?.content ?? "", `sourceBundle.files[${filePath}]`);
      return { hash: digest(raw), path: filePath, size: raw.length };
    })
    .sort((a, b) => codepointOrder(a.path, b.path));

  const payload = {
    files: manifest,
    targetKind: kind,
  };
  if (entry) {
    const entryPath = requireNonEmptyString(entry, "sourceBundle.entry");
    if (!isSafeRelativePath(entryPath)) {
      throw new TypeError(`sourceBundle.entry must be a safe relative path, got: ${entryPath}`);
    }
    payload.entry = entryPath;
  }
  if (systemId) payload.systemId = requireNonEmptyString(systemId, "sourceBundle.systemId");
  return makeRecordNode(PROVENANCE_SCHEMAS.SOURCE_BUNDLE, payload);
}

/**
 * Build a canonical `id.source-build/v1` node describing compilation/build evidence.
 * @param {{ sourceId: string, artifactHash: string, targetKind: string, systemId?: string | null, compiler: string, mode: string, verified?: boolean }} opts
 */
export function sourceBuildNode({
  sourceId,
  artifactHash,
  targetKind,
  systemId = null,
  compiler,
  mode,
  verified = true,
} = {}) {
  const payload = {
    artifactHash: requireNonEmptyString(artifactHash, "sourceBuild.artifactHash"),
    compiler: requireNonEmptyString(compiler, "sourceBuild.compiler"),
    mode: requireNonEmptyString(mode, "sourceBuild.mode"),
    sourceId: requireNonEmptyString(sourceId, "sourceBuild.sourceId"),
    targetKind: requireNonEmptyString(targetKind, "sourceBuild.targetKind"),
    verified: Boolean(verified),
  };
  if (systemId) payload.systemId = requireNonEmptyString(systemId, "sourceBuild.systemId");
  return makeRecordNode(PROVENANCE_SCHEMAS.SOURCE_BUILD, payload);
}

/**
 * Build a canonical `id.deploy-record/v1` node linking a Worker release to a GitCommit.
 * @param {{ worker: string, commitSha: string, deployedAt?: string }} opts
 */
export function deployRecordNode({ worker, commitSha, deployedAt } = {}) {
  const cleanWorker = requireNonEmptyString(worker, "deployRecord.worker");
  const cleanSha = typeof commitSha === "string" ? commitSha.trim() : "";
  if (!SHA40_RE.test(cleanSha)) {
    throw new TypeError(`deployRecordNode requires a 40-char lowercase hex commitSha, got: ${commitSha}`);
  }
  const payload = {
    commitSha: cleanSha,
    worker: cleanWorker,
  };
  if (deployedAt) payload.deployedAt = requireNonEmptyString(deployedAt, "deployRecord.deployedAt");
  return makeRecordNode(PROVENANCE_SCHEMAS.DEPLOY_RECORD, payload);
}

/**
 * Stateful provenance graph builder backed strictly by id.graph-pack/v2 descriptors.
 */
export function createProvenanceBuilder() {
  const objects = new Map();
  const blobs = new Map();

  function addNode(node) {
    objects.set(node.id, node.descriptor);
    blobs.set(node.hash, node.bytes);
    if (node.schema) {
      addProperty(node.id, "schema", node.schema);
    }
    return node.id;
  }

  function addFile(bytes, { format = "bytes", label, sources = [], schema = null } = {}) {
    const node = makeFileNode(bytes, { format, label, sources, schema });
    return addNode(node);
  }

  function addRecord(schema, data) {
    const node = makeRecordNode(schema, data);
    return addNode(node);
  }

  function addProperty(subject, key, value) {
    const prop = { key, kind: "property", subject, value };
    const id = descriptor(prop);
    objects.set(id, prop);
    return id;
  }

  function addLink(from, relation, to, note = "") {
    const link = { from, kind: "link", note: note ?? "", relation, to };
    const id = descriptor(link);
    objects.set(id, link);
    return id;
  }

  function addSpdxLicense(spdxId) {
    const node = spdxLicenseNode(spdxId);
    addNode(node);
    addProperty(node.id, "spdxId", node.record.spdxId);
    return node.id;
  }

  function addLicenseFile({ bytes, text, rawBytes, filename = "", spdxIds = [], spdxExpression = null } = {}) {
    const content = bytes ?? rawBytes ?? text;
    const node = licenseFileNode(content);
    addNode(node);

    const resolvedSpdx = new Set();
    if (spdxExpression !== null && spdxExpression !== undefined) {
      for (const tok of parseSpdxTokens(spdxExpression)) resolvedSpdx.add(tok);
    }
    for (const s of spdxIds) {
      for (const tok of parseSpdxTokens(s)) resolvedSpdx.add(tok);
    }

    const spdxLicenseIds = {};
    for (const tok of [...resolvedSpdx].sort(codepointOrder)) {
      const spdxId = addSpdxLicense(tok);
      spdxLicenseIds[tok] = spdxId;
      addLink(node.id, PROVENANCE_RELATIONS.SPDX_LICENSE, spdxId, "");
    }
    return { id: node.id, hash: node.hash, filename, spdxLicenseIds };
  }

  function addRepo({ fullName, org, name, repo, githubUrl, githubHost, githubRepo, dtRepoUrl, dtRepo } = {}) {
    const rNode = repoNode({ fullName, org, name: name ?? repo });
    addNode(rNode);
    addProperty(rNode.id, "fullName", rNode.record.fullName);

    if (githubRepo && typeof githubRepo === "object") {
      assertSubRepoIdentityMatches(rNode.record, githubRepo, "githubRepo");
    }

    const ghNode = githubRepoNode({
      org: rNode.record.org,
      repo: rNode.record.name,
      url: githubUrl ?? githubRepo?.url,
      host: githubHost ?? githubRepo?.host,
    });
    addNode(ghNode);
    addProperty(ghNode.id, "url", ghNode.record.url);
    addLink(rNode.id, PROVENANCE_RELATIONS.GITHUB_REPO, ghNode.id, "");

    if (dtRepo && typeof dtRepo === "object") {
      assertSubRepoIdentityMatches(rNode.record, dtRepo, "dtRepo");
    }

    let dtRepoId = null;
    let dtHost = null;
    const dtUrl = dtRepo?.url ?? dtRepoUrl;
    if (dtUrl) {
      const dNode = dtRepoNode({
        org: rNode.record.org,
        repo: rNode.record.name,
        url: dtUrl,
        host: dtRepo?.host,
        provider: dtRepo?.provider,
      });
      addNode(dNode);
      addProperty(dNode.id, "url", dNode.record.url);
      addLink(rNode.id, PROVENANCE_RELATIONS.DT_REPO, dNode.id, "");
      dtRepoId = dNode.id;
      dtHost = dNode.record.host;
    }

    return {
      repoId: rNode.id,
      githubRepoId: ghNode.id,
      dtRepoId,
      fullName: rNode.record.fullName,
      githubHost: ghNode.record.host,
      dtHost,
    };
  }

  function addGitCommit({ sha, repo, repoFullName, url } = {}) {
    const repoInput = typeof repo === "string"
      ? { fullName: repo }
      : repo && typeof repo === "object"
        ? repo
        : { fullName: repoFullName };
    const { repoId, githubRepoId, dtRepoId, fullName, githubHost: resolvedGhHost, dtHost } = addRepo(repoInput);
    if (repo && repoFullName !== undefined && repoFullName !== null) {
      const explicitFullName = parseRepoIdentity({ fullName: repoFullName }).fullName;
      if (explicitFullName.toLowerCase() !== fullName.toLowerCase()) {
        throw new TypeError(
          `Conflicting commit repoFullName ("${explicitFullName}") and repo ("${fullName}")`,
        );
      }
    }
    const allowedHosts = [resolvedGhHost, dtHost].filter(Boolean);
    const cNode = gitCommitNode({ sha, repoFullName: fullName, url, allowedHosts });
    addNode(cNode);
    addProperty(cNode.id, "sha", cNode.record.sha);
    addLink(cNode.id, PROVENANCE_RELATIONS.IN_REPO, githubRepoId, "");
    addLink(cNode.id, PROVENANCE_RELATIONS.COMMIT_OF, repoId, "");
    if (dtRepoId) {
      addLink(cNode.id, PROVENANCE_RELATIONS.IN_DT_REPO, dtRepoId, "");
    }
    return { commitId: cNode.id, repoId, githubRepoId, dtRepoId };
  }

  function addSourceBundle(opts) {
    const bundleNode = sourceBundleNode(opts);
    addNode(bundleNode);
    if (Array.isArray(opts?.files)) {
      for (const f of opts.files) {
        if (f?.bytes !== undefined || f?.content !== undefined) {
          const fileBytes = toBytes(f.bytes ?? f.content, f.path);
          const format = f.format ?? (typeof (f.bytes ?? f.content) === "string" ? "text" : "bytes");
          const fileId = addFile(fileBytes, { format, label: f.path, sources: [] });
          addLink(bundleNode.id, PROVENANCE_RELATIONS.CONTAINS_FILE, fileId, f.path);
        }
      }
    }
    return bundleNode.id;
  }

  function addSourceBuild(opts) {
    const bNode = sourceBuildNode(opts);
    addNode(bNode);
    if (opts?.sourceId && objects.has(opts.sourceId)) {
      addLink(bNode.id, PROVENANCE_RELATIONS.BUILT_FROM, opts.sourceId, "");
    }
    return bNode.id;
  }

  function addDeployRecord({ worker, commitSha, deployedAt, commitId } = {}) {
    const dNode = deployRecordNode({ worker, commitSha, deployedAt });
    addNode(dNode);
    if (commitId) {
      addLink(dNode.id, PROVENANCE_RELATIONS.DEPLOYED_COMMIT, commitId, "");
    }
    return dNode.id;
  }

  function build() {
    const packBytes = pack({ objects, blobs }, true);
    return { objects, blobs, packBytes };
  }

  return {
    objects,
    blobs,
    addNode,
    addFile,
    addRecord,
    addProperty,
    addLink,
    addSpdxLicense,
    addLicenseFile,
    addRepo,
    addGitCommit,
    addSourceBundle,
    addSourceBuild,
    addDeployRecord,
    build,
  };
}

/**
 * High-level provenance graph pack builder covering licenses (F15), repos/commits/deploys (F16),
 * and source compilation artifacts (F17).
 *
 * Returns `{ packBytes, objects, blobs, ids }`.
 */
export function buildProvenanceGraph({
  artifact = null,
  subject = null,
  sourceBundle = null,
  sourceBuild = null,
  spdxExpression = null,
  spdxIds = [],
  licenseFiles = [],
  previousLicenseFiles = [],
  repo = null,
  githubRepo = null,
  dtRepo = null,
  commit = null,
  deploy = null,
} = {}) {
  const b = createProvenanceBuilder();

  // 1. Artifact / Subject node
  let artifactId = null;
  let artifactHash = null;
  if (artifact) {
    if (artifact.bytes !== undefined || artifact.content !== undefined) {
      const raw = toBytes(artifact.bytes ?? artifact.content, "artifact.bytes");
      artifactHash = digest(raw);
      artifactId = b.addFile(raw, {
        format: artifact.format ?? "bytes",
        label: artifact.label ?? "id.artifact/v1",
        sources: artifact.sources ?? [],
        schema: artifact.schema ?? null,
      });
    } else if (artifact.schema && artifact.record) {
      const node = makeRecordNode(artifact.schema, artifact.record);
      artifactId = b.addNode(node);
      artifactHash = node.hash;
    }
  }

  let subjectId = artifactId;
  if (!subjectId && subject) {
    if (subject.bytes !== undefined || subject.content !== undefined) {
      subjectId = b.addFile(subject.bytes ?? subject.content, {
        format: subject.format ?? "record",
        label: subject.label ?? "id.subject/v1",
        sources: subject.sources ?? [],
        schema: subject.schema ?? null,
      });
    } else if (subject.schema) {
      subjectId = b.addRecord(subject.schema, subject.record ?? subject.data ?? {});
    } else if (subject.id && subject.title) {
      subjectId = b.addRecord("id.subject/v1", subject);
    }
  }

  // 2. SourceBundle & SourceBuild
  let sourceId = null;
  if (sourceBundle) {
    sourceId = b.addSourceBundle(sourceBundle);
    if (artifactId) {
      b.addLink(artifactId, PROVENANCE_RELATIONS.COMPILED_FROM, sourceId, "");
    }
  }

  let buildId = null;
  if (sourceBuild) {
    buildId = b.addSourceBuild({
      ...sourceBuild,
      sourceId: sourceBuild.sourceId ?? sourceId,
      artifactHash: sourceBuild.artifactHash ?? artifactHash,
    });
    if (artifactId) {
      b.addLink(artifactId, PROVENANCE_RELATIONS.BUILT_BY, buildId, "");
    }
  }

  // 3. SPDX Licenses & Content-Addressed LicenseFiles
  const spdxMap = {};
  const allSpdxTokens = new Set();
  if (spdxExpression !== null && spdxExpression !== undefined) {
    for (const tok of parseSpdxTokens(spdxExpression)) allSpdxTokens.add(tok);
  }
  for (const s of spdxIds ?? []) {
    for (const tok of parseSpdxTokens(s)) allSpdxTokens.add(tok);
  }
  for (const tok of [...allSpdxTokens].sort(codepointOrder)) {
    const id = b.addSpdxLicense(tok);
    spdxMap[tok] = id;
    if (subjectId) {
      b.addLink(subjectId, PROVENANCE_RELATIONS.SPDX_LICENSE, id, "");
    }
  }

  const licenseFileIds = [];
  for (const lf of licenseFiles ?? []) {
    const lfSpdx = lf.spdxIds ?? (lf.spdxId ? [lf.spdxId] : []);
    const res = b.addLicenseFile({
      bytes: lf.bytes ?? lf.rawBytes ?? lf.text,
      filename: lf.filename ?? lf.path ?? "",
      spdxIds: lfSpdx,
      spdxExpression: lf.spdxExpression ?? null,
    });
    for (const [tok, oid] of Object.entries(res.spdxLicenseIds)) {
      spdxMap[tok] = oid;
    }
    if (subjectId) {
      b.addLink(subjectId, PROVENANCE_RELATIONS.LICENSE_FILE, res.id, lf.filename ?? lf.path ?? "");
    }
    licenseFileIds.push({
      filename: lf.filename ?? lf.path ?? "",
      id: res.id,
      hash: res.hash,
      spdxIds: Object.keys(res.spdxLicenseIds).sort(codepointOrder),
    });
  }

  // Preserve historical LicenseFile --[spdx-license]--> SpdxLicense links across license text updates
  // without linking the new subject/release to the superseded license text.
  const previousLicenseFileIds = [];
  for (const lf of previousLicenseFiles ?? []) {
    const lfSpdx = lf.spdxIds ?? (lf.spdxId ? [lf.spdxId] : []);
    const res = b.addLicenseFile({
      bytes: lf.bytes ?? lf.rawBytes ?? lf.text,
      filename: lf.filename ?? lf.path ?? "",
      spdxIds: lfSpdx,
      spdxExpression: lf.spdxExpression ?? null,
    });
    for (const [tok, oid] of Object.entries(res.spdxLicenseIds)) {
      spdxMap[tok] = oid;
    }
    previousLicenseFileIds.push({
      filename: lf.filename ?? lf.path ?? "",
      id: res.id,
      hash: res.hash,
      spdxIds: Object.keys(res.spdxLicenseIds).sort(codepointOrder),
    });
  }

  // 4. Repo -> GitHubRepo + optional DtRepo <- GitCommit
  let repoId = null;
  let githubRepoId = null;
  let dtRepoId = null;
  let resolvedFullName = null;
  const commitAllowedHosts = [];

  const hasRepoInfo = Boolean(repo || githubRepo || dtRepo || commit?.repo || commit?.repoFullName);
  if (hasRepoInfo) {
    const baseRepo = typeof repo === "string"
      ? { fullName: repo }
      : repo && typeof repo === "object"
        ? repo
        : typeof commit?.repo === "string"
          ? { fullName: commit.repo }
          : commit?.repo && typeof commit.repo === "object"
            ? commit.repo
            : {
                fullName: commit?.repoFullName ?? githubRepo?.fullName ?? dtRepo?.fullName,
                org: githubRepo?.org ?? dtRepo?.org,
                name: githubRepo?.repo ?? githubRepo?.name ?? dtRepo?.repo ?? dtRepo?.name,
              };

    const repoRes = b.addRepo({
      ...baseRepo,
      githubRepo,
      githubUrl: githubRepo?.url ?? baseRepo.githubUrl,
      githubHost: githubRepo?.host ?? baseRepo.githubHost,
      dtRepo: dtRepo ?? baseRepo.dtRepo,
      dtRepoUrl: dtRepo?.url ?? baseRepo.dtRepoUrl,
    });
    repoId = repoRes.repoId;
    githubRepoId = repoRes.githubRepoId;
    dtRepoId = repoRes.dtRepoId;
    resolvedFullName = repoRes.fullName;
    if (repoRes.githubHost) commitAllowedHosts.push(repoRes.githubHost);
    if (repoRes.dtHost) commitAllowedHosts.push(repoRes.dtHost);

    if (subjectId) {
      b.addLink(subjectId, PROVENANCE_RELATIONS.SOURCE_REPO, repoId, "");
    }
  }

  let commitId = null;
  if (commit) {
    const sha = typeof commit === "string" ? commit : commit.sha;
    let commitRepoFullName = resolvedFullName;
    if (typeof commit === "object" && commit.repo) {
      const commitRepoObj = typeof commit.repo === "string" ? { fullName: commit.repo } : commit.repo;
      const explicitCommitRepo = parseRepoIdentity(commitRepoObj).fullName;
      if (resolvedFullName && explicitCommitRepo.toLowerCase() !== resolvedFullName.toLowerCase()) {
        throw new TypeError(
          `Conflicting commit.repo ("${explicitCommitRepo}") and repo ("${resolvedFullName}")`,
        );
      }
      commitRepoFullName = resolvedFullName ?? explicitCommitRepo;
    }
    if (typeof commit === "object" && commit.repoFullName !== undefined && commit.repoFullName !== null) {
      const explicitCommitFullName = parseRepoIdentity({ fullName: commit.repoFullName }).fullName;
      if (resolvedFullName && explicitCommitFullName.toLowerCase() !== resolvedFullName.toLowerCase()) {
        throw new TypeError(
          `Conflicting commit.repoFullName ("${explicitCommitFullName}") and repo ("${resolvedFullName}")`,
        );
      }
      commitRepoFullName = resolvedFullName ?? explicitCommitFullName;
    }
    const cNode = gitCommitNode({
      sha,
      repoFullName: commitRepoFullName,
      url: typeof commit === "object" ? commit.url : undefined,
      allowedHosts: commitAllowedHosts.length > 0 ? commitAllowedHosts : null,
    });
    commitId = b.addNode(cNode);
    b.addProperty(commitId, "sha", cNode.record.sha);
    if (githubRepoId) b.addLink(commitId, PROVENANCE_RELATIONS.IN_REPO, githubRepoId, "");
    if (repoId) b.addLink(commitId, PROVENANCE_RELATIONS.COMMIT_OF, repoId, "");
    if (dtRepoId) b.addLink(commitId, PROVENANCE_RELATIONS.IN_DT_REPO, dtRepoId, "");
    if (subjectId) b.addLink(subjectId, PROVENANCE_RELATIONS.SOURCE_COMMIT, commitId, "");
  }

  // 5. DeployRecord
  let deployId = null;
  if (deploy) {
    const commitSha = deploy.commitSha ?? (typeof commit === "string" ? commit : commit?.sha);
    deployId = b.addDeployRecord({
      worker: deploy.worker,
      commitSha,
      deployedAt: deploy.deployedAt,
      commitId,
    });
    if (artifactId) {
      b.addLink(deployId, PROVENANCE_RELATIONS.DEPLOYED_ARTIFACT, artifactId, "");
    }
  }

  const { objects, blobs, packBytes } = b.build();
  return {
    packBytes,
    objects,
    blobs,
    ids: {
      artifactId,
      subjectId,
      sourceId,
      buildId,
      licenseFileIds,
      previousLicenseFileIds,
      spdxIds: spdxMap,
      repoId,
      githubRepoId,
      dtRepoId,
      commitId,
      deployId,
    },
  };
}

/**
 * Convenience builder for license-only provenance graphs.
 */
export function buildLicenseGraph({ subject = null, spdxExpression = null, spdxIds = [], licenseFiles = [], previousLicenseFiles = [] } = {}) {
  return buildProvenanceGraph({ subject, spdxExpression, spdxIds, licenseFiles, previousLicenseFiles });
}

/**
 * Convenience builder for repo + commit + optional deploy provenance graphs.
 */
export function buildRepoCommitGraph({ repo, githubRepo = null, dtRepo = null, dtRepoUrl = null, commitSha, commitUrl = null, deploy = null } = {}) {
  const effectiveDtRepo = dtRepo ?? (dtRepoUrl ? { url: dtRepoUrl } : null);
  return buildProvenanceGraph({
    repo,
    githubRepo,
    dtRepo: effectiveDtRepo,
    commit: commitSha !== null && commitSha !== undefined ? { sha: commitSha, url: commitUrl ?? undefined } : null,
    deploy,
  });
}

/**
 * Convenience builder for compiled artifact provenance graphs (source + build + licenses + repo/commit).
 */
export function buildArtifactProvenanceGraph({
  artifactBytes,
  artifactLabel = "id.artifact/v1",
  artifactFormat = "bytes",
  sourceFiles = null,
  sourceEntry = null,
  targetKind = null,
  systemId = null,
  buildMeta = null,
  spdxExpression = null,
  spdxIds = [],
  licenseFiles = [],
  previousLicenseFiles = [],
  repo = null,
  dtRepoUrl = null,
  commitSha = null,
} = {}) {
  return buildProvenanceGraph({
    artifact: artifactBytes
      ? { bytes: artifactBytes, label: artifactLabel, format: artifactFormat }
      : null,
    sourceBundle: sourceFiles && sourceFiles.length
      ? { targetKind: targetKind ?? "roc", systemId, entry: sourceEntry, files: sourceFiles }
      : null,
    sourceBuild: buildMeta ?? null,
    spdxExpression,
    spdxIds,
    licenseFiles,
    previousLicenseFiles,
    repo,
    dtRepo: dtRepoUrl ? { url: dtRepoUrl } : null,
    commit: commitSha ? { sha: commitSha } : null,
  });
}

/**
 * Persist a provenance graph into D1 + R2 using `putChunkedPack`.
 *
 * Accepts either:
 *   - `ingestProvenanceGraph(db, bucket, graphResult, options?)`
 *   - `ingestProvenanceGraph(env, graphResult, options?)`
 *
 * Gracefully returns `{ persisted: false, reason: "graph-unavailable" }` when `db` or `bucket`
 * is missing/null, without throwing a 503.
 */
export async function ingestProvenanceGraph(dbOrEnv, bucketOrGraph, graphOrOptions = null, maybeOptions = {}) {
  let db = null;
  let bucket = null;
  let graphResult = null;
  let options = {};

  if (
    bucketOrGraph &&
    typeof bucketOrGraph === "object" &&
    (bucketOrGraph.objects instanceof Map || bucketOrGraph.packBytes instanceof Uint8Array)
  ) {
    // Called as ingestProvenanceGraph(env, graphResult, options?)
    const env = dbOrEnv;
    graphResult = bucketOrGraph;
    options = graphOrOptions && typeof graphOrOptions === "object" ? graphOrOptions : {};
    if (env && typeof env === "object") {
      if (env.GRAPH_SHARDS) {
        try {
          db = resolveGraphShard(env, options.room ?? "provenance", { write: true })?.db ?? env.GRAPH ?? null;
        } catch {
          db = env.GRAPH ?? null;
        }
      } else {
        db = env.GRAPH ?? null;
      }
      bucket = env.GRAPH_BLOBS ?? null;
    }
  } else {
    // Called as ingestProvenanceGraph(db, bucket, graphResult, options?)
    db = dbOrEnv ?? null;
    bucket = bucketOrGraph ?? null;
    graphResult = graphOrOptions;
    options = maybeOptions && typeof maybeOptions === "object" ? maybeOptions : {};
  }

  if (!db || !bucket) {
    return { persisted: false, reason: "graph-unavailable" };
  }

  let packState = graphResult;
  if (graphResult instanceof Uint8Array) {
    packState = unpack(graphResult);
  } else if (graphResult?.packBytes instanceof Uint8Array && !(graphResult.objects instanceof Map)) {
    packState = unpack(graphResult.packBytes);
  }

  const result = await putChunkedPack(
    db,
    bucket,
    { objects: packState.objects, blobs: packState.blobs },
    {
      actor: options.actor ?? "id:provenance",
      created: options.created ?? Date.now(),
      room: options.room ?? null,
      batchChunkSize: options.batchChunkSize,
      concurrency: options.concurrency,
      dedupeExisting: options.dedupeExisting ?? true,
      createPackRoot: options.createPackRoot ?? false,
      signal: options.signal,
    },
  );

  return { persisted: true, ...result };
}
