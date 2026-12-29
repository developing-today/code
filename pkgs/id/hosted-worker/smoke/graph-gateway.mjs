// Private TLS gateway to the two-worker D1 acceptance fixture.
import { execFileSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { once } from "node:events";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:https";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { WebSocketServer } from "ws";
import { graphBinding } from "./graph-binding.mjs";

export async function graphGateway(editorOrigin, memberKeys) {
  const cleanup = [];
  async function close() {
    for (const fn of cleanup.splice(0).reverse()) await fn();
  }
  try {
    return { ...await listen(editorOrigin, fn => cleanup.push(fn), memberKeys), close };
  } catch (error) {
    await close();
    throw error;
  }
}

async function listen(editorOrigin, after, memberKeys) {
  const callers = [0, 1].map(() => randomBytes(32).toString("hex"));
  const host = await graphBinding(editorOrigin, callers, memberKeys);
  after(host.close);
  const dir = await mkdtemp(join(tmpdir(), "graph-tls-"));
  after(() => rm(dir, { recursive: true, force: true }));
  execFileSync("openssl", ["req", "-new", "-x509", "-newkey", "rsa:2048", "-nodes",
    "-keyout", "key", "-out", "cert", "-days", "1", "-subj", "/CN=localhost",
    "-addext", "subjectAltName=IP:127.0.0.1"], { cwd: dir, stdio: "ignore" });
  const cert = await readFile(join(dir, "cert"));
  const server = createServer({ cert, key: await readFile(join(dir, "key")) });
  const sockets = new WebSocketServer({ noServer: true, perMessageDeflate: false });
  let refuseControl = false;
  const paths = [];
  server.on("upgrade", (req, transport, head) => {
    transport.on("error", () => transport.destroy());
    paths.push(req.url);
    const match = /^\/ws\/graph\/(data|control)$/.exec(req.url);
    if (!match) return transport.destroy();
    if (refuseControl && match[1] === "control") {
      transport.end("HTTP/1.1 302 Found\r\nLocation: /redirected\r\nContent-Length: 0\r\n\r\n");
      return;
    }
    void host.forward(match[1], req.headers).then(result => {
      const peer = result.webSocket;
      if (result.status !== 101 || !peer) return transport.destroy();
      if (transport.destroyed) { peer.accept(); return peer.close(); }
      sockets.handleUpgrade(req, transport, head, local => {
        const close = () => { local.terminate(); try { peer.close(); } catch {} };
        local.on("close", close);
        local.on("error", close);
        local.on("message", (data, binary) => {
          try { peer.send(binary ? data : data.toString()); } catch { close(); }
        });
        peer.addEventListener("close", close);
        peer.addEventListener("error", close);
        peer.addEventListener("message", ({ data }) => local.send(data, error => { if (error) close(); }));
        peer.accept();
      });
    }).catch(() => transport.destroy());
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  after(() => {
    for (const client of sockets.clients) client.terminate();
    sockets.close();
    server.close();
    server.closeAllConnections();
  });
  const origin = "https://127.0.0.1:" + server.address().port;
  return { host, paths, origin, callers, ca: cert, redirect() { refuseControl = true; } };
}
