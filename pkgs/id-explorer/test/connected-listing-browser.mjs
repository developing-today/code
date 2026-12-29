// Fleet only. A real Node authority owns the catalog, session, approvals,
// source and signing keys. The Playwright link carries private port messages
// for one page only. Never install this fixture on a public Worker.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { fixture } from "./connected-listing-fixture.mjs";
import { sqliteMeter } from "./run-meter-fixture.mjs";
import { demoMeterScope } from "../player/isolation/release-demo.mjs";
import { sha } from "./release-fixture.mjs";

const root = process.env.ID_OWNED_PLAYER;
assert.ok(root, "stage the owned Checklist build first");
const bytes = new Uint8Array(await readFile(join(root, "apps/checklist-web.wasm")));
const catalog = JSON.parse(await readFile(join(root, "catalog.json"), "utf8"));
assert.equal(catalog.find(row => row.id === "checklist")?.wasmSha256, sha(bytes));
const source = new Uint8Array(await readFile("../id/apps/checklist/web/main.roc"));
const actions = [{ op: "input", participant: 1, text: "add one Milk" },
  { op: "touch", participant: 1, text: "check one" }];
const bundle = async options => Buffer.from((await build({
  ...options, bundle: true, write: false, format: "esm", platform: "browser",
})).outputFiles[0].contents);
const worker = await bundle({ entryPoints: ["player/isolation/worker.mjs"] });
const host = await bundle({ stdin: { resolveDir: process.cwd(), contents: [
  'export { showConnectedRelease } from "./player/isolation/release-client.mjs";',
  'export { listingMeter } from "./player/listing-meter.mjs";',

].join("\n") } });

