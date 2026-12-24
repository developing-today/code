import assert from "node:assert/strict";
import test from "node:test";
import { createServer } from "node:http";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { WebSocketServer } from "ws";
import { PairRelayRoom } from "../src/pair-relay.mjs";
import { chromePath, launchChrome, cdpConnect } from "./replay-browser.mjs";

const HAS_CHROME = Boolean(chromePath);
const SW_PATH = new URL("../store/sw.js", import.meta.url);
const PEERS_PATH = new URL("../player/club/peers.mjs", import.meta.url);
const SOCIAL_PATH = new URL("../community/social.mjs", import.meta.url);
const PRIVATE_STREAM_PATH = new URL("../community/private-stream.mjs", import.meta.url);
const AUDIO_PATH = new URL("../community/audio.mjs", import.meta.url);
const TARGET_PATH = new URL("../community/target.mjs", import.meta.url);
const IDENTITY_PATH = new URL("../player/club/identity.mjs", import.meta.url);
const PORTRAITS_PATH = new URL("../community/portraits.mjs", import.meta.url);

function wsAdapter(ws) {
  const listeners = new Map();
  return {
    get bufferedAmount() { return ws.bufferedAmount; },
    get readyState() { return ws.readyState; },
    addEventListener(type, fn) {
      if (!listeners.has(type)) listeners.set(type, []);
      listeners.get(type).push(fn);
      if (type === "message") {
        ws.on("message", (buf) => fn({ data: buf.toString("utf8") }));
      } else if (type === "close") {
        ws.on("close", () => fn({}));
      } else if (type === "error") {
        ws.on("error", () => fn({}));
      }
    },
    removeEventListener(type, fn) {
      const list = listeners.get(type);
      if (!list) return;
      const idx = list.indexOf(fn);
      if (idx >= 0) list.splice(idx, 1);
    },
    send(data) {
      if (ws.readyState === 1) ws.send(data);
    },
    close(code, reason) {
      try { ws.close(code, reason); } catch { /* already closed */ }
    },
  };
}

async function waitFor(fn, { timeoutMs = 10_000, intervalMs = 50, label = "condition" } = {}) {
  const deadline = Date.now() + timeoutMs;
  let last;
  while (Date.now() < deadline) {
    last = await fn();
    if (last) return last;
    await new Promise((r) => setTimeout(r, intervalMs));
  }
  assert.fail(`Timed out waiting for ${label}; last=${JSON.stringify(last)}`);
}

async function evalIn(page, expression) {
  const { result, exceptionDetails } = await page.call("Runtime.evaluate", {
    expression,
    awaitPromise: true,
    returnByValue: true,
  });
  assert.ok(!exceptionDetails, JSON.stringify(exceptionDetails));
  return result?.value;
}

