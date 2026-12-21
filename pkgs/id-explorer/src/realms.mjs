// One SQLite-backed object per realm. Only the public catalog resolves
// Launchpad sessions. A client never supplies its seat, clock or snapshot.
import { actVale, createVale, projectVale, validateVale } from "../realms/vale-rules.mjs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { BoundedBodyError, readBoundedJson } from "./bounded-body.mjs";

// Reserve a disjoint version range so a stale LR1 command for seat 1
// (version 129 or 257) cannot become a command for another seat in LR2.
const versionBase = 2 ** 46;
const capacity = 512;
const period = 300_000;
// At most 16,384 hall-days per request. A small realm can recover
// four real days per pass. At capacity each pass covers 2h 40m.
const batch = n => Math.min(1152, Math.floor(16384 / Math.max(1, n)));
const internal = "/internal/loomdeep/";
const reply = (body, status = 200) =>
  Response.json(body, { status, headers: { "Cache-Control": "private, no-store" } });
const error = (message, status) => reply({ error: message }, status);
const realmId = (store, n) => store.idFromName("loomdeep-v1-" + n);

export async function routeRealm(request, store, actor) {
  const url = new URL(request.url);
  const n = url.searchParams.get("world") ?? "1";
  if (!/^([1-9]|[1-5]\d|6[0-4])$/.test(n)) return error("Choose a realm from 1 to 64.", 400);
  const id = actor && !actor.guest ? actor.id : "";
  const vale = url.searchParams.has("vale");
  if (vale && (url.searchParams.get("vale") !== "1" || url.searchParams.getAll("vale").length !== 1))
    return error("Unknown vale.", 400);
  if (vale && !id) return error("Sign in and claim a hall to enter the shared vale.", 401);
  let order = null;
  if (request.method === "POST") {
    if (!id) return error("Sign in to claim or command a hall.", 401);
    if (request.headers.get("origin") !== url.origin ||
        request.headers.get("content-type")?.split(";")[0] !== "application/json")
      return error("Same-origin JSON required.", 403);
    try {
      order = await readBoundedJson(request, 256);
    } catch (err) {
      if (err instanceof BoundedBodyError && err.status === 413) return error("Expected a short order.", 413);
      return error("Invalid order or version.", 400);
    }
    const pattern = vale ? /^[a-z0-9 -]{1,80}$/ :
      /^(join|pledge|guild [0-8]|crest ([0-9]|[1-5]\d|6[0-3])|signal [0-4]|[FMBGSPCJH?NOVD]{12}|go (0|[1-9]\d{0,3}) (0|[1-9]\d{0,3})|(aid|link) (0|[1-9]\d{0,2}))$/;
    if (!order || typeof order.command !== "string" || !pattern.test(order.command) ||
        !Number.isSafeInteger(order.version) || order.version < 0 || Object.keys(order).length !== 2)
      return error("Invalid order or version.", 400);
  } else if (request.method !== "GET") return error("GET or POST required.", 405);

  const validator = order ? null : request.headers.get("if-none-match")?.slice(0, 128);
  const progress = !order && url.searchParams.get("progress") === "1";
  return store.get(realmId(store, n)).fetch("https://realm.internal" + internal + n, {
    method: "POST", body: JSON.stringify({ id, order, validator, progress, vale }),
  });
}

function open(module, world, checkpoint) {
  const { exports: ex } = new WebAssembly.Instance(module);
  const app = new WebWasmApp(ex, ex.web_init(BigInt(world)));
  if (checkpoint) {
    app.restore(checkpoint);
    if (app.snapshot() !== checkpoint) throw new Error("Incompatible realm checkpoint");
  }
  return app;
}

function readFrame(app, world, size) {
  const frame = app.records();
  if (frame?.world !== world || frame.sites.length !== size) throw new Error("Roster mismatch");
  return frame;
}

const validInt = n => Number.isSafeInteger(n) && n >= 0;

// Low bits bind a request to one seat in one world. The next town
// revision invalidates every old order, including competing purchases.
function valeVersion(game, seat) {
  const n = 2 ** 52 + game.rev * 64 * capacity + (game.world - 1) * capacity + seat - 1;
  if (!validInt(game.rev) || !validInt(n)) throw new Error("Invalid vale revision");
  return n;
}

