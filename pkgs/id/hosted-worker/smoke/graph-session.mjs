// Private Fleet acceptance. The browser connects only to its local replica.
// Use the shipped front door and signed context verifier in process. Replace
// the Cloudflare binding with a loopback service that dials the actual Rust
// session host. No publicly routable listener or deployment credentials.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import worker from "../src/worker.ts";
import { verifyWorldCallerContext, WORLD_CALLER_CONTEXT_HEADER } from "../src/world-caller-context.ts";

const require = createRequire(new URL("../../../id-explorer/package.json", import.meta.url));
const { WebSocket, WebSocketServer } = require("ws");
const random = (bytes = 32) => randomBytes(bytes).toString("hex");
const maxPayload = 17 << 20;

export async function hostedReplica(origin) {
  const proxy = createServer((_, response) => response.writeHead(404).end());
  const server = new WebSocketServer({ noServer: true, maxPayload, perMessageDeflate: false });
  const local = new Map(), tickets = new Map(), active = new Set();
  const secret = random();
  const config = { issuer: "https://id.example", audience: "graph-proof", secret: new TextEncoder().encode(secret) };
  const nodes = [0, 1].map(() => ({ bindingId: random(16), token: random(), jurisdiction: "us" }));
  const counts = [0, 0];

  const env = {
    FRONT_DOOR_CALLERS: JSON.stringify(nodes),
    GRAPH_CALLER_CONTEXT_SECRET: secret,
    GRAPH_CALLER_CONTEXT_ISSUER: config.issuer,
    GRAPH_CALLER_CONTEXT_AUDIENCE: config.audience,
    TENANCY_DB: {
      prepare() {
        return { bind(id) {
          return { async first() {
            if (!nodes.some(actor => actor.bindingId === id)) return null;
            return { binding_id: id, binding_status: "active", account_state: "active",
              tenant_state: "active", tenant_jurisdiction: "us" };
          } };
        } };
      },
    },
    GRAPH_SESSION_SERVICE: {
      async fetch(request) {
        const proof = await verifyWorldCallerContext(request.headers.get(WORLD_CALLER_CONTEXT_HEADER),
          config, Math.floor(Date.now() / 1000));
        const key = request.headers.get("x-id-graph-pair");
        const ticket = tickets.get(key);
        assert.ok(ticket && proof && proof.bindingId === nodes[ticket.sender].bindingId);
        assert.equal(proof.jurisdiction, "us");
        assert.equal(request.headers.has("authorization"), false);
        assert.equal(request.headers.has("cookie"), false);
        const channel = new URL(request.url).pathname.split("/").at(-1);
        assert.ok(ticket.parts.delete(channel));
        if (ticket.parts.size === 0) tickets.delete(key);
        const endpoint = new URL(ticket.pair[channel]);
        assert.equal(endpoint.protocol, "ws:");
        assert.equal(endpoint.hostname, "127.0.0.1");
        const webSocket = new WebSocket(endpoint.href, { origin, maxPayload, perMessageDeflate: false });
        await once(webSocket, "open");
        counts[ticket.sender]++;
        return { status: 101, webSocket };
      },
    },
  };

  async function upgrade(req, transport, head) {
    const request = local.get(req.url);
    if (!request || req.headers.origin !== origin) return transport.destroy();
    local.delete(req.url);
    const { sender, channel, key } = request;
    const result = await worker.fetch(new Request("https://id.example/ws/graph/" + channel, {
      headers: { authorization: "Bearer " + nodes[sender].token, upgrade: "websocket", "x-id-graph-pair": key },
    }), env);
    if (result.status !== 101 || !result.webSocket) return transport.destroy();
    const upstream = result.webSocket;
    if (transport.destroyed) return upstream.terminate();
    active.add(upstream);
    upstream.once("close", () => active.delete(upstream));
    server.handleUpgrade(req, transport, head, browser => {
      function close() {
        upstream.terminate();
        browser.terminate();
      }
      for (const [from, to] of [[browser, upstream], [upstream, browser]]) {
        from.on("error", close);
        from.on("close", close);
        from.on("message", (data, binary) => {
          if (to.readyState !== WebSocket.OPEN || to.bufferedAmount + data.length > maxPayload) return close();
          to.send(data, { binary }, error => { if (error) close(); });
        });
      }
    });
  }
  proxy.on("upgrade", (req, socket, head) => {
    socket.on("error", () => socket.destroy());
    void upgrade(req, socket, head).catch(() => socket.destroy());
  });
  proxy.listen(0, "127.0.0.1");
  await once(proxy, "listening");
  return {
    issue(sender, pair) {
      const key = random();
      tickets.set(key, { pair, sender, parts: new Set(["data", "control"]) });
      const grants = { target: pair.target, presence: pair.presence === true };
      for (const channel of ["data", "control"]) {
        const path = "/" + random();
        local.set(path, { sender, key, channel });
        grants[channel] = "ws://127.0.0.1:" + proxy.address().port + path;
      }
      return grants;
    },
    check() {
      assert.deepEqual(counts, [4, 6]);
      assert.equal(local.size, 0);
      assert.equal(tickets.size, 0);
      console.log("Hosted Worker accepted paired upgrades", counts);
    },
    close() {
      for (const socket of active) socket.terminate();
      for (const socket of server.clients) socket.terminate();
      server.close();
      proxy.closeAllConnections();
      proxy.close();
    },
  };
}
