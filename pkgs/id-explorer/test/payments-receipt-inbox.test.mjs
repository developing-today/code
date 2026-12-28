import assert from "node:assert/strict";
import test from "node:test";
import { contestPhase, phaseMessage, reviewPhase } from "../src/payments/phase-verify.mjs";
import { receiptFixture } from "./payments/receipt-fixture.mjs";

test("#32538 private queue binds the active ID, current scope and published operator proof", async t => {
  const { call, state, currency, seller, account, unit, first, second, issue, load, wallet } = await receiptFixture(t);
  const page = { account, unit, after: 0 };
  const denied = async (action, input, headers) => {
    const response = await call(action, input, headers);
    assert.equal(response.status, 403);
    assert.equal(response.headers.get("cache-control"), "private, no-store");
    assert.deepEqual(await response.json(), { error: "receipt-unavailable" });
  };
  for (const headers of [{ cookie: "" }, { origin: "https://other.test" }, { "content-type": "text/plain" }])
    await denied("queue", page, headers);
  for (const input of [{ account: seller.id }, { unit: "other" }, { after: -1 }, { limit: 90 }, { tx_id: first }])
    await denied("queue", { ...page, ...input });
  state.blocked.add(issue);
  const inbox = await (await call("queue", page)).json();
  assert.deepEqual(inbox.items.map(row => row.tx_id), [first, second]);
  const { digest } = inbox.items[0];
  const target = { ...page, tx_id: first, digest };
  const inspect = async () => (await call("verify", target)).json();
  assert.equal((await inspect()).verified, false);
  await currency.checkpoint();
  const result = await inspect();
  assert.ok(result.verified);
  assert.equal(result.countersignatures, "unsigned");
  assert.equal(result.elements.checkpoint, "verified");
  assert.equal(result.recording, (await currency.verify(first)).recording);
  assert.doesNotMatch(JSON.stringify([result, inbox]), /amount":|signature"|outputs":\[|counterparties|valid_until|proposal|intent|world_owners/);
  await denied("verify", { ...target, tx_id: second });
  await denied("verify", { ...target, after: 30 });
  state.corrupt = true;
  assert.equal((await inspect()).elements.checkpoint, "broken");
  state.corrupt = false;
  state.check = () => state.blocked.add(first);
  await denied("verify", target);
  state.blocked.clear();
  state.check = () => { state.wallet = seller.id; };
  await denied("verify", target);
  await denied("queue", page);
  const review = await reviewPhase({ unit, tx_id: first, account, authority: wallet.authority, ...await load(first) });
  assert.equal(review.action, "after");
  assert.throws(() => contestPhase({ ...review }));
  const disputed = contestPhase(review);
  assert.equal(disputed.action, "contest");
  assert.equal(disputed.digest, review.digest);
  assert.throws(() => contestPhase(disputed));
  assert.throws(() => phaseMessage(disputed, { idempotency_key: "missing-reason", valid_until: Date.now() + 60_000 }));
});

test("#32538 only signed, authorized escalations survive paging and never consume a receipt", async t => {
  const { call, state, currency, account, unit, first, proof, issue, pay } = await receiptFixture(t);
  for (let i = 0; i < 15; i++) await pay("page-" + i);
  const page = { account, unit, after: 0 };
  const read = async (after = 0) => (await call("queue", { ...page, after })).json();
  const { items, next } = await read();
  assert.equal(items.length, 16);
  assert.equal((await read(next)).items.length, 2);
  assert.equal(items[0].tx_id, issue);
  const { digest } = items.find(row => row.tx_id === first);
  const record = { account, unit, tx_id: first, digest, idempotency_key: "inbox",
    target: "both", valid_until: Date.now() + 60_000 };
  const input = { ...page, tx_id: first, digest, proof: await proof(record) };
  const post = changes => call("escalate", { ...input, ...changes });
  for (const opt of [{ after: next }, { proof: await proof({ ...record, digest: issue }) },
    { proof: { ...input.proof, signature: "0".repeat(128) } }]) assert.equal((await post(opt)).status, 403);
  state.choices = ["world"];
  assert.equal((await post({})).status, 403);
  state.choices = ["both"];
  const response = await post({});
  assert.equal(response.status, 200);
  const result = await response.json();
  assert.deepEqual(Object.keys(result).sort(), ["event", "target"]);
  assert.equal((await post({})).status, 403);
  const retained = (await read()).items.find(row => row.tx_id === first);
  assert.deepEqual(retained.sent, ["both"]);
  assert.deepEqual(retained.choices, []);
  assert.equal(retained.state, "absent");
  assert.equal((await currency.queue(account)).items.length, 18);
});
