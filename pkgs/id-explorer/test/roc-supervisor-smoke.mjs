// Explicit Fleet integration target. Requires the pinned static Linux compiler
// and the trusted, prebuilt wasm32 platform host. Owned fixtures only.
// ROC [--submit | --review | --first | --preview | --group-preview | --save-receipt FILE | --check-receipt FILE SHA256], absolute paths only.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { isAbsolute } from "node:path";
import { mkdtemp, readFile, readdir, rm } from "node:fs/promises";
import { descriptor, digest } from "../graph/pack.mjs";
import { rocReleaseArchive } from "../src/roc-release-archive.mjs";
import { fixtureArchive, installRebuild, loadReceipt, receipt, saveReceipt } from "./roc-supervisor-reproduction.mjs";
import { checklistPublication, replayRebuild } from "./roc-supervisor-release.mjs";
import { archiveFixture } from "./roc-archive-fixture.mjs";
import { previewRocEntry, submitRocEntry, reopenSubmittedRoc } from "../scripts/roc-submission.mjs";
import { buildOrReuseAuthorized } from "../scripts/roc-builder.mjs";

const [compiler, mode, file, pin] = process.argv.slice(2);
const previewing = mode === "--preview";
const submitted = mode === "--review" || mode === "--submit" || mode === "--first" || previewing;
const absolute = path => typeof path === "string" && isAbsolute(path);
if (!absolute(compiler) || !(process.argv.length === 3 ||
    ((submitted || mode === "--group-preview") && process.argv.length === 4) ||
    (mode === "--save-receipt" && absolute(file) && process.argv.length === 5) ||
    (mode === "--check-receipt" && absolute(file) && /^[a-f0-9]{64}$/.test(pin) && process.argv.length === 6))) {
  console.error("Usage: node test/roc-supervisor-smoke.mjs ROC [--submit | --review | --first | --preview | --group-preview | --save-receipt FILE | --check-receipt FILE SHA256]");
  process.exit(2);
}
const previous = mode === "--check-receipt" ? await loadReceipt(file, pin) : null;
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
const pins = {
  compiler: sha(await readFile(compiler)),
  isolate: sha(await readFile(new URL("../scripts/roc-supervisor.py", import.meta.url))),
};
const dir = submitted ? await mkdtemp("/tmp/roc-archive-") : null;
let publication;
try {
  if (mode === "--group-preview") {
    const { verifyGroupPreview } = await import("./roc-group-browser.mjs");
    const { bytes, file, ...decision } = inputs.get(source);
    inputs.delete(source);
    const pin = Buffer.from(await crypto.subtle.exportKey("raw", builder.publicKey)).toString("hex");
    await verifyGroupPreview({
      entry: { source, file, bytes, decision }, key: admission.publicKey, runner: { compiler, signingKey: builder.privateKey },
      service: (app, publisher) => makeService({ app, publisher, builder: pin }, new Map()),
    });
  } else {
    publication = await checklistPublication(inputs.get(source).bytes, submitted, mode === "--first" || previewing,
      dir ? dir + "/owned.sqlite" : undefined);
    await compileAndReplay();
  }
} finally {
  publication?.close();
  if (dir) await rm(dir, { recursive: true, force: true });
}

function makeService({ app, publisher, builder }, cache) {
  const scope = digest(new TextEncoder().encode(JSON.stringify([app, publisher, source])));
  const inScope = request => request.app === app && request.publisher === publisher && request.scope === scope;
  return {
    app, publisher, scope, sourceRoot: "checklist",
    // Declarations must survive compilation, the archive and named lookup.
    // No grant is supplied to the offline demo or the connected probe.
    priv: { askedFor: [{ op: "time.tick", maxUses: 1 }],
      canAskFor: [{ op: "graph.get", ref: digest(new TextEncoder().encode("public fixture")),
        namespace: "examples", path: "checklist/**", maxUses: 2 }], noAdditional: false },
    host, platform, worldModules, admissionKey: admission.privateKey,
    ...pins, builder,
    budget: { timeMs: 60000, memoryBytes: 8 * 2 ** 30, work: 50000, outputBytes: 8 << 20 },
    authorizedFile: request => inScope(request) ? inputs.get(request.id) : null,
    status: request => inScope(request) ? "active" : "revoked",
    archive: fixtureArchive(cache),
  };
}

