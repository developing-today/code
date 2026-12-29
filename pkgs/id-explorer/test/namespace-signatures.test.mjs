import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";
import { namespaceArea } from "../src/meadowcap.mjs";
import { signNamespaceAction as sign, snapshotNamespaceAction as snapshot,
  verifyNamespaceAction as verify } from "../src/namespace-signatures.mjs";

const id = n => digest(Uint8Array.of(n));
const account = digit => "u-" + digit.repeat(64);
const owner = account("1"), delegate = account("2");
const schema = "id.namespace.action/v1";
const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const direct = () => ({
  schema, namespace: id(1), owner, era: id(2), actor: owner,
  grant: null, at: 12345, nonce: crypto.randomUUID(),
});
const grant = () => ({
  ...direct(), operation: "grant",
  area: { namespace: id(1), prefix: "art", role: "publish", recipient: delegate, start: 12345 },
});
const publish = () => ({
  ...direct(), actor: delegate, grant: id(3), operation: "publish",
  path: "art/hero", version: "1.2.3", target: id(4),
});
const reverse = row => Object.fromEntries(Object.entries(row).reverse());
const encode = (event, domain = schema) => new TextEncoder().encode(domain + "\n" + JSON.stringify(event));

test("canonical action bytes bind the namespace, authority era, grant area and signing domain", async () => {
  const keys = await pair(), input = grant(), area = namespaceArea(input.area);
  const signed = await sign(keys.privateKey, reverse({ ...input, area: reverse(input.area) }));
  assert.deepEqual(Object.keys(signed), ["event", "signature"]);
  assert.deepEqual(Object.keys(signed.event), [
    "schema", "namespace", "owner", "era", "actor", "grant", "at", "nonce", "operation", "area",
  ]);
  assert.deepEqual(signed.event.area, area);
  assert.ok(signed.event.area.end > signed.event.area.start);
  assert.deepEqual(await sign(keys.privateKey, { ...input, area }), signed);
  assert.match(signed.signature, /^[0-9a-f]{128}$/);
  const bytes = Buffer.from(signed.signature, "hex");
  assert.ok(await crypto.subtle.verify("Ed25519", keys.publicKey, bytes, encode(signed.event)));
  assert.equal(await crypto.subtle.verify("Ed25519", keys.publicKey, bytes,
    encode(signed.event, "id.namespace.receipt/v1")), false);
  assert.ok(await verify(keys.publicKey, JSON.parse(JSON.stringify(signed))));
  assert.ok(Object.isFrozen(signed) && Object.isFrozen(signed.event) && Object.isFrozen(signed.event.area));
  assert.throws(() => { signed.event.area.prefix = ""; }, TypeError);
  assert.throws(() => { signed.event.actor = delegate; }, TypeError);
  input.area.role = "admin";
  assert.equal(signed.event.area.role, "publish");
});

test("the synchronous admission snapshot neither dereferences getters nor retains mutable actor data", async () => {
  const keys = await pair(), signed = await sign(keys.privateKey, grant());
  const wire = structuredClone(signed);
  const pinned = snapshot(wire);
  wire.event.actor = delegate;
  wire.event.area.prefix = "other";
  assert.deepEqual(pinned, signed);
  assert.ok(Object.isFrozen(pinned) && Object.isFrozen(pinned.event) && Object.isFrozen(pinned.event.area));
  assert.ok(await verify(keys.publicKey, pinned));
  assert.equal(await verify(keys.publicKey, snapshot(wire)), false);
  let accessed = false;
  Object.defineProperty(wire.event, "actor", { get() { accessed = true; return owner; } });
  assert.throws(() => snapshot(wire), { code: "action" });
  assert.equal(accessed, false);
  assert.throws(() => snapshot(Object.defineProperty({ ...signed }, "extra", { value: 1 })), { code: "action" });
  assert.throws(() => snapshot({ ...signed, [Symbol()]: true }), { code: "action" });
});

test("a delegate signs its precise grant reference, publication and target separately from owner revocation", async () => {
  const alice = await pair(), bob = await pair();
  const issued = await sign(alice.privateKey, grant());
  const grantId = graphRecord({ schema: "id.test.grant/v1", signed: issued }).id;
  const publication = await sign(bob.privateKey, { ...publish(), grant: grantId });
  const revoke = await sign(alice.privateKey, { ...direct(), operation: "revoke", target: grantId });
  assert.equal(publication.event.actor, delegate);
  assert.equal(publication.event.grant, revoke.event.target);
  assert.equal(revoke.event.grant, null);
  assert.equal(await verify(alice.publicKey, publication), false);
  assert.equal(await verify(bob.publicKey, revoke), false);
  assert.ok(await verify(alice.publicKey, revoke));
  assert.ok(await verify(bob.publicKey, publication));
  const group = await sign(alice.privateKey, {
    ...publish(), actor: owner, owner: "group:" + id(9), grant: null, version: "",
  });
  assert.ok(await verify(alice.publicKey, group));
  assert.equal(await verify(alice.privateKey, group), false);
  await assert.rejects(sign(alice.publicKey, grant()));
});

