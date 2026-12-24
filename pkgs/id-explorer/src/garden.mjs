// Bloom Commons. A 4 x 4 world of 1,024 x 1,024 tile regions. Each region
// spreads its 1,024 plots across 16 SQLite owners in the Launchpad namespace.
// A map reads only its own region. Region zero keeps the original names.
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { BoundedBodyError, readBoundedJson } from "./bounded-body.mjs";

const PLOTS = 1024, SIZE = 1024, SHARDS = 16, ZONES = 16;
const EMPTY = "0".repeat(SIZE);
const today = () => new Date().toISOString().slice(0, 10);
const endpoint = "/try/garden/api";
const validIndex = (value, size) => Number.isInteger(value) && value >= 0 && value < size;
const headers = { "cache-control": "no-store", "x-content-type-options": "nosniff" };
const json = (data, status = 200, extra) => Response.json(data, { status, headers: { ...headers, ...extra } });
const error = (message, status = 400, extra) => json({ error: message }, status, extra);
const zonePrefix = zone => zone ? "z" + zone + "-" : "";
const inZone = (data, zone) => zone ? { ...data, zone } : data;
const plotTag = (plot, day, revision, zone) => `W/"plot-v1-${zonePrefix(zone)}${plot}-${day}-${revision}"`;
const unchanged = etag => new Response(null, { status: 304, headers: { ...headers, etag } });
function knownRevision(value, plot, day, zone) {
  const match = value && value.length <= 64 && /-(0|[1-9]\d{0,14})"$/.exec(value);
  if (!match) return -1;
  const expected = plotTag(plot, day, match[1], zone);
  return value === expected || value === expected.slice(2) ? Number(match[1]) : -1;
}

function validBatch(data) {
  if (!data || !validIndex(data.plot, PLOTS) || !Array.isArray(data.moves) ||
      data.moves.length === 0 || data.moves.length > 24 ||
      Object.keys(data).some(key => !["plot", "moves", "day"].includes(key))) return false;
  // Each batch is a sequence of monotonically advancing stages per cell.
  // In particular, water-then-plant must not turn into a bloom on retry.
  const stages = new Map();
  for (const action of data.moves) {
    if (!Array.isArray(action) || action.length !== 2) return false;
    const [i, kind] = action;
    if (!validIndex(i, SIZE) || !Number.isInteger(kind) || kind < 1 || kind > 6) return false;
    const stage = Math.max(kind, 4);
    if (stage < (stages.get(i) || 0)) return false;
    stages.set(i, stage);
    if (kind === 6 && data.day === undefined) return false;
  }
  return data.day === undefined || (typeof data.day === "string" && /^\d{4}-\d\d-\d\d$/.test(data.day));
}

// The release carries a compiled Roc module. Instantiate on first mutation
// per isolate and retain only its 108-byte transition table. A broken
// release must fail before changing the plot, never substitute local rules.
const tables = new WeakMap();
function compiledTable(module) {
  if (module === undefined) return null; // catalog-only and unbuilt test hosts
  if (!tables.has(module)) {
    const { exports: ex } = new WebAssembly.Instance(module);
    const app = new WebWasmApp(ex, ex.web_init(0n));
    const frame = app.records();
    if (app.abiVersion() !== 1 || frame?.format !== 1 || !Array.isArray(frame.transitions) ||
      frame.transitions.length !== 108 || !frame.transitions.every(n => validIndex(n, 18))) {
      throw new Error("Invalid Bloom Commons rules module");
    }
    tables.set(module, Uint8Array.from(frame.transitions));
  }
  return tables.get(module);
}

// Independent reference for tests that import the Worker without a build.
function referenceTile(cell, picked, tool) {
  if (tool <= 4 && cell === 0) cell = tool;
  else if (tool === 5 && cell >= 1 && cell <= 4) cell += 4;
  else if (tool === 6 && cell >= 5) picked = 1;
  return cell + 9 * picked;
}

