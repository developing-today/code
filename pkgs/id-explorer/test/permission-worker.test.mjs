import { keptGrants } from "../player/isolation/kept-grants.mjs";
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { Worker } from "node:worker_threads";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { conditionWallet } from "../player/isolation/condition-wallet.mjs";
import { rideAlongPolicy } from "../player/isolation/conditions.mjs";
import { escalationState } from "../player/isolation/escalation.mjs";
import { createLaunchPolicy, verifyDecision } from "../player/isolation/launch.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";
import { catalogDb } from "./catalog-db.mjs";

const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const issuer = await pair(), wallet = await pair();
const encode = s => new TextEncoder().encode(s);
const blob = encode("public graph bytes");
const tick = { op: "time.tick" }, read = { op: "graph.get", ref: digest(blob) };
const time = { subscribe: ["time.tick:50"] };
const inputTick = { op: "tick", interval: 50, now: 100 };
const effects = { op: "effects" }, records = { op: "records" };
const graph = (ref = read.ref) => ({ requests: [{ id: "read", cap: "graph.get", args: { ref } }] });
const request = (scope, args = {}) => ({ requests: [{ id: "ask", cap: "permission.request",
  args: { scope, maxUses: 3, expires: Date.now() + 90_000, reason: "Private explanation", ...args } }] });
const result = value => ({ cap: "result", id: "ask", ok: true, value });

async function fixture({ before = request(tick), after = {}, priv = {}, rideAlong } = {}) {
  const bytes = buildSyntheticRocWasmBytes({}, {
    wants: JSON.stringify(before), afterUpdateWants: JSON.stringify(after),
  });
  const record = JSON.stringify({
    schema: "id.roc.admission/v1", route: "first-party", approval: "a".repeat(64),
    app: "counter", publisher: "example", buildSha256: createHash("sha256").update(bytes).digest("hex"),
    abi: "id.roc-web-wasm/v1", expires: Date.now() + 120_000, libraries: [],
    priv: { askedFor: [], canAskFor: [tick, read], noAdditional: false, ...priv },
  });
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", issuer.privateKey, encode(record)));
  const input = { record, signature, bytes };
  const trace = { elapsed: 0, phase: [], prompts: [], entries: [], allowed: [] };
  const policy = createLaunchPolicy({ user: "fixture", keys: wallet, rideAlong, now: () => Date.now() + trace.elapsed,
    prompt: () => ({ selected: [] }), append: () => true });
  const extra = {
    appKey: "d".repeat(64), state: escalationState(),
    pause() { trace.phase.push("pause"); return () => trace.phase.push("resume"); },
    prompt(model) { trace.prompts.push(model); return [{ action: "once" }]; },
    retain(entry) { trace.entries.push(entry); return entry.id; },
  };
  const host = {
    authority: issuer.publicKey, grants: new Set([tick.op, read.ref]), pins: new Map(),
    status: () => "active", escalation: extra,
    createWorker() {
      const thread = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData: { blob } });
      const bridge = {
        terminate: () => thread.terminate(),
        postMessage(payload, transfer) {
          trace.allowed.push(payload.admission.allowed);
          thread.postMessage(payload, transfer);
        },
      };
      thread.on("message", data => bridge.onmessage({ data }));
      thread.on("error", error => bridge.onerror(error));
      return bridge;
    },
  };
  return { extra, host, input, policy, trace,
    run: (actions, overrides) => policy.open({ ...input, actions, ...overrides }, host) };
}

async function refusal(promise, reason = "capability") {
  const outcome = await promise;
  assert.equal(outcome.ok, false);
  assert.equal(outcome.reason, reason);
  assert.equal(outcome.metering.outcome, reason);
  assert.equal(outcome.results, undefined);
  assert.equal(outcome.events, undefined);
  return outcome;
}

// Independent oracle: replay the exact expected participant-0 event into
// the uninstrumented fixture and compare its input-sensitive guest state.
async function expected(bytes, ...events) {
  const plain = await WebWasmApp.instantiate(bytes);
  for (const event of events) plain.sendHostEvent(event);
  return plain.recordsRaw();
}

function denials() {
  const rows = new Map();
  return {
    rows,
    read: key => structuredClone(rows.get(key) ?? null),
    append(key, item) { rows.set(key, structuredClone(item)); return item.id; },
  };
}

