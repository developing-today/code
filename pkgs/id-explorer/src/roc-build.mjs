// Internal #32439 boundary. This module has no compiler, process launcher,
// network fallback or public route. Only the trusted host supplies service.
// A signed isolated build can enter #32438. It cannot grant guest effects.
import { privileges } from "../player/isolation/scopes.mjs";
import { descriptor, digest, MAX_PACK, pack, unpack } from "../graph/pack.mjs";
import { digest as sha256 } from "./run-evidence.mjs";

const utf8 = new TextEncoder();
const decode = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const graphId = id => typeof id === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(id);
const hash = key => typeof key === "string" && /^[0-9a-f]{64}$/.test(key);
const token = name => typeof name === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(name);
const abiId = value => typeof value === "string" && /^[a-z0-9._-]{1,112}\/v[0-9]{1,8}$/.test(value);
const unhex = text => Uint8Array.from(text.match(/../g), byte => parseInt(byte, 16));
const positive = value => Number.isSafeInteger(value) && value > 0;
const abi = "id.roc-web-wasm/v1";
const platformPath = "examples/roc-web-wasm/platform.roc";
const hostPath = "examples/roc-web-wasm/targets/wasm32/host.wasm";
const buildLabel = "id.roc.build/v1";
const outputLabel = "id.roc.result/v1";
const sourcePlanSchema = "id.roc.source-plan/v1";
const maxEvidence = 1 << 20;
const maxSourceFiles = 128;
const maxSourceBytes = 6 << 20;

export function isSafeRocPath(path) {
  if (typeof path !== "string" || path.length === 0 || path.length > 256) return false;
  if (/[\x00-\x1f\x7f\\]/.test(path)) return false;
  if (path.startsWith("/") || path.endsWith("/") || path.includes("//")) return false;
  const segments = path.split("/");
  if (segments.length > 12) return false;
  for (const seg of segments) {
    if (!seg || seg === "." || seg === ".." || !/^[a-zA-Z0-9._-]+$/.test(seg)) return false;
  }
  return true;
}

function computeRelativePlatformPath(fromEntry, toPlatform) {
  const fromParts = fromEntry.split("/").slice(0, -1);
  const toParts = toPlatform.split("/");
  let common = 0;
  while (common < fromParts.length && common < toParts.length - 1 && fromParts[common] === toParts[common]) {
    common += 1;
  }
  const up = Array(fromParts.length - common).fill("..");
  return [...up, ...toParts.slice(common)].join("/");
}

export const ROC_PLATFORM_PROFILES = Object.freeze({
  "roc-web-wasm": Object.freeze({
    id: "roc-web-wasm",
    abi,
    platformPath,
    hostPath,
    hostRequired: true,
    entryMode: "apps-web",
    platformImportPath: "../../../" + platformPath,
    appExportPattern: "program",
    target: "wasm32",
    outputFormat: "wasm",
    buildOptions: entry => [
      "build", "--no-cache", "--jobs=1", entry, "--target=wasm32", "--wasm-memory=8454144",
      "--output=/scratch/result.wasm",
    ],
  }),
  "roc-world-wasm": Object.freeze({
    id: "roc-world-wasm",
    abi: "id.roc-world-wasm/v1",
    platformPath: "examples/roc-world/platform.roc",
    hostPath: null,
    hostRequired: false,
    entryMode: "any-roc",
    platformImportPath: null,
    appExportPattern: null,
    target: "wasm32",
    outputFormat: "wasm",
    buildOptions: entry => [
      "build", "--no-cache", "--jobs=1", entry, "--target=wasm32", "--wasm-memory=8454144",
      "--output=/scratch/result.wasm",
    ],
  }),
  "roc-stdio": Object.freeze({
    id: "roc-stdio",
    abi: "id.roc-stdio/v1",
    platformPath: "examples/roc-stdio/platform.roc",
    hostPath: null,
    hostRequired: false,
    entryMode: "any-roc",
    platformImportPath: null,
    appExportPattern: null,
    target: "native",
    outputFormat: "bytes",
    buildOptions: entry => [
      "build", "--no-cache", "--jobs=1", entry, "--output=/scratch/result.bin",
    ],
  }),
});

