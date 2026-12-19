import { personID } from "../player/club/identity.mjs";

// Authenticated private notification channel using per-actor Durable Object
// Hibernating WebSockets (`private-stream:v1:<actorId>`). Each shard holds only
// one actor's open tabs so the `catalog` DO never accumulates idle sockets or
// hits a global 512-socket ceiling. Frames carry wakeup metadata only —
// authoritative state stays on existing APIs.
export const privateStreamPath = "/try/community/stream";
export const privateStreamInternal = "/internal/private-stream";
export const privateStreamNotifyInternal = "/internal/private-stream/notify";

const maxActorConnections = 16;
const maxNotifyRecipients = 256;
const maxNotifyBytes = 4096;
const cookiePattern = /(?:^|;\s*)(__Host-launchpad=[a-f0-9]{64})(?:;|$)/;
const actorShard = (store, actorId) => store.get(store.idFromName("private-stream:v1:" + actorId));

const reject = (status, error = "Unavailable") =>
  Response.json({ error }, { status, headers: { "cache-control": "private, no-store" } });
const upgraded = (request) => request.headers.get("upgrade")?.toLowerCase() === "websocket";

function closeSocket(socket, code = 1000) {
  try {
    socket.close(code);
  } catch {
    /* Already closed. */
  }
}

export async function routePrivateStream(request, store) {
  const url = new URL(request.url);
  if (request.method !== "GET") return reject(405, "Use GET.");
  if (!upgraded(request)) return reject(426, "WebSocket upgrade required.");
  if (request.headers.get("origin") !== url.origin) return reject(403, "Same-origin request required.");
  if (url.searchParams.size !== 0) return reject(400, "Unexpected query parameters.");
  const cookie = request.headers.get("cookie")?.match(cookiePattern)?.[1];
  if (!cookie) return reject(401, "Sign in at Launchpad first.");
  if (!store) return reject(503, "Private stream unavailable.");
  let profile;
  try {
    const profileRes = await store
      .get(store.idFromName("catalog"))
      .fetch(new Request("https://catalog.internal/try/player/profile", { headers: { Cookie: cookie } }));
    if (!profileRes.ok) return reject(401, "Sign in at Launchpad first.");
    profile = await profileRes.json();
  } catch {
    return reject(503, "Private stream unavailable.");
  }
  const actorId = typeof profile?.id === "string" ? profile.id : "";
  if (!actorId || !personID(actorId)) return reject(401, "Sign in at Launchpad first.");
  // Strip cookies and external authorization headers; forward only the verified
  // actor identity to that actor's dedicated shard over the internal binding.
  return actorShard(store, actorId).fetch("https://private.internal" + privateStreamInternal, {
    headers: {
      Upgrade: "websocket",
      Origin: url.origin,
      "X-Private-Actor": actorId,
    },
  });
}

export async function servePrivateStream(state, request) {
  const url = new URL(request.url);
  if (request.method !== "GET" || !upgraded(request) || url.pathname !== privateStreamInternal) {
    return reject(400, "Invalid stream upgrade.");
  }
  const actorId = request.headers.get("x-private-actor") || "";
  if (!actorId || !personID(actorId)) return reject(401, "Sign in at Launchpad first.");
  const existing = state.getWebSockets(actorId);
  if (existing.length >= maxActorConnections) return reject(429, "Too many open tabs.");
  const [client, server] = Object.values(new WebSocketPair());
  state.acceptWebSocket(server, [actorId]);
  server.send(JSON.stringify({ type: "ready", actor: actorId }));
  return new Response(null, { status: 101, webSocket: client });
}

export async function deliverPrivateNotice(state, request) {
  const url = new URL(request.url);
  if (request.method !== "POST" || url.pathname !== privateStreamNotifyInternal) {
    return reject(400, "Invalid stream notice.");
  }
  const actorId = request.headers.get("x-private-actor") || "";
  if (!actorId || !personID(actorId)) return reject(400, "Invalid actor.");
  const frame = await request.text();
  if (!frame || frame.length > maxNotifyBytes) return reject(400, "Invalid notice payload.");
  try {
    JSON.parse(frame);
  } catch {
    return reject(400, "Invalid notice JSON.");
  }
  for (const ws of state.getWebSockets(actorId)) {
    try {
      if (ws.bufferedAmount > 16384) closeSocket(ws, 1013);
      else ws.send(frame);
    } catch {
      closeSocket(ws, 1011);
    }
  }
  return new Response(null, { status: 204 });
}

export function notifyPrivateActors(store, actorIds, payload, waitUntil) {
  if (!store?.idFromName || !store?.get || !actorIds?.length) return Promise.resolve([]);
  const seen = new Set();
  const deliveries = [];
  for (const rawActor of actorIds) {
    if (!rawActor || seen.has(rawActor) || !personID(rawActor)) continue;
    seen.add(rawActor);
    if (seen.size > maxNotifyRecipients) break;
    const frame = typeof payload === "function" ? JSON.stringify(payload(rawActor)) : JSON.stringify(payload);
    if (!frame || frame.length > maxNotifyBytes) continue;
    deliveries.push(
      Promise.resolve()
        .then(() =>
          actorShard(store, rawActor).fetch("https://private.internal" + privateStreamNotifyInternal, {
            method: "POST",
            headers: {
              "Content-Type": "application/json",
              "X-Private-Actor": rawActor,
            },
            body: frame,
          }),
        )
        .catch(() => null),
    );
  }
  const batch = Promise.allSettled(deliveries);
  if (typeof waitUntil === "function") waitUntil(batch);
  return batch;
}
