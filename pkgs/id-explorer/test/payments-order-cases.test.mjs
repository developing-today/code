import assert from "node:assert/strict";
import test from "node:test";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { CaseRouting } from "../src/payments/case-routing.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { MarketOrders } from "../src/payments/market-orders.mjs";
import { OrderCases } from "../src/payments/order-cases.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const id = seed => commitment("case-test", seed);
const period = 14 * 86_400_000;
const signed = async (key, domain, record) => ({ record, signature: await sign(key.key, domain, record) });
const report = { ground: "not-as-described", evidence: id("report") };
const admit = { accepted: true, rationale: "A receipt supports the complaint" };
const dismiss = { accepted: false, rationale: "The evidence concerns another sale" };
const split = { release: "6", refund: "4", rationale: "Partial delivery" };
const uphold = { release: "10", refund: "0", rationale: "Delivery proven" };
const refund = { release: "0", refund: "10", rationale: "Returned in full" };

async function fixture(t, instant = false) {
  const db = catalogDb();
  t.after(() => db.close());
  const [operator, seller, buyer, admin] = await Promise.all(Array.from({ length: 4 }, signer));
  const authority = new NamespaceAuthority(db);
  const { genesis, proof } = await authority.primary("u-" + seller.id);
  const at = Date.now(), unit = "credits";
  const state = { at, world: null, authorized: true, remaining: "10", entitlements: instant ? [id("grant")] : [] };
  const now = () => state.at;
  const registry = new CurrencyRegistry(db, { namespace: id("operator"), operator: operator.id, platform: unit,
    treasury: () => null, now });
  const register = { namespace: id("operator"), unit, kind: "platform", world: null, issuer: operator.id,
    label: "Credits", transferable: true, platform_functions: true, revocation: "operator", accepts: [unit],
    provisional_policy: null, rate_type: "fixed", at };
  await registry.register({ ...await signed(operator, "currency-registration", register), issuerSignature: null });
  const terms = graphRecord({ schema: "test.terms/v1", grant: "use" });
  const object = graphRecord({ schema: "test.gear/v1", title: "Boots" });
  const market = new MarketListings(db, { authority, registry, now, ceiling: () => "public",
    readable: key => ({ ...[terms, object].find(row => row.id === key), classification: "public" }) });
  const common = { namespace: genesis.id, seller: seller.id, unit, amount: "10", at, valid_until: at + 100_000 };
  const listing = await market.publish(await signed(seller, "market-listing", { ...common,
    era: proof.id, title: "Boots", objects: [object.id], good: null, terms: terms.id,
    fulfilment: instant ? "instant-digital" : "digital-on-delivery", purpose: "gear", classification: "public",
    nonce: "list" }));
  const offer = await market.offer(await signed(seller, "market-offer", { ...common,
    listing: listing.id, buyer: buyer.id, actor: seller.id, nonce: "offer" }));
  const fees = { bps: 0, flat: "0" };
  const orders = new MarketOrders(db, { operator: operator.id, now, fees: () => fees,
    active: row => market.active(row), authorize: () => true });
  let order = await orders.open(offer, await signed(buyer, "market-accept", {
    actor: buyer.id, offer: offer.id, at, fees, nonce: "accept" }));
  async function apply(action, evidence) {
    order = await orders.commit(await signed(operator, "market-order", {
      order: order.id, actor: operator.id, previous: order.head, action, evidence, at }));
  }
  await apply("fund", id("funding"));
  if (instant) {
    await apply("deliver", id("delivery"));
    await apply("complete", order.funding);
  }
  let cases;
  const routes = new CaseRouting(db, { registry, orders, operator: operator.id, now, worldOf: () => state.world,
    administrator: (world, key) => world === state.world && key === admin.id && state.authorized,
    filing: key => cases.filing(key) });
  const restart = () => new OrderCases(db, { orders, operator: operator.id, routes, now,
    sign: (domain, body) => { state.duringSign?.(); return sign(operator.key, domain, body); },
    evidence: (row, actor, key) => row.id === order.id && [buyer.id, seller.id].includes(actor) && key !== id("unknown"),
    newEvidence: (filing, key) => filing === cases.snapshot(order.id).id && key === id("new"),
    exposure: () => ({ remaining: state.remaining, entitlements: state.entitlements }) });
  cases = restart();
  const snapshot = () => cases.snapshot(order.id);
  let nonce = 0;
  const event = (key, action, extra = {}) => signed(key, "order-case", {
    order: order.id, actor: key.id, nonce: "case-" + ++nonce, previous: snapshot()?.head ?? null,
    at: now(), action, ...extra });
  const commit = async (...args) => cases.commit(await event(...args));
  return { state, db, operator, buyer, seller, admin, routes, order, restart, cases, event, commit, snapshot };
}

