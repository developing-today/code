// Live Runtime Source Compilation & Provenance Graph Assembly (F17).
//
// Pure ESM module (zero Node-only imports) that runs identically in Cloudflare
// Workers, browsers, and Node.js.
//
// - Delegates cartridge source compilation / isolated-builder admission to
//   `../platforms/cartridge-compiler.mjs` (all 25 registered systems).
// - Delegates Roc source planning / isolated-builder admission to
//   `./roc-build.mjs` (strictly preserving #32439 invariants: never runs `roc`
//   in-process).
// - Emits canonical `id.graph-pack/v2` provenance graphs via
//   `./provenance-graph.mjs` linking Artifact, SourceBundle, SourceBuild,
//   content-addressed LicenseFile, SpdxLicense, Repo, GitHubRepo, DtRepo,
//   and GitCommit nodes.

import { codepointOrder, digest } from "../graph/pack.mjs";
import { sha256Hex } from "../platforms/sha256.mjs";
import { checkSpdxPolicy } from "../platforms/system-registry.mjs";
import {
  admitCartridgeIsolatedBuild,
  compileCartridgeSource,
} from "../platforms/cartridge-compiler.mjs";
import {
  admitRocBuild,
  createRocSourcePlan,
  prepareRocAppBuild,
} from "./roc-build.mjs";
import {
  SHA40_RE,
  buildProvenanceGraph,
  ingestProvenanceGraph,
  parseSpdxTokens,
} from "./provenance-graph.mjs";

const utf8Encode = new TextEncoder();

export const MAX_SOURCE_FILES = 128;
export const MAX_SOURCE_TOTAL_BYTES = 4 << 20; // 4 MiB
export const MAX_LICENSE_FILES = 16;
export const MAX_LICENSE_FILE_BYTES = 256 << 10; // 256 KiB
export const MAX_ROC_ARTIFACT_BYTES = 8 << 20; // 8 MiB
export const DEFAULT_PROOF_MAX_SKEW_MS = 60_000;
export const ROC_SOURCE_PLAN_SCHEMA = "id.roc.source-plan/v1";
export const ALLOWED_TARGET_KINDS = Object.freeze(["cartridge", "roc"]);

const MAX_PROOF_RECORD_BYTES = 1 << 20; // 1 MiB
const HEX_64_RE = /^[0-9a-f]{64}$/;
const HEX_128_RE = /^[0-9a-f]{128}$/;
const WASM_V1_HEADER = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

const GITHUB_URL_REPO_RE = /^\/([A-Za-z0-9._-]+)\/([A-Za-z0-9._-]+)(?:\/(?:tree|blob|commit)\/([0-9a-f]{40})(?:\/.*)?)?\/?$/;
const RAW_GITHUB_URL_REPO_RE = /^\/([A-Za-z0-9._-]+)\/([A-Za-z0-9._-]+)\/([0-9a-f]{40})\/.+$/;

function httpError(status, message, code = "invalid_request") {
  return Object.assign(new Error(message), { status, code });
}

