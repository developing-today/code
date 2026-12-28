// #32539. Private catalog checkout for seller-authored instant offers.
// The catalog retains listing classification and all payment authority.
// A guest, a switched identity or a supplied account cannot choose a buyer.
import { graphId } from "./evidence.mjs";
import { feeFor } from "./market-orders.mjs";
import { registeredPolicy } from "./registered-unit.mjs";
import { walletReply, walletRequests } from "./private-wallet.mjs";
import { requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "market-unavailable");
const fields = (input, names) => check(input && Object.keys(input).length === names.length &&
  names.every(name => Object.hasOwn(input, name)));

export function privateMarket({ env, market, listings, accounts, origin, walletFor, now = Date.now }) {
  const authenticate = walletRequests({ origin, accounts, walletFor }, "/private/marketplace");
  const { orders, grants } = market;
  const pages = new Map();
  async function page({ session, buyer, input }) {
    fields(input, ["query", "namespace", "cursor"]);
    const { query, namespace, cursor } = input;
    const prior = cursor === null ? null : pages.get(cursor);
    check(cursor === null || prior?.session === session);
    const result = await listings.page(buyer, { query, namespace, after: prior?.after ?? null, limit: 12 });
    if (prior) pages.delete(cursor);
    const next = result.next && crypto.randomUUID();
    if (next) {
      if (pages.size >= 128) pages.delete(pages.keys().next().value);
      pages.set(next, { session, after: result.next });
    }
    // This checkout issues entitlements. A currency listing requires
    // the paired exchange service and signatures over both legs.
    return { listings: result.listings.filter(item => item.record.purpose !== "currency"), next };
  }

  async function review(id, buyer) {
    const offer = await listings.forBuyer(id, buyer);
    const { listing, record } = offer;
    check(listing.record.fulfilment === "instant-digital");
    const proof = await listings.provenance(id, buyer);
    const policy = registeredPolicy(env, record.unit, true);
    const order = orders.byOffer(offer.id);
    const accepted = order && JSON.parse(new TextDecoder().decode(orders.provenance(order.id).bytes)).acceptance;
    const fees = accepted?.record.fees ?? policy.fees;
    check(offer.current() && (!order || order.buyer === buyer));
    const acceptance = accepted ?? { record: { offer: offer.id, actor: buyer,
      nonce: crypto.randomUUID(), at: now(), fees: { bps: fees.bps, flat: fees.flat } } };
    return { offer, proof: JSON.parse(new TextDecoder().decode(proof.bytes)), acceptance,
      order: order?.id ?? null, fee: feeFor(record.amount, fees), currency_id: policy.currency_id };
  }

  async function accept(input, buyer, current) {
    fields(input, ["listing", "acceptance"]);
    const offer = await listings.forBuyer(input.listing, buyer);
    check(offer.listing.record.fulfilment === "instant-digital" &&
      input.acceptance.record.actor === buyer && current());
    const order = await orders.open(offer, input.acceptance, current);
    return { order: order.id };
  }

  function owned(id, buyer) {
    check(graphId(id));
    const order = orders.head(id);
    check(order?.buyer === buyer && order.fulfilment === "instant-digital");
    return order;
  }

  async function receipt(id, buyer) {
    const order = owned(id, buyer);
    check(await orders.verify(id));
    const listing = await listings.history(order.listing_id, buyer);
    check(orders.current(order) && listing.id === order.listing_id);
    const tx_id = ["open", "funded", "delivered"].includes(order.state) ?
      market.posted(order) : order.settlement;
    return { order: id, listing: listing.id, state: order.state, tx_id, objects: order.objects };
  }

  async function fetch(request) {
    try {
      const context = await authenticate(request);
      const { buyer, current, action, input } = context;
      check(env.MARKET_ORDERS === orders);
      let result;
      switch (action) {
        case "catalog": result = await page(context); break;
        case "review": result = await review(input, buyer); break;
        case "accept": result = await accept(input, buyer, current); break;
        case "pay": {
          fields(input, ["order", "nonce", "signature"]);
          const order = owned(input.order, buyer);
          await market.checkout(order.id, { nonce: input.nonce, signature: input.signature }, current);
          result = await receipt(order.id, buyer);
          break;
        }
        case "receipt": result = await receipt(input, buyer); break;
        case "recover": {
          fields(input, ["order", "tx_id"]);
          const { order, tx_id } = input;
          const prior = await receipt(order, buyer);
          check(graphId(tx_id) && prior.tx_id === tx_id && current());
          await market.recover(order, tx_id, current);
          result = await receipt(order, buyer);
          check(result.state === "completed" && result.tx_id === tx_id);
          break;
        }
        case "access": {
          fields(input, ["order", "object"]);
          const order = owned(input.order, buyer);
          const i = order.objects.indexOf(input.object);
          check(i >= 0 && order.state === "completed");
          await listings.history(order.listing_id, buyer);
          const grant = grants.ids(order.id)[i];
          check(graphId(grant) && await grants.authorize(grant, { buyer, object: input.object, operation: "use" }));
          result = { grant, object: input.object };
          break;
        }
        default: check(false);
      }
      check(env.MARKET_ORDERS === orders && current());
      return walletReply(result);
    } catch {
      return walletReply({ error: "market-unavailable" }, 403);
    }
  }
  return Object.freeze({ fetch });
}
