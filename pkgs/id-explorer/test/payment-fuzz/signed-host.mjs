import { CurrencyLedger } from "../../src/payments/currency-ledger.mjs";
import { purchaseFixture } from "../payments/purchase-fixture.mjs";
import { contracts } from "./signed-contracts.mjs";
import { app, provisional } from "./signed-provisional.mjs";

// Only the system clock is virtual. The runner measures elapsed time on
// performance.now(). Each sample has independent SQL stores and identities.
export async function signedHost(t, input) {
  const cleanup = [], scope = { after: fn => cleanup.push(fn) };
  let now = input.at;
  const clock = t.mock.method(Date, "now", () => now);
  try {
    const f = await purchaseFixture(scope, { amount: input.amount, trusted: [{ app, purposes: ["gear"] }],
      commerce: op => op.kind === "charge" && op.purpose === "gear" });
    async function reopen(unit) {
      const { actors, env } = f;
      actors.set(unit, new CurrencyLedger(actors.get(unit).ctx, env));
      await actors.get(unit).open(unit);
    }
    if (["return", "convert"].includes(input.scenario))
      return await provisional(input, f, reopen, at => { now = at; });
    return await contracts(scope, input, f, reopen);
  } finally {
    clock.mock.restore();
    for (const close of cleanup.reverse()) close();
  }
}
