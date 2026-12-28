// #32538 / #32556. Independent public evidence of the currency postings
// for a hosted purchase return. A caller supplies transaction IDs, never
// the provider's report, method reference or the private issuance index.
import { graphId } from "./evidence.mjs";
import { isProvisionalPolicy, provisionalWindow } from "./provisional-policy.mjs";
import { readPurchasePayment } from "./public-purchase.mjs";
import { amountOf, publicKey } from "./stage.mjs";

const direct = (leg, owner) => leg.actor.mode === "direct" && leg.actor.signer === owner &&
  leg.actor.principal === owner;

export async function verifyPublicReturn({ policy, buyer, purchase_id, issuance, revocations, ...readers }) {
  const result = { verified: false, linkage: "missing", revocations: [] };
  if (!isProvisionalPolicy(policy) || !publicKey(buyer) || !graphId(purchase_id) || !graphId(issuance) ||
      !Array.isArray(revocations) || !revocations.length || revocations.length > 64) return result;
  const ids = Array.from(revocations);
  if (!ids.every(graphId) || new Set([issuance, ...ids]).size !== ids.length + 1) {
    result.linkage = "broken";
    return result;
  }
  const read = id => readPurchasePayment(policy.provisional, id, readers, policy);
  const source = await read(issuance);
  result.issuance = source.report;
  if (!source.record) return result;
  result.linkage = "broken";
  try {
    const [issued] = source.record.legs;
    if (source.record.legs.length !== 1 || issued.kind !== "purchase-issuance" ||
        !direct(issued, policy.owner) || issued.to !== buyer || source.record.postings[1].account !== buyer ||
        issued.purchase_id !== purchase_id || issued.policy_id !== policy.id) return result;
    const amount = amountOf(issued.amount);
    let total = 0n, confirmed, previous = source.record;
    // Check batches in settlement order and retain only the reports.
    // Delayed delivery must use one signed, in-window observation time.
    for (const id of ids) {
      const { record, report, reversalAt } = await read(id);
      result.revocations.push(report);
      if (!record || reversalAt === undefined) {
        result.linkage = "missing";
        return result;
      }
      if (!Number.isSafeInteger(reversalAt) || reversalAt > record.at ||
          (confirmed !== undefined && confirmed !== reversalAt) ||
          !provisionalWindow(policy, issued.method, source.record.at, reversalAt).reversible ||
          record.authority !== source.record.authority || record.settlement.seq <= previous.settlement.seq ||
          record.checkpoint.count < previous.checkpoint.count ||
          (record.checkpoint.count === previous.checkpoint.count &&
            record.checkpoint.target !== previous.checkpoint.target) ||
          !record.legs.length || record.postings.length !== record.legs.length * 2) return result;
      for (const [index, leg] of record.legs.entries()) {
        if (leg.kind !== "revocation" || !direct(leg, policy.owner) || leg.purchase_id !== purchase_id ||
            leg.issuance !== source.id || leg.to !== "revoked" ||
            record.postings[index * 2].account !== leg.from) return result;
        total += amountOf(leg.amount);
        if (total > amount) return result;
      }
      confirmed = reversalAt;
      previous = record;
    }
    if (total < amount) {
      result.linkage = "missing";
      return result;
    }
    return { ...result, verified: true, linkage: "verified", amount: String(total), confirmed_at: confirmed };
  } catch {
    return result;
  }
}