export function resolveRocPlatformProfile(profile) {
  if (profile === undefined || profile === null) return ROC_PLATFORM_PROFILES["roc-web-wasm"];
  if (typeof profile === "string") {
    const found = Object.prototype.hasOwnProperty.call(ROC_PLATFORM_PROFILES, profile)
      ? ROC_PLATFORM_PROFILES[profile]
      : null;
    requireBuild(found !== null, "roc-profile");
    return found;
  }
  requireBuild(typeof profile === "object" && !Array.isArray(profile), "roc-profile");
  const {
    id,
    abi: profileAbi,
    platformPath: customPlatformPath,
    hostPath: customHostPath = null,
    hostRequired = false,
    entryMode = "any-roc",
    platformImportPath = null,
    appExportPattern = null,
    target = "wasm32",
    outputFormat = "wasm",
    buildOptions = null,
  } = profile;
  requireBuild(token(id) && abiId(profileAbi), "roc-profile");
  requireBuild(isSafeRocPath(customPlatformPath) && customPlatformPath.endsWith(".roc"), "roc-profile");
  requireBuild(typeof hostRequired === "boolean", "roc-profile");
  if (hostRequired || customHostPath !== null) {
    requireBuild(isSafeRocPath(customHostPath) && /\.(?:wasm|o|a)$/.test(customHostPath), "roc-profile");
  }
  requireBuild(entryMode === "apps-web" || entryMode === "any-roc", "roc-profile");
  if (platformImportPath !== null) {
    requireBuild(
      typeof platformImportPath === "string" &&
      platformImportPath.length > 0 &&
      platformImportPath.length <= 256 &&
      !/[\x00-\x1f\x7f\\]/.test(platformImportPath) &&
      platformImportPath.endsWith(".roc"),
      "roc-profile",
    );
  }
  if (appExportPattern !== null) {
    requireBuild(typeof appExportPattern === "string" && /^[a-zA-Z_][a-zA-Z0-9_]*$/.test(appExportPattern), "roc-profile");
  }
  requireBuild(token(target), "roc-profile");
  requireBuild(outputFormat === "wasm" || outputFormat === "bytes", "roc-profile");
  const optionsFn = typeof buildOptions === "function"
    ? buildOptions
    : outputFormat === "wasm"
      ? entry => [
        "build", "--no-cache", "--jobs=1", entry, `--target=${target}`, "--wasm-memory=8454144",
        "--output=/scratch/result.wasm",
      ]
      : entry => ["build", "--no-cache", "--jobs=1", entry, "--output=/scratch/result.bin"];
  return Object.freeze({
    id,
    abi: profileAbi,
    platformPath: customPlatformPath,
    hostPath: customHostPath,
    hostRequired,
    entryMode,
    platformImportPath,
    appExportPattern,
    target,
    outputFormat,
    buildOptions: optionsFn,
  });
}

function validateRocEntryHeader(text, expectedPlatformRelPath, appExportPattern) {
  // Restrict entry files to a single non-commented app header binding the expected platform.
  // A comment, a package string or merely staging the platform cannot
  // cause an unrelated entry to receive a platform attestation.
  const exportsRe = appExportPattern
    ? appExportPattern
    : "[a-zA-Z_][a-zA-Z0-9_]*(?:\\s*,\\s*[a-zA-Z_][a-zA-Z0-9_]*)*";
  const re = new RegExp(
    `^\\s*(?:#[^\\n]*\\n\\s*)*app\\s*\\[\\s*(?:${exportsRe})\\s*\\]\\s*\\{\\s*pf\\s*:\\s*platform\\s*"([^"]+)"\\s*([^\\{\\}]*)\\}`,
  );
  const header = re.exec(text);
  requireBuild(
    header &&
    header[1] === expectedPlatformRelPath &&
    /^(?:,\s*(?!pf\s*:)[a-z][a-zA-Z0-9_]*\s*:\s*"[a-zA-Z0-9_./-]+\.roc"\s*)*,?\s*$/.test(header[2]),
    "roc-entry",
  );
}

