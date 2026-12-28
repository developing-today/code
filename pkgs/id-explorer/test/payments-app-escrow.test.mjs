import assert from "node:assert/strict";
import test from "node:test";
import { graphRecord } from "../src/namespace-registry.mjs";
import { AppBindings } from "../src/payments/app-bindings.mjs";
import { AppCustody } from "../src/payments/app-custody.mjs";
import { appEscrow } from "../src/payments/app-escrow.mjs";
import { boundApp } from "../src/payments/app-policy.mjs";
import { paymentTokenHash } from "../src/payments/authority.mjs";
import { createCurrencyLibrary } from "../src/payments/currency-library.mjs";
import { EscrowDelivery } from "../src/payments/escrow-delivery.mjs";
import { escrowTermsObject } from "../src/payments/escrow-terms.mjs";
import { marketEscrow } from "../src/payments/market-escrow.mjs";
import { marketHost } from "../src/payments/market-host.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { commitment, hex, sign } from "../src/payments/signing.mjs";
import { proposal, signer } from "./payments/conformance.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";

const denied = /Currency request denied/;
const signed = async (actor, domain, record) => ({ record, signature: await sign(actor.key, domain, record) });
const month = 30 * 86_400_000;

async function fixture(t, { external = false, split = false } = {}) {
  const at = Date.now();
  const clock = { now: at };
  t.mock.method(Date, "now", () => clock.now);
  const f = await purchaseFixture(t);
  const { currency, owner, buyer, catalog, env, actors, object, resolve, names, registry } = f;
  const seller = await signer(), unit = currency.unit, amount = "20";
  const fees = { bps: 1000, flat: "1" };
  const library = (await signer()).id;
  env.LEDGER_UNITS[unit] = { ...env.LEDGER_UNITS[unit], fees, library };
  const grant = { unit, issuer: buyer.id, delegate: library, parent: null, depth: 0,
    path: ["payments"], id: "escrow-submit", kinds: ["submit"], valid_until: at + 180_000 };
  const caller = { unit, account: buyer.id, role: "library", scopes: ["submit"], revoked: false,
    expires: grant.valid_until, chain: [{ grant, signature: await sign(buyer.key, "grant", grant) }] };
  const token = "idp_" + hex(crypto.getRandomValues(new Uint8Array(32)));
  env.PAYMENT_CALLERS = { [await paymentTokenHash(token)]: caller };
  const issue = { kind: "issuance", from: "issuance", to: buyer.id, amount: "30",
    actor: { mode: "direct", principal: owner.id, signer: owner.id } };
  assert.equal((await currency.submit(await proposal(unit, "fixture", [issue], [owner]))).status, "settled");
  const { genesis, proof } = await names.primary("u-" + seller.id);
  await names.primary("u-" + buyer.id);
  const app = commitment("app", "shop"), world = commitment("world", "shop");
  const bindings = new AppBindings(catalog, { operator: owner.id,
    publisher: (root, id) => root === genesis.id && id === app ? seller.id : null });
  env.APP_BINDINGS = bindings;
  const wrappingKey = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false, ["wrapKey", "unwrapKey"]);
  const custody = new AppCustody(catalog, bindings, { wrappingKey, authorize: b => b.app === app });
  const binding = await custody.publish({ action: "bind", app, version: 1, at, path: ["shop"],
    namespace: genesis.id, world, publisher: seller.id, previous: null, custody: "hosted" },
  record => sign(seller.key, "app-binding", record));

  const record = { buyer: buyer.id, seller: seller.id, unit, amount, deliver_by: at + 600_000,
    confirmation_ms: month, expires: at + 2 * month, on_expiry: "refund",
    milestones: split ? [{ name: "first", amount: "5" }, { name: "last", amount: "15" }] :
      [{ name: "first", amount }] };
  const authorization = { record, sellerSignature: await sign(seller.key, "escrow-terms", record),
    buyerSignature: await sign(buyer.key, "escrow-terms", record) };
  const terms = escrowTermsObject(authorization), item = graphRecord({ schema: "test.item/v1" });
  const readable = id => ({ ...[terms, item].find(x => x.id === id), classification: "public" });
  const listings = new MarketListings(catalog, { authority: names, registry, ceiling: () => "public", readable });
  const fields = { namespace: genesis.id, seller: seller.id, unit, amount, at, valid_until: at + 300_000 };
  const listing = await listings.publish(await signed(seller, "market-listing", { ...fields, era: proof.id,
    title: "Map", objects: external ? [] : [item.id], good: external ? "paper-map" : null, terms: terms.id,
    fulfilment: external ? "off-graph" : "digital-on-delivery", purpose: "gear", classification: "public", nonce: "map" }));
  const offer = await listings.offer(await signed(seller, "market-offer", {
    ...fields, listing: listing.id, actor: seller.id, buyer: buyer.id, nonce: "offer" }));
  const state = { actor: buyer, prompts: [], active: true };
  const options = { env, actor: name => actors.get(name), operator: owner.id, sign(domain, body) {
    state.duringSign?.(domain, body);
    return sign(owner.key, domain, body);
  } };
  const restart = () => {
    const market = marketHost(catalog, { ...options, active: order => listings.active(order),
      eligible: grant => grant.object === item.id });
    env.MARKET_ORDERS = market.orders;
    const delivery = new EscrowDelivery(catalog, { orders: market.orders, authority: owner.id,
      sign: options.sign, readable, ceiling: () => "public", evidence: () => escrow.evidence });
    const escrow = marketEscrow(catalog, { ...options, market, object, resolve,
      confirmationMs: () => month, verify: delivery.verify });
    env.MARKET_ESCROW = escrow;
    return { market, escrow, delivery };
  };
  const { market, escrow, delivery } = restart();
  const { id } = await market.orders.open(offer, await signed(buyer, "market-accept", {
    offer: offer.id, actor: buyer.id, nonce: "accept", at, fees }));
  const agreement = await escrow.attach(id, authorization);
  const adapter = appEscrow({ env, market, escrow, agreement, milestone: "first",
    current: scope => state.active && scope.account === state.actor.id && scope.order_id === id &&
      scope.app === app && scope.key === binding.key && scope.world === world && scope.unit === unit,
    async approve(account, domain, body, review) {
      assert.equal(account, state.actor.id);
      assert.equal(review.order.id, id);
      const signature = await sign((state.wrongSigner ? owner : state.actor).key, domain, body);
      state.prompts.push({ account, domain, body, signature, request: review.request });
      state.afterApproval?.();
      return signature;
    } });
  const host = { env, escrow: adapter, user: () => state.actor.id, app: () => boundApp(bindings, app),
    policy: name => env.LEDGER_UNITS[name], signApp: custody.signApp, token: () => token };
  const { app: api } = createCurrencyLibrary(host);
  const call = (action, extra = {}) => api.escrow[action]({
    unit, order_id: id, idempotency_key: action, valid_until: at + 120_000, ...extra });
  async function deliver() {
    const order = market.orders.head(id);
    const transfer = { agreement: agreement.id, order: id, terms: terms.id, funding: order.funding,
      buyer: buyer.id, seller: seller.id, milestone: "first", objects: order.objects, external: null,
      nonce: "transfer", at };
    const receipt = await delivery.record(agreement, await signed(seller, "escrow-transfer", transfer));
    return escrow.evidence.commit(await signed(seller, "escrow-evidence", {
      agreement: agreement.id, order: id, actor: seller.id, action: "deliver", proof: receipt,
      milestone: "first", previous: null, nonce: "delivered", at }));
  }
  return { ...f, caller, clock, call, deliver, market, escrow, adapter, authorization, host, state, seller, id, restart };
}

