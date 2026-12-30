import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { Catalog } from "../src/catalog.mjs";
import { NamespaceAuthority, graphRecord, verifyActionReceipt } from "../src/namespace-registry.mjs";
import { CurrencyRegistry } from "../src/payments/currency-registry.mjs";
import { isMarketOffer, marketRecord, MarketListings, verifyMarketAcceptance } from "../src/payments/market-listings.mjs";
import { verifyProvisionalPolicy } from "../src/payments/provisional-policy.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { signer } from "./payments/conformance.mjs";

const signed = async (key, domain, record) => ({ record, signature: await sign(key.key, domain, record) });
const unit = "credits", restricted = "pending", world = "world", amount = "10";
const fees = { bps: 100, flat: "1" };

async function fixture(t) {
  const storage = catalogDb();
  t.after(() => storage.close());
  const catalog = new Catalog(storage.sql, []), authority = new NamespaceAuthority(storage);
  const [seller, buyer, operator, stranger] = await Promise.all(Array.from({ length: 4 }, signer));
  const { genesis, proof, claim } = await authority.primary("u-" + seller.id);
  const { genesis: platform } = await authority.primary("u-" + operator.id);
  const at = Date.now(), valid_until = at + 5000;
  const state = { at, commerce: true, ceiling: new Map(), denied: new Set() };
  const now = () => state.at;
  const pin = { namespace: platform.id, owner: operator.id, provisional: restricted, currency: unit };
  const policy = await verifyProvisionalPolicy(await signed(operator, "provisional-policy",
    { ...pin, label: "Pending", currencyLabel: "Credits", windows: { shop: 1000 },
      trusted: [{ recipient: seller.id, purposes: ["gear"] }], transferable: false }), pin);
  const registry = new CurrencyRegistry(storage, { namespace: platform.id, operator: operator.id, platform: unit,
    treasury: id => id === genesis.id ? seller.id : null, now });
  const main = { namespace: platform.id, unit, kind: "platform", world: null, issuer: operator.id,
    label: "Credits", transferable: true, platform_functions: true, revocation: "operator",
    accepts: [unit], provisional_policy: null, rate_type: "fixed", at };
  for (const record of [main, { ...main, unit: restricted, kind: "provisional", transferable: false,
    platform_functions: false, accepts: [], provisional_policy: policy.id, label: "Pending" },
  { ...main, unit: world, kind: "world", world: genesis.id, issuer: seller.id, platform_functions: false,
    label: "World", revocation: "none" }]) {
    await registry.register({ ...await signed(operator, "currency-registration", record),
      issuerSignature: record.kind === "world" ? await sign(seller.key, "currency-issuer", record) : null });
  }
  const gear = graphRecord({ schema: "test.gear/v1", item: "coat" });
  const terms = graphRecord({ schema: "test.terms/v1", grant: "use" });
  const files = new Map([gear, terms].map(row => [row.id, { ...row, classification: "public" }]));
  const trust = { authority, catalog, registry, now, ceiling: reader => state.ceiling.get(reader) ?? "public",
    readable: (id, reader) => !state.denied.has(reader) && files.get(id),
    provisional: () => policy, commerce: r => state.commerce && r.objects[0] === gear.id && r.amount === amount };
  const restart = () => new MarketListings(storage, trust);
  const market = restart();
  const entry = { namespace: genesis.id, seller: seller.id, era: proof.id, title: "Snow coat", objects: [gear.id],
    good: null, terms: terms.id, fulfilment: "instant-digital", purpose: "gear", classification: "public",
    unit, amount, nonce: "entry", at, valid_until };
  const publish = async (patch = {}, key = seller) =>
    market.publish(await signed(key, "market-listing", { ...entry, ...patch }));
  const propose = async (listing, key = seller, patch = {}) => market.offer(await signed(key, "market-offer",
    { listing: listing?.id ?? null, namespace: genesis.id, seller: seller.id, buyer: buyer.id, actor: key.id,
      unit: listing?.record.unit ?? unit, amount, nonce: "offer", at, valid_until, ...patch }));
  const revoke = async (value, key = seller) => market.revoke(await signed(key, "market-revoke",
    { target: value.id, actor: key.id, at, nonce: "stop-" + value.id.slice(-16) }));
  return { storage, market, authority, entry, publish, propose, revoke, state, seller, buyer, stranger, operator,
    files, gear, terms, at, restart, home: claim.event.home };
}