// Cells 1–4 are seeds, 5–8 their mature flowers. A separate harvest mask
// rolls over lazily at midnight UTC. The cumulative nectar total survives.
export function tendPlot(row, moves, module) {
  const table = compiledTable(module);
  // A crowded flower can receive thousands of identical actions. Copy
  // each plane only when the first actual change to that plane occurs.
  let cells = row.cells, harvested = row.harvested;
  let { planted, bloomed, nectar } = row;
  for (const [i, kind] of moves) {
    const cell = Number(cells[i]), picked = Number(harvested[i]);
    const tile = cell + 9 * picked;
    const next = table ? table[tile * 6 + kind - 1] : referenceTile(cell, picked, kind);
    if (next === tile) continue;
    const flower = next % 9, collected = Math.floor(next / 9);
    if (flower !== cell) {
      if (typeof cells === "string") cells = cells.split("");
      cells[i] = String(flower);
    }
    if (collected !== picked) {
      if (typeof harvested === "string") harvested = harvested.split("");
      harvested[i] = String(collected);
    }
    planted += Number(flower > 0) - Number(cell > 0);
    bloomed += Number(flower >= 5) - Number(cell >= 5);
    nectar += collected - picked;
  }
  const revision = planted + bloomed + nectar;
  return { plot: row.plot, day: row.day, revision,
    cells: typeof cells === "string" ? cells : cells.join(""),
    harvested: typeof harvested === "string" ? harvested : harvested.join(""),
    planted, bloomed, nectar, changed: revision - row.revision, collected: nectar - row.nectar };
}

// Each warm owner admits up to 90 batches per actor per minute. Moving to
// a different region has a separate budget, with no global coordinator.
// Never persist a visit log, IPs, accounts or transient player keys.
const windows = new WeakMap();
function admit(storage, key) {
  const minute = Math.floor(Date.now() / 60000);
  let window = windows.get(storage);
  if (!window || window.minute !== minute) {
    window = { minute, hits: new Map() };
    windows.set(storage, window);
  }
  const hits = window.hits.get(key) || 0;
  if (hits >= 90 || (!hits && window.hits.size >= 8192)) return false;
  window.hits.set(key, hits + 1);
  return true;
}

function readOrApply(storage, plot, batch, module, known, zone) {
  // There are no awaits between the current row and the upsert. Even if
  // several browsers choose one plot, their edits start from the last committed cells.
  const sql = storage.sql;
  const day = today();
  // A conditional read still costs one SQL query when another gardener
  // has moved. On a match SQLite need not return either 1,024-byte string.
  const prior = knownRevision(known, plot, day, zone);
  const rows = prior < 0 ? sql.exec("SELECT * FROM garden_plots WHERE plot=?", plot) :
    sql.exec(`SELECT plot, planted, bloomed, nectar, day,
        CASE WHEN planted+bloomed+nectar != ? THEN cells END AS cells,
        CASE WHEN planted+bloomed+nectar != ? THEN harvested END AS harvested
      FROM garden_plots WHERE plot=?`, prior, prior, plot);
  const row = rows.toArray()[0] ||
    { plot, cells: EMPTY, planted: 0, bloomed: 0, nectar: 0 };
  if (row.day !== day) {
    row.day = day;
    row.harvested = EMPTY;
  }
  row.revision = row.planted + row.bloomed + row.nectar;
  if (!batch) return row.revision === prior ? null : row;
  if (batch.moves.some(([, kind]) => kind === 6) && batch.day !== day) return null;
  const next = tendPlot(row, batch.moves, module);
  if (next.changed) {
    sql.exec(`INSERT OR REPLACE INTO garden_plots(plot,cells,planted,bloomed,nectar,day,harvested)
      VALUES(?,?,?,?,?,?,?)`, plot, next.cells, next.planted, next.bloomed, next.nectar, day, next.harvested);
  }
  return next;
}

