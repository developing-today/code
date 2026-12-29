// Fleet integration. Real browser and Worker, intercepted HTTPS, no live service.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { storeChunkedObject } from "../graph/chunks.mjs";
import { createPullSource, pullResponse } from "../graph/read-pull.mjs";
import { digest } from "../graph/pack.mjs";

const payload = new Uint8Array(384 << 10).fill(83);
payload.fill(105, 256 << 10);
const pieces = new Map(), lengths = [];
const store = {
  putNode(id, file, data) { pieces.set(id, data); },
  getNode: id => pieces.get(id),
  putChunk(id, data) { pieces.set(id, data); lengths.push(data.length); },
  getFragment: (id, offset, count) => pieces.get(id).slice(offset, offset + count),
  getChunk: id => pieces.get(id),
};
const { id: ref, file } = await storeChunkedObject([payload], store, { maxBytes: payload.length });
assert.deepEqual(lengths, [256 << 10, 128 << 10]);
const source = createPullSource({ authorize: id => id === ref, lookup: () => ({ store, file }),
  maxObjectBytes: payload.length });
const bundle = async options => (await build({ ...options, format: "esm", platform: "browser",
  bundle: true, write: false })).outputFiles[0].contents;
const worker = await bundle({ entryPoints: ["player/isolation/worker.mjs"] });
const harness = await bundle({ stdin: { resolveDir: process.cwd(), contents: [
  'export { runIsolated } from "./player/isolation/sandbox.mjs";',
  'export { buildSyntheticRocWasmBytes } from "./test/roc-wasm-fixture.mjs";',
  'export { webPull } from "./graph/read-pull.mjs";',
  'export { digest } from "./graph/pack.mjs";',
].join("\n") } });

const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", error => errors.push(String(error)));
  let attempts = 0, interrupted = 0, offline = false, transferred = 0;
  await page.route("**/*", async route => {
    const url = new URL(route.request().url());
    if (url.origin !== "https://host.test") return route.abort();
    if (url.pathname === "/") return route.fulfill({ contentType: "text/html", body: "<!doctype html>",
      headers: { "content-security-policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'" } });
    if (url.pathname === "/host.mjs" || url.pathname === "/worker.mjs")
      return route.fulfill({ contentType: "text/javascript",
        body: Buffer.from(url.pathname === "/host.mjs" ? harness : worker) });
    if (url.pathname !== "/pull") return route.abort();
    attempts++;
    if (offline) return route.abort();
    const args = url.searchParams;
    if (!interrupted && args.get("kind") === "chunk" && Number(args.get("offset")) > 0) {
      interrupted = Number(args.get("count"));
      return route.abort("connectionreset");
    }
    const answer = await pullResponse(new Request(url), source);
    const body = Buffer.from(await answer.arrayBuffer());
    transferred += body.length;
    return route.fulfill({ status: answer.status, headers: Object.fromEntries(answer.headers), body });
  });
  await page.goto("https://host.test/");
  const online = await page.evaluate(async ({ ref, file }) => {
    const { runIsolated, buildSyntheticRocWasmBytes, webPull, digest } = await import("./host.mjs");
    const text = new TextEncoder();
    const requests = [{ cap: "graph.get", id: "read0", args: { ref, start: 0, end: file.size } }];
    const bytes = buildSyntheticRocWasmBytes({}, { wants: JSON.stringify({ requests }), reuseInput: true });
    const hash = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
      value => value.toString(16).padStart(2, "0")).join("");
    const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const record = JSON.stringify({ schema: "id.roc.admission/v1", app: "fixture", publisher: "probe",
      route: "first-party", approval: hash, buildSha256: hash, expires: Date.now() + 60000,
      abi: "id.roc-web-wasm/v1", libraries: [],
      priv: { askedFor: [{ op: "graph.get", ref }], canAskFor: [], noAdditional: true } });
    const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey, text.encode(record)));
    const input = { bytes, signature, record, seed: 13n, actions: [
      ...Array.from({ length: 9 }, () => ({ op: "effects" })), { op: "records" },
    ] };
    const host = { authority: keys.publicKey, status: () => "active", grants: new Set([ref]),
      budget: { source: "browser-probe", timeMs: 15000, inputBytes: 1 << 20, effects: 32 },
      publicGraph: { policy: "worker-grant-v1", pull: webPull(location.origin + "/pull"),
        resolve: ({ object }) => object === ref ? { visibility: "public", file } : null } };
    const run = await runIsolated(input, host);
    if (!run.ok) throw Error(run.reason);
    const joined = new Uint8Array(file.size);
    let offset = 0;
    for (const entry of run.events) {
      if (entry.offset !== offset) throw Error("noncontiguous read");
      joined.set(entry.bytes, offset);
      offset += entry.bytes.length;
    }
    window.verifyOffline = async () => {
      const replay = await runIsolated({ ...input, replay: run.events }, {
        ...host, publicGraph: { ...host.publicGraph, replayRef: run.journalRef },
      });
      if (!replay.ok) throw Error(replay.reason);
      return { equal: replay.journalRef === run.journalRef &&
        JSON.stringify(run.results) === JSON.stringify(replay.results), bytes: replay.metering.bandwidthBytes };
    };
    return { hash: digest(joined), offset, ...run.metering };
  }, { ref, file });
  assert.equal(online.hash, digest(payload));
  assert.equal(online.offset, payload.length);
  assert.equal(online.verifiedChunks, 2);
  assert.equal(online.effects, 9);
  assert.equal(online.retries, 1);
  assert.equal(online.pulls, attempts);
  assert.equal(online.bandwidthBytes, transferred + interrupted);
  const count = attempts;
  offline = true;
  assert.deepEqual(await page.evaluate(() => window.verifyOffline()), { equal: true, bytes: 0 });
  assert.equal(attempts, count);
  assert.deepEqual(errors, []);
  console.log("PASS Chromium worker, interrupted fetch and offline replay", { attempts, transferred, interrupted,
    payload: payload.length, fuel: online.fuel });
} finally { await browser.close(); }
