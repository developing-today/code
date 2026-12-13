// Circles use a signed-in Launchpad ID and the catalog actor's SQLite store.
// Nothing here enters D1, R2 or public graph packs. Membership grants all
// history while active. The host can read messages and cannot recall copies.
import { normalizeCategory, normalizeTarget } from "../community/discussion.mjs";

const ready = new WeakSet();
const headers = { "cache-control": "private, no-store", "x-content-type-options": "nosniff",
  "cross-origin-resource-policy": "same-origin" };
const respond = (data, status = 200) => Response.json(data, { status, headers });
const publisher = value => typeof value === "string" && /^u-[0-9a-f]{64}$/.test(value);
const uuid = value => typeof value === "string" &&
  /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/.test(value);

class CircleError extends Error {
  constructor(message, status) { super(message); this.status = status; }
}
function check(ok, message, status = 400) {
  if (!ok) throw new CircleError(message, status);
}

function database(storage) {
  const query = (sql, ...args) => storage.sql.exec(sql, ...args).toArray();
  if (!ready.has(storage)) {
    query("CREATE TABLE IF NOT EXISTS circle_users(id TEXT PRIMARY KEY)");
    query("CREATE TABLE IF NOT EXISTS circles(id TEXT PRIMARY KEY, owner TEXT NOT NULL, name TEXT NOT NULL)");
    query("CREATE INDEX IF NOT EXISTS circle_owner ON circles(owner)");
    query("CREATE TABLE IF NOT EXISTS circle_members(circle TEXT, actor TEXT, PRIMARY KEY(circle,actor))");
    query("CREATE INDEX IF NOT EXISTS circle_access ON circle_members(actor,circle)");
    query(`CREATE TABLE IF NOT EXISTS circle_posts(
      seq INTEGER NOT NULL, id TEXT UNIQUE NOT NULL, circle TEXT NOT NULL, actor TEXT NOT NULL,
      nonce TEXT NOT NULL, text TEXT NOT NULL, created INTEGER NOT NULL, target TEXT,
      category TEXT, replyTo TEXT, PRIMARY KEY(circle,seq), UNIQUE(circle,actor,nonce))`);
    query("CREATE INDEX IF NOT EXISTS circle_targets ON circle_posts(circle,target,seq)");
    query("CREATE INDEX IF NOT EXISTS circle_categories ON circle_posts(circle,category,seq)");
    query("CREATE INDEX IF NOT EXISTS circle_replies ON circle_posts(circle,replyTo,seq)");
    ready.add(storage);
  }
  return query;
}

async function command(request) {
  check(request.headers.get("content-type")?.split(";")[0] === "application/json", "Expected JSON.", 415);
  const size = Number(request.headers.get("content-length"));
  check(size > 0 && size <= 65536, "Missing or oversized request.", 413);
  const bytes = await request.arrayBuffer();
  check(bytes.byteLength === size, "Request length mismatch.");
  let data;
  try { data = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes)); }
  catch { throw new CircleError("Invalid JSON.", 400); }
  check(data && typeof data.op === "string", "Select a circle action.");
  return data;
}

function filters(data) {
  try {
    return {
      target: data.target == null ? null : normalizeTarget(data.target),
      category: data.category == null ? null : normalizeCategory(data.category),
    };
  } catch { throw new CircleError("Invalid discussion target or category.", 400); }
}

function pageNumber(value, max) {
  check(["number", "string"].includes(typeof value) && /^[1-9][0-9]*$/.test(value) &&
    Number.isSafeInteger(Number(value)) && Number(value) <= max, "Invalid page size or cursor.");
  return Number(value);
}

const columns = "seq,id,actor,text,created,target,category,replyTo";
function parentPost(query, circle, id) {
  check(uuid(id), "Invalid message ID.");
  const parent = query(`SELECT ${columns} FROM circle_posts WHERE circle=? AND id=?`, circle, id)[0];
  check(parent, "Message unavailable.", 404);
  return parent;
}

function timeline(query, viewer, circle, data) {
  const limit = pageNumber(data.limit ?? 25, 50);
  const args = [circle.id, pageNumber(data.before ?? Number.MAX_SAFE_INTEGER, Number.MAX_SAFE_INTEGER)];
  const { target, category } = filters(data);
  let sql = `SELECT ${columns} FROM circle_posts WHERE circle=? AND seq<?`;
  let parent = null;
  if (data.thread != null) {
    parent = parentPost(query, circle.id, data.thread);
    check((target === null || target === parent.target) && (category === null || category === parent.category),
      "Thread outside the selected discussion.", 404);
    sql += " AND replyTo=?";
    args.push(parent.id);
  }
  if (target !== null) { sql += " AND target=?"; args.push(target); }
  if (category !== null) { sql += " AND category=?"; args.push(category); }
  const items = query(sql + " ORDER BY seq DESC LIMIT ?", ...args, limit + 1);
  const next = items.length > limit ? items[limit - 1].seq : null;
  const members = query("SELECT actor FROM circle_members WHERE circle=? ORDER BY actor", circle.id).map(m => m.actor);
  return { viewer, circle, members, items: items.slice(0, limit), parent, next };
}

