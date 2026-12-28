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
const unhex = text => Uint8Array.from(text.match(/../g), byte => parseInt(byte, 16));
const positive = value => Number.isSafeInteger(value) && value > 0;
const abi = "id.roc-web-wasm/v1";
const platformPath = "examples/roc-web-wasm/platform.roc";
const hostPath = "examples/roc-web-wasm/targets/wasm32/host.wasm";
const buildLabel = "id.roc.build/v1";
const outputLabel = "id.roc.result/v1";
const maxEvidence = 1 << 20;

function requireBuild(ok, reason) {
  if (!ok) throw Error(reason);
}

function limits({ timeMs, memoryBytes, work, outputBytes } = {}) {
  requireBuild([timeMs, memoryBytes, work, outputBytes].every(positive) && outputBytes <= (8 << 20), "build-budget");
  return { timeMs, memoryBytes, work, outputBytes };
}

// Only exact file IDs enter this API. The authorization adapter supplies
// the verified binding/custody decision, dependency edges and privilege
// classification for each file. No upload can supply any of those decisions.
export async function prepareRocBuild(source, service) {
  const { app, publisher, scope, compiler, platform, host, isolate, builder } = service;
  requireBuild(token(app) && token(publisher) && graphId(scope) && graphId(source), "source-identity");
  requireBuild(hash(isolate) && hash(builder) && hash(compiler) && graphId(platform) && graphId(host) &&
    new Set([source, platform, host]).size === 3, "isolation-required");
  // A Catalog UUID is a stable release identity, not a source path.
  // Only the service may pin a different existing application directory.
  const { sourceRoot = app } = service;
  requireBuild(typeof sourceRoot === "string" && /^[a-zA-Z0-9_-]{1,128}$/.test(sourceRoot), "roc-entry");
  const entry = "apps/" + sourceRoot + "/web/main.roc";
  const budget = limits(service.budget);
  // Snapshot the trusted publisher declaration before any asynchronous
  // lookup. A change requires a fresh builder signature and cache key.
  const priv = service.priv === undefined ? undefined : privileges(service.priv);
  requireBuild(!priv || JSON.stringify(priv).length <= 32768, "privileges");
  const pending = new Set([source, platform, host]);
  const objects = new Map(), blobs = new Map(), paths = new Set(), libraries = new Set();
  const inputs = [];
  let remaining = 6 << 20, expires = Number.MAX_SAFE_INTEGER;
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
    if (id === host) {
      requireBuild(path === hostPath && file.format === "bytes", "host");
    } else {
      // The owned apps share these pure package modules. Do not make
      // examples/ a general source root or allow a second platform entry.
      const world = /^examples\/roc-world\/(?:package|[A-Z][a-zA-Z0-9_]*)\.roc$/.test(path);
      if (world) requireBuild(service.worldModules?.get(path) === id, "world-module");
      requireBuild(file.format === "text" && (id === platform ? path === platformPath :
        world || /^(?:apps|packages)\/(?:[a-zA-Z0-9_-]+\/){1,12}[a-zA-Z0-9_-]+\.roc$/.test(path)), "source-path");
      const text = decode.decode(bytes);
      requireBuild(text.trim() && !text.includes("\0"), "source-text");
      if (id === source) {
        requireBuild(path === entry, "roc-entry");
        // Restrict the initial web profile to the owned platform binding.
        // A comment, a package string or merely staging the platform cannot
        // cause an unrelated entry to receive a platform attestation.
        const header = /^\s*(?:#[^\n]*\n\s*)*app\s*\[\s*program\s*\]\s*\{\s*pf\s*:\s*platform\s*"([^"]+)"\s*([^\{\}]*)\}/.exec(text);
        requireBuild(header && header[1] === "../../../" + platformPath &&
          /^(?:,\s*(?!pf\s*:)[a-z][a-zA-Z0-9_]*\s*:\s*"[a-zA-Z0-9_./-]+\.roc"\s*)*,?\s*$/.test(header[2]),
        "roc-entry");
      }
    }
    requireBuild(!paths.has(path), "path-collision");
    paths.add(path);
    requireBuild(Array.isArray(dependencies) && dependencies.length <= 64 && dependencies.every(graphId) &&
      new Set(dependencies).size === dependencies.length, "dependencies");
    const edges = [...dependencies].sort();
    for (const dep of edges) pending.add(dep);
    requireBuild(pending.size <= 128, "closure-size");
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
  const recipe = {
    schema: "id.roc.recipe/v1", app, publisher, scope, source, inputs, platform, host, abi, compiler,
    ...(sourceRoot === app ? {} : { sourceRoot }),
    ...(priv ? { priv } : {}),
    options: ["build", "--no-cache", "--jobs=1", entry, "--target=wasm32", "--wasm-memory=8454144",
      "--output=/scratch/result.wasm"],
    isolation: { isolate, builder, network: false, hostAccess: false, budget },
  };
  const key = await sha256(utf8.encode(JSON.stringify(recipe)));
  return { recipe, key, expires, objects, blobs };
}

function asset(format, label, bytes) {
  const file = { kind: "file", format, label, hash: digest(bytes), size: bytes.length, sources: [] };
  return { id: descriptor(file), file, bytes };
}

// Signed by the isolated builder, never by the submitting developer or the
// admission service. The builder must enforce every limit independently.
export async function buildStatement(recipe, bytes, at, counters) {
  requireBuild(positive(at) && at <= Date.now() && bytes instanceof Uint8Array &&
    bytes.length >= 8 && bytes.length <= recipe.isolation.budget.outputBytes, "build-output");
  const used = limits(counters);
  for (const [key, value] of Object.entries(used))
    requireBuild(value <= recipe.isolation.budget[key], "build-budget");
  requireBuild(used.outputBytes >= bytes.length &&
    [0,97,115,109,1,0,0,0].every((byte, index) => bytes[index] === byte), "build-output");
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
  const { app, publisher, scope, compiler, inputs } = plan.recipe;
  requireBuild(await service.status({ app, publisher, scope, build: evidence.id, result: wasm.id }) === "active",
    "build-inactive");
  const expires = Math.min(plan.expires, Date.now() + 60_000);
  requireBuild(expires > Date.now(), "dependency-denied");
  const libraries = inputs.filter(item => item.library !== null).map(item => ({ id: item.library, sha256: item.sha256 }));
  const record = JSON.stringify({
    schema: "id.roc.admission/v1", app, publisher, expires, abi, route: "service-roc", buildSha256,
    source: inputs.find(item => item.id === source).sha256, compiler, build: evidence.id.split(".").at(-1),
    libraries, priv: plan.recipe.priv ?? { askedFor: [], canAskFor: [], noAdditional: true },
  });
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", service.admissionKey, utf8.encode(record)));
  const packet = { bytes: wasm.bytes, record, signature, build: evidence.id, artifact: wasm.id };
  return { packet, wasm, evidence, entry };
}
