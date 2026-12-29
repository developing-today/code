// Fleet-only integration. Reopen the extracted release from IndexedDB in
// a new document that has access only to harness code and the trusted keys.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { brotliCompressSync } from "node:zlib";
import { createHash } from "node:crypto";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { assembleBundle, serveBundle } from "../graph/bundle.mjs";
import { owned } from "./owned-checklist-fixture.mjs";

const { resources, bootItems, key, buildSha256 } = await owned();
const items = resources.slice(0, 3).map(({ object, file, bytes }) => ({ object, file, bytes }));
const pins = Object.fromEntries(bootItems.filter(r => r.id !== "duplicate").map(r => [r.id, r.args.ref]));
const actor = "id-ci", role = "publisher";
const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
const authorize = ({ object }) => Object.values(pins).includes(object) ? "public" : false;
const release = await assembleBundle({ items, authorize, target: "web",
  signer: { actor, role, issued: Date.now(), key: keys.privateKey } });
const response = await serveBundle({ ...release, authorize, trust: { actor, role, key: keys.publicKey } });
const body = Buffer.from(await response.arrayBuffer());
const decoder = await readFile("graph/brotli/target/wasm32-unknown-unknown/release/id_brotli_decoder.wasm");
const pin = createHash("sha256").update(decoder).digest("hex");
const exportKey = async key => [...new Uint8Array(await crypto.subtle.exportKey("raw", key))];
const host = Buffer.from((await build({ stdin: { resolveDir: process.cwd(), contents: [
  'export { extractBundle } from "./graph/bundle.mjs";',
  'export { createBrotliDecoder } from "./graph/brotli-decoder.mjs";',
  'export { descriptor, digest } from "./graph/pack.mjs";',
  'export { runIsolated } from "./player/isolation/sandbox.mjs";',
].join("\n") }, platform: "browser", format: "esm", write: false, bundle: true,
external: ["node:zlib"] })).outputFiles[0].contents);
const worker = Buffer.from((await build({ entryPoints: ["player/isolation/worker.mjs"],
  platform: "browser", format: "esm", write: false, bundle: true })).outputFiles[0].contents);

const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const page = await browser.newPage();
  const errors = [], downloads = [];
  let offline = false;
  page.on("pageerror", error => errors.push(String(error)));
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin !== "https://bundle.test") return route.abort();
    const path = url.pathname;
    if (path === "/") return route.fulfill({ contentType: "text/html", body: "<!doctype html><main></main>",
      headers: { "content-security-policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'" } });
    if (path === "/host.mjs" || path === "/worker.mjs")
      return route.fulfill({ contentType: "text/javascript", body: path === "/host.mjs" ? host : worker });
    downloads.push(path);
    if (offline) return route.abort();
    if (path === "/decoder") return route.fulfill({ contentType: "application/wasm", body: decoder });
    if (path === "/release") return route.fulfill({ headers: Object.fromEntries(response.headers), body });
    return route.abort();
  });
  await page.goto("https://bundle.test/");
  const stored = await page.evaluate(async ({ actor, role, signer, pin, hash, pins, packed }) => {
    const { createBrotliDecoder, extractBundle } = await import("./host.mjs");
    const binary = new Uint8Array(await (await fetch("/decoder")).arrayBuffer());
    async function refuses(operation) {
      try { await operation(); } catch { return; }
      throw Error("unexpected decoder success");
    }
    const wrong = binary.slice();
    wrong[wrong.length - 1] ^= 1;
    await refuses(() => createBrotliDecoder(wrong, pin));
    const decodeBrotli = await createBrotliDecoder(binary, pin);
    await refuses(() => decodeBrotli(new Uint8Array(packed), 63));
    await refuses(() => decodeBrotli(new Uint8Array(packed), 65));
    const key = await crypto.subtle.importKey("raw", new Uint8Array(signer), "Ed25519", false, ["verify"]);
    const response = await fetch("/release");
    const receipt = JSON.parse(response.headers.get("x-id-bundle-receipt"));
    const bytes = new Uint8Array(await response.arrayBuffer());
    const db = await new Promise((resolve, reject) => {
      const request = indexedDB.open("local", 1);
      request.onupgradeneeded = () => request.result.createObjectStore("verified");
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
    const store = { set: (id, item) => new Promise((resolve, reject) => {
      const tx = db.transaction("verified", "readwrite");
      tx.oncomplete = resolve;
      tx.onabort = () => reject(tx.error);
      tx.objectStore("verified").put(item, id);
    }) };
    const authorize = ({ object }) => Object.values(pins).includes(object) ? "public" : false;
    const { manifest, objects } = await extractBundle({ hash, bytes, receipt, store, decodeBrotli,
      trust: { actor, role, key }, authorize });
    bytes.fill(0);
    db.close();
    return { objects, codecs: manifest.items.map(row => row.codec) };
  }, { actor, role, signer: await exportKey(keys.publicKey), pin, hash: release.hash, pins,
    packed: [...brotliCompressSync(Buffer.alloc(64, 97))] });
  assert.deepEqual(stored.objects, Object.values(pins).sort());
  assert.deepEqual(stored.codecs, ["brotli", "brotli", "brotli"]);
  offline = true;
  body.fill(0);
  release.bytes.fill(0);
  await page.reload();
  const result = await page.evaluate(async ({ issuer, pins, hash }) => {
    const { descriptor, digest, runIsolated } = await import("./host.mjs");
    const value = request => new Promise((resolve, reject) => {
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
    const db = await value(indexedDB.open("local"));
    const get = id => value(db.transaction("verified").objectStore("verified").get(id));
    if (await get(hash)) throw Error("container retained");
    async function payload(id) {
      const { file } = await get(id);
      const bytes = await get(file.hash);
      if (descriptor(file) !== id || digest(bytes) !== file.hash) throw Error("invalid local bytes");
      return bytes;
    }
    const json = async id => JSON.parse(new TextDecoder().decode(await payload(id)));
    const { record, signature } = await json(pins.admission);
    const row = (await json(pins.catalog)).find(row => row.id === "checklist");
    const bytes = await payload(pins.wasm);
    db.close();
    if (row.wasmSha256 !== JSON.parse(record).buildSha256) throw Error("catalog pin mismatch");
    const authority = await crypto.subtle.importKey("raw", new Uint8Array(issuer), "Ed25519", false, ["verify"]);
    const outcome = await runIsolated({ bytes, record,
      signature: Uint8Array.from(signature.match(/../g), h => parseInt(h, 16)), seed: 13n,
      actions: [{ op: "view" }, { op: "input", participant: 1, text: "add m1 Milk" },
        { op: "touch", participant: 1, text: "check m1" }, { op: "records" }] },
    { authority, status: () => "active", budget: { timeMs: 15000, source: "browser-bundle" } });
    if (!outcome.ok) throw Error(outcome.reason);
    return { build: row.wasmSha256, view: outcome.results[0].length, bytes: outcome.metering.bandwidthBytes,
      done: JSON.parse(outcome.results[1]).tasks.some(task => task.id === "m1" && task.done) };
  }, { issuer: await exportKey(key), pins, hash: release.hash });
  assert.equal(result.build, buildSha256);
  assert.equal(result.bytes, 0);
  assert.ok(result.view && result.done);
  assert.deepEqual(downloads, ["/decoder", "/release"]);
  assert.deepEqual(errors, []);
  console.log("PASS Chromium bounded Brotli, verified IndexedDB extraction, fresh-document Checklist and touch",
    { ...result, decoderBytes: decoder.length, decoderSHA256: pin, bundleBytes: body.length });
} finally { await browser.close(); }
