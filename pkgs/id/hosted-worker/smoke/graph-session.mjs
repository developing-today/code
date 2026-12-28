// Private acceptance only. A browser receives two single-use loopback
// paths. Its replica keeps the bearer and pair, and workerd handles both
// real service upgrades before connecting to the Rust authority.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { graphBinding } from "./graph-binding.mjs";

const require = createRequire(new URL("../../../id-explorer/package.json", import.meta.url));
const { WebSocket, WebSocketServer } = require("ws");
const maxPayload = 17 << 20;

export async function hostedReplica(origin) {
  const service = await graphBinding(origin);
  const proxy = createServer((_, response) => response.writeHead(404).end());
  const server = new WebSocketServer({ noServer: true, maxPayload, perMessageDeflate: false });
  const local = new Map(), active = new Set();
  const failures = [];

  async function upgrade(req, transport, head) {
    const request = local.get(req.url);
    if (!request || req.headers.origin !== origin) return transport.destroy();
    local.delete(req.url);
    const { sender, channel, key } = request;
    const result = await service.upgrade(sender, key, channel);
    const upstream = result.webSocket;
    if (result.status !== 101 || !upstream) {
      failures.push(result.status);
      return transport.destroy();
    }
    if (transport.destroyed) {
      upstream.accept();
      return upstream.close();
    }
    server.handleUpgrade(req, transport, head, browser => {
      const close = () => {
        if (!active.delete(close)) return;
        try { upstream.close(); } catch { /* Already closed. */ }
        browser.terminate();
      };
      active.add(close);
      browser.on("error", close);
      browser.on("close", close);
      browser.on("message", (data, binary) => {
        try { upstream.send(binary ? data : data.toString("utf8")); }
        catch { close(); }
      });
      upstream.addEventListener("close", close);
      upstream.addEventListener("error", close);
      upstream.addEventListener("message", ({ data }) => {
        const bytes = typeof data === "string" ? Buffer.byteLength(data) : data.byteLength;
        if (browser.readyState !== WebSocket.OPEN || browser.bufferedAmount + bytes > maxPayload) return close();
        browser.send(data, { binary: typeof data !== "string" }, error => { if (error) close(); });
      });
      upstream.accept();
    });
  }
  proxy.on("upgrade", (req, socket, head) => {
    socket.on("error", () => socket.destroy());
    void upgrade(req, socket, head).catch(() => { failures.push("upgrade"); socket.destroy(); });
  });
  proxy.listen(0, "127.0.0.1");
  await once(proxy, "listening");
  return {
    async issue(sender, pair) {
      const key = await service.issue(sender, pair);
      const grants = { target: pair.target, presence: pair.presence === true };
      for (const channel of ["data", "control"]) {
        const path = "/" + randomBytes(32).toString("hex");
        local.set(path, { sender, key, channel });
        grants[channel] = "ws://127.0.0.1:" + proxy.address().port + path;
      }
      return grants;
    },
    async withdraw(sender) {
      await service.withdraw(sender);
      const { active } = await service.counts();
      assert.equal(active[sender], 0);
      assert.equal(active[1 - sender], 2);
    },
    async check() {
      const counts = await service.counts();
      assert.deepEqual(failures, []);
      assert.deepEqual(counts.opened, [4, 6]);
      assert.equal(counts.received, 10);
      assert.equal(counts.pending, 0);
      assert.deepEqual(counts.active, [0, 0]);
      assert.equal(local.size, 0);
      console.log("Hosted workerd accepted paired upgrades", counts.opened);
    },
    async close() {
      for (const close of active) close();
      for (const socket of server.clients) socket.terminate();
      server.close();
      proxy.closeAllConnections();
      proxy.close();
      await service.close();
    },
  };
}
