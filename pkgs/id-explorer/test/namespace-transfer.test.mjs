import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";
import { applyTransfer, forceTransfer, initializeTransfers } from "../src/namespace-transfer.mjs";
import { catalogDb } from "./catalog-db.mjs";

const id = n => digest(Uint8Array.of(n));
const [alice, bob, carol, operator] = ["a", "b", "c", "d"].map(c => "u-" + c.repeat(64));
const primary = id(1), studio = id(2), other = id(3), survivor = id(4), group = "group:" + id(5);
const consolidation = { from: alice, to: bob, proof: id(6) };
const duration = 30 * 86400000;

// The catalog integration verifies the two signatures. This fixture isolates
// the transaction boundary and exercises the actual durable SQL projections.
function fixture(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const sql = (query, ...args) => storage.sql.exec(query, ...args).toArray();
  initializeTransfers(sql);
  sql("CREATE TABLE roots(namespace TEXT PRIMARY KEY, owner TEXT, era TEXT, claimClass TEXT, normalized TEXT)");
  sql("CREATE TABLE journal(id TEXT PRIMARY KEY, event TEXT, now INTEGER)");
  sql("CREATE TABLE moves(id TEXT, namespace TEXT, prior TEXT, recipient TEXT, reason TEXT)");
  sql("INSERT INTO roots VALUES(?,?,?,?,?)", primary, alice, id(11), "primary", alice);
  sql("INSERT INTO roots VALUES(?,?,?,?,?)", studio, alice, id(12), "verified", "studio");
  sql("INSERT INTO roots VALUES(?,?,?,?,?)", other, alice, id(13), "standard", "other");
  sql("INSERT INTO roots VALUES(?,?,?,?,?)", survivor, bob, id(14), "primary", bob);
  const lookup = ns => sql("SELECT * FROM roots WHERE namespace=?", ns)[0];
  const owned = account => sql("SELECT namespace FROM roots WHERE owner=? ORDER BY rowid", account).map(r => r.namespace);
  const record = command => {
    const row = sql("SELECT * FROM journal WHERE id=?", command)[0];
    return row && { ...row, event: JSON.parse(row.event) };
  };
  const state = { now: 10000, frozen: new Map(), linked: true, proof: false, appeal: null, fail: null };
  function run(actor, namespace, operation, data, { at = state.now, era = lookup(namespace).era, force } = {}) {
    const event = { schema: "id.namespace.control/v1", actor, namespace, era, operation, at,
      nonce: crypto.randomUUID(), data };
    const command = graphRecord({ schema: "id.test.control/v1", event }).id;
    return storage.transactionSync(() => {
      sql("INSERT INTO journal VALUES(?,?,?)", command, JSON.stringify(event), state.now);
      const ctx = {
        sql, event, id: command, now: state.now, root: lookup(namespace), lookup, record, owned,
        operator: actor === operator, acts: owner => actor === owner || (owner === group && actor === bob),
        freeze: ns => state.frozen.get(ns) ?? "none",
        trust: {
          linked: () => state.linked,
          merge: (proof, from, to) => state.proof && proof === id(6) && from === alice && to === bob,
          mergeAppeal: (decision, merge, from, to) =>
            decision === id(7) && merge === state.appeal && from === alice && to === bob,
        },
        move(ns, recipient, reason) {
          if (state.fail === ns) throw new Error("interrupted");
          const before = lookup(ns), next = graphRecord({ schema: "id.test.era/v1", command, ns }).id;
          sql("INSERT INTO moves VALUES(?,?,?,?,?)", command, ns, before.owner, recipient, reason);
          sql("UPDATE roots SET owner=?,era=?,claimClass=? WHERE namespace=?",
            recipient, next, before.claimClass === "primary" ? "primary" : "standard", ns);
        },
      };
      return force === undefined ? applyTransfer(ctx) : forceTransfer(ctx, force);
    });
  }
  return { state, sql, run, lookup, owned, record };
}

test("the one live offer joins exactly two signed command references and ends its ownership era", t => {
  const { run, sql, lookup, record, state } = fixture(t);
  const old = lookup(studio);
  for (const data of [{ recipient: alice }, { recipient: "guest" }, { recipient: bob, price: 100 }, {}])
    assert.throws(() => run(alice, studio, "offer", data));
  assert.throws(() => run(carol, studio, "offer", { recipient: bob }));
  assert.throws(() => run(alice, primary, "offer", { recipient: bob }));
  const { offer } = run(alice, studio, "offer", { recipient: bob });
  assert.throws(() => run(alice, studio, "offer", { recipient: carol }));
  assert.throws(() => run(carol, studio, "accept", { offer }));
  assert.throws(() => run(bob, other, "accept", { offer }));
  assert.throws(() => run(bob, studio, "accept", { offer }, { at: state.now - 1 }));
  initializeTransfers(sql);
  const { acceptance, era } = run(bob, studio, "accept", { offer });
  assert.deepEqual(lookup(studio), { ...old, owner: bob, era, claimClass: "standard" });
  assert.notEqual(era, old.era);
  assert.equal(record(offer).event.actor, alice);
  assert.equal(record(acceptance).event.actor, bob);
  assert.deepEqual(sql("SELECT * FROM namespace_acceptances"), [{
    offer, acceptance, namespace: studio, previous_era: old.era, era, source: alice, recipient: bob,
  }]);
  assert.throws(() => sql("DELETE FROM namespace_acceptances"), /immutable/);
  assert.throws(() => run(alice, studio, "withdraw", { offer }));
  assert.throws(() => run(bob, studio, "accept", { offer }));
  assert.throws(() => run(bob, studio, "reverse", { acceptance }));
  assert.throws(() => run(bob, studio, "offer", { recipient: carol }, { era: old.era }));
  assert.equal(sql("SELECT * FROM journal").length, 2);
});

