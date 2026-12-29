import { AccountAdministration } from "../src/account-administration.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { origin, signIn } from "./launchpad-fixture.mjs";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { Worker } from "node:worker_threads";
import { digest } from "../graph/pack.mjs";
import { createLaunchPolicy, verifyDecision } from "../player/isolation/launch.mjs";
import { captureDemo } from "../player/isolation/release-demo.mjs";
import { createRunMeter } from "../player/run-metering.mjs";
import { Catalog } from "../src/catalog.mjs";
import { connectedRelease } from "../src/connected-release.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const owner = { id: "u-" + "1".repeat(64) };
const admin = { id: "u-" + "2".repeat(64), admin: true };
const source = "connected-test";
const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const ref = digest(new Uint8Array([1]));
const wants = JSON.stringify({ requests: [{ id: "r1", cap: "graph.get", args: { ref } }] });

async function signed(identity) {
  const record = JSON.stringify({
    schema: "id.roc.admission/v1", ...identity, expires: Date.now() + 60_000, abi: "id.roc-web-wasm/v1",
    route: "reviewed", approval: sha("review"), libraries: [],
    priv: { askedFor: [{ op: "graph.get", ref }], canAskFor: [], noAdditional: true },
  });
  const signature = await crypto.subtle.sign("Ed25519", keys.privateKey, new TextEncoder().encode(record));
  return { record, signature: new Uint8Array(signature) };
}

async function setup(t, effects = wants) {
  const db = catalogDb();
  t.after(db.close);
  const ledger = new Map();
  const writer = new Catalog(db.sql, [], { localPackageDecision: id => ledger.get(id) });
  const reader = new Catalog(db.sql, []);
  const publish = bytes => db.transactionSync(() => writer.write(owner, {
    op: "publish", listing: { namespace: owner.id, name: "test", shards: 1 },
    bytes: bytes.buffer, sha256: sha(bytes), filename: "test.wasm",
  }));
  const bytes = buildSyntheticRocWasmBytes({}, { wants: effects });
  const { id: app } = publish(bytes);
  const identity = { app, publisher: owner.id, buildSha256: sha(bytes) };
  function decide(action, previous = null) {
    const id = digest(Uint8Array.of(ledger.size + 10));
    ledger.set(id, { id, local: true, scope: "object", operator: admin.id, rationale: "abusive-content",
      sha256: identity.buildSha256, previous, action });
    assert.equal(db.transactionSync(() => writer.applyPackageDecision(id)), true);
    return id;
  }
  const proof = await signed(identity);
  const change = hidden => writer.write(admin, { op: "hide", id: app, hidden });
  const hide = (hidden = true) => db.transactionSync(() => change(hidden));
  const channel = new AbortController();
  const meter = createRunMeter({ appId: app, buildSha256: identity.buildSha256,
    variantHash: sha("demo"), source, cache: "unknown" });
  const hooks = {
    workers: 0, lookups: 0, status: () => "active",
    message: () => {},
  };
  const wallet = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const journal = [];
  hooks.prompt = () => ({ selected: [ref] });
  hooks.prompts = 0;
  const launchPolicy = createLaunchPolicy({
    user: owner.id, keys: wallet,
    prompt(...args) { hooks.prompts++; return hooks.prompt(...args); },
    append(receipt) { journal.push(receipt); return true; },
  });
  function createWorker() {
    ++hooks.workers;
    const thread = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData: { hang: true } });
    hooks.exit = new Promise(resolve => thread.once("exit", resolve));
    const adapter = { terminate: () => thread.terminate(), postMessage: (...args) => thread.postMessage(...args) };
    thread.on("message", data => {
      adapter.onmessage({ data });
      hooks.message(data);
    });
    thread.on("error", err => adapter.onerror(err));
    return adapter;
  }
  function connect(target = identity, overrides = {}) {
    const release = connectedRelease(reader, target, {
      releaseSignal: channel.signal, authority: keys.publicKey, grants: new Set([ref]),
      status(...args) { ++hooks.lookups; return hooks.status(...args); },
      budget: { source }, observe: meter.observe, launchPolicy, createWorker, ...overrides,
    });
    t.after(release.disconnect);
    return release;
  }
  return { db, writer, publish, hide, change, channel, meter, hooks, connect, createWorker, decide,
    identity, proof, wallet, journal, launchPolicy, input: { bytes, ...proof }, release: connect() };
}

