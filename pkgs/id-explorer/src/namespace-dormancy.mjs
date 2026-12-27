// #32495. Invoked inside the signed catalog transaction. A timer can
// establish eligibility for review. Only a separate signed approval moves
// ownership, and only for a still-current request from the new owner.
import { validPersonID } from "./linked-ids.mjs";
import { canReadNamespace } from "./namespace-policy.mjs";
import { graphRecord, stableId } from "./namespace-registry.mjs";
import { activeAccount, catalogRoot } from "./namespace-state.mjs";

const defaults = Object.freeze({ unusedDays: 90, inactiveMonths: 24, noticeMonths: 12 });
const instant = value => Number.isSafeInteger(value) && value >= 0;
const graphId = value => typeof value === "string" && stableId.test(value);

function check(ok) {
  if (!ok) throw Object.assign(Error("Namespace dormancy refused"), { code: "dormancy" });
}

function fields(data, ...keys) {
  check(data && typeof data === "object" && [null, Object.prototype].includes(Object.getPrototypeOf(data)) &&
    Reflect.ownKeys(data).length === keys.length);
  for (const key of keys) {
    const field = Object.getOwnPropertyDescriptor(data, key);
    check(field?.enumerable && Object.hasOwn(field, "value"));
  }
}

function policy(trust) {
  check(trust.dormancyPolicy === undefined || typeof trust.dormancyPolicy === "function");
  const p = trust.dormancyPolicy === undefined ? defaults : trust.dormancyPolicy();
  fields(p, "unusedDays", "inactiveMonths", "noticeMonths");
  const { unusedDays, inactiveMonths, noticeMonths } = p;
  check([unusedDays, inactiveMonths, noticeMonths].every(n => Number.isSafeInteger(n) && n > 0));
  return { unusedDays, inactiveMonths, noticeMonths };
}

// Calendar months in UTC. Clamp to the final day of a shorter month.
function later(at, months) {
  const date = new Date(at), target = (date.getUTCMonth() + months) % 12;
  date.setUTCMonth(date.getUTCMonth() + months);
  if (date.getUTCMonth() !== target) date.setUTCDate(0);
  check(instant(date.getTime()) && date.getTime() > at);
  return date.getTime();
}

export function initializeDormancy(sql) {
  sql(`CREATE TABLE IF NOT EXISTS namespace_dormancy(
    seq INTEGER PRIMARY KEY, detection TEXT UNIQUE NOT NULL, namespace TEXT NOT NULL,
    era TEXT NOT NULL, owner TEXT NOT NULL, normalized TEXT NOT NULL, classification TEXT NOT NULL,
    reason TEXT NOT NULL, since INTEGER NOT NULL, listed INTEGER NOT NULL, notice_at INTEGER NOT NULL,
    activity INTEGER NOT NULL, publications INTEGER NOT NULL, last_active INTEGER, policy TEXT NOT NULL)`);
  sql("CREATE INDEX IF NOT EXISTS dormancy_latest ON namespace_dormancy(namespace,seq)");
  sql(`CREATE TABLE IF NOT EXISTS namespace_dormancy_requests(
    request TEXT PRIMARY KEY, detection TEXT NOT NULL REFERENCES namespace_dormancy(detection),
    recipient TEXT NOT NULL, requested INTEGER NOT NULL, UNIQUE(detection,recipient))`);
  sql(`CREATE TABLE IF NOT EXISTS namespace_dormancy_approvals(
    request TEXT PRIMARY KEY REFERENCES namespace_dormancy_requests(request),
    approval TEXT UNIQUE NOT NULL, era TEXT NOT NULL, approved INTEGER NOT NULL)`);
  sql(`CREATE TABLE IF NOT EXISTS namespace_dormancy_notices(
    event_id TEXT PRIMARY KEY, detection TEXT NOT NULL REFERENCES namespace_dormancy(detection),
    recipient TEXT NOT NULL, reason TEXT NOT NULL, created INTEGER NOT NULL, delivered INTEGER)`);
  sql(`CREATE UNIQUE INDEX IF NOT EXISTS dormancy_followup ON namespace_dormancy_notices(detection)
    WHERE reason='notice'`);
  for (const table of ["namespace_dormancy", "namespace_dormancy_requests", "namespace_dormancy_approvals"])
    for (const op of ["UPDATE", "DELETE"]) sql(`CREATE TRIGGER IF NOT EXISTS immutable_${table}_${op}
      BEFORE ${op} ON ${table} BEGIN SELECT RAISE(ABORT,'immutable dormancy record'); END`);
}

