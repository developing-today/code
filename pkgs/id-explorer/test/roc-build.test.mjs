import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { rocReleaseArchive } from "../src/roc-release-archive.mjs";
import { Worker } from "node:worker_threads";
import { descriptor, digest, unpack } from "../graph/pack.mjs";
import { buildOrReuseAuthorized } from "../scripts/roc-builder.mjs";
import { runIsolated } from "../player/isolation/sandbox.mjs";
import {
  ROC_PLATFORM_PROFILES,
  admitRocBuild,
  buildStatement,
  createRocSourcePlan,
  isSafeRocPath,
  prepareRocAppBuild,
  prepareRocBuild,
  resolveRocPlatformProfile,
} from "../src/roc-build.mjs";
import { compilerInputs, fixtureArchive, installRebuild, receipt } from "./roc-supervisor-reproduction.mjs";
import { fixture } from "./roc-build-fixture.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const encode = text => new TextEncoder().encode(text);
const hex = buffer => Buffer.from(buffer).toString("hex");
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);

test("a connected build projection reauthorizes the cache and separates source, proof and artifact", async () => {
  const { source, service, files, cache, privileged, attest, wasm } = await fixture();
  const signal = new AbortController().signal;
  const reader = "reader";
  let allow = true, text = false, proof = false;
  const publication = {
    allowed: (who, row) => who === reader && row.source === source && row.app === service.app && allow,
    sourceAllowed: () => text,
    evidenceAllowed: () => proof,
    read: (_, id) => files.get(id),
    status: () => "active",
  };
  const open = () => rocReleaseArchive(source, service, publication);
  await assert.rejects(open(), /isolated-build-required/);
  const hit = await admitRocBuild(source, service, await attest());
  const archive = await open();
  assert.equal(cache.size, 1);
  assert.deepEqual(Object.keys(archive).sort(), ["admission", "buildEvidence", "read", "status"]);
  assert.equal(await archive.read("other", hit.artifact, signal), null);
  assert.equal(await archive.read(reader, privileged, signal), null);
  assert.equal(await archive.read(reader, hit.build, signal), null);
  assert.equal(archive.buildEvidence(reader, hit.build, signal), null);
  assert.deepEqual(await archive.read(reader, source, signal), { status: "denied" });
  const packet = archive.admission(reader, hit.artifact, signal);
  assert.deepEqual(Object.keys(packet).sort(), ["record", "signature"]);
  packet.signature.fill(0);
  assert.notDeepEqual(archive.admission(reader, hit.artifact, signal).signature, packet.signature);
  (await archive.read(reader, hit.artifact, signal)).bytes.fill(0);
  assert.deepEqual((await archive.read(reader, hit.artifact, signal)).bytes, wasm);
  proof = true;
  assert.equal(descriptor(archive.buildEvidence(reader, hit.build, signal).file), hit.build);
  assert.deepEqual(await archive.read(reader, source, signal), { status: "denied" });
  text = true;
  assert.deepEqual((await archive.read(reader, source, signal)).bytes, new Uint8Array(files.get(source).bytes));
  const status = () => archive.status(reader, service.app, sha(wasm), signal, packet.record);
  assert.equal(await status(), "active");
  publication.status = async () => { allow = false; return "active"; };
  assert.equal(await status(), "revoked");
  assert.equal(archive.admission(reader, hit.artifact, signal), null);
  assert.equal(archive.buildEvidence(reader, hit.build, signal), null);
  files.get(privileged).allowed = false;
  await assert.rejects(open(), /dependency-denied/);
  files.get(privileged).allowed = true;
  const stored = cache.values().next().value;
  stored[stored.length - 1] ^= 1;
  await assert.rejects(open(), /damaged content/);
});