async function connected(t, denialStore, { user = "fixture", keys = wallet, answer = "once", append, standing, now } = {}) {
  const session = new AbortController();
  t.after(() => session.abort());
  const launches = [], prompts = [], receipts = [], reports = [];
  const host = await conditionWallet({
    user, keys, signal: session.signal, denialStore, standing, now, store: { read: () => undefined },
    prompt(model) { launches.push(model); return { selected: model.added }; },
    append(proof) { receipts.push(JSON.parse(proof.record)); return append ? append(proof) : true; },
    report: code => reports.push(code),
  });
  const catalog = { watchPublication: () => () => {}, published: () => true };
  function connect(h, escalation = true) {
    const { app, publisher, buildSha256 } = JSON.parse(h.input.record);
    const extra = escalation ? {
      ...h.extra,
      prompt(model) {
        prompts.push(model);
        if (typeof answer === "function") return answer(model);
        return [typeof answer === "string" ? { action: answer } : answer];
      },
    } : undefined;
    const release = host.connect(catalog, { app, publisher, buildSha256 }, {
      ...h.host, escalation: extra, releaseSignal: new AbortController().signal,
    });
    return actions => release.run({ ...h.input, actions });
  }
  return { connect, session, launches, prompts, receipts, reports };
}

test("a trusted connected wallet reopens its bounded grant until a signed permanent refusal supersedes it", async t => {
  const storage = catalogDb();
  t.after(storage.close);
  const store = denials(), standing = { storage, provider: "home", active: user => user === "fixture" };
  const launch = await fixture({ before: time, priv: { askedFor: [tick], canAskFor: [] } });
  const first = await connected(t, store, { standing });
  assert.ok((await first.connect(launch)([inputTick])).ok);
  assert.equal(first.launches.length, 1);
  first.session.abort();
  const next = await connected(t, store, { standing });
  assert.ok((await next.connect(launch)([inputTick])).ok);
  assert.deepEqual(next.launches, []);
  assert.deepEqual(next.receipts, []);
  next.session.abort();

  const other = await connected(t, store, { answer: "never" });
  assert.ok((await other.connect(await fixture())([effects])).ok);
  const blocked = await connected(t, store, { standing });
  await refusal(blocked.connect(launch)([inputTick]));
  assert.deepEqual(blocked.launches, []);
  assert.deepEqual(blocked.receipts.map(row => row.decision), ["revoke"]);
  assert.deepEqual(launch.trace.allowed, [[tick.op], [tick.op], []]);
});

test("connected wallet honors signed never in Wasm after logout, key rotation and a move to launch", async t => {
  const store = denials();
  const ask = await fixture();
  const first = await connected(t, store, { answer: "never" });
  const run = first.connect(ask);
  const deny = await expected(ask.input.bytes, result({ status: "deny" }));
  assert.deepEqual((await run([effects, records])).results, [deny]);
  assert.equal(first.prompts.length, 1);
  assert.equal(store.rows.size, 1);
  first.session.abort();
  await refusal(run([effects]), "revoked");

  const next = await connected(t, store);
  ask.extra.appKey = "e".repeat(64);
  assert.deepEqual((await next.connect(ask)([effects, records])).results, [deny]);
  assert.deepEqual(next.prompts, []);
  const atLaunch = await fixture({ before: time, priv: { askedFor: [tick], canAskFor: [] } });
  await refusal(next.connect(atLaunch, false)([inputTick]));
  assert.deepEqual(next.launches, []);
  assert.deepEqual(atLaunch.trace.allowed, [[]]);
  const mixed = await fixture({ before: {}, priv: { askedFor: [tick, read], canAskFor: [] } });
  assert.equal((await next.connect(mixed)([records])).ok, true);
  assert.deepEqual(next.launches.map(model => model.added), [[read.ref]]);
  assert.deepEqual(mixed.trace.allowed, [[read.ref]]);
  assert.deepEqual(next.reports, []);
  const other = await connected(t, store, { user: "other", keys: await pair() });
  assert.equal((await other.connect(atLaunch)([inputTick])).ok, true);
  assert.deepEqual(other.launches.map(model => model.added), [[tick.op]]);
});