// All eras contribute to use. A grant or revocation has no path and
// cannot stand in for a published name. The delegates table is created
// lazily, so a catalog with only claims and content need not have one.
function status(sql, root, trust, now, timers) {
  if (!root?.normalized || !["standard", "verified"].includes(root.claimClass) || root.freeze !== "none") return null;
  const { namespace, owner } = root;
  if (validPersonID(owner)) {
    if (!activeAccount(sql, owner)) return null;
  } else if (typeof owner !== "string" || !owner.startsWith("group:") || !graphId(owner.slice(6)) ||
    trust.groupExists?.(owner) !== true) return null;
  const row = sql("SELECT created,claim_id,claim FROM named_namespace_claims WHERE id=?", namespace)[0];
  if (!row || !instant(row.created) || row.created > now) return null;
  // The authority verified this immutable receipt before insertion.
  const claim = JSON.parse(row.claim);
  if (graphRecord(claim).id !== row.claim_id || claim.event.namespace !== namespace ||
      claim.event.timestamp !== row.created || claim.event.classification !== root.classification) return null;
  const count = query => sql(query, namespace)[0].n;
  const activity = count("SELECT count(*) AS n FROM named_namespace_activity WHERE namespace=?");
  const publications = sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='namespace_actions'").length ?
    count("SELECT count(*) AS n FROM namespace_actions WHERE namespace=? AND path IS NOT NULL") : 0;
  const used = activity > 0 || publications > 0;
  const lastActive = used ? trust.lastActive?.(owner) : null;
  if (used && (!instant(lastActive) || lastActive > now)) return null;
  const since = used ? later(lastActive, timers.inactiveMonths) : row.created + timers.unusedDays * 86_400_000;
  if (!instant(since) || since > now) return null;
  return { reason: used ? "inactive" : "unused", since, activity, publications, lastActive };
}

function matches(row, root, state, timers) {
  return row && state && row.era === root.era && row.owner === root.owner && row.normalized === root.normalized &&
    row.classification === root.classification && row.reason === state.reason && row.since === state.since &&
    row.activity === state.activity && row.publications === state.publications &&
    row.last_active === state.lastActive && row.policy === JSON.stringify(timers);
}

// Scan at most one bounded page. The continuation is the last scanned
// sequence, including rows hidden by current activity or ceiling checks.
export function dormantList(sql, ceiling, operator, trust, now, { after = 0, limit = 50, onCursor } = {}) {
  if (operator !== true || !canReadNamespace("internal", ceiling)) return [];
  check(instant(after) && instant(now) && Number.isSafeInteger(limit) && limit >= 1 && limit <= 100);
  const timers = policy(trust);
  const page = sql("SELECT * FROM namespace_dormancy WHERE seq>? ORDER BY seq LIMIT ?", after, limit + 1);
  const rows = [];
  for (const row of page.slice(0, limit)) {
    if (!canReadNamespace(row.classification, ceiling) || row.listed > now ||
      sql("SELECT 1 FROM namespace_dormancy WHERE namespace=? AND seq>? LIMIT 1", row.namespace, row.seq).length) continue;
    const root = catalogRoot(sql, row.namespace);
    if (!root || !canReadNamespace(root.classification, ceiling) || root.era !== row.era ||
        !matches(row, root, status(sql, root, trust, now, timers), timers)) continue;
    rows.push({ seq: row.seq, namespace: row.namespace, normalized: row.normalized, era: row.era, owner: row.owner,
      detection: row.detection, reason: row.reason, since: row.since, listed: row.listed, noticeAt: row.notice_at });
  }
  onCursor?.(page.length > limit ? page[limit - 1].seq : null);
  return rows;
}

