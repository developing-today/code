// Internal browser exercise. The test owns the only signing key and
// intercepts requests for the staged trusted catalog artifact.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { build } from "esbuild";
import { chromium } from "playwright-core";
const dir = process.env.ID_OWNED_PLAYER;
assert.ok(dir, "set ID_OWNED_PLAYER to the pinned Checklist player");
const catalog = JSON.parse(await readFile(join(dir, "catalog.json"), "utf8"));
const hash = catalog.find(entry => entry.id === "checklist").wasmSha256;
const bytes = await readFile(join(dir, "apps/checklist-web.wasm"));
const bundle = async options => Buffer.from((await build({
  ...options, bundle: true, write: false, format: "esm", platform: "browser",
})).outputFiles[0].contents);
const worker = await bundle({ entryPoints: ["player/isolation/worker.mjs"] });
const host = await bundle({ stdin: { resolveDir: process.cwd(), contents: [
  'export { connectedRelease } from "./src/connected-release.mjs";',
  'export { showDemoCheck } from "./player/isolation/listing-check.mjs";',
  'export { captureDemo } from "./player/isolation/release-demo.mjs";',
].join("\n") } });
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", error => errors.push(String(error)));
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin !== "https://listing.test") return route.abort();
    if (url.pathname === "/") return route.fulfill({ contentType: "text/html", body: "<!doctype html><article></article>",
      headers: { "content-security-policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'" } });
    if (url.pathname === "/app.wasm") return route.fulfill({ contentType: "application/wasm", body: bytes });
    if (!["/host.mjs", "/worker.mjs"].includes(url.pathname)) return route.abort();
    return route.fulfill({ contentType: "text/javascript", body: url.pathname === "/host.mjs" ? host : worker });
  });
  await page.goto("https://listing.test/");
  await page.evaluate(async buildSha256 => {
    const { connectedRelease, showDemoCheck, captureDemo } = await import("./host.mjs");
    const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const identity = { app: "checklist", publisher: "fixture", buildSha256 };
    const record = JSON.stringify({ ...identity, schema: "id.roc.admission/v1", abi: "id.roc-web-wasm/v1",
      route: "first-party", approval: buildSha256, expires: Date.now() + 60000, libraries: [],
      priv: { askedFor: [], canAskFor: [], noAdditional: true } });
    const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey, new TextEncoder().encode(record)));
    const input = { bytes: new Uint8Array(await (await fetch("/app.wasm")).arrayBuffer()), signature, record };
    const policy = { authority: keys.publicKey, status: () => "active", releaseSignal: new AbortController().signal,
      budget: { source: "owned-listing", timeMs: 15000 } };
    const { object } = await captureDemo(input, policy, { seed: "13", actions: [
      { op: "input", participant: 1, text: "add sample <b>private</b>" },
      { op: "touch", participant: 1, text: "check sample" },
    ] });
    let live = true, refresh;
    const catalog = {
      published: (app, publisher, hash) => live && app === identity.app &&
        publisher === identity.publisher && hash === buildSha256,
      watchPublication(app, callback) { refresh = callback; return () => { refresh = null; }; },
    };
    const connection = connectedRelease(catalog, identity, { ...policy, demoIds: new Set([object.id]) });
    const region = document.querySelector("article");
    const show = (id, bytes) => showDemoCheck(region, connection, input, id, bytes);
    window.check = () => show(object.id, object.bytes).then(() => true);
    window.bad = () => show(object.id, object.bytes.slice(1)).then(() => true);
    window.unknown = () => show("unlisted", object.bytes).then(() => true);
    window.hide = () => { live = false; refresh(); };
    window.race = async () => {
      const first = window.check();
      await window.unknown();
      await first;
    };
  }, hash);
  const region = page.locator("article");
  await page.evaluate(() => window.check());
  assert.equal(await region.locator("code").textContent(), hash);
  assert.equal(await region.locator("li").count(), 4);
  assert.match(await region.innerText(), /Replayed 2 inputs offline/);
  assert.match(await region.innerText(), /1 touch command in replay/);
  assert.doesNotMatch(await region.innerText(), /private/);
  assert.equal(await region.locator("b").count(), 0);
  for (const name of ["bad", "unknown", "race"]) {
    await page.evaluate(name => window[name](), name);
    assert.equal(await region.innerText(), "Demo verification unavailable");
  }
  await page.evaluate(() => window.check());
  assert.equal(await region.locator("strong").textContent(), "Verified demo");
  await page.evaluate(() => window.hide());
  assert.equal(await region.textContent(), "");
  assert.deepEqual(errors, []);
  console.log("PASS Checklist demo listing, pin checks, stale completion, text isolation and live hide", hash);
} finally { await browser.close(); }
