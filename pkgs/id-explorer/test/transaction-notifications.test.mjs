import assert from "node:assert/strict";
import test from "node:test";
import { transactionFixture } from "./transaction-fixture.mjs";

test("#32561 verified private statements filter failures, phases and known absence before pagination", async t => {
  const { payer, seller, other, fund, settled, failed, staged, notify, sync, change,
    read, selection, send, restart } = await transactionFixture(t);
  const ids = async (user, mode) => (await read(user, mode)).map(row => row.tx_id);
  const denied = { refused: true };
  assert.deepEqual(await notify(other, "sync-transactions", { wallet: payer.id }), denied);
  assert.deepEqual(await notify(payer, "sync-transactions", { wallet: payer.id, failed: true }), denied);
  assert.deepEqual(await send(payer, "notify", { op: "sync-transactions", wallet: payer.id, owner: payer.actor },
    "https://other.test"), denied);
  await change({ corrupt: failed });
  assert.deepEqual(await sync(payer), denied);
  assert.deepEqual(await read(payer), []);
  await change({ corrupt: null, withdraw: staged });
  assert.deepEqual(await sync(payer), denied);
  await change({ changed: false, withdraw: null });
  assert.deepEqual(await read(payer), []);
  assert.deepEqual(await sync(payer), { more: false });
  assert.deepEqual(await sync(payer), { more: false });
  assert.deepEqual(await ids(payer), [staged, failed, settled, fund]);
  assert.deepEqual(await ids(payer, "failures"), [failed]);
  assert.deepEqual(await ids(payer, "multi-stage"), [staged]);
  assert.deepEqual(await ids(payer, "offline-party"), [settled]);
  assert.deepEqual(await notify(payer, "inbox"), []);
  assert.deepEqual(await notify(payer, "inbox", selection(payer, "unknown")), denied);
  assert.deepEqual(await notify(payer, "inbox", { transactions: {
    ...selection(payer).transactions, enabled: "true",
  } }), denied);
  assert.deepEqual(await notify(payer, "inbox", { ...selection(payer, "failures"), limit: 1 }), await read(payer, "failures"));
  const [card] = await read(payer, "failures");
  assert.deepEqual(Object.keys(card).sort(), ["at", "destination", "id", "kind", "outcome", "read", "ref", "tx_id", "unit"]);
  const resolve = user => notify(user, "resolve", { ...selection(user), id: card.id });
  const mark = () => notify(payer, "mark", { ...selection(payer), id: card.id, read: true });
  assert.equal((await mark()).read, true);
  await sync(other);
  await sync(seller);
  assert.deepEqual(await resolve(other), denied);
  assert.deepEqual(await read(other), []);
  assert.deepEqual(await ids(seller), [staged, settled]);
  assert.deepEqual(await resolve(seller), denied);
  assert.deepEqual(await notify(payer, "inbox", selection(seller)), []);
  await restart();
  assert.equal((await resolve(payer)).read, true);
  assert.deepEqual(await ids(payer, "offline-party"), [settled]);
  for (const delta of [{ blocked: failed }, { restricted: true }, { changed: true }]) {
    await change(delta);
    assert.deepEqual(await read(payer, "failures"), []);
    assert.deepEqual(await resolve(payer), denied);
    assert.deepEqual(await mark(), denied);
    await change({ blocked: null, restricted: false, changed: false });
  }
});

test("#32561 catch-up survives restarts and concurrent readers without duplicating or signing", async t => {
  const { payer, transfer, send, sync, notify, selection, restart } = await transactionFixture(t);
  for (let i = 0; i < 15; i++) await transfer("pay-" + i);
  const queue = () => send(payer, "queue");
  const initial = await queue();
  const [one, two] = await Promise.all([sync(payer), sync(payer)]);
  assert.ok(one.more || two.more);
  await restart();
  assert.deepEqual(await sync(payer), { more: false });
  await transfer("late");
  await sync(payer);
  const newest = await notify(payer, "inbox", { ...selection(payer), limit: 16 });
  const older = await notify(payer, "inbox", { ...selection(payer), before: newest.at(-1).id });
  assert.equal(newest.length, 16);
  assert.equal(older.length, 4);
  assert.equal(new Set([...newest, ...older].map(row => row.id)).size, 20);
  assert.equal(await queue(), initial + 1);
});
