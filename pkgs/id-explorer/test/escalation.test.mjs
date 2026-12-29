import { androidEscalationPrompt } from "../player/isolation/android-prompt.mjs";
import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { createEscalation, escalationState } from "../player/isolation/escalation.mjs";

// Oracles are the #32571 zone, denial and lifetime rules, an independent
// signature and descriptor check and the observed host call sequence.
const encode = value => new TextEncoder().encode(value);
const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const authority = await pair(), keys = await pair();
const sign = async (keys, message) => new Uint8Array(
  await crypto.subtle.sign("Ed25519", keys.privateKey, encode(message)));
const verify = (key, message, signature) => crypto.subtle.verify("Ed25519", key, signature, encode(message));
const domain = "id.host.privilege/v1\n";
const tick = { op: "time.tick" };
const read = digit => ({ op: "graph.get", ref: "content/raw-blake3-256." + digit.repeat(64) });
const zones = { askedFor: [tick], canAskFor: [read("a")], noAdditional: false };
const once = { action: "once" }, deny = { status: "deny" };
const start = Date.now(), expires = start + 60 * 60_000;
const effect = (scope = read("a"), args = {}) => ({
  id: "request", cap: "permission.request", args: { scope, maxUses: 5, expires, ...args },
});

// Exercise the host interface with real Ed25519 keys on the standalone
// branch. Run the same tests against #32570 once the branches are combined.
const dependencies = process.env.ID_ESCALATION_LAUNCH === "1" ?
  await import("../player/isolation/launch.mjs") : {
    async verifiedLaunch({ record, signature }, host) {
      if (!await verify(host.authority, record, signature)) throw Error("admission");
      if (host.status() !== "active") throw Error("revoked");
      const { app, publisher, buildSha256, expires, priv, libraries } = JSON.parse(record);
      return { app, publisher, buildSha256, expires, priv, libraries };
    },
    async signDecision(keys, event) {
      const record = JSON.stringify(event);
      return { record, signature: await sign(keys, domain + record) };
    },
    verifyDecision: (key, proof) => verify(key, domain + proof.record, proof.signature),
  };

async function fixture({ answer = () => [once], policy = {}, priv = zones, build = "e", libraries = [] } = {}) {
  const trace = { now: start, status: "active", sequence: [], prompts: [], retained: [] };
  const record = JSON.stringify({
    schema: "id.roc.admission/v1", app: "counter", publisher: "example", buildSha256: build.repeat(64),
    expires, abi: "id.roc-web-wasm/v1", route: "first-party", approval: "1".repeat(64), libraries, priv,
  });
  const input = { record, signature: await sign(authority, record) };
  const host = {
    verifiedLaunch: dependencies.verifiedLaunch, signDecision: dependencies.signDecision,
    verifyDecision: dependencies.verifyDecision, keys, authority: authority.publicKey,
    grants: new Set(["time.tick", read("a").ref, read("b").ref]),
    actor: "user", appKey: "d".repeat(64), session: "play-1", state: escalationState(),
    now: () => trace.now, status: () => trace.status,
    pause() { trace.sequence.push("pause"); return () => trace.sequence.push("resume"); },
    prompt(model, signal) {
      trace.sequence.push("prompt");
      trace.prompts.push(model);
      return answer(model, signal, trace);
    },
    retain(item) {
      trace.sequence.push("retain");
      trace.retained.push(item);
      return item.id;
    },
    ...policy,
  };
  const gate = await createEscalation(input, host);
  return { ...gate, input, host, trace };
}

async function evidence({ id, file, bytes }) {
  assert.equal(descriptor(file), id);
  assert.equal(file.hash, digest(bytes));
  assert.equal(file.size, bytes.length);
  const { record, signature } = JSON.parse(new TextDecoder().decode(bytes));
  assert.equal(await verify(keys.publicKey, domain + record, Buffer.from(signature, "hex")), true);
  return JSON.parse(record);
}