test("a concurrent never retires a warm launch grant and fences signing races", async t => {
  const store = denials();
  const ask = await fixture(), promoted = await fixture({ before: time, priv: { askedFor: [tick], canAskFor: [] } });
  const first = await connected(t, store), second = await connected(t, store, { answer: "never" });
  const run = first.connect(promoted);
  assert.ok((await run([inputTick])).ok);
  assert.ok((await run([inputTick])).ok);
  assert.equal(first.launches.length, 1);
  assert.ok((await second.connect(ask)([effects])).ok);
  await refusal(run([inputTick]));
  assert.equal(first.launches.length, 1);
  assert.deepEqual(first.receipts.map(row => row.decision), ["grant", "revoke"]);
  assert.deepEqual(promoted.trace.allowed, [[tick.op], [tick.op], []]);

  const racing = denials();
  const refusing = await connected(t, racing, { answer: "never" });
  const granting = await connected(t, racing, {
    async append() { await refusing.connect(ask)([effects]); return true; },
  });
  await refusal(granting.connect(promoted)([inputTick]));
  assert.equal(racing.rows.size, 1);
  assert.equal(promoted.trace.allowed.length, 3);
});

test("missing denial storage or an invalid wallet signature cannot open either prompt", async t => {
  const store = denials(), ask = await fixture();
  const first = await connected(t, store, { answer: "never" });
  assert.ok((await first.connect(ask)([effects])).ok);
  const deny = await expected(ask.input.bytes, result({ status: "deny" }));
  for (const storage of [store, { read() { throw Error("private fault"); } }]) {
    const wallet = await connected(t, storage, { keys: await pair() });
    const launch = await fixture({ before: time, priv: { askedFor: [tick], canAskFor: [] } });
    await refusal(wallet.connect(launch)([inputTick]));
    assert.deepEqual(launch.trace.allowed, []);
    assert.deepEqual((await wallet.connect(ask)([effects, records])).results, [deny]);
    assert.deepEqual(wallet.prompts, []);
    assert.deepEqual(wallet.launches, []);
    assert.deepEqual(wallet.reports, ["denial-unavailable", "denial-unavailable"]);
  }
});

test("logout while screening launch permissions aborts storage before a prompt or guest can start", async t => {
  const started = Promise.withResolvers(), held = Promise.withResolvers();
  const session = await connected(t, { read(key, signal) { started.resolve(signal); return held.promise; } });
  const launch = await fixture({ before: time, priv: { askedFor: [tick], canAskFor: [] } });
  const pending = session.connect(launch)([inputTick]);
  const signal = await started.promise;
  session.session.abort();
  held.resolve(null);
  await refusal(pending, "revoked");
  assert.equal(signal.aborted, true);
  assert.deepEqual(session.launches, []);
  assert.deepEqual(session.receipts, []);
  assert.deepEqual(launch.trace.allowed, []);
});

test("oracle: a signed one-off receipt reaches Wasm before a metered tick but never becomes a launch grant", async () => {
  const { run, trace, input, policy } = await fixture({ after: time });
  const outcome = await run([effects, inputTick, records]);
  assert.equal(outcome.ok, true, outcome.reason);
  assert.deepEqual(trace.allowed, [[]]);
  assert.deepEqual(trace.phase, ["pause", "resume"]);
  assert.equal(trace.prompts[0].allowStanding, false);
  const [{ id, bytes, file }] = trace.entries;
  assert.equal(descriptor(file), id);
  assert.equal(digest(bytes), file.hash);
  const { record, signature } = JSON.parse(new TextDecoder().decode(bytes));
  assert.ok(await verifyDecision(wallet.publicKey, { record, signature: Buffer.from(signature, "hex") }));
  const { grant } = JSON.parse(record);
  assert.equal(grant.maxUses, 1);
  assert.equal(grant.lifetime, "once");
  assert.deepEqual(outcome.results, [await expected(input.bytes,
    result({ status: "grant", capability: { id, ...grant } }), { cap: "time.tick", interval: 50, now: 100 })]);
  assert.equal(outcome.metering.effects, 2);
  assert.ok(outcome.metering.fuel > 512 && outcome.metering.inputBytes > 0);
  assert.deepEqual(outcome.events, []);
  assert.deepEqual(policy.list(), []);
  await refusal(run([effects, inputTick, inputTick]));
  assert.equal(trace.entries.length, 2);
});

