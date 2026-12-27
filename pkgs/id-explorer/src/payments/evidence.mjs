// Result signatures and decisions are later links in the *same* authority
// journal. Never edit an output, its signature, or the original entry.
import { commitment, verifies } from "./signing.mjs";
import { appPolicy } from "./app-policy.mjs";
import { transactionRoute } from "./case-routing.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

export const graphId = value => typeof value === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(value);
export const instrument = kind => ["freeze", "reversal", "revocation"].includes(kind);

// Machine-generated settlement slots share the ledger_nonce table with
// evidence. A receipt or escalation cannot reserve a future settlement.
export function evidenceNonce(nonce) {
  requireLedger(identifier(nonce) &&
    !/^(ctr|cyc|purchase|reverse|marketesc)-[0-9a-f]{64}$/.test(nonce) &&
    !/^fx-(give|take)-/.test(nonce), "reserved-evidence-nonce");
}

export function receiptPolicy(ops, at, policy) {
  const unilateral = ops.every(op => instrument(op.kind));
  const phase = ops.some(op => op.contingent === "all" || (op.kind === "hold" && op.custodian === "escrow") ||
    (op.order_id && op.rationale === "decision"));
  const type = unilateral ? "C" : phase ? "B" : "A";
  const timeout = policy.receipt_ms ?? 86_400_000;
  requireLedger(Number.isSafeInteger(timeout) && timeout > 0 && Number.isSafeInteger(at + timeout),
    "bad-receipt-policy");
  const parties = new Set();
  for (const op of ops) {
    for (const id of [op.from, op.to]) if (publicKey(id)) parties.add(id);
  }
  return { class: type, parties: [...parties], deadline: unilateral ? null : at + timeout };
}

// The projection includes the pre-#32537 ledger. Restrict failure visibility
// to an authenticated caller. An invalid signature must never inject rows
// into someone else's statement by naming them as the intended recipient.
export function statement(ledger, { account, after, limit }) {
  requireLedger(publicKey(account) && Number.isSafeInteger(after) && after >= 0 &&
    Number.isInteger(limit) && limit > 0 && limit <= 100, "bad-page");
  const physical = key => ledger.postingAccount ? ledger.postingAccount(key) : key;
  const owner = physical(account);
  const mine = key => key === account || (publicKey(key) && physical(key) === owner);
  const rows = ledger.sql.exec(`
    SELECT tx.rowid AS seq, tx.id FROM ledger_tx AS tx
    WHERE tx.rowid > ? AND (
      EXISTS (SELECT 1 FROM ledger_nonce n WHERE n.caller = ? AND n.id = tx.id)
      OR (json_extract(tx.data, '$.status') = 'settled' AND (
        EXISTS (SELECT 1 FROM json_each(tx.data, '$.outputs') line
          WHERE json_extract(line.value,'$.account') = ?)
        OR EXISTS (SELECT 1 FROM json_each(tx.data, '$.ops') leg
        WHERE ? IN (json_extract(leg.value,'$.from'), json_extract(leg.value,'$.to'),
                    json_extract(leg.value,'$.actor.principal'))
      )))) ORDER BY tx.rowid LIMIT ?`, after, account, owner, account, limit + 1).toArray();
  const items = rows.slice(0, limit).map(({ id }) => {
    const tx = ledger.transaction(id);
    const legs = tx.ops.filter(op => [op.from, op.to, op.actor.principal].some(mine));
    const counterparties = [...new Set(legs.flatMap(op => [op.from, op.to])
      .filter(other => publicKey(other) && !mine(other)))];
    return { tx_id: id, at: tx.at, status: tx.status, reason: tx.reason, counterparties,
      ops: legs, outputs: tx.outputs.filter(line => line.account === owner),
      obligations: (tx.obligations ?? []).filter(item => [item.from, item.to].some(mine)),
      reversed_by: tx.reversed_by ?? null };
  });
  return { items, next: rows.length > limit ? rows[limit - 1].seq : null };
}

export function verification(ledger, id, now = Date.now()) {
  requireLedger(graphId(id), "bad-transaction");
  const tx = ledger.transaction(id);
  if (tx?.status !== "settled") return null;
  // Private intent data, e.g. hold terms, never appears in this lookup.
  // The projected reverse link was not signed as part of the original.
  const { ops, reversed_by, signature, ...record } = tx;
  const policy = record.receipt ?? receiptPolicy(ops, tx.at, ledger.policy);
  const events = ledger.sql.exec(`
    SELECT l.event FROM ledger_evidence e JOIN ledger_log l ON l.seq = e.seq
    WHERE e.tx_id=? ORDER BY e.seq`, id).toArray().map(row => JSON.parse(row.event));
  const by = state => events.filter(e => e.record.state === state);
  const after = by("after"), contests = by("contest"), appeals = by("appeal");
  const receipts = policy.parties.map(account => {
    const evidence = after.find(e => e.record.detail.record.account === account) ?? null;
    const contested = contests.some(e => e.record.detail.record.account === account);
    const state = policy.class === "C" ? "not-expected" : evidence ? "signed" :
      now >= policy.deadline ? "absent" : "pending";
    return { account, state, evidence, contested };
  });
  const recording = ledger.read("SELECT target FROM ledger_recordings WHERE tx_id=?", id)?.target ?? null;
  return { record, signature, digest: commitment("outputs", record), policy, receipts, contests, appeals, recording,
    reversed_by: reversed_by ?? null };
}

