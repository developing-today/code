// #32494 private catalog projection. The enclosing control transaction
// verifies the actor, current era and countersignature before dispatch.
// Never dispatch a user-supplied command directly to these functions.
import { validPersonID } from "./linked-ids.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { stableId } from "./namespace-registry.mjs";

const windowMs = 14 * 86_400_000;
const graphId = value => typeof value === "string" && stableId.test(value);
const principal = value => validPersonID(value) ||
  (typeof value === "string" && value.startsWith("group:") && graphId(value.slice(6)));
const natural = n => Number.isSafeInteger(n) && n >= 0;

function check(ok) {
  if (!ok) throw Object.assign(Error("Namespace dispute refused"), { code: "dispute" });
}

function exact(row, ...keys) {
  check(row && typeof row === "object" && !Array.isArray(row) && Reflect.ownKeys(row).length === keys.length &&
    keys.every(key => Object.hasOwn(row, key)));
}

export function initializeDisputes(sql) {
  sql(`CREATE TABLE IF NOT EXISTS namespace_disputes(
    case_id TEXT PRIMARY KEY, namespace TEXT NOT NULL, classification TEXT NOT NULL,
    ground TEXT NOT NULL, filer TEXT NOT NULL, respondent TEXT NOT NULL,
    status TEXT NOT NULL, freeze TEXT NOT NULL CHECK(freeze IN ('none','control','full')),
    round INTEGER NOT NULL, deadline INTEGER, extended INTEGER NOT NULL,
    opened INTEGER NOT NULL, updated INTEGER NOT NULL)`);
  sql("CREATE INDEX IF NOT EXISTS namespace_dispute_state ON namespace_disputes(namespace,freeze)");
  sql(`CREATE TABLE IF NOT EXISTS namespace_dispute_events(
    seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, case_id TEXT NOT NULL REFERENCES namespace_disputes(case_id),
    operation TEXT NOT NULL, actor TEXT NOT NULL, round INTEGER NOT NULL, created INTEGER NOT NULL,
    evidence TEXT, disclosure TEXT, UNIQUE(case_id,evidence))`);
  sql("CREATE INDEX IF NOT EXISTS dispute_timeline ON namespace_dispute_events(case_id,seq)");
  sql(`CREATE TABLE IF NOT EXISTS namespace_dispute_notices(
    event_id TEXT PRIMARY KEY REFERENCES namespace_dispute_events(id), case_id TEXT NOT NULL,
    recipient TEXT NOT NULL, created INTEGER NOT NULL, deadline INTEGER NOT NULL, delivered INTEGER)`);
}

export function disputeFreeze(sql, namespace) {
  check(graphId(namespace));
  // One decision cannot lift an independent case's stronger freeze.
  const { freeze } = sql(`SELECT coalesce(max(CASE freeze WHEN 'full' THEN 2 WHEN 'control' THEN 1 ELSE 0 END),0) AS freeze
    FROM namespace_disputes WHERE namespace=?`, namespace)[0];
  return ["none", "control", "full"][freeze];
}

function publicText(ctx, text) {
  check(typeof text === "string" && text.trim().length > 0 && !/u-[a-f0-9]{64}/i.test(text) &&
    !/content\/raw-blake3-256\.[a-f0-9]{64}/i.test(text) && ctx.trust.publicText?.(text) === true);
  return text;
}

function evidence(ctx, ground) {
  const { actor, namespace, data } = ctx.event;
  check(graphId(data.evidence) && ctx.trust.disputeEvidence?.(actor, namespace, data.evidence, ground) === true);
  return data.evidence;
}

function file(ctx) {
  const { sql, id, now, root, event: { actor, namespace, data } } = ctx;
  exact(data, "ground", "evidence");
  check(graphId(data.evidence));
  const { ground } = data;
  if (["theft", "coercion", "error"].includes(ground)) check(ctx.priorOwner(actor) === true);
  else if (["impersonation", "infringement"].includes(ground))
    check(ctx.trust.verifiedIdentity?.(actor, namespace, data.evidence) === true);
  else check(ground === "abuse" || (ground === "operator" && ctx.operator === true));
  const proof = evidence(ctx, ground);
  sql(`INSERT INTO namespace_disputes VALUES(?,?,?,?,?,?,'filed','none',0,NULL,0,?,?)`,
    id, namespace, root.classification, ground, actor, root.owner, now, now);
  return { caseId: id, proof };
}

