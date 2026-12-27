// Registry and purchase-service authority stay outside the balance sheet.
// Only the trusted host supplies these synchronous, read-only projections.
// They are re-read inside the ledger's final SQLite transaction.
import { reversalPlan } from "./provisional-reversal.mjs";
import { acceptProvisional, isProvisionalPolicy } from "./provisional-policy.mjs";
import { publicKey, requireLedger } from "./stage.mjs";

const graph = id => typeof id === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(id);
function check(ok) { requireLedger(ok, "provisional-policy"); }

export function provisionalService(env, unit, policy) {
  const directory = env.PROVISIONAL_UNITS;
  const present = Object.hasOwn(directory ?? {}, unit);
  if (!present && !Object.hasOwn(policy, "provisional_policy")) return null;
  const service = present && directory[unit], rule = service?.policy;
  check(isProvisionalPolicy(rule) && rule.id === policy.provisional_policy &&
    rule.provisional === unit && rule.owner === policy.issuer && policy.transferable === false &&
    Object.hasOwn(env.LEDGER_UNITS, rule.currency) && env.LEDGER_UNITS[rule.currency].issuer === rule.owner &&
    !Object.hasOwn(env.LEDGER_UNITS[rule.currency], "provisional_policy"));
  return service;
}

function confirm(test, op, intent) {
  let accepted = false;
  try { accepted = test(structuredClone(op), structuredClone(intent)) === true; } catch {}
  check(accepted);
}

export function checkProvisionalCall(env, unit, policy, op, intent) {
  const service = provisionalService(env, unit, policy);
  if (!service) {
    check(op.kind !== "purchase-issuance");
    return;
  }
  const { kind, to, purpose } = op;
  check(kind === "charge" && op.actor.signer === to);
  const app = policy.bindings?.[to]?.app;
  check(graph(app));
  acceptProvisional(service.policy, { kind, to, app, purpose });
  // Text in an app request is never evidence that a payment buys gear.
  // Require the exact intent's trusted listing or service authorization.
  confirm(service.commerce, op, intent);
}

export function provisionalAdmission(ledger, policy, intent, ticket, market) {
  const { env, unit } = ledger;
  let plan, trustedIndex;
  const validate = () => {
    const service = provisionalService(env, unit, policy);
    if (!service) {
      check(!intent.ops.some(op => op.kind === "purchase-issuance" ||
        op.purchase_id !== undefined || op.issuance !== undefined));
      return;
    }
    if (market) {
      check(intent.ops.length === 1 && (market.escrow || intent.ops[0].kind === "marketplace-order") && market.current());
      acceptProvisional(service.policy, { kind: "purchase", to: market.record.seller, purpose: market.record.purpose });
      return;
    }
    // Only an authenticated internal exchange ticket can enter here.
    // The live host has already matched both parties and the exact
    // purchase at prepare, or an irrevocable signed decision on delivery.
    if (ticket?.converting) {
      check(intent.ops.length === 1 && ["hold", "refund", "conversion"].includes(intent.ops[0].kind));
      return;
    }
    if (intent.ops.some(op => op.kind === "revocation")) {
      const result = reversalPlan(ledger, policy, intent, service);
      check(!trustedIndex || (trustedIndex === service.trace && plan.reversal_at === result.reversal_at));
      trustedIndex = service.trace;
      plan = result;
      return;
    }
    for (const op of intent.ops) {
      if (op.kind === "purchase-issuance") {
        check(intent.ops.length === 1 && op.from === "issuance" && publicKey(op.to) &&
          graph(op.purchase_id) && op.policy_id === service.policy.id &&
          typeof op.method === "string" && Object.hasOwn(service.policy.windows, op.method) &&
          !env.APP_BINDINGS?.byKey(op.to) && !Object.hasOwn(policy.apps ?? {}, op.to));
        confirm(service.confirmed, op, intent);
        // A second submission ID cannot mint against the same purchase.
        // The index refers only to immutable signed transaction records.
        requireLedger(!ledger.read(`SELECT 1 FROM ledger_tx
          WHERE json_extract(data,'$.status')='settled'
            AND json_extract(data,'$.ops[0].kind')='purchase-issuance'
            AND json_extract(data,'$.ops[0].purchase_id')=?`, op.purchase_id), "duplicate-purchase");
      } else if (op.kind !== "freeze") checkProvisionalCall(env, unit, policy, op, intent);
    }
  };
  validate();
  return { plan, current() {
    try { validate(); return true; } catch { return false; }
  } };
}
