// #32540. The seller names immutable conditions before listing. Where a
// buyer was not yet known, the buyer's signed offer or acceptance binds
// the listing's terms. Every resulting order gets its own agreement ID.
import { descriptor, digest } from "../../graph/pack.mjs";
import { isEscrowEvidence } from "./escrow-evidence.mjs";
import { isMarketOrder } from "./market-orders.mjs";
import { commitment, verifies } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const verified = new WeakSet();
export const isEscrowTerms = value => verified.has(value);
const schema = "id.escrow-terms/v1";
const month = 30 * 86_400_000;
const check = ok => requireLedger(ok, "invalid-escrow-terms");
const epoch = n => Number.isSafeInteger(n) && n >= 0 && !Object.is(n, -0);
const signature = s => typeof s === "string" && /^[a-f0-9]{128}$/.test(s);
const graph = id => typeof id === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(id);

function field(value, key) {
  const d = Object.getOwnPropertyDescriptor(value, key);
  check(d?.enumerable && Object.hasOwn(d, "value"));
  return d.value;
}

function exact(value, fields) {
  check(value && Object.getPrototypeOf(value) === Object.prototype && Reflect.ownKeys(value).length === fields.length);
  return Object.fromEntries(fields.map(key => [key, field(value, key)]));
}

function capture(input) {
  const { record, sellerSignature, buyerSignature } = exact(input, ["record", "sellerSignature", "buyerSignature"]);
  const r = exact(record, ["buyer", "seller", "unit", "amount", "deliver_by", "expires", "on_expiry",
    "confirmation_ms", "milestones"]);
  check(publicKey(r.seller) && signature(sellerSignature) && identifier(r.unit) &&
    (r.buyer === null ? buyerSignature === null :
      publicKey(r.buyer) && r.buyer !== r.seller && signature(buyerSignature)));
  check(epoch(r.deliver_by) && epoch(r.expires) && ["release", "refund"].includes(r.on_expiry) &&
    epoch(r.confirmation_ms) && r.confirmation_ms > 0 && epoch(r.deliver_by + r.confirmation_ms));
  const parts = r.milestones;
  check(Array.isArray(parts) && Object.getPrototypeOf(parts) === Array.prototype &&
    parts.length > 0 && parts.length <= 64 && Reflect.ownKeys(parts).length === parts.length + 1);
  const names = new Set();
  let total = 0n;
  r.milestones = Object.freeze(Array.from({ length: parts.length }, (_, index) => {
    const item = exact(field(parts, index), ["name", "amount"]);
    check(identifier(item.name) && !names.has(item.name));
    names.add(item.name);
    total += amountOf(item.amount);
    return Object.freeze(item);
  }));
  check(total === amountOf(r.amount));
  return Object.freeze({ record: Object.freeze(r), sellerSignature, buyerSignature });
}

export function escrowTermsObject(signed) {
  const bytes = new TextEncoder().encode(JSON.stringify({ schema, ...capture(signed) }));
  const file = { kind: "file", format: "record", label: schema, hash: digest(bytes), size: bytes.length, sources: [] };
  return { id: descriptor(file), file, bytes };
}

export async function verifyEscrowTerms(order, signed, { registry, confirmationMs }) {
  const { record: r, sellerSignature, buyerSignature } = capture(signed);
  check(isMarketOrder(order) && ["digital-on-delivery", "off-graph"].includes(order.fulfilment) &&
    order.terms === escrowTermsObject({ record: r, sellerSignature, buyerSignature }).id &&
    order.unit === r.unit && order.amount === r.amount && order.seller === r.seller &&
    (r.buyer === null || order.buyer === r.buyer) && order.at < r.deliver_by && order.at < r.expires);
  check(await verifies(r.seller, sellerSignature, "escrow-terms", r) &&
    (!r.buyer || await verifies(r.buyer, buyerSignature, "escrow-terms", r)));
  // A frozen currency may still have outstanding holds. Inspect its
  // registered policy without granting permission to move funds.
  const unit = registry.head(order.unit);
  const policy = registry.policy(order.unit, { includeFrozen: true });
  check(unit && unit.id === policy?.currency_id && publicKey(policy.operator) &&
    typeof confirmationMs === "function" && confirmationMs(order.unit) === r.confirmation_ms &&
    (unit.kind === "world" || (["platform", "provisional"].includes(unit.kind) && r.confirmation_ms === month)));
  const id = commitment("escrow-agreement", { order: order.id, terms: order.terms });
  const terms = Object.freeze({ ...r, id, order: order.id, terms: order.terms, buyer: order.buyer,
    hold_id: "escrow-" + id.split(".").at(-1), operator: policy.operator, fulfilment: order.fulfilment,
    at: order.at, valid_until: order.valid_until, fee: order.fee, fees: order.fees });
  verified.add(terms);
  return terms;
}

export function escrowFundable(terms, now) {
  return isEscrowTerms(terms) && epoch(now) && terms.at <= now &&
    now < terms.valid_until && now < terms.deliver_by && now < terms.expires;
}

const part = (kind, amount, milestone, evidence, reason) =>
  Object.freeze({ kind, amount: String(amount), milestone, evidence, reason });
