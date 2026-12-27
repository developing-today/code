// Native acceptance only. Load the actual built entry point, leave binary
// and control traffic entirely on the two browser WebSockets and bind each
// browser to exactly one local identity for the lifetime of the test.
import assert from "node:assert/strict";
import { once } from "node:events";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { graphFixture, helper } from "./collab-graph-fixture.mjs";

const require = createRequire(new URL("../../../id-explorer/package.json", import.meta.url));
const { build } = require("esbuild");
const { chromium } = require("playwright-core");
const dist = new URL("../dist/", import.meta.url);
const manifest = JSON.parse(await readFile(new URL("manifest.json", dist), "utf8"));
const app = await readFile(new URL(manifest["main.js"], dist));
const styles = await readFile(new URL(manifest["styles.css"], dist));
const graph = (await build({ entryPoints: [fileURLToPath(new URL("../../../id-explorer/graph/pack.mjs", import.meta.url))],
  bundle: true, write: false, platform: "browser", format: "iife", globalName: "pack" })).outputFiles[0].contents;

async function mount({ saved, pm, opening, proof, author }) {
  const unhex = value => Uint8Array.from(value.match(/../g), s => parseInt(s, 16));
  const hostKey = await crypto.subtle.importKey("raw", unhex(opening.host), "Ed25519", false, ["verify"]);
  const controller = new AbortController();
  window.withdraw = () => controller.abort();
  let active;
  const host = {
    enabled: true, author, build: saved.descriptor.editor.build,
    digest: window.pack.digest, descriptor: window.pack.descriptor,
    verifySnapshot(value) {
      return crypto.subtle.verify("Ed25519", hostKey, unhex(proof), new TextEncoder().encode(JSON.stringify(value)));
    },
    current: t => !!active && ["doc", "host", "session", "head"].every(k => active[k] === t[k]),
    async verifyJoin(target) { return host.current(target); },
    async sign({ frame }) {
      return new Uint8Array((await window.signFrame([...frame])).header);
    },
    async verifySigned({ batch, signed }) {
      // Drop one acknowledgement before the author's replica observes it.
      if (window.loseEcho && batch.author === author) {
        window.loseEcho = false;
        window.client.disconnect();
        return false;
      }
      const reply = await window.verifyFrame(batch, [...signed.frame], [...signed.header]);
      return reply.valid;
    },
    async checkpoint() { throw Error("Unexpected checkpoint"); },
    async create() { throw Error("Unexpected create"); },
  };
  window.client = await window.openIdGraph({ saved, pm, opening, host, signal: controller.signal, async connect() {
    const pair = await window.connectReplica();
    active = pair.target;
    return pair;
  } });
  window.original = document.querySelector(".ProseMirror");
  if (!window.original || window.idApp) throw Error("wrong application surface");
}