async function compileAndReplay() {
  const cache = new Map();
  const service = makeService({ app: publication.app, publisher: publication.publisher,
    builder: Buffer.from(await crypto.subtle.exportKey("raw", builder.publicKey)).toString("hex") }, cache);
  const runner = { compiler, signingKey: builder.privateKey };
  console.log("Owned build inputs", inputs.size, service.compiler, service.isolate);
  let ledger, publisherHost, publishUpdate;
  let build = runner => buildOrReuseAuthorized(source, service, runner);
  if (submitted) {
    const { file, bytes, ...decision } = inputs.get(source);
    inputs.delete(source);
    const { origin, cookie, ...host } = publication.upload;
    ledger = await archiveFixture(host.storage, host.accounts.namespaces, { publisher: publication.publisher });
    delete service.archive;
    const profile = { ...service, authorizeEntry(grant) {
      assert.equal(grant.actor, publication.publisher);
      assert.equal(grant.id, source);
      assert.deepEqual(grant.file, file);
      return decision;
    } };
    publisherHost = { profile, storage: host.storage, catalog: host.catalog };
    const submit = previewing ? previewRocEntry : submitRocEntry;
    const upload = () => new Request(origin + "/owned", {
      method: "POST", headers: { origin, cookie, "content-type": "text/plain",
        "content-length": String(bytes.length) }, body: bytes,
    });
    const privateHost = () => ({ origin, ...host, profile, archives: ledger.open() });
    build = runner => submit(upload(), privateHost(), runner);
    if (mode === "--review") publishUpdate = async packet => {
      const { verifyReviewedUpdate } = await import("./roc-review-browser.mjs");
      return verifyReviewedUpdate({ upload, host: privateHost(), packet, key: admission.publicKey });
    };
  }
  if (previewing) {
    const { verifyAuthorPreview } = await import("./roc-author-browser.mjs");
    const preview = await build(runner);
    assert.equal(cache.size, 0);
    await verifyAuthorPreview(preview, admission.publicKey, publication.upload);
    const { usage, accountUsage, rate } = ledger.report();
    assert.ok(usage.storedBytes > 0);
    assert.equal(usage.storedBytes, accountUsage.storedBytes);
    assert.equal(rate.uploads, 1);
    return;
  }
  const { packet: built, candidate: proof, cacheHit } = await build(runner);
  assert.equal(cacheHit, false);
  console.log("Isolated compiler", JSON.parse(proof.record).used, "sha256", sha(proof.bytes));
  // A valid authorized reuse needs no Linux compiler or signing key.
  if (submitted) publisherHost.storage.reopen();
  const reused = await build();
  if (submitted) {
    assert.equal(reused.source, source);
    assert.notEqual(JSON.parse(proof.record).recipe.scope, service.scope);
    console.log("Authenticated publisher entry", source);
  }
  assert.equal(reused.cacheHit, true);
  assert.equal("candidate" in reused, false);
  const hit = reused.packet;
  console.log("Private builder cold miss and authorized warm hit", hit.build);
  assert.equal(hit.build, built.build);
  assert.deepEqual(JSON.parse(proof.record).recipe.priv, service.priv);
  assert.deepEqual(JSON.parse(built.record).priv, service.priv);
  assert.deepEqual(JSON.parse(hit.record).priv, service.priv);
  assert.deepEqual(hit.bytes, proof.bytes);
  if (submitted) {
    assert.equal(cache.size, 0);
    const { key } = reused.reference;
    const { app, publisher, scope } = JSON.parse(proof.record).recipe;
    const stored = ledger.open().bind({ actor: publisher, app, publisher, scope, source }).get(key);
    const bytes = new Uint8Array(stored.arrayBuffer());
    const { usage, accountUsage, rate } = ledger.report();
    assert.equal(usage.storedBytes, bytes.length);
    assert.deepEqual(usage, accountUsage);
    assert.equal(usage.egressBytes, 0);
    assert.equal(rate.uploads, 1);
    assert.equal(ledger.meter.report().series.storage.at(-1).storedBytes, bytes.length);
    // The Map is only a diagnostic copy for the existing receipt checks.
    cache.set(key, bytes);
    console.log("Durable private archive after SQLite reopen", bytes.length, "uploads", rate.uploads);
  }
  assert.equal(cache.size, 1);
  if (mode === "--first") assert.equal(typeof reused.publishFirst, "function");
  else assert.equal(reused.publishFirst, undefined);
  const { demo, manifest } = await publication.verify({ source, hit, proof, publishUpdate, publishFirst: reused.publishFirst, archive: cache.values().next().value,
    authority: admission.publicKey, openArchive: submitted ? access => {
      publisherHost.storage.reopen();
      return reopenSubmittedRoc(JSON.parse(JSON.stringify(reused.reference)),
        { ...publisherHost, archives: ledger.open() }, access);
    } : access => rocReleaseArchive(source, service, access) });
  const fresh = receipt({ proof, cache, hit });
  console.log("Checklist compiler inputs", fresh.inputs, fresh.host, fresh.count);
  console.log("Checklist authorized build", fresh.key, fresh.archive, fresh.result);
  if (mode === "--save-receipt") await saveReceipt(file, { ...fresh, manifest,
    demo: { id: demo.id, script: Buffer.from(demo.bytes).toString("base64") } });
  if (previous) {
    const installed = await installRebuild({ source, makeService, fresh, proof, previous });
    await replayRebuild({ hit: installed, source, authority: admission.publicKey, previous });
  }
}
