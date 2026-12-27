// #32905. Reconstruct one proposed refund from the authority's current
// journal and private purchase service. This is a synchronous admission
// check, repeated at commit. Each posting invalidates the old trace.
import { graphId } from "./evidence.mjs";
import { isIssuanceTrace } from "./issuance-trace.mjs";
import { provisionalService } from "./provisional-gate.mjs";
import { provisionalWindow } from "./provisional-policy.mjs";
import { registeredPolicy } from "./registered-unit.mjs";
import { commitment } from "./signing.mjs";
import { amountOf, publicKey, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "escrow-return-unavailable");

function current(book, purchase_id, now) {
  const { env, unit } = book;
  const policy = registeredPolicy(env, unit, true);
  const service = provisionalService(env, unit, policy);
  const trace = service?.trace;
  check(graphId(purchase_id) && isIssuanceTrace(trace) && graphId(policy.currency_id) &&
    policy.operator === service.policy.owner && policy.revocation === "operator" &&
    trace.unit === unit && trace.trueUnit === service.policy.currency &&
    trace.operator === policy.operator && trace.authority === policy.authority);
  const issued = trace.byPurchase(purchase_id);
  check(issued?.policy_id === service.policy.id && graphId(issued.recording) &&
    provisionalWindow(service.policy, issued.method, issued.at, now).reversible);
  const plan = trace.plan(purchase_id);
  check(plan.issuance === issued.recording && plan.exchanged === "0");
  let confirmed = false;
  try { confirmed = service.reversed(purchase_id, issued.recording) === true; } catch {}
  const { tip, count } = book.tip();
  check(confirmed && trace === service.trace && trace.tip === tip && trace.count === count);
  return { book, plan, policy, checkpoint: trace.checkpoint };
}

// Tie the physical hold to the exact order terms and signed funding
// receipt. Only this lane can refund a market order. Neither an ordinary
// reservation nor a pending owner exchange is a market escrow.
function forHold({ book, plan, policy, checkpoint }, { account, hold_id, amount: exposure }) {
  const hold = book.hold(hold_id);
  check(hold?.state === "open" && hold.hold_id === hold_id && hold.custodian === "escrow" &&
    !hold.minted && !hold.purchase_id && graphId(hold.order_id) && graphId(hold.conditions) &&
    hold.owner === account && publicKey(account) && publicKey(hold.beneficiary) && account !== hold.beneficiary &&
    amountOf(exposure) <= amountOf(hold.remaining));
  const { order_id: order, conditions: agreement } = hold;
  const saved = book.load("order-escrow:" + order);
  check(saved?.agreement === agreement && graphId(saved.funding) &&
    Array.isArray(saved.settled) && saved.settled.length <= 65);
  function receipt(tx_id) {
    const tx = book.transaction(tx_id);
    check(tx?.tx_id === tx_id && tx.status === "settled" && !tx.reversed_by && tx.unit === book.unit &&
      tx.authority === policy.authority && tx.currency_id === policy.currency_id &&
      tx.market?.order === order && tx.market.buyer === account && tx.market.seller === hold.beneficiary &&
      tx.market.amount === hold.amount && tx.escrow?.hold_id === hold_id && tx.escrow.agreement === agreement &&
      tx.escrow.expires === hold.expires && tx.escrow.on_expiry === hold.on_expiry &&
      graphId(tx.escrow.terms) && commitment("escrow-agreement", { order, terms: tx.escrow.terms }) === agreement &&
      hold_id === "escrow-" + agreement.split(".").at(-1) && tx.ops.length === 1);
    const [op] = tx.ops;
    check(op.hold_id === hold_id && op.order_id === order && op.from === account &&
      op.to === (op.kind === "refund" ? account : hold.beneficiary));
    return tx;
  }
  const funding = receipt(saved.funding);
  const [op] = funding.ops;
  check(op.kind === "hold" && op.custodian === "escrow" && op.conditions === agreement &&
    op.amount === hold.amount && op.expires === hold.expires && op.on_expiry === hold.on_expiry);
  let outstanding = amountOf(hold.amount);
  const seen = new Set();
  for (const row of saved.settled) {
    check(graphId(row.tx_id) && !seen.has(row.tx_id) && ["release", "refund"].includes(row.kind) &&
      row.reason !== "purchase-reversal");
    seen.add(row.tx_id);
    const tx = receipt(row.tx_id);
    check(tx.ops[0].kind === row.kind && tx.ops[0].amount === row.amount &&
      tx.escrow.milestone === row.milestone && tx.escrow.reason === row.reason && tx.escrow.evidence === row.evidence);
    outstanding -= amountOf(row.amount);
  }
  check(outstanding === amountOf(hold.remaining));
  // A mixed order cannot be fulfilled after its backing is withdrawn.
  // Refund its whole open principal to the original funder. The next
  // verified replay attributes the refund and revokes only this purchase's
  // actual exposure, including any earlier release to the beneficiary.
  return Object.freeze({ order, agreement, hold_id, kind: "refund", amount: hold.remaining,
    milestone: "order-return", reason: "purchase-reversal", evidence: plan.issuance,
    purchase_id: plan.purchase_id, checkpoint, exposure });
}

export function escrowReturns(book, purchase_id, now = Date.now()) {
  const context = current(book, purchase_id, now);
  return Object.freeze(context.plan.held.map(row => forHold(context, row)));
}

export function escrowReturn(book, purchase_id, hold_id, now = Date.now()) {
  const context = current(book, purchase_id, now);
  const row = context.plan.held.find(item => item.hold_id === hold_id);
  check(row);
  return forHold(context, row);
}
