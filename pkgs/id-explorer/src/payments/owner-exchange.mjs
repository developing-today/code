// #32556. The only route from a provisional unit to its true currency is
// the named owner's signed exchange. Never admit these terms as desk FX.
import { isIssuanceTrace } from "./issuance-trace.mjs";
import { isProvisionalPolicy, provisionalWindow } from "./provisional-policy.mjs";
import { commitment, verifies } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const admitted = new WeakSet(), prechecked = new WeakSet();
const graph = id => typeof id === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(id);
const check = ok => requireLedger(ok, "bad-owner-exchange");

export function isOwnerExchange(order, { funded = false } = {}) {
  return (funded ? prechecked : admitted).has(order);
}

function exact(input, keys) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === keys.length);
  return Object.fromEntries(keys.map(key => {
    const d = Object.getOwnPropertyDescriptor(input, key);
    check(d?.enumerable && Object.hasOwn(d, "value"));
    return [key, d.value];
  }));
}

function capture(input, policy) {
  const r = exact(input, ["desk", "issuer", "buyer", "give", "take", "offer", "idempotency_key",
    "valid_until", "purchase_id", "issuance", "policy_id"]);
  r.give = Object.freeze(exact(r.give, ["unit", "amount", "funding"]));
  r.take = Object.freeze(exact(r.take, ["unit", "amount"]));
  check(r.desk === policy.currency && r.issuer === policy.owner && r.policy_id === policy.id &&
    publicKey(r.buyer) && r.buyer !== r.issuer && r.offer === null && identifier(r.idempotency_key) &&
    Number.isSafeInteger(r.valid_until) && r.valid_until > 0 && graph(r.purchase_id) && graph(r.issuance) &&
    r.give.unit === policy.currency && r.give.funding === "issuance" &&
    r.take.unit === policy.provisional && r.take.amount === r.give.amount);
  amountOf(r.give.amount);
  return Object.freeze(r);
}

function registration(registry, policy) {
  const currency = registry.resolve(policy.currency), restricted = registry.resolve(policy.provisional);
  check(currency?.kind === "platform" && restricted?.kind === "provisional" &&
    restricted.transferable === false && restricted.provisional_policy === policy.id);
  for (const row of [currency, restricted])
    check(row.namespace === policy.namespace && row.issuer === policy.owner &&
      registry.policy(row.unit)?.operator === policy.owner && graph(row.head));
  return commitment("owner-exchange-registry", [currency.head, restricted.head]);
}

// The take participant must match trace.authority, count and tip to its
// own ledger before holding anything. This replay shows attribution at
// one verified checkpoint. It cannot authorize spending a stale balance.
function exposure(trace, record, id, recovery) {
  const issued = trace.byPurchase(record.purchase_id);
  check(issued?.recording === record.issuance && issued.policy_id === record.policy_id);
  const plan = trace.plan(record.purchase_id);
  const { buyer, take } = record;
  const balance = plan.balances.find(row => row.account === buyer);
  if (!balance || amountOf(balance.amount) < amountOf(take.amount)) {
    const hold = "fx-take-" + id.split(".").at(-1);
    check(recovery && plan.held.some(row =>
      row.account === buyer && row.hold_id === hold && row.amount === take.amount));
  }
  return issued;
}

export async function authorizeOwnerExchange(input, { registry, policy, trace, now = Date.now, recovery = false }) {
  check(isProvisionalPolicy(policy) && isIssuanceTrace(trace) && trace.unit === policy.provisional &&
    trace.trueUnit === policy.currency && trace.operator === policy.owner &&
    typeof now === "function" && typeof recovery === "boolean");
  const keys = ["record", "issuerSignature", "buyerSignature"];
  if (input && Object.hasOwn(input, "id")) keys.push("id");
  const signed = exact(admitted.has(input) ? { ...input } : input, keys);
  const { issuerSignature, buyerSignature } = signed;
  const record = capture(signed.record, policy);
  const id = commitment("currency-exchange", record);
  if (keys.length === 4) check(signed.id === id);
  const heads = registration(registry, policy);
  const issued = exposure(trace, record, id, recovery);
  const current = () => {
    try {
      const at = now();
      return provisionalWindow(policy, issued.method, issued.at, at).exchangeable &&
        at < record.valid_until && registration(registry, policy) === heads;
    } catch { return false; }
  };
  check(current());
  check(await verifies(record.issuer, issuerSignature, "currency-exchange", record) &&
    await verifies(record.buyer, buyerSignature, "currency-exchange", record));
  check(current());
  const order = { id, record, issuerSignature, buyerSignature };
  Object.defineProperties(order, { current: { value: current }, trace: { value: trace }, policy: { value: policy } });
  admitted.add(order);
  // Only a prior, immutable decision-service admission may recover.
  if (!recovery) prechecked.add(order);
  return Object.freeze(order);
}
