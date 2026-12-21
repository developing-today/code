// Pages and circles share the catalog's durable SQLite transaction boundary.
// No caller-supplied identity is authority. Private documents, edit history
// and viewer-specific listings never go into public graph packs.
import { Step } from "prosemirror-transform";
import { emptyDoc, schema, validateDoc } from "../pages/schema.mjs";
import { personID } from "../player/club/identity.mjs";
import { BoundedBodyError, readBoundedJson } from "./bounded-body.mjs";

export const pagesPath = "/try/pages/api";
const maxRequest = 512 * 1024, maxDoc = 900 * 1024;
const encoder = new TextEncoder();
const bytes = text => encoder.encode(text).length;
const opaque = id => typeof id === "string" && /^[0-9a-f]{32}$/.test(id);
const integer = n => Number.isSafeInteger(n) && n >= 0;
const scopes = ["personal", "group", "public"];
const objects = new WeakMap();
const headers = { "cache-control": "private, no-store", "x-content-type-options": "nosniff",
  "cross-origin-resource-policy": "same-origin" };
class PageError extends Error {
  constructor(message, status, reset) { super(message); this.status = status; this.reset = reset; }
}
function check(value, message = "Invalid page request.", status = 400, reset) {
  if (!value) throw new PageError(message, status, reset);
}

function database(storage) {
  let db = objects.get(storage);
  if (db) return db;
  const sql = (q, ...args) => storage.sql.exec(q, ...args).toArray();
  sql("CREATE TABLE IF NOT EXISTS circles(id TEXT PRIMARY KEY, owner TEXT NOT NULL, name TEXT NOT NULL)");
  sql("CREATE TABLE IF NOT EXISTS circle_members(circle TEXT, actor TEXT, PRIMARY KEY(circle,actor))");
  sql("CREATE INDEX IF NOT EXISTS circle_access ON circle_members(actor,circle)");
  sql(`CREATE TABLE IF NOT EXISTS pages(
    id TEXT PRIMARY KEY, owner TEXT NOT NULL, title TEXT NOT NULL, scope TEXT NOT NULL,
    circle TEXT, rule TEXT NOT NULL, updated INTEGER NOT NULL, source TEXT,
    version INTEGER NOT NULL DEFAULT 0, policy INTEGER NOT NULL DEFAULT 1,
    floor INTEGER NOT NULL DEFAULT 0, volume INTEGER NOT NULL DEFAULT 0)`);
  sql("CREATE UNIQUE INDEX IF NOT EXISTS pages_latest ON pages(updated DESC)");
  sql("CREATE INDEX IF NOT EXISTS pages_owner ON pages(owner)");
  sql("CREATE TABLE IF NOT EXISTS page_content(page TEXT PRIMARY KEY, doc TEXT NOT NULL)");
  sql("CREATE TABLE IF NOT EXISTS page_grants(page TEXT, actor TEXT, role TEXT NOT NULL, PRIMARY KEY(page,actor))");
  sql(`CREATE TABLE IF NOT EXISTS page_history(page TEXT, seq INTEGER, author TEXT NOT NULL,
    client TEXT NOT NULL, step TEXT NOT NULL, volume INTEGER NOT NULL, PRIMARY KEY(page,seq))`);
  sql(`CREATE TABLE IF NOT EXISTS page_activity(actor TEXT, page TEXT, updated INTEGER NOT NULL,
    verb TEXT NOT NULL, PRIMARY KEY(actor,page))`);
  sql("CREATE INDEX IF NOT EXISTS page_activity_recent ON page_activity(actor,updated DESC)");
  sql("CREATE INDEX IF NOT EXISTS page_activity_delete ON page_activity(page)");
  db = { sql, rooms: new Map(), bursts: new Map() };
  objects.set(storage, db);
  return db;
}

// All reads, including source links, profiles and cursor polls, use this
// projection. A group membership is required even for a direct grant.
const readable = `FROM pages p LEFT JOIN page_grants g ON g.page=p.id AND g.actor=?
  LEFT JOIN circle_members m ON m.circle=p.circle AND m.actor=?
  WHERE (p.scope='public' OR (p.scope='group' AND m.actor IS NOT NULL)
    OR (p.scope='personal' AND (p.owner=? OR g.actor IS NOT NULL)))`;