function valeReply(game, seat, message) {
  const version = valeVersion(game, seat);
  return Response.json({ view: projectVale(game, seat), version, message }, {
    headers: { ETag: `W/"vale1-${version}"`, "Cache-Control": "private, no-store" },
  });
}

// Seat zero stores the common town. Keep inventory and rate limits in
// individual rows. Loading is lazy so normal LR2 reads pay no Vale cost.
function loadVale(sql, world, members) {
  sql.exec("CREATE TABLE IF NOT EXISTS realm_vale (seat INTEGER PRIMARY KEY, data TEXT NOT NULL)");
  const rows = sql.exec("SELECT seat, data FROM realm_vale").toArray();
  if (!rows.length) return { game: createVale(world), saved: {}, limits: {} };
  const saved = {}, limits = {}, players = {};
  let root;
  for (const { seat, data } of rows) {
    if (!validInt(seat) || seat > members) throw new Error("Invalid vale roster");
    if (seat === 0) {
      root = JSON.parse(data);
    } else {
      const { player, minute, count } = JSON.parse(data);
      if (!validInt(minute) || !validInt(count) || count > 120) throw new Error("Invalid vale limit");
      saved[seat] = data;
      limits[seat] = { minute, count };
      players[seat] = player;
    }
  }
  if (!root?.town || root.count !== rows.length - 1) throw new Error("Incomplete vale save");
  const game = { ...root.town, players };
  if (!validateVale(game, world, capacity)) throw new Error("Invalid vale save");
  return { game, saved, limits };
}

function saveVale(sql, previous, game, seat, minute, count, members) {
  const { players, ...town } = game;
  const ids = Object.keys(players);
  if (game.world !== previous.game.world || game.rev !== previous.game.rev + 1 ||
      !players[seat] || ids.length < Object.keys(previous.saved).length)
    throw new Error("Invalid vale transition");
  const limits = { ...previous.limits, [seat]: { minute, count } };
  const saved = { ...previous.saved };
  const changes = { 0: JSON.stringify({ town, count: ids.length }) };
  for (const id of ids) {
    if (String(+id) !== id || !Number.isInteger(+id) || +id < 1 || +id > members)
      throw new Error("Unclaimed vale seat");
    if (+id !== seat && players[id] === previous.game.players[id]) continue;
    const data = JSON.stringify({ player: players[id], ...(limits[id] ?? { minute: 0, count: 0 }) });
    if (saved[id] !== data) saved[id] = changes[id] = data;
  }
  // One synchronous statement commits the town, seller and buyer or
  // none of them. Do not publish the new memory image until it succeeds.
  const delta = JSON.stringify(changes);
  if (new TextEncoder().encode(delta).length > 1_048_576) throw new Error("Vale update too large");
  sql.exec("INSERT OR REPLACE INTO realm_vale(seat, data) SELECT CAST(key AS INTEGER), value FROM json_each(?)", delta);
  return { game, saved, limits };
}

export class Realm {
  constructor(sql, module, world) {
    this.sql = sql;
    this.module = module;
    this.world = world;
    sql.exec("CREATE TABLE IF NOT EXISTS realm (slot INTEGER PRIMARY KEY CHECK(slot=1), data TEXT NOT NULL)");
  }

  load() {
    const row = this.sql.exec("SELECT data FROM realm WHERE slot=1").toArray()[0];
    if (!row) return { members: [], nextAt: 0, checkpoint: null };
    const data = JSON.parse(row.data);
    const { members, nextAt, checkpoint } = data;
    // LR1 allocated 128 slots per original world and 256 per frontier.
    // Convert in memory until an actual change commits both halves.
    const legacy = typeof checkpoint === "string" && checkpoint.startsWith("LR1|");
    const stride = legacy ? (this.world <= 16 ? 128 : 256) : capacity;
    const offset = legacy ? 0 : versionBase;
    if (!validInt(nextAt) || !nextAt || !Array.isArray(members) || !members.length ||
        members.length > stride || new Set(members.map(m => m.id)).size !== members.length ||
        members.some((m, i) => !/^u-[0-9a-f]{64}$/.test(m.id) || !validInt(m.version) ||
          m.version <= offset || (m.version - offset - 1) % stride !== i ||
          m.version >= (legacy ? versionBase : Number.MAX_SAFE_INTEGER - capacity)) ||
        typeof checkpoint !== "string" || !checkpoint.startsWith((legacy ? "LR1|" : "LR2|") + this.world + "|"))
      throw new Error("Invalid realm envelope");
    if (legacy) members.forEach((m,i) => {
      m.version = versionBase + i + 1 + Math.floor((m.version - 1) / stride) * capacity;
    });
    return data;
  }

