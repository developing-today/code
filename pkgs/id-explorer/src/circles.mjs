// Circles use a signed-in Launchpad ID and the catalog actor's SQLite store.
// Nothing here enters D1, R2 or public graph packs. Membership grants all
// history while active. The host can read messages and cannot recall copies.
import { Buffer } from "node:buffer";
import { normalizeCategory, normalizeTarget } from "../community/discussion.mjs";
import { decodeRaster } from "./graph-media.mjs";
import { BoundedBodyError, readBoundedText } from "./bounded-body.mjs";

const imageLimit = 192 * 1024;
const circleLimit = 32 * 1024 * 1024;
const accountMediaLimit = 64 * 1024 * 1024;
const maxPostsPerCircle = 5000;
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
    // Optional context leaves existing posts intact. Include the circle in
    // every join and index, including projections of the original reply graph.
    query(`CREATE TABLE IF NOT EXISTS circle_context(
      circle TEXT NOT NULL, seq INTEGER NOT NULL, quote_id TEXT, image_id TEXT,
      PRIMARY KEY(circle,seq))`);
    query("CREATE INDEX IF NOT EXISTS circle_quotes ON circle_context(circle,quote_id,seq)");
    query("CREATE INDEX IF NOT EXISTS circle_images ON circle_context(circle,image_id,seq)");
    query(`CREATE TABLE IF NOT EXISTS circle_media(
      circle TEXT NOT NULL, id TEXT NOT NULL, actor TEXT NOT NULL, created INTEGER NOT NULL,
      alt TEXT NOT NULL, size INTEGER NOT NULL, width INTEGER NOT NULL, height INTEGER NOT NULL,
      bytes BLOB NOT NULL, PRIMARY KEY(circle,id))`);
    query("CREATE TABLE IF NOT EXISTS circle_usage(circle TEXT PRIMARY KEY, size INTEGER NOT NULL)");
    ready.add(storage);
  }
  return query;
}

