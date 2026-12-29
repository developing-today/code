import assert from "node:assert/strict";
import test from "node:test";
import { setupPhaseClient } from "../src/payments/phase-client.mjs";
import { commitment, sign } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const direct = party => ({ mode: "direct", signer: party.id, principal: party.id });

test("#32569 standard client signs immediate world results, supports user opt-in and retries only the receipt", async t => {
  const { buyer, owner, authority, currency, actors, journal } = await purchaseFixture(t);
  const world = await signer();
  const { unit } = currency, actor = actors.get(unit);
  const minted = await currency.submit(await proposal(unit, "fund", [{ kind: "issuance", from: "issuance",
    to: buyer.id, amount: "12", actor: direct(owner) }], [owner]));
  assert.equal(minted.status, "settled");
  let unavailable = false;
  const client = await setupPhaseClient(journal, {
    unit, authority: authority.id, user: buyer.id, active: () => true, ledger: () => currency,
    history: () => ({ policy: actor.policy }),
    sign: (key, domain, record) => {
      assert.equal(key, buyer.id);
      if (unavailable && domain === "after") throw Error("signer offline");
      return sign(buyer.key, domain, record);
    },
    world: { id: commitment("world", "studio"), account: world.id, backends: [
      { online: () => true, sign: (domain, record) => sign(world.key, domain, record) },
    ] },
  });
  const request = nonce => proposal(unit, nonce, [{ kind: "transfer", from: buyer.id, to: world.id,
    actor: direct(buyer), amount: "4", fee: "0" }], [buyer, world]);
  const first = await client.submit(await request("first"));
  assert.equal(first.retry, false);
  assert.deepEqual(first.receipts.map(row => row.event?.record.detail.record.account ?? null), [null, world.id]);
  await client.signer.save(await client.signer.settings(), { personal: true, world: false });
  const next = await request("second");
  unavailable = true;
  const second = await client.submit(next);
  assert.equal(second.tx.status, "settled");
  assert.equal(second.retry, true);
  assert.equal((await currency.account(buyer.id)).available, "4");
  unavailable = false;
  const retry = await client.settled(second.tx.tx_id, next);
  assert.deepEqual(retry.map(row => row.event?.record.detail.record.account ?? null), [buyer.id, null]);
  assert.equal((await currency.account(buyer.id)).available, "4");
  assert.equal((await currency.account(world.id)).available, "8");
  assert.equal((await currency.queue(buyer.id)).items.some(row => row.tx_id === second.tx.tx_id), false);
});
