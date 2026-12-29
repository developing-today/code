import assert from "node:assert/strict";
import test from "node:test";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { transactionFixture } from "./transaction-fixture.mjs";

test("#32561 only the active wallet owner can append a signed account preference", async t => {
  const { payer, seller, failed, sync, notify, restart, read, selection, change, send } = await transactionFixture(t);
  const scope = await send(payer, "principal");
  const denied = { refused: true };
  const query = (wallet = payer.id) => notify(payer, "transaction-preference", { wallet });
  const update = signed => notify(payer, "set-transaction-preference", { signed });
  const sign = (data, overrides = {}, user = payer) => signControl(user.key, {
    schema: "id.namespace.control/v1", actor: payer.actor, ...scope, operation: "set-transaction-notifications",
    nonce: crypto.randomUUID(), at: Date.now(), ...overrides, data });
  const choice = { wallet: payer.id, mode: "failures", enabled: true, revision: 1, previous: null };
  await sync(payer);
  const all = await read(payer);
  assert.equal(all.length, 4);
  assert.deepEqual(await query(), { id: null, revision: 0 });
  assert.deepEqual(await query(seller.id), denied);
  const signed = await sign(choice);
  for (const input of [await sign(choice, {}, seller), await sign(choice, { era: failed }),
    await sign(choice, { namespace: failed }), await sign(choice, { operation: "change-wallet" }),
    await sign({ ...choice, enabled: "true" }), await sign({ ...choice, mode: "unknown" }),
    await sign({ ...choice, wallet: seller.id }), await sign({ ...choice, additional: true }),
    { event: signed.event, signature: "0".repeat(128) }]) assert.deepEqual(await update(input), denied);
  await change({ changed: true });
  assert.deepEqual(await update(signed), denied);
  await change({ changed: false });
  const saved = await update(signed);
  assert.ok(saved.id);
  assert.deepEqual(await update(signed), saved);
  assert.deepEqual(await query(), saved);
  assert.deepEqual((await read(payer)).map(row => row.tx_id), [failed]);
  const hidden = all.find(row => row.tx_id !== failed);
  assert.deepEqual(await notify(payer, "resolve", { ...selection(payer), id: hidden.id }), denied);
  await restart();
  assert.deepEqual(await query(), saved);
  const next = { ...choice, enabled: false, revision: 2, previous: saved.id };
  assert.deepEqual(await update(await sign(next, { nonce: signed.event.nonce })), denied);
  assert.deepEqual(await update(await sign({ ...next, previous: failed })), denied);
  const competing = await Promise.all([update(await sign(next)), update(await sign(next))]);
  assert.equal(competing.filter(row => row.refused).length, 1);
  assert.equal((await query()).enabled, false);
  assert.deepEqual(await update(signed), denied);
  assert.deepEqual(await read(payer), []);
  await sync(seller);
  assert.equal((await read(seller)).length, 2);
});