test("oracle: exact graph read authority, shared bandwidth and use caps hold across repeated reads", async () => {
  const h = await fixture({ before: request(read), after: graph() });
  h.extra.prompt = () => [{ action: "session", maxUses: 2 }];
  let lookups = 0;
  h.host.publicGraph = { policy: "public", resolve() { ++lookups; return { visibility: "public" }; } };
  const outcome = await h.run([effects, effects, effects, records]);
  assert.equal(outcome.ok, true, outcome.reason);
  assert.equal(lookups, 4);
  assert.equal(outcome.metering.effects, 3);
  assert.equal(outcome.metering.bandwidthBytes, 2 * blob.length);
  assert.equal(outcome.events.length, 2);
  for (const event of outcome.events) assert.deepEqual(event.bytes, blob);
  await refusal(h.run([effects, effects, effects, effects]));
  assert.equal(lookups, 8);
  h.host.budget = { bandwidthBytes: blob.length - 1 };
  await refusal(h.run([effects, effects]), "bandwidthBytes");
  const other = await fixture({ before: request(read), after: graph(digest(encode("different"))) });
  await refusal(other.run([effects, effects]));
});

test("oracle: no opt-in, replay and guest-crafted grants can never cause a live prompt or launch authorization", async () => {
  const h = await fixture();
  await refusal(h.run([effects], { replay: [] }), "replay");
  delete h.host.escalation;
  await refusal(h.run([effects], { escalation: h.extra, grants: [tick.op], permissionPort: {} }));
  assert.deepEqual(h.trace.phase, []);
  const forged = await fixture({ before: time });
  await refusal(forged.run([inputTick], { grants: [tick.op], capability: { scope: tick } }));
  assert.deepEqual(forged.trace.entries, []);
});

test("oracle: denial, dismissal, no-additional and forged fields yield the identical Wasm denial", async () => {
  for (const kind of ["denied", "dismissed", "blocked", "forged", "standing", "storage"]) {
    const before = request(tick, kind === "forged" ? { grant: { scope: tick, lifetime: "session" } } : {});
    const h = await fixture({ before, after: before, priv: { noAdditional: kind === "blocked" } });
    if (kind === "dismissed") h.extra.prompt = () => null;
    if (kind === "denied") h.extra.prompt = () => [{ action: "deny" }];
    if (kind === "standing") h.extra.prompt = () => [{ action: "standing" }];
    if (kind === "storage") h.extra.retain = () => null;
    const outcome = await h.run([effects, effects, records]);
    assert.equal(outcome.ok, true, kind + " " + outcome.reason);
    assert.equal(outcome.metering.effects, 1);
    assert.deepEqual(outcome.results, [await expected(h.input.bytes, result({ status: "deny" }))]);
    if (kind === "blocked" || kind === "forged") assert.deepEqual(h.trace.phase, []);
  }
});

test("oracle: narrowed expiry and withdrawal are checked again before returning graph bytes", async () => {
  for (const kind of ["expires", "withdraw", "hidden"]) {
    const h = await fixture({ before: request(read), after: graph() });
    h.extra.prompt = () => [{ action: "session", expires: Date.now() + 30_000 }];
    let resolved = 0;
    h.host.publicGraph = { policy: "public", resolve() {
      if (++resolved === 2) {
        if (kind === "expires") h.trace.elapsed = 60_000;
        if (kind === "withdraw") h.host.grants.clear();
        if (kind === "hidden") h.host.status = () => "revoked";
      }
      return { visibility: "public" };
    } };
    await refusal(h.run([effects, effects]), kind === "hidden" ? "revoked" : "capability");
    assert.equal(resolved, 2);
  }
});

test("oracle: permission settlement cannot exceed effects, input or host wall budgets", async () => {
  const h = await fixture();
  h.host.budget = { effects: 0 };
  await refusal(h.run([effects]), "effects");
  assert.deepEqual(h.trace.phase, []);
  h.host.budget = { inputBytes: 1 };
  await refusal(h.run([effects]), "inputBytes");
  h.host.budget = { timeMs: 1000 };
  let cancelled = false;
  h.extra.prompt = (_, signal) => new Promise(() => signal.addEventListener("abort", () => { cancelled = true; }));
  const expired = await refusal(h.run([effects]), "time");
  assert.equal(cancelled, true);
  assert.equal(expired.metering.effects, 1);
  assert.equal(expired.metering.partial, true);
});

test("oracle: revoking a run during its prompt aborts the worker and prevents a signed decision", async () => {
  const h = await fixture();
  h.extra.prompt = () => {
    void h.policy.revoke("example", "counter");
    return [{ action: "once" }];
  };
  await refusal(h.run([effects]), "revoked");
  assert.deepEqual(h.trace.entries, []);
});

test("oracle: a stalled private journal cannot keep the host paused after revocation", async () => {
  const h = await fixture();
  let cancelled = false;
  h.extra.retain = (_, signal) => {
    signal.addEventListener("abort", () => { cancelled = true; });
    void h.policy.revoke("example", "counter");
    return new Promise(() => {});
  };
  await refusal(h.run([effects]), "revoked");
  assert.equal(cancelled, true);
  assert.deepEqual(h.trace.phase, ["pause", "resume"]);
});