function party(ctx, row) {
  const { actor } = ctx.event;
  if (actor === row.filer) return row.ground !== "abuse";
  return ctx.acts(row.respondent) === true || ctx.acts(ctx.root.owner) === true;
}

// Exactly twelve calendar months in UTC, including a leap-day filing.
function redirectEnd(now) {
  const date = new Date(now), month = date.getUTCMonth();
  date.setUTCFullYear(date.getUTCFullYear() + 1);
  if (date.getUTCMonth() !== month) date.setUTCDate(0);
  check(natural(date.getTime()) && date.getTime() > now);
  return date.getTime();
}

function decide(ctx, remedies) {
  check(Array.isArray(remedies) && remedies.length >= 1 && remedies.length <= 4);
  const selected = new Map();
  for (const remedy of remedies) {
    const kind = remedy?.kind;
    check(!selected.has(kind));
    if (kind === "transfer") {
      exact(remedy, "kind", "recipient");
      check(principal(remedy.recipient) && remedy.recipient !== ctx.root.owner);
    } else if (kind === "rename") {
      exact(remedy, "kind", "raw");
      check(typeof remedy.raw === "string" && remedy.raw.length > 0 && new TextEncoder().encode(remedy.raw).length <= 256);
    } else if (kind === "annotate") {
      exact(remedy, "kind", "text");
      publicText(ctx, remedy.text);
    } else {
      check(kind === "dismiss" || kind === "revoke");
      exact(remedy, "kind");
    }
    selected.set(kind, remedy);
  }
  check(!selected.has("dismiss") || selected.size === 1);
  check(!selected.has("rename") || !selected.has("revoke"));
  // Validate all outcomes before changing any projection. Use the original
  // era for the adjudicated move, irrespective of supplied remedy order.
  const result = { outcome: [...selected.keys()] };
  function applied(value) { check(value !== false && typeof value?.then !== "function"); }
  if (selected.has("transfer")) applied(ctx.force(selected.get("transfer").recipient));
  if (selected.has("rename")) {
    result.redirectUntil = redirectEnd(ctx.now);
    applied(ctx.rename(selected.get("rename").raw, result.redirectUntil));
  }
  if (selected.has("revoke")) applied(ctx.revokeClaim());
  if (selected.has("annotate")) result.annotation = selected.get("annotate").text;
  return result;
}

export function applyDispute(ctx) {
  return apply(ctx, false);
}

// #32531. A counter disputes one signed takedown decision. The synthetic
// dispute subject is its receipt ID, never a namespace the filer controls.
// Keep the evidence window, extension and single-new-evidence appeal common.
export function applyCounterDispute(ctx) {
  return apply(ctx, true);
}

