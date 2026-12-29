// Only the publisher holds the source and the signing key. The client
// receives the release pin and trust separately from the response.
import assert from "node:assert/strict";
import { once } from "node:events";
import { createServer } from "node:http";
import test from "node:test";
import { RunSession, canonicalRunJson, exportRunJson, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { historicalPlayer } from "../src/historical-play.mjs";
import { loadBootPack, publishBootPack, serveBootPack } from "../graph/boot.mjs";
import { createRunMeter } from "../player/run-metering.mjs";
import { demoMeterScope } from "../player/isolation/release-demo.mjs";
import { createWorker, decode, firstFrame, launch, owned } from "./owned-checklist-fixture.mjs";

test("Checklist starts from cold, partially held, warm and host-supplied objects", async t => {
  const { resources, bootItems, key, wasm } = await owned();
  const [catalog, admission] = resources;
  const { record, signature } = JSON.parse(decode(admission.bytes));
  const variant = demoMeterScope(record);
  const items = [catalog, admission, wasm];
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const signer = { role: "publisher", actor: "build", issued: Date.now(), key: keys.privateKey };
  const trust = { role: signer.role, actor: signer.actor, key: keys.publicKey };
  const authorize = ({ object }) => items.some(item => item.object === object) ? "public" : false;
  const read = hash => items.find(row => row.file.hash === hash)?.bytes;
  const release = { record, signature: new Uint8Array(Buffer.from(signature, "hex")), bytes: wasm.bytes, seed: 13n };
  const host = { authority: key, status: () => "active", createWorker, budget: { timeMs: 15_000 } };
  const published = await publishBootPack({ release, host, signer, authorize, read,
    resolve: id => items.find(row => row.object === id)?.file,
    authorRefs: bootItems.map(row => row.args.ref) });
  assert.equal(published.evidence.metering.outcome, "complete");
  assert.ok(published.evidence.trace.every(row => row.listed && !row.observed));
  assert.equal(published.plan.rows.length, 3);
  const requests = [];
  const server = createServer(async (req, res) => {
    try {
      const ids = new URL(req.url, "http://localhost").searchParams.getAll("id");
      requests.push(ids);
      const response = await serveBootPack(ids, { ...published, variant, read, signer, trust, authorize });
      res.writeHead(200, Object.fromEntries(response.headers));
      res.end(new Uint8Array(await response.arrayBuffer()));
    } catch { res.writeHead(400).end(); }
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => server.close());
  const client = { id: published.id, plan: structuredClone(published.plan), variant, trust, authorize,
    request(ids) {
      const url = new URL("http://127.0.0.1:" + server.address().port);
      for (const id of ids) url.searchParams.append("id", id);
      return fetch(url, { redirect: "error", credentials: "omit" });
    } };
  const meters = new Map(["cold", "warm", "unknown"].map(cache => [cache,
    createRunMeter({ ...variant, cache, source: "owned-batch-proof" })]));
  const store = new Map(), receipts = [];
  let expected;
  async function boot(profile, objects, local) {
    const { startup, transfer } = await loadBootPack({ ...client, store: objects, local });
    const rows = bootItems.map(({ id, args: { ref: object } }) => {
      const { file } = objects.get(object);
      return { id, object, file, bytes: objects.get(file.hash), status: "ok" };
    });
    const result = await launch(rows, key, firstFrame);
    assert.ok(result.results[0].length > 0);
    expected ??= result.results;
    assert.deepEqual(result.results, expected);
    const meter = meters.get(profile) ?? meters.get("unknown");
    assert.ok(meter.observe(result.metering, { ...transfer, startup }));
    receipts.push({ profile, ...transfer, fetchMs: meter.read().receipts.at(-1).fetchMs,
      verifyMs: result.metering.verificationMs, initMs: result.metering.initMs,
      throughSnapshotMs: performance.now() - startup.start });
  }
  await boot("cold", store);
  await boot("warm", store);
  store.delete(catalog.file.hash);
  await boot("partial", store);
  await boot("host", new Map(), read);
  assert.deepEqual(requests, [items.map(i => i.object).sort(), [catalog.object]]);
  assert.deepEqual(receipts.map(r => r.requests), [1, 0, 1, 0]);
  assert.deepEqual(receipts.map(r => r.cacheHits), [0, 3, 2, 3]);
  assert.deepEqual([...meters.values()].map(m => m.read().receipts.length), [1, 1, 2]);
  assert.equal(receipts[0].bootPackBytes, published.bundle.bytes.length);
  assert.ok(receipts[2].bootPackBytes < receipts[0].bootPackBytes);
  for (const row of receipts) t.diagnostic(JSON.stringify(row));

  // The retained first-party bytes came through the signed boot pack.
  // Neither replay nor the new local run has a route back to this server.
  const held = store.get(wasm.file.hash);
  const { buildSha256, abi } = JSON.parse(record);
  assert.equal(sha256HexSync(held), buildSha256);
  const evidence = { appId: "checklist", appVersion: "1", abi, buildSha256,
    revision: "1".repeat(40), validatorSha256: buildSha256,
    releaseSha256: sha256HexSync(canonicalRunJson(published.plan)) };
  const module = await WebAssembly.compile(held);
  const guest = await WebWasmApp.fromModule(module, 13n, evidence);
  const old = new RunSession({ ...evidence, guest, seed: 13n });
  old.start();
  old.input("add m1 Milk");
  old.end();
  const original = exportRunJson(old.exportBundle());
  const player = historicalPlayer({ archive: [{ evidence, module }],
    local: ({ release }) => release.releaseSha256 === evidence.releaseSha256 && "active" });
  const proof = await player.exact(original);
  assert.equal(proof.status, "exact", proof.reason);
  const fresh = await player.play(original, 13n);
  await fresh.input("add m1 Milk");
  await fresh.input("check m1");
  const result = await fresh.end();
  const checked = await player.exact(result.transcript);
  assert.equal(checked.status, "exact");
  assert.notEqual(proof.finalStateHash, checked.finalStateHash);
  assert.equal(requests.length, 2);
  t.diagnostic(JSON.stringify({ buildSha256, historical: checked.status, newRequests: 0 }));

  if (process.env.ID_HISTORICAL_BROWSER === "1") {
    const { build } = await import("esbuild");
    const { chromium } = await import("playwright-core");
    const js = await build({ entryPoints: [new URL("../src/historical-play.mjs", import.meta.url).pathname],
      platform: "browser", format: "iife", globalName: "Historical", bundle: true, write: false });
    const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
    t.after(() => browser.close());
    const page = await browser.newPage({ offline: true, serviceWorkers: "block" });
    const network = [];
    page.on("request", request => network.push(request.method()));
    await page.addScriptTag({ content: js.outputFiles[0].text });
    const states = await page.evaluate(async ({ original, bytes, evidence }) => {
      const module = await WebAssembly.compile(Uint8Array.fromBase64(bytes));
      const player = Historical.historicalPlayer({ archive: [{ evidence, module }],
        local: ({ release }) => release.releaseSha256 === evidence.releaseSha256 && "active" });
      const old = await player.exact(original);
      const fresh = await player.play(original, 13n);
      await fresh.input("add m1 Milk");
      await fresh.input("check m1");
      const { transcript } = await fresh.end();
      return [old, await player.exact(transcript)];
    }, { original, bytes: Buffer.from(held).toString("base64"), evidence });
    assert.deepEqual(states, [proof, checked]);
    assert.deepEqual(network, []);
    t.diagnostic("Offline Chromium reproduced both native Checklist state hashes with zero requests.");
  }
});