async function exercise(browsers, peer) {
  const requests = [];
  const http = createServer((req, res) => {
    if (req.url === "/") res.writeHead(200, { "content-type": "text/html",
      "content-security-policy": "default-src 'self'; connect-src ws://127.0.0.1:*; img-src 'none'; style-src 'self' 'unsafe-inline'" })
      .end('<!doctype html><link rel="stylesheet" href="/app.css"><body><main data-id-graph-editor></main>' +
        '<script src="/pack.js"></script><script type="module" src="/app.js"></script>');
    else if (req.url === "/app.js") res.writeHead(200, { "content-type": "text/javascript" }).end(app);
    else if (req.url === "/pack.js") res.writeHead(200, { "content-type": "text/javascript" }).end(graph);
    else if (req.url === "/app.css") res.writeHead(200, { "content-type": "text/css" }).end(styles);
    else {
      if (req.url !== "/favicon.ico") requests.push(req.method);
      res.writeHead(404).end();
    }
  });
  http.listen(0, "127.0.0.1");
  await once(http, "listening");
  const origin = "http://127.0.0.1:" + http.address().port;
  // Optional Worker acceptance uses the authenticated front door for
  // both upgrades. The iroh run always remains independent of it.
  const hosted = !peer && process.env.ID_GRAPH_HOSTED === "1"
    ? await (await import("../../hosted-worker/smoke/graph-session.mjs")).hostedReplica(origin)
    : null;
  const native = helper(process.env.ID_GRAPH_AUTHORITY, ["--serve"]);
  const pages = [];
  const joins = [[], []], ranges = [[], []], errors = [];
  let stale = false, completed = false;
  let race = false;
  const arrivals = new Set();
  const signed = Promise.withResolvers();
  try {
    const { saved, pm, opening, proof, authority } = await graphFixture();
    const init = await native.request({ action: "init", saved, pm, opening, authority, peer, origin });
    assert.deepEqual(init.opening, opening);
    assert.equal(new Set(init.authors).size, 2);
    for (const [sender, browser] of browsers.entries()) {
      const page = await browser.newPage();
      pages.push(page);
      page.setDefaultTimeout(15_000);
      page.on("pageerror", e => errors.push(e.name));
      page.on("websocket", socket => socket.on("framereceived", ({ payload }) => {
        if (typeof payload !== "string" || !payload) return;
        const msg = JSON.parse(payload);
        if (msg.type === "start") joins[sender].push([msg.start.start, msg.start.end]);
        if (msg.type === "page" && msg.page) {
          for (const update of msg.page.batches) ranges[sender].push(update.batch.sequence);
        }
      }));
      await page.exposeFunction("connectReplica", async () => {
        const pair = await native.request({ action: "connect", sender, stale });
        return hosted ? hosted.issue(sender, pair) : pair;
      });
      await page.exposeFunction("signFrame", async frame => {
        const reply = await native.request({ action: "sign", sender, frame });
        // Hold the signed proposals until both independent nodes have
        // prepared the same version. No client sees the winner in advance.
        if (race && !arrivals.has(sender)) {
          arrivals.add(sender);
          if (arrivals.size === 2) signed.resolve();
          await signed.promise;
        }
        return reply;
      });
      await page.exposeFunction("verifyFrame", (batch, frame, header) =>
        native.request({ action: "verify", sender, batch, frame, header }));
      await page.goto(origin);
      await page.waitForFunction(() => typeof window.openIdGraph === "function");
      await page.evaluate(mount, { saved, pm, opening, proof, author: init.authors[sender] });
    }
    const [a, b] = pages;
    const edit = async (page, text) => {
      await page.locator(".ProseMirror").focus();
      await page.keyboard.press("Control+End");
      await page.keyboard.insertText(text);
    };
    const wait = (page, sequence, status = "Live") => page.waitForFunction(([sequence, status]) =>
      window.original === document.querySelector(".ProseMirror") &&
      document.querySelector("output").textContent.startsWith(status) &&
      (window.client.read().through?.sequence ?? -1) + 1 === sequence, [sequence, status]);
    const converge = async (sequence, expected) => {
      await Promise.all(pages.map(page => wait(page, sequence)));
      const states = await Promise.all(pages.map(page => page.evaluate(() => ({
        ...window.client.read(), text: window.original.textContent,
      }))));
      assert.deepEqual(states[0], states[1]);
      if (typeof expected === "string") assert.equal(states[0].text, expected);
      else assert.match(states[0].text, expected);
      assert.equal(states[0].pm.content[0].content[0].text, states[0].text);
      return states[0];
    };
    await edit(a, "a");
    await converge(1, "drafta");
    await edit(b, "b");
    await converge(2, "draftab");
    await b.evaluate(() => window.client.disconnect());
    await wait(b, 2, "Offline");
    await edit(b, "!");
    await wait(b, 2, "Offline · Unsynced");
    await edit(a, "c");
    await wait(a, 3);
    await edit(a, "d");
    await wait(a, 4);
    const rejoin = page => page.getByRole("button", { name: "Rejoin" }).click();
    stale = true;
    await rejoin(b);
    await wait(b, 2, "Offline · Unsynced");
    assert.deepEqual(joins[1], [[0, 0]]);
    assert.deepEqual(ranges[1], []);
    stale = false;
    await rejoin(b);
    await converge(5, "draftabcd!");
    await a.evaluate(() => { window.loseEcho = true; });
    await edit(a, "e");
    await wait(b, 6);
    await wait(a, 5, "Offline");
    await rejoin(a);
    await converge(6, "draftabcd!e");
    race = true;
    await Promise.all([edit(a, "x"), edit(b, "y")]);
    const final = await converge(8, /^draftabcd!e(xy|yx)$/);
    assert.equal(arrivals.size, 2);
    assert.deepEqual(joins, [[[0, 0], [5, 6]], [[0, 0], [2, 4]]]);
    assert.deepEqual(ranges, [[5], [2, 3]]);
    const reopened = await native.request({ action: "restart" });
    await Promise.all(pages.map(page => wait(page, 8, "Offline")));
    assert.deepEqual(reopened.pm, final.pm);
    assert.deepEqual(reopened.through, final.through);
    assert.equal(reopened.version, final.version);
    for (const page of pages) {
      await page.evaluate(() => window.withdraw());
      assert.equal(await page.locator("main").textContent(), "");
    }
    assert.deepEqual(errors, []);
    assert.deepEqual(requests, []);
    hosted?.check();
    completed = true;
    console.log("ID app editors converged", { carrier: peer ? "iroh" : "WS",
      joins, ranges, staleRefused: true, concurrent: arrivals.size, reopened: reopened.version, revoked: true });
  } finally {
    for (const page of pages) await page.context().close();
    hosted?.close();
    http.closeAllConnections();
    http.close();
    await native.close().catch(e => { if (completed) throw e; });
  }
}

assert.ok(process.env.ID_GRAPH_AUTHORITY, "set ID_GRAPH_AUTHORITY to the native example binary");
const browsers = [];
try {
  for (let i = 0; i < 2; i++) browsers.push(await chromium.launch({
    executablePath: process.env.CHROME_BIN || undefined, args: ["--no-proxy-server"],
  }));
  for (const peer of [false, true]) await exercise(browsers, peer);
} finally {
  await Promise.all(browsers.map(browser => browser.close()));
}
