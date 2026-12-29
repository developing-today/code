// Private connected-host proof. Both signing keys and the Wasm fixtures
// belong to this exercise. No published route or external requests.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const bundle = async options => Buffer.from((await build({
  ...options, bundle: true, write: false, format: "esm", platform: "browser",
})).outputFiles[0].contents);
const worker = await bundle({ entryPoints: ["player/isolation/worker.mjs"] });
const host = await bundle({ stdin: { resolveDir: process.cwd(), contents: [
  'export { connectedRelease } from "./src/connected-release.mjs";',
  'export { createLaunchPolicy, verifyDecision } from "./player/isolation/launch.mjs";',
  'export { launchDialog } from "./player/isolation/launch-dialog.mjs";',
].join("\n") } });
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const page = await browser.newPage({ viewport: { width: 400, height: 800 }, hasTouch: true });
  const errors = [];
  page.on("pageerror", error => errors.push(String(error)));
  await page.route("**/*", route => {
    switch (route.request().url()) {
      case "https://wallet.test/":
        return route.fulfill({ contentType: "text/html", body:
          '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><main><button>Guest surface</button></main>',
          headers: { "content-security-policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'" } });
      case "https://wallet.test/host.mjs": return route.fulfill({ contentType: "text/javascript", body: host });
      case "https://wallet.test/worker.mjs": return route.fulfill({ contentType: "text/javascript", body: worker });
      default: return route.abort();
    }
  });
  const dialog = page.getByRole("dialog", { name: "App permissions" });
  const toggle = dialog.getByRole("checkbox", { name: "Receive clock ticks" });
  const accept = dialog.getByRole("button", { name: "Open with selected access" });
  const deny = dialog.getByRole("button", { name: "Open without access" });
  const inert = () => page.locator("main").evaluate(node => node.inert);
  const state = () => page.evaluate(() => window.state());
  async function start({ wallet = true, clock = true } = {}) {
    await page.goto("https://wallet.test/");
    const bytes = buildSyntheticRocWasmBytes({}, clock ? {} : { wants: "{}" });
    const hash = await page.evaluate(async ({ raw, wallet, clock }) => {
      const { connectedRelease, createLaunchPolicy, verifyDecision, launchDialog } = await import("./host.mjs");
      const keyPair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
      const issuer = await keyPair(), keys = await keyPair();
      const sha = async data => Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", data)),
        n => n.toString(16).padStart(2, "0")).join("");
      const encode = text => new TextEncoder().encode(text);
      const bytes = new Uint8Array(raw), buildSha256 = await sha(bytes);
      const identity = { app: "clock", publisher: "fixture", buildSha256 };
      const record = JSON.stringify({ ...identity, schema: "id.roc.admission/v1", abi: "id.roc-web-wasm/v1",
        route: "first-party", approval: buildSha256, expires: Date.now() + 120000, libraries: [],
        priv: { askedFor: [{ op: "time.tick" }], canAskFor: [], noAdditional: true },
        explanation: "<button>Forged approval</button>" });
      const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", issuer.privateKey, encode(record)));
      const actions = clock ? [{ op: "tick", interval: 50, now: 100 }, { op: "records" }] : [{ op: "records" }];
      const display = launchDialog(document.querySelector("main"));
      let live = true, refresh, prompts = 0;
      const starts = [], decisions = [];
      const catalog = {
        published: (app, publisher, hash) => live && app === identity.app &&
          publisher === identity.publisher && hash === buildSha256,
        watchPublication(app, callback) { refresh = callback; return () => { refresh = null; }; },
      };
      const launchPolicy = createLaunchPolicy({
        user: "alice", keys,
        prompt(model, signal) {
          if (++prompts > 1) throw Error("unexpected second prompt");
          return display(model, signal);
        },
        async append(receipt) {
          if (!await verifyDecision(keys.publicKey, receipt)) return false;
          const event = JSON.parse(receipt.record);
          if (event.user !== "alice" || event.app !== identity.app || event.publisher !== identity.publisher ||
              event.buildSha256 !== buildSha256 || event.admission !== await sha(encode(record))) return false;
          decisions.push({ id: await sha(encode(receipt.record)), decision: event.decision, selected: event.selected });
          return true;
        },
      });
      const release = connectedRelease(catalog, identity, {
        authority: issuer.publicKey, status: () => "active", releaseSignal: new AbortController().signal,
        grants: new Set(["time.tick"]), launchPolicy: wallet ? launchPolicy : undefined,
        budget: { source: "connected-wallet", timeMs: 15000 },
        createWorker() {
          const start = { receipts: decisions.length };
          starts.push(start);
          const worker = new Worker("./worker.mjs", { type: "module" });
          const send = worker.postMessage.bind(worker);
          worker.postMessage = (payload, transfer) => {
            start.allowed = [...payload.admission.allowed];
            send(payload, transfer);
          };
          return worker;
        },
      });
      window.state = () => ({ prompts, starts, decisions, grants: launchPolicy.list(), cached: release.hasArtifact() });
      window.hide = () => { live = false; refresh(); };
      window.warm = (tamper = false) => {
        bytes.fill(0);
        const copy = signature.slice();
        if (tamper) copy[0] ^= 1;
        return release.run({ record, signature: copy, actions });
      };
      window.wrongPublisher = async () => {
        const other = JSON.stringify({ ...JSON.parse(record), publisher: "other" });
        const proof = await crypto.subtle.sign("Ed25519", issuer.privateKey, encode(other));
        return release.run({ record: other, signature: new Uint8Array(proof), actions });
      };
      window.initial = release.run({ bytes, signature, record, actions });
      return buildSha256;
    }, { raw: Array.from(bytes), wallet, clock });
    if (wallet) {
      await dialog.waitFor();
      assert.equal(await dialog.evaluate(node => node.matches(":modal")), true);
      assert.equal(await inert(), true);
      assert.equal(await dialog.locator("small").textContent(), "Verified build " + hash);
      assert.match(await dialog.innerText(), /App clock · Publisher fixture/);
      assert.equal(await dialog.locator("aside bdi").textContent(), "<button>Forged approval</button>");
      assert.equal(await dialog.locator("aside button").count(), 0);
      assert.equal(await toggle.isChecked(), false);
    }
  }
  async function finish() {
    const result = await page.evaluate(() => window.initial);
    assert.equal(await page.locator("dialog").count(), 0);
    assert.equal(await inert(), false);
    return result;
  }
  const pending = { prompts: 1, starts: [], decisions: [], grants: [], cached: false };
  const granted = { receipts: 1, allowed: ["time.tick"] };
  function tick(result) {
    assert.equal(result.ok, true, result.reason);
    assert.equal(result.grant, "standing");
    assert.equal(JSON.parse(result.results[0]).steps, 1);
    assert.equal(result.metering.effects, 1);
  }

  await start();
  await toggle.tap();
  await accept.evaluate(node => node.click());
  assert.equal(await dialog.isVisible(), true);
  assert.deepEqual(await state(), pending);
  await accept.tap();
  tick(await finish());
  const cold = await state();
  assert.deepEqual(cold.starts, [granted]);
  assert.equal(cold.cached, true);
  assert.equal(cold.grants.length, 1);
  assert.equal(cold.grants[0].uses, 1);
  assert.deepEqual(cold.decisions, [{ id: cold.grants[0].id, decision: "grant", selected: ["time.tick"] }]);
  tick(await page.evaluate(() => window.warm()));
  const warm = await state();
  assert.equal(warm.prompts, 1);
  assert.deepEqual(warm.decisions, cold.decisions);
  assert.deepEqual(warm.starts, [granted, granted]);
  assert.equal(warm.grants[0].id, cold.grants[0].id);
  assert.equal(warm.grants[0].uses, 2);
  assert.equal((await page.evaluate(() => window.warm(true))).reason, "admission");
  assert.equal((await page.evaluate(() => window.wrongPublisher())).reason, "revoked");
  assert.deepEqual((await state()).starts, warm.starts);

  await start({ clock: false });
  await toggle.tap();
  await deny.tap();
  const self = await finish();
  assert.equal(self.ok, true, self.reason);
  assert.equal(self.grant, "no-grant");
  assert.equal(JSON.parse(self.results[0]).steps, 0);
  const denied = await state();
  assert.deepEqual(denied.starts, [{ receipts: 1, allowed: [] }]);
  assert.deepEqual(denied.grants, []);
  assert.deepEqual(denied.decisions.map(({ decision, selected }) => [decision, selected]), [["deny", []]]);

  await start();
  await deny.tap();
  assert.equal((await finish()).reason, "capability");
  assert.deepEqual((await state()).grants, []);

  await start({ wallet: false });
  assert.equal((await finish()).reason, "capability");
  assert.deepEqual(await state(), { ...pending, prompts: 0, starts: [{ receipts: 0, allowed: [] }] });

  await start();
  await toggle.tap();
  await page.evaluate(() => window.hide());
  const hidden = await finish();
  assert.equal(hidden.reason, "revoked");
  assert.equal(hidden.metering.partial, true);
  assert.deepEqual(await state(), pending);
  assert.deepEqual(errors, []);
  console.log("PASS connected wallet touch, app-self denial, no wallet, signed warm carry, release binding and mid-prompt hide");
} finally { await browser.close(); }
