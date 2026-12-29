// #32539 private reference driver. Each unit owns the unique signed
// settlement pointer. Order history and delivery can therefore catch up
// after a lost reply without taking another payment from the buyer.
import { appMarketplace } from "./app-marketplace.mjs";
import { entitlementRevoked } from "./entitlement-revocations.mjs";
import { cloudflareLedger } from "./ledger-core.mjs";
import { MarketEntitlements } from "./market-entitlements.mjs";
import { MarketOrders } from "./market-orders.mjs";
import { marketIntent, marketReceipt } from "./market-payment.mjs";
import { registeredPolicy } from "./registered-unit.mjs";
import { verifies } from "./signing.mjs";
import { requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "market-settlement-unavailable");

export function marketHost(storage, { env, actor, operator, sign, active, eligible, now = Date.now }) {
  const book = unit => {
    const participant = actor(unit);
    check(participant.env === env && participant.ctx.id.toString() === env.LEDGER.idFromName(unit).toString());
    return participant;
  };
  const receipt = order => marketReceipt(book(order.unit), order);
  function authorize(order, event) {
    if (order.fulfilment !== "instant-digital") return env.MARKET_ESCROW?.authorize(order, event) === true;
    const tx = receipt(order);
    if (event.action === "cancel") return tx === null;
    if (!tx || tx.market.buyer !== order.buyer || tx.market.seller !== order.seller ||
        tx.market.amount !== order.amount || tx.market.fee !== order.fee ||
        tx.at < order.at || tx.at >= order.valid_until || event.actor !== operator) return false;
    if (event.action === "fund") return event.evidence === tx.tx_id && event.at === tx.at;
    if (event.action === "deliver") {
      const graph = grants.delivery(event.evidence);
      if (!graph || order.funding !== tx.tx_id) return false;
      const { record } = JSON.parse(new TextDecoder().decode(graph.bytes));
      return record.order === order.id && record.tx_id === tx.tx_id;
    }
    return event.action === "complete" && event.evidence === tx.tx_id && order.funding === tx.tx_id;
  }
  // The reference actor calls canFund both on admission and in the
  // same synchronous turn as settlement. A logout while signing must
  // withdraw only this wallet's still-unposted order.
  const sessions = new Map();
  const available = order => active(order) === true &&
    (!sessions.has(order.id) || sessions.get(order.id)() === true);
  const orders = new MarketOrders(storage, { operator, now, active: available, authorize, fees(unit) {
    const policy = registeredPolicy(env, unit, true);
    check(policy.operator === operator && policy.currency_id);
    return policy.fees;
  } });
  function caseFor(id) {
    const service = env.MARKET_CASES;
    if (service) {
      check(service.orders === orders && env.CASE_ROUTING === service.routes);
      return service.cases.snapshot(id);
    }
    // On restart a missing private case host cannot clear durable stops.
    const sql = (q, ...args) => storage.sql.exec(q, ...args).toArray();
    if (sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='order_case_events'").length)
      check(!sql("SELECT 1 FROM order_case_events WHERE order_id=? LIMIT 1", id).length);
    return null;
  }
  const grants = new MarketEntitlements(storage, { orders, registry: env.CURRENCY_REGISTRY, operator, sign,
    eligible(record) {
      const stop = caseFor(record.order);
      if (stop?.blocked && stop.instant && (!stop.final || stop.decision?.refund !== "0")) return false;
      return eligible(record) === true;
    },
    authority: unit => registeredPolicy(env, unit).authority,
    escrow: unit => env.MARKET_ESCROW?.audit(unit),
    lookup: (unit, id) => cloudflareLedger(env, unit).verify(id),
    revoked: (unit, id) => entitlementRevoked(book(unit), id) });
  const pending = new Map();
  async function advance(order, action, evidence, at) {
    const record = Object.freeze({ order: order.id, previous: order.head, action, actor: operator, evidence, at });
    const signature = await sign("market-order", record);
    return orders.commit({ record, signature });
  }
  async function settle(id, proof, current) {
    const order = orders.head(id);
    check(env.MARKET_ORDERS === orders && order?.fulfilment === "instant-digital");
    const ledger = cloudflareLedger(env, order.unit);
    if (!receipt(order)) {
      check(orders.canFund(order));
      const { nonce, signature } = proof ?? {};
      const intent = marketIntent(order, nonce);
      check(await verifies(order.buyer, signature, "intent", intent) && current() === true);
      sessions.set(id, current);
      try {
        const tx = await ledger.submit({ intent, signatures: [{ signer: order.buyer, signature }] });
        check(tx.status === "settled" && receipt(order)?.tx_id === tx.tx_id);
      } finally { sessions.delete(id); }
    }
    return deliver(order);
  }
  // A settlement can survive a lost reply before the first order event.
  // This lookup never submits a debit or infers payment from order state.
  function posted(order) {
    check(env.MARKET_ORDERS === orders && orders.current(order) && order.fulfilment === "instant-digital");
    const tx = receipt(order);
    if (!tx) {
      check(order.state === "open");
      return null;
    }
    check(!tx.reversed_by && tx.market.buyer === order.buyer && tx.market.seller === order.seller &&
      tx.market.amount === order.amount && tx.market.fee === order.fee &&
      tx.at >= order.at && tx.at < order.valid_until && (!order.funding || order.funding === tx.tx_id));
    return tx.tx_id;
  }
  async function deliver(order) {
    const ledger = cloudflareLedger(env, order.unit);
    const tx = receipt(order);
    check(tx && !tx.reversed_by);
    if (order.state === "open") order = await advance(order, "fund", tx.tx_id, tx.at);
    if (order.state === "funded") {
      await ledger.checkpoint();
      const delivery = await grants.issue(order.id);
      order = await advance(order, "deliver", delivery, now());
    }
    if (order.state === "delivered") order = await advance(order, "complete", tx.tx_id, now());
    check(order.state === "completed" && order.settlement === tx.tx_id);
    return order;
  }
  async function sequence(id, run) {
    const result = (pending.get(id) ?? Promise.resolve()).then(run, run);
    pending.set(id, result);
    try { return await result; }
    finally { if (pending.get(id) === result) pending.delete(id); }
  }
  function checkout(id, proof, current = () => true) {
    const copy = proof && structuredClone(proof);
    return sequence(id, () => settle(id, copy, current));
  }
  // Recheck inside the same per-order lane as checkout. There is no
  // path from here to payment submission, even when no receipt exists.
  function recover(id, tx_id, current) {
    return sequence(id, () => {
      const order = orders.head(id);
      check(tx_id && posted(order) === tx_id && current() === true);
      return deliver(order);
    });
  }
  const marketplace = orderFor => appMarketplace({ env, orders, sequence, receipt, deliver }, orderFor);
  return Object.freeze({ orders, grants, checkout, posted, recover, caseFor, marketplace });
}
