// #32569. The wallet owns the trust pins and the original private proposal.
// A server response cannot choose the key, account or transaction under
// review. No private terms or delegation chains escape into the prompt.
import { verifyAppTransaction } from "./app-policy.mjs";
import { bundleIntent } from "./bundle-terms.mjs";
import { verifyContractProof } from "./contract-proof.mjs";
import { checkCycle, cycleLeg } from "./cycle-legs.mjs";
import { evidenceNonce, graphId, receiptPolicy } from "./evidence.mjs";
import { commitment, verifies, verifyParties } from "./signing.mjs";
import { amountOf, identifier, publicKey, requireLedger } from "./stage.mjs";

const reviews = new WeakMap();
export const isPhaseReview = value => reviews.has(value);
const check = ok => requireLedger(ok, "invalid-phase");
const same = (a, b) => commitment("phase-field", a) === commitment("phase-field", b);
const time = value => Number.isSafeInteger(value) && value >= 0;
const own = (object, key) => Object.hasOwn(object, key);
function exact(object, keys) {
  check(object && Object.getPrototypeOf(object) === Object.prototype &&
    Reflect.ownKeys(object).length === keys.length && keys.every(k => {
      const d = Object.getOwnPropertyDescriptor(object, k);
      return d?.enumerable && own(d, "value");
    }));
}

// Verify both signatures on existing linked evidence. Neither an unsigned
// "signed" flag nor an unrelated contest may suppress this party's review.
async function prior(event, state, result, account) {
  const { record: output, digest } = result;
  const { record, signature, hash } = event;
  const { unit, authority, tx_id } = output;
  check(record.unit === unit && record.authority === authority && record.tx_id === tx_id &&
    record.state === state && time(record.at) && record.at >= output.at &&
    hash === commitment("entry", { record, signature }) && await verifies(authority, signature, "event", record));
  const { record: message, signature: proof } = record.detail;
  const next = state === "after" && output.receipt.class === "B";
  exact(message, ["unit", "tx_id", "account", "digest", "idempotency_key", "valid_until",
    ...(next ? ["next_intent"] : []), ...(state === "contest" ? ["rationale"] : [])]);
  check(message.unit === unit && message.tx_id === tx_id && message.digest === digest &&
    message.account === account && identifier(message.idempotency_key) &&
    time(message.valid_until) && message.valid_until > record.at &&
    (state === "contest" ? identifier(message.rationale) :
      output.receipt.class !== "C" && (!next || graphId(message.next_intent))) &&
    await verifies(account, proof, state, message));
  return message;
}

async function linked(result, account) {
  const { policy, receipts, contests } = result;
  check(Array.isArray(receipts) && receipts.length === policy.parties.length &&
    receipts.every((item, i) => item.account === policy.parties[i]) &&
    Array.isArray(contests) && contests.length <= receipts.length);
  const row = receipts.find(item => item.account === account);
  const ownContests = contests.filter(event => event.record.detail.record.account === account);
  check(ownContests.length <= 1 && row.contested === (ownContests.length === 1));
  if (row.contested) await prior(ownContests[0], "contest", result, account);
  const acknowledged = row.evidence !== null;
  check(acknowledged ? row.state === "signed" : policy.class === "C" ?
    row.state === "not-expected" : ["pending", "absent"].includes(row.state));
  const message = acknowledged && await prior(row.evidence, "after", result, account);
  return { acknowledged, contested: row.contested, next_intent: message?.next_intent ?? null };
}

