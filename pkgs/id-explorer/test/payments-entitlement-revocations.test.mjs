import assert from "node:assert/strict";
import test from "node:test";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { commitment, hex } from "../src/payments/signing.mjs";
import { entitlementRevocation, entitlementRevocationHistory, entitlementRevoked,
  prepareEntitlementRevocations, verifyEntitlementRevocation } from "../src/payments/entitlement-revocations.mjs";

const unit = "pending";
const gear = commitment("entitlement", "gear"), pass = commitment("entitlement", "pass");

async function fixture(t) {
  const { ctx, db, setExecHook } = makeSuperWorldCtx();
  t.after(() => db.close());
  ctx.id = unit;
  const [operator, authority, buyer] = await Promise.all([signer(), signer(), signer()]);
  const env = { LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER_UNITS: { [unit]: { authority: authority.id, issuer: operator.id, operator: operator.id,
      operator_capability: "admin", revocation: "operator" } }, LEDGER: { idFromName: id => id } };
  async function open() {
    const ledger = new CurrencyLedger(ctx, env);
    await ledger.open(unit);
    return ledger;
  }
  const ledger = await open();
  async function reversal(label, ids) {
    const purchase_id = commitment("purchase", label), issuance = commitment("issuance", label);
    const recording = commitment("payment", label);
    const plan = { unit, purchase_id, issuance, internal: "secret-rail-reference",
      entitlements: ids.map(id => ({ id, purchase_id, issuance, recording })) };
    const actor = { mode: "direct", signer: operator.id, principal: operator.id, capability_id: "admin",
      admin_id: operator.id };
    const ops = [{ kind: "revocation", actor, from: buyer.id, to: "revoked", amount: "5",
      rationale: "purchase-reversal", purchase_id, issuance }];
    const request = await proposal(unit, "internal-" + label, ops, [operator]);
    const { intent } = request;
    const intent_hash = commitment("intent", intent);
    const tx_id = commitment("transaction", { unit, caller: operator.id,
      nonce: intent.idempotency_key, intentHash: intent_hash });
    const outputs = [buyer.id, "revoked"].map((account, i) => ({
      account, balance: "available", amount: i ? "5" : "-5", kind: "revocation",
    }));
    const result = await ledger.record("outputs", { tx_id, intent_hash, submission_id: intent.submission_id,
      at: Date.now(), status: "settled", reason: null, outputs, proposal_hash: commitment("proposal", request) });
    const tx = { ...result.record, signature: result.signature, ops };
    const expected = { unit, authority: authority.id, purchase_id, issuance, tx_id,
      digest: commitment("outputs", result.record), recording };
    // Same transaction boundary as the sequencer, with a controlled failure
    // point after the transaction and proposal are visible inside SQLite.
    const commit = write => ctx.storage.transactionSync(() => {
      ledger.save("proposal:" + tx_id, request);
      ledger.sql.exec("INSERT INTO ledger_tx VALUES (?,?)", tx_id, JSON.stringify(tx));
      return write();
    });
    const prepare = () => prepareEntitlementRevocations(ledger, plan, tx, tx.at);
    return { plan, tx, commit, prepare, expected };
  }
  return { ledger, open, reversal, setExecHook, db };
}

