// One explicit private backup per signed-in ID and installed app. Its bytes
// never enter the public graph, the package bucket or a store listing.
import apps from "./packaged.json" with { type: "json" };

const installed = new Set(apps.filter(row => !row.service).map(row => row.id));
const maxBytes = 768 * 1024;
const utf8 = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const headers = {
  "cache-control": "private, no-store",
  "cross-origin-resource-policy": "same-origin",
  "x-content-type-options": "nosniff",
};
const reply = (value, status = 200) => Response.json(value, { status, headers });
const empty = owner => ({ owner, revision: null, updatedAt: null, data: null });
const initialized = new WeakSet();

class BackupError extends Error {
  constructor(status, message) { super(message); this.status = status; }
}
function check(condition, status, message) {
  if (!condition) throw new BackupError(status, message);
}

function database(storage) {
  const query = (sql, ...args) => storage.sql.exec(sql, ...args).toArray();
  if (!initialized.has(storage)) {
    query(`CREATE TABLE IF NOT EXISTS app_backups(
      owner TEXT NOT NULL, app TEXT NOT NULL, revision TEXT NOT NULL,
      updatedAt INTEGER NOT NULL, data BLOB NOT NULL, PRIMARY KEY(owner,app)
    )`);
    initialized.add(storage);
  }
  return query;
}

function read(storage, owner, app) {
  const [row] = database(storage)(
    "SELECT revision,updatedAt,data FROM app_backups WHERE owner=? AND app=?", owner, app);
  return row ? { ...row, owner, data: decoder.decode(row.data) } : empty(owner);
}

async function decode(request) {
  check(request.headers.get("content-type")?.split(";")[0] === "application/json", 415, "Expected JSON.");
  const size = Number(request.headers.get("content-length"));
  check(Number.isSafeInteger(size) && size > 0 && size <= 2 * 1024 * 1024, 413, "Invalid backup request size.");
  const body = await request.arrayBuffer();
  check(body.byteLength === size, 400, "Request length mismatch.");
  let message;
  try { message = JSON.parse(decoder.decode(body)); }
  catch { throw new BackupError(400, "Invalid backup JSON."); }
  check(message && Object.keys(message).length === 4 &&
    ["app","owner","revision","data"].every(field => Object.hasOwn(message, field)), 400, "Invalid backup fields.");
  check(installed.has(message.app), 400, "Choose an installed app.");
  check(message.revision === null || typeof message.revision === "string", 400, "Invalid backup revision.");
  return message;
}

function save(storage, owner, { app, revision, data }) {
  let bytes;
  if (data !== null) {
    check(typeof data === "string" && data.length > 0, 400, "Provide a backup or null to remove it.");
    bytes = utf8.encode(data);
    check(bytes.length <= maxBytes, 413, "Backup exceeds 768 KiB.");
    check(decoder.decode(bytes) === data, 400, "Backup contains invalid Unicode.");
  }
  const query = database(storage);
  // Comparing and writing share a transaction. Random revisions prevent two
  // writes in one millisecond or deleting and recreating a slot from colliding.
  return storage.transactionSync(() => {
    const [current] = query("SELECT revision FROM app_backups WHERE owner=? AND app=?", owner, app);
    check((current?.revision ?? null) === revision, 409, "Backup changed. Check the saved copy before replacing it.");
    if (data === null) {
      query("DELETE FROM app_backups WHERE owner=? AND app=?", owner, app);
      return empty(owner);
    }
    const next = crypto.randomUUID(), updatedAt = Date.now();
    query("INSERT OR REPLACE INTO app_backups(owner,app,revision,updatedAt,data) VALUES(?,?,?,?,?)",
      owner, app, next, updatedAt, bytes.buffer);
    return { owner, revision: next, updatedAt, data };
  });
}

export async function backupResponse(request, storage, accounts, admit) {
  try {
    const { origin, searchParams } = new URL(request.url);
    const write = request.method === "POST";
    check(write || request.method === "GET", 405, "Use GET or POST.");
    const source = request.headers.get("origin");
    check(source === origin || (!write && source === null), 403, "Same-origin request required.");
    const actor = await accounts.actor(request);
    check(actor && !actor.guest && /^u-[0-9a-f]{64}$/.test(actor.id), 401, "Sign in at Launchpad first.");
    if (!write) {
      const app = searchParams.get("app");
      check([...searchParams].length === 1 && installed.has(app), 400, "Choose one installed app.");
      return reply(read(storage, actor.id, app));
    }
    check(![...searchParams].length, 400, "Send backup fields in the request body.");
    check(admit(actor.id), 429, "Too many backup requests. Try again in a minute.");
    const message = await decode(request);
    // A linked ID may have switched while this request was uploading.
    const current = await accounts.actor(request);
    check(current && !current.guest && current.id === actor.id && message.owner === actor.id,
      409, "Account changed. Check your active ID and try again.");
    return reply(save(storage, actor.id, message));
  } catch (error) {
    if (error instanceof BackupError) return reply({ error: error.message }, error.status);
    return reply({ error: "Backups temporarily unavailable." }, 503);
  }
}