test("#32554 buyer separately approves the hold and the exact delivery, only a request ID reaches the app", async t => {
  const { buyer, seller, state, id, call, deliver, market, currency, escrow } = await fixture(t);
  const opened = await call("open");
  assert.deepEqual(opened, { request_id: commitment("currency-call", state.prompts[0].request) });
  assert.equal((await currency.account("escrow")).held, "20");
  assert.equal((await currency.account(buyer.id)).available, "10");
  assert.deepEqual(market.grants.ids(id), []);
  await assert.rejects(call("release"), denied);
  await assert.rejects(call("refund"), denied);
  const delivery = await deliver();
  state.actor = seller;
  await assert.rejects(call("release"), denied);
  state.actor = buyer;
  const released = await call("release");
  assert.deepEqual(released, { request_id: commitment("currency-call", state.prompts[1].request) });
  assert.deepEqual(state.prompts.map(x => x.domain), ["intent", "escrow-evidence"]);
  assert.equal(state.prompts[1].body.proof, delivery.id);
  assert.equal(market.orders.head(id).state, "completed");
  assert.equal((await currency.account(seller.id)).available, "17");
  assert.equal((await currency.account("fees")).available, "3");
  assert.equal(market.grants.ids(id).length, 1);
  await assert.rejects(call("release"), denied);
  assert.equal(escrow.evidence.snapshot(id).confirmation.length, 1);
});