async function before(request, result, trust) {
  const { intent } = request;
  const { ops, unit, idempotency_key: nonce, caller, submission_id } = intent;
  const { record, signature } = result;
  const { policy, source, registry } = trust;
  const intentHash = commitment("intent", intent);
  const supported = ["unit", "tx_id", "submission_id", "intent_hash", "at", "authority", "status",
    "reason", "outputs", "receipt", "reversal_at", "bundle", "contract", "cycle", "market", "escrow",
    "currency_id", "registry_head", "proposal_hash", "app_bindings", "phases", "instruments", "obligations"];
  check(Object.keys(record).every(key => supported.includes(key)));
  check(unit === record.unit && publicKey(caller) && (source === undefined || caller === source) &&
    identifier(nonce) && identifier(submission_id) && submission_id === record.submission_id &&
    time(intent.valid_until) && record.at < intent.valid_until && record.intent_hash === intentHash &&
    record.tx_id === commitment("transaction", { unit, caller, nonce, intentHash }) &&
    Array.isArray(ops) && ops.length > 0 && ops.length <= 64 &&
    (!policy.currency_id || policy.currency_id === record.currency_id) &&
    (!policy.registry_head || policy.registry_head === record.registry_head));
  if (own(record, "proposal_hash") || own(record, "contract") || policy.bindings)
    check(record.proposal_hash === commitment("proposal", request));
  if (own(record, "contract")) {
    exact(request, ["intent", "contract_proof"]);
    check(typeof request.contract_proof === "string" &&
      await verifyContractProof(request, record.contract, record.at, record.cycle));
  } else {
    check(!own(record, "cycle") && !/^(ctr|cyc)-[0-9a-f]{64}$/.test(nonce) &&
      !/^(ctr|cyc)-[0-9a-f]{64}$/.test(submission_id));
    if (own(record, "bundle")) {
      exact(request, ["intent", "signatures"]);
      const parties = new Set(bundleIntent(intent).ops.flatMap(op => [op.from, op.to]));
      check(Array.isArray(request.signatures) && request.signatures.length === parties.size);
      for (const proof of request.signatures) {
        exact(proof, ["signer", "signature"]);
        check(parties.delete(proof.signer) && await verifies(proof.signer, proof.signature, "intent", intent));
      }
    } else await verifyParties(request, policy, record.at);
  }
  if (own(record, "app_bindings") || (policy.require_app_bindings &&
    ops.some(op => op.actor.mode !== "direct" || op.proposal))) {
    const tx = { ...record, signature, ops };
    check(registry && await verifyAppTransaction(registry, { tx, proposal: request }, record.authority));
  }
}

function market(op, record, hold) {
  const { market, escrow } = record;
  check(graphId(op.order_id) && market.order === op.order_id && market.listing === (op.listing_id ?? null) &&
    market.buyer === op.from && market.seller === (hold?.beneficiary ?? op.to) &&
    market.amount === (hold?.amount ?? op.amount));
  if (op.kind === "marketplace-order") {
    check(!own(record, "escrow") && market.fee === op.fee);
    return;
  }
  const terms = hold ?? op;
  check(escrow.hold_id === op.hold_id && escrow.agreement === terms.conditions &&
    escrow.agreement === commitment("escrow-agreement", { order: op.order_id, terms: escrow.terms }) &&
    escrow.expires === terms.expires && escrow.on_expiry === terms.on_expiry &&
    terms.custodian === "escrow" && escrow.reason === (op.rationale ?? null));
}

