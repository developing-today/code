// Private data is scoped by the authenticated ID, never by a URL, an
// untrusted filename or the public graph. Small writes stay in one SQLite
// transaction. Large flights stream to a fresh R2 key before the head moves.
export const savePath = "/try/store/saves";
export const saveInternal = "/internal/private-saves";
const tenant = (store, owner) => store.idFromName("private-saves-v1-" + owner);
const objectKey = (state, rev) => "launchpad-private/v1/" + state.id.toString() + "/" + rev;
const MiB = 1024 * 1024;
const maxObject = 32 * MiB, maxTotal = 512 * MiB, maxNames = 65536, page = 200;
const noDataHash = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const headers = { "cache-control": "private, no-store", "x-content-type-options": "nosniff" };
const json = (data, status = 200) => Response.json(data, { status, headers });
const fail = (status, error) => json({error}, status);
const invalid = () => fail(400, "Invalid save request.");
const unavailable = () => fail(503, "Cannot verify or store this save. Keep your local copy.");
const quota = () => fail(413, "Save space for this ID is full.");
const hex = bytes => Array.from(new Uint8Array(bytes), b=>b.toString(16).padStart(2, "0")).join("");
const sha = async bytes => hex(await crypto.subtle.digest("SHA-256", bytes));
const validOwner = id => typeof id === "string" && /^u-[a-f0-9]{64}$/.test(id) && id !== "u-" + "0".repeat(64);
const validName = name => typeof name === "string" && name.length > 0 && name.length <= 512 &&
  !/[\u0000-\u001f\u007f\ud800-\udfff]/u.test(name);
const revision = s => typeof s === "string" && /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(s);

function command(header) {
  if (!header || header.length > 8192) return;
  let c;
  try { c = JSON.parse(decodeURIComponent(header)); } catch { return; }
  if (!validOwner(c?.owner) || !["app","sprite","notebook","flight"].includes(c.kind)) return;
  if (c.op === "list") return c.cursor == null || validName(c.cursor) ? c : undefined;
  if (!validName(c.name)) return;
  if (c.op === "read") return revision(c.rev) ? c : undefined;
  if (!["write","remove"].includes(c.op) || (c.base !== null && !revision(c.base))) return;
  if (c.op === "write" && c.hash !== undefined && (typeof c.hash !== "string" || !/^[a-f0-9]{64}$/.test(c.hash))) return;
  return c;
}

export async function routeSaves(request, store, actor) {
  if (request.method !== "POST") return fail(405, "Use POST.");
  if (!actor || actor.guest || !validOwner(actor.id)) return fail(401, "A save ID is required.");
  if (request.headers.get("origin") !== new URL(request.url).origin ||
      request.headers.get("content-type")?.split(";")[0] !== "application/octet-stream")
    return fail(403, "Save from this site.");
  const header = request.headers.get("x-id-save");
  const c = command(header);
  if (!c) return invalid();
  if (actor.id !== c.owner) return fail(403, "Save ID changed. Reload to continue.");
  const size = Number(request.headers.get("content-length") ?? (request.body ? NaN : 0));
  if (!Number.isSafeInteger(size) || size < 0 || size > maxObject || (size && !request.body) ||
      (c.op !== "write" && size > 0)) return fail(413, "Unexpected save size.");
  if (size > MiB && !c.hash) return invalid();
  return store.get(tenant(store, actor.id)).fetch("https://saves.internal" + saveInternal, {
    method: "POST", body: size ? request.body : null,
    headers: { "x-id-save": header, "x-private-owner": actor.id, "x-private-length": String(size) },
  });
}

function createTables(sql) {
  sql.exec("CREATE TABLE IF NOT EXISTS save_heads (" +
    "kind TEXT, name TEXT, rev TEXT UNIQUE, prior TEXT, hash TEXT, size INTEGER, updated INTEGER, deleted INTEGER, " +
    "PRIMARY KEY(kind,name))");
  sql.exec("CREATE TABLE IF NOT EXISTS save_bodies (rev TEXT PRIMARY KEY, data BLOB NOT NULL)");
  sql.exec("CREATE TABLE IF NOT EXISTS save_usage (slot INTEGER PRIMARY KEY, names INTEGER, bytes INTEGER)");
  sql.exec("INSERT OR IGNORE INTO save_usage VALUES(1,0,0)");
  sql.exec("CREATE TABLE IF NOT EXISTS save_rates (minute INTEGER PRIMARY KEY, n INTEGER, bytes INTEGER)");
  sql.exec("CREATE TABLE IF NOT EXISTS save_retired (rev TEXT PRIMARY KEY, size INTEGER, expires INTEGER)");
}