// This function receives only Worker-constructed requests from gardenResponse.
// Public headers, unvalidated commands and arbitrary query strings never pass through.
export async function gardenShard(request, storage, accounts, module) {
  const q = new URL(request.url).searchParams;
  if (q.has("actor")) {
    const actor = await accounts.actor(request);
    return json({ player: actor && !actor.guest ? actor.id : null });
  }
  storage.sql.exec(`CREATE TABLE IF NOT EXISTS garden_plots(
    plot INTEGER PRIMARY KEY, cells TEXT, planted INTEGER, bloomed INTEGER,
    nectar INTEGER, day TEXT, harvested TEXT)`);
  if (q.has("summary")) {
    return json(storage.sql.exec("SELECT plot,planted,bloomed,nectar FROM garden_plots").toArray());
  }
  const zone = Number(q.get("zone"));
  if (request.method === "GET") {
    const plot = Number(q.get("plot"));
    const known = request.headers.get("x-garden-known");
    const row = readOrApply(storage, plot, null, null, known, zone);
    return row ? json(inZone(row, zone), 200, { etag: plotTag(plot, row.day, row.revision, zone) })
      : unchanged(known);
  }
  const batch = await request.json();
  if (!admit(storage, request.headers.get("x-garden-rate"))) {
    return error("Let the garden rest for a moment.", 429,
      { "retry-after": String(60 - Math.floor(Date.now() / 1000) % 60) });
  }
  const result = storage.transactionSync(() => readOrApply(storage, batch.plot, batch, module));
  return result ? json(inZone({ ...result, guest: request.headers.get("x-garden-guest") === "1" }, zone))
    : error("A new UTC day started. Refresh before collecting nectar.", 409);
}

const shard = (n, zone) => "garden-v1-" + zonePrefix(zone) + (n % SHARDS);

async function mapSummary(send, day, zone) {
  const plots = Array.from({ length: PLOTS }, () => [0, 0, 0]);
  const rows = await Promise.all(Array.from({ length: SHARDS }, async (_, n) =>
    (await send(shard(n, zone), "?summary=1")).json()));
  let planted = 0, bloomed = 0, nectar = 0;
  for (const group of rows) {
    for (const row of group) {
      plots[row.plot] = [row.planted, row.bloomed, row.nectar];
      planted += row.planted;
      bloomed += row.bloomed;
      nectar += row.nectar;
    }
  }
  // Concurrent fan-outs can see different plots advance yet report the
  // same totals. Hash the ordered rows once on a map cache miss.
  const body = JSON.stringify(inZone({ plots, planted, bloomed, nectar }, zone));
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(body));
  const hash = Array.from(new Uint8Array(digest), x => x.toString(16).padStart(2, "0")).join("");
  return new Response(body, { headers: { ...headers, "content-type": "application/json",
    etag: `W/"map-v1-${zonePrefix(zone)}${day}-${hash}"` } });
}

