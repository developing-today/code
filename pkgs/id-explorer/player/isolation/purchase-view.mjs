// Private authenticated host only. Guests never get the signing callback,
// the method's routing policy or a way to select a navigation target.
import { ownerHoldIntent, reviewedOrder } from "../../src/payments/owner-wallet-intent.mjs";
import { commitment, verifies } from "../../src/payments/signing.mjs";
import { amountOf, identifier, publicKey } from "../../src/payments/stage.mjs";

export const PURCHASE_NOTICE = "These tokens have no monetary value. No withdrawal is available. Tokens are revocable.";

const mounted = new WeakMap();
const graph = id => typeof id === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(id);
const label = s => typeof s === "string" && s.length && s.length <= 128 && s === s.trim() &&
  !/[\p{Cc}\p{Cf}\p{Cs}\p{Zl}\p{Zp}]/u.test(s);
const check = ok => { if (!ok) throw Error("purchase-unavailable"); };

function terms(input, buyer, method) {
  const keys = ["unit", "method", "sku", "buyer", "amount", "price", "minor_units", "currency", "label",
    "policy_id", "notice", "idempotency_key", "valid_until"];
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === keys.length);
  const r = Object.fromEntries(keys.map(key => {
    const d = Object.getOwnPropertyDescriptor(input, key);
    check(d?.enumerable && Object.hasOwn(d, "value"));
    return [key, d.value];
  }));
  check(identifier(r.unit) && identifier(r.method) && r.method === method && identifier(r.sku) &&
    publicKey(buyer) && r.buyer === buyer && r.notice === PURCHASE_NOTICE && label(r.label) &&
    Number.isInteger(r.minor_units) && r.minor_units >= 0 && r.minor_units <= 6 &&
    typeof r.currency === "string" && /^[A-Z]{3}$/.test(r.currency) && graph(r.policy_id) &&
    identifier(r.idempotency_key) && Number.isSafeInteger(r.valid_until) &&
    r.valid_until > 0 && r.valid_until <= 8_640_000_000_000_000);
  amountOf(r.amount);
  amountOf(r.price);
  return Object.freeze(r);
}

function price({ price, minor_units, currency }) {
  const digits = price.padStart(minor_units + 1, "0");
  return currency + " " + (minor_units ?
    digits.slice(0, -minor_units) + "." + digits.slice(-minor_units) : digits);
}

