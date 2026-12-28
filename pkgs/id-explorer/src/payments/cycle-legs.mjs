// #32579. Only a signed contract template can use unit overrides and
// owner-custodied holds. The ordinary single-unit bundle stays closed.
import { bundleParts } from "./bundle-terms.mjs";
import { graphId } from "./evidence.mjs";
import { commitment } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "invalid-cycle");
const same = (a, b) => commitment("cycle-field", a) === commitment("cycle-field", b);
const freeze = Object.freeze;

function field(input, key) {
  check(input && typeof input === "object");
  const d = Object.getOwnPropertyDescriptor(input, key);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(input, names) {
  check(input && Object.getPrototypeOf(input) === Object.prototype && Reflect.ownKeys(input).length === names.length);
  return Object.fromEntries(names.map(name => [name, field(input, name)]));
}

function direct(input, account) {
  const actor = exact(input, ["mode", "signer", "principal"]);
  check(publicKey(account) && actor.mode === "direct" && actor.signer === account && actor.principal === account);
  return freeze(actor);
}

function reservation(op, published) {
  op.actor = direct(op.actor, op.from);
  check(op.contingent === "all" && publicKey(op.to) && op.to !== op.from &&
    identifier(op.hold_id) && !/^(?:fx-|market|escrow)/i.test(op.hold_id));
  amountOf(op.amount);
  if (op.kind === "hold") {
    check(Number.isSafeInteger(op.expires) && op.expires > 0 && ["release", "refund"].includes(op.on_expiry));
    if (!published) check(typeof op.conditions === "string" && op.conditions.length <= 256 &&
      op.conditions.trim() && !/^(?:id\.)?(?:fx|market(?:place|esc)?|escrow)(?:[./:-]|$)/i.test(op.conditions.trim()));
  }
  return freeze(op);
}

function part(input, published) {
  const kind = field(input, "kind");
  const fields = ["kind", "actor", "from", "to", "contingent"];
  if (kind === "transfer") fields.push("amount", "fee");
  else if (kind === "object-transfer") fields.push("object", "hash", "provenance");
  else {
    check(kind === "hold" || kind === "release");
    fields.push("amount", "hold_id");
    if (kind === "hold") {
      fields.push("expires", "on_expiry");
      if (!published) fields.push("conditions");
    }
  }
  const explicit = !published && Object.hasOwn(input, "unit");
  if (explicit) fields.push("unit");
  if (published) fields.push("recipient");
  const { unit, recipient, ...op } = exact(input, fields);
  if (published) direct(recipient, op.to);
  const value = kind === "hold" || kind === "release" ? reservation(op, published) : bundleParts([op])[0];
  if (!explicit) return value;
  check(identifier(unit));
  return freeze({ ...value, unit });
}

function parts(input, published) {
  check(Array.isArray(input) && Object.getPrototypeOf(input) === Array.prototype &&
    input.length > 0 && input.length <= 64 && Reflect.ownKeys(input).length === input.length + 1);
  const objects = new Set();
  return freeze(Array.from({ length: input.length }, (_, i) => {
    const op = part(field(input, i), published);
    if (op.kind === "object-transfer") {
      // One title cannot be committed by two authorities in a step.
      check(!objects.has(op.object));
      objects.add(op.object);
    }
    return op;
  }));
}

export function cycleParts(ops) { return parts(ops, false); }

// Preserve both the first occurrence of each currency and its signed
// subsequence. Do not net, sort or deduplicate otherwise identical legs.
export function cycleUnits(ops, defaultUnit) {
  check(identifier(defaultUnit));
  const groups = new Map();
  for (const { unit = defaultUnit, ...op } of cycleParts(ops)) {
    if (!groups.has(unit)) groups.set(unit, []);
    groups.get(unit).push(freeze(op));
  }
  for (const group of groups.values()) freeze(group);
  return groups;
}

// Currency comes from the enclosing signed recording. Conditions remain
// in the private template. Preserve the prior bundle field order and IDs.
export function cycleLeg(input) {
  const op = part(input, false);
  const { kind, from, to, actor, contingent, amount, fee, object, hash, provenance, hold_id, expires, on_expiry } = op;
  const recipient = freeze({ mode: "direct", signer: to, principal: to });
  const value = { kind, from, to, actor, recipient, contingent };
  if (kind === "object-transfer") return freeze({ ...value, object, hash, provenance });
  if (kind === "transfer") return freeze({ ...value, amount, fee });
  return freeze({ ...value, amount, hold_id, ...(kind === "hold" && { expires, on_expiry }) });
}

// A per-currency recording carries its exact sequential debits, held
// movements, credits and fee rows. A release of an earlier transaction's
// hold additionally relies on the authority's historical hold journal.
export function checkCycle(record) {
  check(record.visibility === "public" && record.policy.class === "B" && graphId(record.bundle?.id));
  const objects = [], outputs = [], holds = new Map();
  for (const op of parts(record.legs, true)) {
    const { kind, from, to, object, hash, provenance, amount, hold_id } = op;
    if (kind === "object-transfer") {
      objects.push({ object, hash, provenance, from, to });
      continue;
    }
    const value = BigInt(amount);
    const line = (account, balance, n) => outputs.push({ kind, account, balance, amount: String(n) });
    if (kind === "transfer") {
      line(from, "available", -value);
      line(to, "available", value - BigInt(op.fee));
      outputs.push({ kind: "fee", account: "fees", balance: "available", amount: op.fee });
    } else if (kind === "hold") {
      check(!holds.has(hold_id) && op.expires > record.at);
      holds.set(hold_id, { from, to, remaining: value });
      line(from, "available", -value);
      line(from, "held", value);
    } else {
      const row = holds.get(hold_id) ?? { from, to, remaining: null };
      check(row.from === from && row.to === to);
      if (row.remaining !== null) {
        check(row.remaining >= value);
        row.remaining -= value;
      }
      holds.set(hold_id, row);
      line(from, "held", -value);
      line(to, "available", value);
    }
  }
  check(same(record.bundle, { id: record.bundle.id, objects }) && same(record.postings, outputs));
}
