// #32539. Checkout is a single, specific signed spend. A listing or an
// acceptance alone can neither move the buyer's funds nor mint a grant.
import { activeAppPurchase } from "./app-marketplace.mjs";
import { commitment } from "./signing.mjs";
import { identifier, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "market-order-unavailable");
const slot = id => "market:payment:" + id;

export function marketSubmission(id, nonce) {
  return "market-" + commitment("market-submission", { id, nonce }).split(".").at(-1);
}

export function marketIntent(order, nonce) {
  check(identifier(nonce) && order.fulfilment === "instant-digital" && order.state === "open");
  const { id, unit, buyer, seller, amount, fee, valid_until } = order;
  const actor = { mode: "direct", principal: buyer, signer: buyer };
  return { unit, caller: buyer, idempotency_key: nonce, submission_id: marketSubmission(id, nonce), valid_until,
    ops: [{ kind: "marketplace-order", from: buyer, to: seller, amount, fee, actor, order_id: id,
      ...(order.listing && { listing_id: order.listing_id }) }] };
}

export function marketReceipt(ledger, order) {
  const tx = ledger.load(slot(order.id));
  if (!tx) return null;
  const result = ledger.transaction(tx);
  check(result?.status === "settled" && result.unit === order.unit && result.market?.order === order.id);
  return result;
}

// Called before accepting the caller's nonce, then again synchronously
// when writing the signed outputs. A concurrent cancel or listing removal
// loses the race if and only if the payment is already committed.
export function marketAdmission(ledger, intent, policy) {
  if (intent.ops.some(op => op?.kind !== "marketplace-order" && op?.order_id !== undefined)) {
    check(policy.currency_id && ledger.env.MARKET_ESCROW && intent.ops.length === 1);
    return ledger.env.MARKET_ESCROW.admit(ledger, intent);
  }
  check(!intent.ops.some(op => /^escrow-[a-f0-9]{64}$/.test(op?.hold_id) ||
    (op?.kind !== "marketplace-order" && (op?.listing_id !== undefined ||
      (["release", "refund"].includes(op?.kind) && op?.fee !== undefined)))));
  check(!/^marketesc-[a-f0-9]{64}$/.test(intent.submission_id));
  if (!intent.ops.some(op => op?.kind === "marketplace-order")) {
    check(!/^market-[a-f0-9]{64}$/.test(intent.submission_id));
    return null;
  }
  const orders = ledger.env.MARKET_ORDERS;
  check(orders && intent.ops.length === 1 && policy.currency_id && (policy.transferable || policy.provisional_policy));
  const [op] = intent.ops;
  const order = orders.head(op.order_id);
  check(order && order.unit === ledger.unit && order.buyer !== order.seller);
  const expected = marketIntent(order, intent.idempotency_key);
  if (op.proposal) {
    // The app signs the exact same purchase terms as wallet checkout.
    // A shorter expiration is allowed, never an extension or a new fee.
    check(intent.valid_until <= order.valid_until && order.listing && ledger.env.APP_BINDINGS);
    Object.assign(expected.ops[0], { actor: op.actor, proposal: op.proposal, path: op.path });
    expected.valid_until = intent.valid_until;
  }
  check(commitment("intent", intent) === commitment("intent", expected));
  const current = () => {
    try {
      return ledger.env.MARKET_ORDERS === orders && !ledger.load(slot(order.id)) &&
        orders.canFund(order) === true && Date.now() < intent.valid_until &&
        (!op.proposal || activeAppPurchase(orders, order, intent));
    } catch { return false; }
  };
  check(current());
  const { buyer, seller, amount, fee, fees, purpose } = order;
  const record = { order: order.id, listing: order.listing ? order.listing_id : null, buyer, seller,
    amount, fee, fees, purpose };
  return { record, current, commit: tx => ledger.save(slot(order.id), tx) };
}
