// Fleet-only. The oracle is the owned module plus the signed release, the
// SQLite account's actual session and the host's verified wallet receipts.
// Only the Playwright transport below bridges the private MessagePorts.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { storeResponse } from "../src/store.mjs";
import { sqliteMeter } from "./run-meter-fixture.mjs";
import { demoMeterScope } from "../player/isolation/release-demo.mjs";
import { fixture } from "./connected-listing-fixture.mjs";
import { digest } from "../graph/pack.mjs";
import { owner, sha } from "./release-fixture.mjs";

// The service route uses signed protocol fixtures around the exact owned
// bytes. The independent compiler and rebuild proof run in the supervisor suite.
const admissionRoute = process.argv[2] ?? "first-party";
assert.ok(["first-party", "reviewed", "service-roc"].includes(admissionRoute));
const approved = admissionRoute !== "first-party";
const root = process.env.ID_OWNED_PLAYER;
assert.ok(root, "stage the owned Checklist and Launchpad builds first");
const bytes = new Uint8Array(await readFile(join(root, "apps/checklist-web.wasm")));
const catalog = JSON.parse(await readFile(join(root, "catalog.json"), "utf8"));
assert.equal(catalog.find(row => row.id === "checklist")?.wasmSha256, sha(bytes));
const launchpad = await readFile(join(root, "apps/launchpad-web.wasm"));
const settingsHash = sha(JSON.stringify({ mode: "local", list: "shared" }));
const sourceLengths = await Promise.all(["web/main.roc", "core/main.roc", "core/App.roc"].map(async path =>
  (await readFile(join("../id/apps/checklist", path))).byteLength));
const source = new Uint8Array(await readFile("../id/apps/checklist/web/main.roc"));
const actions = [{ op: "input", participant: 1, text: "add one Milk" },
  { op: "touch", participant: 1, text: "check one" }];