test("declared request pauses execution and privately records a signed single use before resuming", async () => {
  const { request, trace, input } = await fixture();
  const result = await request(effect(read("a"), { reason: "Read private reason", context: "Private context" }));
  assert.deepEqual(trace.sequence, ["pause", "prompt", "retain", "resume"]);
  const [model] = trace.prompts, [ask] = model.requests;
  assert.equal(model.app, "counter");
  assert.deepEqual(model.priv, zones);
  assert.equal(ask.warning, null);
  assert.equal(ask.reason, "Read private reason");
  assert.equal(ask.context, "Private context");
  const event = await evidence(trace.retained[0]);
  assert.equal(event.admission, digest(encode(input.record)));
  assert.equal(event.outOfCeiling, false);
  assert.equal(event.appKey, "d".repeat(64));
  assert.equal(event.decision, "grant");
  assert.equal(event.buildSha256, model.buildSha256);
  assert.equal(event.session, "play-1");
  assert.doesNotMatch(JSON.stringify(event), /private reason|Private context/);
  assert.deepEqual(event.grant, { scope: read("a"), expires, maxUses: 1, lifetime: "once", session: "play-1" });
  assert.deepEqual(result, { status: "grant", capability: { id: trace.retained[0].id, ...event.grant } });
});

test("only explicit standing grants survive a session and shorter use and expiry limits survive signing", async () => {
  for (const action of ["session", "standing"]) {
    const shortened = expires - 5000;
    const { request, trace } = await fixture({ answer: () => [{ action, maxUses: 2, expires: shortened }] });
    const result = await request(effect(read("b")));
    assert.equal(result.status, "grant");
    assert.match(trace.prompts[0].requests[0].warning, /exceeds/);
    const event = await evidence(trace.retained[0]);
    assert.equal(event.outOfCeiling, true);
    assert.deepEqual(event.requested, { expires, maxUses: 5 });
    assert.deepEqual(event.grant, { scope: read("b"), maxUses: 2, expires: shortened,
      session: action === "standing" ? null : "play-1", lifetime: action });
  }
});

test("no-additional blocks declared-later and undeclared requests before classification", async () => {
  const classified = [];
  const { request, trace } = await fixture({ priv: { ...zones, noAdditional: true },
    policy: { classify(ask) { classified.push(ask); return "share"; } } });
  for (const digit of ["a", "b"]) assert.deepEqual(await request(effect(read(digit))), deny);
  assert.deepEqual(classified, []);
  assert.deepEqual(trace.sequence, []);
  assert.equal((await request(effect(tick))).status, "grant");
  assert.equal(trace.prompts[0].requests[0].warning, null);
});

test("denial, dismissal and permanent refusal look identical, cooldown and permanence span builds", async () => {
  for (const choice of [null, [{ action: "deny" }], [{ action: "never" }]]) {
    const state = escalationState();
    const first = await fixture({ answer: () => choice, policy: { state } });
    assert.deepEqual(await first.request(effect()), deny);
    const event = await evidence(first.trace.retained[0]);
    const permanent = choice?.[0].action === "never";
    assert.equal(event.decision, permanent ? "never" : "deny");
    assert.equal(event.grant, null);
    const next = await fixture({ build: "b", policy: { state, session: "play-2" } });
    assert.deepEqual(await next.request(effect()), deny);
    assert.deepEqual(next.trace.sequence, []);
    assert.equal((await next.request(effect(tick))).status, "grant");
    next.trace.now += 300_000;
    assert.equal((await next.request(effect())).status, permanent ? "deny" : "grant");
  }
});

test("queued duplicates collapse, per-app rate limits apply across sessions and expire", async () => {
  const policy = { maxRequests: 2, state: escalationState() };
  const { request, trace } = await fixture({ policy });
  const first = request(effect());
  assert.deepEqual(await request(effect()), { status: "pending" });
  assert.equal((await first).status, "grant");
  assert.equal((await request(effect(tick))).status, "grant");
  assert.equal(trace.prompts.length, 2);
  const next = await fixture({ policy });
  assert.deepEqual(await next.request(effect(read("b"))), deny);
  assert.deepEqual(next.trace.sequence, []);
  next.trace.now += 60_000;
  assert.equal((await next.request(effect(read("b")))).status, "grant");
});

