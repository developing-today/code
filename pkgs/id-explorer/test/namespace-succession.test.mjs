import assert from "node:assert/strict";
import test from "node:test";
import { digest } from "../graph/pack.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";
import { initializeSuccession, applySuccession } from "../src/namespace-succession.mjs";
import { catalogDb } from "./catalog-db.mjs";

const id = n => digest(Uint8Array.of(n));
const [owner, recipient, operator, outsider] = ["a", "b", "c", "d"].map(c => "u-" + c.repeat(64));
const namespace = id(1), other = id(2), primary = id(3), group = "group:" + id(4);
const conditions = id(5), proof = id(6), terms = { recipient, conditions };

// The catalog verifies both signatures before calling the synchronous
// handler. Exercise its projection and rollback against real SQLite.
function fixture(t) {
  const storage = catalogDb();
  t.after(storage.close);
  const sql = (query, ...args) => storage.sql.exec(query, ...args).toArray();
  initializeSuccession(sql);
  sql("CREATE TABLE roots(namespace TEXT PRIMARY KEY, owner TEXT, era TEXT, claimClass TEXT, started INTEGER)");
  sql("CREATE TABLE journal(id TEXT PRIMARY KEY, event TEXT, now INTEGER)");
  sql("INSERT INTO roots VALUES(?,?,?,?,?)", namespace, owner, id(11), "verified", 10);
  sql("INSERT INTO roots VALUES(?,?,?,?,?)", other, owner, id(12), "standard", 10);
  sql("INSERT INTO roots VALUES(?,?,?,?,?)", primary, owner, id(13), "primary", 10);
  const lookup = ns => sql("SELECT * FROM roots WHERE namespace=?", ns)[0];
  const record = key => {
    const row = sql("SELECT * FROM journal WHERE id=?", key)[0];
    return row && { ...row, event: JSON.parse(row.event) };
  };
  const state = { now: 100, freeze: "none", trust: {}, member: false, interrupt: false };
  function run(actor, operation, data, { ns = namespace, era = lookup(ns).era, at = state.now } = {}) {
    const event = { schema: "id.namespace.control/v1", namespace: ns, era, operation,
      actor, data, nonce: crypto.randomUUID(), at };
    const command = graphRecord({ schema: "id.test.control/v1", event }).id;
    return storage.transactionSync(() => {
      sql("INSERT INTO journal VALUES(?,?,?)", command, JSON.stringify(event), state.now);
      return applySuccession({
        event, sql, id: command, now: state.now, trust: state.trust, root: lookup(ns), lookup, record,
        freeze: key => key === ns && state.freeze, operator: actor === operator,
        acts: principal => principal === actor || (principal === group && actor === outsider && state.member),
        move(key, to, reason) {
          assert.equal(reason, "succession");
          assert.equal(key, ns);
          const next = graphRecord({ schema: "id.test.era/v1", command }).id;
          sql("UPDATE roots SET owner=?,era=?,claimClass='standard',started=? WHERE namespace=?",
            to, next, state.now, ns);
          if (state.interrupt) throw Error("interrupted");
        },
      });
    });
  }
  return { run, state, sql, lookup, record };
}

test("only direct owners designate and cancel, and a canceled designation stays retired", t => {
  const { run, sql, state, record } = fixture(t);
  state.trust.succession = () => true;
  for (const actor of [recipient, operator, outsider]) assert.throws(() => run(actor, "designate", terms));
  for (const data of [{ recipient }, { ...terms, recipient: owner }, { ...terms, recipient: "group:no" },
    { ...terms, conditions: "owner inactive" }, { ...terms, expires: null }, { ...terms, expires: state.now },
    { ...terms, expires: Infinity }, { ...terms, proof }]) assert.throws(() => run(owner, "designate", data));
  assert.throws(() => run(owner, "designate", terms, { ns: primary }));
  const { designation, expires } = run(owner, "designate", terms);
  assert.equal(expires, null);
  assert.throws(() => run(owner, "designate", { ...terms, recipient: outsider }));
  for (const actor of [operator, recipient, outsider]) assert.throws(() => run(actor, "cancel-designation", { designation }));
  assert.throws(() => run(owner, "cancel-designation", { designation, proof }));
  const { cancellation } = run(owner, "cancel-designation", { designation });
  assert.deepEqual(record(designation).event.data, terms);
  assert.deepEqual(record(cancellation).event.data, { designation });
  assert.throws(() => run(owner, "cancel-designation", { designation }));
  assert.throws(() => run(operator, "activate", { designation, proof }));
  const replacement = run(owner, "designate", { ...terms, recipient: group });
  assert.notEqual(replacement.designation, designation);
  assert.throws(() => run(operator, "activate", { designation, proof }));
  assert.deepEqual(sql("SELECT command FROM namespace_successions ORDER BY seq").map(r => r.command),
    [designation, cancellation, replacement.designation]);
  assert.throws(() => sql("DELETE FROM namespace_successions"), /immutable/);
  assert.throws(() => sql("UPDATE namespace_successions SET owner=?", recipient), /immutable/);
});

