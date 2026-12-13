import apps from "./packaged.json" with { type: "json" };
import { descriptor, digest, pack, unpack } from "../graph/pack.mjs";
import { maxBytes } from "../player/saves.mjs";

export const progressPath = "/try/player/progress";
export const progressInternal = "/internal/player-progress";
const tenant = (store, owner) => store.idFromName("player-progress-v1-" + owner);
const versions = new Map(apps.filter(app => !app.service).map(app => [app.id, app.version]));
const utf8 = new TextEncoder();
const validId = id => typeof id === "string" && /^content\/raw-blake3-256\.[0-9a-f]{64}$/.test(id);
const headers = { "cache-control": "private, no-store", "x-content-type-options": "nosniff" };
const reply = (data, status = 200) => Response.json(data, { status, headers });
const fail = (status, error) => reply({ error }, status);

// Only the authenticated session chooses the destination. Stream the body
// past the catalog so snapshot parsing, hashing and quotas scale per account.
export async function routeProgress(request, store, actor) {
  if (request.method !== "POST") return fail(405, "Use POST.");
  if (!actor || actor.guest) return fail(401, "Sign in to use backups.");
  if (request.headers.get("origin") !== new URL(request.url).origin ||
      request.headers.get("content-type")?.split(";")[0] !== "application/json")
    return fail(403, "Use the player on this site.");
  // JSON.stringify can double the quotes and backslashes in the payload.
  const length = Number(request.headers.get("content-length"));
  if (!Number.isSafeInteger(length) || length <= 0 || length > 2 * maxBytes + 1024)
    return fail(413, "Expected a bounded backup request.");
  return store.get(tenant(store, actor.id)).fetch("https://progress.internal" + progressInternal, {
    method: "POST", headers: { "x-progress-owner": actor.id }, body: request.body,
  });
}

const fields = new Set(["state", "player", "seats", "opponent", "seed", "order"]);
function validPayload(app, text) {
  let data;
  try { data = JSON.parse(text); } catch { return false; }
  // The guest validates its own snapshot on restore. Midway games also
  // produce non-JSON replay strings and pipe-delimited world snapshots.
  if (typeof data?.state !== "string" || !data.state || data.state === "{}" ||
      Object.keys(data).some(key => !fields.has(key))) return false;
  const { player, seats, opponent, seed, order } = data;
  const limit = app === "territory" ? 8 : 4;
  const seat = n => Number.isInteger(n) && n >= 1 && n <= limit;
  return (player === undefined || seat(player)) &&
    (seats === undefined || (Array.isArray(seats) && seats.length <= limit &&
      seats.every(seat) && new Set(seats).size === seats.length)) &&
    (opponent === undefined || ["shared", "easy", "tactical"].includes(opponent)) &&
    (seed === undefined || (typeof seed === "string" && /^\d{1,16}$/.test(seed))) &&
    (order === undefined || (Array.isArray(order) && order.length === 4 &&
      order.every(n => Number.isInteger(n) && n >= 0 && n < 4) && new Set(order).size === 4));
}

const file = (label, bytes) => ({
  kind: "file", format: "json", hash: digest(bytes), size: bytes.length, label, sources: [],
});
const rootBytes = ({ owner, app, version }) => utf8.encode(JSON.stringify({ owner, app, version }));

// A self-contained native graph per revision keeps pruning and deletion
// atomic. Nothing here is addressable via the public D1/R2 graph.
function checkpoint(command, bytes, savedAt) {
  const root = rootBytes(command);
  const app = file("app", root), save = file("snapshot", bytes);
  const edge = { kind: "link", from: descriptor(app), to: descriptor(save), relation: "checkpoint", note: "" };
  const property = (key, value) => ({ kind: "property", subject: descriptor(edge), key, value });
  // A → B → A must never resurrect the original compare-and-swap token.
  const entries = [app, save, edge, property("savedAt", savedAt), property("revision", crypto.randomUUID())];
  const graph = {
    objects: new Map(entries.map(obj => [descriptor(obj), obj])),
    blobs: new Map([[app.hash, root], [save.hash, bytes]]),
  };
  return { id: digest(pack(graph)), hash: save.hash, data: pack(graph, true).buffer };
}