function asks() {
  const first = request(tick).requests[0];
  const second = { ...request(read).requests[0], id: "read" };
  return { before: { requests: [first, second] }, after: { requests: [second] } };
}
const allowedTogether = attributes => rideAlongPolicy({ user: "fixture", attributes,
  rules: [{ effect: "share", when: { field: "maxUses", lte: 3 } }] });

test("wallet policy at open shares only eligible asks and keeps each signed result in guest order", async () => {
  for (const [together, rideAlong] of [[false, undefined], [true, allowedTogether()], [false, rideAlongPolicy({ user: "fixture", rules: [
    { effect: "share", when: { field: "maxUses", lte: 3 } },
    { effect: "separate", when: { field: "op", is: "graph.get" } },
  ] })]]) {
    const h = await fixture({ ...asks(), rideAlong, priv: { canAskFor: [tick] } });
    h.extra.prompt = model => {
      h.trace.prompts.push(model);
      return model.requests.map(({ scope }) => ({ action: scope.op === tick.op ? "once" : "deny" }));
    };
    const outcome = await h.run([effects, records]);
    assert.equal(outcome.ok, true, outcome.reason);
    assert.deepEqual(h.trace.allowed, [[]]);
    assert.deepEqual(h.trace.prompts.map(p => p.requests.length), together ? [2] : [1, 1]);
    assert.match(h.trace.prompts.at(-1).requests.at(-1).warning, /exceeds/);
    assert.equal(outcome.metering.effects, 2);
    const events = [];
    for (const { id, bytes } of h.trace.entries) {
      const { record, signature } = JSON.parse(new TextDecoder().decode(bytes));
      assert.ok(await verifyDecision(wallet.publicKey, { record, signature: Buffer.from(signature, "hex") }));
      const { grant, outOfCeiling, scope } = JSON.parse(record);
      events.push([scope, outOfCeiling, grant && { id, ...grant }]);
    }
    assert.equal(events.length, 2);
    const capability = events[0][2];
    assert.equal(capability.maxUses, 1);
    assert.deepEqual(events, [[tick, false, capability], [read, true, null]]);
    assert.deepEqual(outcome.results, [await expected(h.input.bytes, result({ status: "grant", capability }),
      { cap: "result", id: "read", ok: true, value: { status: "deny" } })]);
    assert.deepEqual(h.policy.list(), []);
  }
});

test("the signed zone gate precedes host metadata lookup and a shared prompt never overrides an explicit block", async () => {
  for (const noAdditional of [true, false]) {
    let lookups = 0;
    const rideAlong = rideAlongPolicy({ user: "fixture", rules: [
      { effect: "share", when: { field: "maxUses", lte: 3 } },
      { effect: "block", when: { field: "namespace", is: "vault" } },
    ], attributes(query) {
      ++lookups;
      assert.deepEqual(Object.keys(query), ["app", "publisher", "buildSha256", "op", "ref"]);
      return { namespace: query.op === tick.op ? "vault" : "public" };
    } });
    const h = await fixture({ ...asks(), rideAlong, priv: { noAdditional } });
    const outcome = await h.run([effects, records]);
    assert.equal(outcome.ok, true, outcome.reason);
    assert.equal(lookups === 0, noAdditional);
    assert.deepEqual(h.trace.prompts.flatMap(m => m.requests.map(r => r.scope)), noAdditional ? [] : [read]);
    assert.deepEqual(h.trace.allowed, [[]]);
  }
});

test("a disappeared ask cannot receive a staged result and group presentation remains bounded", async () => {
  const h = await fixture({ before: asks().before, rideAlong: allowedTogether() });
  h.extra.prompt = () => [{ action: "deny" }, { action: "once" }];
  const outcome = await h.run([effects, records]);
  assert.equal(outcome.ok, true, outcome.reason);
  assert.equal(outcome.metering.effects, 2);
  assert.equal(h.trace.entries.length, 2);
  assert.deepEqual(outcome.results, [await expected(h.input.bytes, result({ status: "deny" }))]);

  const capped = await fixture({ ...asks(), rideAlong: allowedTogether() });
  capped.host.budget = { effects: 1 };
  await refusal(capped.run([effects]), "effects");
  assert.deepEqual(capped.trace.prompts.map(m => m.requests.length), [1]);
  const stopped = await fixture({ ...asks(), rideAlong: allowedTogether() });
  const release = new AbortController();
  stopped.host.releaseSignal = release.signal;
  let shown;
  stopped.extra.prompt = model => {
    shown = model.requests.length;
    release.abort();
    return [{ action: "once" }, { action: "once" }];
  };
  await refusal(stopped.run([effects]), "revoked");
  assert.equal(shown, 2);
  assert.deepEqual(stopped.trace.entries, []);
});