test("#32539 seller publication, classified catalog pages and independently verified graph provenance", async t => {
  const { storage, market, publish, entry, files, gear, authority, buyer, seller, state, home, restart } = await fixture(t);
  const first = await publish();
  assert.deepEqual(await publish(), first);
  const graph = await restart().object(first.id);
  assert.equal(graph.id, first.id);
  assert.equal(descriptor(graph.file), first.id);
  assert.equal(digest(graph.bytes), graph.file.hash);
  const signed = JSON.parse(new TextDecoder().decode(graph.bytes));
  assert.ok(await verifies(seller.id, signed.signature, "market-listing", signed.record));
  assert.equal(marketRecord("listing", first).id, first.id);
  const second = await publish({ nonce: "next", title: "Snow hat", fulfilment: "digital-on-delivery", unit: world });
  const a = await market.page(null, { limit: 1, query: "SNOW" });
  assert.deepEqual(a.listings, [first]);
  assert.deepEqual(await market.page(null, { limit: 1, after: a.next, query: "snow" }),
    { listings: [second], next: null });
  await assert.rejects(market.page(buyer.id, { after: a.next, query: "snow" }));
  await assert.rejects(market.page(null, { limit: 51 }));
  assert.deepEqual((await market.page(null, { query: "hat" })).listings, [second]);
  assert.equal(storage.sql.exec("SELECT count(*) AS n FROM releases").toArray()[0].n, 0);

  // A control dispute permits publication with signed provenance. Full
  // freezes stop resolution even for a previously visible graph record.
  storage.sql.exec("INSERT INTO namespace_freeze(namespace,level) VALUES(?,?)", entry.namespace, "control");
  const disputed = await publish({ nonce: "dispute", title: "Snow boots" });
  const proof = JSON.parse(new TextDecoder().decode((await market.provenance(disputed.id)).bytes));
  assert.ok(await verifyActionReceipt(proof, home));
  assert.equal(proof.event.action, disputed.id);
  assert.equal(proof.event.chain, entry.era);
  assert.equal(proof.event.underDispute, true);
  storage.sql.exec("UPDATE namespace_freeze SET level='full'");
  assert.deepEqual((await market.page()).listings, []);
  await assert.rejects(market.history(first.id));
  storage.sql.exec("DELETE FROM namespace_freeze");

  const original = files.get(gear.id);
  files.set(gear.id, { ...original, classification: "private" });
  assert.deepEqual((await market.page()).listings, []);
  await assert.rejects(publish({ nonce: "leak" }));
  for (const key of [buyer, seller]) state.ceiling.set(key.id, "private");
  const hidden = await publish({ nonce: "secret", classification: "private" });
  assert.deepEqual((await market.page()).listings, []);
  await assert.rejects(market.resolve(hidden.id, buyer.id));
  await authority.primary("u-" + buyer.id);
  assert.deepEqual((await market.page(buyer.id)).listings, [hidden]);
  state.denied.add(buyer.id);
  assert.deepEqual((await market.page(buyer.id)).listings, []);
  await assert.rejects(market.object(hidden.id));
  assert.equal(files.get(gear.id).classification, "private");
  assert.throws(() => storage.sql.exec("DELETE FROM market_records"));
});

