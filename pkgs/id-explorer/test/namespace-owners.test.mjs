// Oracles: the catalog's signed named root outranks an external principal
// assertion. A group grant carries a specific live membership operation.
import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { NamespaceAuthority, verifyActionReceipt } from "../src/namespace-registry.mjs";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";
import { catalogDb } from "./catalog-db.mjs";

const object = n => digest(new Uint8Array([n]));
const group = "group:" + object(10);
const owner = "u-" + "a".repeat(64), publisher = "u-" + "b".repeat(64);
const target = object(2), path = "art/page";
const publication = { operation: "publish", path, version: "1.2", target };

async function fixture(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const authority = new NamespaceAuthority(storage), keys = new Map(), pins = new Map();
  for (const actor of [owner, publisher]) {
    const pair = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    keys.set(actor, pair.privateKey);
    pins.set(actor, Buffer.from(await crypto.subtle.exportKey("raw", pair.publicKey)).toString("hex"));
    await authority.primary(actor);
  }
  const principal = { namespace: object(1), owner: group, era: object(3), classification: "internal" };
  const state = { ceiling: "private", member: object(4) };
  const trust = {
    key: actor => pins.get(actor),
    ceiling: () => state.ceiling,
    exists: id => id === target,
    group: namespace => ({ ...principal, namespace }),
    membership: (id, actor) => actor === owner && id === group ? state.member : null,
  };
  const log = new NamespaceDelegates(authority, trust);
  function sign(actor, grant, extra, root = principal) {
    const at = Date.now();
    const { namespace, owner, era } = root;
    return signNamespaceAction(keys.get(actor), {
      schema: "id.namespace.action/v1", namespace, owner, era, actor, grant, at, nonce: crypto.randomUUID(),
      ...extra ?? { operation: "grant", area: { namespace, role: "publish", prefix: "art", recipient: publisher, start: at } },
    });
  }
  return { log, state, principal, authority, sign };
}

test("group ownership requires one current, accountable membership proof, including at commit", async t => {
  const { log, state, principal, sign, authority } = await fixture(t);
  const issue = await sign(owner, null);
  await assert.rejects(log.commit(await sign(publisher, null)));
  const attest = authority.attestAction.bind(authority);
  authority.attestAction = async (...args) => {
    const result = await attest(...args);
    state.member = null;
    return result;
  };
  await assert.rejects(log.commit(issue));
  authority.attestAction = attest;
  state.member = object(4);
  const grant = await log.commit(issue);
  assert.equal(grant.receipt.event.member, state.member);
  assert.equal(grant.event.owner, group);
  const record = await log.commit(await sign(publisher, grant.id, publication));
  assert.deepEqual(record.chain, [grant.id]);
  assert.equal(record.event.actor, publisher);
  assert.ok(await verifyActionReceipt(record.receipt, grant.receipt.event.home));
  state.member = object(5);
  await assert.rejects(log.commit(await sign(publisher, grant.id, publication)));
  state.member = null;
  await assert.rejects(log.commit(await sign(owner, null, publication)));
  assert.throws(() => log.history(principal.namespace, path, "public"));
  assert.equal(log.history(principal.namespace, path, "internal")[0].id, record.id);
  await assert.rejects(sign(owner, null, publication, { ...principal, owner: [owner, publisher] }));
});

test("a real named claim binds owner and era and overrides a competing group assertion", async t => {
  const { log, state, sign, authority, principal } = await fixture(t);
  const registry = new NamedClaims(authority, {
    normalize: raw => ({ raw, normalized: raw.toLowerCase(), skeleton: raw.toLowerCase() }),
    evidence(actor, normalized, skeleton) {
      return { actor, owner: actor, normalized, skeleton, issued: 1, expires: Date.now() + 60000,
        standing: "good", gate: "standard", verification: null, classification: "private", ceiling: "private",
        minAgeMs: 1, minActivity: 1 };
    },
  });
  const { proof, genesis } = await registry.claim(owner, "Studio");
  const root = { namespace: genesis.id, owner, era: proof.id };
  await assert.rejects(log.commit(await sign(owner, null, publication, { ...principal, namespace: genesis.id })));
  await assert.rejects(log.commit(await sign(owner, null, publication, { ...root, era: object(6) })));
  const grant = await log.commit(await sign(owner, null, null, root));
  const signed = await sign(publisher, grant.id, publication, root);
  state.ceiling = "internal";
  await assert.rejects(log.commit(signed));
  state.ceiling = "private";
  const bound = await log.commit(signed);
  assert.equal(bound.receipt.event.classification, "private");
  assert.equal(log.history(genesis.id, path, "private")[0].id, bound.id);
  assert.throws(() => log.history(genesis.id, path, "internal"));
  assert.equal((await registry.resolve("studio", "private")).genesis.id, genesis.id);
});
