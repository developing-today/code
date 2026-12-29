import assert from "node:assert/strict";
import test from "node:test";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { AppCustody } from "../src/payments/app-custody.mjs";
import { appPolicy, boundApp, verifyAppTransaction } from "../src/payments/app-policy.mjs";
import { paymentTokenHash } from "../src/payments/authority.mjs";
import { createCurrencyLibrary } from "../src/payments/currency-library.mjs";
import { commitment, hex, sign, verifyParties } from "../src/payments/signing.mjs";
import { marketFixture } from "./payments/market-fixture.mjs";

const denied = /Currency request denied/;

async function fixture(t, hybrid = false) {
  const f = await marketFixture(t);
  const { buyer, owner, state, catalog, ledger, env, listing } = f;
  const unit = ledger.unit;
  const market = f.shop();
  const { purchase_id } = await f.begin();
  state.status = "Approved";
  assert.equal((await f.host.service.returned(purchase_id, buyer.id)).status, "issued");
  const accept = async (offer, nonce) => {
    const record = { offer: offer.id, actor: buyer.id, nonce, at: Date.now(), fees: env.LEDGER_UNITS[unit].fees };
    return market.orders.open(offer, { record, signature: await sign(buyer.key, "market-accept", record) });
  };
  state.order = await accept(f.proposal, "first");
  const namespace = listing.record.namespace, world = commitment("world", "first"), path = ["game", "shop"];
  const app = commitment("app", "store");
  const registry = new AppBindings(catalog, { operator: owner.id,
    publisher: (root, id) => root === namespace && id === app ? owner.id : null });
  env.APP_BINDINGS = registry;
  const wrappingKey = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false, ["wrapKey", "unwrapKey"]);
  const custody = new AppCustody(catalog, registry, { wrappingKey, authorize: b => b.app === app });
  const binding = await custody.publish({ action: "bind", app, version: 1, at: Date.now(), path,
    namespace, world, publisher: owner.id, previous: null, custody: "hosted" },
  record => sign(owner.key, "app-binding", record));
  const link = async grant => [{ grant, signature: await sign(buyer.key, "grant", grant) }];
  const base = { unit, issuer: buyer.id, parent: null, depth: 0, valid_until: Date.now() + 180_000 };
  const token = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
  const access = await link({ ...base, delegate: env.LEDGER_UNITS[unit].library,
    id: "submit-order", path: ["payments"], kinds: ["submit"] });
  env.PAYMENT_CALLERS[await paymentTokenHash(token)] = { unit, role: "library", account: buyer.id, scopes: ["submit"],
    chain: access, revoked: false, expires: base.valid_until };
  const grant = await link({ ...base, app, world, path, id: "shop", delegate: app, kinds: ["purchase"],
    per_tx: "10", total: "15", ...(hybrid && { conditions: [{ approval: { above: "5" } }] }) });
  const prompts = [];
  const marketplace = market.marketplace(scope => state.wallet === buyer.id && scope.app === app &&
    scope.world === world && scope.key === binding.key && scope.account === buyer.id &&
    scope.unit === unit && scope.listing_id === listing.id ? state.order.id : null);
  const host = { env, policy: () => env.LEDGER_UNITS[unit], user: () => state.wallet,
    app: () => boundApp(registry, app), signApp: custody.signApp, capability: () => grant,
    token: () => token, marketplace,
    confirm(account, intent, context) {
      assert.equal(account, buyer.id);
      prompts.push({ intent, context });
      return sign(buyer.key, "intent", intent);
    } };
  const { app: api } = createCurrencyLibrary(host);
  const quote = () => api.quote({ unit, listing_id: listing.id });
  const buy = (mode, idempotency_key = "pay") => api.purchase({ mode, idempotency_key, unit,
    quote_id: state.order.id, valid_until: state.order.valid_until - 100 });
  return { ...f, market, unit, buy, quote, accept, host, grant, prompts, registry, binding, custody,
    actor: f.actors.get(unit), order: state.order };
}