function find(sql, viewer, id) {
  return sql("SELECT p.*,g.role " + readable + " AND p.id=?", viewer, viewer, viewer, id)[0];
}
function canEdit(p, viewer) {
  return !!viewer && (viewer === p.owner || p.role === "writer" || p.rule === p.scope && p.scope !== "personal");
}
function describe(sql, viewer, p, detail = true) {
  const page = { id:p.id, title:p.title, owner:p.owner, scope:p.scope, group:p.circle,
    write:p.rule, updated:p.updated, version:p.version, policy:p.policy,
    source:p.source && find(sql, viewer, p.source) ? p.source : null,
    canManage:p.owner === viewer, canEdit:canEdit(p, viewer) };
  if (detail && page.canManage) {
    page.writers = [];
    page.readers = [];
    for (const {actor, role} of sql("SELECT actor,role FROM page_grants WHERE page=? ORDER BY actor", p.id))
      (role === "writer" ? page.writers : page.readers).push(actor);
  }
  return page;
}
export function visiblePageActivity(storage, viewer, subject) {
  const {sql} = database(storage);
  return sql(`SELECT p.id,p.title,p.scope,a.updated,a.verb FROM page_activity a
    JOIN pages p ON p.id=a.page
    LEFT JOIN page_grants g ON g.page=p.id AND g.actor=?
    LEFT JOIN circle_members m ON m.circle=p.circle AND m.actor=?
    WHERE a.actor=? AND (p.scope='public' OR (p.scope='group' AND m.actor IS NOT NULL)
      OR (p.scope='personal' AND (p.owner=? OR g.actor IS NOT NULL)))
    ORDER BY a.updated DESC LIMIT 12`, viewer, viewer, subject, viewer);
}
function list(sql, viewer, data) {
  const {q = "", before = Number.MAX_SAFE_INTEGER, scope = "all"} = data;
  check(typeof q === "string" && q.length <= 80 && integer(before) &&
    (!scope || scope === "all" || scopes.includes(scope)));
  const args = [viewer, viewer, viewer, before];
  let query = "SELECT p.*,g.role " + readable + " AND p.updated<?";
  if (q.trim()) { query += " AND instr(lower(p.title),lower(?))>0"; args.push(q.trim()); }
  if (scope && scope !== "all") { query += " AND p.scope=?"; args.push(scope); }
  const rows = sql(query + " ORDER BY p.updated DESC LIMIT 31", ...args);
  const groups = viewer ? sql(`SELECT c.id,c.name FROM circles c
    JOIN circle_members m ON c.id=m.circle WHERE m.actor=? ORDER BY c.name,c.id`, viewer) : [];
  return {pages:rows.slice(0,30).map(p=>describe(sql,viewer,p,false)), groups,
    next:rows.length > 30 ? rows[29].updated : null};
}

