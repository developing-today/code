import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { MarketEntitlements, verifyMarketEntitlement } from "../src/payments/market-entitlements.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { MarketOrders } from "../src/payments/market-orders.mjs";
import { verifyProvisionalPolicy } from "../src/payments/provisional-policy.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const id = x => commitment("market-grant-test", x);
const signed = async (who, domain, record) => ({ record, signature: await sign(who.key, domain, record) });

async function setup(t, { provisional = false, fulfilment = "instant-digital", zeroFees = false } = {}) {
  const fees = zeroFees ? { bps: 0, flat: "0" } : { bps: 250, flat: "3" };
  const db = catalogDb();
  t.after(() => db.close());
  const [operator, seller, buyer, authority] = await Promise.all(Array.from({ length: 4 }, signer));
  const names = new NamespaceAuthority(db);
  const { genesis, proof } = await names.primary("u-" + seller.id);
  const namespace = (await names.primary("u-" + operator.id)).genesis.id;
  const at = Date.now(), now = () => at, valid_until = at + 100_000;
  const platform = "credits", unit = provisional ? "pending" : platform;
  const registry = new CurrencyRegistry(db, { namespace, operator: operator.id, platform, treasury: () => null, now });
  const pin = { namespace, owner: operator.id, currency: platform, provisional: "pending" };
  const policy = await verifyProvisionalPolicy(await signed(operator, "provisional-policy", {
    ...pin, label: "Pending credit", currencyLabel: "Credits", windows: { steam: 86_400_000 },
    transferable: false, trusted: [{ recipient: seller.id, purposes: ["gear"] }],
  }), pin);
  for (const name of new Set([platform, unit])) {
    const main = name === platform;
    const record = { namespace, unit: name, issuer: operator.id, world: null, at,
      label: main ? policy.currencyLabel : policy.label, kind: main ? "platform" : "provisional",
      transferable: main, platform_functions: main, revocation: "operator", rate_type: "fixed",
      accepts: main ? [platform] : [], provisional_policy: main ? null : policy.id };
    await registry.register({ ...await signed(operator, "currency-registration", record), issuerSignature: null });
  }
  const currency = registry.resolve(unit);
  const terms = graphRecord({ schema: "test.terms/v1", grant: "use" });
  const items = ["hat", "boots"].map(title => graphRecord({ schema: "test.gear/v1", title }));
  const objects = items.map(item => item.id);
  const market = new MarketListings(db, { authority: names, registry, now, ceiling: () => "public",
    provisional: () => policy, commerce: () => true,
    readable: key => ({ ...[terms, ...items].find(row => row.id === key), classification: "public" }) });
  const offerFields = { namespace: genesis.id, seller: seller.id, unit, amount: "100", at, valid_until };
  const listing = await market.publish(await signed(seller, "market-listing", {
    ...offerFields, era: proof.id, title: "Gear", objects, good: null, terms: terms.id, fulfilment, purpose: "gear",
    classification: "public", nonce: "listing",
  }));
  const offer = await market.offer(await signed(seller, "market-offer", {
    ...offerFields, listing: listing.id, buyer: buyer.id, actor: seller.id, nonce: "offer",
  }));
  const orderTrust = { operator: operator.id, now, fees: () => fees, active: order => market.active(order),
    authorize: () => true };
  const orders = new MarketOrders(db, orderTrust);
  const order = await orders.open(offer, await signed(buyer, "market-accept",
    { offer: offer.id, actor: buyer.id, nonce: "accept", at, fees }));
  const root = order.id, tx_id = id("payment");
  const event = async (action, evidence, actor = operator) => orders.commit(await signed(actor, "market-order",
    { order: root, previous: orders.head(root).head, action, actor: actor.id, evidence, at }));
  const receipt = {
    unit, authority: authority.id, currency_id: currency.id, registry_head: currency.head, status: "settled", at, tx_id,
    market: { order: root, listing: listing.id, buyer: buyer.id, seller: seller.id, amount: "100", fee: order.fee,
      fees, purpose: "gear" },
    outputs: [
      { kind: "marketplace-order", account: buyer.id, balance: "available", amount: "-100" },
      { kind: "marketplace-order", account: seller.id, balance: "available", amount: zeroFees ? "100" : "95" },
      { kind: "fee", account: "fees", balance: "available", amount: order.fee },
    ],
  };
  const payment = async (record = receipt, key = authority) => ({
    ...await signed(key, "outputs", record), digest: commitment("outputs", record), reversed_by: null,
  });
  const state = { proof: await payment(), eligible: true, revoked: new Set(), hook: null };
  const pins = { operator: operator.id, authority: authority.id };
  const restart = () => new MarketEntitlements(db, {
    ...pins, registry, orders: new MarketOrders(db, orderTrust),
    sign: async (domain, record) => {
      if (domain === "market-delivery") await state.hook?.();
      return sign(operator.key, domain, record);
    },
    lookup: async (name, tx) => name === unit && tx === tx_id ? state.proof : null,
    revoked: async (name, grant) => name !== unit || state.revoked.has(grant),
    eligible: request => state.eligible && request.buyer === buyer.id && objects.includes(request.object),
  });
  const context = { unit, tx_id, index: 0, leg: { kind: "marketplace-order", order_id: root,
    listing_id: listing.id, from: buyer.id, to: seller.id, amount: "100", fee: order.fee } };
  const use = { buyer: buyer.id, object: objects[0], operation: "use" };
  return { buyer, seller, pins, root, tx_id, terms, objects, event, receipt, payment, state, context, use,
    restart, service: restart(), valid_until };
}

