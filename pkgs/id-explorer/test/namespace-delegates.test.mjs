import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { NamespaceDelegates, recordId } from "../src/namespace-delegates.mjs";
import { graphRecord, NamespaceAuthority, verifyActionReceipt } from "../src/namespace-registry.mjs";
import { signNamespaceAction, verifyNamespaceAction } from "../src/namespace-signatures.mjs";
import { catalogDb } from "./catalog-db.mjs";

const id = n => digest(Uint8Array.of(n));
const [owner, manager, artist, admin] = ["1", "2", "3", "4"].map(n => "u-" + n.repeat(64));
const path = "art/hero/icon";

async function fixture(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const clock = { now: 10000 };
  t.mock.method(Date, "now", () => clock.now);
  const authority = new NamespaceAuthority(storage);
  const primary = await authority.primary(owner);
  const scope = { namespace: primary.genesis.id, owner, era: primary.proof.id };
  const keys = new Map(), pins = new Map();
  async function rotate(person) {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const bytes = await crypto.subtle.exportKey("raw", pair.publicKey);
    keys.set(person, pair);
    pins.set(person, Buffer.from(bytes).toString("hex"));
  }
  for (const person of [owner, manager, artist, admin]) {
    await authority.primary(person);
    await rotate(person);
  }
  const trust = {
    key: person => pins.get(person), ceiling: () => "public",
    exists: (target, classification) => classification === "public" && [id(1), id(2)].includes(target),
  };
  const catalog = new NamespaceDelegates(authority, trust);
  const sign = (actor, parent, fields, signer = actor) => signNamespaceAction(keys.get(signer).privateKey, {
    schema: "id.namespace.action/v1", ...scope, actor, grant: parent?.id ?? null,
    at: clock.now, nonce: crypto.randomUUID(), ...fields,
  });
  async function issue(actor, parent, role, recipient, prefix, options = {}) {
    const area = { namespace: scope.namespace, role, recipient, prefix, start: clock.now,
      end: parent?.event.area.end ?? clock.now + 1000, ...options };
    const result = await catalog.commit(await sign(actor, parent, { operation: "grant", area }));
    clock.now++;
    return result;
  }
  const publish = (actor, parent, change = {}, signer) => sign(actor, parent, {
    operation: "publish", path, version: "1", target: id(1), ...change,
  }, signer);
  const revoke = async (actor, parent, target) =>
    catalog.commit(await sign(actor, parent, { operation: "revoke", target: target.id }));

  // Interleave a competing change after the server signs the proposal
  // but before its final eligibility transaction.
  function duringSigning(change) {
    const attest = authority.attestAction.bind(authority);
    authority.attestAction = async (...args) => {
      authority.attestAction = attest;
      const receipt = await attest(...args);
      await change();
      return receipt;
    };
  }
  const history = () => catalog.history(scope.namespace, path, "public");
  return { catalog, authority, scope, clock, issue, publish, revoke, history, rotate, pins, keys, trust, duringSigning,
    home: primary.claim.event.home, restart: () => new NamespaceDelegates(new NamespaceAuthority(storage), trust) };
}

