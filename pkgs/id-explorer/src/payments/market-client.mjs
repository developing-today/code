// Mounted only by the trusted, signed-in wallet. There is no game RPC,
// user-supplied origin or capability to sign a generic message.
import { graphId } from "./evidence.mjs";
import { marketIntent } from "./market-payment.mjs";
import { reviewedMarket } from "./market-review.mjs";
import { verifies } from "./signing.mjs";
import { publicKey } from "./stage.mjs";

const mounted = new WeakMap();
const check = ok => { if (!ok) throw Error("market-unavailable"); };

export function mountPrivateMarket(region, { buyer, operator, home, currency, current, signal,
  approve, query = "", namespace = null, order = null }) {
  const doc = region.ownerDocument, view = doc.defaultView;
  check(view === view.top && view.location.protocol === "https:" && publicKey(buyer) &&
    signal instanceof AbortSignal && !signal.aborted && current() === true && region !== doc.body &&
    doc.body.contains(region));
  mounted.get(region)?.();
  const panel = doc.createElement("section");
  panel.setAttribute("aria-label", "Marketplace");
  panel.style.overflowWrap = "anywhere";
  region.replaceChildren(panel);
  const lifetime = new AbortController();
  let busy = false;
  const close = () => {
    signal.removeEventListener("abort", close);
    doc.removeEventListener("visibilitychange", visibility);
    lifetime.abort();
    if (mounted.get(region) === close) mounted.delete(region);
    panel.remove();
  };
  function visibility() {
    if (doc.visibilityState !== "visible") close();
  }
  mounted.set(region, close);
  doc.addEventListener("visibilitychange", visibility);
  signal.addEventListener("abort", close, { once: true });
  function live() {
    return !lifetime.signal.aborted && doc.visibilityState === "visible" && panel.isConnected &&
      panel.parentNode === region && current() === true;
  }
  async function call(action, input) {
    check(live());
    const response = await view.fetch("/private/marketplace", {
      method: "POST", mode: "same-origin", credentials: "same-origin", cache: "no-store",
      redirect: "error", referrerPolicy: "origin", signal: lifetime.signal,
      headers: { "content-type": "application/json" }, body: JSON.stringify({ action, input }),
    });
    check(response.ok && !response.redirected);
    const body = await response.json();
    check(live());
    return body;
  }
  function add(tag, text, parent = panel) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    parent.append(node);
    return node;
  }
  function button(title, fn, pending = null) {
    const control = add("button", title);
    control.type = "button";
    control.addEventListener("click", async event => {
      if (!event.isTrusted || busy || !live() || !panel.contains(control)) return;
      busy = control.disabled = true;
      try { await fn(); }
      catch {
        if (!live()) return close();
        panel.replaceChildren();
        add("p", "Marketplace unavailable. Check the current receipt before trying again.");
        if (pending) button("Check purchase status", () => receipt(pending), pending);
        button("Back to catalog", () => catalog());
      } finally { busy = control.disabled = false; }
    });
  }
  async function catalog(cursor = null) {
    const { listings, next } = await call("catalog", { query, namespace, cursor });
    panel.replaceChildren();
    add("h2", "Marketplace");
    for (const { id, record } of listings) {
      if (record.fulfilment !== "instant-digital") continue;
      button("Review " + record.title, () => review(id));
    }
    if (next) button("Next page", () => catalog(next));
    if (!panel.querySelector("button")) add("p", "No matching instant purchases.");
  }
  async function receipt(id, status) {
    const result = status ?? await call("receipt", id);
    check(result.order === id);
    panel.replaceChildren();
    if (result.state === "cancelled") {
      check(result.tx_id === null);
      add("h2", "Order cancelled");
      add("p", "No payment was taken for this order.");
      button("Back to catalog", () => catalog());
      return;
    }
    if (result.state === "open" && result.tx_id === null) {
      add("h2", "Payment not confirmed");
      button("Check purchase status", () => receipt(id), id);
      button("Review offer", () => review(result.listing, id));
      button("Back to catalog", () => catalog());
      return;
    }
    check(graphId(result.tx_id));
    if (["open", "funded", "delivered"].includes(result.state)) {
      add("h2", "Payment received");
      add("p", "Transaction " + result.tx_id);
      add("p", "Delivery is pending. Finishing delivery won't charge you again.");
      button("Finish delivery", async () => {
        const done = await call("recover", { order: id, tx_id: result.tx_id });
        check(done.tx_id === result.tx_id && done.state === "completed");
        return receipt(id, done);
      }, id);
      button("Back to catalog", () => catalog());
      return;
    }
    check(result.state === "completed");
    add("h2", "Purchase complete");
    add("p", "Transaction " + result.tx_id);
    for (const object of result.objects) {
      add("p", "Item " + object);
      const status = add("p", "");
      status.setAttribute("role", "status");
      button("Check item access", async () => {
        status.textContent = "Checking access…";
        try {
          const grant = await call("access", { order: id, object });
          check(grant.object === object && graphId(grant.grant));
          status.textContent = "Available for use. Grant " + grant.grant;
        } catch {
          if (!live()) return close();
          status.textContent = "Item access unavailable.";
        }
      });
    }
    button("Back to catalog", () => catalog());
  }
  async function review(id, expected = null) {
    const quote = await call("review", id);
    const checked = await reviewedMarket(quote, id, { buyer, operator, home, currency });
    const { terms, price, fee, record, order, registered } = checked;
    check(live() && (!expected || order === expected));
    if (order) {
      const status = await call("receipt", order);
      check(status.order === order);
      if (status.state !== "open" || status.tx_id !== null) return receipt(order, status);
    }
    panel.replaceChildren();
    const facts = add("section");
    add("h2", terms.title, facts);
    if (quote.proof.event.underDispute) add("p", "Seller namespace under dispute.", facts);
    add("p", "You pay " + price.amount + " " + registered.label + " (" + price.unit + ").", facts);
    add("p", "Seller receives " + (BigInt(price.amount) - BigInt(fee)) + ". Fee " + fee + ".", facts);
    add("p", "Seller " + terms.seller, facts);
    add("p", "Buyer " + buyer, facts);
    add("p", "Offer expires " + new Date(price.valid_until).toISOString(), facts);
    add("p", "Terms " + terms.terms, facts);
    for (const object of terms.objects) add("p", "Item " + object, facts);
    if (!registered.transferable) add("p", "For use only. Cannot be transferred.", facts);
    add("p", order ? "Confirm to pay for this order." : "Accepting opens an order. Payment requires confirmation.", facts);
    const original = facts.textContent;
    const valid = () => live() && facts.parentNode === panel && facts.textContent === original &&
      [...facts.children].every(node => node.checkVisibility({ visibilityProperty: true, opacityProperty: true })) &&
      Date.now() < price.valid_until;
    async function approval(domain, body) {
      check(valid());
      const signature = await approve(domain, structuredClone(body), lifetime.signal);
      check(await verifies(buyer, signature, domain, body) && valid());
      return signature;
    }
    if (!order) button("Accept offer", async () => {
      const signature = await approval("market-accept", record);
      const opened = await call("accept", { listing: id, acceptance: { record, signature } });
      check(graphId(opened.order));
      return review(id, opened.order);
    });
    else button("Confirm purchase", async () => {
      const nonce = crypto.randomUUID();
      const intent = marketIntent({ id: order, state: "open", buyer, seller: terms.seller, listing: true,
        listing_id: id, fee, unit: price.unit, amount: price.amount, fulfilment: terms.fulfilment,
        valid_until: price.valid_until }, nonce);
      const signature = await approval("intent", intent);
      const paid = await call("pay", { order, nonce, signature });
      check(paid.order === order);
      return receipt(order);
    }, order);
    button("Back to catalog", () => catalog());
  }
  const ready = (order ? receipt(order) : catalog()).catch(error => { close(); throw error; });
  return { ready, close };
}