function admit(sql, size) {
  const minute = Math.floor(Date.now()/60000);
  sql.exec("DELETE FROM save_rates WHERE minute<>?", minute);
  return sql.exec("INSERT INTO save_rates VALUES(?,1,?) ON CONFLICT(minute) DO UPDATE SET " +
    "n=n+1, bytes=bytes+excluded.bytes WHERE n<2400 AND bytes+excluded.bytes<=? RETURNING n",
    minute, size, 256 * MiB).toArray().length === 1;
}

const head = (sql, c) => sql.exec("SELECT * FROM save_heads WHERE kind=? AND name=?", c.kind, c.name).toArray()[0];
const item = row => row ? {
  name: row.name, rev: row.rev, hash: row.hash, size: row.size, updated: row.updated, deleted: !!row.deleted,
} : null;
const conflict = row => json({item:item(row)}, 409);
function list(sql, c) {
  const rows = sql.exec("SELECT * FROM save_heads WHERE kind=? AND name>? ORDER BY name LIMIT ?",
    c.kind, c.cursor ?? "", page + 1).toArray();
  const cursor = rows.length > page ? rows[page-1].name : null;
  return json({items: rows.slice(0,page).map(item), cursor});
}

async function read(state, bucket, row, c) {
  if (!row || row.rev !== c.rev) return conflict(row);
  if (row.deleted) return fail(404, "This save was removed.");
  let body;
  if (row.size <= MiB) {
    body = state.storage.sql.exec("SELECT data FROM save_bodies WHERE rev=?", row.rev).toArray()[0]?.data;
    if (body?.byteLength !== row.size || await sha(body) !== row.hash) return unavailable();
  } else {
    const obj = await bucket.get(objectKey(state, row.rev));
    if (!obj?.body || obj.size !== row.size || hex(obj.checksums?.sha256) !== row.hash) return unavailable();
    body = obj.body;
  }
  return new Response(body, {headers:{...headers, "content-type":"application/octet-stream"}});
}

// The same commit that publishes a new head removes its staging lease and
// retires any old object. Cancellation leaves a bounded, expiring lease.
async function schedule(storage) {
  if (storage.setAlarm && !await storage.getAlarm()) {
    await storage.put("private-save-tenant", true);
    await storage.setAlarm(Date.now()+60000);
  }
}

export async function sweepSaves(state, bucket, now = Date.now()) {
  const storage = state.storage;
  if (!await storage.get("private-save-tenant")) return false;
  const sql = storage.sql;
  // Arm the retry first. A failed R2 delete never loses its SQLite receipt.
  await storage.setAlarm(now + 60000);
  for (const {rev} of sql.exec("SELECT rev FROM save_retired WHERE expires<=? LIMIT 64", now).toArray()) {
    try {
      await bucket.delete(objectKey(state, rev));
      sql.exec("DELETE FROM save_retired WHERE rev=?", rev);
    } catch {
      break;
    }
  }
  if (!sql.exec("SELECT 1 FROM save_retired LIMIT 1").toArray().length) await storage.deleteAlarm();
  return true;
}

function fits(sql, c, old, size) {
  const usage = sql.exec("SELECT names,bytes FROM save_usage WHERE slot=1").toArray()[0];
  const extra = old ? 0 : 256 + new TextEncoder().encode(c.name).byteLength;
  const delta = size - (old?.size ?? 0) + extra;
  if ((!old && usage.names >= maxNames) || usage.bytes + delta > maxTotal) return;
  return delta;
}

