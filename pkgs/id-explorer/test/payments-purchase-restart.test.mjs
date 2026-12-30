import assert from "node:assert/strict";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { purchaseHost } from "../src/payments/purchase-host.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const since = "2026-01-01T00:00:00Z";

async function issued(t) {
  let now = Date.now();
  t.mock.method(Date, "now", () => now);
  const directory = await mkdtemp(join(tmpdir(), "purchase-restart-"));
  const f = await purchaseFixture(t, { journalFile: join(directory, "private.sqlite") });
  t.after(() => rm(directory, { recursive: true, force: true }));
  const { purchase_id: id } = await f.begin();
  f.state.status = "Approved";
  const paid = await f.host.service.returned(id, f.buyer.id);
  assert.equal(paid.status, "issued");
  const { recording } = await f.ledger.verify(paid.tx_id);
  const rows = query => f.journal.sql.exec(query, id).toArray();
  const [{ issued_at }] = rows("SELECT issued_at FROM hosted_purchases WHERE id=?");
  now = issued_at + f.windowMs - 1;
  f.state.status = "Refunded";
  return { ...f, id, paid, recording, rows, advance: ms => { now += ms; } };
}

test("#32542 a committed Steam refund survives loss of the adapter reply and resumes past cutoff", async t => {
  const { hostOptions, steam, ledger, currency, state, buyer, journal, restart, id, paid, recording,
    rows, advance } = await issued(t);
  const observed = Date.now();
  let reply;
  const interrupted = purchaseHost(journal, { ...hostOptions(), methods: { steam: {
    ...steam,
    async check(...args) {
      // QueryTxn and the private method write completed. The host never
      // receives the result and cannot post a debit until it restarts.
      reply = await steam.check(...args);
      throw Error("adapter reply lost");
    },
  } } });
  await assert.rejects(interrupted.service.refresh(id), /purchase-unavailable/);
  assert.deepEqual(reply, { status: "reversed", reason: "refund" });
  assert.equal((await ledger.account(buyer.id)).available, "30");
  assert.equal((await ledger.account("revoked")).available, "0");

  advance(10);
  journal.reopen();
  const resumed = restart();
  assert.deepEqual(rows("SELECT reversal FROM steam_purchases WHERE purchase=?"), [{ reversal: "refund" }]);
  assert.deepEqual(rows("SELECT state FROM hosted_purchases WHERE id=?"), [{ state: "reconciling" }]);
  assert.deepEqual(rows("SELECT reason,confirmed_at FROM hosted_reversals WHERE id=?"),
    [{ reason: "refund", confirmed_at: observed }]);
  assert.deepEqual(rows("SELECT method FROM purchase_checks WHERE id=?"), [{ method: "steam" }]);
  assert.equal(resumed.service.exchangeable(id), false);
  // A missing report and an offline provider cannot suppress committed work.
  state.reportError = true;
  state.queryError = true;
  let queries = 0;
  state.onQuery = () => { queries++; };
  assert.deepEqual(await resumed.service.reconcile("steam", since, 1), { checked: 1, failed: 0, unavailable: true });
  const receipt = resumed.service.status(id, buyer.id);
  assert.equal(receipt.status, "reversed");
  assert.equal(resumed.service.reversalTime(id, recording), observed);
  assert.deepEqual((await resumed.history()).settlements, [paid.tx_id, receipt.reversal_tx_id]);
  assert.equal((await ledger.account("revoked")).available, "30");
  assert.equal((await ledger.account(buyer.id)).available, "0");
  assert.equal((await currency.account(buyer.id)).available, "0");
  journal.reopen();
  assert.deepEqual(await restart().service.reconcile("steam", since, 1), { checked: 0, failed: 0, unavailable: true });
  assert.deepEqual(rows("SELECT method FROM purchase_checks WHERE id=?"), []);
  assert.deepEqual(await restart().service.refresh(id), receipt);
  assert.equal(queries, 0);
  assert.equal(state.captures, 1);
});

test("#32542 a failed queue write rolls back the adapter cache and cannot backdate a later confirmation", async t => {
  const { state, journal, host, ledger, id, paid, recording, restart, rows, advance } = await issued(t);
  let queries = 0;
  state.onQuery = () => { queries++; };
  journal.sql.exec(`CREATE TRIGGER interrupt_queue BEFORE INSERT ON purchase_checks
    BEGIN SELECT RAISE(ABORT,'interrupted'); END`);
  await assert.rejects(host.service.refresh(id), /purchase-unavailable/);
  journal.reopen();
  assert.deepEqual(rows("SELECT reversal FROM steam_purchases WHERE purchase=?"), [{ reversal: null }]);
  assert.deepEqual(rows("SELECT state FROM hosted_purchases WHERE id=?"), [{ state: "issued" }]);
  assert.deepEqual(rows("SELECT confirmed_at FROM hosted_reversals WHERE id=?"), []);
  journal.sql.exec("DROP TRIGGER interrupt_queue");
  advance(1);
  const { service } = restart();
  assert.deepEqual(await service.refresh(id), paid);
  assert.equal(queries, 2);
  assert.deepEqual(rows("SELECT confirmed_at FROM hosted_reversals WHERE id=?"), [{ confirmed_at: Date.now() }]);
  assert.deepEqual(rows("SELECT method FROM purchase_checks WHERE id=?"), []);
  assert.equal(service.reversalTime(id, recording), null);
  assert.equal(service.exchangeable(id), true);
  assert.equal((await ledger.account("revoked")).available, "0");
});
