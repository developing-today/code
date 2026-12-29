// Meadowcap restrictions are part of each signed grant. Every ancestor's
// conditions are applied, even when the leaf omits its own conditions.
import { conditionPredicates } from "../../player/isolation/conditions.mjs";
import { amountOf, identifier, LedgerError, publicKey, requireLedger } from "./stage.mjs";

const graphId = value => typeof value === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value);
const segment = value => identifier(value) && value !== "." && value !== "..";

export function appBinding(policy, key) {
  const binding = policy.bindings?.[key];
  requireLedger(publicKey(key) && publicKey(policy.apps?.[key]) && !policy.disabled_keys?.includes(key) &&
    graphId(binding?.app) && graphId(binding.world) && Array.isArray(binding.path) &&
    binding.path.every(segment) && binding.path.join("/").length <= 256, "unbound-app");
  return binding;
}

export function checkScope(binding, app, world, path) {
  requireLedger(binding.app === app && binding.world === world && Array.isArray(path) &&
    path.length === binding.path.length && binding.path.every((part, i) => part === path[i]), "wrong-app-scope");
}

// The unit authority supplies live grant IDs for this principal and app.
// A caller cannot turn a missing inventory into proof a grant is absent,
// or supply a chain with a matching name to satisfy another capability.
function attributes(binding, actor, op, grant, policy) {
  const data = { app: binding.app, world: binding.world, op: op.kind,
    from: op.from, currency: grant.unit, principal: actor.principal, signer: actor.signer,
    issuer: grant.issuer, delegate: grant.delegate, capability: grant.id, expires: BigInt(grant.valid_until) };
  if (op.amount !== undefined) {
    data.amount = amountOf(op.amount);
    data.cap = amountOf(grant.per_tx);
    data.cumulativeCap = amountOf(grant.total);
  }
  if (binding.path.length) data.path = binding.path.join("/");
  if (op.to !== undefined) data.to = op.to;
  if (op.purpose !== undefined) data.purpose = op.purpose;
  if (identifier(policy.rate_type)) data.rateType = policy.rate_type;
  if (identifier(binding.namespace) || graphId(binding.namespace)) data.namespace = binding.namespace;
  if (publicKey(binding.publisher)) data.publisher = binding.publisher;
  const ids = policy.capabilities?.[actor.principal]?.[actor.signer];
  if (Array.isArray(ids) && ids.every(identifier))
    data.capabilities = ids.filter(id => !policy.revoked_grants?.includes(id) && id !== grant.id);
  return data;
}

function limits(condition, kind) {
  const keys = ["when", "require", "per_tx", "total", "approval", "rateLimit", "rateWindowMs"];
  requireLedger(condition && Object.getPrototypeOf(condition) === Object.prototype &&
    Object.keys(condition).every(key => keys.includes(key)) &&
    Object.keys(condition).some(key => key !== "when"), "bad-condition");
  const { per_tx, total, approval, rateLimit, rateWindowMs } = condition;
  if (Object.hasOwn(condition, "rateLimit") || Object.hasOwn(condition, "rateWindowMs")) {
    requireLedger(kind === "charge" && Number.isSafeInteger(rateLimit) && rateLimit > 0 &&
      Number.isSafeInteger(rateWindowMs) && rateWindowMs > 0, "bad-condition");
  }
  if (kind === "balance.read") requireLedger(per_tx === undefined && total === undefined, "bad-read-grant");
  if (approval !== undefined) {
    requireLedger(["charge", "purchase"].includes(kind) && (approval === "always" ||
      (approval && Object.keys(approval).length === 1 && Object.hasOwn(approval, "above"))), "bad-approval");
  }
  return {
    rateLimit, rateWindowMs,
    per: per_tx === undefined ? null : amountOf(per_tx, true),
    cumulative: total === undefined ? null : amountOf(total, true),
    above: approval === undefined ? null : approval === "always" ? 0n : amountOf(approval.above, true),
  };
}

// Matching legs share proposal totals. Count charges separately from
// their value, even when the same condition limits both.
export function applyConditions({ grant, binding, actor, op, policy, use, totals, counter }) {
  if (grant.conditions === undefined) return false;
  requireLedger(Array.isArray(grant.conditions) && grant.conditions.length <= 16, "bad-condition");
  const data = attributes(binding, actor, op, grant, policy);
  const compile = conditionPredicates({
    strings: ["world", "from", "to", "principal", "signer", "issuer", "delegate", "capability"],
    quantities: ["amount"],
  });
  let approval = false;
  for (const [index, condition] of grant.conditions.entries()) {
    const { per, cumulative, above, rateLimit, rateWindowMs } = limits(condition, op.kind);
    let matches, permitted;
    try {
      matches = condition.when === undefined || compile(condition.when)(data);
      permitted = condition.require === undefined || compile(condition.require)(data);
    } catch {
      throw new LedgerError("bad-condition");
    }
    if (matches === false) continue;
    requireLedger(matches === true && permitted === true, "capability-condition");
    if (rateLimit !== undefined) {
      // String indices keep these distinct from numeric amount counters.
      const id = counter("rate:" + index);
      const amount = (use.get(id)?.amount ?? 0n) + 1n;
      const cap = BigInt(rateLimit);
      requireLedger(amount <= cap, "charge-rate-limit");
      use.set(id, { amount, cap, rateWindowMs });
    }
    if (per === null && cumulative === null && above === null) continue;
    const id = counter(index);
    const amount = (totals.get(id) ?? 0n) + data.amount;
    totals.set(id, amount);
    if (above !== null && amount > above) approval = true;
    if (per !== null) requireLedger(amount <= per, "transaction-cap");
    if (cumulative !== null) {
      requireLedger(amount <= cumulative, "cumulative-cap");
      use.set(id, { amount, cap: cumulative });
    }
  }
  return approval;
}