function activate(sql, c, rev, size, hash, data) {
  const old = head(sql, c);
  const deleted = c.op === "remove";
  // Re-read after hashing or R2 I/O. A replay of the current operation
  // returns its original receipt, even after a lost acknowledgement.
  if (old && (c.base === old.prior || c.base === old.rev) &&
      !!old.deleted === deleted && old.size === size && old.hash === hash)
    return json({item:item(old)});
  if ((old?.rev ?? null) !== c.base) return conflict(old);
  const delta = fits(sql, c, old, size);
  if (delta === undefined) return quota();
  if (size > MiB) {
    if (!sql.exec("DELETE FROM save_retired WHERE rev=? AND expires>? RETURNING rev",
      rev, Date.now()).toArray().length) return unavailable();
  } else if (!deleted) {
    if (size) sql.exec("INSERT INTO save_bodies VALUES(?,?)", rev, data);
    else sql.exec("INSERT INTO save_bodies VALUES(?,zeroblob(0))", rev);
  }
  if (old?.size > MiB) sql.exec("INSERT INTO save_retired VALUES(?,?,0)", old.rev, old.size);
  else if (old && !old.deleted) sql.exec("DELETE FROM save_bodies WHERE rev=?", old.rev);
  sql.exec("INSERT OR REPLACE INTO save_heads VALUES(?,?,?,?,?,?,?,?)",
    c.kind, c.name, rev, c.base, hash, size, Date.now(), Number(deleted));
  sql.exec("UPDATE save_usage SET names=names+?, bytes=bytes+? WHERE slot=1", old ? 0 : 1, delta);
  return json({item:item(head(sql, c))});
}

async function mutate(state, bucket, request, c, size, old) {
  if ((old?.rev ?? null) !== c.base && old?.prior !== c.base) return conflict(old);
  const {storage} = state, {sql} = storage;
  if (fits(sql, c, old, size) === undefined) return quota();
  const rev = crypto.randomUUID();
  let data, hash = noDataHash;
  if (size > MiB) {
    await schedule(storage);
    const {n,bytes} = sql.exec("SELECT count(*) n,coalesce(sum(size),0) bytes FROM save_retired").toArray()[0];
    if (n >= 256 || bytes + size > 256 * MiB) return fail(429, "Finishing uploads. Retry shortly.");
    sql.exec("INSERT INTO save_retired VALUES(?,?,?)", rev, size, Date.now() + 1800000);
    const sha256 = Uint8Array.from(c.hash.match(/../g), b => parseInt(b,16)).buffer;
    try {
      const obj = await bucket.put(objectKey(state, rev), request.body, {sha256});
      if (!obj || obj.size !== size || hex(obj.checksums?.sha256) !== c.hash) return unavailable();
      return storage.transactionSync(() => activate(sql, c, rev, size, c.hash));
    } finally {
      // A winning revision no longer has a receipt here. Failed uploads,
      // lost races and duplicate writes can be reclaimed right away.
      sql.exec("UPDATE save_retired SET expires=0 WHERE rev=?", rev);
    }
  }
  if (c.op === "write") {
    data = await request.arrayBuffer();
    hash = await sha(data);
    if (data.byteLength !== size || (c.hash && c.hash !== hash)) return invalid();
  }
  if (old?.size > MiB) await schedule(storage);
  return storage.transactionSync(() => activate(sql, c, rev, size, hash, data));
}

export async function serveSaves(state, store, request, bucket) {
  const owner = request.headers.get("x-private-owner");
  if (!validOwner(owner) || state.id.toString() !== tenant(store, owner).toString())
    return fail(404, "Unknown save ID.");
  const c = command(request.headers.get("x-id-save"));
  const size = Number(request.headers.get("x-private-length"));
  if (!c || c.owner !== owner || !Number.isSafeInteger(size) || size < 0 || size > maxObject) return invalid();
  try {
    const {sql} = state.storage;
    createTables(sql);
    if (!admit(sql, size)) return fail(429, "Retry saves in a minute.");
    if (c.op === "list") return list(sql, c);
    const old = head(sql, c);
    if (c.op === "read") return await read(state, bucket, old, c);
    return await mutate(state, bucket, request, c, size, old);
  } catch {
    return unavailable();
  }
}
