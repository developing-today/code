// #32971. Pure oracle for the signed subset. Each contiguous block of
// 4,096 seeds exercises these five paths, including across uint32 rollover.
// Keep the original generated workload and add the real host to those rows.
import { generateIntegrated } from "./integrated-cases.mjs";

const slots = new Map([[1025, "resume"], [1026, "join"], [2050, "deny"],
  [1027, "return"], [2051, "convert"]]);
export function measuredCase(seed) {
  const row = generateIntegrated(seed);
  const scenario = slots.get(seed % 4096);
  if (!scenario) return row;
  const opening = row.input.scenario === "revoke" ?
    row.input.events[0].ops[0].amount : row.input.opening[0];
  const n = Number(BigInt(opening) % 900n) + 10;
  const delta = 1 + seed % (n - 1);
  const input = { scenario, amount: String(n), delta: String(delta),
    at: 1_800_000_000_000 + seed, reverse: Boolean(seed & 4096) };
  const amounts = (...values) => values.map(String);
  // Explicit projections of the balances, persisted counts and outcome
  // classes. Never include a generated key, private record or signature.
  const counts = [1, 1, 0, 0], zero = [0, 0, 0, 0];
  const denied = scenario === "deny";
  const expected = {
    resume: { balances: amounts(0, 0, n + delta), counters: [[2, 1, 0, 1]],
      journal: ["advanced", "failed", "receipt", "settled", "replay"] },
    join: { balances: amounts(0, n - delta, delta), counters: [counts, counts],
      journal: ["held", "held", "settled", "settled"] },
    deny: { balances: amounts(n, 0, 0), counters: [zero, zero],
      journal: ["held", "held", "denied", "denied"] },
    return: { balances: amounts(0, 0, n, 0, 0, 0), counters: [],
      journal: ["issued", "denied", "settled", "early", "reversed", "reversed"] },
    convert: { balances: amounts(0, 0, n, n, 0, 0), counters: [],
      journal: ["issued", "early", "release", "complete"] },
  }[scenario];
  row.input.signed = { ...input, ...(scenario === "join" || denied ? { deny: denied } : {}) };
  row.expected.signed = expected;
  return row;
}
