import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { signControl as sign, snapshotControl as snapshot, verifyControl as verify } from "../src/namespace-control-signatures.mjs";

const schema = "id.namespace.control/v1";
const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const id = n => digest(Uint8Array.of(n));
const actor = digit => "u-" + digit.repeat(64);
const base = () => ({ schema, actor: actor("1"), namespace: id(1), era: id(2), operation: "offer",
  at: 1760000000000, nonce: crypto.randomUUID(), data: { recipient: actor("2") } });
const decision = () => ({ ...base(), operation: "decide-dispute", data: {
  remedies: [{ type: "rename", raw: "École" }, { type: "annotation", text: "Review complete" }],
  rationale: "Evidence reviewed.\n公開", evidence: [id(3), id(4)],
} });
const reverse = value => Object.fromEntries(Object.entries(value).reverse());
const encode = (event, domain = schema) => new TextEncoder().encode(domain + "\n" + JSON.stringify(event));

test("oracle: WebCrypto verifies the exact ordered envelope and distinct control domain", async () => {
  const keys = await pair(), input = decision();
  const signed = await sign(keys.privateKey, reverse(input));
  assert.deepEqual(Object.keys(signed), ["event", "signature"]);
  assert.deepEqual(Object.keys(signed.event), ["schema", "actor", "namespace", "era", "operation", "at", "nonce", "data"]);
  assert.deepEqual(Object.keys(signed.event.data), ["evidence", "rationale", "remedies"]);
  assert.deepEqual(Object.keys(signed.event.data.remedies[0]), ["raw", "type"]);
  const data = reverse({ ...input.data, remedies: input.data.remedies.map(reverse) });
  assert.deepEqual(await sign(keys.privateKey, { ...input, data }), signed);
  assert.match(signed.signature, /^[0-9a-f]{128}$/);
  const bytes = Buffer.from(signed.signature, "hex");
  assert.ok(await crypto.subtle.verify("Ed25519", keys.publicKey, bytes, encode(signed.event)));
  for (const domain of ["id.namespace.action/v1", "id.namespace.receipt/v1"])
    assert.equal(await crypto.subtle.verify("Ed25519", keys.publicKey, bytes, encode(signed.event, domain)), false);
  assert.ok(await verify(keys.publicKey, JSON.parse(JSON.stringify(signed))));
  assert.equal(await verify((await pair()).publicKey, signed), false);
});

test("oracle: synchronous deep snapshots isolate nested input before signing or looking up keys", async () => {
  const keys = await pair(), input = decision();
  const signing = sign(keys.privateKey, input);
  input.data.remedies[0].raw = "changed";
  const signed = await signing;
  assert.equal(signed.event.data.remedies[0].raw, "École");
  const wire = structuredClone(signed), pinned = snapshot(wire);
  for (const value of [signed, pinned]) {
    const { event } = value;
    for (const level of [value, event, event.data, event.data.evidence, event.data.remedies, ...event.data.remedies])
      assert.ok(Object.isFrozen(level));
    assert.throws(() => { event.data.remedies[0].type = "transfer"; }, TypeError);
  }
  const checking = verify(keys.publicKey, wire);
  wire.event.data.remedies[0].raw = "changed";
  assert.equal(await checking, false);
  assert.deepEqual(pinned, signed);
  assert.ok(await verify(keys.publicKey, pinned));
});

test("oracle: changing any signed field or the order of remedies invalidates the proof", async () => {
  const keys = await pair(), signed = await sign(keys.privateKey, decision());
  for (const patch of [
    { actor: actor("2") }, { namespace: id(3) }, { era: id(4) }, { operation: "accept" },
    { at: signed.event.at + 1 }, { nonce: crypto.randomUUID() },
    { data: { ...signed.event.data, remedies: [...signed.event.data.remedies].reverse() } },
    { data: { ...signed.event.data, rationale: "Other" } },
  ]) assert.equal(await verify(keys.publicKey, { ...signed, event: { ...signed.event, ...patch } }), false);
  const offer = await sign(keys.privateKey, base());
  const changed = structuredClone(offer);
  changed.event.data.recipient = actor("3");
  assert.equal(await verify(keys.publicKey, changed), false);
});

