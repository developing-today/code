import assert from "node:assert/strict";
import test from "node:test";
import { scheduledPurchases } from "../src/payments/purchase-alarm.mjs";
import { sign } from "../src/payments/signing.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const since = "2026-01-01T00:00:00Z", later = "2026-01-02T00:00:00Z", interval = 10_000;

async function fixture(t, options) {
  let now = Date.now(), due = null, fail = false;
  t.mock.method(Date, "now", () => now);
  const f = await purchaseFixture(t, options);
  f.journal.getAlarm = async () => due;
  f.journal.setAlarm = async at => {
    if (fail) throw Error("alarm unavailable");
    due = at;
  };
  const open = async (methods = f.hostOptions().methods, overrides = {}) => {
    const host = await scheduledPurchases(f.journal, { ...f.hostOptions(), methods },
      { since, interval, limit: 1, ...overrides });
    f.env.PROVISIONAL_UNITS[f.policy.provisional] = host.projection;
    return host;
  };
  function consume() {
    assert.ok(due && due >= now);
    now = due;
    due = null;
  }
  return { ...f, open, consume, due: () => due, fail: value => { fail = value; } };
}

test("private purchase alarm resumes a paid order and reverses once without a wallet or a capture", async t => {
  const { open, consume, due, buyer, state, ledger, currency, journal } = await fixture(t);
  const host = await open();
  assert.equal(due(), Date.now() + interval);
  const record = host.service.quote({ buyer: buyer.id, method: "steam", sku: "pack",
    idempotency_key: "hosted", valid_until: Date.now() + 60_000 });
  const { purchase_id } = await host.service.start({ record,
    signature: await sign(buyer.key, "purchase-intent", record) });
  state.status = "Approved";
  state.report = later;
  assert.equal(await host.alarm(), undefined); // early duplicate delivery
  assert.equal(state.since, undefined);
  consume();
  const first = host.alarm();
  assert.equal(first, host.alarm());
  assert.deepEqual(await first, { checked: 1, failed: 0, unavailable: false });
  assert.equal(due(), Date.now() + interval);
  assert.equal((await ledger.account(buyer.id)).available, "0");
  state.status = "Succeeded";
  state.queryError = true;
  consume();
  assert.deepEqual(await host.alarm(), { checked: 0, failed: 1, unavailable: false });
  assert.equal((await ledger.account(buyer.id)).available, "0");
  state.queryError = false;
  state.reportError = true;
  const again = await open();
  consume();
  assert.deepEqual(await again.alarm(), { checked: 1, failed: 0, unavailable: true });
  const issued = again.service.status(purchase_id, buyer.id);
  assert.equal(issued.status, "issued");
  assert.equal((await ledger.account(buyer.id)).available, "30");
  state.reportError = false;
  state.status = "Chargedback";
  consume();
  const restarted = await open();
  assert.deepEqual(await restarted.alarm(), { checked: 1, failed: 0, unavailable: false });
  const receipt = restarted.service.status(purchase_id, buyer.id);
  assert.equal(receipt.status, "reversed");
  consume();
  assert.deepEqual(await restarted.alarm(), { checked: 0, failed: 0, unavailable: false });
  assert.deepEqual(state.since, [since, later, later, later, later]);
  assert.equal(state.captures, 0);
  assert.deepEqual((await restarted.history()).settlements, [issued.tx_id, receipt.reversal_tx_id]);
  assert.equal((await ledger.account("revoked")).available, "30");
  assert.equal((await currency.account(buyer.id)).available, "0");
  assert.equal(journal.sql.exec("SELECT COUNT(*) AS n FROM purchase_checks").toArray()[0].n, 0);
});

test("one method per alarm, with durable rotation and a wakeup before any provider work", async t => {
  const { open, consume, due, fail, steam, state } = await fixture(t, { windows: { alternate: 3600 } });
  let alternate = 0;
  const methods = { steam, alternate: { ...steam, name: "alternate", report: async () => {
    assert.equal(due(), Date.now() + interval);
    alternate++;
    throw Error("private method detail");
  } } };
  fail(true);
  await assert.rejects(open(methods));
  fail(false);
  const host = await open(methods);
  consume();
  fail(true);
  await assert.rejects(host.alarm());
  assert.equal(alternate, 0);
  fail(false);
  assert.deepEqual(await (await open(methods)).alarm(), { checked: 0, failed: 0, unavailable: true });
  assert.equal(alternate, 1);
  assert.equal(state.since, undefined);
  state.reportError = true;
  const again = await open(methods);
  consume();
  await again.alarm();
  assert.deepEqual(state.since, [since]);
  assert.equal(alternate, 1);
  consume();
  await (await open(methods)).alarm();
  assert.equal(alternate, 2);
  await assert.rejects(open({ missing: methods.alternate }));
  await assert.rejects(open(methods, { since: "2026-02-30T00:00:00Z" }));
  await assert.rejects(open(methods, { limit: 65 }));
  await assert.rejects(open(methods, { interval: 0 }));
});