function shape(value, fields) {
  requireLedger(value && typeof value === "object" && !Array.isArray(value) &&
    Object.keys(value).length === fields.length && fields.every(key => Object.hasOwn(value, key)), "bad-proof");
}

export async function attest(ledger, action, body) {
  shape(body, ["record", "signature"]);
  const { record, signature } = body;
  const at = Date.now();
  requireLedger(record?.unit === ledger.unit && publicKey(record.account) && graphId(record.tx_id) &&
    graphId(record.digest) && identifier(record.idempotency_key) && Number.isSafeInteger(record.valid_until) &&
    !ledger.policy.disabled_keys?.includes(record.account), "bad-proof");
  const { account, tx_id, idempotency_key: nonce } = record;
  evidenceNonce(nonce);
  const admission = appPolicy(ledger.env, ledger.unit, { account }, at);
  const tx = verification(ledger, tx_id, at);
  requireLedger(tx && record.digest === tx.digest, "wrong-result");
  const fields = ["unit", "tx_id", "account", "digest", "idempotency_key", "valid_until"];
  if (action === "after" && tx.policy.class === "B") {
    fields.push("next_intent");
    requireLedger(graphId(record.next_intent), "missing-next-phase");
  }
  if (action === "contest" || action === "appeal") {
    fields.push("rationale");
    requireLedger(identifier(record.rationale), "missing-rationale");
  }
  if (action === "appeal") {
    fields.push("decision", "contest_id", "admin_id", "capability_id");
    requireLedger(account === ledger.policy.operator && record.admin_id === (ledger.policy.admin_id ?? account) &&
      identifier(record.capability_id) && record.capability_id === ledger.policy.operator_capability &&
      !ledger.policy.revoked_grants?.includes(record.capability_id) && graphId(record.contest_id) &&
      ["upheld", "denied"].includes(record.decision), "operator-only");
  }
  shape(record, fields);
  requireLedger(await verifies(account, signature, action, record), "bad-signature");
  const prior = ledger.read("SELECT id FROM ledger_nonce WHERE caller=? AND nonce=?", account, nonce);
  if (prior) {
    const saved = ledger.read("SELECT event FROM ledger_log WHERE hash=?", prior.id);
    const event = saved && JSON.parse(saved.event);
    requireLedger(event?.record.state === action && event.record.detail.signature === signature,
      "idempotency-conflict");
    return event;
  }
  requireLedger(at < record.valid_until, "expired");
  const party = tx.receipts.find(item => item.account === account);
  const detail = { record, signature };
  const referral = () => {
    const gate = transactionRoute(ledger, tx_id);
    return gate?.routes.contestReferral(ledger, tx_id, record.contest_id, gate.world);
  };
  if (admission.bindings.length) detail.app_bindings = admission.bindings;
  let thaw;
  if (action === "after") {
    requireLedger(party && tx.policy.class !== "C" && !party.evidence, "unexpected-signature");
    detail.late = at >= tx.policy.deadline;
  } else if (action === "contest") {
    requireLedger(party && !party.contested, "unexpected-contestation");
  } else {
    const contest = tx.contests.find(event => event.hash === record.contest_id);
    requireLedger(action === "appeal" && contest &&
      !tx.appeals.some(event => event.record.detail.record.contest_id === record.contest_id), "bad-appeal");
    const forwarding = referral();
    if (forwarding) detail.forwarding = forwarding;
    const target = contest.record.detail.record.account;
    if (record.decision === "upheld" && ledger.account(target).frozen_by === tx_id) {
      thaw = ledger.account(target);
      delete thaw.frozen_by;
      detail.unfrozen = target;
    }
  }
  const { count, tip } = ledger.tip();
  const entry = await ledger.record("event", { seq: count + 1, previous: tip, at, tx_id, state: action, detail });
  const event = { ...entry, hash: commitment("entry", entry) };
  await ledger.schedule(at);
  ledger.storage.transactionSync(() => {
    requireLedger(admission.current(), "app-binding-changed");
    if (action === "appeal") requireLedger(detail.forwarding === referral(), "reviewer-changed");
    ledger.sql.exec("INSERT INTO ledger_nonce VALUES (?,?,?)", account, nonce, event.hash);
    ledger.sql.exec("INSERT INTO ledger_log VALUES (?,?,?)", count + 1, event.hash, JSON.stringify(event));
    ledger.sql.exec("INSERT INTO ledger_evidence VALUES (?,?)", tx_id, count + 1);
    if (thaw) ledger.save("account:" + thaw.id, thaw);
  });
  return event;
}