test("oracle: the entire authorized graph closure precedes cache lookup and compile handoff", async () => {
  const { source, service, files, file, lookups, visits, privileged, dep } = await fixture();
  await assert.rejects(admitRocBuild(source, { ...service, isolate: null }), /isolation-required/);
  await assert.rejects(admitRocBuild(source, service), /isolated-build-required/);
  assert.equal(lookups.length, 1);
  assert.equal(visits.length, files.size);
  assert.deepEqual(new Set(visits), new Set(files.keys()));
  const invoke = () => admitRocBuild(source, service);
  const original = files.get(privileged);
  files.delete(privileged);
  await assert.rejects(invoke(), /dependency-denied/);
  files.set(privileged, { ...original, allowed: false });
  await assert.rejects(invoke(), /dependency-denied/);
  files.set(privileged, { ...original, library: undefined });
  await assert.rejects(invoke(), /unapproved-library/);
  files.set(privileged, { ...original, bytes: original.bytes.map(byte => byte ^ 1) });
  await assert.rejects(invoke(), /dependency-bytes/);
  files.set(privileged, original);
  files.get(dep).dependencies = [file("packages/clock/main.roc", "package [Changed] {}", [], "clock")];
  await assert.rejects(invoke(), /unapproved-library/);
  files.get(dep).dependencies = [file("packages/../outside.roc", "package [Outside] {}")];
  await assert.rejects(invoke(), /source-path/);
  files.get(dep).dependencies = [file("apps/checklist/web/main.roc", "other")];
  await assert.rejects(invoke(), /path-collision/);
  assert.equal(lookups.length, 1);
});

test("oracle: staging the platform does not authorize another platform declaration", async () => {
  for (const entry of [
    'app [program] { pf: platform "../other.roc" }',
    '# pf: platform "../../../examples/roc-web-wasm/platform.roc"\napp [program] {}',
    'app [program] { pf: platform "../../../examples/roc-web-wasm/platform.roc", alt: platform "x.roc" }',
  ]) {
    const { service, file } = await fixture();
    const source = file("apps/checklist/web/main.roc", entry, [service.platform]);
    await assert.rejects(prepareRocBuild(source, service), /roc-entry/);
  }
});

test("oracle: Checklist shared Roc World sources must match exact service pins", async () => {
  const { service, source, file, files } = await fixture();
  const owned = path => readFile(new URL("../../id/" + path, import.meta.url));
  const path = "examples/roc-world/package.roc";
  const world = file(path, await owned(path));
  const core = "apps/checklist/core/main.roc";
  const id = file(core, await owned(core), [world]);
  files.get(source).dependencies = [service.platform, id];
  await assert.rejects(prepareRocBuild(source, service), /world-module/);
  service.worldModules = new Map([[path, world]]);
  const plan = await prepareRocBuild(source, service);
  assert.ok(plan.recipe.inputs.some(input => input.id === world && input.path === path));
  files.get(id).dependencies = [file(path, "package [Other] {}")];
  await assert.rejects(prepareRocBuild(source, service), /world-module/);
  for (const other of ["examples/roc-world/platform.roc", "examples/elsewhere/package.roc"]) {
    files.get(id).dependencies = [file(other, "package [Other] {}")];
    await assert.rejects(prepareRocBuild(source, service), /source-path/);
  }
});

test("oracle: builder signature binds scoped evidence, limits, toolchain and exact output", async () => {
  const { source, service, files, dep, attest, wasm, cache } = await fixture();
  const accepted = await attest();
  const stranger = await pair();
  await assert.rejects(admitRocBuild(source, service, await attest(wasm, stranger.privateKey)), /builder-proof/);
  // A larger replacement exceeds the signed output counter before digest
  // comparison. A same-length substitution must still fail the commitment.
  const larger = buildSyntheticRocWasmBytes();
  assert.ok(larger.length > wasm.length);
  await assert.rejects(admitRocBuild(source, service, { ...accepted, bytes: larger }), /build-output/);
  const changed = buildSyntheticRocWasmBytes({}, { wants: "[]" });
  assert.equal(changed.length, wasm.length);
  await assert.rejects(admitRocBuild(source, service, { ...accepted, bytes: changed }), /build-mismatch/);
  for (const key of Object.keys(service.budget)) {
    const over = await attest(wasm, undefined, { [key]: service.budget[key] + 1 });
    await assert.rejects(admitRocBuild(source, service, over), /build-budget/);
  }
  for (const change of [{ publisher: "other" }, { scope: digest(encode("private-2")) },
    { compiler: sha("other") }, { isolate: sha("other") }, { budget: { ...service.budget, work: 4999 } }]) {
    await assert.rejects(admitRocBuild(source, { ...service, ...change }, accepted), /build-mismatch/);
  }
  files.get(dep).evidence = digest(encode("different grant"));
  await assert.rejects(admitRocBuild(source, service, accepted), /build-mismatch/);
  assert.equal(cache.size, 0);
});

