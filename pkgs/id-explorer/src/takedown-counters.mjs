// #32531. Only the authenticated account catalog dispatches these private
// commands. Sending deposits a notice in the affected owner's local inbox.
// There is no mail, remote dispatch, public route or automatic temporary lift.
import { initializeResponseAccess, responseAccess } from "./account-response-access.mjs";
import { activeAccount } from "./namespace-state.mjs";
import { record } from "./account-notification-events.mjs";
import { logLift, logOutcome } from "./takedown-transparency.mjs";
import { validPersonID } from "./linked-ids.mjs";
import { initializeDisputes, applyCounterDispute } from "./namespace-disputes.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { stableId } from "./namespace-registry.mjs";

const graph = id => typeof id === "string" && stableId.test(id);
const group = owner => typeof owner === "string" && owner.startsWith("group:") && graph(owner.slice(6));
const ownerCommands = ["counter", "request-lift", "evidence", "appeal", "plea", "representative"];
const operations = {
  plea: "kind,reason", representative: "agent,reason",
  delay: "reason,until", send: "", counter: "evidence", "request-lift": "reason",
  "decide-lift": "approve,reason", screen: "accepted,rationale", extend: "rationale",
  evidence: "evidence", decide: "outcome,rationale", appeal: "evidence",
};

function check(ok) {
  if (!ok) throw Error("takedown-intake-refused");
}

