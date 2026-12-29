// Private host only. The return URL carries a purchase ID, never an
// approval or outcome. The wallet restores the original signed terms
// before the user can explicitly return to a pending checkout.
import { commitment } from "./signing.mjs";
import { showPurchase } from "../../player/isolation/purchase-view.mjs";

const check = ok => { if (!ok) throw Error("purchase-unavailable"); };

export async function mountPrivateCheckout(region, {
  buyer, method, offer, purchase, signal, approve, current, balances = false, exchange,
}) {
  const view = region.ownerDocument.defaultView;
  check(view === view.top && view.location.protocol === "https:" && !signal.aborted &&
    (offer === undefined) !== (purchase === undefined));
  const endpoint = new URL("/private/purchases", view.location.origin);
  async function request(action, input) {
    const response = await view.fetch(endpoint, {
      method: "POST", mode: "same-origin", credentials: "same-origin", cache: "no-store",
      redirect: "error", referrerPolicy: "origin", signal,
      headers: { "content-type": "application/json" }, body: JSON.stringify({ action, input }),
    });
    check(response.status === 200 && !response.redirected && !signal.aborted);
    return response.json();
  }
  const service = Object.freeze({
    quote: query => request("quote", query),
    status: id => request("status", id),
    start: signed => request("start", signed),
    returned: id => request("returned", id),
    ...(typeof exchange?.approve === "function" && {
      exchangeReview: id => request("exchange-review", id),
      exchangeAccept: input => request("exchange-accept", input),
    }),
    ...(balances === true && { balances: () => request("balances", buyer) }),
  });
  const { id, label, origin } = method;
  const query = offer && { buyer, method: id, sku: offer.sku, idempotency_key: offer.idempotency_key,
    valid_until: offer.valid_until };
  const record = query ? await service.quote(query) : await request("review", purchase);
  check(!signal.aborted && record?.buyer === buyer && record.method === id &&
    (query ? Object.keys(query).every(name => record[name] === query[name]) :
      commitment("purchase-intent", record) === purchase));
  return showPurchase(region, { record, buyer, signal, approve, current, service, exchange,
    method: { id, label, origin, async validatesURL(url, purchaseId) {
      return await request("destination", purchaseId) === url;
    } } });
}
