// Fleet integration using a catalog-pinned Checklist, a test authority
// and a real signed SQLite namespace. No live credentials or endpoints.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { serveBootPack } from "../graph/boot.mjs";
import { prepareBootRelease } from "../src/release-boot.mjs";
import { owned } from "./owned-checklist-fixture.mjs";
import { key, setup } from "./release-fixture.mjs";

const bundle = async options => Buffer.from((await build({ ...options, write: false, bundle: true,
  platform: "browser", format: "esm", external: ["node:zlib"] })).outputFiles[0].contents);
const exportKey = async key => [...new Uint8Array(await crypto.subtle.exportKey("raw", key))];

test("the signed cold boot listing measures a real offline demo and a warm reopening", async t => {
  const { wasm: module, buildSha256 } = await owned();
  // Only authorized lengths from the owned build. The raw module is
  // delivered via the signed pack, never an extra browser test channel.
  const sourceLengths = await Promise.all(["web/main.roc", "core/main.roc", "core/App.roc"]
    .map(async name => (await readFile("../id/apps/checklist/" + name)).byteLength));
  const { host, status, wasm, payload, publish, graph, query } = await setup(t, "reviewed", false, {
    bytes: module.bytes, actions: [{ op: "input", text: "add a Milk", participant: 1 },
      { op: "touch", text: "check a", participant: 1 }],
  });
  const keys = await key();
  const signer = { actor: "publisher", role: "publisher", key: keys.privateKey, issued: Date.now() };
  const trust = { actor: signer.actor, role: signer.role, key: keys.publicKey };
  const read = hash => [...graph.values()].find(row => row.file.hash === hash)?.bytes;
  const authorize = () => "public";
  const pack = await prepareBootRelease({ ...payload, host, signer, read, authorize,
    resolve: id => graph.get(id)?.file, release: { ...status.packet, bytes: wasm.bytes } });
  const binding = await publish(pack.manifest);
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 390, height: 800 }, hasTouch: true });
  const decoder = await readFile("graph/brotli/target/wasm32-unknown-unknown/release/id_brotli_decoder.wasm");
  const pin = createHash("sha256").update(decoder).digest("hex");
  const scripts = new Map([
    ["/worker.mjs", await bundle({ entryPoints: ["player/isolation/worker.mjs"] })],
    ["/host.mjs", await bundle({ stdin: { resolveDir: process.cwd(), contents: [
      'export { showSourceListing } from "./player/isolation/source-listing.mjs";',
      'export { bootReader } from "./src/release-boot.mjs";',
      'export { createBrotliDecoder } from "./graph/brotli-decoder.mjs";',
    ].join("\n") } })],
  ]);
  const downloads = [], errors = [];
  page.on("pageerror", error => errors.push(String(error)));
  await page.route("**/*", async route => {
    const url = new URL(route.request().url());
    if (url.origin !== "https://boot.test") return route.abort();
    if (url.pathname === "/") return route.fulfill({ contentType: "text/html",
      body: "<!doctype html><main></main>" });
    if (scripts.has(url.pathname)) return route.fulfill({ contentType: "text/javascript",
      body: scripts.get(url.pathname) });
    if (url.pathname === "/decoder") return route.fulfill({ contentType: "application/wasm", body: decoder });
    if (url.pathname !== "/pack") return route.abort();
    const ids = url.searchParams.getAll("id");
    downloads.push(ids);
    const response = await serveBootPack(ids, { ...pack, variant: pack.plan.variant, read, signer, trust, authorize });
    return route.fulfill({ headers: Object.fromEntries(response.headers), body: Buffer.from(await response.arrayBuffer()) });
  });
  await page.goto("https://boot.test/");
  await page.evaluate(async data => {
    const { showSourceListing, bootReader, createBrotliDecoder } = await import("./host.mjs");
    const { query, binding, plan, home, manifest, record, pin } = data;
    const importKey = bytes => crypto.subtle.importKey("raw", new Uint8Array(bytes), "Ed25519", false, ["verify"]);
    const authority = await importKey(data.admission), issuer = await importKey(data.issuer);
    const decodeBrotli = await createBrotliDecoder(new Uint8Array(await (await fetch("/decoder")).arrayBuffer()), pin);
    const store = new Map(), samples = window.samples = [];
    window.sessions = [];
    const options = { store, plan, decodeBrotli, trust: { actor: "publisher", role: "publisher", key: issuer },
      authorize: () => "public",
      request(ids) {
        const url = new URL("/pack", location.href);
        ids.forEach(id => url.searchParams.append("id", id));
        return fetch(url, { credentials: "omit", redirect: "error" });
      } };
    window.mount = () => showSourceListing(document.querySelector("main"), query, {
      authority, home, releaseSignal: new AbortController().signal, ceiling: () => "public", status: () => "active",
      resolve: () => binding, current: projection => projection.binding === binding.id,
      catalog: { published: () => true, watchPublication: () => () => {} },
      budget: { timeMs: 15000, source: "owned-boot" },
      admission: () => ({ record, signature: new Uint8Array(data.signature) }),
      read: id => id === manifest.id ? { file: manifest.file, bytes: new Uint8Array(manifest.bytes) } : null,
      openBoot: bootReader(() => options, row => samples.push(row)),
      releaseSourceLengths: identity => identity.buildSha256 === data.buildSha256 ? data.sourceLengths : undefined,
      observeReleaseSession: row => window.sessions.push(row),
      createWorker: () => new Worker("/worker.mjs", { type: "module" }),
    });
  }, { query, binding, buildSha256, sourceLengths, home: host.home, plan: pack.plan, pin, manifest: { ...pack.manifest, bytes: [...pack.manifest.bytes] },
    admission: await exportKey(host.authority), issuer: await exportKey(trust.key),
    record: status.packet.record, signature: [...status.packet.signature] });
  for (const kind of ["cold", "warm"]) {
    await page.evaluate(async () => { await window.mount(); });
    const listing = page.locator("main");
    assert.ok((await listing.innerText()).includes(pack.bundle.bytes.length.toLocaleString("en-US") +
      " bytes for the cold boot pack"), await listing.innerText());
    await page.getByRole("button", { name: "Verify demo 1" }).tap();
    await page.getByText("Verified demo", { exact: true }).waitFor({ timeout: 30000 });
    assert.match(await listing.innerText(), /Replayed 2 inputs offline/);
    const report = await page.evaluate(() => window.samples.at(-1));
    assert.equal(report.requests, Number(kind === "cold"));
    assert.equal(report.cacheHits, kind === "cold" ? 0 : 2);
    assert.equal(report.bootPackBytes, kind === "cold" ? pack.bundle.bytes.length : 0);
    await page.waitForFunction(cache => window.sessions.at(-1)?.cache === cache, kind, { timeout: 10000 });
    const session = await page.evaluate(() => window.sessions.at(-1));
    assert.equal(session.buildSha256, buildSha256);
    assert.equal(session.variantHash, pack.plan.variant.variantHash);
    assert.equal(session.sizes.compiledBytes, module.bytes.length);
    assert.equal(session.sizes.sourceBytes, sourceLengths.reduce((a,b)=>a+b));
    assert.equal(session.sizes.sourceFiles, 3);
    assert.ok(session.sizes.gzipBytes > 0);
    assert.equal(session.transfer.requests, report.requests);
    assert.equal(session.transfer.cacheHits, report.cacheHits);
    assert.equal(session.transfer.bootPackBytes, report.bootPackBytes);
    assert.equal(session.transfer.transferredBytes, report.bootPackBytes);
    assert.equal(session.demo.steps, 2);
    assert.equal(session.demo.graphBytes, 0);
    assert.equal(session.demo.graphPulls, 0);
    assert.ok(session.startup.firstViewMs >= 0);
    assert.equal(session.startup.fetchMs === null, kind === "warm");
    assert.equal(session.startup.packVerificationMs === null, kind === "warm");
    t.diagnostic(JSON.stringify(session));
  }
  assert.equal(await page.evaluate(() => window.sessions.length), 2);
  assert.deepEqual(downloads, [[wasm.id, ...payload.demos].sort()]);
  assert.deepEqual(errors, []);
});