// One catalog serializes mutations. A unique increasing timestamp keeps
// pagination stable even for concurrent uploads in the same millisecond.
function timestamp(sql) {
  return Math.max(Date.now(), (sql("SELECT MAX(updated) AS last FROM pages")[0].last || 0) + 1);
}
function record(sql, actor, page, updated, verb) {
  sql(`INSERT INTO page_activity VALUES(?,?,?,?) ON CONFLICT(actor,page)
    DO UPDATE SET verb=excluded.verb,updated=excluded.updated`, actor, page, updated, verb);
}
function member(sql, group, actor) {
  return sql("SELECT 1 FROM circle_members WHERE circle=? AND actor=?", group, actor).length > 0;
}
function metadata(sql, viewer, data, current) {
  let {title, scope, write, group = null, readers = [], writers = []} = data;
  check(typeof title === "string" && (title = title.trim().normalize("NFC")) &&
    title.length <= 100 && !/[\u0000-\u001f\u007f\u202a-\u202e\u2066-\u2069]/.test(title),
    "Choose a title of up to 100 characters.");
  check(scopes.includes(scope) && (write === "owner" || write === scope && scope !== "personal"),
    "Choose a valid audience and editing rule.");
  if (scope === "group") {
    check(typeof group === "string" && group.length <= 64 && member(sql, group, viewer),
      "Join the group before sharing a page with it.", 403);
  } else check(group === null || group === "", "Choose group visibility to set a group.");
  check(Array.isArray(readers) && Array.isArray(writers) && readers.length <= 32 && writers.length <= 32,
    "Add up to 32 readers and 32 writers.");
  const ids = [...readers, ...writers];
  check(new Set(ids).size === ids.length && ids.every(id=>personID(id) && id !== viewer &&
    (scope !== "group" || member(sql, group, id))), "Check each ID and its group membership. Use each ID once.");
  const id = current?.id || crypto.randomUUID().replaceAll("-", "");
  const tick = timestamp(sql);
  if (current) {
    // A newly admitted reader must not be able to replay old private edits
    // by requesting every step since version zero.
    sql(`UPDATE pages SET title=?,scope=?,circle=?,rule=?,updated=?,policy=policy+1,
      floor=version,volume=0 WHERE id=?`, title, scope, group || null, write, tick, id);
    sql("DELETE FROM page_grants WHERE page=?", id);
    sql("DELETE FROM page_history WHERE page=?", id);
  } else {
    check(sql("SELECT count(*) AS n FROM pages WHERE owner=?", viewer)[0].n < 500,
      "Remove an unused page to create another.", 409);
    const source = data.op === "fork" ? data.id : null;
    sql("INSERT INTO pages(id,owner,title,scope,circle,rule,updated,source) VALUES(?,?,?,?,?,?,?,?)",
      id, viewer, title, scope, group || null, write, tick, source);
    if (source) sql("INSERT INTO page_content SELECT ?,doc FROM page_content WHERE page=?", id, source);
    else sql("INSERT INTO page_content VALUES(?,?)", id, JSON.stringify(emptyDoc));
  }
  for (const actor of ids)
    sql("INSERT INTO page_grants VALUES(?,?,?)", id, actor, writers.includes(actor) ? "writer" : "reader");
  record(sql, viewer, id, tick, current ? "edited" : data.op === "fork" ? "forked" : "created");
  return {page:describe(sql, viewer, find(sql, viewer, id))};
}

