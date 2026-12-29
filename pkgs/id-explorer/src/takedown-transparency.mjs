// #32532. The write path runs inside the account catalog transaction.
// Public output is a projection of signed decisions, never a filing or
// evidence row. No email, routing, publication sender or control freeze.
import { canReadNamespace } from "./namespace-policy.mjs";
import { graphRecord, stableId } from "./namespace-registry.mjs";
import { activeAccount, catalogRoot } from "./namespace-state.mjs";
import { snapshotControl } from "./namespace-control-signatures.mjs";

const graph = id => typeof id === "string" && stableId.test(id);
const subject = target => graphRecord({ schema: "id.takedown.subject/v1", scope: target.scope,
  id: target.id, namespace: target.scope === "object" ? null : target.namespace }).id;
const reasons = Object.freeze({
  impersonation: "Impersonation", misattribution: "Misattribution", "fraud-deception": "Fraud or deception",
  "abusive-content": "Abusive content", "not-substantiated": "Not substantiated",
  "other-with-note": "Other documented reason", "bad-faith": "Bad-faith reporting",
  "privacy-change": "Operator disclosure decision",
});

function check(ok) {
  if (!ok) throw Error("takedown-intake-refused");
}

export function initializeTransparency(sql) {
  sql(`CREATE TABLE IF NOT EXISTS takedown_holds(
    seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, actor TEXT NOT NULL, nonce TEXT NOT NULL,
    classification TEXT NOT NULL, signed TEXT NOT NULL, review TEXT NOT NULL, receipt TEXT NOT NULL,
    UNIQUE(actor,nonce))`);
  sql(`CREATE TABLE IF NOT EXISTS takedown_moderation(
    seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL, actor TEXT NOT NULL, nonce TEXT NOT NULL,
    hold TEXT UNIQUE REFERENCES takedown_holds(id), case_id TEXT REFERENCES takedown_cases(id),
    signed TEXT NOT NULL, review TEXT NOT NULL, receipt TEXT NOT NULL, UNIQUE(actor,nonce))`);
  sql(`CREATE TABLE IF NOT EXISTS takedown_findings(
    filing TEXT PRIMARY KEY REFERENCES takedown_filings(id), actor TEXT NOT NULL,
    decision TEXT UNIQUE NOT NULL REFERENCES takedown_decisions(id), rationale TEXT NOT NULL)`);
  sql("CREATE INDEX IF NOT EXISTS takedown_filer ON takedown_findings(actor)");
  sql(`CREATE TABLE IF NOT EXISTS takedown_judgments(
    filing TEXT NOT NULL REFERENCES takedown_filings(id), actor TEXT NOT NULL, subject TEXT NOT NULL,
    grounds TEXT NOT NULL, decision TEXT NOT NULL REFERENCES takedown_decisions(id),
    PRIMARY KEY(filing,subject))`);
  sql("CREATE INDEX IF NOT EXISTS takedown_match ON takedown_judgments(actor,subject,grounds)");
  sql(`CREATE TABLE IF NOT EXISTS takedown_log(
    seq INTEGER PRIMARY KEY, event TEXT UNIQUE NOT NULL, case_id TEXT NOT NULL REFERENCES takedown_cases(id),
    at INTEGER NOT NULL, action TEXT NOT NULL, target TEXT, rationale TEXT NOT NULL, status TEXT NOT NULL,
    username TEXT, original TEXT)`);
  sql("CREATE INDEX IF NOT EXISTS takedown_case_log ON takedown_log(case_id,seq)");
  sql("CREATE INDEX IF NOT EXISTS takedown_case_privacy ON takedown_moderation(case_id,seq)");
  for (const table of ["holds", "moderation", "findings", "judgments", "log"]) {
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS preserve_${table}_${op}
      BEFORE ${op} ON takedown_${table} BEGIN SELECT RAISE(ABORT,'immutable takedown record'); END`);
  }
}

// Grounds come from the trusted assessment, independent of the filer's
// wording, nonce, report type or selection of additional targets.
export function screenFiling(sql, trust, event, grounds) {
  check(graph(grounds));
  const { actor, data } = event;
  const novel = [];
  for (const target of data.targets) {
    const key = subject(target);
    const prior = sql(`SELECT decision FROM takedown_judgments WHERE actor=? AND subject=? AND grounds=?
      ORDER BY rowid DESC LIMIT 1`, actor, key, grounds)[0];
    if (!prior) continue;
    const evidence = trust.newTakedownEvidence?.(actor, target, prior.decision, data.evidence);
    check(graph(evidence) && data.evidence.some(item => item.id === evidence));
    check(!sql(`SELECT 1 FROM takedown_judgments j JOIN takedown_filings f ON f.id=j.filing,
      json_each(f.signed,'$.event.data.evidence') e WHERE j.actor=? AND j.subject=? AND j.grounds=?
      AND json_extract(e.value,'$.id')=? LIMIT 1`, actor, key, grounds, evidence).length);
    novel.push({ key, evidence, prior: prior.decision });
  }
  const findings = sql("SELECT count(*) AS n FROM takedown_findings WHERE actor=?", actor)[0].n;
  return { grounds, novel, silent: findings > 0, hold: findings > 1 };
}

export function holdFiling(sql, id, signed, review, receipt) {
  sql(`INSERT INTO takedown_holds(id,actor,nonce,classification,signed,review,receipt)
    VALUES(?,?,?,?,?,?,?)`, id, signed.event.actor, signed.event.nonce, review.classification,
  JSON.stringify(signed), JSON.stringify(review), JSON.stringify(receipt));
}

export function pendingFilings(sql, ceiling, after, limit) {
  return sql(`SELECT seq,id,actor,signed,review,receipt FROM takedown_holds h
    WHERE seq>? AND (classification='internal' OR ?=1)
    AND NOT EXISTS(SELECT 1 FROM takedown_moderation m WHERE m.hold=h.id)
    ORDER BY seq LIMIT ?`, after, Number(canReadNamespace("private", ceiling)), limit)
    .map(row => ({ seq: row.seq, id: row.id, accuser: row.actor, signed: JSON.parse(row.signed),
      review: JSON.parse(row.review), receipt: JSON.parse(row.receipt) }));
}

export function validateModeration(event) {
  const { operation, data } = event;
  check(typeof data.reason === "string" && data.reason.trim().length && data.reason.length <= 2048 &&
    !/[\p{Bidi_Control}\u0000]/u.test(data.reason));
  if (operation === "screen-takedown") {
    check(Object.keys(data).join() === "accepted,filing,reason" && graph(data.filing) && typeof data.accepted === "boolean");
  } else {
    check(operation === "set-takedown-publicity" && Object.keys(data).join() === "caseId,mode,prior,reason" &&
      graph(data.caseId) && graph(data.prior) &&
      ["anonymize", "restore-username", "show-string", "include-accuser"].includes(data.mode));
  }
}

export function moderationSource(sql, event, ceiling) {
  const row = event.operation === "screen-takedown" ?
    sql("SELECT * FROM takedown_holds WHERE id=?", event.data.filing)[0] :
    sql("SELECT id,classification FROM takedown_cases WHERE id=?", event.data.caseId)[0];
  check(row && canReadNamespace(row.classification, ceiling));
  return row;
}

export function usernameHidden(sql, caseId) {
  const privacy = sql(`SELECT action FROM takedown_log WHERE case_id=? AND
    action IN ('anonymize','restore-username') ORDER BY seq DESC LIMIT 1`, caseId)[0];
  return privacy?.action === "anonymize";
}

export function assessModeration(sql, trust, event, ceiling, reassess) {
  const row = moderationSource(sql, event, ceiling);
  const result = { moderation: true, classification: row.classification };
  const { data } = event;
  if (event.operation === "screen-takedown") {
    const signed = snapshotControl(JSON.parse(row.signed)), receipt = JSON.parse(row.receipt);
    check(!sql("SELECT 1 FROM takedown_moderation WHERE hold=?", row.id).length && event.at >= receipt.event.timestamp);
    if (data.accepted) {
      check(activeAccount(sql, row.actor) && trust.key(row.actor) === receipt.event.key);
      check(JSON.stringify(reassess(signed.event)) === row.review);
    }
    return { ...result, hold: row.id };
  }
  const latest = sql("SELECT event,at FROM takedown_log WHERE case_id=? ORDER BY seq DESC LIMIT 1", row.id)[0];
  check(latest && latest.event === data.prior && event.at >= latest.at);
  if (["anonymize", "restore-username"].includes(data.mode)) {
    check(usernameHidden(sql, row.id) === (data.mode === "restore-username"));
    if (data.mode === "restore-username") check(row.classification === "internal");
  }
  // Exceptional disclosure is disabled unless a separate host policy
  // explicitly grants this exact operation on this case. Never expose T4.
  if (["show-string", "include-accuser"].includes(data.mode)) {
    check(row.classification === "internal" && trust.allowDisclosure?.(row.id, data.mode, event.actor) === true);
    if (data.mode === "include-accuser")
      check(!sql(`SELECT 1 FROM takedown_filings WHERE case_id=?
        AND json_extract(signed,'$.event.data.type')='T4' LIMIT 1`, row.id).length);
  }
  return { ...result, caseId: row.id };
}

function append(sql, event, caseId, at, action, target, rationale, status, username, original = null) {
  check(Object.hasOwn(reasons, rationale));
  sql(`INSERT INTO takedown_log(event,case_id,at,action,target,rationale,status,username,original)
    VALUES(?,?,?,?,?,?,?,?,?)`, event, caseId, at, action, target ? JSON.stringify(target) : null,
  rationale, status, username, original);
}

export function appendModeration(sql, id, signed, review, receipt, accept) {
  const { actor, nonce, data } = signed.event;
  sql(`INSERT INTO takedown_moderation(id,actor,nonce,hold,case_id,signed,review,receipt)
    VALUES(?,?,?,?,?,?,?,?)`, id, actor, nonce, review.hold ?? null, review.caseId ?? null,
  JSON.stringify(signed), JSON.stringify(review), JSON.stringify(receipt));
  if (review.hold) {
    if (data.accepted) {
      const row = sql("SELECT * FROM takedown_holds WHERE id=?", review.hold)[0];
      accept(row.id, JSON.parse(row.signed), JSON.parse(row.review), JSON.parse(row.receipt));
    }
  } else append(sql, id, review.caseId, receipt.event.timestamp, data.mode, null,
    "privacy-change", "stands", null);
}

const alias = value => typeof value === "string" && /^[A-Za-z][A-Za-z0-9_.-]{0,62}$/.test(value) ? value : null;

// A case's internal ceiling is not authority to expose an internal target.
// The host must independently resolve the exact reference as public.
function publicTarget(sql, trust, target, owner) {
  if (target.scope === "user" || target.scope === "ip") {
    if (!target.approved) return null;
    const report = sql("SELECT signed FROM account_reports WHERE id=? AND report IS NULL", target.report)[0];
    if (!report) return null;
    const account = JSON.parse(report.signed).event.data.target;
    const { caseId, scope, id, event, action } = target;
    const row = trust.publicAccountDecision?.({ caseId, scope, id, account, event, action });
    if (row?.classification !== "public" || row.caseId !== caseId || row.scope !== scope ||
        row.id !== id || row.account !== account || row.event !== event || row.action !== action) return null;
    return { username: scope === "user" ? row.username : null };
  }
  if (target.namespace && catalogRoot(sql, target.namespace)?.classification !== "public") return null;
  const row = trust.publicTarget?.(target, owner);
  return row?.classification === "public" && row.scope === target.scope && row.id === target.id &&
    row.namespace === target.namespace ? row : null;
}

// The private signed report contributes an unpredictable commitment.
// No network reference, user ID or free text goes into the public
// projection. The private target retains the exact report link.
export function logAccountDisposition(sql, trust, event, signed) {
  const { operation, data } = signed.event;
  const { caseId, report, rationale } = data.disposition;
  const scope = data.kind;
  const table = operation === "set-profile-visibility" ? "account_profile_visibility" :
    operation === "set-response-access" ? "account_response_access" : "account_login_decisions";
  check(sql("SELECT signed FROM " + table + " WHERE id=?", event)[0]?.signed === JSON.stringify(signed));
  const id = graphRecord({ schema: "id.takedown.account-item/v1", caseId, report, scope, subject: data.id }).id;
  if (!(data.blocked ?? data.hidden)) {
    const prior = sql("SELECT target FROM takedown_log WHERE case_id=? AND event=?", caseId, data.prior)[0];
    check(prior?.target && JSON.parse(prior.target).id === id);
  }
  const action = operation === "set-profile-visibility" ? (data.hidden ? "profile-hide" : "profile-restore") :
    operation === "set-response-access" ? (data.blocked ? "response-block" : "response-restore") :
      !data.blocked ? "login-restore" : data.until === null ? "login-block" : "login-timeout";
  const target = { caseId, report, scope, id, event, action, approved: true };
  const row = sql("SELECT classification FROM takedown_cases WHERE id=?", caseId)[0];
  check(row);
  const projected = row.classification === "internal" && publicTarget(sql, trust, target);
  target.approved = !!projected;
  append(sql, event, caseId, Date.now(), action, target, rationale, "stands", alias(projected?.username));
}

export function logDecision(sql, trust, id, signed, review, at) {
  const { operation, data: { filing, rationale, state } } = signed.event;
  const row = sql("SELECT actor,review FROM takedown_filings WHERE id=?", filing)[0];
  const grounds = JSON.parse(row.review).grounds;
  if (graph(grounds)) sql(`INSERT INTO takedown_judgments(filing,actor,subject,grounds,decision)
    VALUES(?,?,?,?,?) ON CONFLICT(filing,subject) DO NOTHING`,
  filing, row.actor, subject(review.target), grounds, id);
  if (operation === "find-bad-faith")
    sql("INSERT INTO takedown_findings VALUES(?,?,?,?)", filing, row.actor, id, rationale);
  const projected = review.classification === "internal" && publicTarget(sql, trust, review.target, review.owner);
  const username = projected ? alias(projected.username) : null;
  const action = operation === "grant-takedown" ? "grant" :
    operation === "find-bad-faith" ? "finding" : state;
  append(sql, id, review.caseId, at, action, review.target, rationale, "stands", username);
}

export function logLift(sql, id, decision, at, approved) {
  const prior = sql("SELECT * FROM takedown_log WHERE event=?", decision)[0];
  check(prior);
  append(sql, id, prior.case_id, at, approved ? "temporary-lift" : "temporary-lift-denied",
    JSON.parse(prior.target), prior.rationale, "stands", prior.username, decision);
}

export function logOutcome(sql, id, decision, at, result) {
  if (!result.outcome) return;
  const prior = sql("SELECT * FROM takedown_log WHERE event=?", decision)[0];
  check(prior);
  const restored = result.outcome[0] === "restore";
  const status = restored ? (result.round ? "reversed-on-appeal" : "reversed-on-counter") : "stands";
  append(sql, id, prior.case_id, at, restored ? "restored" : "confirmed", JSON.parse(prior.target),
    prior.rationale, status, prior.username, decision);
}

// Privacy actions refer to a whole merged case. They remain visible if
// any item already decided at the time is still public. A later decision
// must never release a privacy action about an entirely hidden target set.
function visibleSubject(sql, trust, row) {
  if (row.target) {
    const target = JSON.parse(row.target);
    const current = publicTarget(sql, trust, target);
    return current && { target, current };
  }
  let after = 0;
  for (;;) {
    const rows = sql(`SELECT seq,target FROM takedown_log
      WHERE case_id=? AND seq>? AND seq<? AND target IS NOT NULL ORDER BY seq LIMIT 32`,
    row.case_id, after, row.seq);
    for (const item of rows) {
      if (publicTarget(sql, trust, JSON.parse(item.target))) return { target: null };
      after = item.seq;
    }
    if (rows.length < 32) return null;
  }
}

// Only a caller-visible provenance ID can advance a public page. Unknown,
// hidden and wrong-case cursors all have the same empty result. Private
// peer issuance uses its own database position and checks the exact event.
export function publicTransparency(sql, trust, page = {}) {
  const { after = null, caseId = null } = page;
  if (after !== null) {
    check(graph(after) && (caseId === null || graph(caseId)));
    const row = sql(`SELECT l.* FROM takedown_log l JOIN takedown_cases c ON c.id=l.case_id
      WHERE l.event=? AND c.classification='internal'`, after)[0];
    if (!row || (caseId !== null && row.case_id !== caseId) || !visibleSubject(sql, trust, row))
      return { cases: [], after: null };
  }
  return transparency(sql, trust, page);
}

// Group a bounded page by case. Only a decision adds an item. An unresolved
// report merging into an existing case must not reveal a new target early.
export function transparency(sql, trust, { after = null, caseId = null, limit = 32 } = {}) {
  check((after === null || graph(after)) && (caseId === null || graph(caseId)) &&
    Number.isInteger(limit) && limit > 0 && limit <= 64);
  const cases = new Map();
  let cursor = after, visible = 0, last = null;
  while (visible < limit) {
    const rows = sql(`SELECT l.* FROM takedown_log l JOIN takedown_cases c ON c.id=l.case_id
      WHERE c.classification='internal' AND (?1 IS NULL OR l.case_id=?1)
      AND (?2 IS NULL OR l.seq>(SELECT seq FROM takedown_log WHERE event=?2))
      ORDER BY l.seq LIMIT 32`, caseId, cursor);
    if (!rows.length) break;
    for (const row of rows) {
      cursor = row.event;
      const key = row.case_id, visibleItem = visibleSubject(sql, trust, row);
      if (!visibleItem) continue;
      const { target, current } = visibleItem;
      const event = { caseId: key, at: row.at, action: row.action, status: row.status,
        rationale: row.rationale, reason: reasons[row.rationale], provenance: row.event };
      if (row.original) event.original = row.original;
      if (target) {
        event.scope = target.scope;
        event.hash = target.id;
        if (target.namespace) event.namespace = target.namespace;
        // A renamed or withdrawn alias must not be reissued, and a new
        // owner must not inherit a decision made against an earlier one.
        if (row.username && row.username === alias(current.username) && !usernameHidden(sql, key))
          event.username = row.username;
        if (target.scope === "name" && trust.disclosureActive?.(key, "show-string") === true &&
          sql("SELECT 1 FROM takedown_log WHERE case_id=? AND action='show-string' LIMIT 1", key).length) {
          const name = alias(trust.publicSpelling?.(target));
          if (name) event.name = name;
        }
      }
      if (row.action === "include-accuser" && trust.disclosureActive?.(key, row.action) === true &&
        !sql(`SELECT 1 FROM takedown_filings WHERE case_id=?
          AND json_extract(signed,'$.event.data.type')='T4' LIMIT 1`, key).length) {
        const named = trust.publicAccusers?.(key);
        if (Array.isArray(named) && named.length <= 32 && named.every(alias)) event.accusers = named;
      }
      const id = graphRecord({ schema: "id.takedown.transparency/v1", event }).id;
      if (!cases.has(key)) cases.set(key, { caseId: key, entries: [] });
      cases.get(key).entries.push({ id, ...event });
      last = row.event;
      if (++visible === limit) break;
    }
  }
  return { after: last, cases: [...cases.values()] };
}
