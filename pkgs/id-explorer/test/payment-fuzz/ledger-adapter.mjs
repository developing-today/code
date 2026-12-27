import { LedgerError, stage } from "../../src/payments/stage.mjs";
import { simulate } from "./simulate.mjs";

// Test-only identities for pure staging. The scheduler has already
// authenticated the executor. No key, signature, ledger or clock is live.
const actor = { admin_id: "fixture-operator", capability_id: "fixture-instrument" };
function syntheticId(name) {
  const bytes = Buffer.from(name);
  if (!bytes[0] || bytes.length > 32) throw Error("invalid fixture ID");
  return bytes.toString("hex").padStart(64, "0");
}

function ledgerMovement(state, { legs, record }, event) {
  const unit = legs[0].unit;
  const wallets = new Map(), receipts = new Map();
  function account(name) {
    const id = name === "revoked" ? name : syntheticId(name);
    const wallet = unit + ":" + name;
    if (!Object.hasOwn(state.balances, wallet) || (wallets.has(id) && wallets.get(id) !== wallet)) {
      throw Error("invalid test account " + wallet);
    }
    wallets.set(id, wallet);
    return id;
  }
  function receipt(name) {
    const key = unit + ":" + name;
    const id = "content/raw-blake3-256." + syntheticId(key);
    receipts.set(id, key);
    return id;
  }
  const ops = legs.map(leg => {
    if (leg.unit !== unit) throw Error("a LedgerCore batch must have a single currency");
    const from = account(leg.from);
    if (leg.kind === "freeze") {
      if (!record) throw Error("a simulated freeze requires a receipt");
      return { kind: leg.kind, from, actor, rationale: "review" };
    }
    const op = { kind: leg.kind, from, to: account(leg.to), amount: leg.amount };
    if (leg.kind === "revocation")
      return { ...op, actor, ...(leg.freeze_id && { freeze_id: receipt(leg.freeze_id) }) };
    if (leg.kind === "reversal")
      return { ...op, actor, rationale: "review", reversal_of: receipt(leg.reversal_of) };
    return op;
  });
  const view = {
    account(id) {
      if (id === "fees") return null;
      const wallet = wallets.get(id), frozen = state.frozen[wallet];
      return { available: state.balances[wallet], held: "0", ...(frozen && { frozen_by: receipt(frozen) }) };
    },
    transaction(id) {
      const key = receipts.get(id);
      const original = state.history[key];
      return original && { ...original, reversed_by: state.reversed[key] };
    },
  };
  const tx_id = record && receipt(record);
  let staged;
  try {
    staged = stage(ops, view, event.at, undefined, tx_id);
  } catch (error) {
    if (error instanceof LedgerError) {
      if (error.message === "insufficient-funds") return null;
      if (["frozen", "bad-freeze-link", "bad-reversal", "already-frozen"].includes(error.message))
        return { failure: error.message };
    }
    throw error;
  }

  const { accounts, outputs, instruments, obligations, reversed } = staged;
  const next = { ...state, balances: { ...state.balances } };
  for (const [id, row] of accounts) {
    if (id === "fees" && row.available === "0" && row.held === "0") continue;
    if (!wallets.has(id) || row.held !== "0") throw Error("unexpected ledger posting " + id);
    const wallet = wallets.get(id);
    next.balances[wallet] = row.available;
    if (row.frozen_by) {
      const key = receipts.get(row.frozen_by);
      if (!key) throw Error("unknown freeze receipt");
      next.frozen = { ...next.frozen, [wallet]: key.slice(unit.length + 1) };
    } else if (state.frozen[wallet]) throw Error("lost account freeze");
  }
  if (record) {
    const key = receipts.get(tx_id);
    if (legs.length !== 1 || state.history[key]) throw Error("invalid simulated receipt");
    next.history = { ...state.history, [key]: { status: "settled", tx_id, ops, outputs, instruments } };
  }
  let index = 0;
  for (const op of ops) {
    if (!op.actor) continue;
    const action = instruments[index++];
    if (action?.kind !== op.kind || action.from !== op.from || action.to !== op.to ||
        action.amount !== op.amount || action.rationale !== op.rationale ||
        action.freeze_id !== op.freeze_id || action.reversal_of !== op.reversal_of ||
        action.admin_id !== actor.admin_id || action.capability_id !== actor.capability_id)
      throw Error("operator receipt mismatch");
  }
  if (instruments.length !== index) throw Error("unexpected operator receipt");
  for (const id of reversed) next.reversed = { ...next.reversed, [receipts.get(id)]: event.id };
  if (obligations.length) {
    if (ops.length === 1 && outputs.length) throw Error("unexpected obligation posting");
    next.obligations = [...state.obligations, ...obligations.map(row => ({
      ...row, from: wallets.get(row.from), to: wallets.get(row.to), reversal_of: receipts.get(row.reversal_of),
    }))];
  }
  return next;
}

export const simulateLedger = input => simulate(input, ledgerMovement);
