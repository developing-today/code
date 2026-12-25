// Each run has one Durable Object and one copy of the released Roc guest.
// Only the server clock advances it. Neither snapshots nor seat IDs are inputs.
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { LiveSession, validInput } from "../live/session.mjs";

export const path = "/try/live/ws";
const reject = (status, message) => new Response(message, {
  status, headers: { "cache-control": "no-store" },
});
const roomKey = url => {
  const key = url.searchParams.get("room");
  return url.pathname === path && url.searchParams.size === 1 &&
    /^[0-9a-f]{32}$/.test(key) ? key : null;
};
const upgraded = request => request.headers.get("upgrade")?.toLowerCase() === "websocket";
const encoder = new TextEncoder();

export function routeLive(request, store, appId = "driftline") {
  if (!/^[a-z][a-z0-9-]{0,79}$/.test(appId)) return reject(400, "Invalid app");
  if (request.method !== "GET") return reject(405, "Use GET");
  if (!upgraded(request)) return reject(426, "Use WebSocket");
  const url = new URL(request.url);
  if (request.headers.get("origin") !== url.origin) return reject(403, "Open the game on this origin");
  const key = roomKey(url);
  if (!key) return reject(400, "Invalid room");
  // The invitation is a bearer capability. Never send the user's headers,
  // account credentials, or extra query parameters to a game shard.
  const id = store.idFromName("live:" + appId + ":v1:" + key);
  return store.get(id).fetch("https://live.internal" + path + "?room=" + key, {
    headers: { Upgrade: "websocket" },
  });
}

export class LiveRoom {
  constructor(key, app, onEmpty = () => {}) {
    this.key = key;
    this.host = new LiveSession(app, { waitFor: 2 });
    this.onEmpty = onEmpty;
    this.members = new Map();
    this.opened = Date.now();
    this.lastFrame = 0;
    this.dirty = false;
    this.timer = null;
  }

  add(ws) {
    if (this.members.size >= 2 || this.members.has(ws)) return false;
    const now = Date.now();
    const seat = this.members.values().next().value?.seat === 1 ? 2 : 1;
    const message = event => {
      try { this.receive(ws, event.data); }
      catch { this.end(4010, "Simulation unavailable"); }
    };
    const closed = () => this.drop(ws);
    this.members.set(ws, { seat, message, closed, credit: 16, last: now, seen: now });
    ws.addEventListener("message", message);
    ws.addEventListener("close", closed);
    ws.addEventListener("error", closed);
    try {
      this.host.join(seat, now);
      this.send(ws, JSON.stringify({ v: 1, t: "seat", seat }));
      if (this.members.has(ws)) this.publish(now);
      if (this.members.size && this.timer === null) {
        this.timer = setInterval(() => {
          try { this.pulse(Date.now()); }
          catch { this.end(4010, "Simulation unavailable"); }
        }, 40);
      }
    } catch { this.end(4010, "Simulation unavailable"); }
    return this.members.has(ws);
  }

  receive(ws, text) {
    const member = this.members.get(ws);
    if (!member) return;
    const now = Date.now();
    member.credit = Math.min(16, member.credit + Math.max(0, now - member.last) * 0.032);
    member.last = now;
    if (member.credit < 1) return this.drop(ws, 4007, "Too many updates");
    member.credit--;
    if (typeof text !== "string" || text.length > 128) return this.drop(ws, 4000, "Invalid input");
    let packet;
    try { packet = JSON.parse(text); }
    catch { return this.drop(ws, 4000, "Invalid input"); }
    if (!validInput(packet)) return this.drop(ws, 4000, "Invalid input");
    // A replay costs one token and cannot extend the lease.
    if (this.host.input(member.seat, packet, now)) member.seen = now;
  }

  pulse(now) {
    if (now - this.opened >= 30 * 60_000) return this.end(4002, "Room expired");
    for (const [ws, member] of this.members) {
      if (now - member.seen >= 15_000) this.drop(ws, 4001, "Idle");
    }
    if (!this.members.size) return;
    // LiveSession bounds catch-up. Send the latest state at most every
    // other tick and heartbeat once per second while waiting for a pilot.
    if (this.host.advance(now)) this.dirty = true;
    const elapsed = now - this.lastFrame;
    if ((this.dirty && elapsed >= 80) || elapsed >= 1000) this.publish(now);
  }

  publish(now) {
    const frame = JSON.stringify(this.host.frame());
    if (encoder.encode(frame).length > 16_384) return this.end(4010, "Frame too large");
    this.lastFrame = now;
    this.dirty = false;
    for (const ws of this.members.keys()) this.send(ws, frame);
  }

  send(ws, text) {
    if (ws.bufferedAmount > 65_536) return this.drop(ws, 4009, "Slow receiver");
    try { ws.send(text); }
    catch { this.drop(ws, 4011, "Connection unavailable"); }
  }

  drop(ws, code = 1000, reason = "") {
    const member = this.members.get(ws);
    if (!member) return;
    this.members.delete(ws);
    ws.removeEventListener("message", member.message);
    ws.removeEventListener("close", member.closed);
    ws.removeEventListener("error", member.closed);
    this.host.leave(member.seat);
    this.dirty = true;
    try { ws.close(code, reason); } catch { /* peer already closed */ }
    if (!this.members.size) {
      clearInterval(this.timer);
      this.timer = null;
      this.onEmpty();
    }
  }

  end(code, reason) {
    for (const ws of this.members.keys()) this.drop(ws, code, reason);
  }
}

export function serveLive(owner, request, module, state = null, store = null, appId = "driftline") {
  const url = new URL(request.url);
  const key = roomKey(url);
  if (request.method !== "GET" || !upgraded(request) || !key) {
    return reject(400, "Invalid room upgrade");
  }
  if (state && store) {
    if (url.origin !== "https://live.internal") return reject(404, "Unknown origin");
    if (state.id?.toString() !== store.idFromName("live:" + appId + ":v1:" + key).toString()) {
      return reject(404, "Wrong room shard");
    }
  }
  if (owner.liveRoom?.key && owner.liveRoom.key !== key) return reject(409, "Wrong room");
  if (owner.liveRoom?.members.size >= 2) return reject(409, "Room full");
  if (!owner.liveRoom) {
    if (!module) return reject(503, "Live guest unavailable");
    try {
      const { exports: ex } = new WebAssembly.Instance(module);
      const app = new WebWasmApp(ex, ex.web_init(0n));
      if (app.abiVersion() !== 1) return reject(503, "Incompatible live guest");
      owner.liveRoom = new LiveRoom(key, app, () => { owner.liveRoom = null; });
    } catch { return reject(503, "Live guest unavailable"); }
  }
  const [client, server] = Object.values(new WebSocketPair());
  server.accept();
  if (!owner.liveRoom.add(server)) return reject(503, "Cannot join room");
  return new Response(null, { status: 101, webSocket: client });
}