test("#32541 filing alone never freezes and single-world access requires an authenticated referral", async t => {
  const { cases, state, admin, buyer, operator, order, routes, snapshot, restart, event, commit } = await fixture(t);
  state.world = id("world");
  await assert.rejects(commit(admin, "file", report));
  await assert.rejects(commit(buyer, "file", { ...report, evidence: id("unknown") }));
  const signedReport = await event(buyer, "file", report);
  await assert.rejects(cases.commit({ ...signedReport, record: { ...signedReport.record, actor: admin.id } }));
  const [file, retry] = await Promise.all([cases.commit(signedReport), restart().commit(signedReport)]);
  assert.equal(file.id, retry.id);
  assert.equal(snapshot().blocked, false);
  assert.equal(cases.filing(file.id).order, order.id);
  assert.throws(() => cases.history(order.id), /world-admin-required/);
  await assert.rejects(commit(operator, "screen", admit), /world-admin-required/);
  await routes.forward(await signed(admin, "case-forward", { kind: "case", subject: order.id,
    world: state.world, actor: admin.id, proof: file.id, nonce: "forward", at: state.at }));
  await assert.rejects(commit(admin, "screen", admit));
  state.duringSign = () => { state.authorized = false; };
  await assert.rejects(commit(operator, "screen", admit));
  state.authorized = true;
  state.duringSign = () => { state.remaining = "7"; };
  await assert.rejects(commit(operator, "screen", admit));
  assert.equal(snapshot().blocked, false);
  state.duringSign = null;
  await commit(operator, "screen", admit);
  assert.equal(snapshot().remaining, "7");
  assert.equal(snapshot().blocked, true);
  state.at += period;
  await assert.rejects(commit(operator, "decide", split));
  await commit(operator, "decide", { ...split, refund: "1" });
  assert.equal(snapshot().decision.refund, "1");
  assert.ok(await restart().verify(order.id));
});

test("#32541 14-day evidence, one extension, reasoned split and one operator-decided new-evidence appeal", async t => {
  const { cases, state, db, buyer, seller, operator, order, snapshot, restart, commit } = await fixture(t);
  const file = await commit(buyer, "file", report);
  await commit(operator, "screen", admit);
  assert.equal(snapshot().deadline, state.at + period);
  await commit(seller, "evidence", { evidence: id("shipping") });
  await assert.rejects(commit(buyer, "evidence", { evidence: id("shipping") }));
  await assert.rejects(commit(buyer, "extend", { rationale: "Request" }));
  await commit(operator, "extend", { rationale: "Awaiting carrier response" });
  await assert.rejects(commit(operator, "extend", { rationale: "Again" }));
  const end = state.at + 2 * period;
  assert.equal(snapshot().deadline, end);
  state.at = end - 1;
  await assert.rejects(commit(operator, "decide", split));
  state.duringSign = () => { state.at = end; };
  await assert.rejects(commit(seller, "evidence", { evidence: id("late") }));
  state.duringSign = null;
  await assert.rejects(commit(operator, "decide", { ...split, rationale: "" }));
  await assert.rejects(commit(seller, "decide", uphold));
  const decision = await commit(operator, "decide", split);
  assert.equal(snapshot().decision.id, decision.id);
  assert.ok(snapshot().blocked && !snapshot().final);
  await assert.rejects(commit(operator, "finalize"));
  await assert.rejects(commit(buyer, "appeal", { evidence: id("shipping") }));
  await assert.rejects(commit(seller, "appeal", { evidence: id("unrelated") }));
  await commit(buyer, "appeal", { evidence: id("new") });
  assert.ok(snapshot().blocked);
  await commit(operator, "screen", admit);
  assert.equal(snapshot().round, 1);
  state.at += period;
  const final = await commit(operator, "decide", refund);
  assert.equal(snapshot().decision.id, final.id);
  assert.equal(snapshot().final, true);
  await assert.rejects(commit(seller, "appeal", { evidence: id("another") }));
  const restored = restart();
  assert.deepEqual(restored.filing(file.id), snapshot());
  assert.ok(await restored.verify(order.id));
  assert.equal(restored.history(order.id, 0, 1)[0].id, file.id);
  const { id: key, attestation, ...stamp } = cases.history(order.id).at(-1);
  assert.equal(graphRecord({ schema: "id.order-case/v1", ...stamp, attestation }).id, key);
  assert.ok(await verifies(operator.id, attestation, "order-case-attestation", stamp));
  assert.throws(() => db.sql.exec("DELETE FROM order_case_events"));
  assert.throws(() => db.sql.exec("UPDATE order_case_events SET data='{}'"));
});

