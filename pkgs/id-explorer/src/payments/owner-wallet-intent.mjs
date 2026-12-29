// Reconstruct only the holder's exact reservation in ExchangeSettlement.
// The wallet signs these bytes separately from the bilateral order.
// No owner operation or arbitrary server-supplied intent is signable here.
import { commitment } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

export function ownerHoldIntent(record) {
  const id = commitment("currency-exchange", record);
  const hold_id = "fx-take-" + id.slice(-64);
  const { buyer, issuer, take, purchase_id, issuance, valid_until } = record;
  return { unit: take.unit, caller: buyer, idempotency_key: hold_id, submission_id: hold_id, valid_until,
    ops: [{ kind: "hold", from: buyer, to: issuer, amount: take.amount,
      actor: { mode: "direct", signer: buyer, principal: buyer },
      hold_id, custodian: "escrow", purchase_id, issuance, exchange_id: id,
      conditions: "id.fx/v1/" + id, expires: valid_until, on_expiry: "refund" }] };
}

export function reviewedOrder(offer, purchase, policy) {
  const { record, order_id, currencyLabel } = offer;
  const { buyer, unit, policy_id } = purchase;
  const { amount } = record.take;
  const expected = { desk: policy.currency, issuer: policy.owner, buyer, offer: null,
    idempotency_key: record.idempotency_key, valid_until: record.valid_until,
    give: { unit: policy.currency, amount, funding: "issuance" }, take: { unit, amount },
    purchase_id: commitment("purchase-intent", purchase), issuance: record.issuance, policy_id };
  requireLedger(policy.id === policy_id && publicKey(policy.owner) && policy.owner !== buyer &&
    policy.provisional === unit && identifier(policy.currency) && policy.currency !== unit &&
    currencyLabel === policy.currencyLabel && identifier(record.idempotency_key) &&
    typeof record.issuance === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(record.issuance) &&
    amountOf(amount) <= amountOf(purchase.amount) && Number.isSafeInteger(record.valid_until) &&
    record.valid_until > 0 && record.valid_until <= 8_640_000_000_000_000 &&
    order_id === commitment("currency-exchange", expected) && order_id === commitment("currency-exchange", record),
    "invalid-owner-order");
  return expected;
}
