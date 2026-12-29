// The registry controls monetary policy. Service bindings, signing keys
// and caller tokens are never accepted from a graph record.
import { descriptor, digest } from "../../graph/pack.mjs";
import { cloudflareLedger } from "./ledger-core.mjs";
import { commitment, verifies } from "./signing.mjs";
import { amountOf, publicKey, requireLedger } from "./stage.mjs";

function check(ok) { requireLedger(ok, "currency-unavailable"); }
const fixed = ["issuer", "operator", "transferable", "revocation", "currency_id", "rate_type", "provisional_policy"];

export function unitSettings(registry, unit, settings) {
  const base = registry.policy(unit, { includeFrozen: true });
  check(base && publicKey(settings.authority) && publicKey(base.issuer) && publicKey(base.operator));
  for (const key of fixed)
    check(!Object.hasOwn(settings, key) || settings[key] === base[key]);
  // Only policy fields pinned at registration go in the service config.
  // A control decision is fetched at use, never cached over a suspension.
  const { registry_head, currency_frozen, ...pinned } = base;
  const fees = settings.fees ?? { bps: 0, flat: "0" };
  check(Number.isInteger(fees.bps) && fees.bps >= 0 && fees.bps <= 10000);
  amountOf(fees.flat, true);
  return Object.freeze({ ...settings, ...pinned, fees: Object.freeze({ bps: fees.bps, flat: fees.flat }) });
}

export function registeredPolicy(env, unit, movement = false) {
  const units = env.LEDGER_UNITS;
  check(units && Object.hasOwn(units, unit));
  const base = units[unit];
  if (!env.CURRENCY_REGISTRY) {
    check(base && !Object.hasOwn(base, "currency_id"));
    return base;
  }
  const live = env.CURRENCY_REGISTRY.policy(unit, { includeFrozen: true });
  check(live && fixed.every(name => base[name] === live[name]));
  requireLedger(!movement || !live.currency_frozen, "currency-frozen");
  return { ...base, ...live };
}

// Initialization is safe to retry if a newly registered unit was not yet
// opened. LedgerCore itself creates the four system accounts atomically.
export async function openRegisteredUnit(env, unit) {
  const policy = registeredPolicy(env, unit);
  check(policy.currency_id);
  const ledger = cloudflareLedger(env, unit);
  for (const id of ["issuance", "revoked", "fees", "escrow"]) {
    const row = await ledger.account(id);
    check(row.id === id && row.type === id);
  }
  return ledger;
}

// The trust root and checkpoint graph binding come from the authenticated
// registry and operator namespace. Return the signed supply totals, never
// interpret an arbitrary object with matching amounts as a checkpoint.
export async function circulation(env, unit, checkpoint, resolve) {
  const policy = registeredPolicy(env, unit);
  const supplied = structuredClone(checkpoint);
  const result = await signedSupply({
    ...policy, unit, namespace: env.CURRENCY_REGISTRY?.head(unit)?.namespace,
  }, supplied);
  const { record, signature, binding } = supplied;
  const current = await resolve(binding.name);
  check(current?.signature === signature && current.binding.name === binding.name && current.binding.target === binding.target &&
    current.binding.namespaceId === binding.namespaceId && current.binding.claimId === binding.claimId &&
    commitment("checkpoint", current.record) === commitment("checkpoint", record));
  return result;
}

// Both private catalog reads and independent graph reads authenticate the
// same signed checkpoint against the caller's pinned registry and unit.
export async function signedSupply({ unit, currency_id, authority, namespace, operator }, checkpoint) {
  const { record, signature, binding } = structuredClone(checkpoint);
  check(currency_id && record.authority === authority && record.operator === operator &&
    record.unit === unit && Number.isSafeInteger(record.count) && record.count > 0 &&
    binding.name === "u-" + operator + "/ledger/" + commitment("unit", unit).split(".").at(-1) +
      "/" + record.count && await verifies(authority, signature, "checkpoint", record));
  const bytes = new TextEncoder().encode(JSON.stringify({ record, signature }));
  const target = descriptor({ kind: "file", format: "record", label: "id.ledger/checkpoint/v1",
    hash: digest(bytes), size: bytes.length, sources: [] });
  const graph = value => typeof value === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(value);
  check(binding.target === target && graph(binding.namespaceId) && graph(binding.claimId) && graph(record.tip) &&
    namespace === binding.namespaceId);
  const issued = record.issuance === "0" ? 0n : amountOf(record.issuance.slice(1));
  check(record.issuance === String(-issued));
  const revoked = amountOf(record.revoked, true);
  const escrow = amountOf(record.escrow, true);
  check(issued >= revoked + escrow);
  return Object.freeze({ unit, currency_id, checkpoint: binding.target,
    issued: String(issued), revoked: record.revoked, escrow: record.escrow, circulating: String(issued - revoked) });
}