function apply(ctx, counter) {
  const { event, sql, root, now, id } = ctx;
  const { actor, namespace, operation, data } = event;
  check(validPersonID(actor) && graphId(id) && graphId(namespace) && namespace === root.namespace &&
    event.era === root.era && graphId(event.era) && natural(now) && principal(root.owner) &&
    canReadNamespace(root.classification, "sensitive") &&
    (counter ? root.claimClass === "takedown" : ["standard", "verified"].includes(root.claimClass)));
  let caseId = data?.caseId, proof = null, disclosure = null, notify = false;
  if (operation === "file" && counter) {
    exact(data, "evidence");
    check(ctx.acts(root.owner) === true);
    caseId = id;
    proof = evidence(ctx, "takedown");
    sql(`INSERT INTO namespace_disputes VALUES(?,?,?,'takedown',?,?,'filed','none',0,NULL,0,?,?)`,
      id, namespace, root.classification, actor, root.owner, now, now);
  } else if (operation === "file") ({ caseId, proof } = file(ctx));
  check(graphId(caseId));
  const row = sql("SELECT * FROM namespace_disputes WHERE case_id=? AND namespace=?", caseId, namespace)[0];
  check(row && (row.ground === "takedown") === counter && now >= row.updated);
  if (operation === "screen") {
    exact(data, "caseId", "accepted", "rationale");
    check(ctx.operator === true && ["filed", "appealed"].includes(row.status) && typeof data.accepted === "boolean");
    disclosure = { accepted: data.accepted, rationale: publicText(ctx, data.rationale) };
    if (data.accepted) {
      // Control could still change between the report and prima facie
      // review. The actual owner being notified must retain appeal rights.
      if (row.round === 0) row.respondent = root.owner;
      row.status = "evidence";
      row.freeze = counter ? "none" : "control";
      row.deadline = now + windowMs;
      notify = true;
    } else {
      row.status = "decided";
      if (row.round === 0) disclosure.outcome = ["dismiss"];
    }
  } else if (operation === "appeal" || operation === "evidence") {
    exact(data, "caseId", "evidence");
    check(party(ctx, row));
    proof = evidence(ctx, row.ground);
    check(!sql("SELECT 1 FROM namespace_dispute_events WHERE case_id=? AND evidence=?", caseId, proof).length);
    if (operation === "appeal") {
      check(row.status === "decided" && row.round === 0 && ctx.trust.newEvidence?.(caseId, proof) === true);
      row.round = 1;
      row.status = "appealed";
      row.extended = 0;
      row.deadline = null;
    } else check(row.status === "evidence" && now < row.deadline);
  } else if (operation !== "file") {
    check(ctx.operator === true && row.status === "evidence");
    disclosure = { rationale: publicText(ctx, data.rationale) };
    if (operation === "extend") {
      exact(data, "caseId", "rationale");
      check(now < row.deadline && !row.extended);
      row.deadline += windowMs;
      row.extended = 1;
      notify = true;
    } else if (operation === "emergency") {
      exact(data, "caseId", "full", "rationale");
      check(!counter && typeof data.full === "boolean" && data.full !== (row.freeze === "full"));
      row.freeze = data.full ? "full" : "control";
      disclosure.full = data.full;
    } else {
      check(operation === "decide" && now >= row.deadline);
      exact(data, "caseId", "remedies", "rationale");
      if (counter) {
        check(["restore", "dismiss"].includes(data.remedies));
        disclosure.outcome = [data.remedies];
      } else Object.assign(disclosure, decide(ctx, data.remedies));
      row.status = "decided";
      row.freeze = "none";
    }
  }
  check(row.deadline === null || natural(row.deadline));
  sql(`UPDATE namespace_disputes SET respondent=?,status=?,freeze=?,round=?,deadline=?,extended=?,updated=?
    WHERE case_id=?`, row.respondent, row.status, row.freeze, row.round, row.deadline, row.extended, now, caseId);
  sql(`INSERT INTO namespace_dispute_events(id,case_id,operation,actor,round,created,evidence,disclosure)
    VALUES(?,?,?,?,?,?,?,?)`, id, caseId, operation, actor, row.round, now, proof,
    disclosure ? JSON.stringify(disclosure) : null);
  if (notify && !counter) sql(`INSERT INTO namespace_dispute_notices(event_id,case_id,recipient,created,deadline)
    VALUES(?,?,?,?,?)`, id, caseId, root.owner, now, row.deadline);
  return { caseId, status: row.status, freeze: row.freeze, round: row.round, deadline: row.deadline, ...disclosure };
}

export function disputeView(sql, namespace, ceiling, classification, operator) {
  const internal = operator === true && canReadNamespace("internal", ceiling);
  if (!canReadNamespace(classification, ceiling) || (!internal && disputeFreeze(sql, namespace) === "full")) return [];
  const cases = new Map();
  for (const row of sql(`SELECT c.*,e.id AS event_id,e.operation,e.created,e.actor,e.round AS event_round,
    e.evidence,e.disclosure FROM namespace_disputes c JOIN namespace_dispute_events e ON e.case_id=c.case_id
    WHERE c.namespace=? ORDER BY c.opened,c.case_id,e.seq`, namespace)) {
    if (!canReadNamespace(row.classification, ceiling)) continue;
    if (!cases.has(row.case_id)) cases.set(row.case_id, {
      ...(internal ? { filer: row.filer, ground: row.ground, evidence: [], events: [] } : {}),
      caseId: row.case_id, status: row.status, freeze: row.freeze, opened: row.opened, round: row.round,
      deadline: row.deadline, outcome: null, rationale: null, history: [],
    });
    const item = cases.get(row.case_id);
    const entry = { operation: row.operation, at: row.created, round: row.event_round };
    if (internal) {
      item.events.push({ ...entry, id: row.event_id, actor: row.actor });
      if (row.evidence) item.evidence.push(row.evidence);
    }
    if (row.disclosure) {
      const disclosure = JSON.parse(row.disclosure);
      item.history.push({ ...entry, ...disclosure });
      if (disclosure.outcome) item.outcome = disclosure.outcome;
      item.rationale = disclosure.rationale;
    }
  }
  return [...cases.values()];
}