function traverse(command, row) {
  const graph = unpack(new Uint8Array(row.data));
  if (digest(pack(graph)) !== row.id) throw new Error("Wrong revision");
  const from = descriptor(file("app", rootBytes(command)));
  const edge = [...graph.objects.values()].find(obj =>
    obj.kind === "link" && obj.from === from && obj.relation === "checkpoint");
  if (!edge) throw new Error("Wrong app");
  const save = graph.objects.get(edge.to);
  const time = { kind: "property", subject: descriptor(edge), key: "savedAt", value: row.savedAt };
  if (!graph.objects.has(descriptor(time)) || save.kind !== "file" || save.format !== "json" ||
      save.label !== "snapshot" || save.size !== row.bytes || save.hash !== row.hash)
    throw new Error("Wrong checkpoint");
  const payload = new TextDecoder("utf-8", { fatal: true }).decode(graph.blobs.get(save.hash));
  if (!validPayload(command.app, payload)) throw new Error("Invalid payload");
  return payload;
}

function progress(sql, command, bytes) {
  const { app, version, op, id, base } = command;
  sql.exec(`CREATE TABLE IF NOT EXISTS checkpoints (
    seq INTEGER PRIMARY KEY, app TEXT NOT NULL, version TEXT NOT NULL,
    id TEXT NOT NULL UNIQUE, savedAt INTEGER NOT NULL, bytes INTEGER NOT NULL,
    hash TEXT NOT NULL, data BLOB NOT NULL)`);
  sql.exec("CREATE INDEX IF NOT EXISTS progress_app ON checkpoints(app, version, seq)");
  const history = () => sql.exec(`SELECT id, savedAt, bytes FROM checkpoints
    WHERE app=? AND version=? ORDER BY seq DESC LIMIT 3`, app, version).toArray();
  const get = key => sql.exec("SELECT * FROM checkpoints WHERE app=? AND version=? AND id=?",
    app, version, key).toArray()[0];
  if (op === "read") {
    const row = get(id);
    if (!row) return fail(404, "Backup unavailable.");
    return reply({ id, payload: traverse(command, row) });
  }
  const items = history();
  const head = items[0]?.id ?? null;
  const current = { head, history: items };
  if (op === "list") return reply(current);
  // Tolerate a lost acknowledgement only for that same write, never a
  // different payload from a stale device. Verify the actual stored bytes.
  if (op === "write" && head && (base === head || base === (items[1]?.id ?? null)) &&
      bytes.length === items[0].bytes && getHash(sql, head) === digest(bytes) &&
      traverse(command, get(head)) === command.payload) return reply(current);
  if (base !== head) return reply(current, 409);
  if (op === "clear") {
    sql.exec("DELETE FROM checkpoints WHERE app=? AND version=?", app, version);
    return reply({ head: null, history: [] });
  }
  const savedAt = Date.now();
  const next = checkpoint(command, bytes, savedAt);
  sql.exec("INSERT INTO checkpoints(app,version,id,savedAt,bytes,hash,data) VALUES(?,?,?,?,?,?,?)",
    app, version, next.id, savedAt, bytes.length, next.hash, next.data);
  if (items.length === 3) sql.exec("DELETE FROM checkpoints WHERE id=?", items[2].id);
  return reply({ head: next.id, history: history() });
}

// Check the digest before fetching a potentially large graph for a retry.
function getHash(sql, id) {
  return sql.exec("SELECT hash FROM checkpoints WHERE id=?", id).toArray()[0].hash;
}

export async function serveProgress(state, store, request, admit) {
  const owner = request.headers.get("x-progress-owner");
  if (!owner || state.id.toString() !== tenant(store, owner).toString()) return fail(404, "Unknown account.");
  const command = await request.json().catch(() => null);
  if (!command || typeof command !== "object") return fail(400, "Invalid request.");
  if (command.owner !== owner) return fail(403, "Your account changed. Reload the player.");
  const { app, version, op, id, base, payload } = command;
  if (!versions.has(app) || versions.get(app) !== version) return fail(400, "Unknown app or version.");
  if (!["list", "read", "write", "clear"].includes(op) || (op === "read" && !validId(id)) ||
      ((op === "write" || op === "clear") && base !== null && !validId(base)))
    return fail(400, "Invalid backup operation or revision.");
  if ((op === "write" || op === "clear") && !admit()) return fail(429, "Try again in a minute.");
  let bytes;
  if (op === "write") {
    if (typeof payload !== "string") return fail(400, "Missing checkpoint.");
    bytes = utf8.encode(payload);
    if (bytes.length > maxBytes) return fail(413, "Backups must fit in 512 KB.");
    if (!validPayload(app, payload)) return fail(400, "Invalid checkpoint.");
  }
  try {
    return state.storage.transactionSync(() => progress(state.storage.sql, command, bytes));
  } catch {
    return fail(500, "Cannot verify or store this backup. Keep your local copy.");
  }
}