for (const approval of ["direct", "delegated", "hybrid"]) {
  test("#32554 " + approval + " app purchase settles the signed order, fees and entitlement once", async t => {
    const { order, ledger, buyer, owner, binding, custody, market, host, actor, prompts,
      registry, authority, quote, buy, listing, unit, object, gear } = await fixture(t, approval === "hybrid");
    const mode = approval === "direct" ? "direct" : "delegated";
    assert.deepEqual(await quote(), { unit, quote_id: order.id, order_id: order.id, listing_id: listing.id,
      seller: owner.id, amount: "10", fee: "2", valid_until: order.valid_until });
    assert.equal((await ledger.account(buyer.id)).available, "30");
    assert.deepEqual(await buy(mode), { order_id: order.id });
    assert.equal(prompts.length, approval === "delegated" ? 0 : 1);
    const completed = market.orders.head(order.id);
    assert.equal(completed.state, "completed");
    const tx = await ledger.transaction(completed.settlement);
    assert.deepEqual(tx.outputs.map(x => [x.account, x.amount]), [[buyer.id, "-10"], [owner.id, "8"], ["fees", "2"]]);
    const proposal = actor.load("proposal:" + tx.tx_id);
    assert.ok(await verifyAppTransaction(registry, { tx, proposal }, authority.id));
    assert.equal(tx.ops[0].actor.mode, mode);
    const policy = appPolicy(host.env, unit, { proposal }).policy;
    await assert.rejects(verifyParties({ ...proposal, proposals: [] }, policy, tx.at));
    await assert.rejects(verifyParties({ ...proposal, signatures: [] }, policy, tx.at));
    if (approval === "hybrid") await assert.rejects(verifyParties(
      { ...proposal, signatures: proposal.signatures.filter(x => x.signer !== buyer.id) }, policy, tx.at));
    const domains = custody.log(binding.app).map(x => x.domain);
    assert.deepEqual(domains, mode === "direct" ? ["currency-call", "proposal"] : ["currency-call", "proposal", "intent"]);
    const receipt = await ledger.verify(tx.tx_id);
    const { record } = JSON.parse(new TextDecoder().decode((await object(receipt.recording)).bytes));
    assert.deepEqual(record.legs[0].actor, tx.ops[0].actor);
    assert.equal(record.legs[0].proposal.key, binding.key);
    const [id] = market.grants.ids(order.id);
    assert.ok(await market.grants.authorize(id, { buyer: buyer.id, object: gear.id, operation: "use" }));
    assert.equal(await market.grants.authorize(id, { buyer: buyer.id, object: gear.id, operation: "transfer" }), false);
    await assert.rejects(buy(mode, "again"), denied);
    assert.equal((await ledger.account(buyer.id)).available, "20");
  });
}

test("#32554 purchase caps accumulate across accepted orders and cannot silently use a direct signature", async t => {
  const { state, ledger, buyer, buy, accept, propose, prompts, market } = await fixture(t);
  await buy("delegated");
  state.order = await accept(await propose("second", "10"), "second");
  await assert.rejects(buy("delegated", "over"), denied);
  assert.equal(prompts.length, 0);
  assert.equal((await ledger.account(buyer.id)).available, "20");
  assert.equal(market.orders.head(state.order.id).state, "open");
  assert.deepEqual(market.grants.ids(state.order.id), []);
});

test("#32554 loss of wallet at commit leaves the order, balance and purchase grant untouched", async t => {
  const { state, actor, buyer, order, market, grant, ledger, buy } = await fixture(t);
  const schedule = actor.schedule.bind(actor);
  actor.schedule = async at => {
    actor.schedule = schedule;
    state.wallet = null;
    await schedule(at);
  };
  await assert.rejects(buy("delegated"), denied);
  assert.equal(actor.load("spent:" + commitment("grant", grant[0].grant)), null);
  assert.equal(market.posted(order), null);
  assert.equal((await ledger.account(buyer.id)).available, "30");
  state.wallet = buyer.id;
  assert.deepEqual(await buy("delegated", "retry"), { order_id: order.id });
});

test("#32554 a lost delivery reply recovers the same library payment without an extra debit", async t => {
  const { state, market, buyer, ledger, order, buy, shop } = await fixture(t);
  state.interruptMarket = "fund";
  await assert.rejects(buy("direct"), denied);
  const tx = market.posted(order);
  const next = shop();
  const completed = await next.recover(order.id, tx, () => true);
  assert.equal(completed.settlement, tx);
  assert.equal(next.grants.ids(order.id).length, 1);
  assert.equal((await ledger.account(buyer.id)).available, "20");
});

test("#32554 a signed proposal outside the selected order session cannot post a purchase", async t => {
  const { order, host, unit, ledger, buyer, buy, market } = await fixture(t);
  let captured;
  host.marketplace = { ...host.marketplace, purchase(proof) {
    captured = proof;
    return { order_id: order.id };
  } };
  await assert.rejects(buy("delegated"), denied);
  const policy = appPolicy(host.env, unit, { proposal: captured }).policy;
  await verifyParties(captured, policy, Date.now());
  const result = await ledger.submit(captured);
  assert.equal(result.status, "failed");
  assert.equal(result.reason, "market-order-unavailable");
  assert.equal(market.posted(order), null);
  assert.equal((await ledger.account(buyer.id)).available, "30");
});

test("#32554 a signed cancellation while the payer reviews an order prevents payment and delivery", async t => {
  const { order, host, cancelOrder, market, ledger, buyer, buy } = await fixture(t);
  const confirm = host.confirm;
  host.confirm = async (...args) => {
    const signature = await confirm(...args);
    await cancelOrder(market.orders, order);
    return signature;
  };
  await assert.rejects(buy("direct"), denied);
  assert.equal(market.orders.head(order.id).state, "cancelled");
  assert.equal((await ledger.account(buyer.id)).available, "30");
  assert.deepEqual(market.grants.ids(order.id), []);
});
