// Usage after staging the browser modules, on a Fleet runner with Chromium:
// CHROME_BIN="$(command -v chromium)" node --experimental-transform-types test/reach-relay.mjs --relay
// Exactly one --relay opts into real traffic on the configured public relays.
// The oracle is the chain A-B-C. Only B has two links. An update at C must
// reach A through B. Each beacon bit survives a late join and loss of A.
import assert from "node:assert/strict";
import { randomBytes, randomInt } from "node:crypto";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { once } from "node:events";

if (process.argv.length !== 3 || process.argv[2] !== "--relay") {
  const bad = process.argv[2] === "--relay" ? process.argv[3] : process.argv[2];
  console.error(bad === undefined ? "Missing --relay" : "Unexpected argument " + bad);
  console.error("usage: node --experimental-transform-types test/reach-relay.mjs --relay");
  process.exit(2);
}
const { chromium } = await import("playwright-core");
const { starterResponse } = await import("../src/starter.ts");
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;

// Serve the real staged transport with Launchpad headers. No WebSocket
// server, shared storage, browser channel, world API or Playwright routing.
const home = "/try/reach/";
let wasmLoads = 0;
const assets = {
  async fetch(request) {
    const path = new URL(request.url).pathname;
    if (path === home) {
      return new Response('<!doctype html><title>Aurora Reach relay test</title><script type="module" src="./probe.mjs"></script>',
        { headers: { "content-type": "text/html; charset=utf-8" } });
    }
    if (path === home + "probe.mjs") {
      return new Response('import { mesh } from "./mesh.mjs"; window.startMesh = mesh;');
    }
    if (/^\/try\/(reach\/[a-z0-9-]+\.mjs|player\/club\/iroh-(web\.wasm|web\.mjs|relays\.mjs))$/.test(path)) {
      const bytes = await readFile("built" + path);
      if (path.endsWith(".wasm")) wasmLoads++;
      return new Response(bytes);
    }
    return new Response("", { status: 404 });
  },
};
let origin;
const server = createServer(async (req, res) => {
  try {
    const request = new Request(new URL(req.url, origin), { method: req.method });
    const response = await starterResponse(request, assets);
    res.writeHead(response.status, Object.fromEntries(response.headers));
    res.end(Buffer.from(await response.arrayBuffer()));
  } catch (error) {
    console.error("Staged asset error", error.message);
    res.writeHead(500).end();
  }
});
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
const nodes = [];
const problems = [];
const redact = text => String(text).replace(/ar1\.[a-f0-9.]+/gi, "[ticket]").replace(/[a-f0-9]{32,}/gi, "[endpoint]").slice(0, 300);
let step = "Starting localhost";
async function start(name, invite) {
  step = "Waiting for " + name + " to publish a relay endpoint";
  const page = await browser.newPage({ serviceWorkers: "block" });
  const node = { name, page, wasm: false, worker: false, diagnostics: [], before: wasmLoads };
  nodes.push(node);
  page.on("pageerror", error => problems.push(name + " " + redact(error.message)));
  page.on("console", msg => {
    if (msg.type() === "error" && node.diagnostics.length < 5) node.diagnostics.push(redact(msg.text()));
  });
  page.on("worker", worker => {
    if (worker.url() === origin + home + "iroh.mjs") node.worker = true;
  });
  page.setDefaultTimeout(45000);
  await page.goto(origin + home);
  await page.evaluate(ticket => {
    const test = window.test = { peers: 0, received: [], statuses: [] };
    test.link = window.startMesh({
      invite: ticket,
      onTicket: value => { test.ticket = value; },
      onPeers: count => { test.peers = count; },
      onMessage: value => test.received.push(value),
      onStatus: value => test.statuses.push(value),
    });
  }, invite);
  await page.waitForFunction(() => Boolean(window.test.ticket));
  const ticket = await page.evaluate(() => window.test.ticket);
  assert.ok(/^ar1\.[0-9a-f]{32}\.[0-9a-f]{64}\.[0-4]$/.test(ticket), name + " ticket format");
  node.wasm = wasmLoads > node.before;
  assert.ok(node.worker && node.wasm, name + " must load the actual Iroh worker and WASM");
  return { name, page, ticket };
}

async function peers(...pairs) {
  step = "Waiting for direct peer counts " + pairs.map(([p, n]) => p.name + "=" + n).join(" ");
  await Promise.all(pairs.map(([p, n]) => p.page.waitForFunction(count => window.test.peers === count, n)));
}

async function send(p, value) {
  step = "Sending " + value.t + " from " + p.name;
  assert.equal(await p.page.evaluate(data => window.test.link.send(data), value), true, step);
}

async function received(p, expected) {
  step = "Waiting for " + expected.t + " at " + p.name;
  await p.page.waitForFunction(data => window.test.received.some(message =>
    Object.entries(data).every(([k, v]) => message[k] === v)), expected);
}

try {
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  origin = "http://127.0.0.1:" + server.address().port;
  const z = randomInt(4096);
  const lights = mask => ({ t: "lights", z, mask });
  const a = await start("A");
  const b = await start("B", a.ticket);
  await peers([a, 1], [b, 1]);
  const pose = { t: "pose", id: randomBytes(8).toString("hex"), seq: 1,
    x: (z % 64) * 64 + 8, y: Math.floor(z / 64) * 64 + 8, h: 1, c: 3 };
  await send(a, pose);
  await received(b, pose);
  await send(a, lights(1));
  await received(b, lights(1));

  // C only receives B's invitation, after the first light was lit.
  const c = await start("C", b.ticket);
  assert.equal(new Set([a, b, c].map(p => p.ticket.split(".")[2])).size, 3);
  await peers([a, 1], [b, 2], [c, 1]);
  await received(c, lights(1));
  const ask = { t: "ask", z: (z + 1) % 4096 };
  await send(c, ask);
  await received(a, ask);
  await send(c, lights(2));
  await received(a, lights(3));
  await send(a, lights(4));
  await received(c, lights(7));
  console.log("Live Iroh passed: three isolated Chromium profiles, late join and both directions over two hops");

  // Remove the original listener, then bring a fresh peer to B.
  await a.page.evaluate(() => window.test.link.close());
  await peers([b, 1], [c, 1]);
  await a.page.close();
  await send(c, lights(8));
  await received(b, lights(15));
  const fresh = await start("D", b.ticket);
  await peers([b, 2], [c, 1], [fresh, 1]);
  await received(fresh, lights(15));
  await send(fresh, lights(16));
  await received(c, lights(31));
  assert.deepEqual(problems, []);
  console.log("Live Iroh passed: survivors exchanged updates and a fresh join recovered all five lights");
} catch (error) {
  console.error(step, redact(error.message), problems);
  for (const { name, page, worker, before, diagnostics } of nodes) {
    const state = await page.evaluate(() => ({
      peers: window.test?.peers,
      statuses: window.test?.statuses.slice(-4),
      packets: window.test?.received.map(v => v.t).slice(-8),
    })).catch(() => null);
    console.error(name, { worker, wasm: wasmLoads > before, state: redact(JSON.stringify(state)), diagnostics });
  }
  process.exitCode = 1;
} finally {
  await browser.close();
  server.close();
  server.closeAllConnections();
}