test("#32539 refuse altered bytes, missing dependencies, wrong owner or era, invalid fulfillment and nonce reuse", async t => {
  const { market, entry, publish, stranger, files, gear, terms } = await fixture(t);
  await assert.rejects(publish({}, stranger));
  for (const patch of [{ era: gear.id }, { seller: stranger.id }, { amount: "1.2" }, { unit: "missing" },
    { objects: [] }, { objects: [gear.id, gear.id] }, { terms: "outside" }, { privateNote: "secret" },
    { fulfilment: "off-graph", good: "print" }, { good: "print" }, { valid_until: entry.at }])
    await assert.rejects(publish(patch));
  const item = await publish();
  await assert.rejects(publish({ amount: "3" }), /market-nonce-conflict/);
  files.get(gear.id).bytes[0] ^= 1;
  await assert.rejects(market.resolve(item.id));
  await assert.rejects(publish({ nonce: "corrupted" }));
  files.get(gear.id).bytes[0] ^= 1;
  files.delete(terms.id);
  await assert.rejects(market.resolve(item.id));
  assert.deepEqual((await market.page()).listings, []);
});

test("#32539 either party can make the offer, only the other can accept its exact immutable terms", async t => {
  const { market, entry, publish, propose, revoke, restart, seller, buyer, stranger, at, state } = await fixture(t);
  const item = await publish();
  const ask = await propose(item);
  assert.ok(ask.current() && isMarketOffer(ask));
  assert.equal(isMarketOffer({ ...ask }), false);
  assert.equal(marketRecord("offer", ask).id, ask.id);
  assert.throws(() => ask.listing.record.objects.pop());
  const accept = (offer, key, cost = fees) => signed(key, "market-accept",
    { actor: key.id, offer: offer.id, nonce: "agree", at, fees: cost });
  for (const actor of [seller, stranger])
    await assert.rejects(verifyMarketAcceptance(ask, await accept(ask, actor), at));
  await assert.rejects(verifyMarketAcceptance(ask, await accept(ask, buyer, { ...fees, flat: "01" }), at));
  const accepted = await verifyMarketAcceptance(ask, await accept(ask, buyer), at);
  assert.throws(() => { accepted.record.fees.flat = "0"; });
  const bid = await propose(item, buyer, { nonce: "counter", amount: "12" });
  assert.equal((await verifyMarketAcceptance(bid, await accept(bid, seller), at)).record.actor, seller.id);
  const direct = await propose(null, buyer, { nonce: "direct", era: entry.era, good: "print",
    purpose: "other", terms: entry.terms, classification: "public" });
  assert.equal(direct.listing, null);
  assert.ok((await restart().resolveOffer(direct.id)).current());
  await assert.rejects(propose(null, buyer));
  await assert.rejects(propose(item, stranger));
  await assert.rejects(revoke(bid, seller));
  await revoke(bid, buyer);
  assert.equal(bid.current(), false);
  await assert.rejects(market.resolveOffer(bid.id));
  const restored = await restart().resolveOffer(ask.id);
  const order = { ...ask.record, offer_id: ask.id, listing_id: item.id };
  assert.ok(restart().active(order));
  state.denied.add(buyer.id);
  assert.equal(ask.current(), false);
  state.denied.clear();
  await revoke(item);
  assert.equal(restored.current(), false);
  assert.equal(restart().active(order), false);
  await assert.rejects(market.resolveOffer(ask.id));
  await assert.rejects(verifyMarketAcceptance(ask, accepted, at));
  assert.deepEqual(await market.history(item.id), item);
  state.at = direct.record.valid_until;
  assert.equal(direct.current(), false);
});

test("#32539 provisional payments need trusted commerce evidence at the actual negotiated price", async t => {
  const { publish, propose, state, buyer, restart } = await fixture(t);
  state.commerce = false;
  await assert.rejects(publish({ unit: restricted }));
  state.commerce = true;
  await assert.rejects(publish({ unit: restricted, purpose: "compute" }));
  const item = await publish({ unit: restricted });
  await assert.rejects(propose(item, buyer, { amount: "11" }));
  const offer = await propose(item);
  assert.ok(offer.current());
  const order = { ...offer.record, offer_id: offer.id, listing_id: item.id };
  assert.ok(restart().active(order));
  state.commerce = false;
  assert.equal(offer.current(), false);
  assert.equal(restart().active(order), false);
  await assert.rejects(restart().resolveOffer(offer.id));
});