test("withdrawal, expiry at exactly 30 days, replacement and direct group acceptance", t => {
  const { run, state, lookup } = fixture(t);
  const { offer } = run(alice, studio, "offer", { recipient: bob });
  assert.throws(() => run(bob, studio, "withdraw", { offer }));
  run(alice, studio, "withdraw", { offer });
  assert.throws(() => run(bob, studio, "accept", { offer }));
  const pending = run(alice, studio, "offer", { recipient: bob });
  assert.equal(pending.expires, state.now + duration);
  state.now = pending.expires - 1;
  assert.throws(() => run(operator, studio, "expire", { offer: pending.offer }));
  state.now++;
  assert.throws(() => run(bob, studio, "accept", { offer: pending.offer }));
  run(operator, studio, "expire", { offer: pending.offer });
  const stale = run(alice, studio, "offer", { recipient: carol });
  state.now = stale.expires;
  const fresh = run(alice, studio, "offer", { recipient: group });
  assert.throws(() => run(carol, studio, "accept", { offer: stale.offer }));
  state.now = fresh.expires - 1;
  run(bob, studio, "accept", { offer: fresh.offer });
  assert.equal(lookup(studio).owner, group);
});

test("a screened dispute blocks voluntary control, only an operator decision can force its exact remedy", t => {
  const { run, state, lookup, sql } = fixture(t);
  const { offer } = run(alice, studio, "offer", { recipient: bob });
  for (const freeze of ["control", "full"]) {
    state.frozen.set(studio, freeze);
    assert.throws(() => run(bob, studio, "accept", { offer }));
    assert.throws(() => run(alice, studio, "withdraw", { offer }));
  }
  const data = { caseId: id(8), rationale: "decision", remedies: [{ kind: "transfer", recipient: carol }] };
  assert.throws(() => run(bob, studio, "decide", data, { force: carol }));
  assert.throws(() => run(operator, studio, "offer", data, { force: carol }));
  assert.throws(() => run(operator, studio, "decide", data, { force: bob }));
  assert.throws(() => run(operator, primary, "decide", data, { force: carol }));
  run(operator, studio, "decide", data, { force: carol });
  assert.equal(lookup(studio).owner, carol);
  assert.deepEqual(sql("SELECT reason FROM moves"), [{ reason: "forced" }]);
  state.frozen.clear();
  assert.throws(() => run(bob, studio, "accept", { offer }));
  assert.ok(run(carol, studio, "offer", { recipient: alice }).offer);
});

test("consolidation covers every source namespace atomically and needs distinct proof and operator appeal", t => {
  const { run, state, lookup, sql, owned } = fixture(t);
  const merge = () => run(alice, primary, "merge", consolidation);
  const { offer } = run(alice, studio, "offer", { recipient: carol });
  assert.throws(merge, "a link alone has no merge authority");
  state.proof = true;
  assert.throws(() => run(bob, primary, "merge", consolidation));
  assert.throws(() => run(alice, primary, "merge", { ...consolidation, to: carol }));
  assert.throws(() => run(alice, studio, "merge", consolidation));
  state.frozen.set(other, "control");
  assert.throws(merge);
  state.frozen.clear();
  state.fail = other;
  assert.throws(merge, /interrupted/);
  assert.equal(sql("SELECT * FROM moves").length, 0);
  assert.deepEqual(owned(alice), [primary, studio, other]);
  assert.deepEqual(sql("SELECT offer FROM namespace_offers"), [{ offer }]);
  state.fail = null;
  const result = merge();
  assert.equal(result.count, 3);
  assert.deepEqual(owned(alice), []);
  assert.equal(lookup(primary).owner, bob);
  assert.equal(lookup(primary).normalized, alice);
  assert.equal(lookup(primary).claimClass, "primary");
  assert.equal(lookup(studio).claimClass, "standard");
  assert.deepEqual(sql("SELECT DISTINCT reason FROM moves"), [{ reason: "merge" }]);
  assert.throws(() => run(carol, studio, "accept", { offer }));
  const post = run(bob, studio, "offer", { recipient: carol });
  const appeal = actor => run(actor, primary, "merge-appeal", { merge: result.merge, decision: id(7) });
  assert.throws(() => appeal(operator));
  state.appeal = result.merge;
  for (const party of [alice, bob]) assert.throws(() => appeal(party));
  state.frozen.set(studio, "full");
  assert.throws(() => appeal(operator));
  state.frozen.clear();
  assert.equal(appeal(operator).count, 3);
  assert.deepEqual(owned(alice), [primary, studio, other]);
  assert.deepEqual(owned(bob), [survivor]);
  assert.equal(lookup(studio).claimClass, "standard");
  assert.throws(() => run(carol, studio, "accept", { offer: post.offer }));
  assert.throws(() => appeal(operator));
  assert.throws(merge, "the original consolidation proof is spent");
});

test("an appeal cannot erase a later transfer even when that name has returned to the survivor", t => {
  const { run, state, lookup } = fixture(t);
  state.proof = true;
  const { merge } = run(alice, primary, "merge", consolidation);
  state.appeal = merge;
  for (const [from, to] of [[bob, carol], [carol, bob]]) {
    const { offer } = run(from, studio, "offer", { recipient: to });
    run(to, studio, "accept", { offer });
  }
  assert.throws(() => run(operator, primary, "merge-appeal", { merge, decision: id(7) }));
  assert.equal(lookup(primary).owner, bob);
  assert.equal(lookup(studio).owner, bob);
  assert.equal(lookup(other).owner, bob);
});