async function withBrowserServer(handler, onUpgrade, fn) {
  const server = createServer(handler);
  const wss = new WebSocketServer({ noServer: true });
  server.on("upgrade", (req, socket, head) => {
    const url = new URL(req.url, "http://127.0.0.1");
    if (!onUpgrade) {
      socket.destroy();
      return;
    }
    onUpgrade(url, req, socket, head, wss);
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const port = server.address().port;
  const origin = `http://127.0.0.1:${port}`;
  const stage = mkdtempSync(join(tmpdir(), "launchpad-e2e-"));
  const chrome = launchChrome(join(stage, "profile"));
  let browser;
  try {
    const wsUrl = await chrome.ready;
    browser = await cdpConnect(wsUrl);
    await fn({ origin, wsUrl, browser, wss });
  } finally {
    if (browser) browser.close();
    await chrome.close();
    wss.close();
    await new Promise((resolve) => server.close(resolve));
    rmSync(stage, { recursive: true, force: true, maxRetries: 10, retryDelay: 50 });
  }
}

test("E2E: WebRTC/Iroh failure falls back to /try/pair/ws PairRelayRoom for two browser tabs", { skip: !HAS_CHROME }, async () => {
  const rooms = new Map();
  const peersSource = readFileSync(PEERS_PATH, "utf8");
  const pairHtml = `<!doctype html><html><body><script type="module">
import { peerLink } from "/try/player/club/peers.mjs";
window.__events = [];
window.__invite = null;
window.__link = null;
window.startHostWithFailover = () => {
  const primary = peerLink({
    game: "chess",
    mode: "iroh",
    onInvite: (code) => window.__events.push({ type: "iroh_invite", code }),
    onOpen: () => window.__events.push({ type: "iroh_open" }),
    onMessage: (msg) => window.__events.push({ type: "iroh_msg", msg }),
    onClose: (reason) => {
      window.__events.push({ type: "iroh_close", reason });
      window.__link = peerLink({
        game: "chess",
        mode: "relay",
        onInvite: (code) => {
          window.__invite = code;
          window.__events.push({ type: "relay_invite", code });
        },
        onOpen: () => window.__events.push({ type: "open" }),
        onMessage: (msg) => window.__events.push({ type: "msg", msg }),
        onClose: (r) => window.__events.push({ type: "close", reason: r }),
      });
    },
  });
  window.__primary = primary;
};
window.joinRelay = (invite) => {
  window.__link = peerLink({
    game: "chess",
    invite,
    mode: "relay",
    onOpen: () => window.__events.push({ type: "open" }),
    onMessage: (msg) => window.__events.push({ type: "msg", msg }),
    onClose: (r) => window.__events.push({ type: "close", reason: r }),
  });
};
window.sendMove = (obj) => window.__link?.send(obj);
window.closeLink = () => window.__link?.close();
</script></body></html>`;

  // Simulate blocked WebRTC/Iroh relay worker that closes immediately.
  const failingWorker = `
self.addEventListener("message", ({ data }) => {
  if (data && data.type === "start") {
    self.postMessage({ type: "close", reason: "Iroh relay blocked in test." });
  }
});
self.postMessage({ type: "ready" });
`;

  await withBrowserServer(
    (req, res) => {
      const url = new URL(req.url, "http://127.0.0.1");
      if (url.pathname === "/test/pair.html") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(pairHtml);
      } else if (url.pathname === "/try/player/club/peers.mjs") {
        res.writeHead(200, { "content-type": "text/javascript; charset=utf-8" });
        res.end(peersSource);
      } else if (url.pathname === "/try/player/club/iroh-worker.mjs") {
        res.writeHead(200, { "content-type": "text/javascript; charset=utf-8" });
        res.end(failingWorker);
      } else {
        res.writeHead(404).end();
      }
    },
    (url, req, socket, head, wss) => {
      if (url.pathname !== "/try/pair/ws") {
        socket.destroy();
        return;
      }
      const roomKey = url.searchParams.get("room") || "";
      if (!/^[a-f0-9]{32}$/.test(roomKey)) {
        socket.destroy();
        return;
      }
      wss.handleUpgrade(req, socket, head, (ws) => {
        let room = rooms.get(roomKey);
        if (!room) {
          room = new PairRelayRoom(roomKey, () => rooms.delete(roomKey));
          rooms.set(roomKey, room);
        }
        if (!room.add(wsAdapter(ws))) {
          ws.close(4003, "Room full");
        }
      });
    },
    async ({ origin, wsUrl, browser }) => {
      const t1 = await browser.call("Target.createTarget", { url: origin + "/test/pair.html" });
      const t2 = await browser.call("Target.createTarget", { url: origin + "/test/pair.html" });
      const p1 = await cdpConnect(wsUrl.replace(/\/devtools\/browser\/.*$/, "/devtools/page/" + t1.targetId));
      const p2 = await cdpConnect(wsUrl.replace(/\/devtools\/browser\/.*$/, "/devtools/page/" + t2.targetId));
      try {
        await waitFor(() => evalIn(p1, "typeof window.startHostWithFailover === 'function'"), { label: "tab1 ready" });
        await waitFor(() => evalIn(p2, "typeof window.joinRelay === 'function'"), { label: "tab2 ready" });

        await evalIn(p1, "window.startHostWithFailover()");
        const invite = await waitFor(() => evalIn(p1, "window.__invite"), { label: "relay failover invite" });
        assert.match(invite, /^c1\.chess\.[a-f0-9]{32}$/);

        const tab1EventsAfterInvite = await evalIn(p1, "window.__events");
        assert.ok(tab1EventsAfterInvite.some((e) => e.type === "iroh_close"), "Expected Iroh failure before relay failover");

        await evalIn(p2, `window.joinRelay(${JSON.stringify(invite)})`);
        await waitFor(() => evalIn(p1, "window.__events.some(e => e.type === 'open')"), { label: "tab1 open" });
        await waitFor(() => evalIn(p2, "window.__events.some(e => e.type === 'open')"), { label: "tab2 open" });

        assert.equal(await evalIn(p1, "window.sendMove({ m: 'e2e4' })"), true);
        await waitFor(
          () => evalIn(p2, "window.__events.some(e => e.type === 'msg' && e.msg?.m === 'e2e4')"),
          { label: "tab2 received e2e4" },
        );

        assert.equal(await evalIn(p2, "window.sendMove({ m: 'e7e5' })"), true);
        await waitFor(
          () => evalIn(p1, "window.__events.some(e => e.type === 'msg' && e.msg?.m === 'e7e5')"),
          { label: "tab1 received e7e5" },
        );

        await evalIn(p1, "window.closeLink()");
        const peerLeft = await waitFor(
          () => evalIn(p2, "window.__events.find(e => e.type === 'close')"),
          { label: "tab2 peer_left close" },
        );
        assert.equal(peerLeft.reason, "The other player left.");
      } finally {
        p1.close();
        p2.close();
      }
    },
  );
});

test("E2E: store/sw.js warms offline shell cache, serves cached shell offline, and bypasses dynamic endpoints", { skip: !HAS_CHROME }, async () => {
  const swSource = readFileSync(SW_PATH, "utf8");
  const storeShell = `<!doctype html><html><head><title>ID Store Offline Shell</title></head><body><h1 id="shell">ID Launchpad Store</h1></body></html>`;

  await withBrowserServer(
    (req, res) => {
      const url = new URL(req.url, "http://127.0.0.1");
      if (url.pathname === "/try/store/sw.js") {
        res.writeHead(200, {
          "content-type": "text/javascript; charset=utf-8",
          "service-worker-allowed": "/try/",
          "cache-control": "no-store",
        });
        res.end(swSource);
      } else if (url.pathname === "/try/store/" || url.pathname === "/try/graph/" || url.pathname === "/try/") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(storeShell);
      } else if (url.pathname === "/try/store/api" || url.pathname === "/try/runs") {
        res.writeHead(200, { "content-type": "application/json", "cache-control": "no-store" });
        res.end(JSON.stringify({ live: true }));
      } else if (url.pathname.endsWith(".css")) {
        res.writeHead(200, { "content-type": "text/css" });
        res.end("body{}");
      } else if (url.pathname.endsWith(".mjs")) {
        res.writeHead(200, { "content-type": "text/javascript" });
        res.end("export {};");
      } else if (url.pathname.endsWith(".webmanifest")) {
        res.writeHead(200, { "content-type": "application/manifest+json" });
        res.end("{}");
      } else if (url.pathname.endsWith(".svg")) {
        res.writeHead(200, { "content-type": "image/svg+xml" });
        res.end("<svg xmlns='http://www.w3.org/2000/svg'/>");
      } else {
        res.writeHead(404).end();
      }
    },
    null,
    async ({ origin, wsUrl, browser }) => {
      const target = await browser.call("Target.createTarget", { url: origin + "/try/store/" });
      const page = await cdpConnect(wsUrl.replace(/\/devtools\/browser\/.*$/, "/devtools/page/" + target.targetId));
      try {
        await page.call("Network.enable");
        await page.call("Page.enable");
        await waitFor(() => evalIn(page, "document.getElementById('shell')?.textContent === 'ID Launchpad Store'"), {
          label: "initial store page load",
        });

        await evalIn(
          page,
          `(async () => {
            const reg = await navigator.serviceWorker.register('/try/store/sw.js', { scope: '/try/' });
            await navigator.serviceWorker.ready;
            if (!navigator.serviceWorker.controller) {
              await new Promise((resolve) => {
                navigator.serviceWorker.addEventListener('controllerchange', resolve, { once: true });
                setTimeout(resolve, 3000);
              });
            }
            return Boolean(reg.active);
          })()`,
        );

        const cacheState = await waitFor(async () => {
          const info = await evalIn(
            page,
            `(async () => {
              const keys = await caches.keys();
              const shellKey = keys.find((k) => /^id-launchpad-shell-v\\d+$/.test(k));
              const cached = shellKey ? Boolean(await (await caches.open(shellKey)).match('/try/store/')) : false;
              return Boolean(shellKey) && cached && Boolean(navigator.serviceWorker.controller);
            })()`,
          );
          return info;
        }, { label: "SW shell cache warm-up and controller activation" });
        assert.equal(cacheState, true);

        // Flip Chromium offline via CDP and reload /try/store/ plus probe dynamic bypass routes.
        await page.call("Network.emulateNetworkConditions", {
          offline: true,
          latency: 0,
          downloadThroughput: 0,
          uploadThroughput: 0,
        });

        await page.call("Page.reload", { ignoreCache: false });
        const offlineTitle = await waitFor(
          () => evalIn(page, "document.getElementById('shell')?.textContent"),
          { label: "offline cached store shell reload" },
        );
        assert.equal(offlineTitle, "ID Launchpad Store");

        const apiBypass = await evalIn(
          page,
          `(async () => {
            const out = {};
            for (const path of ['/try/store/api', '/try/runs']) {
              try {
                const res = await fetch(path);
                out[path] = 'status:' + res.status;
              } catch {
                out[path] = 'rejected';
              }
            }
            return out;
          })()`,
        );
        assert.deepEqual(apiBypass, { "/try/store/api": "rejected", "/try/runs": "rejected" });
      } finally {
        await page.call("Network.emulateNetworkConditions", {
          offline: false,
          latency: 0,
          downloadThroughput: -1,
          uploadThroughput: -1,
        }).catch(() => {});
        page.close();
      }
    },
  );
});