test("no default ride-along, positive user rule batches with separate choices, blocks stay invisible", async () => {
  const separate = await fixture();
  await Promise.all([separate.request(effect()), separate.request(effect(tick))]);
  assert.deepEqual(separate.trace.prompts.map(p => p.requests.length), [1, 1]);
  const seen = [];
  const { request, trace } = await fixture({
    policy: { classify(ask) { seen.push(ask); return ask.scope.op === "graph.get" ? "share" : "block"; } },
    answer: () => [once, { action: "deny" }],
  });
  const results = await Promise.all([request(effect()), request(effect(read("b"))), request(effect(tick))]);
  assert.equal(results[0].status, "grant");
  assert.deepEqual(results.slice(1), [deny, deny]);
  assert.deepEqual(Object.keys(seen[0]).sort(), ["expires", "maxUses", "scope"]);
  assert.deepEqual(trace.prompts.map(p => p.requests.length), [2]);
  assert.equal(trace.prompts[0].requests[0].warning, null);
  assert.match(trace.prompts[0].requests[1].warning, /exceeds/);
  assert.equal(trace.retained.length, 2);
});

test("a delayed timer cannot let a stale shared sheet grant access or record a permanent denial", async () => {
  for (const [timeoutMs, lifetime] of [[60_000, 1000], [1000, 60_000]]) {
    const { request, trace } = await fixture({
      policy: { timeoutMs, classify: () => "share" },
      answer(model, signal, trace) {
        if (model.requests.length === 1) return [once];
        trace.now += Math.min(timeoutMs, lifetime);
        return [once, { action: "never" }];
      },
    });
    const replies = await Promise.all([request(effect()), request(effect(tick, { expires: start + lifetime }))]);
    assert.deepEqual(replies, [deny, deny]);
    assert.deepEqual(trace.sequence, ["pause", "prompt", "retain", "retain", "resume"]);
    for (const item of trace.retained) assert.equal((await evidence(item)).decision, "deny");
    trace.now += 300_000;
    assert.equal((await request(effect(tick))).status, "grant");
  }
});

test("invalid scopes, app styling, text controls and malformed effects never reach the host dialog", async () => {
  const { request, trace } = await fixture();
  for (const invalid of [null, {}, { ...effect(), cap: "graph.get" }, { ...effect(), style: {} },
    effect({ op: "graph.get", ref: "*" }), effect({ ...tick, foo: true }), effect({ op: "network" }),
    ...[{ style: {} }, { maxUses: 0 }, { expires: start }, { reason: "\u202eOverride" },
      { context: "a".repeat(513) }].map(args => effect(tick, args))]) {
    assert.deepEqual(await request(invalid), deny);
  }
  assert.deepEqual(trace.sequence, []);
});

test("invalid choice, scope substitution and attempted widening never grant", async () => {
  for (const choice of [{}, { action: "permanent" }, { ...once, expires: expires + 1 },
    { ...once, scope: tick }, { ...once, maxUses: 6 }, { ...once, maxUses: 0 }]) {
    const { request, trace } = await fixture({ answer: () => [choice] });
    assert.deepEqual(await request(effect()), deny);
    assert.equal((await evidence(trace.retained[0])).decision, "deny");
  }
});

test("signature tampering, release withdrawal and failed retention all prevent grants", async () => {
  const { host, input } = await fixture();
  input.signature[0] ^= 1;
  await assert.rejects(createEscalation(input, host));
  const withdrawn = await fixture({ answer(model, signal, trace) { trace.status = "revoked"; return [once]; } });
  assert.deepEqual(await withdrawn.request(effect()), deny);
  assert.deepEqual(withdrawn.trace.sequence, ["pause", "prompt", "resume"]);
  for (const policy of [{ retain: () => "wrong-id" }, { signDecision: async (keys, event) =>
    ({ record: JSON.stringify(event), signature: new Uint8Array(64) }) }]) {
    const gate = await fixture({ policy });
    assert.deepEqual(await gate.request(effect()), deny);
    assert.equal(gate.trace.sequence.at(-1), "resume");
  }
});

test("withdrawal interrupts a stuck prompt and empties the pending queue without issuing any grant", async () => {
  const release = new AbortController();
  const { request, trace, host } = await fixture({ policy: { releaseSignal: release.signal },
    answer() { release.abort(); return new Promise(() => {}); } });
  assert.deepEqual(await Promise.all([request(effect()), request(effect(tick))]), [deny, deny]);
  assert.deepEqual(trace.sequence, ["pause", "prompt", "resume"]);
  assert.equal(host.state.waiting.size, 0);
  assert.deepEqual(await request(effect()), deny);
});