test("one signed delivery for every exact object, idempotent across restart and signed completion", async t => {
  const { service, restart, root, tx_id, terms, objects, pins, use, seller, event, state } = await setup(t);
  await assert.rejects(service.issue(root));
  await event("fund", tx_id);
  const [delivery, duplicate] = await Promise.all([service.issue(root), service.issue(root)]);
  assert.equal(duplicate, delivery);
  const ids = service.ids(root);
  assert.equal(new Set(ids).size, 2);
  const graph = service.delivery(delivery);
  assert.equal(descriptor(graph.file), delivery);
  assert.equal(digest(graph.bytes), graph.file.hash);
  const { record, signature } = JSON.parse(new TextDecoder().decode(graph.bytes));
  assert.deepEqual(record.ids, ids);
  assert.equal(await verifies(pins.operator, signature, "market-delivery", record), true);
  await event("deliver", delivery);
  await event("complete", tx_id);
  const reopened = restart();
  assert.equal(await reopened.issue(root), delivery);
  for (const [i, grant] of reopened.ids(root).entries()) {
    const value = await verifyMarketEntitlement(reopened.grant(grant), { ...pins, order: root, buyer: use.buyer,
      seller: seller.id, terms: terms.id, object: objects[i], tx_id, digest: state.proof.digest });
    assert.equal(value.grant, "use");
    assert.equal(Object.hasOwn(value, "classification"), false);
    assert.equal(await reopened.authorize(grant, { ...use, object: objects[i] }), true);
  }
  await assert.rejects(verifyMarketEntitlement(service.grant(ids[0]), { ...pins, authority: seller.id }));
  const edited = service.grant(ids[0]);
  edited.bytes[0] ^= 1;
  await assert.rejects(verifyMarketEntitlement(edited, pins));
  assert.equal(await reopened.authorize(ids[0], { ...use, buyer: seller.id }), false);
  assert.equal(await reopened.authorize(ids[0], { ...use, object: objects[1] }), false);
  assert.equal(await reopened.authorize(ids[0], { ...use, operation: "publish" }), false);
  state.eligible = false;
  assert.equal(await reopened.authorize(ids[0], use), false);
  state.eligible = true;
  await event("dispute", id("case"), seller);
  assert.equal(await reopened.authorize(ids[0], use), false);
  await assert.rejects(reopened.issue(root));
});