function denied(result, reason) {
  assert.equal(result.ok, false);
  assert.equal(result.reason, reason);
  assert.equal(result.metering.outcome, reason);
  assert.equal("results" in result || "events" in result, false);
}

test("oracle: a warm launch still checks signature, exact publisher and fresh independent status", async t => {
  const { input, proof, identity, release, hooks, connect } = await setup(t);
  assert.equal((await release.run(input)).ok, true);
  input.bytes.fill(0);
  assert.equal((await release.run(proof)).ok, true, "cache owns a verified byte copy");
  denied(await release.run({ ...proof, record: proof.record + " " }), "admission");
  const other = { ...identity, publisher: admin.id };
  denied(await release.run(await signed(other)), "revoked");
  denied(await connect(other).run({ ...input, ...await signed(other) }), "revoked");
  assert.equal(hooks.lookups, 5, "verify before and after prompt and on each worker start and warm open");
  assert.equal(hooks.prompts, 1);
  hooks.status = () => "suspended";
  denied(await release.run(proof), "revoked");
  assert.deepEqual([hooks.lookups, hooks.workers, release.hasArtifact()], [6, 2, false]);
});

test("oracle: a committed hide interrupts pending I/O and stops downloads, a failed transaction does neither", async t => {
  const { db, writer, release, input, proof, hooks, hide, change, identity, connect } = await setup(t);
  assert.equal((await release.run(input)).ok, true);
  assert.throws(() => db.transactionSync(() => { change(true); throw Error("rollback"); }), /rollback/);
  await Promise.resolve();
  assert.ok(release.hasArtifact());
  assert.deepEqual(db.transactionSync(() => writer.download(identity.app)).bytes, input.bytes.buffer);
  hooks.message = data => { if (data.progress && data.counters.effects === 1) hide(); };
  const result = await release.run({ ...proof, actions: [{ op: "effects" }] });
  denied(result, "revoked");
  assert.equal(result.metering.effects, 1);
  assert.equal(await hooks.exit, 1, "the worker was terminated during its host call");
  assert.equal(release.hasArtifact(), false);
  assert.throws(() => db.transactionSync(() => writer.download(identity.app)), { status: 404 });
  hide(false);
  denied(await release.run(input), "revoked");
  assert.equal((await connect().run(input)).ok, true, "restoration uses fresh authorization");
});

test("oracle: a late active response cannot resurrect a withdrawn run", async t => {
  const { hooks, hide, release, input } = await setup(t);
  let aborted = false;
  hooks.status = async (app, hash, signal) => {
    signal.addEventListener("abort", () => { aborted = true; });
    hide();
    await Promise.resolve();
    return "active";
  };
  denied(await release.run(input), "revoked");
  assert.ok(aborted);
  assert.equal(hooks.workers, 0);
  assert.equal(release.hasArtifact(), false);
});

