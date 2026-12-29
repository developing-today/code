import assert from "node:assert/strict";
import test from "node:test";
import { NamedClaims } from "../src/namespace-claims.mjs";
import { NamespaceControl } from "../src/namespace-control.mjs";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { CaseRouting } from "../src/payments/case-routing.mjs";
import { CurrencyLedger } from "../src/payments/currency-ledger.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { attest, verification } from "../src/payments/evidence.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { MarketOrders } from "../src/payments/market-orders.mjs";
import { marketIntent } from "../src/payments/market-payment.mjs";
import { OrderCases } from "../src/payments/order-cases.mjs";
import { escalate, escalations, queue } from "../src/payments/receipt-queue.mjs";
import { unitSettings } from "../src/payments/registered-unit.mjs";
import { commitment, hex, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { proposal, signer } from "./payments/conformance.mjs";

const signed = async (actor, domain, record) => ({ record, signature: await sign(actor.key, domain, record) });
const graph = value => commitment("routing-fixture", value);
const platform = "credits", token = "world-credit", world = graph("world");
const page = actor => ({ account: actor.id, after: 0, limit: 10 });
const fees = { bps: 0, flat: "0" };

async function fixture(t, unit = platform, objectWorld = world) {
  const db = catalogDb(), storage = catalogDb();
  t.after(() => { storage.close(); db.close(); });
  storage.getAlarm = async () => 1;
  const [operator, seller, buyer, admin, authority] = await Promise.all(Array.from({ length: 5 }, signer));
  const at = Date.now();
  t.mock.method(Date, "now", () => at);
  const state = { admin: admin.id, treasury: seller.id, ceiling: "internal", objectWorld };
  const names = new NamespaceAuthority(db);
  for (const actor of [seller, buyer, operator]) await names.primary("u-" + actor.id);
  const normalize = raw => ({ raw, normalized: raw.toLowerCase(), skeleton: raw.toLowerCase() });
  const claims = new NamedClaims(names, { normalize, evidence: (actor, normalized, skeleton) =>
    ({ actor, normalized, skeleton, issued: at, expires: at + 86400000, owner: actor, classification: "public",
      ceiling: "public", standing: "good", gate: "standard", verification: null, minAgeMs: 0, minActivity: 1 }) });
  const { genesis, proof } = await claims.claim("u-" + seller.id, "Studio");
  const namespaceControl = new NamespaceControl(names, { key: actor => actor.slice(2),
    operator: actor => actor === "u-" + operator.id, normalize,
    ceiling: actor => actor === "u-" + operator.id ? state.ceiling : "public",
    disputeEvidence: (_, __, id) => id === graph("abuse") });
  const registry = new CurrencyRegistry(db, { namespace: graph("operator"), operator: operator.id, platform,
    treasury: id => id === world ? state.treasury : null });
  const main = { namespace: graph("operator"), unit: platform, kind: "platform", issuer: operator.id,
    world: null, at, label: "Credits", platform_functions: true, transferable: true, revocation: "operator",
    accepts: [platform], provisional_policy: null, rate_type: "fixed" };
  const local = { ...main, unit: token, kind: "world", issuer: seller.id, world, label: "World credits",
    platform_functions: false, revocation: "none", accepts: [token] };
  await registry.register({ ...await signed(operator, "currency-registration", main), issuerSignature: null });
  await registry.register({ ...await signed(operator, "currency-registration", local),
    issuerSignature: await sign(seller.key, "currency-issuer", local) });

  const object = graphRecord({ schema: "test.gear/v1" });
  const terms = graphRecord({ schema: "test.terms/v1", grant: "use" });
  const files = new Map([object, terms].map(row => [row.id, { ...row, classification: "public" }]));
  const market = new MarketListings(db, { authority: names, registry, ceiling: () => "public",
    readable: id => files.get(id) });
  const sale = { namespace: genesis.id, seller: seller.id, at, unit, amount: "10", valid_until: at + 60000 };
  const listing = await market.publish(await signed(seller, "market-listing", { ...sale,
    title: "Hat", era: proof.id, objects: [object.id], good: null, terms: terms.id, fulfilment: "instant-digital",
    purpose: "gear", classification: "public", nonce: "listing" }));
  const offer = await market.offer(await signed(seller, "market-offer", { ...sale, listing: listing.id,
    buyer: buyer.id, actor: seller.id, nonce: "offer" }));
  const orders = new MarketOrders(db, { operator: operator.id, active: order => market.active(order),
    fees: () => fees, authorize: (_, record) => record.evidence === graph("grant") || record.evidence === tx.tx_id });
  const opened = await orders.open(offer, await signed(buyer, "market-accept", { actor: buyer.id, at,
    offer: offer.id, fees, nonce: "accept" }));

  const env = { CURRENCY_REGISTRY: registry, MARKET_ORDERS: orders, LEDGER: { idFromName: id => id },
    LEDGER_UNITS: { [unit]: unitSettings(registry, unit, { authority: authority.id, operator_capability: "admin",
      world_owners: [admin.id, seller.id] }) }, LEDGER_SIGNER: hex(await crypto.subtle.exportKey("pkcs8", authority.key)) };
  const ledger = new CurrencyLedger({ id: unit, storage }, env);
  await ledger.open(unit);
  const issuer = unit === token ? seller : operator;
  const funding = await ledger.submit(await proposal(unit, "mint", [{ kind: "issuance", from: "issuance",
    to: buyer.id, amount: "40", actor: { mode: "direct", signer: issuer.id, principal: issuer.id } }], [issuer]));
  assert.equal(funding.status, "settled", funding.reason);
  const intent = marketIntent(opened, "pay");
  const tx = await ledger.submit({ intent, signatures: [{ signer: buyer.id,
    signature: await sign(buyer.key, "intent", intent) }], chains: [] });
  assert.equal(tx.status, "settled", tx.reason);
  for (const action of ["fund", "deliver", "complete"]) {
    await orders.commit(await signed(operator, "market-order", { order: opened.id, actor: operator.id, at,
      previous: orders.head(opened.id).head, action, evidence: action === "deliver" ? graph("grant") : tx.tx_id }));
  }
  const order = orders.head(opened.id);
  const restart = () => new CaseRouting(db, { registry, orders, operator: operator.id,
    worldOf: id => id === object.id ? state.objectWorld : undefined, ledger: name => name === unit ? ledger : null,
    administrator: (w, key) => w === world && state.admin === key, filing: id => cases.filing(id),
    namespaceControl, ceiling: () => state.ceiling, takedown: id => id === graph("notice") ?
      { id, namespace: genesis.id, classification: "internal" } : null });
  const routes = restart();
  env.CASE_ROUTING = routes;
  const cases = new OrderCases(db, { orders, operator: operator.id, routes,
    sign: (domain, record) => sign(operator.key, domain, record), newEvidence: () => false,
    evidence: (_, actor, id) => actor === buyer.id && id === graph("abuse"),
    exposure: order => ({ remaining: order.amount, entitlements: [order.delivery] }) });
  const filing = await cases.commit(await signed(buyer, "order-case", { actor: buyer.id, order: order.id,
    action: "file", nonce: "file", at, previous: null, evidence: graph("abuse"), ground: "impersonation" }));
  const forward = (kind, proof, actor = admin, patch = {}) => signed(actor, "case-forward", {
    kind, subject: kind === "case" ? order.id : tx.tx_id, world, proof, actor: actor.id, at, nonce: kind,
    ...(kind !== "case" && { unit }), ...patch });
  return { db, state, routes, restart, ledger, operator, buyer, seller, admin, unit, tx, funding,
    order, cases, filing, forward, namespaceControl, at };
}

test("#32541 world object on platform money needs a live signed referral before case history and screening", async t => {
  const { db, state, routes, restart, order, cases, filing, forward, operator, buyer, at } = await fixture(t);
  const screen = await signed(operator, "order-case", { actor: operator.id, order: order.id, action: "screen",
    nonce: "screen", previous: filing.id, at, accepted: true, rationale: "Review evidence" });
  assert.equal(routes.world(order), world);
  assert.throws(() => routes.world({ ...order, objects: [] }));
  assert.throws(() => cases.history(order.id), /world-admin-required/);
  await assert.rejects(cases.commit(screen), /world-admin-required/);
  const proof = await forward("case", filing.id);
  for (const invalid of [await forward("case", filing.id, buyer), await forward("case", filing.id, operator),
    await forward("case", graph("unfiled")), await forward("case", filing.id, undefined, { subject: graph("other") }),
    await forward("case", filing.id, undefined, { world: graph("other") }), { ...proof, signature: screen.signature }])
    await assert.rejects(routes.forward(invalid));
  const approved = await routes.forward(proof);
  assert.ok(await verifies(approved.record.actor, approved.signature, "case-forward", approved.record));
  assert.deepEqual(await restart().forward(proof), approved);
  assert.equal(restart().requireCase(order, filing.id), true);
  assert.equal(cases.history(order.id).length, 1);
  await cases.commit(screen);
  assert.equal(cases.filing(filing.id).status, "evidence");
  state.admin = null;
  assert.throws(() => cases.history(order.id), /world-admin-required/);
  assert.throws(() => db.sql.exec("DELETE FROM payment_forwards"));
});

test("#32541 currency and object worlds are independent, explicit and checked against the treasury", async t => {
  const { state, routes, order, filing } = await fixture(t, token, null);
  assert.equal(routes.world(order), world);
  assert.throws(() => routes.requireCase(order, filing.id), /world-admin-required/);
  state.objectWorld = undefined;
  assert.throws(() => routes.world(order));
  state.objectWorld = graph("second-world");
  assert.equal(routes.world(order), null);
  assert.equal(routes.requireCase(order, filing.id), true);
  state.treasury = null;
  assert.throws(() => routes.requireCase(order, filing.id));
});

test("#32541 a payment filing links both ways to its real namespace abuse case without transferring remedies", async t => {
  const { db, state, routes, restart, namespaceControl, buyer, operator, order, filing, cases, at } =
    await fixture(t, platform, null);
  const namespace = order.namespace, actor = "u-" + buyer.id;
  const related = await namespaceControl.commit(await signControl(buyer.key, {
    schema: "id.namespace.control/v1", actor, namespace, era: namespaceControl.inspect(namespace, actor).era,
    at, nonce: crypto.randomUUID(), operation: "file", data: { ground: "abuse", evidence: graph("abuse") } }));
  const link = (id, signer = operator, kind = "dispute") => signed(signer, "case-link", {
    payment: filing.id, related: id, actor: signer.id, at, kind, nonce: kind });
  await assert.rejects(routes.link(await link(graph("unfiled"))));
  await assert.rejects(routes.link(await link(related.id, buyer)));
  const input = await link(related.id);
  const edge = await routes.link(input);
  assert.deepEqual(await restart().link(input), edge);
  assert.deepEqual(routes.forNamespace(related.id, operator.id), [edge]);
  assert.deepEqual(restart().forPayment(filing.id, operator.id), [edge]);
  assert.throws(() => routes.forNamespace(related.id, buyer.id));
  assert.throws(() => routes.forPayment(filing.id, buyer.id));
  const notice = await routes.link(await link(graph("notice"), operator, "takedown"));
  assert.deepEqual(restart().forNamespace(graph("notice"), operator.id), [notice]);
  assert.equal(routes.forPayment(filing.id, operator.id).length, 2);
  assert.equal(cases.filing(filing.id).status, "filed");
  assert.equal(namespaceControl.disputes(namespace, "u-" + operator.id)[0].events.length, 1);
  assert.throws(() => db.sql.exec("UPDATE payment_case_links SET data='{}'"));
  state.ceiling = "public";
  assert.throws(() => routes.forPayment(filing.id, operator.id));
  assert.throws(() => routes.forNamespace(related.id, operator.id));
});

function receipt(f, actor, action, fields, nonce = action, tx = f.tx) {
  return signed(actor, action, { unit: f.unit, account: actor.id, tx_id: tx.tx_id,
    digest: verification(f.ledger, tx.tx_id).digest, idempotency_key: nonce, valid_until: f.at + 100000, ...fields });
}

test("#32541 world-object escalation is per receipt and rechecked before signing, storing and reading", async t => {
  const f = await fixture(t);
  const { ledger, buyer, seller, operator, admin, routes, state, forward, tx, funding } = f;
  const ask = (actor, target) => receipt(f, actor, "escalate", { target }, target);
  // Plain platform issuance has no world matter.
  const global = await escalate(ledger, await receipt(f, buyer, "escalate", { target: "site" }, "global", funding));
  const site = await ask(buyer, "site");
  delete ledger.env.CASE_ROUTING;
  await assert.rejects(escalate(ledger, site), /payment-route-unavailable/);
  ledger.env.CASE_ROUTING = routes;
  await assert.rejects(escalate(ledger, site), /world-admin-required/);
  await assert.rejects(escalate(ledger, await ask(buyer, "both")), /world-admin-required/);
  const initial = await escalate(ledger, await ask(buyer, "world"));
  assert.deepEqual(initial.record.detail.world, [admin.id]);
  assert.equal(initial.record.detail.site, null);
  assert.deepEqual(escalations(ledger, page(operator)).items, [global]);
  assert.deepEqual(escalations(ledger, page(admin)).items, [initial]);
  assert.deepEqual(escalations(ledger, page(seller)).items, []);
  await assert.rejects(escalate(ledger, site), /world-admin-required/);
  await assert.rejects(routes.forward(await forward("queue", initial.hash, seller)));
  await assert.rejects(routes.forward(await forward("queue", initial.hash, admin, { subject: funding.tx_id })));
  const approval = await routes.forward(await forward("queue", initial.hash));
  await assert.rejects(escalate(ledger, await ask(seller, "site")), /world-admin-required/);
  const schedule = ledger.schedule;
  ledger.schedule = async () => { state.admin = null; };
  await assert.rejects(escalate(ledger, site));
  assert.deepEqual(escalations(ledger, page(admin)).items, []);
  ledger.schedule = schedule;
  state.admin = admin.id;
  const final = await escalate(ledger, site);
  assert.equal(final.record.detail.forwarding, approval.id);
  assert.deepEqual(await escalate(ledger, site), final);
  assert.deepEqual(escalations(ledger, page(operator)).items, [global, final]);
  const pending = queue(ledger, page(buyer)).items.find(row => row.tx_id === tx.tx_id);
  assert.deepEqual(pending.escalations.map(item => item.target), ["world", "site"]);
  await attest(ledger, "after", await receipt(f, buyer, "after", {}));
  assert.deepEqual(escalations(ledger, page(operator)).items, [global]);
  assert.deepEqual(escalations(ledger, page(admin)).items, []);
});

test("#32541 contest appeal needs its own live world-admin proof even after queue escalation", async t => {
  const f = await fixture(t, token, null);
  const { ledger, routes, operator, admin, buyer, state, tx, forward } = f;
  const help = await escalate(ledger, await receipt(f, buyer, "escalate", { target: "world" }));
  await routes.forward(await forward("queue", help.hash));
  const contest = await attest(ledger, "contest", await receipt(f, buyer, "contest", { rationale: "wrong" }));
  assert.equal(queue(ledger, page(buyer)).items.some(item => item.tx_id === tx.tx_id), false);
  const appeal = await receipt(f, operator, "appeal", { rationale: "checked", decision: "denied",
    capability_id: "admin", admin_id: operator.id, contest_id: contest.hash });
  await assert.rejects(attest(ledger, "appeal", appeal), /world-admin-required/);
  await assert.rejects(routes.forward(await forward("contest", help.hash)));
  await assert.rejects(routes.forward(await forward("contest", contest.hash, buyer)));
  const approval = await routes.forward(await forward("contest", contest.hash));
  state.admin = null;
  await assert.rejects(attest(ledger, "appeal", appeal), /world-admin-required/);
  state.admin = admin.id;
  const result = await attest(ledger, "appeal", appeal);
  assert.equal(result.record.detail.forwarding, approval.id);
  assert.deepEqual(await attest(ledger, "appeal", appeal), result);
  assert.equal(verification(ledger, tx.tx_id).appeals.length, 1);
});
