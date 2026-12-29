import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { createEscalation } from "../player/isolation/escalation.mjs";
import { denialJournal } from "../player/isolation/denial-store.mjs";
import { signDecision, verifiedLaunch, verifyDecision } from "../player/isolation/launch.mjs";

const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const issuer = await pair(), keys = await pair();
const encode = text => new TextEncoder().encode(text);
const tick = { op: "time.tick" };
const read = { op: "graph.get", ref: "content/raw-blake3-256." + "a".repeat(64) };
const otherRead = { op: "graph.get", ref: "content/raw-blake3-256." + "b".repeat(64) };
const deny = { status: "deny" };
const expires = Date.now() + 600_000;
function memory() {
  const rows = new Map();
  return {
    rows,
    read: key => rows.get(key) ?? null,
    append(key, item) { rows.set(key, item); return item.id; },
  };
}

async function run(store, { actor = "alice", app = "clock", publisher = "peer", build = "a",
  appKey = "d".repeat(64), answer = "never", retain, signal = new AbortController().signal } = {}) {
  const record = JSON.stringify({
    schema: "id.roc.admission/v1", app, publisher, buildSha256: build.repeat(64),
    expires, abi: "id.roc-web-wasm/v1", route: "first-party", approval: "1".repeat(64), libraries: [],
    priv: { askedFor: [], canAskFor: [tick, read], noAdditional: false },
  });
  const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", issuer.privateKey, encode(record)));
  const dialogs = [], errors = [], forwarded = [];
  const bind = denialJournal({ actor, publicKey: keys.publicKey, signal, store, report: code => errors.push(code) });
  const adapter = bind({
    publisher, app, appKey,
    prompt(model) {
      dialogs.push(model.requests.map(r => r.key));
      return model.requests.map(() => ({ action: answer }));
    },
    retain(item, live) { forwarded.push(item); return retain ? retain(item, live) : item.id; },
  });
  const gate = await createEscalation({ record, signature }, {
    ...adapter, keys, verifiedLaunch, signDecision, verifyDecision, signal, actor, session: crypto.randomUUID(),
    authority: issuer.publicKey, status: () => "active", grants: new Set([tick.op, read.ref, otherRead.ref]),
    classify: () => "share", pause: () => () => {},
  });
  const request = (scope = tick) => gate.request({ id: "opaque", cap: "permission.request",
    args: { scope, reason: "guest-secret", context: "guest-context", expires, maxUses: 2 } });
  return { request, dialogs, errors, forwarded, adapter };
}

test("oracle: only signed never persists, scoped by wallet, publisher, app and exact capability across rotations", async () => {
  const store = memory();
  const first = await run(store);
  assert.deepEqual(await first.request(), deny);
  assert.equal(first.forwarded.length, 0);
  assert.equal(store.rows.size, 1);
  const [item] = store.rows.values();
  assert.equal(item.id, descriptor(item.file));
  assert.equal(item.file.hash, digest(item.bytes));
  const raw = new TextDecoder().decode(item.bytes);
  assert.doesNotMatch(raw, /guest-secret|guest-context|opaque/);
  const { record, signature } = JSON.parse(raw);
  assert.ok(await verifyDecision(keys.publicKey, { record, signature: Buffer.from(signature, "hex") }));
  assert.equal(JSON.parse(record).decision, "never");

  const next = await run(store, { appKey: "e".repeat(64), build: "f", answer: "once" });
  const [blocked, allowed] = await Promise.all([next.request(), next.request(read)]);
  assert.deepEqual(blocked, deny);
  assert.equal(allowed.status, "grant");
  assert.deepEqual(next.dialogs, [[read.ref]]);
  assert.deepEqual(next.errors, []);
  assert.ok([...next.adapter.state.denials.values()].includes("never"));
  assert.deepEqual(await next.request(), deny);
  for (const different of [{ actor: "bob" }, { publisher: "other" }, { app: "other" }]) {
    const other = await run(store, { ...different, answer: "once" });
    assert.equal((await other.request()).status, "grant");
    assert.deepEqual(other.dialogs, [[tick.op]]);
  }
  assert.equal(store.rows.size, 1);
});