const matches = (a, b) => !!b && a.kind === b.kind && a.amount === b.amount &&
  a.milestone === b.milestone && a.evidence === b.evidence && a.reason === b.reason;

function events(rows, names, terms, now) {
  const result = new Map();
  for (const row of rows) {
    check(names.has(row.milestone) && !result.has(row.milestone) && graph(row.id) &&
      epoch(row.at) && terms.at <= row.at && row.at <= now);
    result.set(row.milestone, row);
  }
  return result;
}

// A named split releases each milestone at its own delivery. A single
// allocation instead needs the funder's confirmation or the unit timeout.
// A beneficiary may voluntarily return any still-open allocation. When
// polling late, execute the first applicable deadline, never poll order.
function ordinary(terms, snapshot, now) {
  const names = new Set(terms.milestones.map(row => row.name));
  const deliveries = events(snapshot.delivery, names, terms, now);
  const confirmations = events(snapshot.confirmation, names, terms, now);
  const refunds = events(snapshot.refund, names, terms, now);
  const due = [];
  for (const { name, amount } of terms.milestones) {
    const delivery = deliveries.get(name), confirmation = confirmations.get(name), refund = refunds.get(name);
    if (delivery) check(delivery.at < terms.deliver_by && delivery.at < terms.expires);
    if (confirmation) check(delivery && confirmation.delivery === delivery.id && confirmation.at >= delivery.at);
    const release = (proof, reason) => part("release", amount, name, proof, reason);
    const deadline = delivery ? delivery.at + terms.confirmation_ms : terms.deliver_by;
    const schedule = (at, row) => due.push({ at, row });
    if (refund) schedule(refund.at, part("refund", amount, name, refund.id, "voluntary"));
    else if (delivery && terms.milestones.length > 1) schedule(delivery.at, release(delivery.id, "delivery"));
    else if (confirmation && confirmation.at < Math.min(terms.expires, deadline))
      schedule(confirmation.at, release(confirmation.id, "confirmation"));
    else if (now >= terms.expires && terms.expires <= deadline)
      schedule(terms.expires, part(terms.on_expiry, amount, name, terms.id, "expiry"));
    else if (now >= deadline) schedule(deadline, delivery ? release(delivery.id, "timeout") :
      part("refund", amount, name, terms.id, "non-delivery"));
  }
  // A late poll can encounter several deadlines at once. Equal times
  // retain the milestone order signed by the parties.
  return new Map(due.sort((a, b) => a.at - b.at).map(({ row }) => [row.milestone, row]));
}

// A resolved case controls the entire outstanding principal, including
// expiry while the funds were stayed. Allocate its signed split in the
// agreed milestone order. Retries consume precisely the committed prefix.
function adjudicated(decision, outstanding, now) {
  check(graph(decision.proof) && epoch(decision.at) && decision.at <= now);
  let release = amountOf(decision.release, true), refund = amountOf(decision.refund, true);
  const result = [];
  for (const { name, amount } of outstanding) {
    const total = amountOf(amount);
    const paid = release < total ? release : total;
    if (paid) result.push(part("release", paid, name, decision.proof, "decision"));
    if (paid < total) result.push(part("refund", total - paid, name, decision.proof, "decision"));
    release -= paid;
    refund -= total - paid;
  }
  check(release === 0n && refund === 0n);
  return result;
}

// snapshot must come from the authenticated journal and settled from the
// ledger. The host rechecks both at commit under the same hold lock.
export function escrowResolution(terms, { now, remaining, snapshot, settled }) {
  check(isEscrowTerms(terms) && isEscrowEvidence(snapshot) && snapshot.order === terms.order &&
    snapshot.agreement === terms.id && epoch(now) && now >= terms.at && Array.isArray(settled) &&
    settled.length <= terms.milestones.length + 1);
  const due = ordinary(terms, snapshot, now);
  const done = new Set(), split = [];
  let left = amountOf(terms.amount);
  for (const row of settled) {
    left -= amountOf(row.amount);
    if (row.reason === "decision") split.push(row);
    else {
      check(!split.length && !done.has(row.milestone) && matches(row, due.get(row.milestone)));
      done.add(row.milestone);
    }
  }
  check(left === amountOf(remaining, true));
  if (snapshot.dispute) {
    // The operator attested exactly which milestones were still open.
    // Equal amounts on different milestones are not interchangeable.
    const last = snapshot.actions.at(-1);
    const open = terms.milestones.filter(item => !done.has(item.name));
    check(last.at <= now && last.held.length === open.length &&
      open.every(({ name }, i) => name === last.held[i]));
  }
  if (snapshot.decision) {
    check(graph(snapshot.dispute) && !snapshot.disputed);
    const outstanding = terms.milestones.filter(item => !done.has(item.name));
    const plan = adjudicated(snapshot.decision, outstanding, now);
    check(split.every((row, i) => matches(row, plan[i])));
    return Object.freeze(plan.slice(split.length));
  }
  check(!split.length);
  if (snapshot.disputed || snapshot.dispute) return Object.freeze([]);
  return Object.freeze([...due.values()].filter(row => !done.has(row.milestone)));
}
