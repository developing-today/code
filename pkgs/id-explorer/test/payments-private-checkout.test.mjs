import assert from "node:assert/strict";
import test from "node:test";
import { commitment, sign } from "../src/payments/signing.mjs";
import { checkoutFixture, endpoint, origin } from "./payments/checkout-fixture.mjs";

async function wallet(t) {
  const f = await checkoutFixture(t);
  const { buyer, offer, cookie } = f;
  let host = await f.open();
  const post = (action, input, headers = {}, url = endpoint) => host.fetch(new Request(url, {
    method: "POST", headers: { origin, cookie, "content-type": "application/json", ...headers },
    body: JSON.stringify({ action, input }),
  }));
  async function call(action, input, status = 200, ...options) {
    const response = await post(action, input, ...options);
    assert.equal(response.status, status);
    assert.equal(response.headers.get("cache-control"), "private, no-store");
    const result = await response.json();
    if (status !== 200) assert.deepEqual(result, { error: "purchase-unavailable" });
    return result;
  }
  const record = await call("quote", { ...offer, buyer: buyer.id, method: "steam" });
  const signed = { record, signature: await sign(buyer.key, "purchase-intent", record) };
  return { ...f, signed, call, restart: async () => { host = await f.open(); } };
}

test("private checkout binds direct sessions to the registered wallet and restores signed terms", async t => {
  const { signed, call, restart, owner, state, ledger, buyer, currency, due, steam } = await wallet(t);
  assert.ok(due());
  const id = commitment("purchase-intent", signed.record);
  await call("start", signed, 403, { cookie: "" });
  await call("start", signed, 403, { origin: "https://elsewhere.test" });
  await call("start", signed, 403, {}, endpoint + "?confirmed=true");
  await call("start", { ...signed, payment: "unsupported" }, 403);
  await call("start", { ...signed, signature: await sign(owner.key, "purchase-intent", signed.record) }, 403);
  await call("start", { ...signed, signature: "0".repeat(8200) }, 403);
  await call("reconcile", id, 403);
  assert.equal(state.orderid, undefined);
  assert.equal(await call("status", id), null);
  const { url } = await call("start", signed);
  assert.equal(steam.validatesURL(url, id), true);
  assert.equal(await call("destination", id), url);
  state.wallet = owner.id;
  await call("start", signed, 403);
  await call("returned", id, 403);
  await call("destination", id, 403);
  await call("review", id, 403);
  assert.equal(await call("status", id), null);
  state.wallet = buyer.id;
  await restart();
  assert.deepEqual(await call("review", id), signed.record);
  assert.deepEqual(await call("status", id), { purchase_id: id, status: "pending" });
  state.status = "Approved";
  await call("returned", { purchase_id: id, confirmed: true }, 403);
  assert.equal(state.captures, 0);
  const receipt = await call("returned", id);
  assert.equal(receipt.status, "issued");
  assert.equal(state.captures, 1);
  assert.deepEqual(await call("returned", id), receipt);
  await call("destination", id, 403);
  assert.equal((await ledger.account(buyer.id)).available, "30");
  assert.equal((await currency.account(buyer.id)).available, "0");
});

test("private checkout rechecks the live account and wallet after the provider query before capture", async t => {
  const { signed, call, state, ledger, buyer, owner, catalog, accounts, publisher, session } = await wallet(t);
  const { purchase_id } = await call("start", signed);
  state.status = "Approved";
  const peer = "u-" + "2".repeat(64);
  assert.equal(accounts.links.join(publisher, peer), true);
  assert.equal(accounts.links.choose(session, publisher, peer), true);
  await call("status", purchase_id, 403);
  assert.equal(accounts.links.choose(session, publisher, publisher), true);
  state.onQuery = () => { state.wallet = owner.id; };
  await call("returned", purchase_id, 403);
  assert.equal(state.captures, 0);
  state.wallet = buyer.id;
  state.onQuery = () => catalog.sql.exec("DELETE FROM web_sessions WHERE hash=?", session);
  await call("returned", purchase_id, 403);
  await call("status", purchase_id, 403);
  assert.equal(state.captures, 0);
  assert.equal((await ledger.account(buyer.id)).available, "0");
});

test("registered wallet balances stay separate through purchase, freeze and reversal", async t => {
  const { call, signed, buyer, owner, policy, registry, state, restart, grants } = await wallet(t);
  const read = () => call("balances", buyer.id);
  const expected = (available, status = "active") => [
    { unit: policy.currency, label: policy.currencyLabel, available: "0", held: "0", status: "active" },
    { unit: policy.provisional, label: policy.label, available, held: "0", status },
  ];
  await call("balances", owner.id, 403);
  await call("balances", { buyer: buyer.id, unit: policy.currency }, 403);
  assert.deepEqual(await read(), expected("0"));
  const { purchase_id } = await call("start", signed);
  state.status = "Approved";
  assert.deepEqual(await read(), expected("0"));
  assert.equal(state.captures, 0);
  await call("returned", purchase_id);
  await restart();
  assert.deepEqual(await read(), expected("30"));
  const control = async action => {
    const record = { namespace: policy.namespace, unit: policy.provisional, action,
      previous: registry.head(policy.provisional).head, rationale: "review", at: Date.now() };
    await registry.control({ record, signature: await sign(owner.key, "currency-control", record) });
  };
  await control("freeze");
  assert.deepEqual(await read(), expected("30", "frozen"));
  await control("lift");
  state.status = "Refunded";
  assert.equal((await call("returned", purchase_id)).status, "reversed");
  assert.deepEqual(await read(), expected("0"));
  grants.get(policy.currency).revoked = true;
  await call("balances", buyer.id, 403);
});

test("wallet drops both results if either read loses its grant before delivery", async t => {
  const { call, buyer, policy, env, grants } = await wallet(t);
  const get = env.LEDGER.get;
  let reads = 0;
  env.LEDGER.get = unit => ({ async fetch(url, init) {
    const response = await get(unit).fetch(url, init);
    if (JSON.parse(init.body).op === "account" && ++reads === 2) grants.get(policy.currency).revoked = true;
    return response;
  } });
  await call("balances", buyer.id, 403);
  assert.equal(reads, 2);
});