test("oracle: immutable scoped packs recheck revocation, integrity and authority even on cache hits", async () => {
  const { source, service, files, privileged, attest, cache, lookups, wasm } = await fixture();
  const proof = await attest();
  const result = await admitRocBuild(source, service, proof);
  const [[key, archived]] = cache;
  assert.equal(key, "private-roc-builds/v1/" + (await prepareRocBuild(source, service)).key);
  const { objects, blobs } = unpack(archived);
  for (const [id, input] of files) assert.deepEqual(blobs.get(objects.get(id).hash), new Uint8Array(input.bytes));
  assert.deepEqual(blobs.get(objects.get(result.artifact).hash), wasm);
  const statement = JSON.parse(new TextDecoder().decode(blobs.get(objects.get(result.build).hash)));
  assert.deepEqual(statement, { record: proof.record, signature: proof.signature });
  assert.equal((await admitRocBuild(source, service)).build, result.build);
  await assert.rejects(admitRocBuild(source, service, await attest(buildSyntheticRocWasmBytes())),
    /non-reproducible-build/);
  assert.deepEqual(cache.get(key), archived);
  await assert.rejects(admitRocBuild(source, { ...service, status: () => "hidden" }), /build-inactive/);
  await assert.rejects(admitRocBuild(source, { ...service, publisher: "other" }), /isolated-build-required/);
  assert.notEqual(lookups.at(-1), key);
  cache.set(lookups.at(-1), archived);
  await assert.rejects(admitRocBuild(source, { ...service, publisher: "other" }), /build-mismatch/);
  files.get(privileged).allowed = false;
  await assert.rejects(admitRocBuild(source, service), /dependency-denied/);
  files.get(privileged).allowed = true;
  archived[archived.length - 1] ^= 1;
  await assert.rejects(admitRocBuild(source, service), /damaged content/);
});

test("oracle: service admission goes through the same runtime grants, pins and authority checks", async () => {
  const { source, service, admission, attest } = await fixture();
  const input = await admitRocBuild(source, service, await attest());
  const host = {
    authority: admission.publicKey, pins: service.pins, status: () => "active",
    createWorker() {
      const worker = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData: {} });
      const bridge = { postMessage: (...args) => worker.postMessage(...args), terminate: () => worker.terminate() };
      worker.on("message", data => bridge.onmessage({ data }));
      worker.on("error", () => bridge.onerror());
      return bridge;
    },
  };
  const run = await runIsolated({ ...input, actions: [{ op: "view" }] }, host);
  assert.equal(run.ok, true, run.reason);
  assert.ok(run.metering.fuel > 0);
  assert.equal((await runIsolated(input, { ...host, pins: new Map() })).reason, "library");
  assert.equal((await runIsolated(input, { ...host, status: () => "hidden" })).reason, "revoked");
  assert.equal((await runIsolated(input, { ...host, authority: (await pair()).publicKey })).reason, "admission");
  const denied = await fixture();
  const effects = await admitRocBuild(denied.source, denied.service, await denied.attest(buildSyntheticRocWasmBytes()));
  assert.equal((await runIsolated(effects, { ...host, authority: denied.admission.publicKey })).reason, "capability");
});