test("operator and current scoped evidence are both required, failed moves roll back and retry", t => {
  const { run, state, lookup, sql, record } = fixture(t);
  state.trust.succession = () => true;
  assert.throws(() => run(operator, "activate", { designation: id(21), proof }));
  assert.throws(() => run(operator, "recover", { recipient, proof }));
  const before = lookup(namespace);
  const { designation } = run(owner, "designate", terms);
  const activation = { designation, proof };
  for (const actor of [owner, recipient, outsider]) assert.throws(() => run(actor, "activate", activation));
  for (const data of [{ designation }, { ...activation, proof: "verified" }, { ...activation, recipient: outsider },
    { ...activation, conditions: id(22) }]) assert.throws(() => run(operator, "activate", data));
  assert.throws(() => run(operator, "activate", activation, { at: state.now - 1 }));
  assert.throws(() => run(operator, "activate", activation, { ns: other }));
  for (const refusal of [undefined, () => false, () => ({}), async () => true]) {
    state.trust.succession = refusal;
    assert.throws(() => run(operator, "activate", activation));
  }
  state.trust.succession = (key, scope) => {
    assert.deepEqual(scope, { designation, namespace, era: before.era, owner, recipient,
      conditions, operator, now: state.now });
    return key === proof && scope.now >= 110 && scope.now < 120;
  };
  assert.throws(() => run(operator, "activate", activation));
  state.now = 110;
  assert.throws(() => run(operator, "activate", { designation, proof: id(23) }));
  state.interrupt = true;
  assert.throws(() => run(operator, "activate", activation), /interrupted/);
  assert.deepEqual(lookup(namespace), before);
  assert.equal(sql("SELECT * FROM journal").length, 1);
  state.interrupt = false;
  initializeSuccession(sql);
  const outcome = run(operator, "activate", activation);
  assert.equal(record(outcome.activation).event.actor, operator);
  assert.deepEqual(lookup(namespace), { namespace, owner: recipient, era: outcome.era, claimClass: "standard", started: 110 });
  assert.notEqual(outcome.era, before.era);
  assert.deepEqual(sql("SELECT designation,command,proof,next_era FROM namespace_successions WHERE operation='activate'"),
    [{ designation, command: outcome.activation, proof, next_era: outcome.era }]);
  assert.throws(() => run(operator, "activate", activation, { era: before.era }));
  assert.throws(() => run(operator, "activate", activation));
  const fresh = run(recipient, "designate", { recipient: group, conditions });
  state.trust.succession = () => true;
  assert.throws(() => run(operator, "activate", { designation: fresh.designation, proof }), /UNIQUE/);
  assert.equal(lookup(namespace).owner, recipient);
});

test("expiry is exclusive and cannot be bypassed by backdating or an ownership round trip", t => {
  const { run, state, sql, lookup } = fixture(t);
  state.trust.succession = () => true;
  const { designation } = run(owner, "designate", { ...terms, expires: 200 });
  state.now = 200;
  assert.throws(() => run(operator, "activate", { designation, proof }, { at: 199 }));
  assert.throws(() => run(owner, "cancel-designation", { designation }));
  const active = run(owner, "designate", terms);
  sql("UPDATE roots SET era=?,started=? WHERE namespace=?", id(40), 201, namespace);
  state.now = 202;
  assert.throws(() => run(operator, "activate", { designation: active.designation, proof }));
  assert.throws(() => run(owner, "designate", terms, { at: 200 }));
  assert.equal(lookup(namespace).owner, owner);
  const fresh = run(owner, "designate", { ...terms, expires: 203 });
  run(operator, "activate", { designation: fresh.designation, proof });
  assert.equal(lookup(namespace).owner, recipient);
});

test("control and full freezes block succession and direct group authority is rechecked", t => {
  const { state, run, lookup } = fixture(t);
  state.trust.succession = () => true;
  const { designation } = run(owner, "designate", { recipient: group, conditions });
  for (const freeze of ["control", "full"]) {
    state.freeze = freeze;
    assert.throws(() => run(owner, "designate", terms, { ns: other }));
    assert.throws(() => run(owner, "cancel-designation", { designation }));
    assert.throws(() => run(operator, "activate", { designation, proof }));
  }
  state.freeze = "none";
  run(operator, "activate", { designation, proof });
  assert.equal(lookup(namespace).owner, group);
  assert.throws(() => run(outsider, "designate", terms));
  state.member = true;
  const next = run(outsider, "designate", terms);
  state.member = false;
  assert.throws(() => run(outsider, "cancel-designation", { designation: next.designation }));
});
