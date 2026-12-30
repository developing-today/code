import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { graphRecord, NamespaceAuthority } from "../src/namespace-registry.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { EscrowDelivery } from "../src/payments/escrow-delivery.mjs";
import { EscrowEvidence } from "../src/payments/escrow-evidence.mjs";
import { escrowTermsObject, verifyEscrowTerms } from "../src/payments/escrow-terms.mjs";
import { MarketListings } from "../src/payments/market-listings.mjs";
import { MarketOrders } from "../src/payments/market-orders.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const signed = async (actor, domain, record) => ({ record, signature: await sign(actor.key, domain, record) });
const graphId = label => commitment("delivery-test", label);
const unit = "credits", amount = "12", fees = { bps: 0, flat: "0" }, confirmation_ms = 30 * 86_400_000;

async function fixture(t, external = false) {
  const db = catalogDb();
  t.after(() => db.close());
  const [buyer, seller, operator, outsider] = await Promise.all(Array.from({ length: 4 }, signer));
  const authority = new NamespaceAuthority(db);
  const { genesis, proof } = await authority.primary("u-" + seller.id);
  const at = Date.now(), state = { at, denied: null }, now = () => state.at;
  const namespace = graphId("operator");
  const registry = new CurrencyRegistry(db, { namespace, operator: operator.id, platform: unit, now,
    treasury: () => null });
  const registration = { namespace, unit, kind: "platform", issuer: operator.id, world: null, at,
    label: "Credits", platform_functions: true, transferable: true, revocation: "operator", accepts: [unit],
    provisional_policy: null, rate_type: "fixed" };
  await registry.register({ ...await signed(operator, "currency-registration", registration), issuerSignature: null });
  const conditions = { buyer: buyer.id, seller: seller.id, amount, unit, confirmation_ms, deliver_by: at + 1000,
    expires: at + confirmation_ms * 2, on_expiry: "refund", milestones: [{ name: "ship", amount }] };
  const contract = { record: conditions, buyerSignature: await sign(buyer.key, "escrow-terms", conditions),
    sellerSignature: await sign(seller.key, "escrow-terms", conditions) };
  const termsGraph = escrowTermsObject(contract);
  const objects = ["shirt", "hat"].map(item => graphRecord({ schema: "test.gear/v1", item }));
  const files = new Map([...objects, termsGraph].map(row => [row.id, { ...row, classification: "public" }]));
  const readable = (id, reader) => reader !== state.denied && files.get(id);
  const ceiling = () => "public";
  state.denied = undefined;
  const catalog = new MarketListings(db, { authority, registry, now, readable, ceiling });
  const sale = { namespace: genesis.id, seller: seller.id, at, unit, amount, valid_until: at + 500 };
  const listing = await catalog.publish(await signed(seller, "market-listing", { ...sale, title: "Clothes",
    era: proof.id, objects: external ? [] : objects.map(item => item.id), good: external ? "package" : null,
    terms: termsGraph.id, fulfilment: external ? "off-graph" : "digital-on-delivery", purpose: "gear",
    classification: "public", nonce: "listing" }));
  const offer = await catalog.offer(await signed(seller, "market-offer", { ...sale,
    listing: listing.id, buyer: buyer.id, actor: seller.id, nonce: "offer" }));
  const funding = graphId("funding");
  const orders = new MarketOrders(db, { operator: operator.id, fees: () => fees, now,
    active: order => catalog.active(order), authorize: (_, r) => r.action !== "fund" || r.evidence === funding });
  const order = await orders.open(offer, await signed(buyer, "market-accept", {
    actor: buyer.id, nonce: "agree", offer: offer.id, at, fees }));
  const terms = await verifyEscrowTerms(order, contract, { registry, confirmationMs: () => confirmation_ms });
  const advance = async (action, evidence, actor = operator) => orders.commit(await signed(actor, "market-order",
    { order: order.id, actor: actor.id, action, evidence, previous: orders.head(order.id).head, at: now() }));
  await advance("fund", funding);
  const carrier = graphId("signed-external-receipt");
  const options = { authority: operator.id, now, sign: async (domain, record) => {
    state.duringSign?.();
    return sign(operator.key, domain, record);
  } };
  const restart = () => new EscrowDelivery(db, { ...options, orders, readable, ceiling,
    external: (proof, linked, name) => proof === carrier && linked.id === order.id && name === "ship",
    evidence: () => journal });
  const delivery = restart();
  const journal = new EscrowEvidence(db, { ...options, terms: () => terms, open: () => true,
    verify: (agreement, action) => delivery.verify(agreement, action) || action.proof === graphId("case") });
  const record = { order: order.id, agreement: terms.id, terms: order.terms, funding, buyer: buyer.id,
    seller: seller.id, milestone: "ship", objects: order.objects, external: external ? carrier : null,
    nonce: "send", at };
  const transfer = (patch = {}, actor = seller) => signed(actor, "escrow-transfer", { ...record, ...patch });
  const event = (proof, action = "deliver", actor = seller) => ({ order: order.id, agreement: terms.id,
    actor: actor.id, action, proof, at: now(), nonce: action, previous: journal.snapshot(order.id).head,
    milestone: action === "dispute" ? null : "ship" });
  const commit = async (proof, action, actor = seller) =>
    journal.commit(await signed(actor, "escrow-evidence", event(proof, action, actor)));
  return { db, buyer, seller, outsider, operator, event, commit, terms, transfer, delivery, restart,
    advance, files, objects, state, record, carrier };
}