test("a signed later scope needs live inventory and warns before exceeding a declared limit", async () => {
  const expires = Date.now() + 60_000;
  const scope = { ...read, namespace: "team-*", path: "images/*", expires, maxUses: 2 };
  for (const mode of ["inside", "wrong-home", "off-path", "deep", "absent", "late", "over", "withdrawn"]) {
    const before = request(read, { maxUses: mode === "over" ? 3 : 2, expires: mode === "late" ? expires + 1 : expires });
    const warned = mode === "over" || mode === "late";
    const allow = mode === "inside" || mode === "withdrawn" || warned;
    const h = await fixture({ before, after: allow ? graph() : {}, priv: { canAskFor: [scope] } });
    let path = mode === "off-path" ? "art/1" : mode === "deep" ? "images/1/2" : "images/1";
    h.host.publicGraph = { policy: "public", scopeFor: ({ ref }) => mode === "absent" || ref !== read.ref ?
      undefined : { namespace: mode === "wrong-home" ? "other" : "team-a", path },
    resolve() {
      if (mode === "withdrawn") path = "private/1";
      return { visibility: "public" };
    } };
    if (mode === "withdrawn") await refusal(h.run([effects, effects]));
    else if (allow) {
      const ok = await h.run([effects, effects]);
      assert.equal(ok.ok, true, ok.reason);
      assert.deepEqual(ok.events[0].bytes, blob);
      assert.equal(Boolean(h.trace.prompts[0].requests[0].warning), warned);
      const envelope = JSON.parse(new TextDecoder().decode(h.trace.entries[0].bytes));
      assert.equal(JSON.parse(envelope.record).outOfCeiling, warned);
    } else {
      const outcome = await h.run([effects, records]);
      assert.deepEqual(outcome.results, [await expected(h.input.bytes, result({ status: "deny" }))]);
      assert.deepEqual(h.trace.prompts, []);
      assert.deepEqual(h.trace.entries, []);
    }
  }
});

test("a signed launch scope charges reads before delivery, including replay and a changed live binding", async () => {
  const scope = { ...read, namespace: "studio", path: "art/**", maxUses: 1 };
  const h = await fixture({ before: graph(), after: graph(), priv: { askedFor: [scope], canAskFor: [] } });
  const policy = createLaunchPolicy({ user: "fixture", keys: wallet,
    prompt: model => ({ selected: model.added }), append: () => true });
  const inventory = { namespace: "studio", path: "art/graphic" };
  h.host.publicGraph = { policy: "public", scopeFor: () => inventory, resolve: () => ({ visibility: "public" }) };
  const open = (actions, replay) => policy.open({ ...h.input, actions, replay }, h.host);
  const first = await open([effects]);
  assert.equal(first.ok, true, first.reason);
  assert.deepEqual(first.events[0].bytes, blob);
  await refusal(open([effects, effects]));
  await refusal(open([effects, effects], [...first.events, ...first.events]));
  h.host.publicGraph.resolve = () => {
    inventory.path = "other/graphic";
    return { visibility: "public" };
  };
  await refusal(open([effects]));
});

test("no-additional blocks a larger request for the same initial key before grouping or prompting", async () => {
  const before = request(tick, { maxUses: 2 });
  const h = await fixture({ before, priv: { askedFor: [{ ...tick, maxUses: 1 }],
    canAskFor: [], noAdditional: true } });
  let consulted = false;
  h.extra.classify = () => { consulted = true; return "share"; };
  const outcome = await h.run([effects, records]);
  assert.equal(consulted, false);
  assert.deepEqual(h.trace.prompts, []);
  assert.deepEqual(h.trace.entries, []);
  assert.deepEqual(outcome.results, [await expected(h.input.bytes, result({ status: "deny" }))]);
});