function post(query, viewer, data) {
  const { circle, text, nonce, replyTo = null } = data;
  check(uuid(nonce), "Supply a unique message nonce.");
  check(typeof text === "string" && text.trim() && !/[\0\p{Cs}]/u.test(text), "Write a message.");
  check(new TextEncoder().encode(text).length <= 8192, "Keep your message within 8 KiB.", 413);
  let { target, category } = filters(data);
  if (replyTo !== null) {
    const parent = parentPost(query, circle, replyTo);
    check((target === null || target === parent.target) && (category === null || category === parent.category),
      "Replies must stay in the same discussion.");
    target = parent.target;
    category = parent.category;
  }
  const old = query("SELECT * FROM circle_posts WHERE circle=? AND actor=? AND nonce=?", circle, viewer, nonce)[0];
  if (old) {
    check(old.text === text && old.target === target && old.category === category && old.replyTo === replyTo,
      "This message nonce has already been used.", 409);
    return { id: old.id };
  }
  const id = crypto.randomUUID();
  // A cursor advances for this circle only. Gaps would disclose activity in other groups.
  query(`INSERT INTO circle_posts(id,circle,actor,nonce,text,created,target,category,replyTo,seq)
    SELECT ?,?,?,?,?,?,?,?,?,coalesce(max(seq),0)+1 FROM circle_posts WHERE circle=?`,
    id, circle, viewer, nonce, text, Date.now(), target, category, replyTo, circle);
  return { id };
}

// All membership checks and changes use the same synchronous transaction.
// There is no await between authorizing a post and storing it.
function dispatch(query, viewer, data) {
  const { op, circle: id, member } = data;
  const only = (...allowed) => check(Object.keys(data).every(k =>
    k === "op" || k === "viewer" || allowed.includes(k)), "Unexpected circle fields.");
  if (op === "list") {
    only();
    // Register only a proven actor. There is no lookup by email or directory listing.
    query("INSERT OR IGNORE INTO circle_users VALUES(?)", viewer);
    const circles = query(`SELECT c.* FROM circle_members m JOIN circles c ON m.circle=c.id
      WHERE m.actor=? ORDER BY c.name,c.id`, viewer);
    return { viewer, circles };
  }
  if (op === "create") {
    only("name");
    const name = typeof data.name === "string" ? data.name.trim().normalize("NFC") : "";
    check(name && [...name].length <= 80 && !/[\p{Cc}\p{Cs}\p{Bidi_Control}\p{Zl}\p{Zp}]/u.test(name) &&
      /[^\s\p{Cf}]/u.test(name), "Use a circle name of 1–80 characters.");
    check(query("SELECT count(*) AS n FROM circles WHERE owner=?", viewer)[0].n < 64,
      "You own the maximum of 64 circles.", 409);
    const created = crypto.randomUUID();
    query("INSERT OR IGNORE INTO circle_users VALUES(?)", viewer);
    query("INSERT INTO circles VALUES(?,?,?)", created, viewer, name);
    query("INSERT INTO circle_members VALUES(?,?)", created, viewer);
    return { id: created };
  }
  check(uuid(id), "Invalid circle ID.");
  const circle = query(`SELECT c.* FROM circle_members m JOIN circles c ON c.id=m.circle
    WHERE m.circle=? AND m.actor=?`, id, viewer)[0];
  check(circle, "Circle unavailable.", 404);
  if (op === "read") {
    only("circle", "thread", "target", "category", "before", "limit");
    return timeline(query, viewer, circle, data);
  }
  if (op === "post") {
    only("circle", "text", "nonce", "target", "category", "replyTo");
    return post(query, viewer, data);
  }
  check(op === "add" || op === "remove", "Unknown circle action.");
  only("circle", "member");
  check(viewer === circle.owner || (op === "remove" && viewer === member), "Owner access required.", 403);
  check(publisher(member) && member !== circle.owner, "Choose a member other than the owner.");
  if (op === "add") {
    check(query("SELECT 1 FROM circle_users WHERE id=?", member).length,
      "Check the ID and ask this person to open Circles first.", 400);
    query("INSERT OR IGNORE INTO circle_members VALUES(?,?)", id, member);
    check(query("SELECT count(*) AS n FROM circle_members WHERE circle=?", id)[0].n <= 128,
      "A circle can have up to 128 members.", 409);
    check(query("SELECT count(*) AS n FROM circle_members WHERE actor=?", member)[0].n <= 256,
      "This account cannot join more circles.", 409);
  } else {
    query("DELETE FROM circle_members WHERE circle=? AND actor=?", id, member);
  }
  return { ok: true };
}

export async function circleResponse(request, storage, actor, admit) {
  try {
    const { origin, searchParams } = new URL(request.url);
    const source = request.headers.get("origin");
    const write = request.method === "POST";
    check(write || request.method === "GET", "Use GET or POST.", 405);
    check(source === origin || (!write && source === null), "Same-origin request required.", 403);
    check(actor?.guest === false && publisher(actor.id), "Sign in at Launchpad first.", 401);
    const viewer = actor.id;
    let data;
    if (write) {
      check(!searchParams.toString(), "Unexpected query parameters.");
      data = await command(request);
      check(data.viewer === viewer, "Account changed. Refresh Circles.", 409);
      if (data.op !== "read") check(admit(viewer), "Try again in a minute.", 429);
    } else {
      // Avoid putting URLs and categories in access logs. Filtered reads use a POST body.
      check([...searchParams.keys()].every(k => ["circle", "thread", "before", "limit"].includes(k) &&
        searchParams.getAll(k).length === 1), "Unexpected circle query.");
      data = { op: searchParams.has("circle") ? "read" : "list", ...Object.fromEntries(searchParams) };
    }
    const query = database(storage);
    return respond(storage.transactionSync(() => dispatch(query, viewer, data)));
  } catch (error) {
    if (error instanceof CircleError) return respond({ error: error.message }, error.status);
    // Neither payload nor SQL error text belongs in operator logs.
    return respond({ error: "Circles temporarily unavailable." }, 503);
  }
}
