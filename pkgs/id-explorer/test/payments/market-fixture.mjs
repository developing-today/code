import { Catalog } from "../../src/catalog.mjs";
import { graphRecord } from "../../src/namespace-registry.mjs";
import { marketHost } from "../../src/payments/market-host.mjs";
import { MarketListings } from "../../src/payments/market-listings.mjs";
import { privateMarket } from "../../src/payments/private-market.mjs";
import { sign } from "../../src/payments/signing.mjs";
import { checkoutFixture, origin } from "./checkout-fixture.mjs";

export const shopURL = origin + "/private/marketplace";

export async function marketFixture(t, { passkey = false } = {}) {
  const f = await checkoutFixture(t, { passkey, interval: 1 });
  const { owner, buyer, catalog, registry, accounts, names, env, actors, policy, ledger, state } = f;
  const { genesis, proof, claim } = await names.primary("u-" + owner.id);
  await names.primary("u-" + buyer.id);
  const gear = graphRecord({ schema: "test.gear/v1", title: "Maple coat" });
  const terms = graphRecord({ schema: "test.terms/v1", grant: "use" });
  const library = new Catalog(catalog.sql, []);
  const unit = ledger.unit;
  // Nonzero test rates prove the itemized outputs. No operator defaults change.
  env.LEDGER_UNITS[unit] = { ...env.LEDGER_UNITS[unit], fees: { bps: 1000, flat: "1" } };
  const config = {
    authority: names, catalog: library, registry,
    ceiling: id => id === owner.id || (id === buyer.id && !state.hidden) ? "internal" : "public",
    readable: (id, who) => who && !state.removed && {
      ...[gear, terms].find(item => item.id === id), classification: "internal" },
    provisional: () => policy,
    commerce: row => row.purpose === "gear" && row.objects[0] === gear.id,
  };
  const listings = new MarketListings(catalog, config);
  const seller = async (domain, record) => ({ record, signature: await sign(owner.key, domain, record) });
  const at = Date.now(), valid_until = at + 180_000;
  const fields = { namespace: genesis.id, seller: owner.id, unit, amount: "10", at, valid_until };
  async function list(nonce, title = "Maple coat") {
    return listings.publish(await seller("market-listing", { ...fields, era: proof.id, title, nonce,
      objects: [gear.id], good: null, terms: terms.id, purpose: "gear",
      fulfilment: "instant-digital", classification: "internal" }));
  }
  const listing = await list("first");
  const propose = async (nonce, amount) => listings.offer(await seller("market-offer", {
    ...fields, listing: listing.id, actor: owner.id, buyer: buyer.id, nonce, amount }));
  const offer = await propose("sell", fields.amount);
  async function cancelOrder(orders, order) {
    return orders.commit(await seller("market-order", {
      order: order.id, previous: order.head, action: "cancel", actor: owner.id,
      evidence: order.terms, at: Date.now() }));
  }
  function shop() {
    const source = new MarketListings(catalog, config);
    const market = marketHost(catalog, { env, actor: name => actors.get(name), operator: owner.id,
      sign(domain, body) {
        if (domain === "market-order" && state.interruptMarket === body.action) {
          state.interruptMarket = null;
          throw Error("interrupted order event");
        }
        return sign(owner.key, domain, body);
      },
      active: order => source.active(order),
      eligible: grant => grant.object === gear.id && !state.hidden && !state.removed });
    env.MARKET_ORDERS = market.orders;
    state.entitlements = market.grants.entitlements;
    const endpoint = privateMarket({ env, market, listings: source, accounts, origin,
      walletFor: id => id === (passkey ? state.registered : f.publisher) && state.wallet });
    return { ...market, fetch: endpoint.fetch };
  }
  return { ...f, list, propose, listings, listing, seller, proposal: offer, gear, shop, cancelOrder,
    home: claim.event.home };
}