test("#32540 delivery binds both signatures, a funded order, the recorded journal link and exact buyer-visible bytes", async t => {
  const f = await fixture(t);
  const { db, buyer, seller, outsider, terms, transfer, delivery, restart, objects, state, files, event, commit } = f;
  const request = await transfer();
  state.at += 100;
  const id = await delivery.record(terms, request);
  assert.equal(await restart().record(terms, request), id);
  assert.ok(delivery.verify(terms, event(id)));
  assert.equal(delivery.verify(terms, event(objects[0].id)), false);
  const restored = restart();
  assert.equal(restored.verify(terms, event(id)), false);
  const receipt = await restored.receipt(id, seller.id);
  assert.ok(restored.verify(terms, event(id)));
  assert.equal(descriptor(receipt.file), id);
  assert.equal(digest(receipt.bytes), receipt.file.hash);
  const { schema, record, signature, attestation, ...stamp } = JSON.parse(new TextDecoder().decode(receipt.bytes));
  assert.equal(schema, "id.escrow-delivery/v1");
  assert.equal(stamp.kind, "graph-transfer");
  assert.equal(stamp.at, state.at);
  assert.equal((await delivery.source(id, buyer.id)).id, stamp.transfer);
  assert.ok(await verifies(seller.id, signature, "escrow-transfer", record));
  assert.ok(await verifies(f.operator.id, attestation, "escrow-delivery", stamp));
  await assert.rejects(delivery.receipt(id, outsider.id));
  await assert.rejects(delivery.read(id, buyer.id));
  await commit(id);
  await assert.rejects(delivery.read(id, seller.id));
  await assert.rejects(delivery.read(id, outsider.id));
  const result = await restored.read(id, buyer.id);
  assert.deepEqual(result.objects, objects);
  result.objects[0].bytes[0] ^= 1;
  assert.deepEqual((await delivery.read(id, buyer.id)).objects, objects);
  state.denied = buyer.id;
  await assert.rejects(delivery.read(id, buyer.id));
  state.denied = undefined;
  files.get(objects[0].id).classification = "private";
  await assert.rejects(delivery.read(id, buyer.id));
  assert.throws(() => db.sql.exec("UPDATE escrow_deliveries SET body='{}'"));
  assert.throws(() => db.sql.exec("DELETE FROM escrow_deliveries"));
});

test("#32540 altered addresses, substituted participants and proof loss during signing cannot create delivery", async t => {
  const { delivery, transfer, terms, outsider, objects, state, files, buyer } = await fixture(t);
  const ids = objects.map(row => row.id);
  for (const patch of [{ objects: [ids[0]] }, { objects: [...ids].reverse() }, { external: graphId("carrier") },
    { terms: graphId("other") }, { agreement: graphId("other") }, { funding: graphId("other") },
    { buyer: outsider.id }, { milestone: "other" }])
    await assert.rejects(delivery.record(terms, await transfer(patch)));
  await assert.rejects(delivery.record(terms, await transfer({}, outsider)));
  await assert.rejects(delivery.record({ ...terms }, await transfer()));
  state.duringSign = () => { state.denied = buyer.id; };
  await assert.rejects(delivery.record(terms, await transfer()));
  state.denied = undefined;
  state.duringSign = () => { files.get(ids[0]).bytes[0] ^= 1; };
  await assert.rejects(delivery.record(terms, await transfer()));
});

test("#32540 an open case or refund prevents further delivery reads, including after restart", async t => {
  for (const path of ["dispute", "refund", "journal"]) {
    const { delivery, terms, buyer, operator, advance, transfer, commit, restart } = await fixture(t);
    const id = await delivery.record(terms, await transfer());
    await commit(id);
    if (path === "journal") await commit(graphId("case"), "dispute", operator);
    else await advance(path, graphId("case"), path === "refund" ? operator : buyer);
    await assert.rejects(restart().read(id, buyer.id));
  }
});

test("#32540 signed off-graph evidence cannot be presented as a digital transfer", async t => {
  const { delivery, buyer, terms, transfer, carrier, commit } = await fixture(t, true);
  await assert.rejects(delivery.record(terms, await transfer({ external: graphId("not-verified") })));
  const id = await delivery.record(terms, await transfer());
  await commit(id);
  const receipt = JSON.parse(new TextDecoder().decode((await delivery.receipt(id, buyer.id)).bytes));
  assert.equal(receipt.kind, "off-graph-proof");
  assert.equal(receipt.record.external, carrier);
  assert.equal(receipt.transfer, null);
  assert.deepEqual(receipt.record.objects, []);
  await assert.rejects(delivery.read(id, buyer.id));
});
