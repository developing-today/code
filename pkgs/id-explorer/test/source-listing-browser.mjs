// Private, synthetic review evidence only. Exercise the exact owned prebuilt
// and separately authorized source. No claim of compiler reproducibility.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { NamespaceDelegates } from "../src/namespace-delegates.mjs";
import { NamespaceAuthority } from "../src/namespace-registry.mjs";
import { signNamespaceAction } from "../src/namespace-signatures.mjs";
import { catalogDb } from "./catalog-db.mjs";

const dir = process.env.ID_OWNED_PLAYER;
assert.ok(dir, "set ID_OWNED_PLAYER to the owned Checklist player");
const catalog = JSON.parse(await readFile(join(dir, "catalog.json"), "utf8"));
const hash = catalog.find(entry => entry.id === "checklist").wasmSha256;
const wasm = await readFile(join(dir, "apps/checklist-web.wasm"));
const source = await readFile("../id/apps/checklist/web/main.roc", "utf8");
const bundle = async options => Buffer.from((await build({
  ...options, bundle: true, write: false, format: "esm", platform: "browser",
})).outputFiles[0].contents);
const worker = await bundle({ entryPoints: ["player/isolation/worker.mjs"] });
const host = await bundle({ stdin: { resolveDir: process.cwd(), contents: [
  'export { showSourceListing } from "./player/isolation/source-listing.mjs";',
  'export { captureDemo } from "./player/isolation/release-demo.mjs";',
  'export { releaseManifest } from "./src/named-release.mjs";',
  'export { descriptor, digest } from "./graph/pack.mjs";',
].join("\n") } });