function keptFixture(t) {
  const storage = catalogDb(), store = denials(), invalid = new Set();
  t.after(storage.close);
  const standing = { storage, provider: "home", active: (_, __, id) => !invalid.has(id) };
  const start = (answer = "deny", overrides) => connected(t, store, { standing, answer, ...overrides });
  const view = keptGrants({ ...standing, user: "fixture", keys: wallet, signal: new AbortController().signal,
    blocked: async () => false });
  const current = async () => (await view.saved()).grants;
  return { storage, store, standing, start, view, current, invalid };
}

test("explicit kept decision survives a new wallet with its original narrowed cap, without issuing another grant", async t => {
  const { start, current } = keptFixture(t);
  const h = await fixture({ after: time });
  const first = await start({ action: "standing", maxUses: 2 });
  assert.ok((await first.connect(h)([effects, inputTick])).ok);
  assert.equal(first.prompts[0].allowStanding, true);
  const [saved] = await current();
  assert.equal(saved.uses, 1);
  assert.equal(saved.maxUses, 2);
  assert.equal(saved.id, h.trace.entries[0].id);
  first.session.abort();
  const second = await start();
  const outcome = await second.connect(h)([effects, inputTick, records]);
  const capability = { id: saved.id, scope: tick, expires: saved.expires, maxUses: 1,
    lifetime: "standing", session: null };
  assert.deepEqual(outcome.results, [await expected(h.input.bytes, result({ status: "grant", capability }),
    { cap: "time.tick", interval: 50, now: 100 })]);
  assert.deepEqual(second.prompts, []);
  assert.deepEqual(second.launches, []);
  assert.equal(h.trace.entries.length, 1);
  assert.deepEqual(await current(), []);
  const last = await start();
  await refusal(last.connect(h)([effects, inputTick]));
  assert.equal(last.prompts.length, 1);
});

test("a single remaining use cannot be spent in two concurrent runs", async t => {
  const { start, current } = keptFixture(t);
  const h = await fixture({ after: time });
  assert.ok((await (await start({ action: "standing", maxUses: 1 })).connect(h)([effects])).ok);
  const a = await start(), b = await start();
  const results = await Promise.all([a, b].map(wallet => wallet.connect(h)([effects, inputTick])));
  assert.equal(results.filter(row => row.ok).length, 1);
  assert.equal(results.find(row => !row.ok).reason, "capability");
  assert.deepEqual(await current(), []);
});

test("withdrawal takes effect in an active read and cannot retire a replacement", async t => {
  const { start, view, current } = keptFixture(t);
  const h = await fixture({ before: request(read), after: graph() });
  const entered = Promise.withResolvers(), release = Promise.withResolvers();
  h.host.publicGraph = { policy: "public", resolve() { entered.resolve(); return release.promise; },
    local: () => blob };
  const first = await start("standing");
  const run = first.connect(h)([effects, effects]);
  await entered.promise;
  const [saved] = await current();
  assert.equal(saved.uses, 1);
  const revoke = () => view.revoke(saved.publisher, saved.app, saved.id, saved.selected[0]);
  assert.equal(await revoke(), true);
  release.resolve({ visibility: "public" });
  await refusal(run);
  assert.deepEqual(await current(), []);
  const next = await start("standing");
  assert.ok((await next.connect(h)([effects])).ok);
  assert.equal(next.prompts.length, 1);
  assert.equal(await revoke(), false);
  assert.notEqual((await current())[0].id, saved.id);
});

test("a changed account, provider, app key, admission or clock never inherits the decision", async t => {
  const { start, standing, current, invalid } = keptFixture(t);
  const h = await fixture({ after: time });
  assert.ok((await (await start({ action: "standing", expires: Date.now() + 45000 })).connect(h)([effects])).ok);
  const [grant] = await current();
  for (const other of [{ user: "someone", keys: await pair() }, { standing: { ...standing, provider: "other" } },
    { now: () => grant.expires }]) {
    const session = await start("deny", other);
    await refusal(session.connect(h)([effects, inputTick]));
    assert.equal(session.prompts.length, 1);
  }
  const change = await fixture({ after: time, priv: { canAskFor: [tick] } });
  await refusal((await start()).connect(change)([effects, inputTick]));
  const original = h.extra.appKey;
  h.extra.appKey = "b".repeat(64);
  await refusal((await start()).connect(h)([effects, inputTick]));
  h.extra.appKey = original;
  invalid.add(grant.id);
  await refusal((await start()).connect(h)([effects, inputTick]));
  assert.deepEqual(await current(), []);
});

