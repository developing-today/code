// Verify an already recorded conversion from public material only. This
// does not authorize a new exchange or replace the authority's live trace.
import { graphId } from "./evidence.mjs";
import { isProvisionalPolicy, provisionalWindow } from "./provisional-policy.mjs";
import { verifyPublicPayment } from "./public-verification.mjs";
import { verifies } from "./signing.mjs";
import { amountOf, publicKey } from "./stage.mjs";

// Capture the same exact bytes the public verifier checked. Never read
// the object a second time to decide which leg or amount it represents.
async function payment(unit, tx_id, { lookup, resolveName, readBlob }, policy) {
  let id, bytes;
  const report = await verifyPublicPayment({
    operator: policy.owner, unit, tx_id,
    async lookup(name, tx) {
      const proof = structuredClone(await lookup(name, tx));
      if (tx === tx_id && unit === name) id = proof?.recording;
      return proof;
    },
    async resolveName(name) {
      const row = structuredClone(await resolveName(name));
      return row?.namespaceId === policy.namespace ? row : null;
    },
    async readBlob(ref) {
      const raw = await readBlob(ref);
      if (raw instanceof Uint8Array && raw.length <= 512 << 10 && ref === id) {
        bytes = new Uint8Array(raw);
        return bytes;
      }
      return raw;
    },
  });
  if (!report.verified || report.elements.amounts !== "verified") return { report };
  const { record } = JSON.parse(new TextDecoder().decode(bytes));
  return { id, report, record };
}

function movement(record, kind, debit, credit, amount) {
  const [from, to] = record.postings;
  return record.postings.length === 2 && from.kind === kind && to.kind === kind &&
    from.account === debit && from.balance === "held" && from.amount === "-" + amount &&
    to.account === credit && to.balance === "available" && to.amount === amount;
}

// Settlement clocks describe delivery. Only the pinned coordinator's
// decision can establish an earlier shared time for delayed delivery.
// A proof supplied without its trust root must never lower the bar.
async function decidedAt(coordinator, proof, take, give) {
  if (coordinator === undefined && proof === undefined)
    return take.record.at === give.record.at ? take.record.at : null;
  const { decision } = proof;
  const { record, signature } = decision;
  const { order, at } = record;
  if (!publicKey(coordinator) || record.authority !== coordinator || record.action !== "release" ||
      !graphId(order) || order !== take.record.legs[0].exchange_id || !Number.isSafeInteger(at) || at < 0 ||
      at > take.record.at || at > give.record.at ||
      !await verifies(coordinator, signature, "exchange-decision", record)) return null;
  for (const [side, payment] of [["take", take], ["give", give]]) {
    const receipt = proof[side], applied = receipt.record;
    if (applied.order !== order || applied.side !== side || applied.action !== "release" ||
        applied.hold_id !== payment.record.legs[0].hold_id || applied.tx_id !== payment.record.tx_id ||
        applied.unit !== payment.record.unit || applied.authority !== payment.record.authority ||
        !await verifies(applied.authority, receipt.signature, "exchange-applied", applied)) return null;
  }
  return at;
}

function matches(policy, issuance, take, give, at) {
  const source = issuance.record.legs.filter(leg => leg.kind === "purchase-issuance");
  if (source.length !== 1 || take.record.legs.length !== 1 || give.record.legs.length !== 1) return false;
  const [issued] = source, [sink] = take.record.legs, [paid] = give.record.legs;
  if (sink.kind !== "conversion" || paid.kind !== "release" || !graphId(sink.exchange_id)) return false;
  const suffix = sink.exchange_id.slice(-64);
  return issued.policy_id === policy.id && sink.purchase_id === issued.purchase_id &&
    sink.issuance === issuance.id && sink.target_unit === policy.currency &&
    sink.to === "revoked" && sink.hold_id === "fx-take-" + suffix &&
    paid.hold_id === "fx-give-" + suffix && paid.from === policy.owner && paid.to === sink.from &&
    paid.amount === sink.amount && amountOf(issued.amount) >= amountOf(sink.amount) &&
    at !== null && provisionalWindow(policy, issued.method, issuance.record.at, at).exchangeable &&
    movement(take.record, "conversion", "escrow", "revoked", sink.amount) &&
    movement(give.record, "release", "escrow", sink.from, sink.amount);
}

// A private authority can additionally pin the exact signed release it
// is replaying. Public-only verification remains independent of the
// decision journal. Match pins against the very same verified bytes.
function bound(expected, source, take, give) {
  const [sink] = take.record.legs;
  return expected.issuance === source.id && expected.recording === take.id &&
    expected.exchange_id === sink.exchange_id && expected.purchase_id === sink.purchase_id &&
    expected.take === take.record.authority &&
    expected.give === give.record.authority;
}

export async function verifyPublicConversion({ policy, issuance, conversion, release, expected,
  coordinator, proof, ...readers }) {
  const result = { verified: false, pair: "missing" };
  if (!isProvisionalPolicy(policy) || ![issuance, conversion, release].every(graphId)) return result;
  try {
    proof = structuredClone(proof);
    expected = structuredClone(expected);
  } catch { return result; }
  const [source, take, give] = await Promise.all([
    payment(policy.provisional, issuance, readers, policy),
    payment(policy.provisional, conversion, readers, policy),
    payment(policy.currency, release, readers, policy),
  ]);
  result.issuance = source.report;
  result.conversion = take.report;
  result.release = give.report;
  if (![source, take, give].every(row => row.record)) return result;
  result.pair = "broken";
  try {
    const at = await decidedAt(coordinator, proof, take, give);
    if (matches(policy, source, take, give, at) && (expected === undefined || bound(expected, source, take, give))) {
      result.pair = "verified";
      result.verified = true;
    }
  } catch { /* Invalid evidence contributes no fields from the provider. */ }
  return result;
}
