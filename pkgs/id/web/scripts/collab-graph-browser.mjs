// Fleet acceptance for #32507. Two independent Chromium contexts, one real
// loopback WebSocket per endpoint, and optional native iroh round trips.
// ID_GRAPH_AUTHORITY runs the same editors against GraphDocument and redb.
// With no native binary, the web-only smoke test uses a JS replica. Both
// keep signed metadata off the unmodified MessagePack step wire.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createPrivateKey, createPublicKey, sign as signBytes } from "node:crypto";
import { once } from "node:events";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { descriptor, digest } from "../../../id-explorer/graph/pack.mjs";

const require = createRequire(new URL("../../../id-explorer/package.json", import.meta.url));
const { build } = require("esbuild");
const { chromium } = require("playwright-core");
const { WebSocketServer } = require("ws");
const utf8 = text => new TextEncoder().encode(text);
const hex = bytes => Buffer.from(bytes).toString("hex");
const script = (await build({ entryPoints: [fileURLToPath(new URL("./collab-graph-client.mjs", import.meta.url))],
  bundle: true, write: false, platform: "browser", format: "esm" })).outputFiles[0].contents;

function helper(path) {
  const child = spawn(path, [], { stdio: ["pipe", "pipe", "inherit"] });
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const exited = once(child, "exit");
  // Multiple pages can call the verifier at once. Pair replies with their
  // requests in order, even when one editor is catching up.
  let queue = Promise.resolve();
  function request(input) {
    queue = queue.then(async () => {
      child.stdin.write(JSON.stringify(input) + "\n");
      const row = await lines.next();
      assert.equal(row.done, false, "native helper stopped during " + (input.action ?? "forward"));
      return JSON.parse(row.value);
    });
    return queue;
  }
  return {
    request,
    async forward(sender, frame, doc, session, head) {
      const response = await request({ sender, frame: [...frame], doc, session, head });
      assert.equal(response.sender, sender);
      assert.deepEqual(response.frame, [...frame]);
      return new Uint8Array(response.frame);
    },
    async close() {
      child.stdin.end();
      const timeout = setTimeout(() => child.kill(), 10_000);
      try { assert.deepEqual(await exited, [0, null]); }
      finally { clearTimeout(timeout); }
    },
  };
}

// Match the isolated loopback node in collab_graph_peer.rs. This public
// fixture seed is never an admission credential outside this test.
function fixtureHost() {
  const seed = Buffer.alloc(32, 91);
  const der = Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), seed]);
  return createPrivateKey({ key: der, format: "der", type: "pkcs8" });
}