test("a manager delegates only publication and each binding keeps its signer and chain after revocation", async t => {
  const { catalog, issue, publish, revoke, scope, restart, keys, home } = await fixture(t);
  const root = await issue(owner, null, "manage-delegates", manager, "art");
  await assert.rejects(issue(manager, root, "publish", artist, "artist"));
  await assert.rejects(issue(manager, root, "publish", artist, "art", { end: root.event.area.end + 1 }));
  await assert.rejects(issue(manager, root, "admin", artist, "art", { depth: 0 }));
  await assert.rejects(catalog.commit(await publish(manager, root)));
  const child = await issue(manager, root, "publish", artist, "art/hero");
  const first = await catalog.commit(await publish(artist, child));
  const moved = await catalog.commit(await publish(artist, child, { target: id(2) }));
  assert.deepEqual(moved.chain, [root.id, child.id]);
  assert.equal(moved.event.grant, child.id);
  assert.ok(await verifyNamespaceAction(keys.get(artist).publicKey, moved.signed));
  assert.ok(await verifyActionReceipt(moved.receipt, home));
  assert.equal(moved.receipt.event.action, graphRecord({ schema: "id.namespace.signed/v1", signed: moved.signed }).id);
  assert.equal(moved.receipt.event.chain, graphRecord({ schema: "id.namespace.chain/v1", ids: moved.chain }).id);
  await assert.rejects(catalog.commit(await publish(artist, child, { path: "art/heroic" })));
  await assert.rejects(catalog.commit(await publish(artist, child, { path: "art/other" })));
  await assert.rejects(catalog.commit(await publish(artist, child, { target: id(9) })));
  await assert.rejects(catalog.commit(moved.signed));
  await assert.rejects(catalog.commit(await publish(artist, child, { nonce: moved.event.nonce })));

  const revoked = await revoke(owner, null, root);
  assert.equal(revoked.event.target, root.id);
  assert.ok(await verifyActionReceipt(revoked.receipt, home));
  await assert.rejects(revoke(owner, null, root));
  const next = restart();
  await assert.rejects(next.commit(await publish(artist, child)));
  const rows = next.history(scope.namespace, path, "public");
  assert.deepEqual(rows.map(row => row.id), [moved.id, first.id]);
  assert.deepEqual(rows.map(row => row.event.target), [id(2), id(1)]);
  assert.deepEqual(rows[0].receipt, moved.receipt);
  assert.deepEqual(rows[1].chain, [root.id, child.id]);
  assert.deepEqual(next.history(scope.namespace, path, "public", rows[0].seq), [rows[1]]);
  assert.throws(() => next.history(scope.namespace, path, undefined));
});

test("manager and admin revocations respect role and sibling path boundaries", async t => {
  const { catalog, issue, publish, revoke } = await fixture(t);
  const control = await issue(owner, null, "admin", admin, "art");
  const inside = await issue(admin, control, "manage-delegates", manager, "art/hero");
  const outside = await issue(owner, null, "manage-delegates", manager, "artist");
  const child = await issue(manager, inside, "publish", artist, "art/hero");
  const sibling = await issue(owner, null, "publish", artist, "art/sibling");
  await assert.rejects(revoke(manager, inside, control));
  await assert.rejects(revoke(manager, inside, sibling));
  await assert.rejects(revoke(admin, control, outside));
  const action = await revoke(manager, inside, child);
  assert.deepEqual(action.chain, [control.id, inside.id]);
  await assert.rejects(catalog.commit(await publish(artist, child)));
  const next = await issue(manager, inside, "publish", artist, "art/hero");
  await revoke(admin, control, inside);
  await assert.rejects(catalog.commit(await publish(artist, next)));
  assert.ok(await catalog.commit(await publish(artist, sibling, { path: "art/sibling" })));
  await revoke(owner, null, control);
  await assert.rejects(revoke(admin, control, sibling));
});

test("the caller, pinned keys, exact grant and live expiry must all authorize the act", async t => {
  const { catalog, clock, issue, publish, rotate, history, duringSigning } = await fixture(t);
  const start = clock.now + 10, end = start + 20;
  const grant = await issue(owner, null, "publish", artist, "art", { start, end });
  const tooEarly = await publish(artist, grant);
  clock.now = start;
  await assert.rejects(catalog.commit(tooEarly));
  await assert.rejects(catalog.commit(await publish(artist, grant, {}, manager)));
  await assert.rejects(catalog.commit(await publish(manager, grant)));
  await assert.rejects(catalog.commit(await publish(artist, null)));
  await assert.rejects(catalog.commit(await publish(artist, grant, { era: id(33) })));
  await assert.rejects(catalog.commit(await publish(artist, grant, { at: start + 1 })));
  assert.ok(await catalog.commit(await publish(artist, grant)));
  duringSigning(() => rotate(artist));
  await assert.rejects(catalog.commit(await publish(artist, grant)));
  clock.now = end - 1;
  assert.ok(await catalog.commit(await publish(artist, grant)));
  duringSigning(() => { clock.now = end; });
  await assert.rejects(catalog.commit(await publish(artist, grant)));
  assert.equal(clock.now, end);
  await assert.rejects(catalog.commit(await publish(artist, grant)));
  assert.equal(history().length, 2);
  const current = await issue(owner, null, "publish", artist, "art");
  await rotate(owner);
  await assert.rejects(catalog.commit(await publish(artist, current)));
  assert.equal(history().length, 2);
});

