import assert from "node:assert/strict";
import test from "node:test";
import { CycleDecisions } from "../src/payments/cycle-decision.mjs";
import { commitment } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";

const graph = v => commitment("cycle-test", v);
const units = ["north", "west", "south"];
const cycle = (nonce, contract = graph("contract")) => ({
  id: graph(["order", nonce]), contract, submission_id: "cyc-" + graph(["submission", nonce]).split(".").at(-1),
  digest: graph(["digest", nonce]), transactions: units.map(unit => ({
    unit, tx_id: graph(["tx", unit, nonce]), hash: graph(["hash", unit, nonce]),
  })),
});

function fixture(t) {
  const db = catalogDb();
  t.after(() => db.close());
  const open = () => new CycleDecisions(db);
  return { db, decisions: open(), open };
}

test("#32579 cycle decision and contract frontier are written or rolled back together", t => {
  const { db, decisions, open } = fixture(t);
  db.sql.exec("CREATE TABLE frontier(id TEXT PRIMARY KEY)");
  const pending = cycle("a");
  assert.equal(decisions.decision(pending.id), null);
  assert.equal(decisions.complete(pending.id), false);
  assert.throws(() => db.transactionSync(() => {
    db.sql.exec("INSERT INTO frontier VALUES(?)", pending.id);
    decisions.commit(pending);
    throw Error("interrupted");
  }), /interrupted/);
  assert.deepEqual(db.sql.exec("SELECT id FROM frontier").toArray(), []);
  assert.equal(open().decision(pending.id), null);
  db.transactionSync(() => {
    db.sql.exec("INSERT INTO frontier VALUES(?)", pending.id);
    decisions.commit(pending);
  });
  const saved = open().decision(pending.id);
  assert.deepEqual(saved, pending);
  pending.transactions[0].unit = "replaced";
  assert.ok(Object.isFrozen(saved) && Object.isFrozen(saved.transactions) && Object.isFrozen(saved.transactions[0]));
  assert.deepEqual(decisions.decision(pending.id), cycle("a"));
  assert.deepEqual(db.sql.exec("SELECT id FROM frontier").toArray(), [{ id: pending.id }]);
});

test("#32579 replay after lost acknowledgment only requires outstanding units and never releases a partial cycle", t => {
  const { db, decisions, open } = fixture(t);
  const a = cycle("a"), b = cycle("b"), c = cycle("c", graph("another"));
  const [north, west, south] = a.transactions;
  assert.throws(() => decisions.acknowledge(a.id, north.unit, north.hash));
  for (const record of [a, b, c]) db.transactionSync(() => decisions.commit(record));
  assert.deepEqual(decisions.pending(a.contract), [a, b]);
  assert.deepEqual(decisions.pending(c.contract), [c]);
  decisions.acknowledge(a.id, north.unit, north.hash);
  const restart = open();
  restart.commit(structuredClone(a));
  restart.acknowledge(a.id, north.unit, north.hash);
  assert.ok(restart.applied(a.id, north.unit));
  assert.equal(restart.applied(b.id, north.unit), false);
  assert.equal(restart.applied(a.id, south.unit), false);
  assert.throws(() => restart.acknowledge(a.id, north.unit, west.hash));
  assert.throws(() => restart.acknowledge(b.id, north.unit, north.hash));
  assert.throws(() => restart.acknowledge(a.id, "extra", west.hash));
  restart.acknowledge(a.id, west.unit, west.hash);
  assert.equal(restart.complete(a.id), false);
  assert.deepEqual(restart.pending(a.contract), [a, b]);
  open().acknowledge(a.id, south.unit, south.hash);
  assert.ok(decisions.complete(a.id));
  assert.deepEqual(open().pending(a.contract), [b]);
  assert.equal(decisions.complete(b.id), false);
  assert.equal(db.sql.exec("SELECT COUNT(*) AS n FROM cycle_applied").toArray()[0].n, 3);
});

test("#32579 decision and submission IDs cannot be reused with changed units, order, output or contract", t => {
  const { db, decisions } = fixture(t);
  const a = cycle("a"), b = cycle("b"), [tx] = a.transactions;
  decisions.commit(a);
  for (const change of [{ id: b.id }, { contract: b.id }, { submission_id: b.submission_id },
    { digest: b.digest }, { transactions: [...a.transactions].reverse() }, { transactions: b.transactions }])
    assert.throws(() => decisions.commit({ ...a, ...change }));
  decisions.acknowledge(a.id, tx.unit, tx.hash);
  for (const table of ["cycle_decisions", "cycle_applied"]) {
    assert.throws(() => db.sql.exec("DELETE FROM " + table));
    assert.throws(() => db.sql.exec("INSERT OR REPLACE INTO " + table + " SELECT * FROM " + table));
  }
  assert.throws(() => db.sql.exec("UPDATE cycle_decisions SET contract=?", b.id));
  assert.throws(() => db.sql.exec("UPDATE cycle_applied SET hash=?", b.digest));
  assert.throws(() => db.sql.exec("INSERT INTO cycle_applied VALUES(?,?,?)", a.id, "west", tx.hash));
  assert.deepEqual(decisions.decision(a.id), a);
  assert.equal(decisions.complete(a.id), false);
  db.sql.exec("DROP TRIGGER retain_cycle_decisions_UPDATE");
  db.sql.exec("UPDATE cycle_decisions SET body=?", JSON.stringify({ ...a, digest: b.digest }));
  assert.throws(() => decisions.decision(a.id));
  assert.throws(() => decisions.complete(a.id));
});

test("#32579 cycle input rejects accessors, extra fields, malformed IDs, duplicate or unbounded participants", t => {
  const { decisions } = fixture(t);
  const record = cycle("invalid"), [tx] = record.transactions;
  let invoked = false;
  for (const change of [{ id: "x" }, { contract: "x" }, { submission_id: record.digest }, { digest: null },
    { transactions: [] }, { transactions: [tx, tx] }, { transactions: new Array(2) }, { ignored: true },
    { transactions: [{ ...tx, unit: "" }] }, { transactions: [{ ...tx, tx_id: "not-a-graph" }] },
    { transactions: [{ ...tx, get hash() { invoked = true; return tx.hash; } }] },
    { transactions: Array.from({ length: 65 }, (_, i) => ({ ...tx, unit: "u" + i })) }])
    assert.throws(() => decisions.commit({ ...record, ...change }));
  assert.equal(invoked, false);
  assert.equal(decisions.decision(record.id), null);
});