async function exercise(browsers, peer, native) {
  const server = createServer((request, response) => {
    if (request.url === "/") response.writeHead(200, { "content-type": "text/html" })
      .end('<!doctype html><main></main><script type="module" src="/client.mjs"></script>');
    else if (request.url === "/client.mjs")
      response.writeHead(200, { "content-type": "text/javascript" }).end(script);
    else response.writeHead(404).end();
  });
  const sockets = new WebSocketServer({ server, maxPayload: 1 << 20, perMessageDeflate: false });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const origin = "http://127.0.0.1:" + server.address().port;
  const host = fixtureHost();
  const sign = body => hex(signBytes(null, utf8(JSON.stringify(body)), host));
  const opening = { session: crypto.randomUUID(),
    host: hex(createPublicKey(host).export({ format: "der", type: "spki" }).subarray(-32)),
    initialHead: digest(utf8("origin")).slice(-64), initialVersion: 0 };
  const pm = { content: [{ content: [{ text: "draft", type: "text" }], type: "paragraph" }], type: "doc" };
  const d = { schema: "id.collab.descriptor/v1", origin: opening.initialHead,
    owner: { kind: "namespace", id: digest(utf8("namespace")) }, mode: "rich",
    editor: { schema: "richSchema", build: digest(utf8("editor")) }, classification: "private" };
  const payload = utf8(JSON.stringify(d)), bytes = utf8(JSON.stringify(pm, null, 2));
  const doc = descriptor({ format: "record", hash: digest(payload), kind: "file",
    label: d.schema, size: payload.length, sources: [] });
  const snapshot = { schema: "id.collab.snapshot/v1", doc, classification: "private", head: d.origin,
    parents: [], through: null, snapshot: digest(bytes), bytes: bytes.length, manifest: null };
  const saved = { descriptor: d, snapshot, newVersion: snapshot.snapshot.slice(-64) };
  const authority = digest(utf8("fixture access")), proof = await sign(saved);
  const pages = [], authors = [], log = [], errors = [];
  const nodes = [0, 1].map(() => ({ path: "/" + crypto.randomUUID(), ranges: [], joins: [] }));
  let sequencer = Promise.resolve(), dropEcho = false;
  async function receive(node, ws, data) {
    const sender = nodes.indexOf(node);
    const header = node.header;
    node.header = null;
    const frame = peer ? await peer.forward(sender, data, saved.snapshot.doc, opening.session, opening.initialHead) : data;
    assert.equal(frame[0], 0x94);
    assert.equal(frame[1], 1);
    const signed = { frame: [...frame], header: [...header] };
    let record;
    if (native) {
      const update = await native.request({ action: "accept", sender, ...signed });
      assert.deepEqual(update.signed, signed);
      assert.equal(update.batch.operation, digest(header).slice(-64));
      record = update.batch;
    } else {
      record = JSON.parse(new TextDecoder().decode(header.slice(64)));
      const pub = await crypto.subtle.importKey("raw", Buffer.from(authors[sender], "hex"),
        "Ed25519", false, ["verify"]);
      assert.ok(await crypto.subtle.verify("Ed25519", pub, header.slice(0, 64), header.slice(64)));
    }
    const last = log.at(-1)?.batch, prior = node.tip;
    assert.equal(record.author, authors[sender]);
    assert.equal(record.authorSequence, prior ? prior.authorSequence + 1 : 0);
    assert.equal(record.backlink, prior?.operation ?? null);
    assert.equal(record.authority, authority);
    assert.equal(record.session, opening.session);
    assert.equal(record.host, opening.host);
    assert.equal(record.doc, doc);
    assert.equal(record.sequence, log.length);
    assert.equal(record.previousBatch, last?.operation ?? null);
    assert.equal(record.baseVersion, last ? last.baseVersion + last.steps : 0);
    assert.equal(record.bodyHash, digest(frame).slice(-64));
    assert.equal(record.frameBytes, frame.length);
    const batch = { ...record, operation: digest(header).slice(-64) };
    node.tip = batch;
    log.push({ batch, signed });
    for (const n of nodes) {
      if (n === node && dropEcho) {
        dropEcho = false;
        ws.terminate();
      } else if (n.socket?.readyState === 1 && n.joined) n.socket.send(frame, { binary: true });
    }
  }
  sockets.on("connection", (ws, request) => {
    const node = nodes.find(n => request.url === n.path);
    if (!node || request.headers.origin !== origin) return ws.close();
    node.socket = ws;
    node.joined = false;
    ws.on("message", (data, binary) => {
      sequencer = sequencer.then(async () => {
        assert.ok(binary && node.socket === ws && node.joined);
        await receive(node, ws, new Uint8Array(data));
      }).catch(error => { errors.push(error); ws.terminate(); });
    });
  });
  async function replica(node, action, input) {
    assert.equal(node.socket?.readyState, 1);
    if (action === "join") {
      assert.deepEqual(input.snapshot, snapshot);
      const from = input.through ? input.through.sequence + 1 : 0;
      if (input.through) assert.equal(log[from - 1].batch.operation, input.through.operation);
      const target = { doc, session: opening.session, host: opening.host,
        head: log.at(-1)?.batch.operation ?? opening.initialHead };
      let start = { ...input, start: from, end: log.length };
      if (native) {
        const result = await native.request({ action, sender: nodes.indexOf(node), resume: input, peer: !!peer });
        assert.equal(result.head, target.head);
        assert.deepEqual(result.start.snapshot, snapshot);
        assert.deepEqual(result.start.through, input.through);
        assert.deepEqual([result.start.start, result.start.end], [from, log.length]);
        // Rejoin uses the signed batches read by the native catch-up cursor.
        // Check those against the original packets captured on the wire.
        assert.deepEqual(result.updates, log.slice(from));
        node.replay = new Map(result.updates.map(item => [item.batch.sequence, item]));
        start = result.start;
      }
      node.joins.push([from, start.end]);
      node.joined = true;
      const author = authors[nodes.indexOf(node)];
      return { start, target, signature: await sign({ author, target, start }) };
    }
    assert.ok(node.joined);
    if (action === "reserve") { node.header = new Uint8Array(input); return; }
    if (action === "sign" || action === "verify") {
      assert.ok(native);
      const detail = action === "sign" ? { frame: input } : input;
      return native.request({ ...detail, action, sender: nodes.indexOf(node) });
    }
    if (action === "range") {
      node.ranges.push(input);
      return native ? node.replay.get(input) : log[input];
    }
    assert.equal(action, "evidence");
    const { batch, signed } = log[input];
    return { batch, header: signed.header };
  }

  try {
    if (native) {
      const init = await native.request({ action: "init", saved, opening, pm, authority });
      assert.deepEqual(init.opening, opening);
      assert.equal(init.authors.length, 2);
      authors.push(...init.authors);
    }
    for (const node of nodes) {
      const page = await (await browsers[pages.length].newContext()).newPage();
      pages.push(page);
      page.setDefaultTimeout(12_000);
      page.on("pageerror", error => errors.push(error));
      await page.exposeFunction("replica", (...args) => replica(node, ...args));
      await page.goto(origin);
      await page.waitForFunction(() => !!window.actor);
      if (!native) authors.push(await page.evaluate(() => window.actor));
    }
    assert.notEqual(authors[0], authors[1]);
    for (const [i, page] of pages.entries()) {
      await page.evaluate(input => window.mountGraph(input),
        { opening, saved, pm, proof, authority, authors, nativeAuthor: native ? authors[i] : null, path: nodes[i].path });
    }
    const [a, b] = pages;
    const wait = (page, sequence, status = "live") => page.waitForFunction(([target, expected]) => {
      const now = window.client.read();
      return now.sequence === target && now.status === expected;
    }, [sequence, status]);
    const edit = (page, text) => page.evaluate(text => window.client.edit(text), text);
    const same = async sequence => {
      await Promise.all(pages.map(page => wait(page, sequence)));
      const [x, y] = await Promise.all(pages.map(page => page.evaluate(() => window.client.read())));
      assert.deepEqual(x, y);
      assert.equal(x.pending, false);
      assert.equal(x.pm.content[0].content[0].text, x.body);
      return x.body;
    };
    await edit(a, "a");
    assert.equal(await same(1), "drafta");
    await edit(b, "b");
    assert.equal(await same(2), "draftab");
    await b.evaluate(() => window.client.disconnect());
    await edit(b, "!");
    await edit(a, "c");
    await wait(a, 3);
    await edit(a, "d");
    await wait(a, 4);
    await b.evaluate(() => window.client.connect());
    assert.equal(await same(5), "draftabcd!");
    dropEcho = true;
    await edit(a, "e");
    await wait(b, 6);
    await wait(a, 5, "offline");
    await a.evaluate(() => window.client.connect());
    assert.equal(await same(6), "draftabcd!e");
    assert.deepEqual(nodes[0].ranges, [5]);
    assert.deepEqual(nodes[1].ranges, [2, 3]);
    assert.deepEqual(nodes.map(n => n.joins), [[[0, 0], [5, 6]], [[0, 0], [2, 4]]]);
    for (const n of nodes) n.socket.terminate();
    await Promise.all(pages.map(page => wait(page, 6, "offline")));
    await sequencer;
    assert.equal(log.length, 6);
    if (native) {
      const { batch, signed } = log.at(-1);
      const verify = changed => native.request({ action: "verify", sender: 1, batch, ...signed, ...changed });
      assert.deepEqual(await verify({}), { valid: true });
      assert.deepEqual(await verify({ batch: { ...batch, author: authors[1] } }), { valid: false });
      const flipped = [...signed.frame];
      flipped[flipped.length - 1] ^= 1;
      assert.deepEqual(await verify({ frame: flipped }), { valid: false });
      const reopened = await native.request({ action: "restart" });
      assert.deepEqual(reopened.pm, (await a.evaluate(() => window.client.read())).pm);
      assert.equal(reopened.version, 6);
      assert.deepEqual(reopened.through, { session: opening.session, sequence: 5,
        operation: batch.operation, version: 6 });
    }
    assert.deepEqual(errors, []);
    console.log("Graph editors converged", { transport: peer ? "iroh via WS" : "WS",
      nativeRestart: !!native, operations: log.length, resumed: nodes.map(n => n.ranges), hostLost: true });
  } catch (error) {
    throw errors[0] ?? error;
  } finally {
    for (const page of pages) await page.context().close();
    for (const ws of sockets.clients) ws.terminate();
    sockets.close();
    server.closeAllConnections();
    server.close();
  }
}

const browsers = [];
try {
  for (let i = 0; i < 2; ++i) {
    browsers.push(await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined,
      args: ["--no-proxy-server"] }));
  }
  for (const path of [null, ...[process.env.ID_GRAPH_BROWSER_BRIDGE].filter(Boolean)]) {
    const peer = path ? helper(path) : null;
    const native = process.env.ID_GRAPH_AUTHORITY ? helper(process.env.ID_GRAPH_AUTHORITY) : null;
    try { await exercise(browsers, peer, native); }
    finally { await Promise.all([native?.close(), peer?.close()]); }
  }
} finally {
  await Promise.all(browsers.map(browser => browser.close()));
}
