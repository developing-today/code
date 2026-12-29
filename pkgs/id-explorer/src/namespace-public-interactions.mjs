// Live, private ranking over one authoritative public event index. An
// arbitrary link in an imported pack is never an authenticated action.
import { activity, relations, subjectOf } from "../community/action-record.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { validPersonID } from "./linked-ids.mjs";

const maxTargets = 16, maxEvents = 128;
const utf8 = new TextEncoder();
const query = `SELECT r.seq,e.id AS source,e.actor,e.room,e.created,e.reply,
  a.id AS action,a.body,a.verb,a.edge,c.target,c.category,c.quote_id AS quote,c.image,
  o.body AS original,p.body AS publication,l.body AS assertion
  FROM publication_refs r
  LEFT JOIN events e ON e.seq=r.seq
  LEFT JOIN publication_actions a ON a.seq=r.seq
  LEFT JOIN post_context c ON c.seq=r.seq
  LEFT JOIN objects o ON o.id=e.id
  LEFT JOIN objects p ON p.id=a.id
  LEFT JOIN objects l ON l.id=a.edge
  WHERE r.ref=? ORDER BY r.seq LIMIT ?`;

function check(ok) {
  if (!ok) throw Object.assign(Error("Public interactions changed or unavailable"), { code: "stale" });
}

function interaction(row, target) {
  // A publication references its own root too. It is not an interaction
  // with itself. Non-account system publications do not count as users.
  if (row.source === target || row.actor === "id:catalog") return null;
  const { actor, source, action, created } = row;
  check(validPersonID(actor) && Number.isSafeInteger(created) && created >= 0 && created <= Date.now());
  const { id, value } = activity(JSON.parse(row.body));
  check(id === action && JSON.stringify(value) === row.body && value.object === source &&
    value.actor === actor && value.room === row.room && value.verb === row.verb &&
    value.target === row.target && value.subject === subjectOf(row.target) &&
    value.replyTo === row.reply && value.quote === row.quote && value.image === row.image &&
    value.category === row.category && Array.isArray(value.refs) && value.refs.length <= 8 &&
    descriptor(JSON.parse(row.original)) === source && descriptor(JSON.parse(row.publication)) === action);
  const edges = relations(source, value, action);
  check(edges.at(-1).id === row.edge && descriptor(JSON.parse(row.assertion)) === row.edge);
  const links = edges.filter(({ object }) => object.kind === "link" && object.from === source &&
    object.to === target).map(edge => edge.id);
  check(links.length > 0);
  const comment = (value.verb === "comment" || value.verb === "reply") &&
    (value.subject === target || value.replyTo === target);
  return Object.freeze({ actor, source, action, created, links: Object.freeze(links), comment });
}

function summarize(events, target) {
  const accounts = new Map(), edges = new Set(), actions = new Set();
  let comments = 0;
  for (const event of events) {
    if (actions.has(event.action)) continue;
    actions.add(event.action);
    if (event.comment) comments++;
    for (const link of event.links) edges.add(link);
    const user = accounts.get(event.actor) ?? {
      id: digest(utf8.encode(JSON.stringify(["id.public-interaction/v1", target, event.actor]))),
      firstSeen: event.created, activity: 0,
    };
    user.firstSeen = Math.min(user.firstSeen, event.created);
    user.activity++;
    accounts.set(event.actor, user);
  }
  const users = Object.freeze([...accounts.values()].map(user => Object.freeze(user)));
  return Object.freeze({ users, comments, links: edges.size, publicInteractions: true });
}

export async function publicInteractions(config, reader, scopes, guard) {
  if (!scopes.length || scopes.length > maxTargets) return null;
  const { db, permitted, visibility } = config;
  const source = () => config.db === db && config.permitted === permitted && config.visibility === visibility;
  const allowed = scope => scope.classification === "public" && permitted(reader, scope) === true;
  const entries = scopes.map(scope => ({ scope, allowed: allowed(scope) }));
  const targets = [...new Set(entries.filter(item => item.allowed).map(item => item.scope.target))];
  // Never present a truncated sample as a population count.
  if (!targets.length) return null;
  const load = async () => {
    guard();
    check(source());
    const pages = await db.batch(targets.map(id => db.prepare(query).bind(id, maxEvents + 1)));
    guard();
    check(Array.isArray(pages) && pages.length === targets.length);
    return pages.map(page => {
      check(page.success !== false && Array.isArray(page.results) && page.results.length <= maxEvents + 1);
      return page.results;
    });
  };
  const rows = await load(), snapshot = JSON.stringify(rows);
  const observations = new Map(), checks = [];
  function current() {
    return source() && entries.every(item => item.allowed === allowed(item.scope)) &&
      checks.every(checkVisibility => checkVisibility());
  }
  check(current());
  for (const { scope, allowed } of entries) {
    if (!allowed) continue;
    const page = rows[targets.indexOf(scope.target)];
    if (page.length > maxEvents) continue;
    const visible = [];
    for (const row of page) {
      let event;
      try { event = interaction(row, scope.target); }
      catch { check(false); }
      if (!event) continue;
      const isPublic = () => visibility(reader, scope, event) === "public";
      const include = isPublic();
      checks.push(() => isPublic() === include);
      if (include) visible.push(event);
    }
    observations.set(scope.binding, { scope, values: summarize(visible, scope.target) });
  }
  return {
    current,
    read(binding, metadata) {
      const item = observations.get(binding);
      if (!item) return null;
      check(item.scope.kind === metadata.kind && item.scope.signature === metadata.signature);
      return item.values;
    },
    async verify() {
      check(current() && JSON.stringify(await load()) === snapshot && current());
    },
  };
}
