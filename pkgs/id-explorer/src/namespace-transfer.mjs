// #32493. Synchronous steps in the private catalog's signed control
// transaction. The journal retains the commands, including expired offers.
import { validPersonID } from "./linked-ids.mjs";
import { stableId } from "./namespace-registry.mjs";

const lifetime = 30 * 86_400_000;
const graphId = value => typeof value === "string" && stableId.test(value);
const principal = value => validPersonID(value) ||
  (typeof value === "string" && value.startsWith("group:") && graphId(value.slice(6)));
const instant = value => Number.isSafeInteger(value) && value >= 0;

function check(ok) {
  if (!ok) throw new Error("Namespace transfer refused");
}

function fields(data, keys) {
  check(data && typeof data === "object" && [Object.prototype, null].includes(Object.getPrototypeOf(data)) &&
    Reflect.ownKeys(data).length === keys.length);
  for (const key of keys) {
    const field = Object.getOwnPropertyDescriptor(data, key);
    check(field?.enumerable && Object.hasOwn(field, "value"));
  }
  return data;
}

export function initializeTransfers(sql) {
  // Only outstanding offers are mutable. Completed pairs name the graph
  // IDs of both authenticated commands, independent of the current owner.
  sql(`CREATE TABLE IF NOT EXISTS namespace_offers(
    namespace TEXT PRIMARY KEY, era TEXT NOT NULL, owner TEXT NOT NULL,
    offer TEXT UNIQUE NOT NULL, recipient TEXT NOT NULL, expires INTEGER NOT NULL)`);
  sql(`CREATE TABLE IF NOT EXISTS namespace_acceptances(
    offer TEXT PRIMARY KEY, acceptance TEXT UNIQUE NOT NULL, namespace TEXT NOT NULL,
    previous_era TEXT NOT NULL, era TEXT NOT NULL, source TEXT NOT NULL, recipient TEXT NOT NULL)`);
  sql(`CREATE TABLE IF NOT EXISTS namespace_merges(
    merge_id TEXT PRIMARY KEY, proof TEXT UNIQUE NOT NULL, namespace TEXT NOT NULL,
    source TEXT NOT NULL, survivor TEXT NOT NULL)`);
  sql(`CREATE TABLE IF NOT EXISTS namespace_merge_members(
    merge_id TEXT NOT NULL REFERENCES namespace_merges(merge_id),
    namespace TEXT NOT NULL, era TEXT NOT NULL, PRIMARY KEY(merge_id, namespace))`);
  sql(`CREATE TABLE IF NOT EXISTS namespace_merge_appeals(
    merge_id TEXT PRIMARY KEY REFERENCES namespace_merges(merge_id),
    decision TEXT UNIQUE NOT NULL, reversal TEXT UNIQUE NOT NULL)`);
  for (const table of ["namespace_acceptances", "namespace_merges", "namespace_merge_members", "namespace_merge_appeals"]) {
    for (const operation of ["UPDATE", "DELETE"]) {
      sql(`CREATE TRIGGER IF NOT EXISTS immutable_${table}_${operation} BEFORE ${operation} ON ${table}
        BEGIN SELECT RAISE(ABORT,'immutable transfer record'); END`);
    }
  }
}

function current({ event, root, id, now }) {
  check(graphId(id) && validPersonID(event.actor) && graphId(event.namespace) &&
    event.namespace === root.namespace && graphId(event.era) && event.era === root.era &&
    principal(root.owner) && instant(now) && instant(event.at) && event.at <= now);
}

function named(root) {
  return root.claimClass === "standard" || root.claimClass === "verified";
}

function move(ctx, root, recipient, reason) {
  const { namespace, era, owner, claimClass } = root;
  check(principal(recipient) && owner !== recipient);
  ctx.move(namespace, recipient, reason);
  const after = ctx.lookup(namespace);
  check(after.owner === recipient && graphId(after.era) && after.era !== era &&
    after.claimClass === (claimClass === "primary" ? "primary" : "standard"));
  ctx.sql("DELETE FROM namespace_offers WHERE namespace=?", namespace);
  return after.era;
}

// Called exclusively by the dispute adjudicator in its decision transaction.
export function forceTransfer(ctx, recipient) {
  current(ctx);
  const { event, root } = ctx;
  check(ctx.operator === true && event.operation === "decide" && named(root) &&
    Array.isArray(event.data.remedies) && event.data.remedies.some(remedy =>
      remedy.kind === "transfer" && remedy.recipient === recipient));
  const from = root.owner;
  const era = move(ctx, root, recipient, "forced");
  return { namespace: event.namespace, from, to: recipient, era };
}

function offer(ctx) {
  const { event, root, now, sql, id } = ctx;
  const { recipient } = fields(event.data, ["recipient"]);
  const expires = event.at + lifetime;
  check(principal(recipient) && recipient !== root.owner && ctx.acts(root.owner) === true &&
    instant(expires) && now < expires);
  sql("DELETE FROM namespace_offers WHERE namespace=? AND (era<>? OR expires<=?)", event.namespace, event.era, now);
  check(sql("INSERT OR IGNORE INTO namespace_offers VALUES(?,?,?,?,?,?) RETURNING offer",
    event.namespace, event.era, root.owner, id, recipient, expires).length === 1);
  return { offer: id, recipient, expires };
}