const bundle = async options => Buffer.from((await build({
  ...options, bundle: true, write: false, format: "esm", platform: "browser",
})).outputFiles[0].contents);
const worker = await bundle({ entryPoints: ["player/isolation/worker.mjs"] });
const host = await bundle({
  stdin: { resolveDir: process.cwd(), contents: [
    'export { installChecklist } from "./store/private-checklist.mjs";',
    'export { installPrivateRelease } from "./store/private-release.mjs";',
    'export { measureReleaseSizes } from "./player/release-sizes.mjs";',
    'export { checklistMetrics } from "./store/checklist-metrics.mjs";',
    'export { verifyDecision } from "./player/isolation/launch.mjs";',
  ].join("\n") },
  // Share the page's actual Store instance. Bundle only the private host.
  plugins: [{ name: "shared-store", setup(builder) {
    builder.onResolve({ filter: /\/store\.mjs$/ }, () => ({ path: "./store.mjs", external: true }));
  } }],
});
const index = await readFile("store/index.html", "utf8");
assert.doesNotMatch(index, /data-private-(?:checklist|approved)|private-(?:checklist|release)\.mjs/);
const origin = "https://store.test", home = origin + "/try/store/";
const clean = [], browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  // Exercise an optional clock request in this signed test profile.
  const f = await fixture({ after: close => clean.push(close) }, admissionRoute, admissionRoute !== "reviewed", {
    ...(approved ? { storeName: "worklist" } : { checklist: true }), bytes, source, actions,
    privileges: () => ({ priv: { askedFor: [{ op: "time.tick" }], canAskFor: [], noAdditional: true } }),
  });
  const { id: copy } = f.db.transactionSync(() => f.host.catalog.write({ id: owner }, {
    op: "publish", listing: { namespace: owner, name: "copy", title: "Checklist", shards: 1, version: "1",
      kind: "app", route: "first-party", privateChecklist: true },
    filename: "checklist.wasm", bytes: bytes.buffer, sha256: sha(bytes),
  }));
  const page = await browser.newPage({ viewport: { width: 390, height: 830 }, hasTouch: true, serviceWorkers: "block" });
  page.setDefaultTimeout(12_000);
  const errors = [], pairs = [];
  let privateHost = false, invalidSession = false, workers = 0;
  page.on("pageerror", error => errors.push(String(error)));
  await page.route("**/*", async route => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) {
      errors.push("external request");
      return route.abort();
    }
    const js = body => route.fulfill({ contentType: "text/javascript", body });
    if (url.pathname === "/try/store/") return route.fulfill({ contentType: "text/html",
      headers: { "content-security-policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:" },
      body: privateHost ? index.replace("<body>", approved ? "<body data-private-approved>" : "<body data-private-checklist>") : index,
    });
    if (url.pathname === "/try/store/api") {
      assert.equal(route.request().method(), "GET");
      const res = await storeResponse(new Request(url), f.db, { id: owner });
      assert.equal(res.status, 200);
      return route.fulfill({ contentType: "application/json", body: await res.text() });
    }
    // No game previews are staged for the two-app browser exercise.
    if (url.pathname === "/try/player/club/openings.mjs") return js("export const scenes = {}; export default {};");
    if (url.pathname === "/try/store/launchpad.wasm")
      return route.fulfill({ contentType: "application/wasm", body: launchpad });
    if (url.pathname === "/try/store/private.mjs") return js(host);
    if (url.pathname === "/try/store/worker.mjs") {
      // Keep one measured command in flight across actual Chromium frames
      // even on machines that can finish the entire command in one frame.
      if (await page.evaluate(() => window.observeCommand === true)) {
        await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() =>
          requestAnimationFrame(() => requestAnimationFrame(resolve)))));
      }
      workers++;
      return js(worker);
    }
    if (url.pathname === "/try/store/runtime.mjs" || ["midway", "runtime", "renderer", "live-session", "run-replay"]
      .some(name => url.pathname === "/try/player/" + name + ".mjs"))
      return js(await readFile("../id/examples/roc-web-wasm/web/" + url.pathname.split("/").at(-1)));
    const asset = /^\/try\/((?:store|community|platforms|player|super|services)\/[a-z0-9./-]+\.(mjs|css|svg|png))$/.exec(url.pathname);
    if (asset) {
      const body = await readFile(asset[1]).catch(() => null);
      if (body) return route.fulfill({ body, contentType: {
        mjs: "text/javascript", css: "text/css", png: "image/png", svg: "image/svg+xml",
      }[asset[2]] });
      if (asset[2] === "mjs") errors.push("missing module " + asset[1]);
    }
    return route.fulfill({ status: 404, body: "" });
  });
  await page.exposeBinding("openPort", ({ frame }) => {
    assert.equal(frame, page.mainFrame());
    const pair = f.pair(invalidSession ? { request: new Request(origin) } : {});
    const id = pairs.push(pair) - 1;
    pair.client.on("message", packet => {
      const text = JSON.stringify(packet, (_, value) => value instanceof Uint8Array ?
        { octets: Buffer.from(value).toString("base64") } : value instanceof Map ? { entries: [...value] } : value);
      assert.doesNotMatch(text, /archive-only|__Host-launchpad|sessionHash|privateKey/);
      page.evaluate(args => window.deliver(args), { id, text }).catch(error => errors.push(String(error)));
    });
    return id;
  });
  await page.exposeBinding("sendPacket", ({ frame }, id, data) => {
    assert.equal(frame, page.mainFrame());
    pairs[id].client.postMessage(data);
  });
  const pub = [...new Uint8Array(await crypto.subtle.exportKey("raw", f.runtime.authority))];
  const config = { pub, reader: owner, publisher: owner, app: f.app, home: f.runtime.home,
    route: admissionRoute, buildSha256: sha(bytes), name: approved ? "worklist" : "checklist",
    admissionId: digest(new TextEncoder().encode(f.status.packet.record)),
    budget: f.runtime.budget, approval: JSON.parse(f.status.packet.record).approval, query: { ...f.query, pin: f.pin } };

  async function enter() {
    await page.goto(home + "?id=" + f.app + "&privateChecklist=1");
    await page.locator("#detail #download").waitFor().catch(async error => {
      console.error("Store failed to load", errors, (await page.locator("#notice").textContent()).slice(0, 140));
      throw error;
    });
    if (errors.length) throw Error(errors.join(", "));
    await page.evaluate(async ({ pub, module64, sourceLengths, settingsHash, ...config }) => {
      const { installChecklist, installPrivateRelease, verifyDecision, checklistMetrics, measureReleaseSizes } =
        await import("./private.mjs");
      const sizes = await measureReleaseSizes({ appId: config.app, buildSha256: config.buildSha256,
        bytes: Uint8Array.from(atob(module64), char => char.charCodeAt(0)), sourceLengths });
      const authority = await crypto.subtle.importKey("raw", Uint8Array.from(pub), "Ed25519", false, ["verify"]);
      const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
      const ports = new Map();
      window.deliver = ({ id, text }) => ports.get(id)?.postMessage(JSON.parse(text, (_, value) =>
        value?.octets ? Uint8Array.from(atob(value.octets), c => c.charCodeAt(0)) :
          Array.isArray(value?.entries) ? new Map(value.entries) : value));
      const state = window.testState = { decisions: [], started: [], outcomes: [], closed: 0 };
      window.measurementGrant = new AbortController();
      window.measurements = [];
      window.intervals = [];
      window.ended = 0;
      window.stopped = 0;
      let stage;
      window.install = mode => {
        stage?.abort();
        stage = new AbortController();
        const reader = mode === "wrong-reader" ? "u-" + "2".repeat(64) : config.reader;
        const mount = config.route === "first-party" ? installChecklist : installPrivateRelease;
        return Boolean(mount({
          ...config, authority, reader, signal: stage.signal,
          grants: new Set(["time.tick"]), pins: new Map(),
          route: mode === "wrong-route" ? (config.route === "reviewed" ? "service-roc" : "reviewed") :
            mode === "unreviewed" ? "uploaded" : config.route,
          buildSha256: mode === "wrong-hash" ? "0".repeat(64) : config.buildSha256,
          admissionId: mode === "wrong-approval" ? "content/raw-blake3-256." + "0".repeat(64) : config.admissionId,
          query: mode === "wrong-manifest" ? { ...config.query, pin: { ...config.query.pin,
            target: "content/raw-blake3-256." + "0".repeat(64) } } : config.query,
          approval: mode === "wrong-approval" ? "0".repeat(64) : config.approval,
          wallet: { owner: reader, keys, async append(receipt) {
            const event = JSON.parse(receipt.record);
            if (!await verifyDecision(keys.publicKey, receipt) || event.user !== reader ||
                event.app !== config.app || event.publisher !== config.publisher) return false;
            state.decisions.push([event.decision, event.selected]);
            return true;
          } },
          async connect() {
            const id = await window.openPort();
            const channel = new MessageChannel();
            ports.set(id, channel.port2);
            channel.port2.onmessage = event => window.sendPacket(id, event.data);
            return channel.port1;
          },
          mountMetrics: mode === "measured" ? checklistMetrics({
            signal: window.measurementGrant.signal, sizes, settingsHash,
            allowed: tags => tags.appId === config.app && tags.source === config.budget.source,
            publishFrames(tags, batch, signal) {
              window.intervals.push({ tags, batch });
              signal.addEventListener("abort", () => window.ended++, { once: true });
              return Promise.reject(Error("frame collector offline"));
            },
            publish(tags, row, signal) {
              window.measurements.push({ tags, row });
              signal.addEventListener("abort", () => window.stopped++, { once: true });
              throw Error("collector offline");
            },
          }) : mode === "no-metrics" ? undefined : ({ record, signal, region, budget }) => {
            const claim = JSON.parse(record);
            state.started.push([claim.app, claim.buildSha256, budget.source, region.isConnected]);
            region.textContent = "Private measurement panel";
            return {
              observe(receipt, metrics) {
                state.outcomes.push([receipt.outcome, !!metrics.startup]);
                throw Error("measurements offline");
              },
              close() { if (signal.aborted) state.closed++; },
            };
          },
        }));
      };
    }, { ...config, module64: Buffer.from(bytes).toString("base64"), settingsHash, sourceLengths });
  }
  const install = mode => page.evaluate(mode => window.install(mode), mode);
  const state = () => page.evaluate(() => window.testState);
  const detail = page.locator("#detail");
  const open = detail.getByRole("button", { name: approved ? "Open private app" : "Open private Checklist" });
  const player = detail.getByRole("region", { name: "Isolated app" });
  const start = player.getByRole("button", { name: "Start app" });
  const prompt = page.getByRole("dialog", { name: "App permissions" });
  const permissions = detail.getByRole("region", { name: "Standing app permissions" });
  const end = async () => {
    await player.getByRole("button", { name: "End session" }).tap();
    await player.waitFor({ state: "detached" });
  };
  const ready = () => player.getByText("Ready", { exact: true }).waitFor();
  const choose = id => page.locator('#cards [data-id="' + id + '"]').click();
  const unavailable = () => detail.getByText("Release unavailable.", { exact: true }).waitFor();
  await enter();
  await assert.rejects(install(), /private-store-required/);
  assert.equal(await open.count(), 0);
  privateHost = true;
  await enter();
  await install("wrong-reader");
  assert.equal(await open.count(), 0);
  await install();
  assert.match(await page.locator('#cards [aria-current="true"]').innerText(), /Private preview/);
  await open.evaluate(element => element.click());
  assert.equal(pairs.length, 0, "synthetic clicks cannot open the authenticated port");
  await choose(copy);
  assert.equal(await open.count(), 0, "identical upload bytes and claimed route do not opt in");
  assert.match(await detail.innerText(), /Download only/);
  await choose(f.app);
  invalidSession = true;
  await open.tap();
  await unavailable();
  invalidSession = false;
  if (approved) {
    await assert.rejects(install("unreviewed"), /private-release-required/);
    await install("wrong-hash");
    assert.equal(await open.count(), 0);
    for (const mode of ["wrong-route", "wrong-manifest"]) {
      await install(mode);
      await open.tap();
      await unavailable();
      assert.equal(await player.count(), 0);
    }
  }
  await install("wrong-approval");
  await open.tap();
  await unavailable();
  assert.equal(await player.count(), 0);
  assert.equal(workers, 0);
  assert.equal((await state()).started.length, 0);

  await install();
  await open.tap();
  await start.tap();
  await prompt.waitFor();
  assert.equal(workers, 0, "no guest worker before a trusted decision");
  await prompt.getByRole("checkbox", { name: "Receive clock ticks" }).check();
  await prompt.getByRole("button", { name: "Open with selected access" }).tap();
  await ready();
  const input = player.getByRole("textbox", { name: "App command" });
  const view = player.locator("pre");
  await input.fill("add one Milk <b>private</b>");
  await input.press("Enter");
  await ready();
  const first = await view.innerText();
  assert.match(first, /Milk <b>private<\/b>/);
  assert.equal(await view.locator("b,script,img").count(), 0);
  await input.fill("check one");
  await player.getByRole("button", { name: "Send touch" }).tap();
  await ready();
  assert.notEqual(await view.innerText(), first);
  await detail.getByRole("button", { name: "Verify demo 1" }).tap();
  await detail.getByText("Verified demo", { exact: true }).waitFor();
  assert.match(await detail.innerText(), /Restored the saved state/);
  assert.match(await detail.innerText(), /1 touch command in replay/);
  const sourceLink = detail.getByRole("link", { name: "View Roc source" });
  if (admissionRoute === "reviewed") {
    assert.match(await detail.innerText(), /Reviewed Wasm prebuilt/);
    assert.match(await detail.innerText(), /source not available/);
    assert.equal(await sourceLink.count(), 0);
  } else {
    if (approved) assert.match(await detail.innerText(), /Service-compiled Roc/);
    await sourceLink.tap();
    const code = detail.locator('pre[aria-label="Roc source text"]');
    await code.waitFor();
    assert.equal(await code.textContent(), new TextDecoder().decode(source));
  }
  assert.deepEqual(await state(), {
    decisions: [["grant", ["time.tick"]]], started: [[f.app, sha(bytes), f.runtime.budget.source, true]],
    outcomes: [["complete", true], ["complete", false], ["complete", false]], closed: 0,
  });
  await page.evaluate(() => { window.prior = [...document.querySelectorAll("#detail pre")]; });
  f.hide();
  await player.waitFor({ state: "detached" });
  assert.ok(pairs.at(-1).service.signal.aborted);
  assert.equal((await state()).closed, 1);
  assert.doesNotMatch(await detail.innerText(), /Private measurement panel|Milk/);
  assert.ok(await page.evaluate(() => window.prior.every(el => el.textContent === "")));
  assert.equal(await permissions.count(), 0, "withdrawal discards the old wallet view");
  f.hide(false);
  assert.equal(await player.count(), 0, "restoring identical bytes does not reopen a withdrawn session");

  // A restored publication needs a fresh decision. Host replacement dismisses an
  // outstanding permission request without signing or starting a worker.
  const before = workers;
  await open.tap();
  await start.tap();
  await prompt.waitFor();
  await install("no-metrics");
  await prompt.waitFor({ state: "detached" });
  assert.equal(workers, before);
  assert.equal((await state()).closed, 2);
  await open.tap();
  await start.tap();
  await prompt.getByRole("button", { name: "Open without access" }).tap();
  await ready();
  assert.deepEqual((await state()).decisions, [["grant", ["time.tick"]], ["deny", []]]);
  assert.equal((await state()).started.length, 2);
  await player.getByRole("button", { name: "End session" }).tap();
  await player.waitFor({ state: "detached" });
  // Withdrawing the measurement grant leaves play available.
  await install("measured");
  await open.tap();
  const dashboard = detail.getByRole("region", { name: "Run metrics" });
  await dashboard.waitFor();
  const size = async label => {
    const row = dashboard.getByRole("row", { name: label });
    const value = await row.locator("td").last().textContent();
    return Number(value.replaceAll(",", ""));
  };
  assert.equal(await size(/App source .3 files/), sourceLengths.reduce((total, n) => total + n, 0));
  assert.equal(await size(/Compiled Wasm/), bytes.length);
  const gzipBytes = await size(/Gzip of Wasm/);
  assert.ok(gzipBytes > 0 && gzipBytes < bytes.length);
  const scope = demoMeterScope(f.status.packet.record, settingsHash);
  assert.notEqual(scope.variantHash, demoMeterScope(f.status.packet.record).variantHash);
  await start.tap();
  await prompt.getByRole("button", { name: "Open without access" }).tap();
  await ready();
  assert.equal(await page.evaluate(() => window.intervals.length), 0);
  await page.evaluate(() => { window.observeCommand = true; });
  await input.fill("add one Milk");
  await input.press("Enter");
  await ready();
  await page.evaluate(() => { window.observeCommand = false; });
  const warm = dashboard.getByRole("row", { name: /V1 · Warm/ });
  assert.equal(await warm.locator("td").first().textContent(), "2");
  const samples = await page.evaluate(() => window.measurements);
  assert.equal(samples.length, 2);
  for (const { tags, row } of samples) {
    assert.equal(tags.appId, f.app);
    assert.equal(tags.buildSha256, sha(bytes));
    assert.equal(tags.source, f.runtime.budget.source);
    assert.equal(tags.cache, "warm");
    assert.equal(tags.variantHash, scope.variantHash);
    assert.ok(row.fuel > 0);
    assert.equal(row.outcome, "complete");
  }
  assert.ok(samples[0].row.firstInteractiveMs > 0);
  const intervals = await page.evaluate(() => window.intervals);
  const frames = intervals.flatMap(row => row.batch);
  assert.ok(frames.length >= 2 && frames.every(ms => Number.isFinite(ms) && ms > 0));
  const tags = { ...scope, source: f.runtime.budget.source, cache: "warm" };
  const collect = await sqliteMeter({ after: close => clean.push(close) }, tags);
  const options = { retentionMs: 900_000, capacity: 16, frameCapacity: 4096 };
  for (const row of intervals) {
    assert.deepEqual(row.tags, tags);
    assert.ok(row.batch.length > 0 && row.batch.length <= 256);
    assert.equal(await collect("listing-frames", [row.tags, row.batch],
      { at: null, options, durable: true, roles: ["write", "listing"] }), true);
  }
  const summary = await collect("report", [], { at: null, options, roles: ["aggregate"] });
  assert.equal(summary.metrics.frameMs.n, frames.length);
  assert.ok(summary.fps > 0);
  assert.equal(await dashboard.getByRole("row", { name: /Frame interval/ }).locator("td").first().textContent(),
    String(frames.length));
  assert.doesNotMatch(JSON.stringify(intervals), /Milk|sessionHash|privateKey|https:/);
  assert.doesNotMatch(JSON.stringify(samples) + await dashboard.innerText(), /Milk|sessionHash|privateKey|https:/);
  await page.evaluate(() => window.measurementGrant.abort());
  await dashboard.waitFor({ state: "detached" });
  assert.equal(await page.evaluate(() => window.stopped), 2);
  assert.equal(await page.evaluate(() => window.ended), intervals.length);
  await input.fill("add two Bread");
  await input.press("Enter");
  await ready();
  assert.match(await view.innerText(), /Bread/);
  assert.equal(await page.evaluate(() => window.measurements.length), 2);
  assert.equal(await page.evaluate(() => window.intervals.length), intervals.length);
  await player.getByRole("button", { name: "End session" }).tap();
  await player.waitFor({ state: "detached" });
  await open.tap();
  await start.waitFor();
  await choose(copy);
  assert.equal(await player.count(), 0);
  assert.equal(await open.count(), 0);
  // A fresh port and an unchanged authenticated reader should not turn
  // each launch into a new grant. Always start with a clean app snapshot.
  await choose(f.app);
  await install("no-metrics");
  await open.tap();
  await start.tap();
  const allowClock = async () => {
    await prompt.getByRole("checkbox", { name: "Receive clock ticks" }).check();
    await prompt.getByRole("button", { name: "Open with selected access" }).tap();
    await ready();
  };
  await allowClock();
  await input.fill("add original First session");
  await input.press("Enter");
  await ready();
  assert.match(await view.innerText(), /First session/);
  await end();
  const priorPorts = pairs.length;
  const reopen = async () => {
    await open.tap();
    await start.tap();
    await ready();
    assert.equal(await prompt.count(), 0);
    assert.doesNotMatch(await view.innerText(), /First session/);
  };
  await reopen();
  assert.equal(pairs.length, priorPorts + 1);
  await end();
  await choose(copy);
  assert.equal(await permissions.count(), 0);
  await choose(f.app);
  await reopen();
  assert.equal((await state()).decisions.length, 4);
  const grant = permissions.getByRole("article");
  assert.match(await grant.innerText(), /Receive clock ticks/);
  assert.equal(await grant.locator("dd").nth(1).innerText(), "4");
  await grant.getByRole("button", { name: /Revoke access for/ }).tap();
  await permissions.getByText("Grant revoked.", { exact: true }).waitFor();
  await end();
  await open.tap();
  await start.tap();
  await prompt.getByRole("combobox").selectOption("once");
  await allowClock();
  assert.equal(await grant.count(), 0);
  await end();
  await open.tap();
  await start.tap();
  await prompt.getByText("Allowed for one run (1)", { exact: true }).waitFor();
  assert.equal(await prompt.getByRole("checkbox", { name: "Receive clock ticks" }).isChecked(), false);
  await allowClock();
  assert.deepEqual((await state()).decisions.slice(3), [
    ["grant", ["time.tick"]], ["revoke", ["time.tick"]], ["grant", ["time.tick"]], ["grant", ["time.tick"]],
  ]);
  await end();

  // A reader can revoke from the original listing without reconnecting
  // to the release service or starting the app. Identical bytes confer no authority.
  const beforeReview = { ports: pairs.length, workers };
  await choose(copy);
  assert.equal(await permissions.count(), 0);
  await choose(f.app);
  assert.match(await grant.innerText(), /Receive clock ticks/);
  assert.equal(await grant.locator("dd").nth(1).innerText(), "1");
  await grant.getByRole("button", { name: /Revoke access for/ }).tap();
  await permissions.getByText("Grant revoked.", { exact: true }).waitFor();
  assert.equal(await grant.count(), 0);
  assert.equal(await player.count(), 0);
  assert.deepEqual({ ports: pairs.length, workers }, beforeReview);
  assert.deepEqual((await state()).decisions.slice(7), [["revoke", ["time.tick"]]]);
  await open.tap();
  await start.tap();
  assert.equal(await prompt.getByRole("checkbox", { name: "Receive clock ticks" }).isChecked(), false);
  await allowClock();
  await end();
  await install("no-metrics");
  assert.equal(await permissions.count(), 0, "a replacement installation has no prior wallet controls");
  await open.tap();
  await start.tap();
  await prompt.waitFor();
  await install("no-metrics");
  await prompt.waitFor({ state: "detached" });
  assert.deepEqual((await state()).decisions.slice(8), [["grant", ["time.tick"]]]);
  assert.deepEqual(errors, []);
  console.log("PASS private Store", admissionRoute, JSON.stringify({ build: sha(bytes), bytes: bytes.length,
    gzipBytes, workers, signedChoices: (await state()).decisions.length, silentReopens: 2, measured: samples.length, frames: frames.length, sessions: pairs.length, dashboardClosures: 2, withdrawn: true }));
} finally {
  await browser.close();
  for (const close of clean.reverse()) close();
}