function notify(ctx, detection) {
  ctx.sql(`INSERT INTO namespace_dormancy_notices(event_id,detection,recipient,reason,created)
    VALUES(?,?,?,?,?)`, ctx.id, detection, ctx.root.owner, ctx.event.operation, ctx.now);
}

export function applyDormancy(ctx) {
  const { sql, id, root, event, now, trust } = ctx;
  const { actor, operation, data, namespace, era, at } = event;
  check(validPersonID(actor) && activeAccount(sql, actor) && graphId(id) && graphId(namespace) &&
    namespace === root.namespace && graphId(era) && era === root.era && instant(at) && instant(now) && at <= now &&
    ctx.freeze(namespace) === "none");
  const ceiling = trust.ceiling(actor);
  check(canReadNamespace(root.classification, ceiling));
  const operator = ctx.operator === true && canReadNamespace("internal", ceiling);
  const timers = policy(trust), state = status(sql, root, trust, now, timers);
  check(state);
  const row = sql("SELECT * FROM namespace_dormancy WHERE namespace=? ORDER BY seq DESC LIMIT 1", namespace)[0];
  const current = matches(row, root, state, timers);
  if (operation === "detect") {
    fields(data);
    check(operator && !current && (!row || now >= row.listed));
    const noticeAt = later(now, timers.noticeMonths);
    sql(`INSERT INTO namespace_dormancy(detection,namespace,era,owner,normalized,classification,
      reason,since,listed,notice_at,activity,publications,last_active,policy) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?)`,
      id, namespace, era, root.owner, root.normalized, root.classification, state.reason, state.since, now, noticeAt,
      state.activity, state.publications, state.lastActive, JSON.stringify(timers));
    notify(ctx, id);
    return { detection: id, reason: state.reason, since: state.since, noticeAt };
  }
  check(current && at >= row.listed);
  const { detection } = row;
  if (operation === "notice") {
    fields(data, "detection");
    check(operator && data.detection === detection && now >= row.notice_at &&
      !sql("SELECT 1 FROM namespace_dormancy_notices WHERE detection=? AND reason='notice'", detection).length);
    notify(ctx, detection);
    return { detection, notice: id };
  }
  if (operation === "request-claim") {
    fields(data);
    check(actor !== root.owner && sql(`INSERT OR IGNORE INTO namespace_dormancy_requests
      VALUES(?,?,?,?) RETURNING request`, id, detection, actor, now).length === 1);
    notify(ctx, detection);
    return { detection, request: id };
  }
  fields(data, "request");
  const { request } = data;
  check(operation === "approve-claim" && graphId(request) && (operator || ctx.acts(root.owner) === true));
  const pending = sql(`SELECT recipient,requested FROM namespace_dormancy_requests WHERE request=? AND detection=?
    AND NOT EXISTS(SELECT 1 FROM namespace_dormancy_approvals WHERE request=?)`, request, detection, request)[0];
  check(pending && at >= pending.requested);
  const to = pending.recipient, signed = ctx.record(request);
  check(signed?.id === request && signed.event.operation === "request-claim" && signed.event.namespace === namespace &&
    signed.event.era === era && signed.event.actor === to && signed.now <= at &&
    validPersonID(to) && to !== root.owner && activeAccount(sql, to) && canReadNamespace(root.classification, trust.ceiling(to)));
  fields(signed.event.data);
  const moved = ctx.move(namespace, to, "reclaim");
  check(moved !== false && typeof moved?.then !== "function");
  const after = ctx.lookup(namespace);
  check(after.owner === to && graphId(after.era) && after.era !== era && after.claimClass === "standard");
  sql("INSERT INTO namespace_dormancy_approvals VALUES(?,?,?,?)", request, id, after.era, now);
  sql("DELETE FROM namespace_offers WHERE namespace=?", namespace);
  return { request, approval: id, namespace, from: root.owner, to, era: after.era };
}