const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
const storage = catalogDb();
try {
  const page = await browser.newPage({ viewport: { width: 390, height: 800 }, hasTouch: true });
  const errors = [], external = [];
  page.on("pageerror", error => errors.push(String(error)));
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin !== "https://release.test") {
      external.push(url.href);
      return route.abort();
    }
    if (url.pathname === "/") return route.fulfill({ contentType: "text/html",
      body: '<!doctype html><meta name="viewport" content="width=device-width"><main></main>',
      headers: { "content-security-policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'" },
    });
    if (url.pathname === "/app.wasm") return route.fulfill({ contentType: "application/wasm", body: wasm });
    if (!["/host.mjs", "/worker.mjs"].includes(url.pathname)) return route.abort();
    return route.fulfill({ contentType: "text/javascript", body: url.pathname === "/host.mjs" ? host : worker });
  });
  await page.goto("https://release.test/");
  const owner = "u-" + "1".repeat(64);
  const authority = new NamespaceAuthority(storage);
  const primary = await authority.primary(owner);
  const namespace = primary.genesis.id, name = "apps/checklist", home = primary.claim.event.home;
  const { manifests, sourceId, artifactId } = await page.evaluate(async ({ owner, hash, source }) => {
    const { descriptor, digest, captureDemo, releaseManifest } = await import("./host.mjs");
    const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const utf8 = text => new TextEncoder().encode(text);
    const sha = async bytes => Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
      n => n.toString(16).padStart(2, "0")).join("");
    const store = new Map();
    function add(item) { store.set(item.id, item); return item.id; }
    function file(format, label, bytes) {
      const file = { kind: "file", format, label, hash: digest(bytes), size: bytes.length, sources: [] };
      return add({ id: descriptor(file), file, bytes });
    }
    const bytes = new Uint8Array(await (await fetch("/app.wasm")).arrayBuffer());
    const artifact = file("bytes", "id.roc.result/v1", bytes);
    const sourceId = file("text", "apps/checklist/web/main.roc", utf8(source));
    const sample = file("text", "apps/checklist/web/main.roc",
      utf8(source + '\n# <img src="https://outside.test/leak" onerror="alert(0)">\n'));
    const claims = [], manifests = [];
    // Each authorized attachment is independent of the approved Wasm
    // artifact. The second review carries no source at all.
    for (const id of [sourceId, null, sample]) {
      const record = JSON.stringify({
        schema: "id.roc.admission/v1", app: "checklist", publisher: owner, buildSha256: hash,
        abi: "id.roc-web-wasm/v1", route: "reviewed", approval: await sha(utf8("review-" + claims.length)),
        expires: Date.now() + 180000, libraries: [],
        priv: { askedFor: [], canAskFor: [], noAdditional: true },
        ...(id ? { source: await sha(store.get(id).bytes), sourceId: id } : {}),
      });
      const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", keys.privateKey, utf8(record)));
      claims.push({ record, signature });
      const { object } = await captureDemo({ record, signature, bytes }, {
        authority: keys.publicKey, status: () => "active", releaseSignal: new AbortController().signal,
        budget: { source: "owned-listing", timeMs: 15000 },
      }, { seed: "13", actions: [
        { op: "input", participant: 1, text: "add sample <b>secret</b>" },
        { op: "touch", participant: 1, text: "check sample" },
      ] });
      const demos = [add(object)];
      manifests.push(add(releaseManifest({ record, artifact, source: id, demos })));
    }
    window.fixture = { store, claims, authority: keys.publicKey, artifact, sourceId };
    return { manifests, sourceId, artifactId: artifact };
  }, { owner, hash, source });

  // The browser never receives the namespace signing key or an arbitrary
  // signing callback. Sign only the three controlled graph fixture IDs.
  const actor = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const publicKey = Buffer.from(await crypto.subtle.exportKey("raw", actor.publicKey)).toString("hex");
  const publications = new NamespaceDelegates(authority, {
    key: account => account === owner ? publicKey : null, ceiling: () => "public",
    exists: (target, tier) => tier === "public" && manifests.includes(target),
  });
  const rows = [];
  for (const target of manifests) {
    rows.push(await publications.commit(await signNamespaceAction(actor.privateKey, {
      schema: "id.namespace.action/v1", owner, namespace, era: primary.proof.id, actor: owner,
      grant: null, at: Date.now(), nonce: crypto.randomUUID(), operation: "publish", path: name,
      version: String(rows.length + 1), target,
    })));
  }
  await page.evaluate(async ({ owner, namespace, name, home, rows, hash }) => {
    const { showSourceListing } = await import("./host.mjs");
    const { store, claims, authority, artifact, sourceId } = window.fixture;
    const region = document.querySelector("main");
    window.mount = async (index, mode = "") => {
      const binding = structuredClone(rows[index]);
      if (mode === "forged") binding.signed.signature = "0".repeat(128);
      const query = { namespace, name, version: String(index + 1) };
      const callbacks = new Set();
      const channel = new AbortController();
      const state = window.state = {
        live: true, allowed: mode !== "denied", reads: 0, workers: 0,
        hide() { this.live = false; for (const callback of callbacks) callback(); },
        disconnect() { channel.abort("disconnected"); },
      };
      await showSourceListing(region, query, {
        authority, home, releaseSignal: channel.signal, status: () => "active", ceiling: () => "public",
        catalog: {
          published: (app, publisher, sha) => state.live && app === "checklist" && publisher === owner && sha === hash,
          watchPublication(app, callback) { callbacks.add(callback); return () => callbacks.delete(callback); },
        },
        budget: { source: "owned-listing", timeMs: 15000 },
        admission: id => id === artifact ? claims[index] : null,
        resolve: () => binding,
        current: projection => state.live && projection.binding === binding.id &&
          projection.target === binding.event.target,
        sourceAllowed: () => state.allowed,
        createWorker() { ++state.workers; return new Worker("/worker.mjs", { type: "module" }); },
        async read(id) {
          if (id === sourceId) {
            ++state.reads;
            if (!state.allowed) return null;
            if (state.pause) await new Promise(resolve => { state.resume = resolve; });
          }
          const item = store.get(id);
          if (!item) return null;
          const bytes = item.bytes.slice();
          if ((id === sourceId && state.damage) ||
              (item.file.label === "id.roc.demo/v1" && state.damageDemo)) bytes[0] ^= 1;
          return { file: item.file, bytes };
        },
      });
    };
  }, { owner, namespace, name, home, rows, hash });
  const listing = page.locator("main");
  const link = page.getByRole("link", { name: "View Roc source" });
  const verify = page.getByRole("button", { name: "Verify demo 1" });
  const pre = page.locator("pre");
  const mount = (index = 0, mode = "") => page.evaluate(([n, m]) => window.mount(n, m), [index, mode]);

  await mount();
  const body = await listing.innerText();
  for (const text of [hash, sourceId, artifactId, owner, namespace, name, rows[0].id, "Reviewed Wasm prebuilt"])
    assert.ok(body.includes(text), "missing pin " + text);
  assert.ok(!body.includes(source));
  assert.equal(await pre.textContent(), "");
  assert.match(await link.getAttribute("href"), /^#source-[0-9a-f-]+$/);
  const before = await page.evaluate(() => window.state.reads);
  await page.evaluate(() => {
    document.querySelector("a").click();
    document.querySelector("button").click();
  });
  assert.deepEqual(await page.evaluate(() => [window.state.reads, window.state.workers]), [before, 0]);
  await link.tap();
  await pre.waitFor({ state: "visible" });
  assert.equal(await pre.textContent(), source);
  assert.ok((await page.evaluate(() => window.state.reads)) > before);
  assert.equal(page.url(), "https://release.test/");
  await page.getByRole("link", { name: "Hide Roc source" }).tap();
  assert.equal(await pre.textContent(), "");
  await link.focus();
  await page.keyboard.press("Enter");
  await pre.waitFor({ state: "visible" });
  assert.equal(await pre.textContent(), source);

  await verify.tap();
  await listing.getByText("Verified demo", { exact: true }).waitFor({ timeout: 50000 });
  assert.match(await listing.innerText(), /Replayed 2 inputs offline/);
  assert.match(await listing.innerText(), /Restored the saved state/);
  assert.match(await listing.innerText(), /1 touch command in replay/);
  assert.equal(await listing.locator("b").count(), 0);
  assert.doesNotMatch(await listing.innerText(), /secret/);
  assert.equal(await page.evaluate(() => window.state.workers), 3);
  assert.equal(await page.evaluate(() => {
    const old = document.querySelector("pre");
    window.state.hide();
    return old.textContent;
  }), "");
  assert.equal(await listing.textContent(), "");

  // A reviewed prebuilt without attached source and a declined source
  // permission never expose the exact source reference or an active link.
  for (const [version, mode] of [[1, ""], [0, "denied"]]) {
    await mount(version, mode);
    assert.match(await listing.innerText(), /source not available/);
    assert.equal(await link.count(), 0);
    assert.ok(!(await listing.innerText()).includes(sourceId));
    assert.equal(await page.evaluate(() => window.state.reads), 0);
  }
  await mount(2);
  await link.tap();
  await pre.waitFor({ state: "visible" });
  assert.match(await pre.textContent(), /<img src=/);
  assert.equal(await listing.locator("img").count(), 0);

  // Substitution during a fresh read fails even after a successful open.
  await mount();
  await page.evaluate(() => { window.state.damage = true; });
  await link.tap();
  await listing.getByText("source not available").waitFor();
  assert.ok(!(await listing.innerText()).includes(sourceId));
  await page.evaluate(() => { window.state.damageDemo = true; });
  await verify.tap();
  await listing.getByText("Demo verification unavailable").waitFor();
  assert.equal(await page.evaluate(() => window.state.workers), 0);

  // Losing entitlement while a read is suspended clears the whole
  // connected projection, even though the previously authorized bytes arrive.
  await mount();
  await page.evaluate(() => { window.state.pause = true; });
  await link.tap();
  await page.waitForFunction(() => !!window.state.resume);
  await page.evaluate(() => { window.state.allowed = false; window.state.resume(); });
  await listing.locator("section").first().waitFor({ state: "detached" });
  assert.equal(await listing.textContent(), "");

  // An in-flight grant cannot paint a replacement listing on completion.
  await mount();
  await page.evaluate(() => { window.state.pause = true; });
  await link.tap();
  await page.waitForFunction(() => !!window.state.resume);
  await page.evaluate(async () => {
    const old = window.state;
    await window.mount(1);
    old.resume();
  });
  await listing.getByText("source not available").waitFor();
  assert.equal(await pre.count(), 0);
  assert.ok((await listing.innerText()).includes(rows[1].id));
  await page.evaluate(() => window.state.disconnect());
  assert.equal(await listing.textContent(), "");
  await mount(0, "forged");
  assert.equal(await listing.innerText(), "Release unavailable");
  assert.equal(await page.evaluate(() => window.state.workers), 0);
  assert.deepEqual(errors, []);
  assert.deepEqual(external, []);
  console.log("PASS signed named Checklist listing, scoped source, offline demo, touch and withdrawal", hash);
} finally {
  storage.close();
  await browser.close();
}