test("#32556 signed withdrawal links the entitlement, its payment, purchase issuance and settled result", async t => {
  const { ledger, open, reversal, db } = await fixture(t);
  const sale = await reversal("one", [gear, gear, pass]);
  const write = await sale.prepare();
  assert.equal(await entitlementRevoked(ledger, gear), false);
  const ids = sale.commit(write);
  assert.equal(ids.length, 2);
  assert.deepEqual(ledger.storage.transactionSync(write), ids);
  const replay = await sale.prepare();
  assert.deepEqual(ledger.storage.transactionSync(replay), ids);
  const restarted = await open();
  for (const id of [gear, pass]) {
    const graph = await entitlementRevocation(restarted, id);
    assert.ok(ids.includes(graph.id));
    assert.deepEqual(graph.file.sources, [sale.expected.issuance, sale.expected.recording].sort());
    const record = await verifyEntitlementRevocation(graph, { ...sale.expected, entitlement_id: id });
    assert.equal(record.kind, "entitlement-revocation");
    assert.equal(record.first, null);
    assert.equal(record.at, sale.tx.at);
    assert.ok(Object.isFrozen(record));
    const data = new TextDecoder().decode(graph.bytes);
    assert.doesNotMatch(data, /secret-rail-reference|internal-one|idempotency_key|submission_id/);
    assert.equal((await entitlementRevocationHistory(restarted, id)).length, 1);
    assert.equal(await entitlementRevoked(restarted, id), true);
    await assert.rejects(verifyEntitlementRevocation(graph, { ...sale.expected, authority: "0".repeat(64) }));
    await assert.rejects(verifyEntitlementRevocation(graph, { ...sale.expected, recording: gear }));
    graph.bytes[0] ^= 1;
    await assert.rejects(verifyEntitlementRevocation(graph, sale.expected));
  }
  assert.throws(() => db.exec("DELETE FROM ledger_entitlement_revocations"), /immutable/);
  assert.throws(() => db.exec("UPDATE ledger_entitlement_revocations SET data='{}'"), /immutable/);
});

test("#32556 one withdrawal survives multiple funding purchases and concurrent preparation", async t => {
  const { ledger, reversal } = await fixture(t);
  const a = await reversal("first", [gear]), b = await reversal("second", [gear]);
  const [apply, stale] = await Promise.all([a.prepare(), b.prepare()]);
  const [first] = a.commit(apply);
  assert.throws(() => b.commit(stale), /bad-entitlement-revocation/);
  assert.equal(ledger.transaction(b.tx.tx_id), null);
  const [link] = b.commit(await b.prepare());
  assert.notEqual(first, link);
  assert.equal((await entitlementRevocation(ledger, gear)).id, first);
  const [one] = await entitlementRevocationHistory(ledger, gear, 0, 1);
  const [two] = await entitlementRevocationHistory(ledger, gear, one.seq);
  assert.equal(one.graph.id, first);
  assert.equal(two.graph.id, link);
  const evidence = await verifyEntitlementRevocation(two.graph, { ...b.expected, entitlement_id: gear, first });
  assert.equal(evidence.kind, "entitlement-revocation-link");
  assert.ok(two.graph.file.sources.includes(first));
  assert.deepEqual(ledger.storage.transactionSync(await b.prepare()), [link]);
  assert.equal((await entitlementRevocationHistory(ledger, gear)).length, 2);
});

test("#32556 transaction rollback includes every entitlement and rejects misbound settlement evidence", async t => {
  const { ledger, reversal, setExecHook } = await fixture(t);
  const sale = await reversal("fault", [gear, pass]);
  const write = await sale.prepare();
  assert.throws(() => ledger.storage.transactionSync(write), /bad-entitlement-revocation/);
  let inserted = 0;
  setExecHook(sql => {
    if (sql.startsWith("INSERT INTO ledger_entitlement_revocations") && ++inserted === 2) throw Error("write fault");
  });
  assert.throws(() => sale.commit(write), /write fault/);
  setExecHook(null);
  assert.equal(ledger.transaction(sale.tx.tx_id), null);
  assert.equal(ledger.load("proposal:" + sale.tx.tx_id), null);
  assert.equal(await entitlementRevoked(ledger, gear), false);
  assert.equal(await entitlementRevoked(ledger, pass), false);
  const { plan, tx } = sale;
  await assert.rejects(prepareEntitlementRevocations(ledger, { ...plan, issuance: pass }, tx, tx.at));
  await assert.rejects(prepareEntitlementRevocations(ledger, plan, { ...tx, signature: "0".repeat(128) }, tx.at));
  // The signed output is unchanged. An attacker replaced both the plan
  // and the unsigned operation projection, but cannot replace the intent.
  const forged = structuredClone({ plan, tx });
  forged.plan.purchase_id = forged.tx.ops[0].purchase_id = pass;
  for (const item of forged.plan.entitlements) item.purchase_id = pass;
  const invalid = await prepareEntitlementRevocations(ledger, forged.plan, forged.tx, tx.at);
  assert.throws(() => sale.commit(invalid), /bad-entitlement-revocation/);
  assert.equal(await entitlementRevoked(ledger, gear), false);
  assert.equal(sale.commit(write).length, 2);
});