export function initializeCounters(sql) {
  initializeDisputes(sql);
  initializeResponseAccess(sql);
  sql(`CREATE TABLE IF NOT EXISTS takedown_notices(
    seq INTEGER PRIMARY KEY, decision TEXT UNIQUE NOT NULL REFERENCES takedown_decisions(id),
    owner TEXT NOT NULL, prior TEXT NOT NULL, delayed INTEGER, sent TEXT, dispute TEXT UNIQUE,
    requested TEXT, effect TEXT, updated INTEGER NOT NULL)`);
  sql("CREATE INDEX IF NOT EXISTS notice_outbox ON takedown_notices(sent,seq)");
  sql("CREATE INDEX IF NOT EXISTS notice_owner ON takedown_notices(owner,seq)");
  sql(`CREATE TABLE IF NOT EXISTS takedown_review_events(
    seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, decision TEXT NOT NULL REFERENCES takedown_notices(decision),
    actor TEXT NOT NULL, nonce TEXT NOT NULL, signed TEXT NOT NULL, review TEXT NOT NULL, receipt TEXT NOT NULL,
    dispute TEXT, effect TEXT, reconsidered TEXT, UNIQUE(actor,nonce))`);
  sql(`CREATE TABLE IF NOT EXISTS takedown_representatives(
    decision TEXT PRIMARY KEY REFERENCES takedown_notices(decision),
    agent TEXT NOT NULL, event TEXT UNIQUE NOT NULL REFERENCES takedown_review_events(id))`);
  sql("CREATE INDEX IF NOT EXISTS notice_agent ON takedown_representatives(agent,decision)");
  sql("CREATE INDEX IF NOT EXISTS takedown_review_timeline ON takedown_review_events(decision,seq)");
  for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_review_${op}
    BEFORE ${op} ON takedown_review_events BEGIN SELECT RAISE(ABORT,'immutable review'); END`);
}

export function noticeOwner(trust, target, root) {
  // Content ownership may differ from the owner of its serving namespace.
  const owner = target.scope === "object" ? trust.objectOwner?.(target) : root?.owner;
  check(validPersonID(owner) || group(owner));
  return owner;
}

export function queueNotice(sql, id, review, at) {
  sql(`INSERT INTO takedown_notices(decision,owner,prior,updated) VALUES(?,?,?,?)`, id, review.owner, id, at);
}

function represents(trust, actor, row) {
  return actor === row.owner || (group(row.owner) &&
    graph(trust.membership?.(row.owner, actor, "counter-takedown", row.decision, row.decision)));
}

// Personal delegation exposes one decision through Owner notices. It
// does not give the agent access to the owner's inbox or other cases.
function authorized(sql, trust, actor, row) {
  return represents(trust, actor, row) || (row.agent === actor &&
    activeAccount(sql, row.owner) && currentDecision(sql, row));
}

function restricted(sql, actor, row) {
  return responseAccess(sql, actor).blocked || (actor !== row.owner &&
    validPersonID(row.owner) && responseAccess(sql, row.owner).blocked);
}

const source = `SELECT n.*,r.agent,r.event AS delegation,d.review AS ruling,d.rationale,d.filing,d.item,c.id AS case_id,c.classification,
  f.actor AS accuser,json_extract(d.signed,'$.event.operation') AS operation
  FROM takedown_notices n JOIN takedown_decisions d ON n.decision=d.id
  JOIN takedown_filings f ON d.filing=f.id JOIN takedown_cases c ON c.id=f.case_id
  LEFT JOIN takedown_representatives r ON r.decision=n.decision`;

function currentDecision(sql, row) {
  return sql("SELECT id FROM takedown_decisions WHERE filing=? AND item=? ORDER BY seq DESC LIMIT 1",
    row.filing, row.item)[0]?.id === row.decision;
}

// A hold is possible only while a trusted, time-bounded fraud finding
// remains current. If its authority is unavailable keep the notice due.
function fraudWindow(trust, row, current, now) {
  if (!current || row.rationale !== "fraud-deception") return null;
  try {
    const evidence = trust.ongoingFraud?.(row.decision);
    return graph(evidence?.proof) && Number.isSafeInteger(evidence.expires) &&
      evidence.expires > now && evidence.expires <= 8_640_000_000_000_000 ? evidence : null;
  } catch { return null; }
}

function pendingReview(sql, trust, row, now) {
  const current = currentDecision(sql, row);
  const fraud = fraudWindow(trust, row, current, now);
  const hold = row.delayed === null ? null : sql(
    "SELECT signed,review FROM takedown_review_events WHERE id=? AND decision=?", row.prior, row.decision)[0];
  const held = hold && row.delayed > now && fraud && row.delayed <= fraud.expires &&
    JSON.parse(hold.review).ongoing === fraud.proof;
  return {
    owner: row.owner, accuser: row.accuser, current, grant: row.operation === "grant-takedown",
    bucket: held ? "held" : "due", due: held || (row.delayed !== null && row.delayed <= now) ? row.delayed : row.updated,
    delayLimit: row.delayed === null && fraud ? fraud.expires : null,
    delayReason: hold ? JSON.parse(hold.signed).event.data.details.reason : null,
  };
}

const ownerKind = "takedown-owner", updateKind = "takedown-update";
const ownerUpdates = ["screen", "extend", "decide-lift", "decide"];

function deposit(sql, row, at) {
  return record(sql, row.decision, ownerKind, row.classification, at, null, null, null, row.owner);
}

// T4 (#32490, #32553): only the operator's signed send delivers a
// notice. Recover an older, already-sent notice in the shared index
// without changing delivery or creating authority from an inbox read.
export function indexSentTakedowns(sql, trust, actor) {
  if (!sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='takedown_notices'").length) return;
  const ceiling = trust.ceiling(actor);
  let after = 0, remaining = 32;
  while (remaining > 0) {
    const rows = sql(source + ` WHERE n.sent IS NOT NULL AND n.seq>? AND (n.owner=? OR n.owner GLOB 'group:*')
      AND NOT EXISTS(SELECT 1 FROM notification_events e WHERE e.ref=n.decision AND e.kind=?)
      ORDER BY n.seq LIMIT 32`, after, actor, ownerKind);
    if (!rows.length) break;
    after = rows.at(-1).seq;
    for (const row of rows) {
      if (!represents(trust, actor, row) || !canReadNamespace(row.classification, ceiling)) continue;
      const event = sql(`SELECT receipt FROM takedown_review_events WHERE id=? AND decision=?
        AND json_extract(signed,'$.event.data.action')='send'`, row.sent, row.decision)[0];
      check(event);
      deposit(sql, row, JSON.parse(event.receipt).event.timestamp);
      if (!--remaining) break;
    }
  }
}

// Never resolve a notification into evidence or an operator-only reason.
// A merged case may have become private after its notice was delivered.
export function takedownOwnerCard(sql, trust, actor, event, ceiling) {
  const { kind, ref, recipient } = event;
  if (![ownerKind, updateKind].includes(kind)) return null;
  const update = kind === updateKind ? sql(`SELECT decision,json_extract(signed,'$.event.data.action') AS action
    FROM takedown_review_events WHERE id=?`, ref)[0] : null;
  if (kind === updateKind && !ownerUpdates.includes(update?.action)) return null;
  const row = sql(source + " WHERE n.decision=?", update?.decision ?? ref)[0];
  if (!row?.sent || row.owner !== recipient || !represents(trust, actor, row) ||
      !canReadNamespace(row.classification, ceiling)) return null;
  return { destination: "takedown-owner", decision: row.decision,
    reason: update?.action ?? (row.operation === "grant-takedown" ? "grant" : "suspended") };
}

export function notices(sql, trust, actor, pending, after, limit, review = false, bucket = null, decision = null) {
  const ceiling = trust.ceiling(actor);
  const operator = pending || review;
  if (operator) check(trust.operator(actor) === true && canReadNamespace("internal", ceiling));
  const where = pending ? "n.sent IS NULL" : review ? `n.sent IS NOT NULL AND
    (n.dispute IS NOT NULL OR EXISTS(SELECT 1 FROM takedown_review_events e
      WHERE e.decision=n.decision AND json_extract(e.signed,'$.event.data.action')='plea'))` :
    "n.sent IS NOT NULL AND (n.owner=? OR r.agent=? OR n.owner LIKE 'group:%')";
  const visible = [], now = Date.now();
  while (visible.length < limit) {
    const rows = sql(source + " WHERE " + where + (decision ? " AND n.decision=?" : "") +
      " AND n.seq>? ORDER BY n.seq LIMIT 32", ...(operator ? [] : [actor, actor]), ...(decision ? [decision] : []), after);
    if (!rows.length) break;
    after = rows.at(-1).seq;
    for (const row of rows) {
      if ((!operator && !authorized(sql, trust, actor, row)) ||
        !canReadNamespace(row.classification, ceiling)) continue;
      if (pending) {
        row.outbox = pendingReview(sql, trust, row, now);
        if (bucket && row.outbox.bucket !== bucket) continue;
      }
      visible.push(row);
      if (visible.length === limit) break;
    }
  }
  return visible.map(row => {
    const card = { seq: row.seq, decision: row.decision, prior: row.prior, target: JSON.parse(row.ruling).target,
      rationale: row.rationale, dispute: row.dispute, sent: row.sent };
    if (pending) return { ...card, ...row.outbox };
    // A notice may be delivered after another decision replaced it. Keep
    // that notice visible without offering controls for a superseded ruling.
    const latest = sql("SELECT id FROM takedown_decisions WHERE filing=? AND item=? ORDER BY seq DESC LIMIT 1",
      row.filing, row.item)[0];
    const status = row.dispute ? sql(`SELECT status,round,deadline,extended FROM namespace_disputes
      WHERE case_id=? AND namespace=? AND ground='takedown'`, row.dispute, row.decision)[0] : null;
    check(latest && (!row.dispute || status));
    const grant = row.operation === "grant-takedown";
    return { ...card, grant, current: latest.id === row.decision, effect: row.effect ?? "suspended",
      requested: !!row.requested, status, ...(review ?
        { owner: row.owner, accuser: row.accuser } : {
          restricted: restricted(sql, actor, row),
          ...(row.owner === actor ? { agent: row.agent } : row.agent === actor ? { actingFor: row.owner } : {}),
          instructions: "Sign a counter-notice identifying this decision and your evidence. You may request a temporary lift.",
        }) };
  });
}

export function validateReview(event) {
  const { action, decision, prior, details } = event.data;
  check(event.operation === "review-takedown" && Object.keys(event.data).join() === "action,decision,details,prior" &&
    graph(decision) && graph(prior) && typeof action === "string" && Object.hasOwn(operations, action) &&
    details && typeof details === "object" && !Array.isArray(details) &&
    Object.keys(details).join() === operations[action]);
  if (action === "plea") check(["plea", "apology"].includes(details.kind));
  if (action === "representative") check(details.agent === null || validPersonID(details.agent));
  if (operations[action].includes("reason")) check(typeof details.reason === "string" &&
    details.reason.trim().length && details.reason.length <= 2048 && !/[\p{Bidi_Control}\u0000]/u.test(details.reason));
}

export function reviewSource(sql, trust, event) {
  const { actor, data: { decision, action } } = event;
  const row = sql(source + " WHERE n.decision=?", decision)[0];
  const ceiling = trust.ceiling(actor);
  check(row && canReadNamespace(row.classification, ceiling));
  if (ownerCommands.includes(action)) {
    check(row.sent && authorized(sql, trust, actor, row));
    if (action === "representative") check(actor === row.owner);
    if (action !== "representative" || event.data.details.agent !== null) check(!restricted(sql, actor, row));
  } else check(trust.operator(actor) === true && canReadNamespace("internal", ceiling));
  return row;
}

export function assessReview(sql, trust, event) {
  const row = reviewSource(sql, trust, event);
  const { action, decision, details, prior } = event.data;
  check(prior === row.prior && event.at >= row.updated);
  const result = { workflow: true, caseId: row.case_id, classification: row.classification,
    owner: row.owner, decision, dispute: row.dispute, effect: row.effect };
  if (row.agent === event.actor) result.delegation = row.delegation;
  if (action === "representative") {
    const { agent } = details;
    check(agent !== row.agent);
    if (agent !== null) check(currentDecision(sql, row) && agent !== row.owner &&
      activeAccount(sql, agent) && canReadNamespace(row.classification, trust.ceiling(agent)) &&
      !responseAccess(sql, agent).blocked);
  } else if (action === "plea") check(currentDecision(sql, row));
  else if (action === "send") check(!row.sent);
  else if (action === "delay") {
    const ongoing = fraudWindow(trust, row, currentDecision(sql, row), Date.now());
    check(!row.sent && row.delayed === null && ongoing && Number.isSafeInteger(details.until) &&
      details.until > Date.now() && details.until <= ongoing.expires);
    result.ongoing = ongoing.proof;
  } else {
    const latest = sql(`SELECT id FROM takedown_decisions WHERE filing=? AND item=? ORDER BY seq DESC LIMIT 1`,
      row.filing, row.item)[0];
    check(latest.id === decision && (action === "counter" ? !row.dispute : !!row.dispute));
    if (["request-lift", "decide-lift"].includes(action)) {
      const dispute = sql("SELECT status FROM namespace_disputes WHERE case_id=?", row.dispute)[0];
      check(dispute.status !== "decided" && (row.effect ?? "suspended") === "suspended");
      if (action === "request-lift") check(!row.requested);
      else check(row.requested && typeof details.approve === "boolean");
    }
  }
  return result;
}

export function appendReview(sql, trust, id, signed, review, receipt) {
  const { actor, nonce, data: { action, details, decision } } = signed.event;
  const now = receipt.event.timestamp;
  const row = reviewSource(sql, trust, signed.event);
  let { sent, delayed, dispute, requested, effect } = row;
  let restoredTarget = null, reconsidered = null;
  if (action === "send") {
    sent = id;
    deposit(sql, row, now);
  } else if (action === "delay") delayed = details.until;
  else if (action === "request-lift") requested = id;
  else if (action === "decide-lift") {
    requested = null;
    logLift(sql, id, decision, now, details.approve);
    if (details.approve) effect = "annotated";
  } else if (action !== "plea" && action !== "representative") {
    const operation = action === "counter" ? "file" : action;
    const data = operation === "file" ? details : operation === "decide" ?
      { caseId: dispute, remedies: details.outcome, rationale: details.rationale } : { caseId: dispute, ...details };
    const result = applyCounterDispute({
      sql, trust, now, id, operator: trust.operator(actor) === true,
      acts: owner => owner === row.owner && authorized(sql, trust, actor, row),
      root: { namespace: decision, era: decision, owner: row.owner, classification: row.classification, claimClass: "takedown" },
      event: { actor, namespace: decision, era: decision, operation, data },
    });
    dispute = result.caseId;
    if (result.status === "decided") {
      requested = null;
      // Rejecting an appeal at screening leaves the first outcome intact.
      if (result.outcome) {
        logOutcome(sql, id, decision, now, result);
        effect = result.outcome[0] === "restore" ? "clear" : "suspended";
        if (effect === "clear") restoredTarget = JSON.parse(row.ruling).target;
      }
    }
  }
  // A synchronous policy read from the reconsideration hook must see
  // the restored scope, including any other suspensions still in effect.
  // The enclosing transaction rolls the projection back on any failure.
  sql(`UPDATE takedown_notices SET sent=?,delayed=?,prior=?,dispute=?,requested=?,effect=?,updated=? WHERE decision=?`,
    sent, delayed, id, dispute, requested, effect, now, decision);
  if (restoredTarget) {
    reconsidered = trust.reconsider(restoredTarget, decision, id);
    check(reconsidered === null || graph(reconsidered));
  }
  sql(`INSERT INTO takedown_review_events(id,decision,actor,nonce,signed,review,receipt,dispute,effect,reconsidered)
    VALUES(?,?,?,?,?,?,?,?,?,?)`, id, decision, actor, nonce, JSON.stringify(signed),
  JSON.stringify(review), JSON.stringify(receipt), dispute, effect, reconsidered);
  if (action === "representative") {
    if (details.agent === null) sql("DELETE FROM takedown_representatives WHERE decision=?", decision);
    else sql(`INSERT INTO takedown_representatives(decision,agent,event) VALUES(?,?,?)
      ON CONFLICT(decision) DO UPDATE SET agent=excluded.agent,event=excluded.event`, decision, details.agent, id);
  }
  if (ownerUpdates.includes(action))
    record(sql, id, updateKind, row.classification, now, null, null, null, row.owner);
}