test("#32541 an operator declining the new-evidence appeal preserves the original disposition", async t => {
  const { state, buyer, seller, operator, commit, snapshot } = await fixture(t);
  await commit(buyer, "file", report);
  await commit(operator, "screen", admit);
  state.at += period;
  const first = await commit(operator, "decide", uphold);
  await commit(seller, "appeal", { evidence: id("new") });
  await commit(operator, "screen", dismiss);
  assert.equal(snapshot().decision.id, first.id);
  assert.equal(snapshot().final, true);
});

test("#32541 instant cases pin both parties and the original grants; only signed finalization closes the appeal period", async t => {
  const { state, buyer, seller, operator, commit, snapshot, restart, order } = await fixture(t, true);
  state.entitlements = [];
  await assert.rejects(commit(buyer, "file", report));
  state.entitlements = [id("grant")];
  await commit(buyer, "file", report);
  state.entitlements = [id("substitute")];
  await assert.rejects(commit(operator, "screen", admit));
  state.entitlements = [id("grant")];
  await commit(operator, "screen", admit);
  const opened = snapshot();
  assert.deepEqual(opened.entitlements, [id("grant")]);
  assert.ok(Object.isFrozen(opened.entitlements));
  assert.equal(opened.buyer, buyer.id);
  assert.equal(opened.seller, seller.id);
  assert.equal(opened.funding, order.funding);
  state.at += period;
  await assert.rejects(commit(operator, "decide", split));
  await commit(operator, "decide", refund);
  state.at += period;
  assert.equal(snapshot().final, false);
  await assert.rejects(commit(buyer, "appeal", { evidence: id("new") }));
  await assert.rejects(commit(seller, "finalize"));
  await commit(operator, "finalize");
  assert.equal(snapshot().final, true);
  assert.ok(await restart().verify(order.id));
});

test("#32541 rejected screens leave funds alone and an appeal still requires a fresh accepted screen", async t => {
  const { state, buyer, seller, operator, snapshot, commit, event, cases } = await fixture(t);
  await commit(seller, "file", report);
  await commit(operator, "screen", dismiss);
  assert.equal(snapshot().blocked, false);
  assert.equal(snapshot().decision, null);
  const appeal = await event(buyer, "appeal", { evidence: id("new") });
  await cases.commit(appeal);
  assert.equal(snapshot().blocked, false);
  await assert.rejects(commit(operator, "decide", refund));
  await commit(operator, "screen", admit);
  assert.ok(snapshot().blocked && !snapshot().final);
  state.at += period;
  await commit(operator, "decide", split);
  assert.equal(snapshot().final, true);
  assert.deepEqual(await cases.commit(appeal), cases.history(appeal.record.order)[2]);
});
