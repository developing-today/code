// #32564. One ordered LedgerCore intent in one unit. Every participant
// signs the complete intent, including each recipient, contingency, fee,
// object address, payload hash and ownership proof. Staging and committing
// the transaction are separate from this read-only admission step.
import { descriptor, digest } from "../../graph/pack.mjs";
import { commitment, verifies } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const verified = new WeakSet();
export const isBundle = value => verified.has(value);
const check = ok => requireLedger(ok, "invalid-bundle");
const graph = value => typeof value === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value);
const time = value => Number.isSafeInteger(value) && value >= 0 && !Object.is(value, -0);

function field(input, name) {
  check(input && typeof input === "object");
  const d = Object.getOwnPropertyDescriptor(input, name);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(input, names) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === names.length);
  return Object.fromEntries(names.map(name => [name, field(input, name)]));
}

function list(input, max, copy) {
  check(Array.isArray(input) && Object.getPrototypeOf(input) === Array.prototype &&
    input.length <= max && Reflect.ownKeys(input).length === input.length + 1);
  return Object.freeze(Array.from({ length: input.length }, (_, i) => copy(field(input, i))));
}

function part(input, objects) {
  const kind = field(input, "kind");
  check(kind === "transfer" || kind === "object-transfer");
  const op = exact(input, ["kind", "actor", "from", "to", "contingent",
    ...(kind === "transfer" ? ["amount", "fee"] : ["object", "hash", "provenance"])]);
  const actor = exact(op.actor, ["mode", "signer", "principal"]);
  check(kind === op.kind && op.contingent === "all" && publicKey(op.from) && publicKey(op.to) &&
    op.from !== op.to && actor.mode === "direct" && actor.signer === op.from && actor.principal === op.from);
  op.actor = Object.freeze(actor);
  if (kind === "transfer") {
    check(amountOf(op.fee, true) <= amountOf(op.amount));
  } else {
    check(graph(op.object) && graph(op.hash) && graph(op.provenance) && !objects.has(op.object));
    objects.add(op.object);
  }
  return Object.freeze(op);
}

export function bundleParts(input) {
  const objects = new Set();
  const ops = list(input, 64, item => part(item, objects));
  check(ops.length > 0);
  return ops;
}

export function bundleIntent(input) {
  const intent = exact(input, ["unit", "caller", "idempotency_key", "submission_id", "valid_until", "ops"]);
  intent.ops = bundleParts(intent.ops);
  check(identifier(intent.unit) && publicKey(intent.caller) && identifier(intent.idempotency_key) &&
    identifier(intent.submission_id) && time(intent.valid_until) && intent.valid_until > 0 &&
    intent.ops.some(op => op.from === intent.caller));
  return Object.freeze(intent);
}

function approvals(input, parties) {
  const missing = new Set(parties);
  const rows = list(input, parties.length, item => {
    const row = exact(item, ["signer", "signature"]);
    check(missing.delete(row.signer) && typeof row.signature === "string" && /^[a-f0-9]{128}$/.test(row.signature));
    return Object.freeze(row);
  });
  check(!missing.size);
  // Signature collection order is immaterial. Never reorder the legs.
  return Object.freeze([...rows].sort((a, b) => a.signer < b.signer ? -1 : a.signer > b.signer ? 1 : 0));
}

export function verifyObject(op, resolved) {
  check(resolved && typeof resolved === "object");
  const file = exact(field(resolved, "file"), ["kind", "format", "label", "size", "hash", "sources"]);
  file.sources = list(file.sources, 64, source => source);
  const payload = field(resolved, "bytes");
  let object;
  try { object = descriptor(file); } catch { check(false); }
  check(file.kind === "file" && time(file.size) && payload instanceof Uint8Array &&
    file.hash === op.hash && object === op.object);
  const bytes = new Uint8Array(payload);
  check(bytes.byteLength === file.size && digest(bytes) === op.hash);
}

// All callbacks are supplied by the trusted ledger host. provenance
// authenticates the exact graph claim. current synchronously rechecks
// parties and live transfer rights, including object owner and proof head.
// unused checks the caller nonce and unit submission ID. The host must
// call current() on the admitted bundle again in the SQLite transaction
// which records those two keys and applies the staged effects.
export async function verifyBundle(input, { unit, object, provenance, current, unused, now = Date.now }) {
  const raw = exact(input, ["intent", "signatures"]);
  const intent = bundleIntent(raw.intent);
  check(intent.unit === unit && [current, unused, now].every(fn => typeof fn === "function"));
  const parties = Object.freeze([...new Set(intent.ops.flatMap(op => [op.from, op.to]))].sort());
  const signatures = approvals(raw.signatures, parties);
  const id = commitment("intent", intent);
  const live = () => {
    try {
      const at = now();
      return time(at) && at < intent.valid_until && unused(intent) === true &&
        intent.ops.every(op => current(op) === true);
    } catch { return false; }
  };
  for (const row of signatures) check(await verifies(row.signer, row.signature, "intent", intent));
  check(live());
  for (const op of intent.ops) {
    if (op.kind !== "object-transfer") continue;
    check(typeof object === "function" && typeof provenance === "function" && await provenance(op) === true);
    verifyObject(op, await object(op));
  }
  check(live());
  const bundle = { id, intent, parties, signatures };
  Object.defineProperty(bundle, "current", { value: live });
  verified.add(bundle);
  return Object.freeze(bundle);
}
