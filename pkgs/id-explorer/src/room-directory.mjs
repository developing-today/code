// One short-lived public seat per signed-in host. A listing is an invitation,
// never evidence of the host's identity or a verified game result.
import { publicSeat } from "../player/club/peers.mjs";

export const roomPath = "/try/player/rooms/v1";
const gameId = /^[a-z0-9][a-z0-9-]{0,79}$/;
const versionId = /^[a-zA-Z0-9._+-]{1,96}$/;
const ttl = 60000;
const json = (data, status = 200) => Response.json(data, {
  status, headers: { "cache-control": "no-store", "x-content-type-options": "nosniff" },
});
const fail = status => json({ error: "Room directory unavailable" }, status);
function valid(code, game) {
  return publicSeat(code, game);
}

async function bounded(message, limit) {
  const reader = message.body?.getReader();
  if (!reader) throw Error();
  const bytes = new Uint8Array(limit);
  let n = 0;
  for (;;) {
    const { value, done } = await reader.read();
    if (done) return JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes.subarray(0, n)));
    if (value.length > limit - n) { await reader.cancel(); throw Error(); }
    bytes.set(value, n);
    n += value.length;
  }
}

// Only the operator can define upstreams. No client URL, cookies, headers,
// query extras or further federation hops are ever forwarded.
function sources(config, origin) {
  const peers = new Set();
  for (const host of (config || "").split(",").slice(0, 8)) {
    try {
      const u = new URL(host);
      if (u.protocol === "https:" && u.origin === host && host !== origin) peers.add(host);
    } catch { /* ignore invalid configuration */ }
  }
  return [...peers];
}

export async function roomResponse(request, seats, actor, admit, config, read = fetch) {
  const { origin, searchParams: args } = new URL(request.url);
  const game = args.get("game"), version = args.get("version"), source = args.get("source");
  if (!game || !gameId.test(game) || !version || !versionId.test(version) ||
      args.size !== (source ? 3 : 2)) return fail(400);
  const peers = sources(config, origin);
  if (request.method === "GET" && source) {
    if (!peers.includes(source)) return fail(403);
    if (!admit("remote", 120)) return fail(429);
    try {
      const started = Date.now();
      const response = await read(source + roomPath + "?" + new URLSearchParams({ game, version }), {
        redirect: "manual", credentials: "omit", signal: AbortSignal.timeout(4500),
      });
      if (!response.ok || response.redirected) return fail(502);
      const data = await bounded(response, 32768);
      if (data.source !== source || data.game !== game || data.version !== version || !Array.isArray(data.rooms) ||
          data.rooms.length > 50) return fail(502);
      const elapsed = Math.max(0, Date.now() - started);
      const rooms = [];
      const seen = new Set();
      for (const item of data.rooms) {
        if (!valid(item?.code, game) || !Number.isSafeInteger(item.ttlMs) ||
            item.ttlMs <= elapsed || item.ttlMs > ttl || seen.has(item.code)) continue;
        seen.add(item.code);
        rooms.push({ code: item.code, ttlMs: item.ttlMs - elapsed });
      }
      return json({ game, version, rooms, source, peers });
    } catch { return fail(502); }
  }
  for (const [owner, seat] of seats) if (seat.expires <= Date.now()) seats.delete(owner);
  if (request.method === "GET") {
    const rooms = [];
    for (const seat of seats.values()) {
      if (seat.game === game && seat.version === version) rooms.push({ code: seat.code, ttlMs: seat.expires - Date.now() });
      if (rooms.length === 50) break;
    }
    return json({ game, version, rooms, source: origin, peers });
  }
  if (request.method !== "POST" || source) return fail(405);
  if (!actor || actor.guest || !/^u-[0-9a-f]{64}$/.test(actor.id)) return fail(401);
  if (request.headers.get("origin") !== origin ||
      request.headers.get("content-type") !== "application/json") return fail(403);
  let data;
  try { data = await bounded(request, 512); } catch { return fail(400); }
  if (!valid(data?.code, game)) return fail(400);
  const current = seats.get(actor.id);
  // A host can always take down their own exact listing, even after a
  // renewal exhausts their posting quota. Stale withdrawals are harmless.
  if (data.action === "withdraw" && current?.code === data.code &&
      current.game === game && current.version === version) {
    seats.delete(actor.id);
    return json({ removed: true });
  }
  if (!admit(actor.id, 12)) return fail(429);
  if (data.action === "withdraw") return json({ removed: false });
  if (data.action !== "publish" || data.public !== true) return fail(400);
  if (current && current.code !== data.code) return fail(409);
  if (!current && seats.size >= 500) return fail(503);
  for (const [owner, seat] of seats) if (seat.code === data.code && owner !== actor.id) return fail(409);
  const expires = Date.now() + ttl;
  seats.set(actor.id, { game, version, code: data.code, expires });
  return json({ expires });
}