test("revocation during retention prevents release and close bars future requests", async () => {
  const gate = await fixture();
  gate.host.retain = ({ id }) => { gate.close(); return id; };
  assert.deepEqual(await gate.request(effect()), deny);
  assert.deepEqual(await gate.request(effect()), deny);
  assert.deepEqual(gate.trace.sequence, ["pause", "prompt", "resume"]);
});

test("user consent cannot override the host ceiling or loss of that ceiling during a decision", async () => {
  const grants = new Set([read("a").ref]);
  const gate = await fixture({ policy: { grants }, answer() { grants.clear(); return [once]; } });
  assert.deepEqual(await gate.request(effect(tick)), deny);
  assert.deepEqual(gate.trace.sequence, []);
  assert.deepEqual(await gate.request(effect()), deny);
  assert.deepEqual(gate.trace.sequence, ["pause", "prompt", "resume"]);
});

function androidFixture(t) {
  const { port1, port2 } = new MessageChannel();
  const win = {}; win.top = win;
  const surface = { ownerDocument: { defaultView: win }, isConnected: true, inert: false, style: { opacity: "1" } };
  const bridge = androidEscalationPrompt(surface, port1);
  t.after(() => { bridge.disconnect(); port2.close(); });
  const receive = () => new Promise(resolve => port2.addEventListener("message", e => resolve(JSON.parse(e.data)), { once: true }));
  port2.start();
  return { surface, ...bridge, receive, send: reply => port2.postMessage(JSON.stringify(reply)) };
}

test("the native prompt receives the signed identity and the host journals only a narrowed decision", async t => {
  const a = androidFixture(t);
  const { request, trace } = await fixture({ answer: a.prompt });
  const before = a.receive();
  const result = request(effect(read("b"), { reason: "<b>story</b>", context: "Private context" }));
  const packet = await before;
  assert.equal(packet.app, "counter");
  assert.equal(packet.publisher, "example");
  assert.equal(packet.buildSha256, "e".repeat(64));
  assert.equal(packet.launch[0].key, "time.tick");
  assert.equal(packet.later[0].key, read("a").ref);
  assert.equal(packet.requests[0].warning, true);
  assert.equal(packet.requests[0].reason, "<b>story</b>");
  assert.ok(a.surface.inert);
  assert.deepEqual(trace.sequence, ["pause", "prompt"]);
  a.send({ id: crypto.randomUUID(), choices: [once] });
  a.send({ id: packet.id, choices: [{ action: "session", maxUses: 2, expires: expires - 1000 }] });
  const response = await result;
  assert.equal(response.status, "grant");
  assert.equal(response.capability.maxUses, 2);
  assert.equal(response.capability.expires, expires - 1000);
  assert.deepEqual(trace.sequence, ["pause", "prompt", "retain", "resume"]);
  assert.equal(a.surface.inert, false);
  assert.equal(a.surface.style.opacity, "1");
  const event = await evidence(trace.retained[0]);
  assert.ok(event.outOfCeiling);
  assert.doesNotMatch(JSON.stringify(event), /story|Private context/);
});

test("Android dismissal, denial, never and excess authority all withhold the capability", async t => {
  for (const choices of [null, [{ action: "deny" }], [{ action: "never" }], [{ action: "session", maxUses: 6, expires }]]) {
    const a = androidFixture(t);
    const { request } = await fixture({ answer: a.prompt });
    const before = a.receive(), result = request(effect());
    const { id } = await before;
    a.send({ id, choices });
    assert.deepEqual(await result, deny);
    assert.equal(a.surface.inert, false);
  }
});

test("an expired native sheet denies only its request and a late reply cannot close the next sheet",
  { timeout: 5000 }, async t => {
    const a = androidFixture(t);
    const { request, trace } = await fixture({ answer: a.prompt });
    const first = a.receive(), waiting = request(effect(read("a"), { expires: start + 25 }));
    const stale = await first;
    // Even with no native reply, the host must dismiss the sheet at request expiry.
    trace.now += 25;
    assert.deepEqual(await a.receive(), { id: stale.id, cancel: true });
    assert.deepEqual(await waiting, deny);
    assert.equal(a.surface.inert, false);

    const second = a.receive(), next = request(effect(read("b")));
    const fresh = await second;
    assert.notEqual(fresh.id, stale.id);
    a.send({ id: stale.id, choices: null });
    a.send({ id: fresh.id, choices: [{ action: "session", maxUses: 2, expires: start + 5000 }] });
    const answer = await next;
    assert.equal(answer.status, "grant");
    assert.equal(answer.capability.maxUses, 2);
    assert.equal(a.surface.inert, false);
    assert.equal(trace.retained.length, 2);
    assert.equal((await evidence(trace.retained[0])).decision, "deny");
    assert.equal((await evidence(trace.retained[1])).decision, "grant");
  });