function requireBuild(ok, reason) {
  if (!ok) throw Error(reason);
}

function limits({ timeMs, memoryBytes, work, outputBytes } = {}) {
  requireBuild([timeMs, memoryBytes, work, outputBytes].every(positive) && outputBytes <= (8 << 20), "build-budget");
  return { timeMs, memoryBytes, work, outputBytes };
}

async function prepareRocBuildInternal(source, service, generalized) {
  const { app, publisher, scope, compiler, platform, host = null, isolate, builder } = service;
  const profile = generalized
    ? resolveRocPlatformProfile(service.profile)
    : ROC_PLATFORM_PROFILES["roc-web-wasm"];
  const hasHost = host !== null && host !== undefined;
  requireBuild(token(app) && token(publisher) && graphId(scope) && graphId(source), "source-identity");
  requireBuild(
    hash(isolate) && hash(builder) && hash(compiler) && graphId(platform) &&
    (profile.hostRequired ? (hasHost && graphId(host) && new Set([source, platform, host]).size === 3)
      : (hasHost ? (graphId(host) && new Set([source, platform, host]).size === 3)
        : new Set([source, platform]).size === 2)),
    "isolation-required",
  );
  // A Catalog UUID is a stable release identity, not a source path.
  // Only the service may pin a different existing application directory.
  const { sourceRoot = app } = service;
  let entry;
  if (generalized && service.entryPath !== undefined) {
    requireBuild(
      isSafeRocPath(service.entryPath) &&
      service.entryPath.endsWith(".roc") &&
      !service.entryPath.startsWith("examples/"),
      "roc-entry",
    );
    entry = service.entryPath;
  } else {
    requireBuild(typeof sourceRoot === "string" && /^[a-zA-Z0-9_-]{1,128}$/.test(sourceRoot), "roc-entry");
    entry = "apps/" + sourceRoot + "/web/main.roc";
  }
  const expectedPlatformRel = profile.platformImportPath !== null && !(generalized && service.entryPath !== undefined)
    ? profile.platformImportPath
    : computeRelativePlatformPath(entry, profile.platformPath);
  const budget = limits(service.budget);
  // Snapshot the trusted publisher declaration before any asynchronous
  // lookup. A change requires a fresh builder signature and cache key.
  const priv = service.priv === undefined ? undefined : privileges(service.priv);
  requireBuild(!priv || JSON.stringify(priv).length <= 32768, "privileges");
  const pending = new Set(hasHost ? [source, platform, host] : [source, platform]);
  const objects = new Map(), blobs = new Map(), paths = new Set(), libraries = new Set();
  const inputs = [];
  let remaining = maxSourceBytes, expires = Number.MAX_SAFE_INTEGER;
  for (const id of pending) {
    const item = await service.authorizedFile({ id, app, publisher, scope, maxBytes: remaining });
    requireBuild(item?.allowed === true && graphId(item.evidence) && positive(item.expires) &&
      item.expires > Date.now(), "dependency-denied");
    expires = Math.min(expires, item.expires);
    const { dependencies, library, evidence } = item;
    const file = structuredClone(item.file);
    requireBuild(file?.kind === "file" && positive(file.size) && file.size <= remaining &&
      item.bytes instanceof Uint8Array && item.bytes.length === file.size && descriptor(file) === id,
    "dependency-identity");
    const bytes = new Uint8Array(item.bytes);
    requireBuild(digest(bytes) === file.hash, "dependency-bytes");
    remaining -= file.size;
    const path = file.label;
    if (hasHost && id === host) {
      requireBuild(path === profile.hostPath && file.format === "bytes", "host");
    } else {
      // The owned apps share these pure package modules. Do not make
      // examples/ a general source root or allow a second platform entry.
      const world = /^examples\/roc-world\/(?:package|[A-Z][a-zA-Z0-9_]*)\.roc$/.test(path);
      if (world && id !== platform) requireBuild(service.worldModules?.get(path) === id, "world-module");
      const allowedNonPlatformPath = generalized && profile.entryMode === "any-roc"
        ? (world || (isSafeRocPath(path) && path.endsWith(".roc") && !path.startsWith("examples/")))
        : (world || /^(?:apps|packages)\/(?:[a-zA-Z0-9_-]+\/){1,12}[a-zA-Z0-9_-]+\.roc$/.test(path));
      requireBuild(file.format === "text" && (id === platform ? path === profile.platformPath : allowedNonPlatformPath), "source-path");
      const text = decode.decode(bytes);
      requireBuild(text.trim() && !text.includes("\0"), "source-text");
      if (id === source) {
        requireBuild(path === entry, "roc-entry");
        validateRocEntryHeader(text, expectedPlatformRel, profile.appExportPattern);
      }
    }
    requireBuild(!paths.has(path), "path-collision");
    paths.add(path);
    requireBuild(Array.isArray(dependencies) && dependencies.length <= 64 && dependencies.every(graphId) &&
      new Set(dependencies).size === dependencies.length, "dependencies");
    const edges = [...dependencies].sort();
    for (const dep of edges) pending.add(dep);
    requireBuild(pending.size <= maxSourceFiles, "closure-size");
    const sha = await sha256(bytes);
    // null is an explicit ordinary-file decision. A missing classification
    // is never silently downgraded. Exact platform and host IDs are mandatory.
    if (library !== null) {
      requireBuild(token(library) && libraries.size < 64 && !libraries.has(library) &&
        service.pins?.get(library) === sha, "unapproved-library");
      libraries.add(library);
    }
    inputs.push({ id, path, sha256: sha, dependencies: edges, evidence, library });
    objects.set(id, file);
    blobs.set(file.hash, bytes);
  }
  requireBuild(Date.now() < expires, "dependency-denied");
  inputs.sort((a, b) => a.path < b.path ? -1 : a.path > b.path ? 1 : 0);
  const options = profile.buildOptions(entry);
  requireBuild(Array.isArray(options) && options.every(opt => typeof opt === "string"), "roc-profile");
  const isLegacyRecipe = !generalized || (service.profile === undefined && service.entryPath === undefined);
  const recipe = isLegacyRecipe
    ? {
      schema: "id.roc.recipe/v1", app, publisher, scope, source, inputs, platform, host, abi: profile.abi, compiler,
      ...(sourceRoot === app ? {} : { sourceRoot }),
      ...(priv ? { priv } : {}),
      options,
      isolation: { isolate, builder, network: false, hostAccess: false, budget },
    }
    : {
      schema: "id.roc.recipe/v1", app, publisher, scope, source, inputs, platform, host: hasHost ? host : null,
      abi: profile.abi, profile: profile.id,
      ...(profile.outputFormat !== "wasm" ? { outputFormat: profile.outputFormat } : {}),
      compiler,
      ...(service.entryPath !== undefined ? { entryPath: entry } : (sourceRoot === app ? {} : { sourceRoot })),
      ...(priv ? { priv } : {}),
      options,
      isolation: { isolate, builder, network: false, hostAccess: false, budget },
    };
  const key = await sha256(utf8.encode(JSON.stringify(recipe)));
  return { recipe, key, expires, objects, blobs };
}