test("oracle: an out-of-ceiling refusal suppresses only its exact graph reference", async () => {
  const store = memory();
  const first = await run(store);
  assert.deepEqual(await first.request(otherRead), deny);
  const next = await run(store, { answer: "once" });
  assert.deepEqual(await next.request(otherRead), deny);
  assert.equal((await next.request(read)).status, "grant");
  assert.deepEqual(next.dialogs, [[read.ref]]);
  assert.deepEqual(next.errors, []);
});

test("oracle: ordinary denies and grants go to the existing writer and never restore authority", async () => {
  const store = memory();
  for (const answer of ["deny", "once", "session", "deny"]) {
    const current = await run(store, { answer });
    assert.equal((await current.request()).status, answer === "deny" ? "deny" : "grant");
    assert.equal(current.forwarded.length, 1);
    assert.equal(store.rows.size, 0);
    assert.deepEqual(current.dialogs, [[tick.op]]);
  }
  const missing = await run(store, { answer: "once", retain: () => null });
  assert.deepEqual(await missing.request(), deny);
});

async function reissue(item, patch, signer = keys) {
  const event = JSON.parse(JSON.parse(new TextDecoder().decode(item.bytes)).record);
  const proof = await signDecision(signer, { ...event, ...patch });
  const bytes = encode(JSON.stringify({ record: proof.record, signature: Buffer.from(proof.signature).toString("hex") }));
  const file = { ...item.file, size: bytes.length, hash: digest(bytes) };
  return { id: descriptor(file), file, bytes };
}

test("oracle: swapped, malformed, foreign and incorrectly signed evidence fails closed without installing a denial", async () => {
  const store = memory();
  await (await run(store)).request();
  const [item] = store.rows.values();
  const grant = await run(memory(), { answer: "once" });
  await grant.request();
  for (const bad of [
    undefined, { ...item, id: read.ref }, { ...item, bytes: item.bytes.slice(1) },
    { ...item, file: { ...item.file, label: "another" } }, grant.forwarded[0],
    await reissue(item, {}, await pair()), await reissue(item, { actor: "bob" }),
    await reissue(item, { app: "other" }), await reissue(item, { publisher: "other" }),
    await reissue(item, { scope: read }), await reissue(item, { context: "sensitive" }),
    await reissue(item, { decision: "never", grant: { lifetime: "standing" } }),
  ]) {
    const current = await run({ read: () => bad }, { answer: "once" });
    assert.deepEqual(await current.request(), deny);
    assert.deepEqual(current.dialogs, []);
    assert.deepEqual(current.errors, ["denial-unavailable"]);
    assert.ok(![...current.adapter.state.denials.values()].includes("never"));
  }
});

test("oracle: concurrent permanent rejection fences a pending grant even during private retention", async () => {
  const store = memory();
  const first = await run(store);
  const racing = await run(store, { answer: "once", async retain(item) {
    await first.request();
    return item.id;
  } });
  assert.deepEqual(await racing.request(), deny);
  assert.equal(racing.forwarded.length, 1);
  assert.equal(store.rows.size, 1);
  assert.deepEqual(racing.errors, []);
});

test("oracle: failed storage blocks prompts or keeps local suppression and reports only a bounded diagnostic", async () => {
  const offline = () => { throw Error("private backend details"); };
  const unavailable = await run({ read: offline }, { answer: "once" });
  assert.deepEqual(await unavailable.request(), deny);
  assert.deepEqual(unavailable.dialogs, []);
  assert.deepEqual(unavailable.errors, ["denial-unavailable"]);
  for (const append of [offline, () => null]) {
    const broken = await run({ read: () => null, append });
    assert.deepEqual(await broken.request(), deny);
    assert.deepEqual(await broken.request(), deny);
    assert.deepEqual(broken.dialogs, [[tick.op]]);
    assert.deepEqual(broken.errors, ["denial-unavailable"]);
  }
});

test("oracle: sign-out blocks an unfinished read and clears session state", async () => {
  const controller = new AbortController();
  let resume, ready;
  const entered = new Promise(resolve => { ready = resolve; });
  const gate = await run({ read() { ready(); return new Promise(resolve => { resume = resolve; }); } },
    { signal: controller.signal, answer: "once" });
  const result = gate.request();
  await entered;
  controller.abort();
  resume(null);
  assert.deepEqual(await result, deny);
  assert.deepEqual(gate.dialogs, []);
  assert.deepEqual(gate.forwarded, []);
  assert.equal(gate.adapter.state.denials.size, 0);
});