test("a catalog UUID preserves the exact signed source graph and cannot borrow another listing's build", async () => {
  const { source, service, attest } = await fixture();
  const original = await prepareRocBuild(source, service);
  const oldProof = await attest();
  service.app = crypto.randomUUID();
  await assert.rejects(prepareRocBuild(source, service), /roc-entry/);
  for (const sourceRoot of ["other", "", "..", undefined, null, "checklist/core", "x".repeat(129)]) {
    await assert.rejects(prepareRocBuild(source, { ...service, sourceRoot }), /roc-entry/);
  }
  service.sourceRoot = "checklist";
  const listed = await prepareRocBuild(source, service);
  assert.equal(listed.recipe.source, source);
  assert.equal(listed.recipe.sourceRoot, "checklist");
  assert.deepEqual(listed.recipe.inputs, original.recipe.inputs);
  assert.deepEqual(listed.recipe.options, original.recipe.options);
  assert.notEqual(listed.key, original.key);
  await assert.rejects(admitRocBuild(source, service, oldProof), /build-mismatch/);
  const accepted = await admitRocBuild(source, service, await attest());
  assert.equal(JSON.parse(accepted.record).app, service.app);
  service.app = crypto.randomUUID();
  await assert.rejects(admitRocBuild(source, service), /isolated-build-required/);
});

test("oracle: ROC_PLATFORM_PROFILES and prepareRocAppBuild support roc-world-wasm and arbitrary src/core layouts", async () => {
  assert.deepEqual(
    Object.keys(ROC_PLATFORM_PROFILES).sort(),
    ["roc-stdio", "roc-web-wasm", "roc-world-wasm"],
  );
  const { service, file, files, wasm } = await fixture();
  const builder = await pair();
  const worldPlatform = file("examples/roc-world/platform.roc", "platform \"world\"\n  requires {} { main : Str }\n  exposes []\n  packages {}\n  imports []\n  provides [main]");
  const helper = file("src/helper.roc", "module [greet]\ngreet = \"hi\"");
  const srcMain = file(
    "src/main.roc",
    'app [main] { pf: platform "../examples/roc-world/platform.roc" }\nmain = "ok"',
    [helper, worldPlatform],
  );
  const coreMain = file(
    "core/main.roc",
    'app [init, update, view] { pf: platform "../examples/roc-world/platform.roc" }\ninit = 0',
    [worldPlatform],
  );
  const worldService = {
    ...service,
    profile: "roc-world-wasm",
    platform: worldPlatform,
    host: null,
    entryPath: "src/main.roc",
    builder: hex(await crypto.subtle.exportKey("raw", builder.publicKey)),
  };

  const plan = await prepareRocAppBuild(srcMain, worldService);
  assert.equal(plan.recipe.profile, "roc-world-wasm");
  assert.equal(plan.recipe.abi, "id.roc-world-wasm/v1");
  assert.equal(plan.recipe.host, null);
  assert.equal(plan.recipe.entryPath, "src/main.roc");
  assert.ok(plan.recipe.inputs.some(i => i.path === "src/helper.roc"));

  // Missing proof must fail closed without spawning any compiler.
  await assert.rejects(admitRocBuild(srcMain, worldService), /isolated-build-required/);

  // Valid signed isolated-builder proof is admitted with the profile's ABI.
  const used = { timeMs: 40, work: 200, memoryBytes: 16384, outputBytes: wasm.length };
  const record = await buildStatement(plan.recipe, wasm, Date.now(), used);
  const signature = hex(await crypto.subtle.sign("Ed25519", builder.privateKey, encode(record)));
  const admitted = await admitRocBuild(srcMain, worldService, { bytes: wasm, record, signature });
  assert.equal(JSON.parse(admitted.record).abi, "id.roc-world-wasm/v1");

  // core/main.roc layout also works cleanly.
  const corePlan = await prepareRocAppBuild(coreMain, { ...worldService, entryPath: "core/main.roc" });
  assert.equal(corePlan.recipe.entryPath, "core/main.roc");
  assert.notEqual(corePlan.key, plan.key);

  // Tampered signature must fail closed.
  const badSig = "0".repeat(128);
  await assert.rejects(
    admitRocBuild(coreMain, { ...worldService, entryPath: "core/main.roc" }, { bytes: wasm, record, signature: badSig }),
    /builder-proof/,
  );
  assert.ok(files.size > 0);
});

