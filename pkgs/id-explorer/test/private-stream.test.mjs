import assert from "node:assert/strict";
import { setTimeout as pause } from "node:timers/promises";
import test from "node:test";
import { pairRelayPath, routePairRelay } from "../src/pair-relay.mjs";
import { privateStreamPath, routePrivateStream } from "../src/private-stream.mjs";
import { peerMode } from "../player/club/peers.mjs";
import { worker as startWorker, signIn, ok, origin } from "./launchpad-fixture.mjs";
import { build } from "esbuild";
import { createRequire } from "node:module";
import { readFileSync } from "node:fs";

const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");

async function workerWithAssets(t) {
  const { outputFiles } = await build({
    entryPoints: ["src/public.ts"], format: "esm", bundle: true,
    write: false, external: ["cloudflare:*", "node:*"],
  });
  const storeHtml = readFileSync(new URL("../store/index.html", import.meta.url), "utf8");
  const swJs = readFileSync(new URL("../store/sw.js", import.meta.url), "utf8");
  const manifestJson = readFileSync(new URL("../store/manifest.webmanifest", import.meta.url), "utf8");
  const options = {
    cf: {},
    workers: [{
      name: "launchpad",
      modules: [{ type: "ESModule", path: "public.mjs", contents: outputFiles[0].text }],
      compatibilityDate: "2026-10-01",
      compatibilityFlags: ["nodejs_compat"],
      durableObjects: { STORE: { className: "PublicLaunchpad", useSQLite: true } },
      serviceBindings: {
        STARTER(req) {
          const p = new URL(req.url).pathname;
          if (p === "/try/store/sw.js") return new Response(swJs, { headers: { "content-type": "text/plain" } });
          if (p === "/try/store/manifest.webmanifest") return new Response(manifestJson, { headers: { "content-type": "application/json" } });
          if (p === "/try/store/") return new Response(storeHtml, { headers: { "content-type": "text/html" } });
          return new Response('<html><head><meta charset="utf-8"></head><body></body></html>', {
            headers: { "content-type": "text/html" },
          });
        },
      },
      d1Databases: { GRAPH: "graph-test" },
      r2Buckets: ["PACKAGES", "GRAPH_BLOBS"],
    }],
  };
  const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => mf.dispose());
  return mf;
}

async function until(condition, label) {
  for (let i = 0; i < 400; i++) {
    if (condition()) return;
    await pause(10);
  }
  assert.fail("Timeout waiting for " + label);
}

test("private stream admission requires GET, WebSocket upgrade, same origin, and valid session cookie", async () => {
  const actorId = "u-" + "1".repeat(64);
  let profileReply = () => Response.json({ id: actorId });
  const calls = [];
  const store = {
    idFromName: (n) => n,
    get: (id) => ({
      fetch: async (urlOrReq, init) => {
        const reqUrl = typeof urlOrReq === "string" ? urlOrReq : urlOrReq.url;
        calls.push({ id, url: reqUrl, init });
        if (id === "catalog" && reqUrl.endsWith("/try/player/profile")) {
          return profileReply();
        }
        return { id, url: reqUrl, init };
      },
    }),
  };
  const base = origin + privateStreamPath;
  const goodHeaders = { Origin: origin, Upgrade: "websocket", Cookie: "__Host-launchpad=" + "a".repeat(64) };
  assert.equal((await routePrivateStream(new Request(base, { method: "POST", headers: goodHeaders }), store)).status, 405);
  assert.equal((await routePrivateStream(new Request(base, { headers: { Origin: origin, Cookie: goodHeaders.Cookie } }), store)).status, 426);
  assert.equal((await routePrivateStream(new Request(base, { headers: { ...goodHeaders, Origin: "https://other.test" } }), store)).status, 403);
  assert.equal((await routePrivateStream(new Request(base + "?x=1", { headers: goodHeaders }), store)).status, 400);
  assert.equal((await routePrivateStream(new Request(base, { headers: { Origin: origin, Upgrade: "websocket" } }), store)).status, 401);
  assert.equal(calls.length, 0);

  // Guest/null profile must be refused before reaching any actor shard.
  profileReply = () => Response.json({ id: null });
  assert.equal((await routePrivateStream(new Request(base, { headers: goodHeaders }), store)).status, 401);
  assert.ok(!calls.some((c) => c.id.startsWith("private-stream:v1:")));

  // Authenticated actor is forwarded to its dedicated shard with cookies/Authorization stripped.
  calls.length = 0;
  profileReply = () => Response.json({ id: actorId });
  const forwarded = await routePrivateStream(new Request(base, { headers: { ...goodHeaders, Authorization: "Bearer secret" } }), store);
  assert.equal(forwarded.id, "private-stream:v1:" + actorId);
  assert.equal(forwarded.init.headers.Authorization, undefined);
  assert.equal(forwarded.init.headers.Cookie, undefined);
  assert.equal(forwarded.init.headers["X-Private-Actor"], actorId);
});