  // Reuse hall ownership without executing a single Roc day or writing
  // the hall checkpoint. A GET neither creates a character nor spends a turn.
  playVale(id, order, now, validator) {
    const { members } = this.current ??= this.load();
    const seats = this.seats ??= new Map(members.map((m, i) => [m.id, i + 1]));
    const me = seats.get(id);
    if (!me) return error("Claim a hall here before entering the shared vale.", 403);
    const previous = this.vale ??= loadVale(this.sql, this.world, members.length);
    const version = valeVersion(previous.game, me);
    if (!order) {
      const etag = `W/"vale1-${version}"`;
      if (validator === etag)
        return new Response(null, { status: 304, headers: { ETag: etag, "Cache-Control": "private, no-store" } });
      return valeReply(previous.game, me);
    }
    if (order.version !== version) return error("The town changed. Refresh before trying again.", 409);
    const minute = Math.floor(now / 60_000);
    const limit = previous.limits[me];
    const count = limit?.minute === minute ? limit.count : 0;
    if (count >= 120) return error("Rest a moment before your next action.", 429);
    let result;
    try {
      result = actVale(previous.game, me, order.command);
    } catch (cause) {
      if (cause?.name !== "Error") throw cause;
      return error(cause.message, 422);
    }
    const response = valeReply(result.state, me, result.message);
    this.vale = saveVale(this.sql, previous, result.state, me, minute, count + 1, members.length);
    return response;
  }

  // Run synchronously after the body arrives. Reads between days reuse the
  // public frame. Do not pin one linear memory per world in a shared isolate.
  play(id, order, now, validator, progress = false) {
    try {
      return this.advance(id, order, now, validator, progress);
    } catch (cause) {
      this.current = null;
      this.frame = null;
      this.seats = null;
      throw cause;
    }
  }

