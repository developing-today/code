// #32536. This calculation has no authority or storage effects. Throwing
// discards the whole write set, including earlier legs in the same unit.
export class LedgerError extends Error {}
export function requireLedger(ok, reason) {
  if (!ok) throw new LedgerError(reason);
}

export const publicKey = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
export const identifier = value => typeof value === "string" && /^[a-zA-Z0-9_.:-]{1,128}$/.test(value);
const system = ["issuance", "fees", "escrow", "revoked"];
const transactionId = id => typeof id === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(id);
const MAX = (1n << 128n) - 1n;
export const OP_KINDS = Object.freeze([
  "issuance", "purchase-issuance", "conversion", "marketplace-order", "transfer", "charge", "grant", "hold", "release", "refund",
  "reversal", "revocation", "freeze",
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
export function stage(ops, view, now, fees = { bps: 0, flat: "0" }, tx_id) {
  const accounts = new Map(), holds = new Map(), outputs = [], reversed = new Set();
  const instruments = [], obligations = [];
  let flat = amountOf(fees.flat, true);
  const account = id => accounts.get(id) ?? { ...emptyAccount(id), ...view.account(id) };
  function post(id, balance, delta, kind) {
    const row = account(id);
    // Existing signed holds already reserved these funds. Their release
    // and refund debit only held funds, under their original conditions.
    requireLedger(!row.frozen_by || delta >= 0n || balance === "held" || kind === "revocation", "frozen");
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

  // Only the bounded, signed public fields are part of the instrument
  // projection. verifyParties binds the actor and capability to unit policy.
  function instrument(op, detail) {
    const { admin_id, capability_id } = op.actor ?? {};
    requireLedger(identifier(admin_id) && identifier(capability_id) &&
      (identifier(op.rationale) || (op.kind === "revocation" && op.rationale === undefined)), "bad-instrument");
    instruments.push({ kind: op.kind, from: op.from, admin_id, capability_id,
      ...(op.rationale === undefined ? {} : { rationale: op.rationale }), ...detail });
  }

  requireLedger(Array.isArray(ops) && ops.length > 0 && ops.length <= 64, "bad-batch");
  for (const op of ops) {
    const { kind, from, to, hold_id } = op;
    if (kind === "freeze") {
      requireLedger(publicKey(from) && transactionId(tx_id) && to === undefined && op.amount === undefined,
        "bad-freeze");
      const row = account(from);
      requireLedger(!row.frozen_by, "already-frozen");
      accounts.set(from, { ...row, frozen_by: tx_id });
      instrument(op);
      continue;
    }
    const amount = amountOf(op.amount);
    if (kind === "revocation") {
      requireLedger((publicKey(from) || (from === "fees" && transactionId(op.purchase_id) &&
        transactionId(op.issuance))) && to === "revoked", "bad-revocation");
      const { frozen_by } = account(from);
      requireLedger(op.freeze_id === frozen_by, "bad-freeze-link");
      if (frozen_by !== undefined) {
        requireLedger(transactionId(frozen_by) && frozen_by !== tx_id, "bad-freeze-link");
        const freeze = view.transaction(frozen_by);
        requireLedger(freeze?.tx_id === frozen_by && freeze.status === "settled" &&
          freeze.instruments?.some(event => event.kind === "freeze" && event.from === from), "bad-freeze-link");
      }
      post(from, "available", -amount, kind);
      post(to, "available", amount, kind);
      instrument(op, { to, amount: op.amount, ...(frozen_by ? { freeze_id: frozen_by } : {}) });
      continue;
    }
    if (kind === "conversion") {
      const hold = findHold(hold_id);
      requireLedger(hold?.state === "open" && from === hold.owner && to === "revoked" &&
        hold.custodian === "escrow" && hold.remaining === op.amount && now < hold.expires &&
        transactionId(op.purchase_id) && transactionId(op.issuance) && transactionId(op.exchange_id) &&
        hold.conditions === "id.fx/v1/" + op.exchange_id && hold.purchase_id === op.purchase_id &&
        hold.issuance === op.issuance && identifier(op.target_unit), "bad-conversion");
      post("escrow", "held", -amount, kind);
      post("revoked", "available", amount, kind);
      holds.set(hold_id, { ...hold, remaining: "0", state: "closed" });
      continue;
    }
    requireLedger(publicKey(to) || (kind === "refund" && to === "issuance"), "bad-destination");
    switch (kind) {
      case "purchase-issuance":
      case "issuance":
        requireLedger(from === "issuance", "bad-issuance");
        post(from, "available", -amount, kind);
        post(to, "available", amount, kind);
        break;
      case "marketplace-order":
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
        if (op.minted !== undefined) {
          const mint = ops[0];
          requireLedger(op.minted === true && ops.length === 2 && mint.kind === "issuance" &&
            mint.to === from && mint.amount === op.amount && custodian === "escrow", "bad-mint-reservation");
        }
        post(from, "available", -amount, kind);
        post(custodian, "held", amount, kind);
        holds.set(hold_id, { hold_id, owner: from, beneficiary: to, custodian, conditions, expires,
          ...(op.minted && { minted: true }),
          ...(op.order_id && { order_id: op.order_id }),
          ...(op.exchange_id && { purchase_id: op.purchase_id, issuance: op.issuance }),
          on_expiry, remaining: op.amount, amount: op.amount, state: "open" });
        break;
      }
      case "release":
      case "refund": {
        const hold = findHold(hold_id);
        requireLedger(hold && hold.state === "open", "unknown-hold");
        requireLedger(from === hold.owner && to === (kind === "release" ? hold.beneficiary : hold.minted ? "issuance" : hold.owner),
          "hold-party-mismatch");
        const left = BigInt(hold.remaining) - amount;
        requireLedger(left >= 0n, "overdrawn-hold");
        // Market admission replays the signed deadlines and any decision
        // in the same commit. Generic holds have only their outer default.
        requireLedger(op.order_id === hold.order_id, "hold-order-mismatch");
        if (!hold.order_id && now >= hold.expires)
          requireLedger(kind === hold.on_expiry && left === 0n, "hold-expired");
        const fee = amountOf(op.fee ?? "0", true);
        requireLedger(fee <= amount && (!fee || (kind === "release" && hold.order_id)), "bad-escrow-fee");
        post(hold.custodian, "held", -amount, kind);
        post(to, "available", amount - fee, kind);
        if (kind === "release" && hold.order_id) post("fees", "available", fee, "fee");
        holds.set(hold_id, { ...hold, remaining: String(left), state: left ? "open" : "closed" });
        break;
      }
      case "reversal": {
        requireLedger(publicKey(from) && transactionId(op.reversal_of) && !reversed.has(op.reversal_of),
          "bad-reversal");
        const original = view.transaction(op.reversal_of);
        requireLedger(original?.tx_id === op.reversal_of && original.status === "settled" &&
          !original.reversed_by && original.ops.length === 1 &&
          ["transfer", "charge", "grant"].includes(original.ops[0].kind), "bad-reversal");
        const sale = original.ops[0];
        const fee = amountOf(sale.fee ?? "0", true);
        requireLedger(sale.to === from && sale.from === to && from !== to &&
          sale.amount === op.amount && fee <= amount, "bad-reversal");
        // Check the complete historical split before staging any inverse leg.
        // A missing or frozen source leaves one obligation and no postings.
        const split = [[to, -amount, sale.kind], [from, amount - fee, sale.kind], ["fees", fee, "fee"]];
        requireLedger(original.outputs.length === split.length && split.every(([id, delta, type], i) => {
          const line = original.outputs[i];
          return line.account === id && line.balance === "available" &&
            line.amount === String(delta) && line.kind === type;
        }), "bad-reversal");
        const unreachable = split.some(([id, delta]) => {
          const row = account(id);
          return delta > 0n && (row.frozen_by || BigInt(row.available) < delta);
        });
        const detail = { to, amount: op.amount, reversal_of: op.reversal_of };
        if (unreachable) obligations.push({ from, ...detail, reason: "unreachable" });
        else for (const [id, delta] of split) post(id, "available", -delta, kind);
        instrument(op, detail);
        reversed.add(op.reversal_of);
        break;
      }
      default: throw new LedgerError("unsupported-kind");
    }
  }
  requireLedger(outputs.reduce((sum, line) => sum + BigInt(line.amount), 0n) === 0n, "unbalanced");
  return { accounts, holds, outputs, reversed, instruments, obligations };
}
