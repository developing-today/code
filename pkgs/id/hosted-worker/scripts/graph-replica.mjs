// Native Node replica only. Do not bundle into the editor or a Worker.
// The local session owner supplies both trusted origins and a fresh grant.
// Only the two one-use loopback URLs and public target enter the renderer.
import { randomBytes } from "node:crypto";
import { createServer } from "node:http";
import { WebSocket, WebSocketServer } from "ws";

const maxPayload = 17 << 20;
const lifetime = 30_000;
const unavailable = () => Error("Hosted graph connection unavailable");
const random = () => "/" + randomBytes(32).toString("hex");

function checkedOrigin(value, editor = false) {
  let url;
  try { url = new URL(value); } catch { throw unavailable(); }
  const local = editor && url.protocol === "http:" && ["127.0.0.1", "[::1]"].includes(url.hostname);
  if (value !== url.origin || (!local && url.protocol !== "https:")) throw unavailable();
  return url.host;
}

export function hostedGraphReplica({ origin, editorOrigin, issue, ca }) {
  const host = checkedOrigin(origin);
  checkedOrigin(editorOrigin, true);
  if (typeof issue !== "function") throw unavailable();
  return async function connect(signal) {
    if (!(signal instanceof AbortSignal) || signal.aborted) throw unavailable();
    let grant;
    const pending = Promise.withResolvers();
    const cancel = () => pending.reject(unavailable());
    signal.addEventListener("abort", cancel, { once: true });
    const deadline = setTimeout(cancel, lifetime);
    try {
      grant = await Promise.race([pending.promise, Promise.resolve().then(() => issue(signal))]);
    } catch { throw unavailable(); }
    finally {
      clearTimeout(deadline);
      signal.removeEventListener("abort", cancel);
    }
    const { bearer, pair, target, signal: membership } = grant ?? {};
    const current = () => {
      try {
        return !signal.aborted && membership && !membership.aborted && grant.current() === true;
      } catch { return false; }
    };
    if (!(membership instanceof AbortSignal) || !current() || typeof bearer !== "string" || !/^[!-~]+$/.test(bearer) ||
      typeof pair !== "string" || !/^[0-9a-f]{64}$/.test(pair)) throw unavailable();
    const selected = {};
    for (const field of ["doc", "host", "session", "head"]) {
      const value = target?.[field];
      if (typeof value !== "string" || !value) throw unavailable();
      selected[field] = value;
    }

    const proxy = createServer((_, response) => response.writeHead(404).end());
    const server = new WebSocketServer({ noServer: true, maxPayload, perMessageDeflate: false });
    const sockets = new Set(), offers = new Map();
    const ready = Promise.withResolvers();
    let closed = false;
    const timer = setTimeout(close, lifetime);
    function close() {
      if (closed) return;
      closed = true;
      clearTimeout(timer);
      offers.clear();
      signal.removeEventListener("abort", close);
      membership.removeEventListener("abort", close);
      for (const socket of sockets) socket.terminate();
      server.close();
      proxy.close();
      proxy.closeAllConnections();
      ready.reject(unavailable());
    }
    function watch(socket) {
      sockets.add(socket);
      socket.on("error", close);
      socket.on("close", close);
    }
    function relay(from, to) {
      from.on("message", (data, binary) => {
        if (closed || !current() || to.readyState !== WebSocket.OPEN ||
          to.bufferedAmount + data.byteLength > maxPayload) return close();
        try { to.send(data, { binary }, error => { if (error) close(); }); }
        catch { close(); }
      });
    }
    signal.addEventListener("abort", close, { once: true });
    membership.addEventListener("abort", close, { once: true });
    server.on("error", close);
    proxy.on("error", close);
    server.on("wsClientError", (_, socket) => { socket.destroy(); close(); });
    proxy.on("upgrade", (request, socket, head) => {
      socket.on("error", () => socket.destroy());
      const remote = offers.get(request.url);
      if (!remote || request.headers.origin !== editorOrigin ||
        request.headers.host !== proxy.address()?.address + ":" + proxy.address()?.port)
        return socket.destroy();
      if (!current() || remote.readyState !== WebSocket.OPEN) { socket.destroy(); return close(); }
      offers.delete(request.url);
      try {
        server.handleUpgrade(request, socket, head, browser => {
          if (closed || !current()) { browser.terminate(); return close(); }
          watch(browser);
          relay(browser, remote);
          relay(remote, browser);
          remote.off("message", close);
          if (!offers.size) {
            clearTimeout(timer);
            proxy.close();
            proxy.closeAllConnections();
          }
        });
      } catch { socket.destroy(); close(); }
    });
    try {
      if (!current()) throw unavailable();
      const urls = {};
      let opened = 0;
      for (const channel of ["data", "control"]) {
        const remote = new WebSocket("wss://" + host + "/ws/graph/" + channel, {
          ca, rejectUnauthorized: true, followRedirects: false, handshakeTimeout: lifetime,
          perMessageDeflate: false, maxPayload,
          headers: { authorization: "Bearer " + bearer, "x-id-graph-pair": pair },
        });
        watch(remote);
        const path = random();
        offers.set(path, remote);
        urls[channel] = path;
        remote.once("open", () => {
          if (closed || !current()) return close();
          // A valid session waits for the renderer to join. Do not buffer
          // unsolicited frames or miss a withdrawal before the second upgrade.
          remote.on("message", close);
          if (++opened !== 2) return;
          proxy.listen(0, "127.0.0.1", () => {
            if (closed || !current()) { proxy.close(); return close(); }
            const base = "ws://127.0.0.1:" + proxy.address().port;
            ready.resolve(Object.freeze({ data: base + urls.data, control: base + urls.control,
              target: Object.freeze(selected), presence: grant.presence === true }));
          });
        });
      }
    } catch { close(); }
    return ready.promise;
  };
}