  advance(id, order, now, validator, progress) {
    const state = this.current ??= this.load();
    const { members } = state;
    const due = state.nextAt && now >= state.nextAt ? 1 + Math.floor((now - state.nextAt) / period) : 0;
    const ticks = Math.min(batch(members.length), due);
    const behind = due - ticks;
    const seats = this.seats ??= new Map(members.map((m, i) => [m.id, i + 1]));
    let me = seats.get(id) ?? 0;
    let issue;
    let changed = false;
    let app;
    const simulation = () => app ??= open(this.module, this.world, state.checkpoint);
    if (!this.frame) {
      this.frame = readFrame(simulation(), this.world, members.length);
      // Older saves have no revision. A cold read can safely return a
      // fresh frame without writing a migration to disk.
      state.revision ??= crypto.randomUUID();
    }
    const viewTag = () => `W/"lr2-${this.world}-${state.revision}-${id ? me : "guest"}"`;
    // A client with the prior frame can skip intermediate maps. After a
    // lost reply, concurrent change or account switch, send a full map.
    const continuing = !order && progress && behind > 0 && validator === viewTag();
    for (let i = 0; i < ticks; i++) simulation().update(0, "day");
    state.nextAt += ticks * period;

    if (order) {
      const member = members[me - 1];
      if (behind) issue = error("Catching up. Refresh before sending orders.", 409);
      else if (order.command === "join") {
        if (!me && members.length === capacity) issue = error("Realm full. Choose another realm.", 409);
        else if (!me) {
          // Versions identify a seat too, so another tab switching the
          // signed-in account cannot redirect an outstanding order.
          me = members.push({ id, version: versionBase + members.length + 1 });
          seats.set(id, me);
          simulation().update(me, "join");
          if (!state.nextAt) state.nextAt = now + period;
          changed = true;
        }
      } else if (!me) issue = error("Claim a hall first.", 403);
      else if (member.version !== order.version) issue = error("Another tab issued an order. Refresh and try again.", 409);
      else {
        const minute = Math.floor(now / 60_000);
        const count = member.minute === minute ? member.count : 0;
        if (count >= 30) issue = error("Wait a minute before your next order.", 429);
        else {
          const before = ticks ? app.snapshot() : state.checkpoint;
          simulation().update(me, order.command);
          changed = app.snapshot() !== before;
          if (changed) {
            member.minute = minute;
            member.count = count + 1;
            member.version += capacity;
          } else issue = error("No change. Check supplies, distance, guild cooldown and daily limits.", 422);
        }
      }
    }

    if (ticks || changed) {
      const frame = readFrame(app, this.world, members.length);
      if (frame.day !== this.frame.day + ticks) throw new Error("Realm clock mismatch");
      // Keep a bounded chronicle of shared accomplishments. Report
      // observations as of this checkpoint, including during catch-up.
      const note = event => {
        state.history ??= [];
        state.history.unshift({ day: frame.day, event });
        state.history.length = Math.min(12, state.history.length);
      };
      if (frame.sites.length !== this.frame.sites.length && [1, 4, 16, 32, 64, 96, 128, 192, 256, 384, 512].includes(me))
        note(me === 1 ? "The first hall started the clock." : "The realm grew to " + me + " halls.");
      for (const guild of frame.guilds) {
        if (guild.level > this.frame.guilds[guild.id - 1].level)
          note("Guild #" + guild.id + " reached level " + guild.level + " and resupplied its halls.");
      }
      const best = f => Math.max(0, ...f.sites.map(s => s.works));
      if (best(frame) > best(this.frame)) {
        const hall = frame.sites.find(s => s.works === best(frame));
        note("Hall #" + hall.id + " raised " + ["", "a cellar", "a mill", "pillars"][hall.works] + ".");
      }
      const era = Math.floor(frame.progress / 1000);
      if (era > Math.floor(this.frame.progress / 1000))
        note("The realm reached " + (era * 1000) + " in shared depth and aid.");
      state.checkpoint = app.snapshot();
      if (!state.checkpoint.startsWith("LR2|" + this.world + "|")) throw new Error("Realm save mismatch");
      state.revision = crypto.randomUUID();
      // A single upsert commits ownership, order versions, clock and game
      // together. Never append a replay log or rewrite on an idle poll.
      this.sql.exec("INSERT OR REPLACE INTO realm VALUES (1, ?)", JSON.stringify(state));
      this.frame = frame;
    }
    if (issue) return issue;
    // Resolve the session and run any due days BEFORE evaluating the tag.
    // Reuse is valid only for the same public frame and viewer projection.
    const etag = viewTag();
    if (continuing) return reply({ behind, nextTag: etag }, 202);
    const headers = { ETag: etag, "Cache-Control": "private, no-store" };
    if (!order && !progress && !behind && validator === etag) return new Response(null, { status: 304, headers });
    return Response.json({
      ...this.frame, me, signedIn: !!id, version: members[me - 1]?.version ?? 0,
      capacity, period, goal: 1000, behind, nextAt: state.nextAt, history: state.history ?? [],
    }, { headers });
  }
}

export async function serveRealm(host, state, store, request, module) {
  const path = new URL(request.url).pathname;
  const world = Number(path.slice(internal.length));
  if (!module || !path.startsWith(internal) || !(world >= 1 && world <= 64) ||
      state.id.toString() !== realmId(store, world).toString())
    return error("Unknown realm.", 404);
  const { id, order, validator, progress, vale } = await request.json();
  try {
    host.realm ??= new Realm(state.storage.sql, module, world);
    if (vale) return host.realm.playVale(id, order, Date.now(), validator);
    return host.realm.play(id, order, Date.now(), validator, progress);
  } catch (cause) {
    console.error("Loomdeep realm unavailable", world, cause.message);
    return error("Realm temporarily unavailable. Your save has been retained.", 503);
  }
}