test("rapid hide and restore retires the old cache and verified listing before another launch", async t => {
  const { hooks, connect, identity, createWorker, hide, input } = await setup(t, "{}");
  const { object } = await captureDemo(input, {
    authority: keys.publicKey, status: () => "active", createWorker, budget: { source },
  }, { seed: "13", actions: [{ op: "touch", participant: 1, text: "review" }] });
  const prior = connect(identity, { demoIds: new Set([object.id]) });
  const { signal } = await prior.checkDemo(input, object.id, object.bytes);
  assert.equal(signal.aborted, false);
  assert.ok((await prior.run(input)).ok);
  const workers = hooks.workers;
  hide();
  hide(false);
  const fresh = connect();
  await Promise.resolve();
  assert.equal(signal.aborted, true);
  assert.equal(signal.reason, "revoked");
  assert.equal(prior.hasArtifact(), false);
  await assert.rejects(prior.checkDemo(input, object.id, object.bytes), /demo-unavailable/);
  denied(await prior.run(input), "revoked");
  assert.equal(hooks.workers, workers);
  assert.ok((await fresh.run(input)).ok);
});

test("a committed object suspension followed by immediate restoration interrupts live worker I/O", async t => {
  const { connect, release, identity, writer, hooks, input, proof, decide } = await setup(t);
  assert.equal((await release.run(input)).ok, true);
  hooks.message = data => {
    if (data.progress && data.counters.effects === 1) {
      const stop = decide("suspend");
      assert.throws(() => writer.download(identity.app), { status: 404 });
      decide("restore", stop);
    }
  };
  denied(await release.run({ ...proof, actions: [{ op: "effects" }] }), "revoked");
  assert.equal(await hooks.exit, 1);
  assert.equal(release.hasArtifact(), false);
  denied(await release.run(input), "revoked");
  assert.equal((await connect().run(input)).ok, true);
});

test("a suspended package interrupts a pending host prompt even if the lookup reports active", async t => {
  const { hooks, input, release, journal, decide, connect } = await setup(t);
  let aborted = false;
  hooks.prompt = (_, signal) => {
    signal.addEventListener("abort", () => { aborted = true; });
    decide("suspend");
    return new Promise(() => {});
  };
  denied(await release.run(input), "revoked");
  assert.equal(aborted, true);
  denied(await connect().run(input), "revoked");
  assert.equal(hooks.prompts, 1);
  assert.equal(hooks.workers, 0);
  assert.deepEqual(journal, []);
});

test("oracle: a withdrawal queued with a successful worker reply suppresses delivery and cache insertion", async t => {
  const { hooks, channel, release, input, meter } = await setup(t);
  hooks.message = data => { if (data.ok) channel.abort("suspended"); };
  denied(await release.run({ ...input, actions: [{ op: "records" }] }), "revoked");
  assert.equal(release.hasArtifact(), false);
  assert.deepEqual(meter.report().outcomes, { revoked: 1 });
});

test("oracle: delivery checks committed visibility even ahead of a queued change notification", async t => {
  const { hooks, hide, release, input } = await setup(t);
  hooks.message = data => { if (data.ok) hide(); };
  denied(await release.run(input), "revoked");
  assert.equal(release.hasArtifact(), false);
});

test("oracle: replacements and rollbacks invalidate only the superseded publisher package", async t => {
  const { db, writer, publish, input, identity, release, connect } = await setup(t);
  assert.equal((await release.run(input)).ok, true);
  const seq = writer.releases(owner, identity.app).versions[0].seq;
  const bytes = buildSyntheticRocWasmBytes({ revision: 2 }, { wants });
  assert.equal(publish(bytes).id, identity.app);
  await Promise.resolve();
  assert.equal(release.hasArtifact(), false);
  denied(await release.run(input), "revoked");
  const next = { ...identity, buildSha256: sha(bytes) };
  const current = connect(next);
  assert.equal((await current.run({ bytes, ...await signed(next) })).ok, true);
  db.transactionSync(() => writer.rollback(owner, { id: identity.app, seq }));
  await Promise.resolve();
  assert.equal(current.hasArtifact(), false);
  assert.equal((await connect().run(input)).ok, true);
});

