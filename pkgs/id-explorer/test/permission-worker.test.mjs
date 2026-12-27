import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { Worker } from "node:worker_threads";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { rideAlongPolicy } from "../player/isolation/conditions.mjs";
import { escalationState } from "../player/isolation/escalation.mjs";
import { createLaunchPolicy, verifyDecision } from "../player/isolation/launch.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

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
