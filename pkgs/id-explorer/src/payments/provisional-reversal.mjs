// A method reversal targets signed purchase evidence. No per-account
// inventory, per-balance clock or provider reference enters the ledger.
import { isIssuanceTrace } from "./issuance-trace.mjs";
import { provisionalWindow } from "./provisional-policy.mjs";
import { commitment } from "./signing.mjs";
import { publicKey, requireLedger } from "./stage.mjs";

function requireTrace(ok) { requireLedger(ok, "bad-reversal-trace"); }

// A plan is for exactly one journal head. Large cascades can only take
// another step after publishing the preceding step and rebuilding the
// verified index. An incomplete batch may never select favored accounts.
export function reversalOps(index, purchase_id, policy, freeze = () => undefined) {
  requireTrace(isIssuanceTrace(index) && index.operator === policy.operator &&
    policy.authority === index.authority && policy.revocation === "operator" &&
    index.byPurchase(purchase_id));
  const plan = index.plan(purchase_id);
  requireTrace(plan.held.length === 0 && plan.balances.length > 0);
  const actor = { mode: "direct", signer: policy.operator, principal: policy.operator,
    admin_id: policy.admin_id ?? policy.operator, capability_id: policy.operator_capability };
  return plan.balances.slice(0, 64).map(({ account, amount }) => {
    requireTrace(publicKey(account) || account === "fees");
    const freeze_id = freeze(account);
    return { kind: "revocation", actor, from: account, to: "revoked", amount,
      rationale: "purchase-reversal", purchase_id, issuance: plan.issuance,
      ...(freeze_id && { freeze_id }) };
  });
}

// A signed final disposition can occur after the method window expires.
// Only a durable, issuance-bound provider observation can extend execution.
// A legacy projection without this pin must finish within the live window.
export function verifiedReturnTime(service, issued, now) {
  requireTrace(issued?.policy_id === service.policy.id);
  let at, confirmed = false;
  try {
    const { purchase_id, recording } = issued;
    if (service.reversalTime !== undefined) at = service.reversalTime(purchase_id, recording);
    confirmed = service.reversed(purchase_id, recording) === true;
  } catch {}
  requireTrace(confirmed && (service.reversalTime === undefined || Number.isSafeInteger(at)) &&
    (at === undefined || at <= now) && provisionalWindow(service.policy, issued.method, issued.at, at ?? now).reversible);
  return at;
}

export function reversalPlan(ledger, policy, intent, service) {
  const index = service.trace;
  const { purchase_id } = intent.ops[0], { count, tip } = ledger.tip();
  requireTrace(isIssuanceTrace(index) && index.unit === ledger.unit &&
    index.trueUnit === service.policy.currency && index.count === count && index.tip === tip &&
    policy.operator === service.policy.owner);
  const issued = index.byPurchase(purchase_id);
  const reversal_at = verifiedReturnTime(service, issued, Date.now());
  const expected = reversalOps(index, purchase_id, policy, id => ledger.account(id).frozen_by);
  requireTrace(commitment("reversal-ops", expected) === commitment("reversal-ops", intent.ops));
  const plan = index.plan(purchase_id);
  return reversal_at === undefined ? plan : Object.freeze({ ...plan, reversal_at });
}