test("oracle: a disconnected channel grants no stale access and cannot erase a separate offline copy", async t => {
  const { release, input, proof, hooks, meter, channel, identity } = await setup(t);
  const offline = input.bytes.slice();
  assert.equal((await release.run(input)).ok, true);
  hooks.message = data => { if (data.progress && data.counters.effects) channel.abort("disconnected"); };
  denied(await release.run({ ...proof, actions: [{ op: "effects" }] }), "disconnected");
  assert.equal(await hooks.exit, 1);
  denied(await release.run(input), "disconnected");
  assert.equal(release.hasArtifact(), false);
  assert.equal(sha(offline), identity.buildSha256);
  assert.deepEqual(meter.report().outcomes, { complete: 1, disconnected: 2 });
  assert.equal(meter.report().partial, 2);
});

test("oracle: an unavailable status service never authorizes the cached artifact", async t => {
  const { release, input, proof, hooks } = await setup(t);
  assert.equal((await release.run(input)).ok, true);
  hooks.status = () => { throw Error("status unavailable"); };
  denied(await release.run(proof), "disconnected");
  assert.equal(hooks.workers, 1);
  assert.equal(release.hasArtifact(), false);
});

test("a connected ceiling cannot grant a read without a wallet decision", async t => {
  const { connect, identity, input, hooks, journal, release, wallet } = await setup(t);
  assert.throws(() => connect(identity, { launchPolicy: { open: assert.fail } }), /wallet launch policy/);
  const unprivileged = connect(identity, { launchPolicy: undefined, openPermissions: assert.fail });
  denied(await unprivileged.run(input), "capability");
  assert.equal(hooks.prompts, 0);
  assert.equal(unprivileged.hasArtifact(), false);
  hooks.prompt = () => null;
  const result = await release.run(input);
  denied(result, "capability");
  assert.equal(result.grant, "no-grant");
  assert.equal(journal.length, 1);
  assert.equal(JSON.parse(journal[0].record).decision, "deny");
  assert.ok(await verifyDecision(wallet.publicKey, journal[0]));
});

test("committed withdrawal aborts the wallet prompt before any grant, cache insertion or worker", async t => {
  const { hooks, hide, input, release, journal, launchPolicy } = await setup(t);
  let aborted = false;
  hooks.prompt = (model, signal) => {
    assert.equal(model.publisher, owner.id);
    assert.deepEqual(model.added, [ref]);
    signal.addEventListener("abort", () => { aborted = true; });
    hide();
    return new Promise(() => {});
  };
  denied(await release.run(input), "revoked");
  assert.equal(aborted, true);
  assert.deepEqual(journal, []);
  assert.deepEqual(launchPolicy.list(), []);
  assert.equal(hooks.workers, 0);
  assert.equal(release.hasArtifact(), false);
});

test("revoke forces a new wallet choice for the same warm connected artifact", async t => {
  const { release, input, proof, hooks, launchPolicy, journal, wallet } = await setup(t);
  assert.equal((await release.run(input)).grant, "standing");
  assert.equal((await release.run(proof)).grant, "standing");
  const [grant] = launchPolicy.list();
  assert.equal(grant.uses, 2);
  assert.equal(await launchPolicy.revoke(grant.publisher, grant.app, grant.id), true);
  hooks.prompt = () => null;
  denied(await release.run(proof), "capability");
  assert.equal(hooks.prompts, 2);
  assert.deepEqual(journal.map(r => JSON.parse(r.record).decision), ["grant", "revoke", "deny"]);
  for (const receipt of journal) assert.ok(await verifyDecision(wallet.publicKey, receipt));
});