test("native cancellation dismisses the matching prompt and restores the player", async t => {
  const a = androidFixture(t);
  const stop = new AbortController();
  const { request } = await fixture({ answer: model => a.prompt(model, stop.signal) });
  const before = a.receive(), result = request(effect());
  const { id } = await before;
  const cancellation = a.receive();
  stop.abort();
  assert.deepEqual(await cancellation, { id, cancel: true });
  assert.deepEqual(await result, deny);
  assert.equal(a.surface.inert, false);
});

test("the native host ending a lease cancels the ask and denies later prompts", async t => {
  const a = androidFixture(t);
  const { request, trace } = await fixture({ answer: a.prompt });
  const before = a.receive(), result = request(effect());
  await before;
  a.send({ closed: true });
  assert.deepEqual(await result, deny);
  assert.equal(a.surface.inert, false);
  assert.equal(await a.prompt(trace.prompts[0], new AbortController().signal), null);
});

const binding = { currency: "platform", app: read("a").ref, world: read("b").ref, path: ["shop"], expires };
const charge = { ...binding, op: "currency.charge", per_tx: "9", total: "50", approval: "always" };
const balance = { ...binding, op: "currency.balance.read" };
const paymentAsk = (scope, extras) => effect({ op: scope.op, currency: scope.currency }, extras);

function nativeWallet(a, state = escalationState(), noAdditional = false) {
  const pin = "6".repeat(64);
  return fixture({ answer: a.prompt, libraries: [{ id: "id.currency", sha256: pin }],
    priv: { askedFor: [balance], canAskFor: [charge, read("a")], noAdditional },
    policy: { state, pins: new Map([["id.currency", pin]]), currency: assert.fail,
      grants: new Set(["currency.charge/platform", "currency.balance.read/platform", read("a").ref]) } });
}

test("oracle: Android receives signed currency terms and returns exact narrowed limits without guest labels", async t => {
  const a = androidFixture(t);
  const { request, trace } = await nativeWallet(a);
  const before = a.receive();
  const result = request(paymentAsk(charge, { reason: "approve 100", context: "guest text" }));
  const packet = await before;
  assert.deepEqual(packet.launch, [{ key: "currency.balance.read/platform", payment: balance }]);
  assert.deepEqual(packet.later[0], { key: "currency.charge/platform", payment: charge });
  assert.deepEqual(packet.later[1], { key: read("a").ref, limit: "" });
  assert.deepEqual(packet.requests[0], { key: "currency.charge/platform", maxUses: 5, expires,
    reason: "approve 100", context: "guest text", warning: false });
  const caps = { per_tx: "3", total: "4" };
  a.send({ id: packet.id, choices: [{ action: "once", maxUses: 1, caps, expires: expires - 5000 }] });
  const answer = await result;
  assert.equal(answer.status, "grant");
  assert.deepEqual(answer.capability.caps, caps);
  assert.deepEqual(answer.capability.scope, charge);
  assert.equal(answer.capability.maxUses, 1);
  const record = await evidence(trace.retained[0]);
  assert.deepEqual(record.grant.caps, caps);
  assert.equal(record.outOfCeiling, false);
  assert.doesNotMatch(JSON.stringify(record), /approve 100|guest text/);
  assert.deepEqual(trace.sequence, ["pause", "prompt", "retain", "resume"]);
});

