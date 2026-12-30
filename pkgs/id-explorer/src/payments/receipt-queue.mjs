// The durable source is the settlement and its append-only evidence. This
// includes earlier settlements and needs no independent "dequeue" write.
// Absence and escalation are never resolution events.
//
// Each route requires its own same-named caller scope. GET queue returns
// pending and absent receipts for the caller. POST escalate signs the
// result digest, transaction, unit, account, nonce, expiry and target with
// domain "escalate". GET escalations serves the operator ("site") or an
// eligible member of the unit's trusted world_owners list ("world").
// The list is bounded to 32 keys per event. A single-world matter needs
// a world-only request and the administrator's referral before site review.
// Both reads use the statement cursor format, with no account selector.
import { evidenceNonce, graphId, verification } from "./evidence.mjs";
import { appPolicy } from "./app-policy.mjs";
import { transactionRoute } from "./case-routing.mjs";
import { commitment, verifies } from "./signing.mjs";
import { identifier, publicKey, requireLedger } from "./stage.mjs";

const active = (policy, id) => publicKey(id) && !policy.disabled_keys?.includes(id);
const site = policy => active(policy, policy.operator) && identifier(policy.operator_capability) &&
  !policy.revoked_grants?.includes(policy.operator_capability) ? policy.operator : null;
function world(policy) {
  const owners = policy.world_owners;
  if (!Array.isArray(owners) || owners.length > 32 || !owners.every(publicKey)) return [];
  return [...new Set(owners.filter(id => active(policy, id)))];
}

export function mayReview(policy, account) {
  return publicKey(account) && (account === site(policy) || world(policy).includes(account));
}

function page(ledger, account, after, limit) {
  requireLedger(active(ledger.policy, account) && Number.isSafeInteger(after) && after >= 0 &&
    Number.isInteger(limit) && limit > 0 && limit <= 100, "bad-page");
}

function openReceipt(ledger, tx_id, account, now) {
  const tx = verification(ledger, tx_id, now);
  const party = tx?.receipts.find(item => item.account === account);
  requireLedger(party && ["A", "B"].includes(tx.policy.class) &&
    !party.evidence && !party.contested, "not-queued");
  return { tx_id, at: tx.record.at, digest: tx.digest, recording: tx.recording, class: tx.policy.class,
    state: party.state, deadline: tx.policy.deadline };
}

function history(ledger, id, account) {
  return ledger.sql.exec(`
    SELECT l.event FROM ledger_escalation e JOIN ledger_log l ON l.seq = e.seq
    WHERE e.tx_id = ? AND e.account = ? ORDER BY e.seq`, id, account)
    .toArray().map(row => JSON.parse(row.event));
}

function route(ledger, tx_id, account, target) {
  const gate = transactionRoute(ledger, tx_id);
  const admin = target !== "world" ? site(ledger.policy) : null;
  let owners = target !== "site" ? world(ledger.policy) : [];
  if (gate) owners = gate.routes.reviewers(gate.world, owners);
  requireLedger((target === "world" || admin) && (target === "site" || owners.length), "unavailable-reviewer");
  const forwarding = gate && admin ?
    gate.routes.queueReferral(ledger, tx_id, account, gate.world, history(ledger, tx_id, account)) : null;
  return { site: admin, world: owners, ...(gate && { world_id: gate.world }), ...(forwarding && { forwarding }) };
}

function visible(ledger, event, account) {
  const { tx_id, detail } = event.record;
  const gate = transactionRoute(ledger, tx_id);
  if (!gate) return !detail.world_id;
  if (gate.world !== detail.world_id) return false;
  if (account === detail.site) {
    const owner = detail.record.account;
    return detail.forwarding && detail.forwarding ===
      gate.routes.queueReferral(ledger, tx_id, owner, gate.world, history(ledger, tx_id, owner));
  }
  return gate.routes.reviewers(gate.world, detail.world).includes(account);
}

// Filter resolved parties before pagination. The only SQL fragments passed
// here are column names or a bound parameter, never caller-supplied text.
const unresolved = (id, account) => `NOT EXISTS (
  SELECT 1 FROM ledger_evidence evidence JOIN ledger_log l ON l.seq = evidence.seq
  WHERE evidence.tx_id = ${id}
    AND json_extract(l.event, '$.record.state') IN ('after','contest')
    AND json_extract(l.event, '$.record.detail.record.account') = ${account})`;

export function queue(ledger, { account, after, limit }, now = Date.now()) {
  return selectQueue(ledger, account, after, limit, now, null);
}

// An authorized notification can refer to a later page. Use the same
// pending-party predicate as the queue, scoped by the transaction index.
// The selection cursor is derived only for a visible, unresolved receipt.
export function pendingReceipt(ledger, { account, tx_id }, now = Date.now()) {
  requireLedger(graphId(tx_id), "bad-transaction");
  return selectQueue(ledger, account, 0, 1, now, tx_id);
}

