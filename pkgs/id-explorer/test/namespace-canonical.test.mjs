import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { CanonicalNamespaces } from "../src/namespace-canonical.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceControl } from "../src/namespace-control.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { NamespaceDelegates, recordId } from "../src/namespace-delegates.mjs";
import { RESERVED_NAMESPACES } from "../src/namespace-policy.mjs";
import { graphRecord, NamespaceAuthority, verifyActionReceipt } from "../src/namespace-registry.mjs";
import { signNamespaceAction, verifyNamespaceAction } from "../src/namespace-signatures.mjs";
import { catalogDb } from "./catalog-db.mjs";

const operator = "u-" + "1".repeat(64), other = "u-" + "2".repeat(64);
const id = n => digest(Uint8Array.of(n));
const path = "text/today", via = "server-canonical";
function normalize(raw) {
  const normalized = raw.normalize("NFKC").toLowerCase();
  return { raw, normalized, skeleton: normalized };
}

async function fixture(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const authority = new NamespaceAuthority(storage);
  const primary = await authority.primary(operator);
  await authority.primary(other);
  const keys = new Map(), pins = new Map(), objects = new Map();
  async function rotate(actor) {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    keys.set(actor, pair);
    pins.set(actor, Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex"));
  }
  await rotate(operator);
  await rotate(other);
  const [a, b, c] = ["first", "second", "third"].map(text => {
    const bytes = new TextEncoder().encode(text);
    const file = { kind: "file", format: "bytes", label: "text", sources: [], hash: digest(bytes), size: bytes.length };
    const target = descriptor(file);
    objects.set(target, { bytes, file, classification: "public" });
    return target;
  });
  const trust = {
    operator, key: actor => pins.get(actor), normalize,
    exists(target, classification) {
      const row = objects.get(target);
      return !!row && classification === "public" && row.classification === classification &&
        descriptor(row.file) === target && row.file.size === row.bytes.length && digest(row.bytes) === row.file.hash;
    },
  };
  const catalog = new CanonicalNamespaces(authority, trust);
  const restart = () => new CanonicalNamespaces(new NamespaceAuthority(storage), trust);
  const root = catalog.namespace("QOTD");
  function sign(change = {}, signer = operator) {
    return signNamespaceAction(keys.get(signer).privateKey, {
      schema: "id.namespace.action/v1", namespace: root.namespace, owner: operator, era: root.era,
      actor: operator, grant: null, at: Date.now(), nonce: crypto.randomUUID(), operation: "publish",
      path, version: "", target: a, ...change,
    });
  }
  const publish = async change => catalog.commit(await sign(change));
  const duringSigning = change => {
    const original = authority.attestAction.bind(authority);
    authority.attestAction = async (...args) => {
      authority.attestAction = original;
      const receipt = await original(...args);
      await change(receipt);
      return receipt;
    };
  };
  return { authority, catalog, root, primary, keys, rotate, restart, trust, sign, publish, duringSigning, objects, a, b, c };
}

test("all shared reserved keys have immutable, home-specific genesis outside the user claim space", async t => {
  const { authority, catalog, root, primary, restart, trust } = await fixture(t);
  const claims = new NamedClaims(authority, { normalize, evidence: () => ({}) });
  const names = new Set();
  for (const key of RESERVED_NAMESPACES) {
    const item = catalog.namespace(key);
    assert.equal(item.owner, operator);
    assert.equal(item.home, primary.claim.event.home);
    assert.equal(item.namespace, item.genesis.id);
    assert.equal(item.classification, "public");
    assert.equal(item.via, via);
    assert.equal(item.era, item.namespace);
    names.add(item.namespace);
    await assert.rejects(claims.claim(other, key.toUpperCase()), { code: "reserved" });
  }
  assert.equal(names.size, RESERVED_NAMESPACES.length);
  assert.deepEqual(restart().namespace("ＱＯＴＤ"), root);
  assert.deepEqual(catalog.namespace(root.namespace), root);
  for (const key of ["organic", operator, primary.genesis.id, id(99)]) assert.throws(() => catalog.namespace(key));
  assert.throws(() => new CanonicalNamespaces(authority, { ...trust, operator: other }));
  assert.throws(() => authority.sql("UPDATE namespace_canonical SET operator=?", other), /immutable/);
  assert.throws(() => authority.sql("DELETE FROM namespace_canonical"), /immutable/);
  const storage = catalogDb();
  t.after(storage.close);
  const remote = new NamespaceAuthority(storage);
  await remote.primary(operator);
  assert.notEqual(new CanonicalNamespaces(remote, trust).namespace("qotd").namespace, root.namespace);
});

test("only direct operator publications pass, even if a group asserts the reserved ID", async t => {
  const { catalog, authority, root, keys, trust, sign, publish } = await fixture(t);
  const { namespace, era } = root;
  const group = "group:" + id(31);
  for (const fields of [{ actor: other }, { owner: other }, { era: id(8) }, { grant: id(9) },
    { at: Number.MAX_SAFE_INTEGER }, { namespace: id(3), era: id(3) }]) await assert.rejects(publish(fields));
  await assert.rejects(catalog.commit(await sign({}, other)));
  await assert.rejects(sign({ path: "../today" }));
  const grant = await signNamespaceAction(keys.get(operator).privateKey, {
    schema: "id.namespace.action/v1", namespace, owner: operator, era, actor: operator, grant: null,
    at: Date.now(), nonce: crypto.randomUUID(), operation: "grant",
    area: { namespace, role: "publish", recipient: other, prefix: path, start: Date.now() },
  });
  await assert.rejects(catalog.commit(grant));
  const delegates = new NamespaceDelegates(authority, {
    key: trust.key, ceiling: () => "public", exists: trust.exists, membership: () => id(32),
    group: () => ({ namespace, owner: group, era, classification: "public" }),
  });
  await assert.rejects(delegates.commit(await sign({ actor: other, owner: group }, other)));
  assert.throws(() => delegates.history(namespace, path, "public"));
  const control = new NamespaceControl(authority, { key: trust.key, ceiling: () => "public",
    operator: () => true, disputeEvidence: () => true });
  for (const [operation, data] of [["offer", { recipient: other }], ["file", { ground: "operator", evidence: id(4) }]]) {
    const signed = await signControl(keys.get(operator).privateKey, {
      schema: "id.namespace.control/v1", actor: operator, namespace, era,
      operation, at: Date.now(), nonce: crypto.randomUUID(), data,
    });
    await assert.rejects(control.commit(signed));
  }
  assert.deepEqual(await catalog.history(namespace, path, "public"), []);
});

test("repointings and version pins share the signed journal and every trace names the server", async t => {
  const { catalog, root, keys, rotate, restart, publish, authority, a, b, c } = await fixture(t);
  const old = keys.get(operator);
  const first = await publish();
  await assert.rejects(catalog.commit(first.signed));
  await assert.rejects(publish({ nonce: first.event.nonce, target: b }));
  const second = await publish({ target: b });
  assert.equal((await catalog.resolve("qotd", path, "public")).id, second.id);
  await rotate(operator);
  const latest = await publish({ target: c, version: "2.1" });
  const earlier = await publish({ target: a, version: "2.0.1" });
  const reopened = restart();
  const resolved = await reopened.resolve("QOTD", path, "public");
  const pinned = await reopened.resolve(root.namespace, path, "private", "2.0.1");
  assert.equal(resolved.id, latest.id);
  assert.equal(pinned.id, earlier.id);
  assert.equal(resolved.trace.rule, "newest");
  assert.equal(pinned.trace.rule, "version");
  const history = await reopened.history(root.namespace, path, "public");
  assert.deepEqual(history.map(item => item.target), [a, c, b, a]);
  assert.deepEqual(await reopened.history("qotd", path, "public", latest.seq), history.slice(2));
  for (const row of [first, second, latest, earlier, resolved, pinned, ...history]) {
    assert.equal(row.via, via);
    assert.equal(row.trace.via, via);
    assert.equal(row.trace.binding, row.id);
    assert.equal(row.trace.operator, operator);
    assert.equal(row.trace.home, root.home);
    assert.deepEqual(row.chain, []);
    assert.equal(row.event.grant, null);
    assert.equal(row.receipt.event.action, graphRecord({ schema: "id.namespace.signed/v1", signed: row.signed }).id);
    assert.ok(await verifyActionReceipt(row.receipt, root.home));
    assert.ok(await verifyNamespaceAction((row.seq <= second.seq ? old : keys.get(operator)).publicKey, row.signed));
  }
  assert.throws(() => authority.sql("DELETE FROM namespace_actions"), /immutable/);
  await assert.rejects(catalog.resolve("qotd", path, "public", "3"));
  await assert.rejects(catalog.resolve("qotd", path, "public", "02"));
  await assert.rejects(catalog.resolve("qotd", path, undefined));
  await assert.rejects(catalog.history("qotd", path, "unknown"));
  await assert.rejects(catalog.history("qotd", "../today", "public"));
});

test("the final transaction rechecks operator key, public bytes, receipt and current account", async t => {
  const { authority, catalog, primary, publish, duringSigning, rotate, objects, a, b, c } = await fixture(t);
  await assert.rejects(publish({ target: id(49) }));
  duringSigning(() => rotate(operator));
  await assert.rejects(publish());
  duringSigning(() => { objects.get(a).classification = "private"; });
  await assert.rejects(publish());
  duringSigning(() => { objects.get(b).bytes[0] ^= 1; });
  await assert.rejects(publish({ target: b }));
  duringSigning(receipt => { receipt.receipt.signature = "0".repeat(128); });
  await assert.rejects(publish({ target: c }));
  duringSigning(() => authority.sql(`INSERT INTO namespace_eras(namespace,prior,owner,era,reason,started)
    VALUES(?,?,?,?,?,?)`, primary.genesis.id, operator, other, id(55), "merge", Date.now()));
  await assert.rejects(publish({ target: c }));
  assert.deepEqual(await catalog.history("qotd", path, "public"), []);
});

test("withdrawn current content never falls back to a previous answer or leaks its signed evidence", async t => {
  const { catalog, publish, objects, b } = await fixture(t);
  const old = await publish();
  const moved = await publish({ target: b });
  objects.get(b).classification = "private";
  await assert.rejects(catalog.resolve("qotd", path, "public"));
  const history = await catalog.history("qotd", path, "sensitive");
  assert.deepEqual(history[0], { seq: moved.seq, status: "withheld", via, trace: { via } });
  assert.equal(history[1].id, old.id);
});

test("restored journal corruption cannot shadow signed fields with a recomputed outer ID", async t => {
  const { authority, catalog, publish, b } = await fixture(t);
  const item = await publish();
  const { signed, receipt, chain } = item;
  const record = { signed, receipt, chain, event: { ...signed.event, target: b } };
  authority.sql("DROP TRIGGER immutable_namespace_action_UPDATE");
  authority.sql("UPDATE namespace_actions SET id=?,record=?", recordId(record), JSON.stringify(record));
  await assert.rejects(catalog.resolve("qotd", path, "public"));
  await assert.rejects(catalog.history("qotd", path, "public"));
});