test("pair relay validates room codes, admits two seats, relays frames, and rejects a third", async (t) => {
  assert.equal(peerMode("c1.chess." + "a".repeat(32)), "relay");
  assert.equal(peerMode("c1.chess.bad"), null);
  const store = { idFromName: (n) => n, get: (id) => ({ fetch: () => new Response(null, { status: 204 }) }) };
  assert.equal(routePairRelay(new Request(origin + pairRelayPath + "?room=bad", {
    headers: { Origin: origin, Upgrade: "websocket" },
  }), store).status, 400);

  const mf = await startWorker(t);
  const room = "f".repeat(32);
  const connectSeat = async () => {
    const res = await mf.dispatchFetch(origin + pairRelayPath + "?room=" + room, {
      headers: { Origin: origin, Upgrade: "websocket" },
    });
    if (res.status !== 101) return res;
    const ws = res.webSocket;
    const frames = [];
    ws.addEventListener("message", (e) => frames.push(JSON.parse(e.data)));
    ws.addEventListener("close", () => { ws.__closed = true; });
    ws.accept();
    return { ws, frames };
  };

  const seat1 = await connectSeat();
  await until(() => seat1.frames.some((m) => m.type === "seat"), "seat 1");
  assert.equal(seat1.frames[0].seat, 1);

  const seat2 = await connectSeat();
  await until(() => seat2.frames.some((m) => m.type === "open") && seat1.frames.some((m) => m.type === "open"), "both open");
  assert.equal(seat2.frames[0].seat, 2);

  const third = await connectSeat();
  assert.equal(third.status, 409);

  seat1.ws.send(JSON.stringify({ type: "data", line: '{"t":"hello"}' }));
  await until(() => seat2.frames.some((m) => m.type === "data"), "relayed frame");
  assert.equal(seat2.frames.find((m) => m.type === "data").line, '{"t":"hello"}');

  seat1.ws.close(1000, "done");
  await until(() => seat2.ws.__closed, "peer disconnect");
});