// Canonical public cache keys deliberately exclude profiles and cookies.
// Caching failures (including unavailable Cache API) only affect throughput.
async function readGarden(request, url, send, cache, zone) {
  const q = url.searchParams, map = !q.has("plot");
  const raw = q.get("plot");
  if (!map && (!/^(0|[1-9]\d{0,3})$/.test(raw) ||
      !validIndex(Number(raw), PLOTS))) return error("Choose a plot from 0 to 1023.");
  let suffix = map ? "" : "?plot=" + raw;
  if (zone) suffix += (map ? "?" : "&") + "zone=" + zone;
  const day = today();
  const canonical = new Request(url.origin + endpoint + suffix + (suffix ? "&" : "?") + "day=" + day);
  const condition = request.headers.get("if-none-match");
  const matches = tag => tag && condition && (condition === "*" ||
    condition.split(",").some(value => value.trim().replace(/^W\//, "") === tag.replace(/^W\//, "")));
  let result;
  if (cache) {
    try { result = await cache.match(canonical); } catch {}
  }
  // A shard 304 fills the same two-second edge slot with just a marker.
  // A matching crowd shares one revision check. An unconditional or
  // mismatching reader must materialize the entire representation.
  if (result?.headers.has("x-garden-marker")) {
    const tag = result.headers.get("etag");
    if (matches(tag)) return unchanged(tag);
    result = null;
  }
  if (!result) {
    // Only a single canonical validator may become an internal hint.
    // Never forward arbitrary request headers or make tags cache keys.
    const revision = map ? -1 : knownRevision(condition, raw, day, zone);
    const hint = revision >= 0
      ? { headers: { "x-garden-known": plotTag(raw, day, revision, zone) } } : undefined;
    result = map ? await mapSummary(send, day, zone) : await send(shard(Number(raw), zone), suffix, hint);
    if (cache && (result.ok || result.status === 304)) {
      try {
        const copy = result.status === 304
          ? new Response(null, { headers: { etag: result.headers.get("etag"), "x-garden-marker": "1" } })
          : new Response(result.clone().body, result);
        copy.headers.set("cache-control", "public, max-age=" + (map ? 30 : 2));
        await cache.put(canonical, copy);
      } catch {}
    }
  }
  const etag = result.headers.get("etag");
  if (result.status === 304 || (result.ok && matches(etag))) {
    result.body?.cancel().catch(() => {});
    return unchanged(etag);
  }
  const out = new Response(result.body, result);
  out.headers.set("cache-control", "no-store");
  return out;
}

async function writeGarden(request, url, send, zone) {
  if (request.headers.get("origin") !== url.origin ||
      request.headers.get("content-type")?.split(";")[0] !== "application/json") {
    return error("Use a same-origin JSON request.", 403);
  }
  let batch;
  try {
    batch = await readBoundedJson(request, 1024);
  } catch (err) {
    if (err instanceof BoundedBodyError && err.status === 413) return error("Use a smaller batch.", 413);
    return error("Invalid JSON.");
  }
  if (!validBatch(batch)) return error("Send 1 to 24 planting, watering or nectar actions in order.");
  // Guests do not need a trip to the catalog object. For account holders,
  // use their current Launchpad identity even when they switch devices.
  const sessionCookie = request.headers.get("cookie")?.match(/(?:^|;\s*)(__Host-launchpad=[a-f0-9]{64})(?:;|$)/)?.[1];
  let player = null;
  if (sessionCookie) {
    const actor = await send("catalog", "?actor=1", { headers: { cookie: sessionCookie } });
    player = (await actor.json()).player;
  }
  const source = player || "guest/" + (request.headers.get("cf-connecting-ip") || "local");
  const input = zonePrefix(zone) + Math.floor(Date.now() / 60000) + "/" + source;
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(input)));
  return send(shard(batch.plot, zone), zone ? "?zone=" + zone : "", {
    method: "POST", body: JSON.stringify(batch),
    headers: { "content-type": "application/json", "x-garden-guest": player ? "0" : "1",
      "x-garden-rate": Array.from(digest.subarray(0, 16), x => x.toString(16).padStart(2, "0")).join("") },
  });
}

export async function gardenResponse(request, store, cache = globalThis.caches?.default) {
  const url = new URL(request.url);
  const send = async (name, suffix, init) => {
    const response = await store.get(store.idFromName(name))
      .fetch(new Request(url.origin + endpoint + suffix, init));
    if (response.status >= 500) throw new Error("Garden shard unavailable");
    return response;
  };
  try {
    const read = request.method === "GET";
    if (!read && request.method !== "POST") {
      return error("Use GET to view or POST to tend the garden.", 405, { allow: "GET, POST" });
    }
    const q = url.searchParams, raw = q.get("zone"), zone = Number(raw);
    // The original region has no query field. Reject aliases, duplicate
    // keys, and unknown parameters before touching the cache or an owner.
    if (raw !== null && (!zone || !validIndex(zone, ZONES) || String(zone) !== raw)) {
      return error("Choose a region from 1 to 15 or omit zone for the starting region.");
    }
    if (q.size !== Number(q.has("zone")) + Number(read && q.has("plot"))) {
      return error("Unexpected or repeated garden parameter.");
    }
    if (read) return await readGarden(request, url, send, cache, zone);
    return await writeGarden(request, url, send, zone);
  } catch {
    return error("The garden is busy. Retry in a moment.", 503, { "retry-after": "5" });
  }
}
