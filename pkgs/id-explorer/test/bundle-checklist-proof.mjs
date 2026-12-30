// A fresh HTTP/1.1 connection for each response counts real request and
// response headers, including the detached signature. No TLS or CDN additive.
import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer, get } from "node:http";
import test from "node:test";
import { assembleBundle, extractBundle, serveBundle } from "../graph/bundle.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { firstFrame, launch, owned } from "./owned-checklist-fixture.mjs";

function meter() {
  return { requests: 0, sent: 0, received: 0, body: 0 };
}

async function download(base, path, stats) {
  const request = get(base + path, { agent: false, timeout: 10_000 });
  request.once("timeout", () => request.destroy(new Error("Fixture download timed out")));
  const [response] = await once(request, "response");
  assert.equal(response.statusCode, 200);
  const socket = response.socket, parts = [];
  for await (const part of response) parts.push(part);
  const bytes = new Uint8Array(Buffer.concat(parts));
  stats.requests++;
  stats.sent += socket.bytesWritten;
  stats.received += socket.bytesRead;
  stats.body += bytes.length;
  assert.ok(socket.bytesRead > bytes.length);
  return { bytes, headers: response.headers };
}

function rows(pins, store) {
  return pins.map(({ id, args: { ref: object } }) => {
    const { file } = store.get(object);
    assert.equal(descriptor(file), object);
    return { id, object, file, bytes: store.get(file.hash), status: "ok" };
  });
}

test("Checklist boots offline from extracted objects after deleting independently assembled signed bundles", async t => {
  const { resources, bootItems, key, buildSha256 } = await owned();
  const pins = bootItems.filter(item => item.id !== "duplicate");
  const items = pins.map(({ args }) => {
    const { object, file, bytes } = resources.find(r => r.object === args.ref);
    return { object, file, bytes };
  });
  const authorize = ({ object }) => items.some(entry => entry.object === object) ? "public" : false;
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const actor = "id-ci", role = "publisher";
  const signer = { actor, role, issued: Date.now(), key: keys.privateKey };
  const trust = { actor, role, key: keys.publicKey };
  const individual = meter(), origin = new Map();
  for (const item of items) origin.set("/" + item.object, item.bytes);
  let serving;
  const server = createServer((request, response) => {
    const bytes = origin.get(request.url);
    if (!bytes) return response.writeHead(404).end();
    const headers = request.url === "/release" ? serving : { "content-type": "application/octet-stream" };
    response.writeHead(200, { ...headers, "content-length": bytes.length });
    response.end(bytes);
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  const url = "http://127.0.0.1:" + server.address().port;
  const installed = new Map(), baseline = new Map();
  const comparisons = {};
  try {
    // Give the raw per-object case all descriptors in advance. No cost
    // is charged to this baseline for fetching metadata or verification.
    for (const { object, file } of items) {
      const { bytes } = await download(url, "/" + object, individual);
      assert.equal(digest(bytes), file.hash);
      baseline.set(object, { file });
      baseline.set(file.hash, bytes);
    }
    for (const target of ["native", "web"]) {
      const first = await assembleBundle({ items, authorize, target, signer });
      const second = await assembleBundle({ items: structuredClone(items).reverse(), authorize, target, signer });
      assert.equal(first.hash, digest(first.bytes));
      assert.equal(first.hash, second.hash);
      assert.deepEqual(first.bytes, second.bytes);
      assert.equal(descriptor(first.file), first.object);
      const response = await serveBundle({ ...second, trust, authorize });
      assert.equal(response.status, 200);
      serving = Object.fromEntries(response.headers);
      origin.set("/release", new Uint8Array(await response.arrayBuffer()));
      const stats = meter();
      const { bytes, headers } = await download(url, "/release", stats);
      assert.match(headers["cache-control"], /public/);
      assert.equal(headers["x-id-bundle-hash"], first.hash);
      const receipt = JSON.parse(headers["x-id-bundle-receipt"]);
      const store = new Map();
      const { manifest, objects } = await extractBundle({ bytes, hash: first.hash, receipt, trust, authorize, store });
      assert.deepEqual([...objects].sort(), items.map(i => i.object).sort());
      assert.ok(manifest.items.every(r => r.codec === (target === "native" ? "zstd" : "brotli")));
      assert.ok(!store.has(first.hash) && !store.has(first.object));
      assert.ok(stats.requests < individual.requests);
      assert.ok(stats.received < individual.received && stats.body < individual.body);
      assert.ok(stats.sent + stats.received < individual.sent + individual.received);
      comparisons[target] = stats;
      installed.set(target, store);
      origin.delete("/release");
      for (const buffer of [first.bytes, second.bytes, bytes]) buffer.fill(0);
    }
  } finally {
    origin.clear();
    server.close();
    await once(server, "close");
  }
  const expected = await launch(rows(pins, baseline), key, firstFrame);
  assert.ok(expected.results[0].length > 0);
  for (const store of installed.values()) {
    const offline = await launch(rows(pins, store), key, firstFrame);
    assert.deepEqual(offline.results, expected.results);
    assert.equal(offline.metering.bandwidthBytes, 0);
  }
  t.diagnostic(JSON.stringify({ buildSha256, individual, ...comparisons, offlineRuns: installed.size }));
});