// Only exact file IDs enter this API. The authorization adapter supplies
// the verified binding/custody decision, dependency edges and privilege
// classification for each file. No upload can supply any of those decisions.
export async function prepareRocBuild(source, service) {
  const generalized = service?.profile !== undefined || service?.entryPath !== undefined;
  return prepareRocBuildInternal(source, service, generalized);
}

// Generalized Roc application build planner supporting arbitrary confined entry
// layouts and registered or service-validated platform profiles.
export async function prepareRocAppBuild(source, service) {
  return prepareRocBuildInternal(source, service, true);
}

// Pure deterministic source-plan builder for public live-runtime uploads before
// isolated builder execution. Never spawns any compiler or host process.
export async function createRocSourcePlan({ files, entry = null, profile = null, service = null, app = "roc-app" } = {}) {
  const resolvedProfile = resolveRocPlatformProfile(profile ?? service?.profile ?? "roc-web-wasm");
  requireBuild(token(app), "source-identity");
  let entries;
  if (Array.isArray(files)) {
    entries = files.map(item => ({
      path: item?.path,
      content: item?.content,
      bytes: item?.bytes,
      base64: item?.base64,
    }));
  } else if (files && typeof files === "object" && !ArrayBuffer.isView(files)) {
    entries = Object.entries(files).map(([path, value]) => ({
      path,
      content: typeof value === "string" ? value : undefined,
      bytes: value instanceof Uint8Array ? value : undefined,
    }));
  } else {
    throw Error("source-files");
  }
  requireBuild(entries.length >= 1 && entries.length <= maxSourceFiles, "closure-size");

  const seenPaths = new Set();
  const normalized = [];
  let totalBytes = 0;
  for (const item of entries) {
    requireBuild(isSafeRocPath(item.path), "source-path");
    requireBuild(!seenPaths.has(item.path), "path-collision");
    seenPaths.add(item.path);
    let bytes;
    if (item.bytes instanceof Uint8Array) {
      bytes = new Uint8Array(item.bytes);
    } else if (typeof item.content === "string") {
      bytes = utf8.encode(item.content);
    } else if (typeof item.base64 === "string") {
      const bin = atob(item.base64);
      bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i += 1) bytes[i] = bin.charCodeAt(i);
    } else {
      throw Error("source-text");
    }
    requireBuild(bytes.length > 0, "source-text");
    totalBytes += bytes.length;
    requireBuild(totalBytes <= maxSourceBytes, "closure-size");
    let text = null;
    if (item.path.endsWith(".roc")) {
      text = decode.decode(bytes);
      requireBuild(text.trim().length > 0 && !text.includes("\0"), "source-text");
    }
    normalized.push({
      path: item.path,
      bytes,
      text,
      sizeBytes: bytes.length,
      blake3: digest(bytes),
      sha256: await sha256(bytes),
    });
  }
  normalized.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));

  let resolvedEntry = entry;
  if (resolvedEntry === null || resolvedEntry === undefined) {
    const appCandidate = normalized.find(f => f.text !== null && /^\s*(?:#[^\n]*\n\s*)*app\s*\[/.test(f.text));
    resolvedEntry = appCandidate ? appCandidate.path : normalized.find(f => f.path.endsWith(".roc"))?.path;
  }
  requireBuild(
    typeof resolvedEntry === "string" &&
    isSafeRocPath(resolvedEntry) &&
    resolvedEntry.endsWith(".roc") &&
    !resolvedEntry.startsWith("examples/"),
    "roc-entry",
  );
  const entryFile = normalized.find(f => f.path === resolvedEntry);
  requireBuild(entryFile && entryFile.text !== null, "roc-entry");

  const expectedRel = computeRelativePlatformPath(resolvedEntry, resolvedProfile.platformPath);
  const headerRe = /^\s*(?:#[^\n]*\n\s*)*app\s*\[\s*([a-zA-Z_][a-zA-Z0-9_]*(?:\s*,\s*[a-zA-Z_][a-zA-Z0-9_]*)*)\s*\]\s*\{\s*pf\s*:\s*platform\s*"([^"]+)"\s*([^\{\}]*)\}/;
  const match = headerRe.exec(entryFile.text);
  requireBuild(
    match &&
    !/[\x00-\x1f\x7f\\]/.test(match[2]) &&
    /^(?:,\s*(?!pf\s*:)[a-z][a-zA-Z0-9_]*\s*:\s*"[a-zA-Z0-9_./-]+\.roc"\s*)*,?\s*$/.test(match[3]),
    "roc-entry",
  );
  if (resolvedProfile.entryMode === "apps-web" && match[2] !== resolvedProfile.platformImportPath && match[2] !== expectedRel) {
    throw Error("roc-entry");
  }

  const planFiles = normalized.map(({ path, sizeBytes, blake3, sha256: sha }) => ({
    path,
    sizeBytes,
    blake3,
    sha256: sha,
  }));
  const body = {
    schema: sourcePlanSchema,
    app,
    profile: resolvedProfile.id,
    abi: resolvedProfile.abi,
    target: resolvedProfile.target,
    outputFormat: resolvedProfile.outputFormat,
    platformPath: resolvedProfile.platformPath,
    entry: resolvedEntry,
    files: planFiles,
    options: resolvedProfile.buildOptions(resolvedEntry),
    isolation: { network: false, hostAccess: false },
  };
  const planKey = await sha256(utf8.encode(JSON.stringify(body)));
  return { ...body, planKey };
}

function asset(format, label, bytes) {
  const file = { kind: "file", format, label, hash: digest(bytes), size: bytes.length, sources: [] };
  return { id: descriptor(file), file, bytes };
}

// Signed by the isolated builder, never by the submitting developer or the
// admission service. The builder must enforce every limit independently.
export async function buildStatement(recipe, bytes, at, counters) {
  const expectsWasm = recipe.outputFormat !== "bytes";
  requireBuild(positive(at) && at <= Date.now() && bytes instanceof Uint8Array &&
    bytes.length >= (expectsWasm ? 8 : 1) && bytes.length <= recipe.isolation.budget.outputBytes, "build-output");
  const used = limits(counters);
  for (const [key, value] of Object.entries(used))
    requireBuild(value <= recipe.isolation.budget[key], "build-budget");
  requireBuild(used.outputBytes >= bytes.length &&
    (!expectsWasm || [0,97,115,109,1,0,0,0].every((byte, index) => bytes[index] === byte)), "build-output");
  const result = asset("bytes", outputLabel, bytes);
  return JSON.stringify({ schema: buildLabel, recipe, at, used,
    result: { id: result.id, sha256: await sha256(bytes), size: bytes.length } });
}

async function verify(plan, proof) {
  const { record, signature } = proof;
  requireBuild(typeof record === "string" && record.length <= maxEvidence &&
    typeof signature === "string" && /^[0-9a-f]{128}$/.test(signature) &&
    proof.bytes instanceof Uint8Array && proof.bytes.length <= plan.recipe.isolation.budget.outputBytes,
  "builder-proof");
  const bytes = new Uint8Array(proof.bytes);
  const builder = await crypto.subtle.importKey("raw", unhex(plan.recipe.isolation.builder),
    "Ed25519", false, ["verify"]);
  requireBuild(await crypto.subtle.verify("Ed25519", builder, unhex(signature), utf8.encode(record)), "builder-proof");
  const { at, used, result } = JSON.parse(record);
  requireBuild(record === await buildStatement(plan.recipe, bytes, at, used), "build-mismatch");
  const evidence = asset("record", buildLabel, utf8.encode(JSON.stringify({ record, signature })));
  requireBuild(evidence.bytes.length <= maxEvidence, "build-evidence");
  return { evidence, wasm: asset("bytes", outputLabel, bytes), buildSha256: result.sha256 };
}

async function readArchive(plan, object) {
  requireBuild(object && positive(object.size) && object.size <= MAX_PACK, "build-archive");
  const raw = new Uint8Array(await object.arrayBuffer());
  requireBuild(raw.length === object.size, "build-archive");
  const { objects, blobs } = unpack(raw);
  requireBuild(objects.size === plan.objects.size + 2 &&
    [...plan.objects.keys()].every(id => objects.has(id)), "build-archive");
  const find = label => [...objects.values()].find(file => file.label === label);
  const record = find(buildLabel), output = find(outputLabel);
  requireBuild(record?.size <= maxEvidence && output?.size <= plan.recipe.isolation.budget.outputBytes, "build-archive");
  const proof = JSON.parse(decode.decode(blobs.get(record.hash)));
  const verified = await verify(plan, { record: proof.record, signature: proof.signature, bytes: blobs.get(output.hash) });
  requireBuild(objects.has(verified.evidence.id) && objects.has(verified.wasm.id), "build-archive");
  const file = objects.get(plan.recipe.source);
  return { ...verified, entry: { id: plan.recipe.source, file, bytes: blobs.get(file.hash) } };
}

// The bucket must be private. Every hit repeats the entire authorization
// walk and verifies the immutable graph pack and builder signature. Missing
// proof never falls through to the host's compiler or a catalog build script.
export async function admitRocBuild(source, service, proof) {
  return (await verifiedBuild(source, service, proof)).packet;
}

// Builder side only. A cache-only opening never compiles or accepts
// caller-supplied results. Project only the same verified pack's entry,
// result and signed evidence. Other input files stay in private storage.
export async function reopenRocBuild(source, service) {
  return verifiedBuild(source, service);
}

// Builder-only probe. A missing object is a value, never an error string.
// Return no file or signing material on a miss. On a hit use the identical
// verification, status check and fresh admission as an ordinary reopening.
export async function lookupRocBuild(source, service) {
  const { packet, miss } = await verifiedBuild(source, service, undefined, true);
  return miss ? { miss } : { packet };
}

async function verifiedBuild(source, service, proof, probe = false) {
  const plan = await prepareRocBuild(source, service);
  const key = "private-roc-builds/v1/" + plan.key;
  const { archive } = service;
  const candidate = proof === undefined ? null : await verify(plan, proof);
  let stored = await archive.get(key);
  if (stored == null) {
    if (probe) {
      requireBuild(Date.now() < plan.expires, "dependency-denied");
      return { miss: { key: plan.key, expires: plan.expires } };
    }
    requireBuild(candidate, "isolated-build-required");
    const objects = new Map(plan.objects), blobs = new Map(plan.blobs);
    for (const { id, file, bytes } of [candidate.wasm, candidate.evidence]) {
      objects.set(id, file);
      blobs.set(file.hash, bytes);
    }
    requireBuild(Date.now() < plan.expires, "dependency-denied");
    await archive.put(key, pack({ objects, blobs }, true), { onlyIf: { etagDoesNotMatch: "*" } });
    stored = await archive.get(key);
  }
  const { evidence, wasm, entry, buildSha256 } = await readArchive(plan, stored);
  requireBuild(!candidate || candidate.wasm.id === wasm.id, "non-reproducible-build");
  const { app, publisher, scope, compiler, inputs, abi: recipeAbi } = plan.recipe;
  requireBuild(await service.status({ app, publisher, scope, build: evidence.id, result: wasm.id }) === "active",
    "build-inactive");
  const expires = Math.min(plan.expires, Date.now() + 60_000);
  requireBuild(expires > Date.now(), "dependency-denied");
  const libraries = inputs.filter(item => item.library !== null).map(item => ({ id: item.library, sha256: item.sha256 }));
  const record = JSON.stringify({
    schema: "id.roc.admission/v1", app, publisher, expires, abi: recipeAbi, route: "service-roc", buildSha256,
    source: inputs.find(item => item.id === source).sha256, compiler, build: evidence.id.split(".").at(-1),
    libraries, priv: plan.recipe.priv ?? { askedFor: [], canAskFor: [], noAdditional: true },
  });
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", service.admissionKey, utf8.encode(record)));
  const packet = { bytes: wasm.bytes, record, signature, build: evidence.id, artifact: wasm.id };
  return { packet, wasm, evidence, entry };
}