// Presence is a lease, never stored in the journal or the public graph.
// Check membership again for each peer after removals from the parent group.
function neighbors(db, p, viewer, data) {
  const {rooms, sql} = db;
  const now = Date.now();
  let room = rooms.get(p.id);
  if (viewer && data.op === "sync" &&
      (data.policy === p.policy || (data.policy === undefined && p.policy === 1))) {
    if (!room) {
      if (rooms.size >= 256) rooms.delete(rooms.keys().next().value);
      room = new Map();
      rooms.set(p.id, room);
    }
    const {client, cursor} = data;
    const key = viewer + ":" + client;
    room.delete(key);
    // Cap concurrent presence entries per actor so one viewer cannot evict other editors.
    const ownedKeys = [];
    for (const k of room.keys()) {
      if (k.startsWith(viewer + ":")) ownedKeys.push(k);
    }
    while (ownedKeys.length >= 4) room.delete(ownedKeys.shift());
    if (room.size >= 64) room.delete(room.keys().next().value);
    const valid = integer(cursor?.anchor) && integer(cursor?.head) && (cursor.version ?? data.version) === p.version;
    room.set(key, {seen:now, peer:{id:viewer, client, version:p.version,
      anchor:valid ? cursor.anchor : null, head:valid ? cursor.head : null}});
  }
  const peers = [];
  let members;
  if (room?.size && p.circle) {
    const ids = [...new Set(Array.from(room.values(), value => value.peer.id))];
    members = new Set(sql("SELECT actor FROM circle_members WHERE circle=? AND actor IN (" +
      ids.map(()=>"?").join(",") + ")", p.circle, ...ids).map(row=>row.actor));
  }
  if (room) for (const [key, {seen, peer}] of room) {
    if (seen + 16000 <= now || members && !members.has(peer.id)) room.delete(key);
    else if (peer.id !== viewer || peer.client !== data.client) peers.push(peer);
  }
  return peers;
}
function limit(db, viewer) {
  const now = Date.now();
  let bucket = db.bursts.get(viewer);
  if (!bucket || bucket.end <= now) {
    if (db.bursts.size >= 2048) db.bursts.delete(db.bursts.keys().next().value);
    bucket = {count:0, end:now+10000};
    db.bursts.set(viewer, bucket);
  }
  check(++bucket.count <= 60, "Slow down and retry in a moment.", 429);
}
function content(sql, id) {
  return JSON.parse(sql("SELECT doc FROM page_content WHERE page=?", id)[0].doc);
}
const allowed = new Set(["replace","replaceAround","addMark","removeMark","addNodeMark","removeNodeMark","attr"]);
function commit(db, viewer, p, data) {
  limit(db, viewer);
  const {sql} = db;
  let doc = schema.nodeFromJSON(content(sql, p.id));
  // Decoding an unchanged image for every keystroke in a batch is expensive.
  // Retain only exact, checked values, and only for this transaction.
  const verified = new Set();
  let total = 0;
  for (const input of data.steps) {
    check(allowed.has(input?.stepType), "Unknown edit.");
    let json;
    try {
      const step = Step.fromJSON(schema, input);
      const result = step.apply(doc);
      if (result.failed) throw new Error();
      doc = validateDoc(result.doc, verified);
      json = JSON.stringify(step.toJSON());
    } catch { throw new PageError("Invalid edit. Review your changes.", 400); }
    const size = bytes(json);
    total += size;
    check(total <= maxRequest && doc.content.size <= maxDoc, "Edit is too large.", 413);
    p.volume += size;
    sql("INSERT INTO page_history VALUES(?,?,?,?,?,?)", p.id, ++p.version, viewer, data.client, json, p.volume);
  }
  const body = JSON.stringify(doc);
  check(bytes(body) <= maxDoc, "Page exceeds 900 KiB. Shorten it or remove an image.", 413);
  // Keep the latest 512 operations up to 3 MiB. Volume is a cumulative
  // counter so trimming doesn't read previous edit bodies.
  const old = sql(`SELECT MAX(seq) AS seq FROM page_history WHERE page=?
    AND (seq<=? OR volume<=?)`, p.id, p.version-512, p.volume-3*1024*1024)[0].seq;
  if (old != null) {
    p.floor = old;
    sql("DELETE FROM page_history WHERE page=? AND seq<=?", p.id, old);
  }
  p.updated = timestamp(sql);
  sql("UPDATE page_content SET doc=? WHERE page=?", body, p.id);
  sql("UPDATE pages SET version=?,updated=?,volume=?,floor=? WHERE id=?",
    p.version, p.updated, p.volume, p.floor, p.id);
  record(sql, viewer, p.id, p.updated, "edited");
}
function sync(db, viewer, p, data) {
  const {sql} = db;
  const {version, client, steps = []} = data;
  check(integer(version) && opaque(client) && Array.isArray(steps) && steps.length <= 48);
  if (steps.length) {
    check(canEdit(p, viewer), "You no longer have editing access.", 403);
    // A settings change can widen the audience without advancing the document.
    // The original client did not send a policy, so accept it only if this page
    // has never changed its sharing settings. Never infer a newer permission.
    check(data.policy === p.policy || (data.policy === undefined && p.policy === 1),
      "Sharing changed. Review your edits before saving.", 409, true);
  }
  check(version >= p.floor && version <= p.version,
    "Page history changed. Reopen this page to continue.", 409, true);
  // An old version is a pull, including retries with a lost acknowledgment.
  // The client rebases unconfirmed operations before resubmitting them.
  let committed = false;
  if (steps.length && version === p.version) {
    commit(db, viewer, p, data);
    committed = true;
  }
  const changes = [], clients = [];
  let size = 0;
  if (version < p.version) for (const row of sql(`SELECT author,client,step FROM page_history
      WHERE page=? AND seq>? ORDER BY seq LIMIT 48`, p.id, version)) {
    size += bytes(row.step);
    if (changes.length && size > maxRequest) break;
    changes.push(JSON.parse(row.step));
    clients.push(row.author === viewer ? row.client : row.author + ":" + row.client);
  }
  return {page:describe(sql, viewer, p), version:p.version, steps:changes, clients,
    more:version + changes.length < p.version, peers:neighbors(db, p, viewer, data), _committed:committed};
}
function command(db, data, viewer, admit) {
  const {sql} = db;
  const {op, id} = data;
  if (op === "list") return list(sql, viewer, data);
  check(["open","create","fork","access","sync","delete"].includes(op));
  if (op !== "open") {
    check(data.actor === viewer, "Your active ID changed. Reopen the page.", 409);
    if (op !== "sync") {
      check(viewer, "Sign in to manage pages.", 403);
      check(admit(viewer), "Please wait a minute before making more pages.", 429);
    }
  }
  if (op === "create") return metadata(sql, viewer, data);
  check(opaque(id), "Invalid page ID.");
  const p = find(sql, viewer, id);
  check(p, "Page unavailable for this ID.", 404);
  if (op === "open") return {page:describe(sql, viewer, p), doc:content(sql, id), peers:neighbors(db,p,viewer,data)};
  if (op === "sync") return sync(db, viewer, p, data);
  if (op === "fork") return metadata(sql, viewer, {op,id,title:data.title,scope:"personal",write:"owner"});
  check(p.owner === viewer, "Only the owner can change page access.", 403);
  check(data.policy === p.policy, "Page settings changed. Reopen before making changes.", 409);
  db.rooms.delete(id);
  if (op === "access") return metadata(sql, viewer, data, p);
  for (const table of ["page_activity","page_content","page_grants","page_history"])
    sql("DELETE FROM " + table + " WHERE page=?", id);
  sql("DELETE FROM pages WHERE id=?", id);
  return {deleted:true};
}