function selectQueue(ledger, account, after, limit, now, target) {
  page(ledger, account, after, limit);
  // A pre-receipt transaction uses the same original from/to parties as
  // receiptPolicy. No failed proposal can inject a queue item.
  const rows = ledger.sql.exec(`
    SELECT tx.rowid AS seq, tx.id FROM ledger_tx tx
    WHERE tx.rowid > ? ${target ? "AND tx.id = ?" : ""}
      AND json_extract(tx.data, '$.status') = 'settled'
      AND ((json_extract(tx.data,'$.receipt.class') IN ('A','B') AND EXISTS (
          SELECT 1 FROM json_each(tx.data,'$.receipt.parties') p WHERE p.value = ?))
        OR (json_type(tx.data,'$.receipt') IS NULL AND EXISTS (
          SELECT 1 FROM json_each(tx.data,'$.ops') op
          WHERE ? IN (json_extract(op.value,'$.from'),json_extract(op.value,'$.to')))
          AND EXISTS (SELECT 1 FROM json_each(tx.data,'$.ops') leg
            WHERE json_extract(leg.value,'$.kind') NOT IN ('freeze','reversal','revocation'))))
      AND ${unresolved("tx.id", "?")}
    ORDER BY tx.rowid LIMIT ?`, after, ...(target ? [target] : []), account, account, account, limit + 1).toArray();
  const items = rows.slice(0, limit).map(({ id }) => ({
    ...openReceipt(ledger, id, account, now),
    escalations: history(ledger, id, account).map(({ hash, record }) =>
      ({ id: hash, at: record.at, target: record.detail.record.target })),
  }));
  if (target) return items.length ? { item: items[0], after: rows[0].seq - 1 } : { item: null };
  return { items, next: rows.length > limit ? rows[limit - 1].seq : null };
}

// A reviewer must be both a recipient selected at escalation and an active
// holder of that same role today. Rotation cannot expose earlier referrals.
export function escalations(ledger, { account, after, limit }) {
  page(ledger, account, after, limit);
  requireLedger(mayReview(ledger.policy, account), "reviewer-only");
  const rows = ledger.sql.exec(`
    SELECT e.seq, event.event FROM ledger_escalation e JOIN ledger_log event ON event.seq = e.seq
    WHERE e.seq > ? AND (
      json_extract(event.event, '$.record.detail.site') = ?
      OR EXISTS (SELECT 1 FROM json_each(event.event, '$.record.detail.world') owner WHERE owner.value = ?))
      AND ${unresolved("e.tx_id", "e.account")}
    ORDER BY e.seq LIMIT ?`, after, account === site(ledger.policy) ? account : null,
    world(ledger.policy).includes(account) ? account : null, limit + 1).toArray();
  return { items: rows.slice(0, limit).map(row => JSON.parse(row.event)).filter(e => visible(ledger, e, account)),
    next: rows.length > limit ? rows[limit - 1].seq : null };
}

function exact(value, keys) {
  return value && typeof value === "object" && !Array.isArray(value) &&
    Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}

// Called on the same serialized ledger lane as submit, after and contest.
// Escalation is private. Only its signed journal commitment is checkpointed.
export async function escalate(ledger, body) {
  requireLedger(exact(body, ["record", "signature"]), "bad-escalation");
  const { record, signature } = body;
  requireLedger(exact(record, ["unit", "tx_id", "account", "digest", "idempotency_key", "valid_until", "target"]),
    "bad-escalation");
  const { account, tx_id, idempotency_key: nonce, target } = record;
  evidenceNonce(nonce);
  const admission = appPolicy(ledger.env, ledger.unit, { account });
  requireLedger(record.unit === ledger.unit && active(ledger.policy, account) &&
    graphId(tx_id) && graphId(record.digest) && identifier(nonce) && Number.isSafeInteger(record.valid_until) &&
    ["site", "world", "both"].includes(target) && await verifies(account, signature, "escalate", record),
    "bad-escalation");

  const prior = ledger.read("SELECT id FROM ledger_nonce WHERE caller=? AND nonce=?", account, nonce);
  if (prior) {
    const row = ledger.read("SELECT event FROM ledger_log WHERE hash=?", prior.id);
    const saved = row && JSON.parse(row.event);
    requireLedger(saved?.record.state === "escalate" && saved.record.detail.signature === signature,
      "idempotency-conflict");
    return saved;
  }
  const at = Date.now();
  requireLedger(at < record.valid_until, "expired");
  requireLedger(openReceipt(ledger, tx_id, account, at).digest === record.digest, "wrong-result");
  const recipients = route(ledger, tx_id, account, target);
  // At most one request per audience. Site and world can be requested
  // separately or together. Exact retries above remain valid after closure.
  for (const event of history(ledger, tx_id, account)) {
    const previous = event.record.detail.record.target;
    requireLedger(previous !== target && previous !== "both" && target !== "both", "already-escalated");
  }
  const { count, tip } = ledger.tip();
  const entry = await ledger.record("event", { seq: count + 1, previous: tip, at, tx_id, state: "escalate",
    detail: { record, signature, ...recipients,
      ...(admission.bindings.length && { app_bindings: admission.bindings }) } });
  const event = { ...entry, hash: commitment("entry", entry) };
  await ledger.schedule(at);
  ledger.storage.transactionSync(() => {
    requireLedger(admission.current(), "app-binding-changed");
    requireLedger(commitment("receipt-route", recipients) ===
      commitment("receipt-route", route(ledger, tx_id, account, target)), "reviewer-changed");
    ledger.sql.exec("INSERT INTO ledger_nonce VALUES (?,?,?)", account, nonce, event.hash);
    ledger.sql.exec("INSERT INTO ledger_log VALUES (?,?,?)", count + 1, event.hash, JSON.stringify(event));
    ledger.sql.exec("INSERT INTO ledger_escalation VALUES (?,?,?)", tx_id, account, count + 1);
  });
  return event;
}