test("E2E: offline social DM outbox queues while offline and flushes automatically on reconnect", { skip: !HAS_CHROME }, async () => {
  const viewer = "u-" + "1".repeat(64);
  const subject = "u-" + "2".repeat(64);
  const receivedSends = [];
  let streamConnections = 0;

  const files = new Map([
    ["/try/community/social.mjs", readFileSync(SOCIAL_PATH, "utf8")],
    ["/try/community/private-stream.mjs", readFileSync(PRIVATE_STREAM_PATH, "utf8")],
    ["/try/community/audio.mjs", readFileSync(AUDIO_PATH, "utf8")],
    ["/try/community/target.mjs", readFileSync(TARGET_PATH, "utf8")],
    ["/try/player/club/identity.mjs", readFileSync(IDENTITY_PATH, "utf8")],
    ["/try/community/portraits.mjs", readFileSync(PORTRAITS_PATH, "utf8")],
  ]);

  const html = `<!doctype html><html><body><div id="mount"></div><script type="module">
import { socialPanel } from "/try/community/social.mjs";
const viewer = ${JSON.stringify(viewer)};
const subject = ${JSON.stringify(subject)};
const command = async (payload) => {
  const res = await fetch("/test/social-cmd", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(payload),
  });
  const data = await res.json();
  if (!res.ok) {
    const err = new Error(data.error || "failed");
    err.status = res.status;
    throw err;
  }
  return data;
};
const panel = socialPanel({
  viewer,
  subject,
  command,
  personBadge: (id) => {
    const b = document.createElement("button");
    b.textContent = id;
    return b;
  },
  openProfile: () => {},
  expanded: true,
  active: () => true,
});
document.getElementById("mount").append(panel.root);
window.__panel = panel;
await panel.refresh();
window.__ready = true;
</script></body></html>`;

  await withBrowserServer(
    (req, res) => {
      const url = new URL(req.url, "http://127.0.0.1");
      if (url.pathname === "/test/social.html") {
        res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
        res.end(html);
      } else if (files.has(url.pathname)) {
        res.writeHead(200, { "content-type": "text/javascript; charset=utf-8" });
        res.end(files.get(url.pathname));
      } else if (url.pathname === "/test/social-cmd" && req.method === "POST") {
        let body = "";
        req.on("data", (chunk) => { body += chunk; });
        req.on("end", () => {
          const payload = JSON.parse(body || "{}");
          if (payload.action === "status") {
            res.writeHead(200, { "content-type": "application/json" });
            res.end(JSON.stringify({
              viewer: payload.owner,
              subject: payload.subject,
              blocked: false,
              following: true,
              pair: { ticket: "ticket-1", accepted: true, sender: viewer },
            }));
          } else if (payload.action === "read") {
            res.writeHead(200, { "content-type": "application/json" });
            res.end(JSON.stringify({
              viewer: payload.owner,
              subject: payload.subject,
              ticket: payload.ticket,
              messages: receivedSends.map((s, i) => ({
                id: i + 1,
                sender: s.owner,
                text: s.text,
                created: Date.now(),
              })),
              before: null,
            }));
          } else if (payload.action === "send") {
            receivedSends.push(payload);
            res.writeHead(200, { "content-type": "application/json" });
            res.end(JSON.stringify({
              viewer: payload.owner,
              subject: payload.subject,
              ticket: payload.ticket,
              messages: receivedSends.map((s, i) => ({
                id: i + 1,
                sender: s.owner,
                text: s.text,
                created: Date.now(),
              })),
              before: null,
            }));
          } else {
            res.writeHead(400, { "content-type": "application/json" });
            res.end(JSON.stringify({ error: "unknown action" }));
          }
        });
      } else {
        res.writeHead(404).end();
      }
    },
    (url, req, socket, head, wss) => {
      if (url.pathname !== "/try/community/stream") {
        socket.destroy();
        return;
      }
      wss.handleUpgrade(req, socket, head, (ws) => {
        streamConnections++;
        ws.send(JSON.stringify({ type: "ready" }));
      });
    },
    async ({ origin, wsUrl, browser }) => {
      const target = await browser.call("Target.createTarget", { url: origin + "/test/social.html" });
      const page = await cdpConnect(wsUrl.replace(/\/devtools\/browser\/.*$/, "/devtools/page/" + target.targetId));
      try {
        await page.call("Network.enable");
        await waitFor(() => evalIn(page, "window.__ready === true"), { label: "social panel ready" });
        await waitFor(() => evalIn(page, "Boolean(document.querySelector('textarea[aria-label=\"Direct message\"]'))"), {
          label: "DM composer rendered",
        });

        // Go offline and send a DM; it should queue into localStorage outbox.
        await page.call("Network.emulateNetworkConditions", {
          offline: true,
          latency: 0,
          downloadThroughput: 0,
          uploadThroughput: 0,
        });
        await evalIn(page, `window.dispatchEvent(new Event("offline"));`);
        await evalIn(
          page,
          `(() => {
            const ta = document.querySelector('textarea[aria-label="Direct message"]');
            ta.value = "Hello from offline E2E";
            const btn = [...document.querySelectorAll('button')].find(b => b.textContent === 'Send');
            btn.click();
          })()`,
        );

        const queued = await waitFor(
          () => evalIn(page, `(() => {
            const list = JSON.parse(localStorage.getItem("id.launchpad.outbox.v1") || "[]");
            return list.length === 1 ? list[0] : null;
          })()`),
          { label: "DM queued in outbox" },
        );
        assert.equal(queued.text, "Hello from offline E2E");
        assert.equal(queued.ticket, "ticket-1");
        assert.equal(queued.viewer, viewer);
        assert.equal(queued.subject, subject);
        assert.equal(receivedSends.length, 0);

        const feedback = await evalIn(page, "document.querySelector('.id-dm small[role=\"status\"]')?.textContent");
        assert.match(feedback, /Queued offline/i);

        // Come back online; /try/community/stream ready + online event flush outbox automatically.
        await page.call("Network.emulateNetworkConditions", {
          offline: false,
          latency: 0,
          downloadThroughput: -1,
          uploadThroughput: -1,
        });
        await evalIn(page, `window.dispatchEvent(new Event("online"));`);

        await waitFor(() => receivedSends.length === 1, { label: "outbox flushed to server" });
        assert.equal(receivedSends[0].text, "Hello from offline E2E");
        assert.equal(receivedSends[0].nonce, queued.nonce);
        assert.equal(receivedSends[0].ticket, queued.ticket);

        // Server receipt precedes the browser processing the acknowledgement.
        const drained = await waitFor(
          async () => {
            const value = await evalIn(page, `localStorage.getItem("id.launchpad.outbox.v1")`);
            return value === "[]" ? value : null;
          },
          { label: "outbox drained" },
        );
        assert.equal(drained, "[]");
        assert.equal(receivedSends.length, 1, "A reconnect must not send the DM twice");
        assert.ok(streamConnections >= 1, "Expected private stream connection");
      } finally {
        await page.call("Network.emulateNetworkConditions", {
          offline: false,
          latency: 0,
          downloadThroughput: -1,
          uploadThroughput: -1,
        }).catch(() => {});
        page.close();
      }
    },
  );
});
