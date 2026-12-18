import { personID } from "../player/club/identity.mjs";

// Authenticated private notification channel using Durable Object Hibernating
// WebSockets. Each connected client socket is tagged with its verified actor ID.
// Frames carry wakeup metadata only — authoritative state stays on existing APIs.
export const privateStreamPath = "/try/community/stream";
export const privateStreamInternal = "/internal/private-stream";

const maxTotalConnections = 512;
const maxActorConnections = 16;
const cookiePattern = /(?:^|;\s*)(__Host-launchpad=[a-f0-9]{64})(?:;|$)/;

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

export function routePrivateStream(request, store) {
  const url = new URL(request.url);
  if (request.method !== "GET") return reject(405, "Use GET.");
  if (!upgraded(request)) return reject(426, "WebSocket upgrade required.");
  if (request.headers.get("origin") !== url.origin) return reject(403, "Same-origin request required.");
  if (url.searchParams.size !== 0) return reject(400, "Unexpected query parameters.");
  const cookie = request.headers.get("cookie")?.match(cookiePattern)?.[1];
  if (!cookie) return reject(401, "Sign in at Launchpad first.");
  if (!store) return reject(503, "Private stream unavailable.");
  return store.get(store.idFromName("catalog")).fetch("https://private.internal" + privateStreamInternal, {
    headers: {
      Upgrade: "websocket",
      Origin: url.origin,
      Cookie: cookie,
    },
  });
}

export async function servePrivateStream(state, accounts, request) {
  const url = new URL(request.url);
  if (request.method !== "GET" || !upgraded(request) || url.pathname !== privateStreamInternal) {
    return reject(400, "Invalid stream upgrade.");
  }
  const actor = await accounts.actor(request);
  if (!actor || actor.guest || !personID(actor.id)) return reject(401, "Sign in at Launchpad first.");
  if (state.getWebSockets().length >= maxTotalConnections) return reject(503, "Stream busy.");
  const existing = state.getWebSockets(actor.id);
  if (existing.length >= maxActorConnections) return reject(429, "Too many open tabs.");
  const [client, server] = Object.values(new WebSocketPair());
  state.acceptWebSocket(server, [actor.id]);
  server.send(JSON.stringify({ type: "ready", actor: actor.id }));
  return new Response(null, { status: 101, webSocket: client });
}

export function notifyPrivateActors(state, actorIds, payload) {
  if (!state?.getWebSockets || !actorIds?.length) return;
  const seen = new Set();
  for (const rawActor of actorIds) {
    if (!rawActor || seen.has(rawActor) || !personID(rawActor)) continue;
    seen.add(rawActor);
    const frame = typeof payload === "function" ? JSON.stringify(payload(rawActor)) : JSON.stringify(payload);
    for (const ws of state.getWebSockets(rawActor)) {
      try {
        if (ws.bufferedAmount > 16384) closeSocket(ws, 1013);
        else ws.send(frame);
      } catch {
        closeSocket(ws, 1011);
      }
    }
  }
}