test("owner revocation during signing invalidates the pending publication without erasing prior history", async t => {
  const { catalog, issue, publish, revoke, duringSigning, history } = await fixture(t);
  const parent = await issue(owner, null, "manage-delegates", manager, "art");
  const grant = await issue(manager, parent, "publish", artist, "art/hero");
  const saved = await catalog.commit(await publish(artist, grant));
  duringSigning(() => revoke(owner, null, parent));
  await assert.rejects(catalog.commit(await publish(artist, grant, { target: id(2) })));
  await assert.rejects(catalog.commit(await publish(artist, grant)));
  assert.deepEqual(history().map(row => row.id), [saved.id]);
});

test("a new ownership era cannot inherit a pending publication or a previous grant", async t => {
  const { catalog, scope, trust, issue, publish, duringSigning, history } = await fixture(t);
  Object.assign(scope, { namespace: id(20), owner: "group:" + id(21), era: id(22) });
  trust.group = () => ({ ...scope, classification: "public" });
  trust.membership = (_, actor) => actor === owner ? id(23) : null;
  const grant = await issue(owner, null, "publish", artist, "art");
  const saved = await catalog.commit(await publish(artist, grant));
  duringSigning(() => { scope.era = id(24); });
  await assert.rejects(catalog.commit(await publish(artist, grant)));
  assert.equal(scope.era, id(24));
  await assert.rejects(catalog.commit(await publish(artist, grant)));
  const fresh = await issue(owner, null, "publish", artist, "art");
  const latest = await catalog.commit(await publish(artist, fresh));
  assert.deepEqual(history().map(row => [row.id, row.event.era]), [[latest.id, id(24)], [saved.id, id(22)]]);
});

test("catalog input cannot hide fields, borrow another receipt, or substitute an unsigned history index", async t => {
  const { authority, catalog, scope, publish, history } = await fixture(t);
  const saved = await catalog.commit(await publish(owner, null));
  const signed = await publish(owner, null, { target: id(2) });
  let reads = 0;
  const getter = Object.defineProperty({ ...signed }, "event", {
    enumerable: true, get() { reads++; return signed.event; },
  });
  await assert.rejects(catalog.commit(getter));
  assert.equal(reads, 0);
  await assert.rejects(catalog.commit(Object.defineProperty({ ...signed }, "hidden", { value: 1 })));
  // Same home, actor, timestamp and ancestry, different signed command.
  authority.attestAction = async () => saved.receipt;
  await assert.rejects(catalog.commit(signed));
  assert.deepEqual(history().map(row => row.id), [saved.id]);
  const { sql } = authority;
  assert.throws(() => sql("UPDATE namespace_actions SET path='other'"), /immutable/);
  sql("DROP TRIGGER immutable_namespace_action_UPDATE");
  sql("UPDATE namespace_actions SET path='other' WHERE id=?", saved.id);
  assert.throws(() => catalog.history(scope.namespace, "other", "public"));
});

test("a restore cannot replace signed fields by changing the outer record and ID", async t => {
  const { catalog, authority, publish, history } = await fixture(t);
  const { signed, receipt, chain } = await catalog.commit(await publish(owner, null));
  assert.equal(history()[0].event.target, id(1));
  authority.sql("DROP TRIGGER immutable_namespace_action_UPDATE");
  for (const extra of [{ id: id(2) }, { event: { ...signed.event, target: id(2) } }, { unexpected: true }]) {
    const record = { signed, receipt, chain, ...extra };
    authority.sql("UPDATE namespace_actions SET id=?,record=?", recordId(record), JSON.stringify(record));
    assert.throws(history, /Namespace action refused/);
  }
});