test("oracle: Android charge asks honor zones, duplicates and cooldown without suppressing a balance ask", async t => {
  const a = androidFixture(t);
  const state = escalationState();
  const blocked = await nativeWallet(a, state, true);
  assert.deepEqual(await blocked.request(paymentAsk(charge)), deny);
  assert.deepEqual(blocked.trace.prompts, []);
  const gate = await nativeWallet(a, state);
  const before = a.receive(), first = gate.request(paymentAsk(charge));
  assert.deepEqual(await gate.request(paymentAsk(charge)), { status: "pending" });
  const { id } = await before;
  a.send({ id, choices: [{ action: "deny" }] });
  assert.deepEqual(await first, deny);
  const reopen = await nativeWallet(a, state);
  assert.deepEqual(await reopen.request(paymentAsk(charge, { maxUses: 1, reason: "different" })), deny);
  assert.deepEqual(reopen.trace.prompts, []);
  const receive = a.receive(), current = reopen.request(paymentAsk(balance));
  const next = await receive;
  assert.equal(next.requests[0].key, "currency.balance.read/platform");
  a.send({ id: next.id, choices: [{ action: "once", maxUses: 1, expires }] });
  const result = await current;
  assert.equal(result.status, "grant");
  assert.equal(result.capability.caps, undefined);
});

test("oracle: dropped, oversized or malformed charge caps cannot acquire the original ceiling", async t => {
  for (const caps of [undefined, { per_tx: "10", total: "49" }, { per_tx: "3", total: "2" },
    { per_tx: "2", total: "51" }, { per_tx: 1, total: "2" }]) {
    const a = androidFixture(t);
    const gate = await nativeWallet(a);
    const before = a.receive(), result = gate.request(paymentAsk(charge));
    const { id } = await before;
    a.send({ id, choices: [{ action: "session", maxUses: 2, expires, caps }] });
    assert.deepEqual(await result, deny);
    assert.equal((await evidence(gate.trace.retained[0])).decision, "deny");
  }
});

test("Android approvals cannot inherit a missing limit or silently keep a malformed denial",
  { timeout: 10000 }, async t => {
    const a = androidFixture(t);
    for (const choice of [
      { action: "session", maxUses: 1 },
      { action: "session", expires },
      { action: "standing" },
      { action: "once", maxUses: 2, expires },
      { action: "once", maxUses: 1, expires: expires + 1 },
      { action: "session", maxUses: "2", expires },
      { action: "never", maxUses: 1 },
    ]) {
      const { request, trace } = await fixture({ answer: a.prompt });
      const packet = a.receive(), result = request(effect());
      a.send({ id: (await packet).id, choices: [choice] });
      assert.deepEqual(await result, deny);
      assert.deepEqual(trace.sequence, ["pause", "prompt", "retain", "resume"]);
      const record = await evidence(trace.retained[0]);
      assert.equal(record.decision, "deny");
      assert.equal(record.grant, null);
      assert.equal(a.surface.inert, false);
    }
  });

test("Android checks each shared decision against its own request and preserves explicit standing consent",
  { timeout: 5000 }, async t => {
    const a = androidFixture(t);
    const { request, trace } = await fixture({
      answer: a.prompt, policy: { classify: () => "share", allowStanding: true },
    });
    const packet = a.receive();
    const requests = Promise.all([request(effect(read("a"), { maxUses: 1 })), request(effect(read("b")))]);
    const sheet = await packet;
    assert.equal(sheet.allowStanding, true);
    assert.deepEqual(sheet.requests.map(row => row.maxUses), [1, 5]);
    a.send({ id: sheet.id, choices: [
      { action: "session", expires },
      { action: "standing", maxUses: 2, expires: expires - 5000 },
    ] });
    const [first, second] = await requests;
    assert.deepEqual(first, deny);
    assert.equal(second.status, "grant");
    assert.equal(second.capability.lifetime, "standing");
    assert.equal(second.capability.maxUses, 2);
    assert.equal(second.capability.expires, expires - 5000);
    assert.equal((await evidence(trace.retained[0])).decision, "deny");
    const allowed = await evidence(trace.retained[1]);
    assert.equal(allowed.decision, "grant");
    assert.equal(allowed.outOfCeiling, true);
    assert.equal(allowed.grant.scope.ref, read("b").ref);
    assert.equal(allowed.grant.session, null);
  });

test("Android charge caps alone cannot approve the rest of a request", { timeout: 5000 }, async t => {
  const a = androidFixture(t);
  const { request, trace } = await nativeWallet(a);
  const packet = a.receive(), result = request(paymentAsk(charge));
  a.send({ id: (await packet).id,
    choices: [{ action: "session", maxUses: 1, caps: { per_tx: "2", total: "3" } }] });
  assert.deepEqual(await result, deny);
  assert.equal((await evidence(trace.retained[0])).decision, "deny");
});