const clean = [], browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const f = await fixture({ after: close => clean.push(close) }, "reviewed", true, { bytes, source, actions });
  const { service, client } = f.pair();
  const page = await browser.newPage({ viewport: { width: 390, height: 800 }, hasTouch: true });
  page.setDefaultTimeout(15_000);
  const errors = [], requests = [];
  page.on("pageerror", error => errors.push(String(error)));
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    requests.push(url.href);
    if (url.origin !== "https://connected.test") return route.abort();
    if (url.pathname === "/") return route.fulfill({ contentType: "text/html",
      body: '<!doctype html><meta name="viewport" content="width=device-width"><main></main>',
      headers: { "content-security-policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'" },
    });
    if (!["/host.mjs", "/worker.mjs"].includes(url.pathname)) return route.abort();
    return route.fulfill({ contentType: "text/javascript", body: url.pathname === "/host.mjs" ? host : worker });
  });
  await page.goto("https://connected.test/");
  const chunks = [];
  let admitted;
  const hosted = [];
  let collector;
  const mode = { at: null, durable: true, options: { retentionMs: 900_000, capacity: 16, frameCapacity: 64 } };
  await page.exposeBinding("sendMeasurement", async ({ frame }, tags, row) => {
    assert.equal(frame, page.mainFrame());
    assert.ok(admitted);
    collector ??= sqliteMeter({ after: close => clean.push(close) }, admitted);
    const send = await collector;
    const promise = send("listing", [tags, row], { ...mode, roles: ["listing", "write"] });
    hosted.push(promise);
    return promise;
  });
  const encodePacket = packet => JSON.stringify(packet, (_, value) => value instanceof Uint8Array
      ? { octets: Buffer.from(value).toString("base64") } : value instanceof Map ? { entriesOfMap: [...value] } : value);
  client.on("message", packet => {
    if (packet.seq === 1) admitted = { ...demoMeterScope(packet.value.admission.record),
      source: f.runtime.budget.source, cache: "warm" };
    const encoded = encodePacket(packet);
    assert.doesNotMatch(encoded, /archive-only|__Host-launchpad|sessionHash|privateKey/);
    chunks.push(Buffer.byteLength(encoded));
    page.evaluate(text => window.deliver(text), encoded).catch(err => errors.push(String(err)));
  });
  await page.exposeBinding("sendPacket", ({ frame }, packet) => {
    assert.equal(frame, page.mainFrame());
    client.postMessage(packet);
  });
  const pub = [...new Uint8Array(await crypto.subtle.exportKey("raw", f.runtime.authority))];
  const { home, reader, budget } = f.runtime;
  await page.evaluate(async ({ home, reader, budget, pub, query }) => {
    const { showConnectedRelease, listingMeter } = await import("./host.mjs");
    const authority = await crypto.subtle.importKey("raw", Uint8Array.from(pub), "Ed25519", false, ["verify"]);
    const channel = new MessageChannel();
    let meter, record;
    const lease = new AbortController();
    window.published = [];
    window.deliveries = [];
    channel.port2.onmessage = event => window.sendPacket(event.data);
    window.decodePacket = text => JSON.parse(text, (_, value) =>
        value?.octets ? Uint8Array.from(atob(value.octets), c => c.charCodeAt(0)) :
          value?.entriesOfMap ? new Map(value.entriesOfMap) : value);
    window.deliver = text => {
      const packet = window.decodePacket(text);
      if (packet.seq === 1) record = packet.value.admission.record;
      if (packet.closed === "revoked") lease.abort();
      channel.port2.postMessage(packet);
    };
    window.report = () => meter.report();
    const runtime = { reader, home, authority, pins: new Map(), budget, interactive: {
      observe: (...args) => {
        meter.observe(...args);
        // Neither the first view nor later updates depend on delivery.
        throw Error("meter transport unavailable");
      },
    } };
    await showConnectedRelease(document.querySelector("main"), channel.port1, query, runtime);
    // The trusted harness mounts only on the admitted listing.
    const listing = document.querySelector("main section[aria-label='Application release']");
    const region = document.createElement("aside");
    listing.append(region);
    const controls = { region, record, budget, cache: "warm", signal: lease.signal,
      allowed: () => listing.isConnected && !lease.signal.aborted,
      publish(tags, row) {
        window.published.push({ tags, row });
        window.deliveries.push(window.sendMeasurement(tags, row));
        throw Error("collector offline");
      } };
    meter = listingMeter(controls);
    // Controlled frame oracle. The Store proof measures real callbacks.
    // Here a synthetic timeline covers hidden time, bounded delivery and
    // authorization loss between two browser frames without sleeping.
    window.frameLifecycle = () => {
      const root = document.createElement("aside");
      document.body.append(root);
      let callback, token = 0, visible = true, authorized = true;
      const batches = [];
      const live = new AbortController();
      const local = listingMeter({ region: root, record, budget, cache: "warm", signal: live.signal,
        allowed: () => authorized, publishFrames: (_, batch) => batches.push(batch) });
      const request = window.requestAnimationFrame, cancel = window.cancelAnimationFrame;
      window.requestAnimationFrame = fn => { callback = fn; return ++token; };
      window.cancelAnimationFrame = id => { if (id === token) callback = undefined; };
      Object.defineProperty(document, "visibilityState", {
        configurable: true, get: () => visible ? "visible" : "hidden" });
      try {
        const finish = local.trackFrames();
        const overlap = local.trackFrames();
        callback(10);
        callback(14);
        visible = false;
        document.dispatchEvent(new Event("visibilitychange"));
        callback(99);
        visible = true;
        document.dispatchEvent(new Event("visibilitychange"));
        for (let i = 0; i <= 256; i++) callback(3000 + i * 8);
        finish();
        finish();
        const recorded = local.report().metrics.frameMs.n;
        const afterFinish = !!callback;
        const stop = local.trackFrames();
        callback(6000);
        callback(6010);
        authorized = false;
        callback(6020);
        stop();
        return { overlap: typeof overlap, recorded, afterFinish, stopped: !callback && !root.textContent,
          sizes: batches.map(row => row.length), first: batches[0][0], rest: batches.flat().slice(1).every(v => v === 8) };
      } finally {
        live.abort();
        delete document.visibilityState;
        window.requestAnimationFrame = request;
        window.cancelAnimationFrame = cancel;
        root.remove();
      }
    };
    window.replaceMetrics = () => {
      const previous = meter;
      let active = true;
      meter = listingMeter({ ...controls, allowed: () => active });
      const stale = previous.refresh();
      active = false;
      const expired = meter.refresh();
      const cleared = !region.textContent;
      meter = listingMeter(controls);
      window.metricsRegion = region;
      return { stale, expired, cleared };
    };
  }, { home, reader, budget, pub, query: f.query });

  const listing = page.locator("main");
  assert.deepEqual(await page.evaluate(() => window.frameLifecycle()), {
    overlap: "undefined", recorded: 257, afterFinish: false, stopped: true, sizes: [256, 1], first: 4, rest: true,
  });
  assert.deepEqual(await page.evaluate(() => window.replaceMetrics()), { stale: false, expired: false, cleared: true });
  const dashboard = listing.getByRole("region", { name: "Run metrics" });
  await dashboard.waitFor();
  await listing.getByText("Expected download", { exact: true }).waitFor();
  assert.ok((await listing.innerText()).includes(bytes.length.toLocaleString("en-US") +
    " bytes for the app before compression. Excludes boot packs, additional assets, source, demos and metadata."));
  const player = page.getByRole("region", { name: "Isolated app" });
  const button = name => player.getByRole("button", { name, exact: true });
  const command = player.getByRole("textbox", { name: "App command" });
  const output = player.locator("pre");
  const ready = () => player.getByText("Ready", { exact: true }).waitFor();
  assert.match(await listing.innerText(), /Reviewed Wasm prebuilt/);
  assert.equal(await command.isDisabled(), true);
  await button("Start app").evaluate(el => el.click());
  assert.equal((await page.evaluate(() => window.report())).n, 0);
  await button("Start app").tap();
  await ready();
  assert.equal(await command.isEnabled(), true);
  await command.fill("add one Milk");
  await command.press("Enter");
  await ready();
  const unchecked = await output.textContent();
  assert.match(unchecked, /Milk/);
  await command.fill("check one");
  await button("Send touch").tap();
  await ready();
  assert.notEqual(await output.textContent(), unchecked);
  await command.fill("add two <b>private</b>");
  await button("Send command").tap();
  await ready();
  assert.equal(await output.locator("b,script,img").count(), 0);
  assert.match(await output.textContent(), /<b>private<\/b>/);
  await button("Restart app").tap();
  await ready();
  assert.doesNotMatch(await output.textContent(), /Milk|private/);
  await page.getByRole("button", { name: "Verify demo 1" }).tap();
  await listing.getByText("Verified demo", { exact: true }).waitFor({ timeout: 45_000 });
  await page.getByRole("link", { name: "View Roc source" }).tap();
  const code = page.locator("pre[aria-label='Roc source text']");
  await code.waitFor({ state: "visible" });
  assert.equal(await code.textContent(), new TextDecoder().decode(source));
  const report = await page.evaluate(() => window.report());
  const published = await page.evaluate(() => window.published);
  assert.equal(published.length, 5);
  assert.deepEqual(await page.evaluate(() => Promise.all(window.deliveries)), Array(5).fill(true));
  assert.equal(hosted.length, 5);
  const send = await collector;
  const summary = await send("report", [], { ...mode, roles: ["aggregate"] });
  assert.deepEqual(summary.outcomes, report.outcomes);
  assert.deepEqual(summary.tags, report.tags);
  assert.deepEqual(summary.metrics.fuel, report.metrics.fuel);
  assert.deepEqual(summary.metrics.firstInteractiveMs, report.metrics.firstInteractiveMs);
  assert.equal(await send("report", [], { ...mode, roles: ["listing"] }), "refused");
  assert.doesNotMatch(JSON.stringify(summary), /Milk|private|sessionHash|https:/);
  assert.equal(published[0].tags.buildSha256, sha(bytes));
  assert.equal(published[0].row.outcome, "complete");
  const warm = dashboard.getByRole("row", { name: /V1 · Warm/ });
  assert.equal(await warm.locator("td").first().textContent(), "5");
  assert.match(await dashboard.innerText(), /Fuel/);
  assert.doesNotMatch(JSON.stringify(published) + await dashboard.innerText(), /Milk|private|sessionHash|https:/);
  assert.deepEqual(report.outcomes, { complete: 5 });
  assert.equal(report.metrics.firstInteractiveMs.n, 2);
  assert.ok(report.metrics.firstInteractiveMs.p50 > 0);
  assert.equal(report.metrics.fuel.n, 5);
  assert.equal(report.tags.buildSha256, sha(bytes));
  assert.doesNotMatch(JSON.stringify(report), /Milk|private|sessionHash|https:/);
  await page.evaluate(() => { window.prior = [...document.querySelectorAll("main pre")]; });
  f.hide();
  await listing.locator("section").first().waitFor({ state: "detached" });
  assert.equal(await listing.textContent(), "");
  assert.ok(await page.evaluate(() => window.prior.every(el => el.textContent === "")));
  assert.equal(service.signal.aborted, true);
  assert.equal(await page.evaluate(() => window.metricsRegion.textContent), "");
  assert.equal(await page.evaluate(() => {
    try { window.report(); return true; } catch { return false; }
  }), false);
  // A fresh, unprivileged session with insufficient fuel reports a refusal,
  // keeps input disabled and disconnects immediately when the host closes it.
  f.hide(false);
  const second = f.pair();
  await page.exposeBinding("sendLimited", ({ frame }, packet) => {
    assert.equal(frame, page.mainFrame());
    second.client.postMessage(packet);
  });
  second.client.on("message", packet => {
    page.evaluate(text => window.limited(text), encodePacket(packet)).catch(err => errors.push(String(err)));
  });
  await page.evaluate(async ({ home, reader, budget, pub, query }) => {
    const { showConnectedRelease } = await import("./host.mjs");
    const authority = await crypto.subtle.importKey("raw", Uint8Array.from(pub), "Ed25519", false, ["verify"]);
    const channel = new MessageChannel();
    channel.port2.onmessage = event => window.sendLimited(event.data);
    window.limited = text => channel.port2.postMessage(window.decodePacket(text));
    window.limits = [];
    await showConnectedRelease(document.querySelector("main"), channel.port1, query, {
      reader, home, authority, pins: new Map(), budget: { ...budget, fuel: 1 },
      interactive: { observe: receipt => window.limits.push(receipt.outcome) },
    });
  }, { home, reader, budget, pub, query: f.query });
  await button("Start app").tap();
  await player.getByText("The host stopped this run.", { exact: true }).waitFor();
  assert.deepEqual(await page.evaluate(() => window.limits), ["fuel"]);
  assert.equal(await command.isDisabled(), true);
  assert.equal(await output.textContent(), "");
  await button("End session").tap();
  await player.waitFor({ state: "detached" });
  assert.equal(await listing.textContent(), "");
  if (!second.service.signal.aborted)
    await new Promise(resolve => second.service.signal.addEventListener("abort", resolve, { once: true }));
  assert.equal(second.service.signal.aborted, true);
  assert.ok(requests.every(url => url.startsWith("https://connected.test/")));
  assert.deepEqual(errors, []);
  console.log("PASS connected Checklist", JSON.stringify({ build: sha(bytes), moduleBytes: bytes.length,
    firstInteractiveMs: report.metrics.firstInteractiveMs, runs: report.n,
    handshakeFixtureBytes: chunks[0], revoked: true }));
} finally {
  for (const close of clean.reverse()) close();
  await browser.close();
}