function settle(ctx) {
  const { event, root, now, sql, id } = ctx;
  const { offer } = fields(event.data, ["offer"]);
  check(graphId(offer));
  const row = sql("SELECT * FROM namespace_offers WHERE namespace=? AND offer=? AND era=? AND owner=?",
    event.namespace, offer, event.era, root.owner)[0];
  check(row);
  const signed = ctx.record(offer);
  check(signed?.event.operation === "offer" && signed.event.namespace === event.namespace &&
    signed.event.era === event.era && signed.event.data.recipient === row.recipient &&
    signed.event.at + lifetime === row.expires && signed.now <= event.at);
  if (event.operation === "expire") {
    check(now >= row.expires && (ctx.operator === true ||
      ctx.acts(root.owner) === true || ctx.acts(row.recipient) === true));
  } else {
    check(now < row.expires);
    if (event.operation === "accept") {
      check(ctx.acts(row.recipient) === true);
      const from = root.owner, to = row.recipient;
      const era = move(ctx, root, to, "transfer");
      sql("INSERT INTO namespace_acceptances VALUES(?,?,?,?,?,?,?)",
        offer, id, event.namespace, event.era, era, from, to);
      return { offer, acceptance: id, namespace: event.namespace, from, to, era };
    }
    check(event.operation === "withdraw" && ctx.acts(root.owner) === true);
  }
  sql("DELETE FROM namespace_offers WHERE offer=?", offer);
  return { offer, outcome: event.operation };
}

function merge(ctx) {
  const { event, root, sql, id } = ctx;
  const { from, to, proof } = fields(event.data, ["from", "to", "proof"]);
  check(validPersonID(from) && validPersonID(to) && from !== to && graphId(proof) &&
    root.claimClass === "primary" && root.normalized === from && root.owner === from &&
    ctx.acts(from) === true && ctx.trust.merge(proof, from, to) === true);
  const ids = ctx.owned(from);
  check(Array.isArray(ids) && ids.includes(event.namespace) && new Set(ids).size === ids.length);
  const members = ids.map(namespace => {
    const item = ctx.lookup(namespace);
    check(graphId(namespace) && item.namespace === namespace && item.owner === from &&
      (named(item) || item.claimClass === "primary") && ctx.freeze(namespace) === "none");
    return item;
  });
  sql("INSERT INTO namespace_merges VALUES(?,?,?,?,?)", id, proof, event.namespace, from, to);
  for (const item of members) {
    const era = move(ctx, item, to, "merge");
    sql("INSERT INTO namespace_merge_members VALUES(?,?,?)", id, item.namespace, era);
  }
  return { merge: id, from, to, count: members.length };
}

function appeal(ctx) {
  const { event, root, sql, id } = ctx;
  const { merge, decision } = fields(event.data, ["merge", "decision"]);
  check(ctx.operator === true && graphId(merge) && graphId(decision) && root.claimClass === "primary");
  const saved = sql("SELECT * FROM namespace_merges WHERE merge_id=? AND namespace=?", merge, event.namespace)[0];
  check(saved && saved.survivor === root.owner && saved.source === root.normalized &&
    ctx.trust.mergeAppeal(decision, merge, saved.source, saved.survivor) === true);
  const original = ctx.record(merge);
  check(original?.event.operation === "merge" && original.event.namespace === event.namespace &&
    original.event.data.from === saved.source && original.event.data.to === saved.survivor &&
    original.event.data.proof === saved.proof && original.now <= event.at);
  const rows = sql("SELECT * FROM namespace_merge_members WHERE merge_id=? ORDER BY namespace", merge);
  check(rows.some(row => row.namespace === event.namespace));
  // A later transfer has its own provenance. Never undo it as a side
  // effect of an appeal about an older era.
  const members = rows.map(row => {
    const item = ctx.lookup(row.namespace);
    check(item.namespace === row.namespace && item.owner === saved.survivor &&
      item.era === row.era && ctx.freeze(row.namespace) === "none");
    return item;
  });
  sql("INSERT INTO namespace_merge_appeals VALUES(?,?,?)", merge, decision, id);
  for (const item of members) move(ctx, item, saved.source, "merge-appeal");
  return { merge, decision, reversal: id, count: members.length };
}

export function applyTransfer(ctx) {
  current(ctx);
  const { event, root } = ctx;
  check(ctx.freeze(event.namespace) === "none");
  if (event.operation === "merge") return merge(ctx);
  if (event.operation === "merge-appeal") return appeal(ctx);
  check(named(root));
  if (event.operation === "offer") return offer(ctx);
  check(["accept", "withdraw", "expire"].includes(event.operation));
  return settle(ctx);
}
