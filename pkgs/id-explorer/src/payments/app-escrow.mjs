// #32554. A private, authenticated wallet proposes one action against
// already signed terms. The app signature cannot authorize a debit,
// acknowledge a delivery or waive the seller's remaining payment.
import { appPolicy, boundApp, shopPayment } from "./app-policy.mjs";
import { isEscrowTerms } from "./escrow-terms.mjs";
import { commitment, verifies } from "./signing.mjs";
import { identifier, requireLedger } from "./stage.mjs";

const check = ok => requireLedger(ok, "app-escrow-unavailable");
const pending = new WeakMap();
export const appEscrowNonce = request => "appesc-" + commitment("currency-call", request).split(".").at(-1);
const digest = body => commitment("app-escrow-approval", body);

// Checked by the reference ledger and evidence journal at admission and
// again at the final write. A captured wallet signature on this reserved
// nonce cannot be submitted independently after a session ends.
export function activeAppEscrow(host, nonce, body) {
  if (!/^appesc-[0-9a-f]{64}$/.test(nonce)) return true;
  const approval = pending.get(host)?.get(nonce);
  return !!approval && approval.digest === digest(body) && approval.current();
}

// The host fixes the attached agreement and selected milestone. current
// checks the authenticated session's wallet, app and order selection.
// approve is trusted wallet UI, outside the app. Only expose the resulting
// adapter through createCurrencyLibrary({ ..., escrow: adapter }).app.
export function appEscrow({ env, market, escrow, agreement, milestone, current, approve }) {
  check(isEscrowTerms(agreement) && typeof current === "function" && typeof approve === "function");
  const { orders } = market;
  const id = agreement.order;
  const act = action => async (signed, submit) => {
    const { request, signer, signature } = structuredClone(signed);
    const { app, world, key, account, unit, kind, order_id, valid_until, idempotency_key } = request;
    check(Object.keys(request).length === 9 && signer === key && kind === "escrow." + action &&
      order_id === id && unit === agreement.unit && identifier(idempotency_key) &&
      Number.isSafeInteger(valid_until) && Date.now() < valid_until &&
      await verifies(key, signature, "currency-call", request));
    const order = orders.head(id);
    const opening = action === "open", release = action === "release";
    check(order?.terms === agreement.terms && order.unit === unit &&
      account === (action === "refund" ? order.seller : order.buyer));
    const binding = boundApp(env.APP_BINDINGS, app);
    const access = appPolicy(env, unit, { app: binding, account });
    check(binding.key === key && binding.world === world && !access.policy.provisional_policy &&
      !access.policy.currency_frozen && !access.policy.disabled_keys?.includes(account));
    const shop = opening && shopPayment(env, world, unit);
    const snapshot = escrow.evidence.snapshot(id);
    const delivered = snapshot.delivery.find(x => x.milestone === milestone);
    // A prompt left open across the confirmation window cannot turn a
    // scheduled timeout into a fresh buyer confirmation.
    const deadline = release && delivered ?
      Math.min(valid_until, agreement.expires, delivered.at + agreement.confirmation_ms) : valid_until;
    const scope = Object.freeze({ app, world, key, account, unit, kind, order_id, milestone });
    const live = () => env.MARKET_ESCROW === escrow && env.MARKET_ORDERS === orders &&
      Date.now() < deadline && current(scope) === true && access.current() &&
      (!opening || shopPayment(env, world, unit) === shop) && orders.current(order) &&
      snapshot.current() && !market.caseFor(id)?.blocked;
    check(snapshot.agreement === agreement.id && !snapshot.dispute && live() &&
      await orders.verify(id) && await escrow.evidence.verify(id) && live());

    const request_id = commitment("currency-call", request);
    const nonce = appEscrowNonce(request);
    const host = opening ? escrow : escrow.evidence;
    const domain = opening ? "intent" : "escrow-evidence";
    let body;
    if (opening) {
      check(typeof submit === "function");
      body = escrow.funding(id, nonce);
    } else {
      check(["funded", "delivered"].includes(order.state) &&
        escrow.evidence.deliverable(id, milestone) && !snapshot.refund.some(x => x.milestone === milestone));
      // Split orders already release each milestone on delivery. Only a
      // single allocation can require the buyer to confirm a delivery.
      if (release) check(agreement.milestones.length === 1 && delivered && !snapshot.confirmation.length);
      body = { agreement: agreement.id, order: id, actor: account, milestone,
        action: release ? "confirm" : "refund", proof: release ? delivered.id : null,
        previous: snapshot.head, nonce, at: Date.now() };
    }

    if (!pending.has(host)) pending.set(host, new Map());
    const lane = pending.get(host);
    check(!lane.has(nonce));
    lane.set(nonce, null);
    try {
      const proof = await approve(account, domain, structuredClone(body),
        structuredClone({ request, agreement, order }));
      check(await verifies(account, proof, domain, body) && live());
      lane.set(nonce, { digest: digest(body), current: live });
      if (opening) {
        // Only the authenticated library submits a buyer's debit. The
        // host then reconciles the durable hold without resubmitting it.
        check(await submit(proof) === "success");
        const result = await escrow.settle(id);
        check(result.order.funding === commitment("transaction", {
          unit, caller: account, nonce, intentHash: commitment("intent", body) }));
      } else {
        const event = await escrow.evidence.commit({ record: body, signature: proof });
        // Durable evidence is now authoritative. The normal settlement
        // driver can resume after interruption without another signature.
        const result = await escrow.settle(id);
        check(result.proof.entries.some(row => row.kind === action && row.evidence === event.id));
      }
      return Object.freeze({ request_id });
    } finally {
      lane.delete(nonce);
    }
  };
  return Object.freeze({ open: act("open"), release: act("release"), refund: act("refund") });
}