test("oracle: verification rejects alternate field orders even if independently signed in the same domain", async () => {
  const keys = await pair(), signed = await sign(keys.privateKey, decision());
  const { event } = signed;
  const nested = structuredClone(event);
  nested.data.remedies[0] = reverse(nested.data.remedies[0]);
  for (const other of [reverse(event), { ...event, data: reverse(event.data) }, nested, { ...event, extra: true }]) {
    const bytes = await crypto.subtle.sign("Ed25519", keys.privateKey, encode(other));
    const wire = { event: other, signature: Buffer.from(bytes).toString("hex") };
    assert.throws(() => snapshot(wire), { code: "control" });
    assert.equal(await verify(keys.publicKey, wire), false);
  }
  for (const invalid of [null, {}, reverse(signed), { ...signed, caller: actor("1") },
    { ...signed, signature: "A".repeat(128) }, { ...signed, signature: new Uint8Array(64) },
    { ...signed, signature: signed.signature.slice(2) }, { ...signed, signature: "0".repeat(128) }])
    assert.equal(await verify(keys.publicKey, invalid), false);
});

test("oracle: hostile shapes never execute getters, hooks or coercions at any depth", async () => {
  const keys = await pair(), issued = await sign(keys.privateKey, base());
  let touched = false;
  function trap() { touched = true; throw Error("unexpected callback"); }
  const getter = (obj, name) => Object.defineProperty(obj, name, { enumerable: true, get: trap });
  const hidden = obj => Object.defineProperty(obj, "hidden", { value: true });
  const polluted = JSON.parse('{"__proto__":{"admin":true}}');
  const inherited = Object.create({ inherited: true });
  for (const input of [
    hidden(base()), getter(base(), "operation"), getter(base(), "data"), Object.assign(Object.create({}), base()),
    { ...base(), [Symbol()]: null }, { ...base(), operation: { toString: trap } },
  ]) await assert.rejects(sign(keys.privateKey, input), { code: "control" });
  for (const data of [
    getter({}, "recipient"), hidden({}), { toJSON: trap }, { [Symbol()]: "x" }, inherited, polluted,
    { nested: [getter({}, "secret")] }, { nested: getter(["x"], "0") },
    { nested: Object.assign([], { extra: 1 }) }, { nested: hidden([]) }, { nested: Object.assign([], { [Symbol()]: 1 }) },
    { nested: new Array(2) }, { nested: Object.setPrototypeOf([], null) },
    { nested: new Uint8Array([1]) }, { nested: new Date() }, { nested: new Map() },
  ]) {
    await assert.rejects(sign(keys.privateKey, { ...base(), data }), { code: "control" });
    const wire = { ...issued, event: { ...issued.event, data } };
    assert.throws(() => snapshot(wire), { code: "control" });
    assert.equal(await verify(keys.publicKey, wire), false);
  }
  assert.equal(await verify(keys.publicKey, getter({ ...issued }, "event")), false);
  assert.equal(touched, false);
});

test("oracle: exact account, namespace, era, verb, integer time, UUID and object payload are mandatory", async () => {
  const { privateKey } = await pair();
  for (const name of Object.keys(base())) {
    const missing = base();
    delete missing[name];
    await assert.rejects(sign(privateKey, missing), { code: "control" });
  }
  for (const patch of [
    { schema: "id.namespace.action/v1" }, { actor: actor("0") }, { actor: "group:" + id(1) },
    { namespace: actor("1") }, { era: null }, { era: "current" }, { at: -0 }, { at: -1 }, { at: 1.1 },
    { at: 2 ** 53 }, { nonce: id(2) }, { nonce: "00000000-0000-0000-0000-000000000000" },
    { operation: "" }, { operation: "Withdraw" }, { operation: "merge_transfer" }, { operation: "a--b" },
    { operation: "a-" }, { operation: "-a" }, { operation: "é" }, { operation: "a".repeat(65) },
    { data: [] }, { data: null }, { data: false }, { data: "data" }, { recipient: actor("2") },
  ]) await assert.rejects(sign(privateKey, { ...base(), ...patch }), { code: "control" });
});

test("oracle: bounded scalar JSON round-trips and excessive work is refused before signing", async () => {
  const keys = await pair();
  const data = { remedies: [null, false, true, 0, -1, 12.5, "Δ", [], {}], notes: Object.create(null) };
  const signed = await sign(keys.privateKey, { ...base(), data });
  assert.ok(await verify(keys.publicKey, JSON.parse(JSON.stringify(signed))));
  const cycle = {};
  cycle.next = cycle;
  let deep = "end";
  for (let i = 0; i < 17; i++) deep = [deep];
  for (const invalid of [
    cycle, deep, Array(4096).fill(1), "x".repeat(65536), "本".repeat(22000), "\u0000".repeat(12000),
    { ["\ud800"]: 0 }, "\udfff", -0, NaN, Infinity, 2 ** 53, 1n, undefined, Symbol(), () => true,
  ]) await assert.rejects(sign(keys.privateKey, { ...base(), data: { invalid } }), { code: "control" });
});