function unhex(text) {
  const out = new Uint8Array(text.length / 2);
  for (let i = 0; i < out.length; i += 1) {
    out[i] = Number.parseInt(text.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

function hasWasmV1Header(bytes) {
  if (!(bytes instanceof Uint8Array) || bytes.byteLength < 8) return false;
  for (let i = 0; i < 8; i += 1) {
    if (bytes[i] !== WASM_V1_HEADER[i]) return false;
  }
  return true;
}

/**
 * Construct the deterministic canonical UTF-8 proof statement for an
 * `id.roc.source-plan/v1` isolated build proof.
 */
export function buildRocSourcePlanProofStatement(plan, artifactBytes, at, isolate = null) {
  if (
    !plan ||
    typeof plan !== "object" ||
    plan.schema !== ROC_SOURCE_PLAN_SCHEMA ||
    typeof plan.planKey !== "string" ||
    !HEX_64_RE.test(plan.planKey) ||
    typeof plan.entry !== "string" ||
    plan.entry.length === 0 ||
    !Array.isArray(plan.files) ||
    plan.files.length === 0
  ) {
    throw httpError(400, "Invalid Roc source plan for proof statement", "invalid_roc_plan");
  }
  if (!(artifactBytes instanceof Uint8Array) || artifactBytes.byteLength === 0) {
    throw httpError(400, "artifactBytes must be a non-empty Uint8Array", "invalid_artifact_bytes");
  }
  if (!Number.isSafeInteger(at) || at <= 0) {
    throw httpError(400, "at must be a positive safe integer timestamp", "invalid_proof_timestamp");
  }

  let normalizedIsolate = null;
  if (isolate !== null && isolate !== undefined && isolate !== "") {
    if (typeof isolate !== "string" || !HEX_64_RE.test(isolate)) {
      throw httpError(400, "isolate must be a 64-hex SHA-256 digest", "invalid_isolate");
    }
    normalizedIsolate = isolate;
  }

  const normalizedFiles = plan.files
    .map((f) => ({
      path: String(f.path),
      sizeBytes: Number(f.sizeBytes),
      sha256: String(f.sha256),
      ...(typeof f.blake3 === "string" ? { blake3: f.blake3 } : {}),
    }))
    .sort((a, b) => codepointOrder(a.path, b.path));
  const sourceHash = sha256Hex(utf8Encode.encode(JSON.stringify(normalizedFiles)));

  return JSON.stringify({
    schema: ROC_SOURCE_PLAN_SCHEMA,
    planKey: plan.planKey,
    app: plan.app ?? "roc-app",
    profile: plan.profile,
    abi: plan.abi,
    entry: plan.entry,
    ...(normalizedIsolate ? { isolate: normalizedIsolate } : {}),
    sourceHash,
    files: normalizedFiles,
    artifactSha256: sha256Hex(artifactBytes),
    sizeBytes: artifactBytes.byteLength,
    at,
  });
}

async function verifyRocSourcePlanProof({
  plan,
  proof,
  fallbackArtifactBytes = null,
  service = null,
  options = {},
}) {
  const builderHex = typeof service?.builder === "string" ? service.builder : "";
  if (!HEX_64_RE.test(builderHex)) {
    throw httpError(400, "service.builder must be a 64-hex Ed25519 public key", "missing_builder_key");
  }
  if (!proof || typeof proof !== "object" || Array.isArray(proof)) {
    throw httpError(400, "buildProof must be an object", "invalid_proof_format");
  }

  if (proof.builder !== undefined && proof.builder !== null) {
    if (typeof proof.builder !== "string" || proof.builder !== builderHex) {
      throw httpError(400, "Proof builder key does not match configured service.builder", "builder_mismatch");
    }
  }

  let serviceIsolate = null;
  const rawServiceIsolate = service?.isolate;
  if (rawServiceIsolate !== undefined && rawServiceIsolate !== null && rawServiceIsolate !== "") {
    if (typeof rawServiceIsolate !== "string" || !HEX_64_RE.test(rawServiceIsolate)) {
      throw httpError(400, "service.isolate must be a 64-hex SHA-256 digest", "invalid_service_isolate");
    }
    serviceIsolate = rawServiceIsolate;
    if (typeof proof.isolate !== "string" || proof.isolate !== serviceIsolate) {
      throw httpError(400, "Proof isolate does not match configured service.isolate", "isolate_mismatch");
    }
  }

  let proofIsolate = null;
  const rawProofIsolate = proof.isolate;
  if (rawProofIsolate !== undefined && rawProofIsolate !== null && rawProofIsolate !== "") {
    if (typeof rawProofIsolate !== "string" || !HEX_64_RE.test(rawProofIsolate)) {
      throw httpError(400, "buildProof.isolate must be a 64-hex SHA-256 digest", "invalid_proof_isolate");
    }
    proofIsolate = rawProofIsolate;
  }

  const expectedIsolate = serviceIsolate ?? proofIsolate ?? null;

  let rawBytes = null;
  if (proof.artifactBytes instanceof Uint8Array) {
    rawBytes = proof.artifactBytes;
  } else if (proof.bytes instanceof Uint8Array) {
    rawBytes = proof.bytes;
  } else if (typeof proof.base64 === "string") {
    rawBytes = decodeBase64(proof.base64, "buildProof.base64");
  } else if (typeof proof.artifactBase64 === "string") {
    rawBytes = decodeBase64(proof.artifactBase64, "buildProof.artifactBase64");
  } else if (fallbackArtifactBytes instanceof Uint8Array) {
    rawBytes = fallbackArtifactBytes;
  }

  if (!(rawBytes instanceof Uint8Array) || rawBytes.byteLength === 0) {
    throw httpError(400, "Roc build proof requires non-empty WebAssembly artifact bytes", "missing_artifact_bytes");
  }
  if (rawBytes.byteLength > MAX_ROC_ARTIFACT_BYTES) {
    throw httpError(
      400,
      `Roc artifact size ${rawBytes.byteLength} exceeds ${MAX_ROC_ARTIFACT_BYTES} bytes`,
      "artifact_too_large",
    );
  }
  if (!hasWasmV1Header(rawBytes)) {
    throw httpError(400, "Roc compiled artifact must start with WebAssembly 1.0 magic header", "invalid_wasm_magic");
  }

  const bytes = new Uint8Array(rawBytes);

  if (typeof proof.signature !== "string" || !HEX_128_RE.test(proof.signature)) {
    throw httpError(400, "buildProof.signature must be a 128-hex Ed25519 signature", "invalid_proof_format");
  }

  let at;
  let hasRecord = false;
  if (proof.record !== undefined && proof.record !== null) {
    if (typeof proof.record !== "string" || proof.record.length === 0 || proof.record.length > MAX_PROOF_RECORD_BYTES) {
      throw httpError(400, "buildProof.record must be a non-empty JSON string within 1 MiB", "invalid_proof_record");
    }
    let parsedRecord;
    try {
      parsedRecord = JSON.parse(proof.record);
    } catch {
      throw httpError(400, "buildProof.record is not valid JSON", "invalid_proof_record");
    }
    if (!parsedRecord || typeof parsedRecord !== "object" || parsedRecord.schema !== ROC_SOURCE_PLAN_SCHEMA) {
      throw httpError(400, "buildProof.record has invalid schema", "invalid_proof_record");
    }
    if (proof.at !== undefined && proof.at !== null && proof.at !== parsedRecord.at) {
      throw httpError(400, "buildProof.at does not match buildProof.record timestamp", "proof_mismatch");
    }
    at = parsedRecord.at;
    hasRecord = true;
  } else {
    at = proof.at;
  }

  if (!Number.isSafeInteger(at) || at <= 0) {
    throw httpError(400, "Proof timestamp 'at' must be a positive safe integer", "invalid_proof_timestamp");
  }

  const nowMs = typeof options?.now === "number" && Number.isFinite(options.now)
    ? options.now
    : Date.now();
  const maxSkewMs = typeof options?.maxSkewMs === "number" && Number.isFinite(options.maxSkewMs) && options.maxSkewMs >= 0
    ? options.maxSkewMs
    : DEFAULT_PROOF_MAX_SKEW_MS;
  if (Math.abs(nowMs - at) > maxSkewMs) {
    throw httpError(400, "Proof timestamp is outside allowed clock skew", "proof_expired");
  }

  const expectedStatement = buildRocSourcePlanProofStatement(plan, bytes, at, expectedIsolate);
  if (hasRecord && proof.record !== expectedStatement) {
    throw httpError(
      400,
      "buildProof.record does not match canonical Roc source plan and artifact bytes",
      "proof_mismatch",
    );
  }

  let validSig = false;
  try {
    const pubKey = await crypto.subtle.importKey("raw", unhex(builderHex), "Ed25519", false, ["verify"]);
    validSig = await crypto.subtle.verify(
      "Ed25519",
      pubKey,
      unhex(proof.signature),
      utf8Encode.encode(expectedStatement),
    );
  } catch {
    validSig = false;
  }
  if (!validSig) {
    throw httpError(400, "Ed25519 builder signature verification failed", "invalid_proof_signature");
  }

  return {
    bytes,
    at,
    record: expectedStatement,
    signature: proof.signature,
    builder: builderHex,
    ...(expectedIsolate ? { isolate: expectedIsolate } : {}),
  };
}

export function isSafeSourcePath(path) {
  if (typeof path !== "string" || path.length === 0 || path.length > 256) return false;
  if (/[\x00-\x1f\x7f\\]/.test(path)) return false;
  if (path.startsWith("/") || path.endsWith("/") || path.includes("//")) return false;
  const parts = path.split("/");
  if (parts.length > 16) return false;
  for (const part of parts) {
    if (!part || part === "." || part === "..") return false;
  }
  return true;
}

export function encodeBase64(bytes) {
  const u8 = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  let raw = "";
  for (let i = 0; i < u8.length; i += 8192) {
    raw += String.fromCharCode(...u8.subarray(i, i + 8192));
  }
  return btoa(raw);
}

export function decodeBase64(b64, label = "base64") {
  if (typeof b64 !== "string") {
    throw httpError(400, `${label} must be a base64 string`, "invalid_base64");
  }
  try {
    const bin = atob(b64);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i += 1) out[i] = bin.charCodeAt(i);
    return out;
  } catch {
    throw httpError(400, `Invalid base64 encoding for ${label}`, "invalid_base64");
  }
}

function coerceBytes(item, label) {
  if (item?.bytes instanceof Uint8Array) return new Uint8Array(item.bytes);
  if (item?.bytes instanceof ArrayBuffer) return new Uint8Array(item.bytes);
  if (item?.rawBytes instanceof Uint8Array) return new Uint8Array(item.rawBytes);
  if (typeof item?.content === "string") return utf8Encode.encode(item.content);
  if (typeof item?.text === "string") return utf8Encode.encode(item.text);
  if (typeof item?.base64 === "string") return decodeBase64(item.base64, label);
  throw httpError(400, `${label} must provide content, text, bytes, or base64`, "invalid_content");
}

/**
 * Validate and normalize uploaded source files.
 * Rejects traversal (`..`), `.`, absolute paths, NUL/control bytes,
 * duplicate paths, >128 files, and >4 MiB total.
 */
export function normalizeSourceFiles(files) {
  let rawList;
  if (Array.isArray(files)) {
    rawList = files;
  } else if (files && typeof files === "object" && !ArrayBuffer.isView(files)) {
    rawList = Object.entries(files).map(([path, value]) => ({
      path,
      content: typeof value === "string" ? value : undefined,
      bytes: value instanceof Uint8Array ? value : undefined,
    }));
  } else {
    throw httpError(400, "files must be a non-empty array or record", "invalid_source_files");
  }

  if (rawList.length === 0) {
    throw httpError(400, "At least one source file is required", "empty_source_files");
  }
  if (rawList.length > MAX_SOURCE_FILES) {
    throw httpError(400, `Maximum ${MAX_SOURCE_FILES} source files allowed`, "too_many_source_files");
  }

  const seen = new Set();
  const normalized = [];
  let totalBytes = 0;

  for (const item of rawList) {
    const rawPath = item?.path;
    if (!isSafeSourcePath(rawPath)) {
      throw httpError(400, `Unsafe source path: ${String(rawPath)}`, "invalid_source_path");
    }
    if (seen.has(rawPath)) {
      throw httpError(400, `Duplicate source path: ${rawPath}`, "duplicate_source_path");
    }
    seen.add(rawPath);

    const bytes = coerceBytes(item, `file '${rawPath}'`);
    totalBytes += bytes.byteLength;
    if (totalBytes > MAX_SOURCE_TOTAL_BYTES) {
      throw httpError(
        400,
        `Total source size exceeds ${MAX_SOURCE_TOTAL_BYTES} bytes`,
        "source_too_large",
      );
    }

    normalized.push({
      path: rawPath,
      bytes,
      size: bytes.byteLength,
      hash: digest(bytes),
      sha256: sha256Hex(bytes),
    });
  }

  normalized.sort((a, b) => codepointOrder(a.path, b.path));
  return normalized;
}

function normalizeLicenseFileList(list, fallbackSpdxTokens, label) {
  if (!list) return [];
  if (!Array.isArray(list)) {
    throw httpError(400, `${label} must be an array`, "invalid_license_files");
  }
  if (list.length > MAX_LICENSE_FILES) {
    throw httpError(400, `Maximum ${MAX_LICENSE_FILES} entries allowed in ${label}`, "too_many_license_files");
  }

  const out = [];
  for (let i = 0; i < list.length; i += 1) {
    const entry = list[i];
    if (!entry || typeof entry !== "object") {
      throw httpError(400, `${label}[${i}] must be an object`, "invalid_license_files");
    }
    const filename = typeof entry.filename === "string"
      ? entry.filename.trim()
      : typeof entry.path === "string"
        ? entry.path.trim()
        : "";
    if (filename && !isSafeSourcePath(filename)) {
      throw httpError(400, `Unsafe license filename: ${filename}`, "invalid_license_filename");
    }

    const bytes = coerceBytes(entry, filename || `${label}[${i}]`);
    if (bytes.byteLength === 0) {
      throw httpError(400, `License file '${filename || i}' must not be empty`, "empty_license_file");
    }
    if (bytes.byteLength > MAX_LICENSE_FILE_BYTES) {
      throw httpError(
        400,
        `License file '${filename || i}' exceeds ${MAX_LICENSE_FILE_BYTES} bytes`,
        "license_file_too_large",
      );
    }

    const fileTokens = new Set();
    const collectSpdx = (expr, field = `${label}[${i}].spdx`) => {
      if (typeof expr !== "string" || !expr.trim()) {
        throw httpError(400, `${field} must be a non-empty SPDX string`, "invalid_spdx");
      }
      const check = checkSpdxPolicy(expr.trim());
      if (!check.ok) {
        throw httpError(400, `SPDX policy rejected "${expr}": ${check.reason}`, "disallowed_spdx");
      }
      for (const tok of parseSpdxTokens(expr.trim())) fileTokens.add(tok);
    };

    if (entry.spdxExpression !== undefined && entry.spdxExpression !== null) {
      collectSpdx(entry.spdxExpression, `${label}[${i}].spdxExpression`);
    }
    if (entry.spdxId !== undefined && entry.spdxId !== null) {
      collectSpdx(entry.spdxId, `${label}[${i}].spdxId`);
    }
    if (entry.spdxIds !== undefined && entry.spdxIds !== null) {
      if (!Array.isArray(entry.spdxIds)) {
        throw httpError(400, `${label}[${i}].spdxIds must be an array of SPDX strings`, "invalid_spdx");
      }
      for (const s of entry.spdxIds) collectSpdx(s, `${label}[${i}].spdxIds[]`);
    }
    if (fileTokens.size === 0) {
      for (const tok of fallbackSpdxTokens) fileTokens.add(tok);
    }

    out.push({
      filename,
      bytes,
      spdxIds: [...fileTokens].sort(codepointOrder),
    });
  }
  return out;
}

/**
 * Validate SPDX policy and normalize exact licenseFiles / previousLicenseFiles.
 */
export function normalizeLicenseInputs({
  spdx = null,
  spdxExpression = null,
  spdxIds = [],
  licenseFiles = [],
  previousLicenseFiles = [],
} = {}) {
  const topTokens = new Set();
  let spdxVal = null;
  let spdxExprVal = null;
  if (spdx !== null && spdx !== undefined) {
    if (typeof spdx !== "string" || !spdx.trim()) {
      throw httpError(400, "spdx must be a non-empty SPDX expression string", "invalid_spdx");
    }
    spdxVal = spdx.trim();
  }
  if (spdxExpression !== null && spdxExpression !== undefined) {
    if (typeof spdxExpression !== "string" || !spdxExpression.trim()) {
      throw httpError(400, "spdxExpression must be a non-empty SPDX expression string", "invalid_spdx");
    }
    spdxExprVal = spdxExpression.trim();
  }

  for (const candidate of [spdxVal, spdxExprVal]) {
    if (!candidate) continue;
    const check = checkSpdxPolicy(candidate);
    if (!check.ok) {
      throw httpError(400, `SPDX policy rejected "${candidate}": ${check.reason}`, "disallowed_spdx");
    }
    for (const tok of parseSpdxTokens(candidate)) topTokens.add(tok);
  }

  if (spdxVal && spdxExprVal && spdxVal !== spdxExprVal) {
    throw httpError(
      400,
      `Conflicting spdx ("${spdxVal}") and spdxExpression ("${spdxExprVal}")`,
      "conflicting_spdx",
    );
  }
  const expr = spdxVal ?? spdxExprVal;

  if (spdxIds != null) {
    if (!Array.isArray(spdxIds)) {
      throw httpError(400, "spdxIds must be an array of SPDX identifiers", "invalid_spdx");
    }
    for (const raw of spdxIds) {
      if (typeof raw !== "string" || !raw.trim()) {
        throw httpError(400, "spdxIds entries must be non-empty strings", "invalid_spdx");
      }
      const check = checkSpdxPolicy(raw.trim());
      if (!check.ok) {
        throw httpError(400, `SPDX policy rejected "${raw}": ${check.reason}`, "disallowed_spdx");
      }
      for (const tok of parseSpdxTokens(raw.trim())) topTokens.add(tok);
    }
  }

  const sortedTop = [...topTokens].sort(codepointOrder);
  const normalizedLicenseFiles = normalizeLicenseFileList(licenseFiles, sortedTop, "licenseFiles");
  const normalizedPrevLicenseFiles = normalizeLicenseFileList(
    previousLicenseFiles,
    sortedTop,
    "previousLicenseFiles",
  );

  // Merge any file-level SPDX tokens into top-level SPDX list so artifact/subject links are complete
  for (const lf of normalizedLicenseFiles) {
    for (const tok of lf.spdxIds) topTokens.add(tok);
  }

  return {
    spdxExpression: expr,
    spdxIds: [...topTokens].sort(codepointOrder),
    licenseFiles: normalizedLicenseFiles,
    previousLicenseFiles: normalizedPrevLicenseFiles,
  };
}

function extractGitHubRepoFromUrl(rawUrl) {
  if (typeof rawUrl !== "string" || !rawUrl.trim()) return null;
  let parsed;
  try {
    parsed = new URL(rawUrl.trim());
  } catch {
    return null;
  }
  if (parsed.protocol !== "https:") return null;
  if (parsed.hostname === "github.com" || parsed.hostname === "www.github.com") {
    const m = GITHUB_URL_REPO_RE.exec(parsed.pathname);
    if (m) {
      return {
        org: m[1],
        repo: m[2].replace(/\.git$/i, ""),
        fullName: `${m[1]}/${m[2].replace(/\.git$/i, "")}`,
        githubUrl: `https://github.com/${m[1]}/${m[2].replace(/\.git$/i, "")}`,
        sha: m[3] || null,
      };
    }
  } else if (parsed.hostname === "raw.githubusercontent.com") {
    const m = RAW_GITHUB_URL_REPO_RE.exec(parsed.pathname);
    if (m) {
      return {
        org: m[1],
        repo: m[2],
        fullName: `${m[1]}/${m[2]}`,
        githubUrl: `https://github.com/${m[1]}/${m[2]}`,
        sha: m[3] || null,
      };
    }
  }
  return null;
}

/**
 * Normalize repo / githubRepo / dtRepo / commit inputs for `buildProvenanceGraph`.
 */
export function normalizeRepoCommitInputs({
  repo = null,
  githubRepo = null,
  dtRepo = null,
  commit = null,
  upstreamUrl = null,
  upstreamRevision = null,
} = {}) {
  let resolvedRepo = null;
  let resolvedGithubRepo = null;
  let resolvedDtRepo = null;
  let resolvedCommit = null;

  if (typeof repo === "string" && repo.trim()) {
    resolvedRepo = { fullName: repo.trim() };
  } else if (repo && typeof repo === "object") {
    resolvedRepo = { ...repo };
    if (repo.dtUrl && !repo.dtRepoUrl && !repo.dtRepo) {
      resolvedRepo.dtRepoUrl = repo.dtUrl;
    }
  }

  if (typeof githubRepo === "string" && githubRepo.trim()) {
    const extracted = extractGitHubRepoFromUrl(githubRepo.trim());
    resolvedGithubRepo = extracted
      ? { org: extracted.org, repo: extracted.repo, url: extracted.githubUrl }
      : { url: githubRepo.trim() };
  } else if (githubRepo && typeof githubRepo === "object") {
    resolvedGithubRepo = { ...githubRepo };
  }

  if (typeof dtRepo === "string" && dtRepo.trim()) {
    resolvedDtRepo = { url: dtRepo.trim() };
  } else if (dtRepo && typeof dtRepo === "object" && dtRepo.url) {
    resolvedDtRepo = { ...dtRepo };
  } else if (resolvedRepo?.dtRepoUrl) {
    resolvedDtRepo = { url: resolvedRepo.dtRepoUrl };
  }

  // Fallback extraction from upstreamUrl / upstreamRevision if no explicit repo/commit
  if (!resolvedRepo && !resolvedGithubRepo && upstreamUrl) {
    const extracted = extractGitHubRepoFromUrl(upstreamUrl);
    if (extracted) {
      resolvedRepo = { fullName: extracted.fullName };
      resolvedGithubRepo = { org: extracted.org, repo: extracted.repo, url: extracted.githubUrl };
      if (!commit && (upstreamRevision || extracted.sha)) {
        commit = { sha: upstreamRevision || extracted.sha, repoFullName: extracted.fullName };
      }
    }
  }

  if (commit !== null && commit !== undefined) {
    if (typeof commit === "string") {
      const sha = commit.trim();
      if (!SHA40_RE.test(sha)) {
        throw httpError(400, `commit SHA must be a 40-character lowercase hex string, got: ${commit}`, "invalid_commit_sha");
      }
      resolvedCommit = { sha };
    } else if (typeof commit === "object" && !Array.isArray(commit)) {
      const sha = typeof commit.sha === "string" ? commit.sha.trim() : "";
      if (!SHA40_RE.test(sha)) {
        throw httpError(400, `commit SHA must be a 40-character lowercase hex string, got: ${commit.sha}`, "invalid_commit_sha");
      }
      resolvedCommit = { ...commit, sha };
    } else {
      throw httpError(400, "commit must be a 40-character SHA string or object with sha", "invalid_commit_sha");
    }
  }

  if (resolvedCommit && !resolvedRepo && !resolvedGithubRepo && !resolvedDtRepo && !resolvedCommit.repo && !resolvedCommit.repoFullName) {
    throw httpError(400, "commit requires repo or repoFullName", "missing_repo_for_commit");
  }

  return {
    repo: resolvedRepo,
    githubRepo: resolvedGithubRepo,
    dtRepo: resolvedDtRepo,
    commit: resolvedCommit,
  };
}

/**
 * Compile cartridge or Roc source files in the live runtime and assemble a
 * canonical `id.graph-pack/v2` provenance graph.
 */
export async function compileSource({
  targetKind,
  systemId = null,
  profile = null,
  files,
  entry = null,
  spdx = null,
  spdxIds = [],
  licenseFiles = [],
  previousLicenseFiles = [],
  repo = null,
  githubRepo = null,
  dtRepo = null,
  commit = null,
  buildProof = null,
  artifactBytes = null,
  service = null,
  verifyProof = null,
  appId = null,
  options = {},
} = {}) {
  if (!ALLOWED_TARGET_KINDS.includes(targetKind)) {
    throw httpError(400, `targetKind must be one of: ${ALLOWED_TARGET_KINDS.join(", ")}`, "invalid_target_kind");
  }

  const normalizedFiles = normalizeSourceFiles(files);
  const licenses = normalizeLicenseInputs({
    spdx,
    spdxIds,
    licenseFiles,
    previousLicenseFiles,
  });
  const repoCommit = normalizeRepoCommitInputs({ repo, githubRepo, dtRepo, commit });

  let ok = false;
  let status = "isolated-build-required";
  let compilerMode = "isolated-plan";
  let compiledBytes = null;
  let compiledSha256 = null;
  let artifactFilename = null;
  let buildPlan = null;
  let resolvedSystemId = systemId || null;
  let resolvedProfile = typeof profile === "string" ? profile : (profile?.id ?? null);
  let compilerName = null;
  let admission = null;
  let proofVerified = false;

  // Normalize proof bytes if caller passed base64 / artifactBase64 / artifactBytes over JSON
  let normalizedProof = buildProof;
  if (buildProof && typeof buildProof === "object" && !(buildProof.bytes instanceof Uint8Array)) {
    if (buildProof.artifactBytes instanceof Uint8Array) {
      normalizedProof = { ...buildProof, bytes: buildProof.artifactBytes };
    } else if (typeof buildProof.base64 === "string") {
      normalizedProof = { ...buildProof, bytes: decodeBase64(buildProof.base64, "buildProof.base64") };
    } else if (typeof buildProof.artifactBase64 === "string") {
      normalizedProof = { ...buildProof, bytes: decodeBase64(buildProof.artifactBase64, "buildProof.artifactBase64") };
    }
  }

  if (targetKind === "cartridge") {
    if (typeof systemId !== "string" || !systemId.trim()) {
      throw httpError(400, "systemId is required when targetKind is 'cartridge'", "missing_system_id");
    }
    resolvedSystemId = systemId.trim();
    const res = await compileCartridgeSource({
      systemId: resolvedSystemId,
      files: normalizedFiles,
      entry,
      options,
      spdx: licenses.spdxExpression,
      buildProof: normalizedProof,
      artifactBytes,
      service,
      verifyProof,
    });

    if (res.status === "isolated-build-required") {
      if (
        !normalizedProof &&
        service &&
        typeof service.remoteCompile === "function" &&
        typeof service.builder === "string" &&
        HEX_64_RE.test(service.builder)
      ) {
        let remoteProof;
        try {
          remoteProof = await service.remoteCompile({
            targetKind: "cartridge",
            systemId: resolvedSystemId,
            entry: res.buildPlan?.entry ?? entry ?? normalizedFiles[0].path,
            files: normalizedFiles,
            plan: res.buildPlan,
          });
        } catch (err) {
          if (err && typeof err.status === "number" && typeof err.code === "string") throw err;
          throw httpError(502, err instanceof Error ? err.message : String(err), "remote_compile_failed");
        }
        if (!remoteProof || typeof remoteProof !== "object") {
          throw httpError(502, "Remote compile service returned invalid proof", "remote_compile_invalid_response");
        }
        if (
          remoteProof.builder !== undefined &&
          remoteProof.builder !== null &&
          remoteProof.builder !== service.builder
        ) {
          throw httpError(400, "Remote proof builder key does not match service.builder", "builder_mismatch");
        }
        if (
          typeof service.isolate === "string" &&
          service.isolate.length > 0 &&
          remoteProof.isolate !== undefined &&
          remoteProof.isolate !== null &&
          remoteProof.isolate !== service.isolate
        ) {
          throw httpError(400, "Remote proof isolate does not match service.isolate", "isolate_mismatch");
        }
        let normalizedRemoteProof = remoteProof;
        if (!(remoteProof.bytes instanceof Uint8Array)) {
          if (remoteProof.artifactBytes instanceof Uint8Array) {
            normalizedRemoteProof = { ...remoteProof, bytes: remoteProof.artifactBytes };
          } else if (typeof remoteProof.base64 === "string") {
            normalizedRemoteProof = { ...remoteProof, bytes: decodeBase64(remoteProof.base64, "remoteProof.base64") };
          } else if (typeof remoteProof.artifactBase64 === "string") {
            normalizedRemoteProof = { ...remoteProof, bytes: decodeBase64(remoteProof.artifactBase64, "remoteProof.artifactBase64") };
          }
        }
        const admitted = await admitCartridgeIsolatedBuild({
          systemId: resolvedSystemId,
          files: normalizedFiles,
          entry,
          options,
          service,
          proof: normalizedRemoteProof,
          artifactBytes: normalizedRemoteProof.bytes ?? null,
          verifyProof,
        });
        if (!admitted.ok) {
          throw httpError(
            400,
            admitted.reason || `Remote ${resolvedSystemId} build proof failed verification`,
            admitted.code || "invalid_proof_signature",
          );
        }
        ok = true;
        status = "compiled";
        compilerMode = admitted.compilerMode || "isolated-proof";
        compiledBytes = admitted.artifactBytes;
        compiledSha256 = admitted.artifactSha256;
        artifactFilename = admitted.artifactFilename || `${resolvedSystemId}.bin`;
        buildPlan = admitted.buildPlan || res.buildPlan;
        resolvedProfile = admitted.profileId ?? resolvedProfile;
        compilerName = admitted.buildPlan?.toolchain?.id ?? `isolated-proof-${resolvedSystemId}`;
        proofVerified = true;
        admission = admitted.buildProof || null;
      } else {
        ok = false;
        status = "isolated-build-required";
        compilerMode = "isolated-plan";
        buildPlan = res.buildPlan;
        resolvedProfile = res.profileId ?? resolvedProfile;
        compilerName = res.buildPlan?.toolchain?.id ?? `isolated-${resolvedSystemId}`;
      }
    } else if (!res.ok) {
      throw httpError(400, res.reason || `Failed to compile ${resolvedSystemId} cartridge`, res.code || "compile_error");
    } else {
      ok = true;
      status = "compiled";
      compilerMode = res.compilerMode || "in-runtime";
      compiledBytes = res.artifactBytes;
      compiledSha256 = res.artifactSha256;
      artifactFilename = res.artifactFilename || `${resolvedSystemId}.bin`;
      buildPlan = res.buildPlan || null;
      resolvedProfile = res.profileId ?? resolvedProfile;
      compilerName = res.buildPlan?.toolchain?.id ?? `${compilerMode}-${resolvedSystemId}`;
      if (compilerMode === "isolated-proof") {
        proofVerified = true;
        admission = res.buildProof || null;
      }
    }
  } else {
    // targetKind === "roc" — strictly preserve #32439 (never execute `roc` in-process)
    if (service && typeof service.authorizedFile === "function" && service.source) {
      if (normalizedProof) {
        try {
          const admitted = await admitRocBuild(service.source, service, normalizedProof);
          ok = true;
          status = "compiled";
          compilerMode = "isolated-proof";
          compiledBytes = admitted.bytes;
          compiledSha256 = sha256Hex(admitted.bytes);
          artifactFilename = "app.wasm";
          resolvedProfile = typeof service.profile === "string"
            ? service.profile
            : (service.profile?.id ?? resolvedProfile ?? "roc-web-wasm");
          compilerName = `roc-isolated:${service.compiler || "verified"}`;
          proofVerified = true;
          admission = {
            record: admitted.record,
            build: admitted.build,
            artifact: admitted.artifact,
          };
        } catch (err) {
          throw httpError(400, err instanceof Error ? err.message : String(err), "roc_admission_failed");
        }
      } else {
        try {
          const plan = await prepareRocAppBuild(service.source, service);
          ok = false;
          status = "isolated-build-required";
          compilerMode = "isolated-plan";
          resolvedProfile = plan.recipe.profile ?? resolvedProfile ?? "roc-web-wasm";
          buildPlan = { ...plan.recipe, planKey: plan.key };
          compilerName = `roc-isolated:${plan.recipe.compiler}`;
        } catch (err) {
          throw httpError(400, err instanceof Error ? err.message : String(err), "roc_plan_failed");
        }
      }
    } else {
      try {
        buildPlan = await createRocSourcePlan({
          files: normalizedFiles,
          entry,
          profile: profile ?? "roc-web-wasm",
          app: appId || "roc-app",
        });
      } catch (err) {
        throw httpError(400, err instanceof Error ? err.message : String(err), "roc_plan_failed");
      }

      let rocProof = normalizedProof;
      if (!rocProof && service && typeof service.remoteCompile === "function") {
        if (typeof service.builder !== "string" || !HEX_64_RE.test(service.builder)) {
          throw httpError(400, "service.builder must be a 64-hex Ed25519 public key", "missing_builder_key");
        }
        try {
          rocProof = await service.remoteCompile({
            targetKind: "roc",
            systemId: null,
            entry: buildPlan.entry,
            files: normalizedFiles,
            plan: buildPlan,
            ...(service.isolate ? { isolate: service.isolate } : {}),
          });
        } catch (err) {
          if (err && typeof err.status === "number" && typeof err.code === "string") throw err;
          throw httpError(502, err instanceof Error ? err.message : String(err), "remote_compile_failed");
        }
        if (!rocProof || typeof rocProof !== "object") {
          throw httpError(502, "Remote compile service returned invalid proof", "remote_compile_invalid_response");
        }
      }

      if (rocProof) {
        const verified = await verifyRocSourcePlanProof({
          plan: buildPlan,
          proof: rocProof,
          fallbackArtifactBytes: artifactBytes,
          service,
          options,
        });
        ok = true;
        status = "compiled";
        compilerMode = "isolated-proof";
        compiledBytes = verified.bytes;
        compiledSha256 = sha256Hex(verified.bytes);
        artifactFilename = "app.wasm";
        resolvedProfile = buildPlan.profile;
        compilerName = `roc-isolated:${buildPlan.abi}`;
        proofVerified = true;
        admission = {
          schema: ROC_SOURCE_PLAN_SCHEMA,
          builder: verified.builder,
          ...(verified.isolate ? { isolate: verified.isolate } : {}),
          at: verified.at,
          record: verified.record,
          signature: verified.signature,
        };
      } else {
        ok = false;
        status = "isolated-build-required";
        compilerMode = "isolated-plan";
        resolvedProfile = buildPlan.profile;
        compilerName = `roc-isolated:${buildPlan.abi}`;
      }
    }
  }

  let graph;
  try {
    graph = buildProvenanceGraph({
      artifact: compiledBytes
        ? {
            bytes: compiledBytes,
            format: "bytes",
            label: artifactFilename || (targetKind === "cartridge" ? `id.cartridge.${resolvedSystemId}/v1` : "id.roc-artifact/v1"),
          }
        : null,
      subject: !compiledBytes
        ? {
            schema: "id.source-plan-subject/v1",
            record: {
              planKey: buildPlan?.planKey ?? buildPlan?.buildKey ?? null,
              profile: resolvedProfile ?? null,
              systemId: resolvedSystemId ?? null,
              targetKind,
            },
          }
        : null,
      sourceBundle: {
        targetKind,
        systemId: resolvedSystemId,
        entry: entry ?? buildPlan?.entry ?? normalizedFiles[0].path,
        files: normalizedFiles.map((f) => ({ path: f.path, bytes: f.bytes })),
      },
      sourceBuild: compiledBytes
        ? {
            targetKind,
            systemId: resolvedSystemId,
            compiler: compilerName || compilerMode,
            mode: compilerMode,
            verified: true,
          }
        : null,
      spdxExpression: licenses.spdxExpression,
      spdxIds: licenses.spdxIds,
      licenseFiles: licenses.licenseFiles,
      previousLicenseFiles: licenses.previousLicenseFiles,
      repo: repoCommit.repo,
      githubRepo: repoCommit.githubRepo,
      dtRepo: repoCommit.dtRepo,
      commit: repoCommit.commit,
    });
  } catch (err) {
    throw httpError(400, err instanceof Error ? err.message : String(err), "provenance_graph_error");
  }

  return {
    ok,
    status,
    compilerMode,
    targetKind,
    ...(resolvedSystemId ? { systemId: resolvedSystemId } : {}),
    ...(resolvedProfile ? { profile: resolvedProfile } : {}),
    ...(compiledBytes
      ? {
          compiled: true,
          ...(proofVerified ? { proofVerified: true } : {}),
          artifactBytes: compiledBytes,
          artifactBase64: encodeBase64(compiledBytes),
          artifactSha256: compiledSha256,
          artifactFilename,
          artifactSize: compiledBytes.byteLength,
          filename: artifactFilename,
          sha256: compiledSha256,
          size: compiledBytes.byteLength,
        }
      : {}),
    ...(buildPlan ? { buildPlan, plan: buildPlan } : {}),
    ...(admission ? { admission } : {}),
    graphPack: graph.packBytes,
    graphIds: graph.ids,
    graphObjects: graph.objects,
    graphBlobs: graph.blobs,
  };
}

/**
 * Build a provenance graph for a pre-built binary publish that supplies
 * license files, SPDX identifiers, and/or repo/commit provenance.
 */
export function buildPublishProvenanceGraph({
  artifactBytes,
  artifactLabel = "id.artifact/v1",
  sourceFiles = null,
  sourceEntry = null,
  targetKind = null,
  systemId = null,
  spdx = null,
  spdxIds = [],
  licenseFiles = [],
  previousLicenseFiles = [],
  repo = null,
  githubRepo = null,
  dtRepo = null,
  commit = null,
  upstreamUrl = null,
  upstreamRevision = null,
} = {}) {
  const normalizedSource = Array.isArray(sourceFiles) && sourceFiles.length > 0
    ? normalizeSourceFiles(sourceFiles)
    : null;
  const licenses = normalizeLicenseInputs({
    spdx,
    spdxIds,
    licenseFiles,
    previousLicenseFiles,
  });
  const repoCommit = normalizeRepoCommitInputs({
    repo,
    githubRepo,
    dtRepo,
    commit,
    upstreamUrl,
    upstreamRevision,
  });

  try {
    const graph = buildProvenanceGraph({
      artifact: artifactBytes
        ? { bytes: artifactBytes, format: "bytes", label: artifactLabel }
        : null,
      sourceBundle: normalizedSource
        ? {
            targetKind: targetKind ?? (systemId ? "cartridge" : "roc"),
            systemId: systemId ?? null,
            entry: sourceEntry ?? normalizedSource[0].path,
            files: normalizedSource.map((f) => ({ path: f.path, bytes: f.bytes })),
          }
        : null,
      spdxExpression: licenses.spdxExpression,
      spdxIds: licenses.spdxIds,
      licenseFiles: licenses.licenseFiles,
      previousLicenseFiles: licenses.previousLicenseFiles,
      repo: repoCommit.repo,
      githubRepo: repoCommit.githubRepo,
      dtRepo: repoCommit.dtRepo,
      commit: repoCommit.commit,
    });
    return {
      graphPack: graph.packBytes,
      graphIds: graph.ids,
      graphObjects: graph.objects,
      graphBlobs: graph.blobs,
    };
  } catch (err) {
    throw httpError(400, err instanceof Error ? err.message : String(err), "provenance_graph_error");
  }
}

/**
 * Persist a `compileSource` (or `buildPublishProvenanceGraph`) result to D1 + R2.
 * Gracefully returns `{ persisted: false, reason: "graph-unavailable" }` if `db`
 * or `bucket` is null/absent.
 */
export async function persistSourceCompileGraph(db, bucket, result, options = {}) {
  if (!db || !bucket) {
    return { persisted: false, reason: "graph-unavailable" };
  }
  const graphInput = result?.graphObjects instanceof Map && result?.graphBlobs instanceof Map
    ? { objects: result.graphObjects, blobs: result.graphBlobs, packBytes: result.graphPack }
    : result?.graphPack instanceof Uint8Array
      ? result.graphPack
      : result;
  return ingestProvenanceGraph(db, bucket, graphInput, options);
}