async function destination(url, origin, validatesURL, id) {
  check(typeof url === "string" && url.length <= 4096 && !/[\\#\s\p{Cc}\p{Cf}]/u.test(url));
  const parsed = new URL(url);
  check(parsed.protocol === "https:" && parsed.origin === origin && parsed.href === url &&
    !parsed.username && !parsed.password && await validatesURL(url, id) === true);
  return parsed.href;
}

const messages = Object.freeze({
  pending: "Waiting for the payment method to confirm. No tokens have been issued yet.",
  confirmed: "Payment confirmed. Issuance is pending.",
  issued: "Purchase complete. The provisional currency was issued.",
  reversing: "The payment method reversed the purchase. Revocation is in progress.",
  reversed: "The purchase reversal is complete.",
  failed: "This purchase failed.",
});
const next = {
  pending: ["confirmed", "issued", "reversing", "reversed", "failed"],
  confirmed: ["issued", "reversing", "reversed", "failed"],
  issued: ["reversing", "reversed"], reversing: ["reversed"], reversed: [], failed: [],
};

// current(id) checks the live authenticated wallet and selected purchase.
// The service rechecks the trusted catalog before starting hosted checkout.
// Reuse this exact signed intent after a reload. A retry never creates a new
// idempotency key. Only a service receipt may say a payment was confirmed.
export function showPurchase(region, {
  record: input, buyer, signal, method, service, current, approve, exchange, now = Date.now,
}) {
  mounted.get(region)?.();
  const doc = region.ownerDocument;
  check(doc.defaultView && doc.defaultView === doc.defaultView.top && region !== doc.body &&
    doc.body?.contains(region) && region.isConnected && signal instanceof AbortSignal && !signal.aborted &&
    typeof current === "function" && typeof approve === "function" && typeof now === "function");
  const { id: methodId, label: methodLabel, origin } = method;
  const validatesURL = method.validatesURL.bind(method);
  check(label(methodLabel) && typeof origin === "string" && new URL(origin).origin === origin &&
    new URL(origin).protocol === "https:");
  const record = terms(input, buyer, methodId);
  const id = commitment("purchase-intent", record);
  const query = Object.freeze({ buyer, method: methodId, sku: record.sku, idempotency_key: record.idempotency_key,
    valid_until: record.valid_until });
  check(current(id) === true);

  function add(parent, tag, text) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    parent.append(node);
    return node;
  }
  const panel = doc.createElement("section");
  panel.setAttribute("aria-label", "Token purchase");
  panel.style.overflowWrap = "anywhere";
  const review = add(panel, "div");
  add(review, "h2", "Review token purchase");
  const facts = add(review, "dl");
  function fact(name, value) {
    add(facts, "dt", name);
    add(add(facts, "dd"), "bdi", value);
  }
  fact("Provisional currency", record.amount + " " + record.label + " (" + record.unit + ")");
  fact("Purchase price", price(record));
  fact("Payment method", methodLabel + " (" + methodId + ")");
  fact("Offer expires", new Date(record.valid_until).toISOString());
  fact("Buyer", buyer);
  const notice = add(add(review, "p"), "strong", PURCHASE_NOTICE);
  add(review, "p", "Payment details are entered only on " + origin + ".");
  const original = review.textContent;
  const heading = add(panel, "h3", "Purchase receipt");
  const status = add(panel, "p");
  status.setAttribute("role", "status");
  const details = add(panel, "div");
  const controls = add(panel, "div");
  let epoch = 0, timer, receipt, attempt;

  function close() {
    ++epoch;
    clearTimeout(timer);
    attempt?.abort();
    signal.removeEventListener("abort", close);
    doc.removeEventListener("visibilitychange", visibility);
    if (mounted.get(region) === close) mounted.delete(region);
    panel.remove();
  }

  function live(ticket) {
    if (ticket !== epoch || mounted.get(region) !== close) return false;
    try {
      if (!signal.aborted && panel.parentNode === region && region.isConnected &&
          doc.body.contains(region) && current(id) === true) return doc.visibilityState === "visible";
    } catch { /* Missing host trust retires the view. */ }
    close();
    return false;
  }

  function payable() {
    const at = now();
    return Number.isSafeInteger(at) && at >= 0 && at < record.valid_until &&
      review.parentNode === panel && review.textContent === original && notice.textContent === PURCHASE_NOTICE &&
      review.contains(notice) && notice.checkVisibility({ visibilityProperty: true, opacityProperty: true });
  }

  function button(text, action) {
    const node = add(controls, "button", text);
    node.type = "button";
    node.onclick = event => {
      if (!event.isTrusted || node.disabled || node.parentNode !== controls || !live(epoch)) return;
      node.disabled = true;
      void run(action);
    };
  }

  function draw(message, url) {
    clearTimeout(timer);
    controls.replaceChildren();
    details.replaceChildren();
    heading.hidden = !receipt;
    if (receipt) {
      add(details, "p", "Purchase ID " + id);
      if (receipt.tx_id) add(details, "p", "Issuance transaction " + receipt.tx_id);
      if (receipt.reversal_tx_id) add(details, "p", "Reversal transaction " + receipt.reversal_tx_id);
    }
    status.textContent = message ?? (receipt ? messages[receipt.status] : "Review the terms before continuing.");
    if (!message && (!receipt || receipt.status === "pending")) {
      if (payable()) {
        if (url) button("Open " + methodLabel + " checkout", { url });
        else button(receipt ? "Resume checkout" : "Accept terms and continue", "start");
        timer = setTimeout(() => draw(), Math.max(1, Math.min(record.valid_until - now(), 2_147_483_647)));
      } else {
        add(details, "p", "This offer is unavailable. Review a current offer before paying.");
      }
    }
    if (!message && receipt?.status === "pending" && payable()) button("I returned from " + methodLabel, "return");
    if (receipt?.status === "issued" && exchange && service.exchangeReview)
      button("Review currency exchange", "exchange");
    button("Refresh receipt", "refresh");
    if (typeof service.balances === "function") button("View wallet balances", "balances");
  }

  function showExchange(offer) {
    if (offer.state === "unavailable") {
      status.textContent = "This purchase is not available for exchange.";
      return;
    }
    const terms = reviewedOrder(offer, record, exchange.policy);
    check(label(offer.currencyLabel));
    const summary = add(details, "section");
    summary.setAttribute("aria-label", "Currency exchange");
    add(summary, "h3", "Currency exchange");
    add(summary, "p", "You give " + terms.take.amount + " " + record.label + " (" + terms.take.unit + ").");
    add(summary, "p", "You receive " + terms.give.amount + " " + offer.currencyLabel + " (" + terms.give.unit + ").");
    add(summary, "p", "Currency owner " + terms.issuer);
    add(summary, "p", "Order ID " + offer.order_id);
    if (offer.state !== "offered") {
      const messages = { released: "Exchange complete.", refunded: "Exchange refunded.",
        settling: "Exchange in progress. Review again to check the result." };
      check(Object.hasOwn(messages, offer.state));
      status.textContent = messages[offer.state];
      return;
    }
    add(summary, "p", "Exchange offer expires " + new Date(terms.valid_until).toISOString());
    add(summary, "p", "Approval signs this order and the matching reservation in your wallet.");
    status.textContent = "Review the exchange before signing.";
    controls.replaceChildren();
    const visible = summary.textContent;
    const valid = () => summary.parentNode === details && summary.textContent === visible &&
      summary.checkVisibility({ visibilityProperty: true, opacityProperty: true }) &&
      [...summary.children].every(child => child.checkVisibility({ visibilityProperty: true, opacityProperty: true })) &&
      now() < terms.valid_until;
    button("Confirm exchange", { exchange: true, terms, valid, order: offer.order_id });
    button("Keep current balance", "refresh");
  }

  async function confirmExchange(action, ticket) {
    const { terms, order, valid } = action;
    check(receipt?.status === "issued" && live(ticket) && valid());
    const hold = ownerHoldIntent(terms);
    attempt = new AbortController();
    const { buyerSignature, holdSignature } = await exchange.approve(structuredClone(terms),
      structuredClone(hold), attempt.signal);
    if (!live(ticket)) return;
    check(await verifies(buyer, buyerSignature, "currency-exchange", terms) &&
      await verifies(buyer, holdSignature, "intent", hold));
    if (!live(ticket)) return;
    check(valid());
    const result = await service.exchangeAccept({ purchase_id: id, order_id: order, buyerSignature, holdSignature });
    if (!live(ticket)) return;
    check(result.order_id === order && result.state !== "offered");
    draw();
    showExchange(result);
  }

  function showBalances(rows) {
    check(Array.isArray(rows) && rows.length === 2 && rows[0].unit !== rows[1].unit &&
      rows[1].unit === record.unit && rows[1].label === record.label);
    const balances = doc.createElement("dl");
    balances.setAttribute("aria-label", "Wallet balances");
    for (const row of rows) {
      check(identifier(row.unit) && label(row.label) && ["active", "frozen"].includes(row.status));
      amountOf(row.available, true);
      amountOf(row.held, true);
      add(add(balances, "dt"), "bdi", row.label + " (" + row.unit + ")");
      add(balances, "dd", row.available + " available, " + row.held + " held" +
        (row.status === "frozen" ? " (currency frozen)" : ""));
    }
    details.append(balances);
  }

  function accept(row) {
    if (row === null && !receipt) return;
    const { purchase_id, status, tx_id, reversal_tx_id } = row;
    check(purchase_id === id && typeof status === "string" && Object.hasOwn(messages, status) &&
      (!receipt || receipt.status === status || next[receipt.status].includes(status)) &&
      (tx_id == null || graph(tx_id)) && (reversal_tx_id == null || graph(reversal_tx_id)) &&
      (status !== "issued" || graph(tx_id)) && (status !== "reversed" || (graph(tx_id) && graph(reversal_tx_id))) &&
      (!receipt?.tx_id || tx_id === receipt.tx_id) &&
      (!receipt?.reversal_tx_id || reversal_tx_id === receipt.reversal_tx_id));
    receipt = { status, tx_id, reversal_tx_id };
  }

  async function run(action) {
    const ticket = ++epoch;
    clearTimeout(timer);
    controls.replaceChildren();
    if (action.exchange) {
      try { await confirmExchange(action, ticket); }
      catch { if (live(ticket)) draw("Exchange unavailable. Review the order to check its status."); }
      return;
    }
    details.replaceChildren();
    status.textContent = "Checking purchase…";
    if (!live(ticket)) return;
    const payment = !["refresh", "balances", "exchange"].includes(action);
    try {
      if (payment) check(payable());
      const row = await service.status(id, buyer);
      if (!live(ticket)) return;
      accept(row);
      if (action === "exchange") {
        if (receipt?.status !== "issued") return draw();
        const offer = await service.exchangeReview(id);
        if (!live(ticket)) return;
        draw();
        return showExchange(offer);
      }
      if (action === "balances") {
        const balances = await service.balances();
        if (!live(ticket)) return;
        draw();
        return showBalances(balances);
      }
      if (!payment || (receipt && receipt.status !== "pending")) return draw();
      check(commitment("purchase-intent", await service.quote(query)) === id);
      if (!live(ticket)) return;
      check(payable());
      if (action === "return") {
        // A hosted method may capture an approved payment on return.
        // It must see the same unexpired offer as the initial review.
        check(receipt?.status === "pending");
        const result = await service.returned(id, buyer);
        if (!live(ticket)) return;
        accept(result);
        return draw();
      }
      if (action === "start") {
        attempt = new AbortController();
        const signature = await approve(record, attempt.signal);
        if (!live(ticket)) return;
        check(await verifies(buyer, signature, "purchase-intent", record));
        if (!live(ticket)) return;
        check(payable());
        const started = await service.start({ record, signature });
        if (!live(ticket)) return;
        check(started);
        accept(started);
        if (receipt.status !== "pending") return draw();
        check(payable());
        const url = await destination(started.url, origin, validatesURL, id);
        if (!live(ticket)) return;
        check(payable());
        return draw(null, url);
      }
      check(receipt?.status === "pending");
      const url = await destination(action.url, origin, validatesURL, id);
      if (!live(ticket)) return;
      check(payable());
      // A one-shot same-tab handoff. Do not leave a reusable payment link
      // or return token in the wallet DOM, storage or referrer.
      const link = doc.createElement("a");
      link.rel = "noopener noreferrer";
      link.referrerPolicy = "no-referrer";
      link.target = "_self";
      link.href = url;
      status.textContent = "Opening hosted checkout…";
      link.click();
    } catch {
      if (live(ticket)) draw(action === "exchange" ? "Exchange unavailable. Review the order to check its status." :
        action === "balances" ? "Wallet balances unavailable." :
        "Purchase unavailable. Refresh the receipt to check its status.");
    }
  }

  function visibility() {
    if (doc.visibilityState === "visible") {
      if (live(epoch)) void run("refresh");
      return;
    }
    ++epoch;
    attempt?.abort();
    details.replaceChildren();
    clearTimeout(timer);
    controls.replaceChildren();
  }

  mounted.set(region, close);
  region.replaceChildren(panel);
  signal.addEventListener("abort", close, { once: true });
  doc.addEventListener("visibilitychange", visibility);
  heading.hidden = true;
  return Object.freeze({ purchase_id: id, close, ready: run("refresh") });
}