test("the run meter retains final wallet refusals and counts interruption separately", async t => {
  const { input, proof, hooks, release, meter, hide } = await setup(t);
  denied(await release.run({ ...input, signature: new Uint8Array(64) }), "admission");
  denied(await release.run(proof), "size");
  denied(await release.run({ ...input, bytes: Uint8Array.of(0) }), "artifact");
  assert.deepEqual([hooks.workers, hooks.prompts], [0, 0]);
  const before = meter.report();
  assert.deepEqual(before.outcomes, { admission: 1, size: 1, artifact: 1 });
  assert.equal(before.n, 3);
  assert.equal(before.partial, 0);
  assert.equal(before.metrics.elapsedMs.n, 3);
  for (const key of ["fuel", "memoryBytes", "effects", "bandwidthBytes"]) {
    assert.equal(before.metrics[key].n, 0, "no worker measurement for " + key);
  }
  hooks.prompt = () => {
    hide();
    return new Promise(() => {});
  };
  denied(await release.run(input), "revoked");
  const report = meter.report();
  assert.equal(report.n, 4);
  assert.equal(report.partial, 1);
  assert.equal(report.outcomes.revoked, 1);
  assert.equal(report.lifetimeLoss.droppedRuns, 0);
  assert.equal(hooks.workers, 0);
  assert.equal(release.hasArtifact(), false);
});

test("signed run settings meter a real worker, stop old leases and require fresh admission on restore", async t => {
  const { db, writer, connect, identity, input, hooks } = await setup(t, "{}");
  const accounts = new PublisherAccounts(db);
  const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const { actor, cookie } = await signIn({
    dispatchFetch: (url, init) => accounts.handle(new Request(url, init)),
  }, pair);
  const { genesis, proof } = await accounts.namespaces.primary(actor);
  const panel = new AccountAdministration(accounts, writer, {
    authorize: (id, area) => id === actor && area === "runtime",
    policies: [], key: id => id.slice(2), ceiling: () => "private",
    release: (_, id) => id === identity.app && { kind: "app", classification: "internal" },
    runBudget: () => ({ source: "reviewed-ceiling" }),
  });
  const manage = cmd => panel.handle(new Request(origin + "/controls", {
    method: "POST", headers: { cookie, origin },
  }), { owner: actor, ...cmd });
  const initial = (await manage({ op: "overview" })).runs[0];
  async function save(changes, disabled = false) {
    const { id, kind, expected } = (await manage({ op: "overview" })).runs[0];
    const signed = await signControl(pair.privateKey, {
      schema: "id.namespace.control/v1", operation: "set-run-controls", actor,
      namespace: genesis.id, era: proof.id, at: Date.now(), nonce: crypto.randomUUID(),
      data: { id, kind, expected, disabled, reason: "Review run", limits: { ...initial.limits, ...changes } },
    });
    assert.ok((await manage({ op: "runtime", signed })).id);
  }
  const open = () => {
    const policy = panel.executionPolicy;
    const budget = policy.bind(identity.app, { source }).budget;
    const meter = createRunMeter({ appId: identity.app, buildSha256: identity.buildSha256,
      variantHash: sha("fixture"), source: budget.source, cache: "unknown" });
    const release = connect(identity, { executionPolicy: policy, observe: meter.observe, launchPolicy: undefined });
    return { release, meter };
  };
  const warm = open();
  const firstRun = await warm.release.run(input);
  assert.ok(firstRun.ok, firstRun.reason);
  assert.deepEqual(warm.meter.report().outcomes, { complete: 1 });
  await save({ fuel: 0 });
  assert.equal(warm.release.hasArtifact(), false);
  denied(await warm.release.run(input), "revoked");
  const limited = open();
  denied(await limited.release.run(input), "fuel");
  assert.deepEqual(limited.meter.report().outcomes, { fuel: 1 });
  await save({ timeMs: 100 });
  hooks.status = () => new Promise(() => {});
  const timed = open();
  denied(await timed.release.run(input), "time");
  assert.deepEqual(timed.meter.report().outcomes, { time: 1 });
  hooks.status = () => "active";
  await save({}, true);
  const off = open();
  denied(await off.release.run(input), "revoked");
  assert.equal(writer.published(identity.app, identity.publisher, identity.buildSha256), true);
  await save({});
  denied(await off.release.run(input), "revoked");
  assert.ok((await open().release.run(input)).ok);
});
