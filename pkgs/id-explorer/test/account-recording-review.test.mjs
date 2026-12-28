// Private account and in-memory currency fixtures only. A review decision
// must never alter the ledger or supply an operator's recording signature.
import assert from "node:assert/strict";
import test from "node:test";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { cloudflareLedger } from "../src/payments/ledger-core.mjs";
import { commitment, hex } from "../src/payments/signing.mjs";
import { makeSuperWorldCtx } from "./e2e-teamwork/helpers/doubles.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { fixture, proof, submit } from "./takedown-fixture.mjs";

const refused = { refused: true };
const projection = (tx, changes = {}) => ({ kind: "transfer", unit: "platform", operator: "a".repeat(64),
  tx_id: proof(tx), digest: proof(tx + 20), visibility: "withheld", ...changes });

async function setup(t) {
  const { send, a, operator, restart } = await fixture(t);
  const manage = (command, interrupt) => send(operator, "administration", command, interrupt);
  const overview = () => manage({ owner: operator.actor, op: "overview" });
  const access = value => send(operator, "admin:access", value);
  const seed = rows => send(operator, "admin:recordings", rows);
  const review = async (row, changes = {}, options = {}) => ({
    op: "recording", owner: operator.actor,
    signed: await submit(operator, { ...row, decision: "approve", reason: "Reviewed private request", ...changes },
      { operation: "review-recording", ...options }),
  });
  return { send, a, operator, restart, manage, overview, access, seed, review };
}

test("workerd: a private review binds one signed transfer and leaves all public outputs available", async t => {
  const { manage, overview, access, seed, review, restart } = await setup(t);
  const { ctx, db } = makeSuperWorldCtx();
  t.after(() => db.close());
  const [issuer, authority, buyer, seller] = await Promise.all(Array.from({ length: 4 }, signer));
  const unit = "platform", direct = actor => ({ signer: actor.id, principal: actor.id, mode: "direct" });
  ctx.id = unit;
  ctx.storage.getAlarm = async () => 1;
  const env = {
    LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)),
    LEDGER_UNITS: { [unit]: { issuer: issuer.id, authority: authority.id, operator: issuer.id,
      operator_capability: "fixture-admin", revocation: "operator", apps: {} } },
    LEDGER: { idFromName: id => id, get: () => ({ fetch: (url, init) => host.fetch(new Request(url, init)) }) },
  };
  const host = new CurrencyLedger(ctx, env), ledger = cloudflareLedger(env, unit);
  const funded = await ledger.submit(await proposal(unit, "fund", [{
    kind: "issuance", actor: direct(issuer), from: "issuance", to: buyer.id, amount: "27",
  }], [issuer]));
  assert.equal(funded.status, "settled");
  const sale = await ledger.submit(await proposal(unit, "transfer", [{
    kind: "transfer", actor: direct(buyer), from: buyer.id, to: seller.id, amount: "13",
  }], [buyer, seller]));
  assert.equal(sale.status, "settled");
  const before = await ledger.verify(sale.tx_id);
  assert.equal(before.digest, commitment("outputs", before.record));
  const first = { unit, operator: issuer.id, tx_id: sale.tx_id, digest: before.digest,
    kind: "transfer", visibility: "withheld" };
  await seed([first, projection(2)]);
  await access({ role: "recordings" });
  const { recordings } = await overview();
  assert.deepEqual(recordings.map(row => row.decision), [null, null]);
  assert.equal(recordings[0].digest, before.digest);
  for (const field of ["outputs", "amount", "reason", "signature", "approval"])
    assert.equal(Object.hasOwn(recordings[0], field), false);
  const approval = await review(recordings[0]);
  assert.ok((await manage(approval)).id);
  assert.deepEqual(await manage(approval), refused);
  assert.deepEqual(await manage(await review(recordings[0], { decision: "reject" })), refused);
  assert.deepEqual((await overview()).recordings.map(row => row.decision), ["approve", null]);
  const nonce = approval.signed.event.nonce;
  assert.deepEqual(await manage(await review(recordings[1], {}, { nonce })), refused);
  assert.ok((await manage(await review(recordings[1], { decision: "reject" }))).id);
  await restart();
  assert.deepEqual((await overview()).recordings.map(row => row.decision), ["approve", "reject"]);
  await seed([{ ...first, digest: proof(99) }]);
  assert.deepEqual(await overview(), refused);
  const after = await ledger.verify(sale.tx_id);
  assert.equal(after.digest, before.digest);
  assert.deepEqual(after.record, before.record);
  assert.deepEqual(after.record.outputs, sale.outputs);
  assert.equal((await ledger.account(seller.id)).available, "13");
});

test("workerd: current clearance, direct admin, exact scope and pending status gate each review", async t => {
  const { a, send, operator, access, seed, overview, review, manage } = await setup(t);
  const original = projection(3);
  await seed([original]);
  const [row] = (await overview()).recordings;
  const change = await review(row);
  assert.deepEqual(await send(a, "administration", { owner: a.actor, op: "overview" }), refused);
  assert.deepEqual(await send(a, "administration", change), refused);
  assert.deepEqual(await send(operator, "administration", change, null, "https://other.test"), refused);
  for (const scope of [{ role: "runtime" }, { role: "catalog" }, { ceiling: "internal" }]) {
    await access(scope);
    assert.equal((await overview()).recordings, undefined);
    assert.deepEqual(await manage(change), refused);
  }
  await access({ role: "recordings" });
  assert.deepEqual(await manage(change, "admin-revoke"), refused);
  await access({ role: "recordings" });
  for (const delta of [{ unit: "other" }, { operator: "b".repeat(64) }, { tx_id: proof(8) }, { digest: proof(9) },
    { visibility: "public" }, { id: proof(40) }, { decision: "later" }, { scope: "all" }, { reason: " " }])
    assert.deepEqual(await manage(await review(row, delta)), refused);
  for (const invalid of [[original, original], [{ ...original, kind: "issuance" }], [{ ...original, amount: "4" }]]) {
    await seed(invalid);
    assert.deepEqual(await overview(), refused);
  }
  for (const replaced of [[], [{ ...original, digest: proof(34) }], [{ ...original, operator: "b".repeat(64) }]]) {
    await seed(replaced);
    assert.deepEqual(await manage(change), refused);
  }
  await seed([original]);
  const results = await Promise.all([manage(change), manage(await review(row, { decision: "reject" }))]);
  assert.equal(results.filter(result => result.id).length, 1);
  assert.equal(results.filter(result => result.refused).length, 1);
});
