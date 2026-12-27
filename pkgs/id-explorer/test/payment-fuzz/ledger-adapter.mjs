import { LedgerError, stage } from "../../src/payments/stage.mjs";
import { modelMovement, simulate } from "./simulate.mjs";

// #32536 pure staging arithmetic, without the Durable Object, keys, network
// or clock. Every alias gets a deterministic, test-only 32-byte account ID.
function ledgerMovement(balances, legs, now) {
  if (legs.every(leg => leg.kind === "revocation")) {
    // #32536 reserves this op. The operator-instrument simulator owns it
    // until #32537 provides execution. Never submit it as a transfer.
    return modelMovement(balances, legs);
  }
  const unit = legs[0].unit;
  const wallets = new Map();
  function account(name) {
    const id = Buffer.from(name).toString("hex").padStart(64, "0");
    const wallet = unit + ":" + name;
    if (!Object.hasOwn(balances, wallet) || (wallets.has(id) && wallets.get(id) !== wallet)) {
      throw Error("invalid test account " + wallet);
    }
    wallets.set(id, wallet);
    return id;
  }
  const ops = legs.map(leg => {
    if (leg.unit !== unit) throw Error("a LedgerCore batch must have a single currency");
    return { kind: leg.kind, from: account(leg.from), to: account(leg.to), amount: leg.amount };
  });
  const view = {
    account(id) {
      if (id === "fees") return null;
      return { available: balances[wallets.get(id)], held: "0" };
    },
  };
  const result = { ...balances };
  try {
    const { accounts } = stage(ops, view, now);
    for (const [id, row] of accounts) {
      if (id === "fees" && row.available === "0" && row.held === "0") continue;
      if (!wallets.has(id) || row.held !== "0") throw Error("unexpected ledger posting " + id);
      result[wallets.get(id)] = row.available;
    }
  } catch (error) {
    if (error instanceof LedgerError && error.message === "insufficient-funds") return null;
    throw error;
  }
  return result;
}

export const simulateLedger = input => simulate(input, ledgerMovement);