test("oracle: custom service-registered Roc platform profile supports non-WASM bytes output and rejects invalid profiles", async () => {
  const { service, file } = await fixture();
  const builder = await pair();
  const customProfile = {
    id: "custom-cli-v1",
    abi: "id.custom-cli/v1",
    platformPath: "platforms/custom/main.roc",
    hostRequired: false,
    entryMode: "any-roc",
    target: "native",
    outputFormat: "bytes",
  };
  const customPlat = file("platforms/custom/main.roc", "platform \"custom\"\n  requires {} { main : Str }\n  exposes []\n  packages {}\n  imports []\n  provides [main]");
  const entry = file("src/cli.roc", 'app [main] { pf: platform "../platforms/custom/main.roc" }\nmain = "hello"', [customPlat]);
  const customService = {
    ...service,
    profile: customProfile,
    platform: customPlat,
    host: null,
    entryPath: "src/cli.roc",
    builder: hex(await crypto.subtle.exportKey("raw", builder.publicKey)),
  };
  const plan = await prepareRocAppBuild(entry, customService);
  assert.equal(plan.recipe.profile, "custom-cli-v1");
  assert.equal(plan.recipe.outputFormat, "bytes");

  const binBytes = encode("CUSTOM-BINARY-OUTPUT");
  const used = { timeMs: 12, work: 50, memoryBytes: 4096, outputBytes: binBytes.length };
  const record = await buildStatement(plan.recipe, binBytes, Date.now(), used);
  const signature = hex(await crypto.subtle.sign("Ed25519", builder.privateKey, encode(record)));
  const admitted = await admitRocBuild(entry, customService, { bytes: binBytes, record, signature });
  assert.deepEqual(admitted.bytes, binBytes);
  assert.equal(JSON.parse(admitted.record).abi, "id.custom-cli/v1");

  // Invalid custom profiles fail closed.
  assert.throws(() => resolveRocPlatformProfile("nonexistent-profile"), /roc-profile/);
  assert.throws(() => resolveRocPlatformProfile({ id: "bad", abi: "not-an-abi", platformPath: "p.roc" }), /roc-profile/);
  assert.throws(() => resolveRocPlatformProfile({ id: "bad", abi: "id.ok/v1", platformPath: "../escape.roc" }), /roc-profile/);
  assert.throws(() => resolveRocPlatformProfile({ id: "bad", abi: "id.ok/v1", platformPath: "p.roc", hostRequired: true, hostPath: null }), /roc-profile/);
});

test("oracle: generalized Roc builds and createRocSourcePlan reject traversal, NUL, spoofed headers, and oversized trees", async () => {
  for (const bad of ["", "/abs.roc", "../escape.roc", "src/../escape.roc", "src/./a.roc", "a\\b.roc", "a\0b.roc", "src//a.roc"]) {
    assert.equal(isSafeRocPath(bad), false, `expected unsafe path: ${JSON.stringify(bad)}`);
  }
  assert.equal(isSafeRocPath("src/main.roc"), true);

  const { service, file } = await fixture();
  const worldPlatform = file("examples/roc-world/platform.roc", "platform \"world\"");
  const worldService = { ...service, profile: "roc-world-wasm", platform: worldPlatform, host: null };

  for (const badEntry of ["../escape.roc", "/etc/passwd.roc", "src/a\0b.roc", "examples/roc-world/evil.roc", "src/main.txt"]) {
    const src = file("src/main.roc", 'app [main] { pf: platform "../examples/roc-world/platform.roc" }', [worldPlatform]);
    await assert.rejects(prepareRocAppBuild(src, { ...worldService, entryPath: badEntry }), /roc-entry/);
  }

  for (const spoofed of [
    '# pf: platform "../examples/roc-world/platform.roc"\napp [main] {}',
    'app [main] { pf: platform "../examples/roc-world/platform.roc", alt: platform "other.roc" }',
    'app [main] { pf: platform "../examples/other/platform.roc" }',
  ]) {
    const src = file("src/main.roc", spoofed, [worldPlatform]);
    await assert.rejects(prepareRocAppBuild(src, { ...worldService, entryPath: "src/main.roc" }), /roc-entry/);
  }

  // createRocSourcePlan determinism & validation
  const files = [
    { path: "src/util.roc", content: "module [x]\nx = 1" },
    { path: "src/main.roc", content: 'app [main] { pf: platform "../examples/roc-world/platform.roc" }\nmain = 1' },
  ];
  const p1 = await createRocSourcePlan({ files, profile: "roc-world-wasm", app: "demo-app" });
  const p2 = await createRocSourcePlan({ files: [...files].reverse(), profile: "roc-world-wasm", app: "demo-app" });
  assert.equal(p1.schema, "id.roc.source-plan/v1");
  assert.equal(p1.entry, "src/main.roc");
  assert.equal(p1.planKey, p2.planKey);
  assert.deepEqual(p1.files, p2.files);

  await assert.rejects(createRocSourcePlan({ files: [{ path: "../evil.roc", content: "x" }], profile: "roc-world-wasm" }), /source-path/);
  await assert.rejects(createRocSourcePlan({ files: [{ path: "src/main.roc", content: "app [main] { pf: platform \"x.roc\", b: platform \"y.roc\" }" }], profile: "roc-world-wasm" }), /roc-entry/);
  await assert.rejects(createRocSourcePlan({ files: [{ path: "src/main.roc", bytes: new Uint8Array((6 << 20) + 1) }], profile: "roc-world-wasm" }), /closure-size/);
});

