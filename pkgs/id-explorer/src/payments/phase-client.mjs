// Standard authenticated setup. Signing is a consequence of a verified
// settlement, never part of committing it. An unavailable backend leaves
// the receipt in the authority queue for a later review or retry.
import { setupPhaseSigner } from "./phase-signer.mjs";
import { reviewPhase } from "./phase-verify.mjs";
import { commitment } from "./signing.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

export async function setupPhaseClient(storage, options) {
  const { unit, authority, history, ledger, user, world, now } = options;
  const service = await ledger(unit);
  requireLedger(identifier(unit) && publicKey(authority) && service?.unit === unit, "phase-client");
  const signer = await setupPhaseSigner(storage, options);
  const accounts = world ? [user, world.account] : [user];

  async function settled(tx_id, proposal, next = null) {
    const request = structuredClone(proposal);
    const next_intent = next === null ? null : commitment("intent", next);
    const verification = await service.verify(tx_id);
    const evidence = await history?.(unit, tx_id);
    const parties = accounts.filter(account => verification?.record?.receipt?.parties?.includes(account));
    return Promise.all(parties.map(async account => {
      const review = await reviewPhase({ ...evidence, account, unit, authority, tx_id, now,
        proposal: request, verification, lookup: id => service.verify(id) });
      const input = review.policy.class === "B" && next_intent ? { next_intent } : {};
      try {
        const event = await signer.complete(review, input);
        return Object.freeze({ review, event, retry: false });
      } catch {
        return Object.freeze({ review, event: null, retry: true });
      }
    }));
  }

  async function submit(proposal, next = null) {
    const request = structuredClone(proposal);
    const target = structuredClone(next);
    const { intent } = request;
    const expected = commitment("transaction", { unit, caller: intent.caller, nonce: intent.idempotency_key,
      intentHash: commitment("intent", intent) });
    const tx = await service.submit(structuredClone(request));
    if (tx.status !== "settled") return { tx, receipts: [], retry: false };
    // A lost confirmation can never turn an already committed payment
    // into a reported failure or cause us to submit a new payment.
    try {
      requireLedger(tx.tx_id === expected && tx.unit === unit, "wrong-result");
      const receipts = await settled(expected, request, target);
      return { tx, receipts, retry: receipts.some(row => row.retry) };
    } catch {
      return { tx, receipts: [], retry: true };
    }
  }
  return Object.freeze({ submit, settled, signer });
}