// Compare ordered movements rather than net amounts. No private balance
// read is needed. A historical hold identifies its custodian and payee.
// A release within this same atomic unit consumes the staged reservation.
async function compare(ops, record, trust) {
  const bundled = own(record, "bundle");
  if (own(record, "contract")) check(bundled);
  if (bundled) {
    check(record.bundle.id === record.intent_hash && !record.app_bindings);
    checkCycle({ visibility: "public", policy: record.receipt, at: record.at, legs: ops.map(cycleLeg),
      postings: record.outputs, bundle: record.bundle });
  }
  const orders = ops.filter(op => own(op, "order_id"));
  check(orders.length ? ops.length === 1 : !own(record, "market") && !own(record, "escrow"));
  const addresses = new Map();
  function wallet(key) {
    if (!publicKey(key) || !trust.treasury || bundled) return key;
    if (!addresses.has(key)) {
      const address = trust.treasury(key, record.at);
      check(publicKey(address));
      addresses.set(key, address);
    }
    return addresses.get(key);
  }
  const lines = [], holds = new Map(), instruments = [], obligations = [];
  const opened = new Set(), phases = new Map();
  const fees = trust.policy.fees;
  let flat = fees ? amountOf(fees.flat, true) : 0n;
  for (const op of ops) {
    const { kind, hold_id } = op;
    const from = wallet(op.from), to = wallet(op.to);
    const post = (account, value, balance = "available", label = kind) =>
      lines.push({ account, kind: label, balance, amount: String(value) });
    const instrument = detail => instruments.push({ kind, from, admin_id: op.actor.admin_id,
      capability_id: op.actor.capability_id, ...(op.rationale !== undefined && { rationale: op.rationale }), ...detail });
    if (kind === "object-transfer") { check(bundled); continue; }
    if (kind === "freeze") { check(publicKey(from)); instrument(); continue; }
    const n = amountOf(op.amount), fee = amountOf(op.fee ?? "0", true);
    check(fee <= n);
    if (["transfer", "grant", "charge", "marketplace-order"].includes(kind)) {
      check(publicKey(from) && publicKey(to) && from !== to);
      if (kind === "marketplace-order") market(op, record);
      else if (fees) {
        check(Number.isInteger(fees.bps) && fees.bps >= 0 && fees.bps <= 10000 &&
          fee === n * BigInt(fees.bps) / 10000n + flat);
        flat = 0n;
      }
      post(from, -n);
      post(to, n - fee);
      post("fees", fee, "available", "fee");
    } else if (kind === "issuance" || kind === "purchase-issuance") {
      check(from === "issuance" && publicKey(to));
      post(from, -n);
      post(to, n);
    } else if (kind === "hold") {
      const custodian = wallet(op.custodian ?? op.from);
      check(identifier(hold_id) && !holds.has(hold_id) && publicKey(from) && publicKey(to) &&
        from !== to && (custodian === from || custodian === "escrow") &&
        time(op.expires) && op.expires > record.at && ["release", "refund"].includes(op.on_expiry) &&
        typeof op.conditions === "string" && op.conditions.length > 0 && op.conditions.length <= 256);
      if (orders.length) market(op, record);
      opened.add(hold_id);
      holds.set(hold_id, { ...op, owner: from, beneficiary: to, custodian, remaining: op.amount, state: "open" });
      post(from, -n);
      post(custodian, n, "held");
    } else if (["release", "refund", "conversion"].includes(kind)) {
      const hold = holds.get(hold_id) ?? trust.hold?.(hold_id);
      check(identifier(hold_id) && hold?.hold_id === hold_id && hold.state === "open" &&
        time(hold.expires) && ["release", "refund"].includes(hold.on_expiry) &&
        hold.owner === from && (hold.custodian === from || hold.custodian === "escrow") &&
        hold.order_id === op.order_id && (record.cycle === undefined || hold.custodian === from));
      const left = amountOf(hold.remaining) - n;
      check(left >= 0n && (!fee || (kind === "release" && hold.order_id)));
      if (kind === "conversion") check(to === "revoked" && hold.custodian === "escrow" && !left &&
        hold.conditions === "id.fx/v1/" + op.exchange_id && hold.purchase_id === op.purchase_id &&
        hold.issuance === op.issuance);
      else check(to === (kind === "release" ? hold.beneficiary : hold.minted ? "issuance" : from));
      if (orders.length) market(op, record, hold);
      const exchange = /^fx-(give|take)-/.test(hold_id);
      if (exchange) {
        const order = hold.conditions.slice("id.fx/v1/".length);
        check(graphId(order) && hold.conditions === "id.fx/v1/" + order &&
          hold_id.endsWith("-" + order.split(".").at(-1)) && !left);
      } else if (!orders.length && record.at >= hold.expires) check(kind === hold.on_expiry && !left);
      if (kind === "release" && hold.custodian === "escrow" && !orders.length &&
        !opened.has(hold_id) && record.at < hold.expires && !exchange)
        phases.set(hold_id, op.from);
      post(hold.custodian, -n, "held");
      post(to, n - fee);
      if (kind === "release" && hold.order_id) post("fees", fee, "available", "fee");
      holds.set(hold_id, { ...hold, remaining: String(left) });
    } else if (kind === "revocation") {
      check(to === "revoked" && (publicKey(from) || from === "fees"));
      post(from, -n);
      post(to, n);
      instrument({ to, amount: op.amount, ...(op.freeze_id && { freeze_id: op.freeze_id }) });
    } else if (kind === "reversal") {
      const tx = trust.transaction?.(op.reversal_of);
      const sale = tx?.ops?.[0];
      check(tx?.tx_id === op.reversal_of && tx.status === "settled" && tx.unit === record.unit &&
        tx.ops.length === 1 && ["transfer", "charge", "grant"].includes(sale.kind) &&
        wallet(sale.from) === to && wallet(sale.to) === from && sale.amount === op.amount);
      const detail = { to, amount: op.amount, reversal_of: op.reversal_of };
      instrument(detail);
      if (record.obligations?.some(o => o.reversal_of === op.reversal_of))
        obligations.push({ from, ...detail, reason: "unreachable" });
      else {
        const originalFee = amountOf(sale.fee ?? "0", true);
        check(originalFee <= n);
        post(to, n);
        post(from, originalFee - n);
        post("fees", -originalFee);
      }
    } else check(false);
  }
  check(same(lines, record.outputs) && same(instruments, record.instruments ?? []) &&
    same(obligations, record.obligations ?? []));
  // Every discretionary pooled release consumes the owner's countersigned
  // authorization for this exact intent. A partial release opens a new B.
  const expected = receiptPolicy(ops, record.at, trust.policy);
  if (!phases.size) check(!own(record, "phases"));
  else {
    check(Array.isArray(record.phases) && record.phases.length === phases.size);
    let i = 0;
    for (const [id, owner] of phases) {
      const ref = record.phases[i++];
      exact(ref, ["hold_id", "previous", "after"]);
      check(ref.hold_id === id && graphId(ref.previous) && ref.previous !== record.tx_id && graphId(ref.after));
      const result = structuredClone(await trust.lookup(ref.previous));
      const previous = result.record;
      check(previous.unit === record.unit && previous.authority === record.authority &&
        previous.tx_id === ref.previous && previous.status === "settled" && previous.at <= record.at &&
        previous.receipt.class === "B" && same(previous.receipt, result.policy) &&
        result.digest === commitment("outputs", previous) &&
        await verifies(record.authority, result.signature, "outputs", previous));
      const evidence = result.receipts.find(p => p.account === owner)?.evidence;
      const confirmation = await linked(result, owner);
      check(!confirmation.contested && !result.reversed_by &&
        confirmation.next_intent === record.intent_hash && evidence.hash === ref.after &&
        evidence.record.at <= record.at);
      if (holds.get(id).remaining !== "0") expected.class = "B";
    }
  }
  check(same(record.receipt, expected));
}

