// Explicit Fleet integration target. Requires the pinned static Linux compiler
// and the trusted, prebuilt wasm32 platform host. Never scans an upload.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile, readdir } from "node:fs/promises";
import { descriptor, digest } from "../graph/pack.mjs";
import { rocReleaseArchive } from "../src/roc-release-archive.mjs";
import { checklistPublication } from "./roc-supervisor-release.mjs";
import { compileAuthorized } from "../scripts/roc-builder.mjs";
import { admitRocBuild } from "../src/roc-build.mjs";

const compiler = process.argv[2];
assert.ok(compiler && process.argv.length === 3, "supply the pinned static Roc executable");
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const builder = await pair(), admission = await pair();
const base = new URL("../../id/", import.meta.url);
const inputs = new Map(), worldModules = new Map();
const expires = Date.now() + 180_000;
async function add(path, dependencies = []) {
  const bytes = new Uint8Array(await readFile(new URL(path, base)));
  const file = { kind: "file", label: path, format: path.endsWith(".roc") ? "text" : "bytes",
    hash: digest(bytes), size: bytes.length, sources: [] };
  const id = descriptor(file);
  inputs.set(id, { file, bytes, dependencies, expires, library: null, allowed: true, evidence: digest(bytes) });
  if (path.startsWith("examples/roc-world/")) worldModules.set(path, id);
  return id;
}
async function modules(dir, entry, deps = []) {
  const paths = (await readdir(new URL(dir + "/", base))).filter(name =>
    /^[A-Z][a-zA-Z0-9_]*\.roc$/.test(name)).sort();
  const files = await Promise.all(paths.map(name => add(dir + "/" + name)));
  return add(dir + "/" + entry, [...deps, ...files]);
}
const platform = await add("examples/roc-web-wasm/platform.roc");
const host = await add("examples/roc-web-wasm/targets/wasm32/host.wasm");
const core = await modules("apps/checklist/core", "main.roc", [
  await modules("examples/roc-world", "package.roc"),
  await modules("packages/id-calendar-recurrence", "package.roc"),
  await modules("packages/id-sync", "package.roc"),
]);
const source = await add("apps/checklist/web/main.roc", [core, platform]);
const publication = await checklistPublication(inputs.get(source).bytes);
try {
  await compileAndReplay();
} finally {
  publication.close();
}

async function compileAndReplay() {
  const cache = new Map();
  const { app, publisher } = publication;
  const scope = digest(new TextEncoder().encode(JSON.stringify([app, publisher, source])));
  const inScope = request => request.app === app && request.publisher === publisher && request.scope === scope;
  const service = {
    app, publisher, scope, sourceRoot: "checklist",
    // Declarations must survive compilation, the archive and named lookup.
    // No grant is supplied to the offline demo or the connected probe.
    priv: { askedFor: [{ op: "time.tick", maxUses: 1 }],
      canAskFor: [{ op: "graph.get", ref: digest(new TextEncoder().encode("public fixture")),
        namespace: "examples", path: "checklist/**", maxUses: 2 }], noAdditional: false },
    host, platform, worldModules, admissionKey: admission.privateKey,
    compiler: sha(await readFile(compiler)),
    builder: Buffer.from(await crypto.subtle.exportKey("raw", builder.publicKey)).toString("hex"),
    isolate: sha(await readFile(new URL("../scripts/roc-supervisor.py", import.meta.url))),
    budget: { timeMs: 60000, memoryBytes: 8 * 2 ** 30, work: 50000, outputBytes: 8 << 20 },
    authorizedFile: request => inScope(request) ? inputs.get(request.id) : null,
    status: request => inScope(request) ? "active" : "revoked",
    archive: {
      get(key) {
        const bytes = cache.get(key);
        return bytes && { size: bytes.length, arrayBuffer: () => bytes.slice().buffer };
      },
      put(key, bytes, options) {
        assert.equal(options.onlyIf.etagDoesNotMatch, "*");
        if (!cache.has(key)) cache.set(key, bytes.slice());
      },
    },
  };
  const runner = { compiler, signingKey: builder.privateKey };
  console.log("Owned build inputs", inputs.size, service.compiler, service.isolate);
  const proof = await compileAuthorized(source, service, runner);
  console.log("Isolated compiler", JSON.parse(proof.record).used, "sha256", sha(proof.bytes));
  const built = await admitRocBuild(source, service, proof);
  const hit = await admitRocBuild(source, service);
  assert.equal(hit.build, built.build);
  assert.deepEqual(JSON.parse(proof.record).recipe.priv, service.priv);
  assert.deepEqual(JSON.parse(built.record).priv, service.priv);
  assert.deepEqual(JSON.parse(hit.record).priv, service.priv);
  assert.deepEqual(hit.bytes, proof.bytes);
  assert.equal(cache.size, 1);
  await publication.verify({ source, hit, proof, archive: cache.values().next().value,
    authority: admission.publicKey, openArchive: access => rocReleaseArchive(source, service, access) });
  assert.equal(cache.size, 1);
}