async function command(request) {
  check(request.headers.get("content-type")?.split(";")[0] === "application/json", "Expected JSON.", 415);
  const maxAllowed = 65536 + 4 * Math.ceil(imageLimit / 3);
  const declared = request.headers.get("content-length");
  let text;
  try {
    text = await readBoundedText(request, maxAllowed);
  } catch (err) {
    if (err instanceof BoundedBodyError) throw new CircleError("Missing or oversized request.", err.status);
    throw err;
  }
  const actualBytes = new TextEncoder().encode(text).byteLength;
  if (declared !== null) check(actualBytes === Number(declared.trim()), "Request length mismatch.");
  let data;
  try { data = JSON.parse(text); }
  catch { throw new CircleError("Invalid JSON.", 400); }
  check(data && typeof data.op === "string", "Select a circle action.");
  check(actualBytes <= 65536 || data.op === "post", "Oversized request.", 413);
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

// Timeline and object queries never load pixels. Fetching a single image
// separately requires a fresh session and a fresh membership check.
const posts = `SELECT p.seq,p.id,p.actor,p.text,p.created,p.target,p.category,p.replyTo,
    c.quote_id,i.id AS image_id,i.alt,i.size,i.width,i.height
  FROM circle_posts p
  LEFT JOIN circle_context c ON c.circle=p.circle AND c.seq=p.seq
  LEFT JOIN circle_media i ON i.circle=p.circle AND i.id=c.image_id`;

function message(row) {
  const { quote_id, image_id, alt, size, width, height, ...item } = row;
  const image = image_id ? { id: image_id, mime: "image/png", alt, size, width, height } : null;
  return { ...item, quote: quote_id, image };
}

function parentPost(query, circle, id) {
  check(uuid(id), "Invalid message ID.");
  const parent = query(posts + " WHERE p.circle=? AND p.id=?", circle, id)[0];
  check(parent, "Message unavailable.", 404);
  return message(parent);
}

function media(query, circle, id, download = false) {
  check(uuid(id), "Invalid image ID.");
  const row = query(`SELECT id,actor,created,alt,size,width,height${download ? ",bytes" : ""}
    FROM circle_media WHERE circle=? AND id=?`, circle, id)[0];
  check(row, "Object unavailable.", 404);
  const { bytes, ...details } = row;
  const result = { ...details, mime: "image/png" };
  if (download) result.data = Buffer.from(bytes).toString("base64");
  return result;
}

function attachment(query, circle, image) {
  if (image == null) return null;
  if (typeof image === "string") return media(query, circle, image);
  check(typeof image === "object" && Object.keys(image).every(k => k === "data" || k === "alt") &&
    typeof image.data === "string", "Select a PNG image.");
  check(image.data.length <= 4 * Math.ceil(imageLimit / 3), "Images are limited to 192 KiB.", 413);
  const bytes = decodeRaster("data:image/png;base64," + image.data);
  check(bytes, "Use a static PNG image.", 415);
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const width = view.getUint32(16), height = view.getUint32(20);
  check(width <= 1280 && height <= 1280, "Images are limited to 1280 pixels per side.", 413);
  const alt = image.alt ?? "";
  check(typeof alt === "string" && [...alt].length <= 160 && !/[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(alt),
    "Use an image description of up to 160 characters.");
  return { alt: alt.trim(), size: bytes.byteLength, width, height, bytes };
}

function saveImage(query, circle, viewer, created, image) {
  if (!image || image.id) return image?.id ?? null;
  const { alt, size, width, height, bytes } = image;
  // The quota, bytes, post and links commit together in the caller's transaction.
  const acctBytes = Number(query("SELECT coalesce(sum(size),0) AS s FROM circle_media WHERE actor=?", viewer)[0]?.s ?? 0);
  check(acctBytes + size <= accountMediaLimit, "Your account has reached its 64 MiB circle image limit.", 413);
  const usage = query(`INSERT INTO circle_usage VALUES(?,?)
    ON CONFLICT(circle) DO UPDATE SET size=size+excluded.size RETURNING size`, circle, size)[0];
  check(usage.size <= circleLimit, "This group has reached its 32 MiB image limit.", 413);
  const id = crypto.randomUUID();
  query("INSERT INTO circle_media VALUES(?,?,?,?,?,?,?,?,?)",
    circle, id, viewer, created, alt, size, width, height, bytes.buffer);
  return id;
}

function timeline(query, viewer, circle, data) {
  const limit = pageNumber(data.limit ?? 25, 50);
  const args = [circle.id, pageNumber(data.before ?? Number.MAX_SAFE_INTEGER, Number.MAX_SAFE_INTEGER)];
  const { target, category } = filters(data);
  let sql = posts + " WHERE p.circle=? AND p.seq<?";
  let parent = null;
  if (data.thread != null) {
    parent = parentPost(query, circle.id, data.thread);
    check((target === null || target === parent.target) && (category === null || category === parent.category),
      "Thread outside the selected discussion.", 404);
    sql += " AND p.replyTo=?";
    args.push(parent.id);
  }
  if (target !== null) { sql += " AND p.target=?"; args.push(target); }
  if (category !== null) { sql += " AND p.category=?"; args.push(category); }
  const items = query(sql + " ORDER BY p.seq DESC LIMIT ?", ...args, limit + 1);
  const next = items.length > limit ? items[limit - 1].seq : null;
  const members = query("SELECT actor FROM circle_members WHERE circle=? ORDER BY actor", circle.id).map(m => m.actor);
  return { viewer, circle, members, items: items.slice(0, limit).map(message), parent, next };
}

function post(query, viewer, data, indexPost) {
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
  const quote = data.quote == null ? null : parentPost(query, circle, data.quote).id;
  const image = attachment(query, circle, data.image);
  const old = query(posts + " WHERE p.circle=? AND p.actor=? AND p.nonce=?", circle, viewer, nonce)[0];
  if (old) {
    const sameImage = image?.bytes
      ? old.image_id && old.alt === image.alt && media(query, circle, old.image_id, true).data === data.image.data
      : old.image_id === (image?.id ?? null);
    check(old.text === text && old.target === target && old.category === category && old.replyTo === replyTo &&
      old.quote_id === quote && sameImage, "This message nonce has already been used.", 409);
    return { id: old.id };
  }
  const postCount = Number(query("SELECT count(*) AS n FROM circle_posts WHERE circle=?", circle)[0]?.n ?? 0);
  check(postCount < maxPostsPerCircle, "This circle has reached its 5,000 message limit.", 409);
  const id = crypto.randomUUID(), created = Date.now();
  const imageId = saveImage(query, circle, viewer, created, image);
  // A cursor advances for this circle only. Gaps would disclose activity in other groups.
  const { seq } = query(`INSERT INTO circle_posts(id,circle,actor,nonce,text,created,target,category,replyTo,seq)
    SELECT ?,?,?,?,?,?,?,?,?,coalesce(max(seq),0)+1 FROM circle_posts WHERE circle=? RETURNING seq`,
    id, circle, viewer, nonce, text, created, target, category, replyTo, circle)[0];
  if (quote || imageId) query("INSERT INTO circle_context VALUES(?,?,?,?)", circle, seq, quote, imageId);
  // An opted-in private host indexes only new, authorized posts in this
  // transaction. No body, destination or client-supplied event is forwarded.
  if (indexPost) check(indexPost(id) === true, "Could not record the post.", 503);
  return { id };
}

// An edge cursor orders by the source post's per-circle sequence and a
// stable relation number. The original reply index includes historical
// posts. Read one bounded window from each relevant index, then merge.
function objectPage(query, viewer, data) {
  const { circle, id, direction = "both", relation } = data;
  const limit = pageNumber(data.limit ?? 25, 50);
  const before = pageNumber(data.before ?? Number.MAX_SAFE_INTEGER, Number.MAX_SAFE_INTEGER);
  const relations = ["reply", "quote", "image"];
  check(uuid(id), "Invalid object ID.");
  check(["in", "out", "both"].includes(direction), "Invalid edge direction.");
  check(relation == null || relations.includes(relation), "Invalid edge relation.");
  const row = query(posts + " WHERE p.circle=? AND p.id=?", circle, id)[0];
  const object = row ? { kind: "post", ...message(row) } : { kind: "image", ...media(query, circle, id) };
  const found = [];
  for (const [i, name] of relations.entries()) {
    if (relation != null && relation !== name) continue;
    const add = (seq, from, to) => {
      const cursor = (seq - 1) * 3 + i + 1;
      if (cursor < before) found.push({ cursor, edge: { from, to, relation: name } });
    };
    if (row && direction !== "in") {
      const to = [row.replyTo, row.quote_id, row.image_id][i];
      if (to) add(row.seq, id, to);
    }
    if (direction === "out" || (name === "image") !== (object.kind === "image")) continue;
    const sql = name === "reply"
      ? "SELECT seq,id FROM circle_posts WHERE circle=? AND replyTo=? AND seq<=? ORDER BY seq DESC LIMIT ?"
      : `SELECT c.seq,p.id FROM circle_context c JOIN circle_posts p ON p.circle=c.circle AND p.seq=c.seq
         WHERE c.circle=? AND c.${name}_id=? AND c.seq<=? ORDER BY c.seq DESC LIMIT ?`;
    const maxSeq = Math.floor((before - i + 1) / 3);
    for (const edge of query(sql, circle, id, maxSeq, limit + 1)) add(edge.seq, edge.id, id);
  }
  found.sort((a, b) => b.cursor - a.cursor);
  const next = found.length > limit ? found[limit - 1].cursor : null;
  return { viewer, object, edges: found.slice(0, limit).map(item => item.edge), next };
}

// All membership checks and changes use the same synchronous transaction.
// There is no await between authorizing a post and storing it.
function dispatch(query, viewer, data, indexPost) {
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
  if (op === "object") {
    only("circle", "id", "direction", "relation", "before", "limit");
    return objectPage(query, viewer, data);
  }
  if (op === "media") {
    only("circle", "id");
    return { viewer, ...media(query, id, data.id, true) };
  }
  if (op === "post") {
    only("circle", "text", "nonce", "target", "category", "replyTo", "quote", "image");
    return post(query, viewer, data, indexPost);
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

export async function circleResponse(request, storage, actor, admit, notify = null, indexPost = null) {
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
      if (!["read", "object", "media"].includes(data.op)) check(admit(viewer), "Try again in a minute.", 429);
    } else {
      // Avoid putting URLs and categories in access logs. Filtered reads use a POST body.
      check([...searchParams.keys()].every(k => ["circle", "thread", "before", "limit"].includes(k) &&
        searchParams.getAll(k).length === 1), "Unexpected circle query.");
      data = { op: searchParams.has("circle") ? "read" : "list", ...Object.fromEntries(searchParams) };
    }
    const query = database(storage);
    let membersToNotify = [];
    const payload = storage.transactionSync(() => {
      const out = dispatch(query, viewer, data, indexPost);
      if (notify && write && ["post", "add", "remove"].includes(data.op)) {
        membersToNotify = query("SELECT actor FROM circle_members WHERE circle=?", data.circle).map(r => r.actor);
        if (data.op === "remove" && publisher(data.member)) membersToNotify.push(data.member);
      }
      return out;
    });
    if (notify && membersToNotify.length) {
      try {
        notify(membersToNotify, { type: "circle", circle: data.circle, op: data.op, actor: viewer });
      } catch {
        /* Best-effort live notification. */
      }
    }
    return respond(payload);
  } catch (error) {
    if (error instanceof CircleError) return respond({ error: error.message }, error.status);
    // Neither payload nor SQL error text belongs in operator logs.
    return respond({ error: "Circles temporarily unavailable." }, 503);
  }
}