test("changing even one valid field, including a nested scope, invalidates the actor signature", async () => {
  const keys = await pair();
  const signed = await sign(keys.privateKey, publish());
  for (const patch of [
    { namespace: id(10) }, { owner: account("3") }, { era: id(11) }, { actor: owner }, { grant: id(5) },
    { at: 12346 }, { nonce: crypto.randomUUID() }, { path: "art/other" }, { version: "2" }, { target: id(6) },
  ]) assert.equal(await verify(keys.publicKey, { ...signed, event: { ...signed.event, ...patch } }), false);
  const issued = await sign(keys.privateKey, grant());
  for (const patch of [
    { prefix: "" }, { role: "admin" }, { recipient: owner }, { start: 12346 }, { end: issued.event.area.end + 1 },
  ]) {
    const altered = structuredClone(issued);
    Object.assign(altered.event.area, patch);
    assert.equal(await verify(keys.publicKey, altered), false);
  }
  const mutable = structuredClone(signed);
  const checking = verify(keys.publicKey, mutable);
  mutable.event.version = "7";
  assert.equal(await checking, false);
});

test("noncanonical, incomplete or ambiguous records are rejected even with a valid key", async () => {
  const keys = await pair(), issued = await sign(keys.privateKey, grant());
  const raw = grant();
  // These bytes can be signed independently, but they are not the canonical
  // action format. In particular verification must never infer expiry.
  for (const event of [raw, reverse(issued.event), { ...issued.event, area: reverse(issued.event.area) },
    { ...issued.event, extra: 1 }, { ...issued.event, operation: "transfer" }]) {
    const signature = Buffer.from(await crypto.subtle.sign("Ed25519", keys.privateKey, encode(event))).toString("hex");
    assert.equal(await verify(keys.publicKey, { event, signature }), false);
  }
  for (const invalid of [null, {}, reverse(issued), { ...issued, issuer: owner },
    { ...issued, signature: "A".repeat(128) }, { ...issued, signature: issued.signature.slice(2) },
    { ...issued, signature: "0".repeat(128) }, { ...issued, signature: new Uint8Array(64) }])
    assert.equal(await verify(keys.publicKey, invalid), false);
  let touched = false;
  const getter = () => { touched = true; throw Error("must not run"); };
  for (const input of [
    Object.defineProperty(grant(), "nonce", { get: getter }),
    Object.defineProperty(grant(), "operation", { get: getter }),
    { ...grant(), area: Object.defineProperty(grant().area, "recipient", { get: getter }) },
    Object.defineProperty(grant(), "hidden", { value: 1 }), { ...grant(), [Symbol()]: 1 },
    { ...grant(), toJSON: getter }, Object.assign(Object.create({}), grant()),
  ]) await assert.rejects(sign(keys.privateKey, input));
  assert.equal(await verify(keys.publicKey, Object.defineProperty({ ...issued }, "event", { get: getter })), false);
  assert.equal(touched, false);
});

test("closed field sets refuse ownership verbs, ambiguous principals, paths, versions and malformed IDs", async () => {
  const { privateKey } = await pair();
  for (const patch of [
    { schema: "id.namespace.action/v2" }, { namespace: owner }, { era: 0 }, { grant: "root" }, { grant: undefined },
    { actor: account("0") }, { actor: "group:" + id(1) }, { owner: [owner, delegate] },
    { owner: "group:" + owner }, { owner: account("0") }, { target: "https://example.invalid" },
    { nonce: "12345" }, { nonce: "00000000-0000-0000-0000-000000000000" }, { at: -0 },
    { at: -1 }, { at: 1.5 }, { at: Number.MAX_SAFE_INTEGER + 1 }, { path: "" }, { path: "../admin" },
    { path: "art//hero" }, { path: "a/".repeat(8) + "x" }, { path: "x".repeat(65) },
    { version: null }, { version: "01" }, { version: "1.0.0-dev" }, { version: "1.2.3.4" },
    { operation: "transfer" }, { operation: "change-owner" }, { operation: "revoke" }, { area: grant().area },
  ]) await assert.rejects(sign(privateKey, { ...publish(), ...patch }));
  for (const patch of [{ namespace: id(10) }, { role: "transfer" }, { extra: 0 }])
    await assert.rejects(sign(privateKey, { ...grant(), area: { ...grant().area, ...patch } }));
  const missing = publish();
  delete missing.grant;
  await assert.rejects(sign(privateKey, missing));
});