export async function pagesResponse(request, storage, accounts, admit, notify = null) {
  let viewer = null;
  const reply = (body, status=200) => Response.json({viewer,...body}, {status, headers});
  try {
    check(request.method === "POST", "Use POST.", 405);
    check(request.headers.get("origin") === new URL(request.url).origin &&
      request.headers.get("content-type")?.split(";")[0] === "application/json", "Open Pages in Launchpad.", 403);
    let data;
    try {
      data = await readBoundedJson(request, maxRequest);
    } catch (err) {
      if (err instanceof BoundedBodyError && err.status === 413) throw new PageError("Request exceeds 512 KiB.", 413);
      throw new PageError("Invalid JSON.", 400);
    }
    check(data && typeof data === "object" && !Array.isArray(data));
    const actor = await accounts.actor(request);
    if (!actor.guest && personID(actor.id)) viewer = actor.id;
    const db = database(storage);
    let pageNotice = null;
    // No awaits between session lookup, membership checks and persistence.
    const out = storage.transactionSync(() => {
      const priorGrants = notify && data.op === "access" && opaque(data.id)
        ? db.sql("SELECT actor FROM page_grants WHERE page=?", data.id).map(r => r.actor)
        : [];
      const res = command(db, data, viewer, admit);
      const committed = res?._committed === true;
      if (res && "_committed" in res) delete res._committed;
      if (notify && ((data.op === "sync" && committed) || data.op === "access")) {
        const meta = find(db.sql, viewer, data.id);
        const recipients = new Set();
        if (meta?.scope === "group" && meta.circle) {
          // Only active circle members may receive live edit/access events for group pages.
          for (const row of db.sql("SELECT actor FROM circle_members WHERE circle=?", meta.circle)) {
            recipients.add(row.actor);
          }
          if (data.op === "access") {
            for (const actorId of priorGrants) recipients.add(actorId);
          }
        } else {
          for (const actorId of priorGrants) recipients.add(actorId);
          if (meta?.owner) recipients.add(meta.owner);
          for (const row of db.sql("SELECT actor FROM page_grants WHERE page=?", data.id)) recipients.add(row.actor);
          if (meta?.circle) {
            for (const row of db.sql("SELECT actor FROM circle_members WHERE circle=?", meta.circle)) recipients.add(row.actor);
          }
          const room = db.rooms.get(data.id);
          if (room) for (const entry of room.values()) recipients.add(entry.peer.id);
        }
        pageNotice = { actors: [...recipients], event: { type: "page", page: data.id, op: data.op, actor: viewer } };
      }
      return res;
    });
    if (pageNotice) {
      try { notify(pageNotice.actors, pageNotice.event); } catch { /* Best-effort notification. */ }
    }
    return reply(out);
  } catch (error) {
    if (!(error instanceof PageError)) throw error;
    return reply({error:error.message, reset:error.reset}, error.status);
  }
}
