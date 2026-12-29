// Rebuild the immutable order from the listing, seller offer and signed
// acceptance. Only a locally reconstructed commitment may enter marketIntent.
import { graphRecord, verifyActionReceipt } from "../namespace-registry.mjs";
import { marketRecord } from "./market-listings.mjs";
import { feeFor, marketOpening } from "./market-orders.mjs";
import { verifies } from "./signing.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "invalid-market-terms");

export async function reviewedMarket(value, id, { buyer, operator, home, currency }, now = Date.now) {
  const { offer, proof, acceptance, order, fee, currency_id } = structuredClone(value);
  const listing = offer.listing, terms = listing.record, price = offer.record;
  const { event } = proof;
  check(publicKey(operator) && marketRecord("listing", listing).id === id && listing.id === id &&
    marketRecord("offer", offer).id === offer.id && price.listing === id &&
    price.buyer === buyer && price.actor === terms.seller && price.seller === terms.seller &&
    price.namespace === terms.namespace && price.unit === terms.unit &&
    terms.fulfilment === "instant-digital" && price.at >= terms.at && price.valid_until <= terms.valid_until &&
    event.action === id && event.chain === terms.era && event.key === terms.seller && event.member === null &&
    event.classification === terms.classification && event.timestamp >= terms.at &&
    await verifyActionReceipt(proof, home) &&
    await verifies(terms.seller, listing.signature, "market-listing", terms) &&
    await verifies(terms.seller, offer.signature, "market-offer", price));
  const registered = currency(price.unit);
  check(registered && registered.id === currency_id && registered.unit === price.unit);
  const { nonce, at, fees } = acceptance.record;
  const record = { offer: offer.id, actor: buyer, nonce, at, fees: { bps: fees.bps, flat: fees.flat } };
  check(identifier(nonce) &&
    acceptance.record.actor === buyer && acceptance.record.offer === offer.id &&
    Number.isSafeInteger(at) && price.at <= at && at < price.valid_until &&
    now() < price.valid_until && fee === feeFor(price.amount, record.fees));
  if (order !== null) {
    const signed = { record, signature: acceptance.signature };
    check(await verifies(buyer, signed.signature, "market-accept", record) &&
      graphRecord(marketOpening(operator, offer, signed)).id === order);
  }
  return { order, terms, price, fee, record, registered };
}
