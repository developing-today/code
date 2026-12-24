// Two-seat WebSocket relay room inside PublicLaunchpad DOs for peer play across networks.
// Each room is ephemeral, credentials-free, and enforces the 16 KiB frame ceiling of peers.mjs.
export const pairRelayPath = "/try/pair/ws";
export const pairRelayInternal = "/internal/pair-relay";

const roomPattern = /^[a-f0-9]{32}$/;
const maxEnvelopeBytes = 24_576;
const maxLineBytes = 16_384;
const maxBufferedBytes = 65_536;
const idleTimeoutMs = 30 * 60_000;
const encoder = new TextEncoder();

const reject = (status, error) =>
  new Response(error, { status, headers: { "cache-control": "private, no-store" } });
const upgraded = (request) => request.headers.get("upgrade")?.toLowerCase() === "websocket";

function roomKey(url) {
  const room = url.searchParams.get("room");
  return url.searchParams.size === 1 && room && roomPattern.test(room) ? room : null;
}

export function routePairRelay(request, store) {
  const url = new URL(request.url);
  if (request.method !== "GET") return reject(405, "Method Not Allowed");
  if (!upgraded(request)) return reject(426, "Upgrade Required");
  if (request.headers.get("origin") !== url.origin) return reject(403, "Forbidden");
  const room = roomKey(url);
  if (!room) return reject(400, "Invalid room");
  if (!store) return reject(503, "Relay unavailable");
  // Rebuild upgrade without cookies or auth headers.
  return store.get(store.idFromName("pair-relay:v1:" + room)).fetch("https://pair.internal" + pairRelayInternal + "?room=" + room, {
    headers: { Upgrade: "websocket" },
  });
}

export class PairRelayRoom {
  constructor(key, onEmpty = () => {}) {
    this.key = key;
    this.onEmpty = onEmpty;
    this.members = new Map();
    this.opened = Date.now();
    this.timer = setTimeout(() => this.end(4002, "Relay session expired"), idleTimeoutMs);
    if (typeof this.timer.unref === "function") this.timer.unref();
  }

  add(socket) {
    if (this.members.size >= 2) return false;
    const usedSeats = new Set([...this.members.values()].map((m) => m.seat));
    const seat = usedSeats.has(1) ? 2 : 1;
    const message = (event) => this.onMessage(socket, event.data);
    const closed = () => this.drop(socket, 1000, "Peer left");
    const entry = { seat, message, closed, tokens: 40, lastRefill: Date.now() };
    this.members.set(socket, entry);
    socket.addEventListener("message", message);
    socket.addEventListener("close", closed);
    socket.addEventListener("error", closed);
    if (!this.send(socket, JSON.stringify({ type: "seat", seat }))) return false;
    if (this.members.size === 2) {
      const openFrame = JSON.stringify({ type: "open" });
      for (const ws of [...this.members.keys()]) this.send(ws, openFrame);
    }
    return this.members.has(socket);
  }

  onMessage(socket, data) {
    const member = this.members.get(socket);
    if (!member) return;
    const now = Date.now();
    const elapsed = Math.max(0, now - member.lastRefill);
    if (elapsed > 0) {
      member.tokens = Math.min(40, member.tokens + (elapsed * 20) / 1000);
      member.lastRefill = now;
    }
    if (member.tokens < 1) {
      return this.drop(socket, 4008, "Rate limit exceeded");
    }
    member.tokens -= 1;
    if (typeof data !== "string" || data.length > maxEnvelopeBytes || encoder.encode(data).length > maxEnvelopeBytes) {
      return this.drop(socket, 4000, "Invalid frame");
    }
    let msg;
    try {
      msg = JSON.parse(data);
    } catch {
      return this.drop(socket, 4000, "Invalid JSON");
    }
    if (!msg || typeof msg !== "object" || Array.isArray(msg)) return this.drop(socket, 4000, "Invalid message");
    if (msg.type === "ping") return;
    if (msg.type !== "data" || typeof msg.line !== "string" || encoder.encode(msg.line).length > maxLineBytes) {
      return this.drop(socket, 4000, "Invalid payload");
    }
    const relayFrame = JSON.stringify({ type: "data", line: msg.line });
    for (const ws of [...this.members.keys()]) {
      if (ws !== socket) this.send(ws, relayFrame);
    }
  }

  send(socket, text) {
    if (socket.bufferedAmount > maxBufferedBytes) {
      this.drop(socket, 4009, "Slow receiver");
      return false;
    }
    try {
      socket.send(text);
      return true;
    } catch {
      this.drop(socket, 4011, "Connection unavailable");
      return false;
    }
  }

  drop(socket, code = 1000, reason = "") {
    const member = this.members.get(socket);
    if (!member) return;
    this.members.delete(socket);
    socket.removeEventListener("message", member.message);
    socket.removeEventListener("close", member.closed);
    socket.removeEventListener("error", member.closed);
    try {
      socket.close(code, reason);
    } catch {
      /* Already closed. */
    }
    for (const peer of [...this.members.keys()]) {
      try {
        peer.send(JSON.stringify({ type: "peer_left" }));
      } catch {
        /* Ignore send errors during teardown. */
      }
      this.drop(peer, 1000, "Peer left");
    }
    if (!this.members.size) {
      if (this.timer) {
        clearTimeout(this.timer);
        this.timer = null;
      }
      const done = this.onEmpty;
      this.onEmpty = null;
      if (typeof done === "function") done();
    }
  }

  end(code, reason) {
    for (const ws of [...this.members.keys()]) this.drop(ws, code, reason);
  }
}

export function servePairRelay(owner, request, state = null, store = null) {
  const url = new URL(request.url);
  const key = roomKey(url);
  if (
    request.method !== "GET" ||
    !upgraded(request) ||
    url.origin !== "https://pair.internal" ||
    url.pathname !== pairRelayInternal ||
    !key
  ) {
    return reject(400, "Invalid relay upgrade");
  }
  if (state && store && state.id?.toString() !== store.idFromName("pair-relay:v1:" + key).toString()) {
    return reject(404, "Wrong relay shard");
  }
  if (owner.pairRelay?.key && owner.pairRelay.key !== key) return reject(409, "Wrong room");
  if (owner.pairRelay?.members.size >= 2) return reject(409, "Room full");
  if (!owner.pairRelay) {
    owner.pairRelay = new PairRelayRoom(key, () => {
      owner.pairRelay = null;
    });
  }
  const [client, server] = Object.values(new WebSocketPair());
  server.accept();
  if (!owner.pairRelay.add(server)) return reject(503, "Cannot join room");
  return new Response(null, { status: 101, webSocket: client });
}