test("#32554 only the seller can waive an off-graph payment and refund the original buyer", async t => {
  const { buyer, seller, state, call, id, market, currency } = await fixture(t, { external: true });
  state.actor = seller;
  await assert.rejects(call("open"), denied);
  state.actor = buyer;
  await call("open");
  await assert.rejects(call("refund"), denied);
  state.actor = seller;
  const receipt = await call("refund");
  assert.deepEqual(receipt, { request_id: commitment("currency-call", state.prompts[1].request) });
  assert.equal(state.prompts[1].body.actor, seller.id);
  assert.equal(state.prompts[1].body.action, "refund");
  assert.equal(market.orders.head(id).state, "refunded");
  assert.equal((await currency.account(buyer.id)).available, "30");
  assert.equal((await currency.account("escrow")).held, "0");
  assert.deepEqual(market.grants.ids(id), []);
});

test("#32554 app signature, exact selected order, live wallet and direct party approval are independent", async t => {
  const { call, buyer, currency, state, adapter, host } = await fixture(t);
  await assert.rejects(call("open", { order_id: commitment("order", "other") }), denied);
  await assert.rejects(call("open", { unit: "credits-p" }), denied);
  host.escrow = { open: (signed, submit) => adapter.open({ ...signed, signature: "0".repeat(128) }, submit) };
  await assert.rejects(call("open"), denied);
  host.escrow = adapter;
  assert.equal(state.prompts.length, 0);
  state.wrongSigner = true;
  await assert.rejects(call("open"), denied);
  state.wrongSigner = false;
  state.afterApproval = () => { state.active = false; };
  await assert.rejects(call("open"), denied);
  const { body: intent, signature } = state.prompts.at(-1);
  const result = await currency.submit({ intent, signatures: [{ signer: buyer.id, signature }] });
  assert.equal(result.status, "failed");
  assert.equal((await currency.account(buyer.id)).available, "30");
});

test("#32554 loss of the session during scheduling or attestation prevents the corresponding commit", async t => {
  const { call, actors, currency, state, seller, escrow, id } = await fixture(t);
  const actor = actors.get(currency.unit), schedule = actor.schedule.bind(actor);
  actor.schedule = async at => {
    actor.schedule = schedule;
    state.active = false;
    await schedule(at);
  };
  await assert.rejects(call("open"), denied);
  assert.equal((await currency.account("escrow")).held, "0");
  state.active = true;
  await call("open", { idempotency_key: "retry" });
  state.actor = seller;
  state.duringSign = domain => { if (domain === "escrow-attestation") state.active = false; };
  await assert.rejects(call("refund"), denied);
  assert.deepEqual(escrow.evidence.snapshot(id).refund, []);
  const { body: record, signature } = state.prompts.at(-1);
  await assert.rejects(escrow.evidence.commit({ record, signature }));
  assert.equal((await currency.account("escrow")).held, "20");
});

test("#32554 normal order recovery resumes a committed hold after interruption without a second signature", async t => {
  const { call, id, state, restart, authorization, currency, buyer } = await fixture(t);
  state.duringSign = (domain, row) => {
    if (domain === "market-order" && row.action === "fund") throw Error("interrupted");
  };
  await assert.rejects(call("open"), denied);
  state.duringSign = null;
  const { escrow } = restart();
  await escrow.attach(id, authorization);
  assert.equal((await escrow.settle(id)).order.state, "funded");
  assert.equal((await currency.account(buyer.id)).available, "10");
  assert.equal(state.prompts.length, 1);
});

test("#32554 split terms release only the delivered milestone under the original agreement", async t => {
  const { call, id, deliver, escrow, state } = await fixture(t, { split: true });
  await call("open");
  await deliver();
  await assert.rejects(call("release"), denied);
  assert.equal(state.prompts.length, 1);
  assert.equal((await escrow.settle(id)).proof.remaining, "15");
});

test("#32554 authorization crossing the confirmation deadline leaves settlement to the signed timeout", async t => {
  const { call, id, deliver, escrow, clock, state } = await fixture(t);
  await call("open");
  await deliver();
  state.afterApproval = () => { clock.now += month; };
  await assert.rejects(call("release", { valid_until: clock.now + month + 1 }), denied);
  assert.deepEqual(escrow.evidence.snapshot(id).confirmation, []);
  const { proof } = await escrow.settle(id);
  assert.equal(proof.entries.at(-1).reason, "timeout");
});

test("#32554 a wallet signature cannot replace the library's live authenticated submit chain", async t => {
  const { call, buyer, state, currency, caller, id, market } = await fixture(t);
  state.afterApproval = () => { caller.revoked = true; };
  await assert.rejects(call("open"), denied);
  caller.revoked = false;
  state.afterApproval = () => { caller.chain[0].signature = "0".repeat(128); };
  await assert.rejects(call("open", { idempotency_key: "retry" }), denied);
  assert.equal(state.prompts.length, 2);
  assert.equal(market.orders.head(id).state, "open");
  assert.equal((await currency.account(buyer.id)).available, "30");
  assert.equal((await currency.account("escrow")).held, "0");
});
