// Public graph notices only. Each room owns a hibernating set of readers.
// The D1 cursor is authoritative, so reconnects and lost hints need no
// per-socket history and never cause the client to replay a write.
export const chatPath = "/try/graph/live";
export const chatInternal = "/internal/chat-stream";
const maxReaders = 2048;
const maxReadersPerBucket = 8;
const bucketHeader = "x-chat-bucket";
const bucketPattern = /^[a-f0-9]{24}$/;
const reject = status => new Response(null, {status, headers:{"Cache-Control":"no-store"}});
const channelId = (store, room) => store.idFromName("public-chat:v1:" + room);
const endpoint = room => "https://chat.internal" + chatInternal + "?room=" + room;
const upgraded = request => request.headers.get("Upgrade")?.toLowerCase() === "websocket";

function channel(url) {
  const room = url.searchParams.get("room");
  return url.searchParams.size === 1 && room && /^[a-z0-9][a-z0-9_-]{0,47}$/.test(room) &&
    room !== "sprites" && room !== "connections" ? room : null;
}

export function routeChat(request, store) {
  const url = new URL(request.url);
  if (request.method !== "GET") return reject(405);
  if (!upgraded(request)) return reject(426);
  if (request.headers.get("Origin") !== url.origin) return reject(403);
  const room = channel(url);
  if (!room) return reject(400);
  // Rebuild the upgrade. Never forward cookies, actor IDs or caller
  // supplied headers to a public notification channel.
  const headers = { Upgrade: "websocket" };
  const bucket = request.headers.get(bucketHeader);
  if (bucket && bucketPattern.test(bucket)) headers[bucketHeader] = bucket;
  return store.get(channelId(store,room)).fetch(endpoint(room),{headers});
}

// Called by the catalog only after the event and its attachments committed.
// Deliver outside the write path. A failed wakeup cannot undo publication.
export async function notifyChat(store, room) {
  try {
    const result = await store.get(channelId(store,room)).fetch(endpoint(room),{method:"POST"});
    if (!result.ok) throw Error();
  } catch {
    console.warn("Public chat notice unavailable");
  }
}

export function closeReader(socket, code = 1000) {
  try { socket.close(code); } catch { /* Already disconnected. */ }
}

export function serveChat(state, store, request) {
  const url = new URL(request.url);
  const room = channel(url);
  if (!room || url.href !== endpoint(room) ||
      state.id.toString() !== channelId(store,room).toString()) return reject(404);
  if (request.method === "POST") {
    // Only this internal path can fan out a hint. The frame never contains
    // user content, a cursor, target, credentials or any request metadata.
    for (const reader of state.getWebSockets()) {
      try {
        if (reader.bufferedAmount > 16384) closeReader(reader,1013);
        else reader.send('{"type":"changed"}');
      } catch { closeReader(reader,1011); }
    }
    return new Response(null,{status:204});
  }
  if (request.method !== "GET" || !upgraded(request)) return reject(400);
  const sockets = state.getWebSockets();
  if (sockets.length >= maxReaders) return reject(503);
  const bucket = request.headers.get(bucketHeader);
  if (bucket && bucketPattern.test(bucket)) {
    let sameBucket = 0;
    for (const ws of sockets) {
      try {
        if (ws?.deserializeAttachment?.()?.b === bucket) sameBucket++;
      } catch { /* Ignore unreadable attachment. */ }
    }
    if (sameBucket >= maxReadersPerBucket) return reject(429);
  }
  const [client,server] = Object.values(new WebSocketPair());
  state.acceptWebSocket(server);
  if (bucket && bucketPattern.test(bucket) && typeof server.serializeAttachment === "function") {
    server.serializeAttachment({ b: bucket });
  }
  server.send('{"type":"ready"}');
  return new Response(null,{status:101,webSocket:client});
}