test("a permanent refusal or unreadable signed usage prevents reuse and silent replacement", async t => {
  const { start, current, store, storage } = keptFixture(t);
  const h = await fixture({ after: time });
  assert.ok((await (await start("standing")).connect(h)([effects])).ok);
  const never = await connected(t, store, { answer: "never" });
  await refusal(never.connect(h)([effects]));
  assert.equal(store.rows.size, 1);
  const fresh = await start("standing");
  await refusal(fresh.connect(h)([effects, inputTick]));
  assert.deepEqual(fresh.prompts, []);
  store.rows.clear();
  storage.sql.exec("UPDATE wallet_kept SET revision=revision+1,proof='{}'");
  await assert.rejects(current(), /kept-grant-unavailable/);
  const broken = await start("standing");
  await refusal(broken.connect(h)([effects, inputTick]));
  assert.deepEqual(broken.prompts, []);
});

test("warned grants stay labeled and temporary choices never persist", async t => {
  const { start, current } = keptFixture(t);
  const h = await fixture({ after: time, priv: { canAskFor: [] } });
  for (const answer of ["session", "once", "standing"]) {
    const session = await start(answer);
    assert.ok((await session.connect(h)([effects, inputTick])).ok);
    assert.ok(session.prompts[0].requests[0].warning);
    if (answer !== "standing") assert.deepEqual(await current(), []);
  }
  assert.equal((await current())[0].warning, true);
});

test("a trusted touch keeps a narrowed grant for review and withdrawal in a fresh wallet",
  { skip: !process.env.CHROME_BIN, timeout: 60000 }, async t => {
    const { chromium } = await import("playwright-core");
    const { build } = await import("esbuild");
    const script = (await build({ stdin: { resolveDir: process.cwd(), contents: [
      'export { showLaunchGrants } from "./player/isolation/grant-view.mjs";',
      'export { readerPrompt } from "./player/isolation/reader-prompt.mjs";',
    ].join("\n") },
      bundle: true, format: "esm", write: false })).outputFiles[0].contents;
    const { start, view, current } = keptFixture(t);
    const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
    t.after(() => browser.close());
    const page = await browser.newPage({ viewport: { width: 390, height: 820 }, hasTouch: true });
    await page.route("**/*", route => {
      const url = route.request().url();
      if (url === "https://wallet.test/") return route.fulfill({ contentType: "text/html",
        body: '<!doctype html><meta name="viewport" content="width=device-width"><main></main>' });
      if (url === "https://wallet.test/grants.mjs")
        return route.fulfill({ contentType: "text/javascript", body: Buffer.from(script) });
      return route.abort();
    });
    await page.exposeFunction("reviewKept", () => view.saved());
    await page.exposeFunction("withdrawKept", view.revoke);
    await page.goto("https://wallet.test/");
    const h = await fixture({ after: time });
    h.host.budget = { timeMs: 30_000 };
    const first = await start(model => page.evaluate(async model => {
      const { readerPrompt } = await import("./grants.mjs");
      const signal = new AbortController().signal;
      const display = { kind: "web", surface: document.querySelector("main") };
      return readerPrompt(display, model, "apps/fixture", signal, () => true)(model, signal);
    }, model));
    const outcome = first.connect(h)([effects, inputTick]);
    const select = page.locator("dialog select");
    assert.equal(await select.inputValue(), "deny");
    await select.selectOption("standing");
    await page.getByLabel(/Maximum uses/).fill("2");
    await page.getByRole("button", { name: "Apply choices" }).tap();
    assert.ok((await outcome).ok);
    first.session.abort();
    await page.reload();
    await page.evaluate(async () => {
      const { showLaunchGrants } = await import("./grants.mjs");
      const signal = new AbortController().signal;
      const policy = { list: () => [], subscribe() {} };
      const kept = { saved: window.reviewKept, revoke: window.withdrawKept, subscribe() {} };
      showLaunchGrants(document.querySelector("main"), policy, signal, undefined, signal, kept);
    });
    const row = page.locator("article");
    assert.match(await row.innerText(), /Maximum 2 attempts across sessions/);
    assert.equal(await row.locator("dd").nth(1).innerText(), "1");
    const button = row.getByRole("button");
    await button.evaluate(node => node.click());
    assert.equal((await current()).length, 1);
    await button.tap();
    await page.getByText("Grant revoked.", { exact: true }).waitFor();
    assert.deepEqual(await current(), []);
    const next = await start();
    await refusal(next.connect(h)([effects, inputTick]));
    assert.equal(next.prompts.length, 1);
  });
