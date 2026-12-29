import assert from "node:assert/strict";
import test from "node:test";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const first = "2026-01-01T00:00:00Z", next = "2026-01-02T00:00:00Z";

test("method reports only wake authenticated queries, never capture or provide public evidence", async t => {
  const { buyer, ledger, currency, host, restart, begin, state, journal } = await purchaseFixture(t);
  const { purchase_id } = await begin();
  const poll = service => service.reconcile("steam", first, 1);
  state.status = "Approved";
  state.report = next;
  const result = await Promise.all([poll(host.service), poll(host.service)]);
  assert.deepEqual(result, Array(2).fill({ checked: 1, failed: 0, unavailable: false }));
  assert.deepEqual(state.since, [first]);
  assert.equal(state.captures, 0);
  assert.equal((await ledger.account(buyer.id)).available, "0");
  assert.equal(host.service.status(purchase_id, buyer.id).status, "pending");
  // Steam succeeded independently. A report alone still cannot issue.
  state.status = "Succeeded";
  state.queryError = true;
  assert.deepEqual(await poll(restart().service), { checked: 0, failed: 1, unavailable: false });
  assert.equal((await ledger.account(buyer.id)).available, "0");
  assert.equal(journal.sql.exec("SELECT count(*) AS n FROM purchase_checks").toArray()[0].n, 1);
  state.queryError = false;
  state.reportError = true;
  assert.deepEqual(await poll(restart().service), { checked: 1, failed: 0, unavailable: true });
  assert.equal((await ledger.account(buyer.id)).available, "30");
  assert.equal((await currency.account(buyer.id)).available, "0");
  assert.equal(state.captures, 0);
  state.reportError = false;
  state.status = "Chargedback";
  const { service, history } = restart();
  assert.deepEqual(await poll(service), { checked: 1, failed: 0, unavailable: false });
  assert.equal(service.status(purchase_id, buyer.id).status, "reversed");
  assert.equal((await ledger.account("revoked")).available, "30");
  assert.deepEqual(await poll(service), { checked: 0, failed: 0, unavailable: false });
  assert.deepEqual(state.since, [first, next, next, next, next]);
  assert.equal((await history()).settlements.length, 2);
  await assert.rejects(service.reconcile("other", first));
  await assert.rejects(service.reconcile("steam", "invalid"));
  await assert.rejects(service.reconcile("steam", first, 65));
});