test("private stream delivers live DM, circle, and page updates to affected sessions", async (t) => {
  const mf = await startWorker(t);
  const alice = await signIn(mf);
  const bob = await signIn(mf);

  const openStream = async (cookie) => {
    const res = await mf.dispatchFetch(origin + privateStreamPath, {
      headers: { Origin: origin, Upgrade: "websocket", Cookie: cookie },
    });
    assert.equal(res.status, 101);
    const ws = res.webSocket;
    const msgs = [];
    ws.addEventListener("message", (e) => msgs.push(JSON.parse(e.data)));
    ws.accept();
    await until(() => msgs.length >= 1, "ready frame");
    return { ws, msgs };
  };

  const unauth = await mf.dispatchFetch(origin + privateStreamPath, {
    headers: { Origin: origin, Upgrade: "websocket" },
  });
  assert.equal(unauth.status, 401);

  const sAlice = await openStream(alice.cookie);
  const sBob = await openStream(bob.cookie);
  t.after(() => { try { sAlice.ws.close(); sBob.ws.close(); } catch {} });
  assert.equal(sAlice.msgs[0].actor, alice.actor);
  assert.equal(sBob.msgs[0].actor, bob.actor);

  const post = (path, account, body) => ok(mf.dispatchFetch(origin + path, {
    method: "POST",
    headers: {
      Origin: origin,
      Cookie: account.cookie,
      "Content-Type": "application/json",
      "Content-Length": String(Buffer.byteLength(JSON.stringify(body))),
    },
    body: JSON.stringify(body),
  })).then((r) => r.json());

  // Friend invite -> live notification
  const inv = await post("/try/community/profiles", alice, {
    op: "social", owner: alice.actor, action: "invite", subject: bob.actor,
  });
  await until(() => sBob.msgs.some((m) => m.type === "social" && m.action === "invite"), "bob invite notice");

  await post("/try/community/profiles", bob, {
    op: "social", owner: bob.actor, action: "accept", subject: alice.actor, ticket: inv.pair.ticket,
  });
  await until(() => sAlice.msgs.some((m) => m.type === "social" && m.action === "accept"), "alice accept notice");

  await post("/try/community/profiles", alice, {
    op: "social", owner: alice.actor, action: "send", subject: bob.actor,
    ticket: inv.pair.ticket, text: "hi bob!", nonce: crypto.randomUUID(),
  });
  await until(() => sBob.msgs.some((m) => m.type === "social" && m.action === "send"), "bob dm send notice");

  // Circles live notification (register bob first via list)
  await ok(mf.dispatchFetch(origin + "/try/community/circles", { headers: { Cookie: bob.cookie } }));
  const { id: circle } = await post("/try/community/circles", alice, { op: "create", viewer: alice.actor, name: "Crew" });
  await post("/try/community/circles", alice, { op: "add", viewer: alice.actor, circle, member: bob.actor });
  await post("/try/community/circles", alice, {
    op: "post", viewer: alice.actor, circle, text: "Live circle update", nonce: crypto.randomUUID(),
  });
  await until(() => sBob.msgs.some((m) => m.type === "circle" && m.circle === circle && m.op === "post"), "bob circle notice");

  // Pages live notification
  const { page } = await post("/try/pages/api", alice, {
    actor: alice.actor, op: "create", title: "Live Doc", scope: "personal", write: "owner", writers: [bob.actor],
  });
  await post("/try/pages/api", bob, {
    actor: bob.actor, op: "sync", id: page.id, version: 0, client: "c".repeat(32),
    steps: [{ stepType: "replace", from: 1, to: 1, slice: { content: [{ type: "text", text: "Hello" }] } }],
  });
  await until(() => sAlice.msgs.some((m) => m.type === "page" && m.page === page.id && m.op === "sync"), "alice page sync notice");

  // External edge requests must never reach internal private-stream endpoints.
  const directInternal = await mf.dispatchFetch(origin + "/internal/private-stream/notify", {
    method: "POST",
    headers: { Origin: origin, "Content-Type": "application/json", "X-Private-Actor": alice.actor },
    body: JSON.stringify({ type: "spoof" }),
  });
  assert.notEqual(directInternal.status, 204);

  // Per-actor shard caps at 16 concurrent sockets without affecting other actors.
  const extraSockets = [sAlice.ws];
  t.after(() => { for (const ws of extraSockets) { try { ws.close(); } catch {} } });
  for (let i = 1; i < 16; i++) {
    const s = await openStream(alice.cookie);
    extraSockets.push(s.ws);
  }
  const seventeenth = await mf.dispatchFetch(origin + privateStreamPath, {
    headers: { Origin: origin, Upgrade: "websocket", Cookie: alice.cookie },
  });
  assert.equal(seventeenth.status, 429);

  // Bob's separate per-actor shard remains unaffected and can still open tabs.
  const bobSecond = await openStream(bob.cookie);
  extraSockets.push(bobSecond.ws);
  assert.equal(bobSecond.msgs[0].actor, bob.actor);
});

test("public worker sets SW/manifest/asset headers, store CSP directives, and palette script", async (t) => {
  const mf = await workerWithAssets(t);
  const sw = await mf.dispatchFetch(origin + "/try/store/sw.js");
  assert.equal(sw.status, 200);
  assert.equal(sw.headers.get("service-worker-allowed"), "/try/");
  assert.match(sw.headers.get("cache-control"), /no-cache/);

  const manifest = await mf.dispatchFetch(origin + "/try/store/manifest.webmanifest");
  assert.equal(manifest.status, 200);
  assert.equal(manifest.headers.get("content-type"), "application/manifest+json");
  assert.match(manifest.headers.get("cache-control"), /public, max-age=300/);

  const store = await mf.dispatchFetch(origin + "/try/store/");
  const csp = store.headers.get("content-security-policy");
  assert.match(csp, /worker-src 'self'/);
  assert.match(csp, /manifest-src 'self'/);
  assert.match(csp, /wss:\/\/id\.test\/try\/community\/stream/);
  const html = await store.text();
  assert.match(html, /\/try\/store\/manifest\.webmanifest/);
  assert.match(html, /\/try\/community\/palette\.mjs/);
  assert.match(html, /\/try\/community\/palette\.css/);

  const player = await mf.dispatchFetch(origin + "/try/player/?app=cairn");
  const playerCsp = player.headers.get("content-security-policy");
  assert.match(playerCsp, /wss:\/\/id\.test\/try\/pair\/ws/);
  assert.match(playerCsp, /wss:\/\/id\.test\/try\/community\/stream/);
});
