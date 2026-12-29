import assert from "node:assert/strict";
import test from "node:test";
import { verifyPublicPayment } from "../src/payments/public-verification.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";
import { proposal } from "./payments/conformance.mjs";

test("hosted purchase: confirmation, publication, restart, private references, and one exact chargeback", async t => {
  const { buyer, owner, ledger, currency, host, begin, restart, journal, object, resolve, state, steamId, transid } =
    await purchaseFixture(t);
  const { purchase_id: id, url, status } = await begin();
  assert.equal(status, "pending");
  assert.equal(new URL(new URL(url).searchParams.get("returnurl")).searchParams.get("purchase_id"), id);
  await assert.rejects(host.service.returned(id, owner.id));
  assert.equal((await host.service.returned(id, buyer.id)).status, "pending");
  state.status = "Approved";
  assert.equal((await host.service.refresh(id)).status, "pending");
  assert.equal(state.captures, 0);
  assert.equal((await ledger.account("issuance")).available, "0");
  const nonce = "purchase-" + id.split(".").at(-1);
  const signed = await proposal(ledger.unit, "squat", [{ kind: "transfer", from: buyer.id, to: owner.id, amount: "1",
    actor: { mode: "direct", signer: buyer.id, principal: buyer.id } }], [buyer], { submission_id: nonce });
  assert.equal((await ledger.submit(signed)).reason, "reserved-purchase-submission");
  const [paid, ...retries] = await Promise.all(Array.from({ length: 4 }, () => host.service.returned(id, buyer.id)));
  assert.equal(paid.status, "issued");
  for (const retry of retries) assert.deepEqual(retry, paid);
  assert.equal(state.captures, 1);
  assert.equal((await ledger.account(buyer.id)).available, "30");
  assert.equal((await ledger.account("issuance")).available, "-30");
  assert.equal((await currency.account(buyer.id)).available, "0");
  const { trace } = await host.history();
  const row = trace.byPurchase(id);
  assert.deepEqual(trace.byBuyer(buyer.id), [row]);
  assert.equal(row.method, "steam");
  assert.equal(row.amount, "30");
  assert.equal(row.tx_id, paid.tx_id);
  assert.equal(row.recording, (await ledger.verify(paid.tx_id)).recording);
  const { service, history } = restart();
  assert.deepEqual(service.status(id, buyer.id), paid);
  state.status = "Chargedback";
  const reversed = await service.refresh(id);
  assert.equal(reversed.status, "reversed");
  assert.deepEqual(await restart().service.refresh(id), reversed);
  assert.equal((await ledger.account(buyer.id)).available, "0");
  assert.equal((await ledger.account("revoked")).available, "30");
  assert.equal((await currency.account("issuance")).available, "0");
  const after = await history();
  assert.equal(after.trace.plan(id).revoked, "30");
  assert.deepEqual(after.settlements, [paid.tx_id, reversed.reversal_tx_id]);
  const internal = journal.sql.exec("SELECT reference FROM hosted_purchases WHERE id=?", id).toArray()[0];
  assert.ok(internal.reference);
  for (const tx of after.settlements) {
    const check = await verifyPublicPayment({
      unit: ledger.unit, operator: owner.id, tx_id: tx, resolveName: async name => (await resolve(name)).binding,
      readBlob: async id => (await object(id)).bytes, lookup: (name, key) => name === ledger.unit && ledger.verify(key),
    });
    assert.equal(check.verified, true, JSON.stringify(check.elements));
    const { recording } = await ledger.verify(tx);
    const bytes = new TextDecoder().decode((await object(recording)).bytes);
    const published = JSON.stringify([bytes, await ledger.transaction(tx), paid, reversed, await ledger.log(0, 100)]);
    assert.ok(bytes.includes(id));
    for (const secret of [steamId, transid, state.orderid, state.url, internal.reference, "192.0.2.43"])
      assert.equal(published.includes(secret), false);
  }
});

test("hosted purchase: missing responses after issuance and in-window refund recover even after expiry", async t => {
  let now = Date.now();
  t.mock.method(Date, "now", () => now);
  const { buyer, host, state, ledger, begin, restart, env, windowMs } = await purchaseFixture(t);
  const { purchase_id: id } = await begin();
  const get = env.LEDGER.get;
  let losses = 2;
  env.LEDGER.get = name => ({ async fetch(url, init) {
    const response = await get(name).fetch(url, init);
    if (JSON.parse(init.body).op === "submit" && losses > 0) {
      losses--;
      throw Error("lost response");
    }
    return response;
  } });
  // Construct a fresh host so its LedgerCore handle uses the fault injection.
  assert.equal(host.service.status(id, buyer.id).status, "pending");
  state.status = "Approved";
  await assert.rejects(restart().service.returned(id, buyer.id));
  assert.equal((await ledger.account(buyer.id)).available, "30");
  state.status = "Refunded";
  now += windowMs - 1;
  await assert.rejects(restart().service.refresh(id));
  assert.equal(losses, 0);
  assert.equal((await ledger.account("revoked")).available, "30");
  now += 10;
  const recovered = restart();
  const receipt = await recovered.service.refresh(id);
  assert.equal(receipt.status, "reversed");
  assert.deepEqual((await recovered.history()).settlements, [receipt.tx_id, receipt.reversal_tx_id]);
  assert.equal(state.captures, 1);
});