test("provisional gear is usable, cannot transfer, and remains traceable after revocation", async t => {
  const { service, root, event, tx_id, context, state, use, buyer } = await setup(t, { provisional: true });
  const trace = service.entitlements;
  await event("fund", tx_id);
  await assert.rejects(trace(context));
  await service.issue(root);
  const ids = service.ids(root);
  assert.deepEqual(await trace(context), ids);
  assert.equal(await service.authorize(ids[0], use), true);
  assert.equal(await service.authorize(ids[0], { ...use, operation: "transfer" }), false);
  state.revoked.add(ids[0]);
  assert.equal(await service.authorize(ids[0], use), false);
  assert.deepEqual(await trace(context), ids);
  await assert.rejects(trace({ ...context, index: 1 }));
  await assert.rejects(trace({ ...context, unit: "credits" }));
  await assert.rejects(trace({ ...context, leg: { ...context.leg, amount: "99" } }));
  await assert.rejects(trace({ ...context, leg: { ...context.leg, to: buyer.id } }));
  state.proof.reversed_by = id("reversed");
  await assert.rejects(service.issue(root));
  assert.deepEqual(await trace(context), ids);
});

test("a mismatched signed payment or untrusted signer never authorizes issuance", async t => {
  const { service, root, tx_id, event, receipt, payment, state, buyer, valid_until } = await setup(t);
  await event("fund", tx_id);
  for (const changes of [
    { tx_id: id("unrelated") }, { status: "failed" }, { currency_id: id("currency") }, { at: valid_until },
    { market: { ...receipt.market, order: id("wrong") } }, { market: { ...receipt.market, listing: null } },
    { market: { ...receipt.market, fees: { bps: 500, flat: "0" } } },
    { outputs: receipt.outputs.slice(0, 2) },
    { outputs: receipt.outputs.map((row, i) => i === 1 ? { ...row, account: buyer.id } : row) },
  ]) {
    state.proof = await payment({ ...receipt, ...changes });
    await assert.rejects(service.issue(root));
  }
  state.proof = await payment(receipt, buyer);
  await assert.rejects(service.issue(root));
  state.proof = { ...await payment(), digest: id("forged") };
  await assert.rejects(service.issue(root));
  assert.deepEqual(service.ids(root), []);
});

test("dispute or reversal while the custodian signs leaves no partial delivery", async t => {
  const { service, root, event, tx_id, state, buyer } = await setup(t);
  await event("fund", tx_id);
  state.hook = () => { state.proof.reversed_by = id("reversal"); };
  await assert.rejects(service.issue(root));
  assert.deepEqual(service.ids(root), []);
  state.proof.reversed_by = null;
  state.hook = () => event("dispute", id("case"), buyer);
  await assert.rejects(service.issue(root));
  assert.deepEqual(service.ids(root), []);
});

test("a delayed delivery funding hold alone never produces a purchase grant", async t => {
  const { service, event, tx_id, root } = await setup(t, { fulfilment: "digital-on-delivery" });
  await event("fund", tx_id);
  await assert.rejects(service.issue(root));
  assert.deepEqual(service.ids(root), []);
});

test("zero fees remain itemized and a transferable unit still requires host permission", async t => {
  const { service, root, event, tx_id, state, payment, receipt, use } = await setup(t, { zeroFees: true });
  await event("fund", tx_id);
  state.proof = await payment({ ...receipt, outputs: receipt.outputs.slice(0, 2) });
  await assert.rejects(service.issue(root));
  state.proof = await payment();
  await service.issue(root);
  const [grant] = service.ids(root);
  const request = { ...use, operation: "transfer" };
  assert.equal(await service.authorize(grant, request), true);
  state.eligible = false;
  assert.equal(await service.authorize(grant, request), false);
});
