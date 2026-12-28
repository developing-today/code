import assert from "node:assert/strict";
import test from "node:test";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { verifyPublicReturn } from "../src/payments/public-return.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

test("public purchase return survives a delayed debit and lost recording acknowledgement", async t => {
  let now = Date.now();
  t.mock.method(Date, "now", () => now);
  const { buyer, owner, ledger, currency, policy, actors, env, host, restart, state, begin,
    windowMs, object, resolve, steamId, transid } = await purchaseFixture(t);
  const { purchase_id } = await begin();
  state.status = "Approved";
  const issued = await host.service.returned(purchase_id, buyer.id);
  const issuance = issued.tx_id;
  const before = await ledger.checkpoint();
  const first = await ledger.verify(issuance);

  // Save the authenticated method observation in-window. Delay actual
  // application until after the deadline by interrupting submission.
  state.status = "Refunded";
  now += windowMs - 1;
  const observed = now;
  const get = env.LEDGER.get;
  let interrupted = false;
  env.LEDGER.get = unit => ({ async fetch(url, init) {
    if (JSON.parse(init.body).op === "submit") {
      interrupted = true;
      throw Error("interrupted");
    }
    return get(unit).fetch(url, init);
  } });
  await assert.rejects(restart().service.refresh(purchase_id));
  assert.equal(interrupted, true);
  assert.equal((await ledger.account(buyer.id)).available, "30");
  env.LEDGER.get = get;
  now += 50_000;
  const actor = actors.get(ledger.unit);
  const exec = actor.sql.exec.bind(actor.sql);
  let target, tx;
  const lose = t.mock.method(actor.sql, "exec", (query, ...args) => {
    if (query.includes("UPDATE ledger_recordings SET target=")) {
      [target, , tx] = args;
      throw Error("lost acknowledgement after graph upload");
    }
    return exec(query, ...args);
  });
  await assert.rejects(restart().service.refresh(purchase_id));
  lose.mock.restore();
  assert.ok(tx && target);
  const uploaded = await object(target);
  assert.equal((await ledger.verify(tx)).recording, null);
  const inputs = { policy, buyer: buyer.id, purchase_id, issuance, revocations: [tx],
    resolveName: async name => (await resolve(name)).binding,
    readBlob: async id => (await object(id)).bytes,
    lookup: (unit, id) => unit === ledger.unit ? ledger.verify(id) : null };
  const missing = await verifyPublicReturn(inputs);
  assert.equal(missing.linkage, "missing");
  assert.equal(missing.issuance.verified, true);
  assert.equal(missing.revocations[0].verified, false);

  actors.set(ledger.unit, new CurrencyLedger(actor.ctx, env));
  const fresh = restart();
  const receipt = await fresh.service.refresh(purchase_id);
  assert.equal(receipt.status, "reversed");
  assert.equal(receipt.reversal_tx_id, tx);
  const after = await ledger.checkpoint();
  assert.equal(after.record.previous, before.binding.target);
  assert.equal((await ledger.verify(issuance)).recording, first.recording);
  assert.equal((await ledger.verify(tx)).recording, target);
  assert.deepEqual((await object(target)).bytes, uploaded.bytes);
  assert.deepEqual((await fresh.history()).settlements, [issuance, tx]);
  assert.equal((await ledger.account("revoked")).available, "30");
  assert.equal((await currency.account(buyer.id)).available, "0");
  const result = await verifyPublicReturn(inputs);
  assert.equal(result.verified, true);
  assert.equal(result.confirmed_at, observed);
  assert.equal(result.amount, "30");
  assert.equal(result.revocations[0].receipts[0].state, "not-expected");
  for (const secret of [steamId, transid, state.orderid, state.url, "192.0.2.43"])
    assert.equal(JSON.stringify(result).includes(secret), false);
  for (const changes of [{ buyer: owner.id }, { revocations: [tx, tx] }, { revocations: [issuance] },
    { policy: { ...policy } }, { revocations: [] }, { revocations: Array(65).fill(tx) }])
    assert.equal((await verifyPublicReturn({ ...inputs, ...changes })).verified, false);
  const forged = await verifyPublicReturn({ ...inputs, async lookup(unit, id) {
    const proof = await inputs.lookup(unit, id);
    if (id === tx) proof.record.reversal_at++;
    return proof;
  } });
  assert.equal(forged.verified, false);
  assert.equal(forged.revocations[0].elements.outputs, "broken");
});