// policy, registry, treasury(key, at), hold(id), lookup(tx) and transaction(id) are
// trusted historical adapters at settlement, never data from the proposal.
// Missing history cannot authorize a result signature.
export async function reviewPhase({ unit, authority, account, tx_id, verification, proposal,
  policy = {}, source, registry, treasury, hold, transaction, lookup, now = Date.now }) {
  check(identifier(unit) && publicKey(authority) && publicKey(account) && graphId(tx_id) &&
    typeof now === "function" && (!own(policy, "authority") || policy.authority === authority));
  const result = structuredClone(verification);
  const request = structuredClone(proposal);
  const trust = { policy: structuredClone(policy), source, registry, treasury, hold, transaction, lookup };
  const { record, signature, digest } = result;
  check(record?.authority === authority && record.unit === unit && record.tx_id === tx_id &&
    record.status === "settled" && record.reason === null && time(record.at) &&
    digest === commitment("outputs", record) && await verifies(authority, signature, "outputs", record));
  const receipt = record.receipt;
  exact(receipt, ["class", "parties", "deadline"]);
  check(same(receipt, result.policy) && ["A", "B", "C"].includes(receipt.class) &&
    (receipt.class === "C" ? receipt.deadline === null : time(receipt.deadline) && receipt.deadline > record.at) &&
    Array.isArray(receipt.parties) && receipt.parties.length <= 128 && receipt.parties.every(publicKey) &&
    new Set(receipt.parties).size === receipt.parties.length && receipt.parties.includes(account));
  const history = await linked(result, account);
  let reason = "intent-mismatch";
  try {
    await before(request, result, trust);
    reason = "output-mismatch";
    await compare(request.intent.ops, record, trust);
    reason = null;
  } catch {
    // The authority authenticated this output set for this party. Only
    // contestation is safe when the private proof or movements disagree.
  }
  const matches = reason === null;
  const action = history.contested ? "none" : !matches || receipt.class === "C" ? "contest" :
    history.acknowledged ? "none" : "after";
  Object.freeze(receipt.parties);
  const review = Object.freeze({ unit, authority, account, tx_id, digest, policy: Object.freeze(receipt),
    action, matches, reason, at: record.at, ...history });
  reviews.set(review, now);
  return review;
}

// A matching output can still be disputed by the wallet holder. This
// explicit transition cannot authorize a receipt, a phase or a payment.
export function contestPhase(review) {
  check(isPhaseReview(review) && review.action === "after" && review.matches);
  const choice = Object.freeze({ ...review, action: "contest" });
  reviews.set(choice, reviews.get(review));
  return choice;
}

// The host supplies an independently approved next intent. Neither a
// server hint nor an app-controlled flag can change the signing domain.
export function phaseMessage(review, options) {
  check(isPhaseReview(review) && review.action !== "none");
  const contest = review.action === "contest", next = !contest && review.policy.class === "B";
  exact(options, ["idempotency_key", "valid_until", ...(contest ? ["rationale"] : next ? ["next_intent"] : [])]);
  const { idempotency_key, valid_until, next_intent, rationale } = options;
  evidenceNonce(idempotency_key);
  const at = reviews.get(review)();
  check(identifier(idempotency_key) && time(at) && time(valid_until) && valid_until > at &&
    (contest ? identifier(rationale) : review.matches && (!next || graphId(next_intent))));
  const { unit, account, tx_id, digest } = review;
  return Object.freeze({ unit, tx_id, account, digest, idempotency_key, valid_until,
    ...(contest ? { rationale } : next ? { next_intent } : {}) });
}
