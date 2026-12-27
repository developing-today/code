// #32536. This calculation has no authority or storage effects. Throwing
// discards the whole write set, including earlier legs in the same unit.
export class LedgerError extends Error {}
export function requireLedger(ok, reason) {
  if (!ok) throw new LedgerError(reason);
}

export const publicKey = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
export const identifier = value => typeof value === "string" && /^[a-zA-Z0-9_.:-]{1,128}$/.test(value);
const system = ["issuance", "fees", "escrow", "revoked"];
const MAX = (1n << 128n) - 1n;
export const OP_KINDS = Object.freeze([
  "issuance", "transfer", "charge", "grant", "hold", "release", "refund",
  "reversal", "revocation", // Reserved. No revocation execution before the operator policy.
]);
export const RECORDING_KINDS = Object.freeze([...OP_KINDS, "fee"]);

export function amountOf(value, allowZero = false) {
  requireLedger(typeof value === "string" && /^(0|[1-9][0-9]{0,38})$/.test(value), "bad-amount");
  const n = BigInt(value);
  requireLedger(n <= MAX && (allowZero || n > 0n), "bad-amount");
  return n;
}

export function emptyAccount(id) {
  requireLedger(publicKey(id) || system.includes(id), "bad-account");
  return { id, type: system.includes(id) ? id : "user", available: "0", held: "0" };
}

// Amounts on the wire and in storage are canonical integer strings. Only
// exact BigInt arithmetic is used, including for percentage fees.
export function stage(ops, view, now, fees = { bps: 0, flat: "0" }) {
  const accounts = new Map(), holds = new Map(), outputs = [], reversed = new Set();
  let flat = amountOf(fees.flat, true);
  function post(id, balance, delta, kind) {
    const row = accounts.get(id) ?? { ...emptyAccount(id), ...view.account(id) };
    const next = BigInt(row[balance]) + delta;
    requireLedger(next >= 0n || (id === "issuance" && balance === "available"), "insufficient-funds");
    requireLedger(next >= -MAX && next <= MAX, "amount-overflow");
    row[balance] = String(next);
    accounts.set(id, row);
    outputs.push({ account: id, balance, amount: String(delta), kind });
  }

  function findHold(id) {
    requireLedger(identifier(id), "bad-hold-id");
    return holds.get(id) ?? view.hold(id);
  }

  requireLedger(Array.isArray(ops) && ops.length > 0 && ops.length <= 64, "bad-batch");
  for (const op of ops) {
    const { kind, from, to, hold_id } = op;
    const amount = amountOf(op.amount);
    requireLedger(publicKey(to), "bad-destination");
    switch (kind) {
      case "issuance":
        requireLedger(from === "issuance", "bad-issuance");
        post(from, "available", -amount, kind);
        post(to, "available", amount, kind);
        break;
      case "transfer":
      case "charge":
      case "grant": {
        requireLedger(publicKey(from) && from !== to, "bad-source");
        // A nonzero fee is always part of the intent. For orders the
        // authority supplies the operator policy locked at order creation.
        const bps = fees.bps;
        requireLedger(Number.isInteger(bps) && bps >= 0 && bps <= 10000, "bad-fee-policy");
        const fee = (amount * BigInt(bps)) / 10000n + flat;
        flat = 0n; // One flat fee for the entire ordered transaction.
        requireLedger(amountOf(op.fee ?? "0", true) === fee && fee <= amount, "bad-fee");
        post(from, "available", -amount, kind);
        post(to, "available", amount - fee, kind);
        post("fees", "available", fee, "fee");
        break;
      }
      case "hold": {
        requireLedger(publicKey(from) && from !== to && !findHold(hold_id), "bad-hold");
        const { conditions, expires, on_expiry } = op;
        requireLedger(typeof conditions === "string" && conditions.length > 0 && conditions.length <= 256 &&
          Number.isSafeInteger(expires) && expires > now &&
          ["release", "refund"].includes(on_expiry), "bad-conditions");
        // A basic reservation stays on the owner. Marketplace escrow
        // explicitly names the pool. A hold credits exactly one of them.
        const custodian = op.custodian === undefined ? from : op.custodian;
        requireLedger(custodian === from || custodian === "escrow", "bad-custodian");
        post(from, "available", -amount, kind);
        post(custodian, "held", amount, kind);
        holds.set(hold_id, { hold_id, owner: from, beneficiary: to, custodian, conditions, expires,
          on_expiry, remaining: op.amount, amount: op.amount, state: "open" });
        break;
      }
      case "release":
      case "refund": {
        const hold = findHold(hold_id);
        requireLedger(hold && hold.state === "open", "unknown-hold");
        requireLedger(from === hold.owner && to === (kind === "release" ? hold.beneficiary : hold.owner),
          "hold-party-mismatch");
        const left = BigInt(hold.remaining) - amount;
        requireLedger(left >= 0n, "overdrawn-hold");
        if (now >= hold.expires) requireLedger(kind === hold.on_expiry && left === 0n, "hold-expired");
        post(hold.custodian, "held", -amount, kind);
        post(to, "available", amount, kind);
        holds.set(hold_id, { ...hold, remaining: String(left), state: left ? "open" : "closed" });
        break;
      }
      case "reversal": {
        requireLedger(typeof op.reversal_of === "string" && !reversed.has(op.reversal_of), "bad-reversal");
        const original = view.transaction(op.reversal_of);
        requireLedger(original?.status === "settled" && !original.reversed_by && original.ops.length === 1 &&
          ["transfer", "charge", "grant"].includes(original.ops[0].kind), "bad-reversal");
        const sale = original.ops[0];
        requireLedger(sale.to === from && sale.from === to && sale.amount === op.amount, "bad-reversal");
        // No synthetic movement if proceeds cannot be recovered.
        for (const line of original.outputs) post(line.account, line.balance, -BigInt(line.amount), kind);
        reversed.add(op.reversal_of);
        break;
      }
      default: throw new LedgerError("unsupported-kind");
    }
  }
  requireLedger(outputs.reduce((sum, line) => sum + BigInt(line.amount), 0n) === 0n, "unbalanced");
  return { accounts, holds, outputs, reversed };
}