test("the signed builder recipe and admission commit to identical privilege zones on fresh and cached runs", async () => {
  const { source, service, attest, admission } = await fixture();
  const initial = await prepareRocBuild(source, service);
  const read = { op: "graph.get", ref: source, namespace: "user-*", path: "apps/**",
    maxUses: 3, expires: Date.now() + 60_000 };
  service.priv = { askedFor: [{ op: "time.tick", maxUses: 1 }], canAskFor: [read], noAdditional: false };
  const plan = await prepareRocBuild(source, service);
  assert.notEqual(initial.key, plan.key);
  const proof = await attest();
  const fresh = await admitRocBuild(source, service, proof);
  for (const result of [fresh, await admitRocBuild(source, service)]) {
    assert.deepEqual(JSON.parse(result.record).priv, service.priv);
    assert.deepEqual(JSON.parse(proof.record).recipe.priv, service.priv);
    assert.ok(await crypto.subtle.verify("Ed25519", admission.publicKey, result.signature, encode(result.record)));
    assert.equal(result.build, fresh.build);
  }
  read.path = "secret/**";
  assert.equal(plan.recipe.priv.canAskFor[0].path, "apps/**");
  await assert.rejects(admitRocBuild(source, service, proof), /build-mismatch/);
  await assert.rejects(admitRocBuild(source, service), /isolated-build-required/);
  for (const scope of [{ ...read, path: "../other" }, { ...read, namespace: "a*b" },
    { ...read, expires: 0 }, { ...read, maxUses: 1.5 }, { ...read, extra: "unknown" },
    { op: "time.tick", namespace: "a", path: "b" }, { op: "graph.get", path: "**", namespace: "**" }]) {
    service.priv.canAskFor = [scope];
    await assert.rejects(prepareRocBuild(source, service), /capability/);
  }
  service.priv.canAskFor = [{ op: "time.tick" }];
  await assert.rejects(prepareRocBuild(source, service), /duplicate-scope/);
});

