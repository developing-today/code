// Same document, same passkey session, same signed buyer and provisional
// ledger as the real hosted checkout. All requests stay inside the fixture.
import assert from "node:assert/strict";
import { sign } from "../../src/payments/signing.mjs";

export async function buyGear(page, f, returned, restart, purchase, interrupted) {
  const { buyer, owner, ledger, currency, state, registry, proposal, gear, home } = f;
  const approvals = [];
  let order;
  await page.exposeBinding("approveMarket", async ({ frame }, domain, record) => {
    assert.equal(frame.url(), returned);
    if (domain === "market-accept") {
      assert.equal(record.offer, proposal.id);
      assert.equal(record.actor, buyer.id);
    } else {
      assert.equal(domain, "intent");
      assert.equal(record.unit, ledger.unit);
      assert.equal(record.caller, buyer.id);
      assert.equal(record.ops.length, 1);
      const [op] = record.ops;
      assert.equal(op.kind, "marketplace-order");
      assert.equal(op.listing_id, f.listing.id);
      assert.equal(op.to, owner.id);
      assert.equal(op.amount, "10");
      assert.equal(op.fee, "2");
      order = op.order_id;
    }
    approvals.push(domain);
    return sign(buyer.key, domain, record);
  });
  async function mount() {
    await page.evaluate(async ({ buyer, operator, home, registered, order }) => {
      const { mountPrivateMarket } = await import("/market.mjs");
      await mountPrivateMarket(document.querySelector("main"), {
        buyer, operator, home, order, query: "maple", signal: new AbortController().signal,
        currency: unit => unit === registered.unit ? registered : null, current: () => true,
        approve: (domain, record) => window.approveMarket(domain, record),
      }).ready;
    }, { buyer: buyer.id, operator: owner.id, registered: registry.resolve(ledger.unit), order, home });
  }
  const button = name => page.getByRole("button", { name, exact: true });
  await mount();
  await button("Review Maple coat").click();
  await page.getByText("You pay 10 Pending credits (credits-p).").waitFor();
  await page.getByText("Seller receives 8. Fee 2.").waitFor();
  await page.getByText("For use only. Cannot be transferred.").waitFor();
  await page.getByText(/You pay 10/).evaluate(p => { p.hidden = true; });
  await button("Accept offer").click();
  await page.getByText(/Marketplace unavailable/).waitFor();
  assert.deepEqual(approvals, []);
  await button("Back to catalog").click();
  await button("Review Maple coat").click();
  await button("Accept offer").click();
  await button("Confirm purchase").waitFor();
  assert.deepEqual(approvals, ["market-accept"]);
  assert.equal((await ledger.account(buyer.id)).available, "30");
  await page.reload();
  await mount();
  await button("Review Maple coat").click();
  if (interrupted) state.interruptMarket = "fund";
  await button("Confirm purchase").click();
  if (interrupted) {
    await button("Check purchase status").click();
    await page.getByText("Payment received", { exact: true }).waitFor();
    assert.equal(await button("Confirm purchase").count(), 0);
    assert.equal((await ledger.account(buyer.id)).available, "20");
    await button("Back to catalog").click();
    await button("Review Maple coat").click();
    await button("Finish delivery").waitFor();
    assert.equal(await button("Confirm purchase").count(), 0);
    await restart();
    await page.reload();
    await mount();
    await button("Finish delivery").click();
  }
  await page.getByText("Purchase complete", { exact: true }).waitFor();
  assert.deepEqual(approvals, ["market-accept", "intent"]);
  assert.equal((await ledger.account(buyer.id)).available, "20");
  assert.equal((await ledger.account(owner.id)).available, "8");
  assert.equal((await ledger.account("fees")).available, "2");
  const { market, wallet } = await restart();
  await page.reload();
  await mount();
  await page.getByText("Item " + gear.id).waitFor();
  await button("Check item access").click();
  await page.getByText(/Available for use/).waitFor();
  const [grant] = market.grants.ids(order);
  assert.equal(await market.grants.authorize(grant, { buyer: buyer.id, object: gear.id, operation: "transfer" }), false);
  state.status = "Chargedback";
  await wallet.alarm();
  await button("Check item access").click();
  await page.getByText("Item access unavailable.").waitFor();
  assert.equal((await wallet.history()).trace.plan(purchase).revoked, "30");
  for (const id of [buyer.id, owner.id, "fees"]) assert.equal((await ledger.account(id)).available, "0");
  assert.equal((await currency.account("issuance")).available, "0");
  assert.equal(state.captures, 1);
  if (interrupted) console.log("PASS posted purchase recovered after restart without a second payment signature");
  else console.log("PASS passkey checkout, catalog, signed acceptance, fee, nontransferable gear, restart and chargeback");
}