test("oracle: independent receipts must reproduce every compiler input without sharing cache authority", async () => {
  async function job(publisher) {
    const { service, source, attest, cache } = await fixture();
    Object.assign(service, { publisher, app: crypto.randomUUID(), sourceRoot: "checklist",
      scope: digest(encode(publisher)) });
    const proof = await attest();
    const hit = await admitRocBuild(source, service, proof);
    return { service, source, proof, item: receipt({ proof, cache, hit }) };
  }
  const sender = await job("sender");
  const { service, source, proof, item: fresh } = await job("receiver");
  const makeService = (authority, cache) => ({ ...sender.service, ...authority,
    admissionKey: service.admissionKey, archive: fixtureArchive(cache) });
  const restore = change => installRebuild({
    source, makeService, fresh, proof, previous: { ...sender.item, ...change },
  });
  const installed = await restore({});
  assert.equal(installed.build, sender.item.build);
  assert.notEqual(installed.build, fresh.build);
  assert.deepEqual(installed.bytes, proof.bytes);
  for (const [change, refusal] of [
    [{ host: sha("other host") }, /different platform host/],
    [{ inputs: sha("other input") }, /different isolated compiler inputs/],
    [{ result: { ...fresh.result, sha256: sha("other result") } }, /non-reproducible/],
    [{ key: fresh.key }, /expected separate authorized recipes/],
    [{ key: sha("other key") }, /original authorized recipe/],
    [{ statement: sha("other statement") }, /original builder statement/],
    [{ signature: fresh.signature }, /builder-proof/],
    [{ archive: sha("other archive") }, /original graph pack/],
  ]) await assert.rejects(restore(change), refusal);

  const { recipe } = JSON.parse(proof.record);
  assert.equal(compilerInputs(recipe), sender.item.inputs);
  for (const edit of [
    item => item.options.splice(1, 1),
    item => item.compiler = sha("other compiler"),
    item => item.host = item.platform,
    item => item.inputs[0].dependencies.push(source),
    item => item.inputs[0].evidence = digest(encode("new authority")),
    item => item.isolation.isolate = sha("other supervisor"),
    item => ++item.isolation.budget.work,
  ]) {
    const changed = structuredClone(recipe);
    edit(changed);
    assert.notEqual(compilerInputs(changed), sender.item.inputs);
  }
});

test("oracle: the private builder opens only a verified cache hit and signs a new admission", async () => {
  const { source, service, files, privileged, cache, visits, lookups, attest, admission } = await fixture();
  const first = await admitRocBuild(source, service, await attest());
  const next = await pair();
  const runner = { get compiler() { assert.fail("a cache hit must not touch the compiler"); } };
  const build = change => buildOrReuseAuthorized(source, { ...service, admissionKey: next.privateKey, ...change }, runner);
  visits.length = lookups.length = 0;
  const { packet, cacheHit, candidate } = await build();
  assert.equal(cacheHit, true);
  assert.equal(candidate, undefined);
  assert.equal(lookups.length, 1);
  assert.deepEqual(new Set(visits), new Set(files.keys()));
  assert.equal(packet.artifact, first.artifact);
  assert.equal(packet.build, first.build);
  assert.deepEqual(packet.bytes, first.bytes);
  const verify = key => crypto.subtle.verify("Ed25519", key, packet.signature, encode(packet.record));
  assert.equal(await verify(next.publicKey), true);
  assert.equal(await verify(admission.publicKey), false);
  files.get(privileged).allowed = false;
  await assert.rejects(build(), /dependency-denied/);
  assert.equal(lookups.length, 1);
  files.get(privileged).allowed = true;
  await assert.rejects(build({ status: () => "revoked" }), /build-inactive/);
  const packed = cache.values().next().value;
  packed[packed.length - 1] ^= 1;
  await assert.rejects(build(), /damaged content/);
  assert.equal(cache.size, 1);
});

test("oracle: only an actual authorized miss can reach the isolated runner", async () => {
  const { source, service, files, dep, cache, lookups } = await fixture();
  let starts = 0;
  const runner = { get compiler() { ++starts; throw Error("attempted-compiler"); } };
  const read = get => buildOrReuseAuthorized(source, { ...service, archive: { get } }, runner);
  await assert.rejects(read(() => { throw Error("isolated-build-required"); }), /isolated-build-required/);
  for (const invalid of [false, 0, "", {}, { size: -1 }])
    await assert.rejects(read(() => invalid), /build-archive/);
  await assert.rejects(read(() => {
    files.get(dep).evidence = digest(encode("new authorization after lookup"));
    return null;
  }), /dependency-denied/);
  assert.equal(starts, 0);
  await assert.rejects(buildOrReuseAuthorized(source, service), /builder-configuration/);
  await assert.rejects(buildOrReuseAuthorized(source, service, runner), /attempted-compiler/);
  await assert.rejects(buildOrReuseAuthorized(source, { ...service, scope: digest(encode("different")) }, runner),
    /attempted-compiler/);
  assert.equal(starts, 2);
  assert.equal(lookups.length, 3);
  assert.equal(lookups[0], lookups[1]);
  assert.notEqual(lookups[1], lookups[2]);
  assert.equal(cache.size, 0);
});
