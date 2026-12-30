// Oracle: a private top-level host lists only the wallet's live decisions.
// Use real Ed25519 admission, a browser Worker and a blocked graph read.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { chromium } from "playwright-core";

const bundle = async options => Buffer.from((await build({
  ...options, bundle: true, write: false, format: "esm", platform: "browser",
})).outputFiles[0].contents);
const worker = await bundle({ entryPoints: ["player/isolation/worker.mjs"] });
const host = await bundle({ stdin: { resolveDir: process.cwd(), contents: [
  'export { createLaunchPolicy, verifyDecision } from "./player/isolation/launch.mjs";',
  'export { showLaunchGrants } from "./player/isolation/grant-view.mjs";',
  'export { buildSyntheticRocWasmBytes } from "./test/roc-wasm-fixture.mjs";',
].join("\n") } });
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const page = await browser.newPage({ viewport: { width: 400, height: 750 }, hasTouch: true, timezoneId: "UTC" });
  const errors = [];
  page.on("pageerror", error => errors.push(String(error)));
  await page.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin !== "https://access.test") return route.abort();
    if (url.pathname === "/") return route.fulfill({ contentType: "text/html",
      body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><main></main>',
      headers: { "content-security-policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'" },
    });
    if (!["/host.mjs", "/worker.mjs"].includes(url.pathname)) return route.abort();
    return route.fulfill({ contentType: "text/javascript", body: url.pathname === "/host.mjs" ? host : worker });
  });
  await page.goto("https://access.test/");
  const ref = "content/raw-blake3-256." + "a".repeat(64);
  await page.evaluate(async ref => {
    const { createLaunchPolicy, showLaunchGrants, buildSyntheticRocWasmBytes, verifyDecision } =
      await import("./host.mjs");
    const keys = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
    const issuer = await keys(), wallet = await keys();
    const region = document.querySelector("main");
    const journal = [], day = 86_400_000;
    let clock = Date.now(), session = new AbortController();
    const secret = '<img src=x onerror="alert(1)">private-secret\u202E';
    const makePolicy = user => createLaunchPolicy({
      user, keys: wallet, now: () => clock,
      prompt({ app, added }) {
        if (app === "denied") return null;
        return { selected: added, duration: app === "once" ? "once" : app === "brief" ? day : "until-revoked" };
      },
      append(receipt) {
        const { decision, app } = JSON.parse(receipt.record);
        if (app === "unsaved" && decision === "revoke") throw Error(secret);
        journal.push(receipt);
        return true;
      },
    });
    const policy = makePolicy("private-wallet");
    const view = showLaunchGrants(region, policy, session.signal);
    const fixture = {
      ready: false, halted: false,
      async open(app) {
        const reading = app === "reading";
        const wants = reading ? { requests: [{ id: "q", cap: "graph.get", args: { ref } }] } : {};
        const bytes = buildSyntheticRocWasmBytes({}, { wants: JSON.stringify(wants) });
        const buildSha256 = Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
          b => b.toString(16).padStart(2, "0")).join("");
        const record = JSON.stringify({
          schema: "id.roc.admission/v1", app, publisher: "peer", buildSha256,
          abi: "id.roc-web-wasm/v1", route: "reviewed", approval: buildSha256, expires: Date.now() + 120_000,
          explanation: secret, libraries: [], priv: {
            askedFor: app === "staggered" ? [
              { op: "time.tick", expires: clock + day },
              { op: "graph.get", ref, expires: clock + 2 * day },
            ] : reading ? [{ op: "graph.get", ref }] : [{ op: "time.tick" }],
            canAskFor: [], noAdditional: reading,
          },
        });
        const signed = await crypto.subtle.sign("Ed25519", issuer.privateKey, new TextEncoder().encode(record));
        const outcome = await policy.open({
          record, bytes, signature: new Uint8Array(signed), actions: [{ op: reading ? "effects" : "view" }],
        }, {
          authority: issuer.publicKey, grants: new Set(["time.tick", ref]), status: () => "active",
          budget: { timeMs: 15000 }, publicGraph: reading ? {
            policy: "public", resolve: (_, signal) => new Promise(resolve => {
              fixture.ready = true;
              signal.addEventListener("abort", () => { fixture.halted = true; resolve(null); }, { once: true });
            }),
          } : undefined,
        });
        return outcome.ok ? outcome.grant : outcome.reason;
      },
      async signedRevocation() {
        const receipt = journal.at(-1);
        const event = JSON.parse(receipt.record);
        return event.app === "reading" && event.decision === "revoke" &&
          await verifyDecision(wallet.publicKey, receipt);
      },
      advanceToExpiry() {
        clock += day - 30;
        view.refresh();
        clock += 30;
      },
      usage() {
        // The authenticated service supplies this projection. The browser
        // displays references and counts but cannot supply them to the worker.
        const [grant] = policy.list();
        showLaunchGrants(region, { ...policy, list: () => [{ ...grant,
          capability: ref, lastRecord: ref.replaceAll("a".repeat(64), "b".repeat(64)),
          scopeUses: { "time.tick": 7 },
        }] }, session.signal);
      },
      saved() {
        const [grant] = policy.list();
        let reads = 0;
        showLaunchGrants(region, {
          ...policy, list: () => [],
          saved: () => { reads++; return { grants: [grant], next: null }; },
        }, session.signal);
        fixture.savedReads = () => reads;
      },
      replace() {
        const previous = session;
        session = new AbortController();
        showLaunchGrants(region, makePolicy("other-wallet"), session.signal);
        previous.abort();
        view.refresh();
      },
      clear() { session.abort(); },
    };
    window.fixture = fixture;
  }, ref);
  const open = name => page.evaluate(name => window.fixture.open(name), name);
  const region = page.locator("main"), rows = region.locator("article");
  const row = name => rows.filter({ has: page.getByRole("heading", { name, exact: true }) });
  assert.match(await region.innerText(), /No standing app permissions/);
  assert.equal(await open("denied"), "no-grant");
  assert.equal(await open("once"), "once");
  assert.equal(await rows.count(), 0);
  assert.equal(await open("brief"), "standing");
  assert.equal(await open("stable"), "standing");
  assert.equal(await open("stable"), "standing");
  assert.equal(await rows.count(), 2);
  assert.equal(await row("stable").locator("dd").nth(1).innerText(), "2");
  assert.equal(await row("brief").locator("time").count(), 2);
  assert.match(await row("stable").innerText(), /When you revoke it/);
  assert.match(await row("stable").innerText(), /Receive clock ticks/);
  assert.doesNotMatch(await region.innerText(), /private-|<img/);
  assert.equal(await region.locator("img").count(), 0);
  await row("stable").getByRole("button").evaluate(button => button.click());
  assert.equal(await rows.count(), 2, "synthetic clicks cannot withdraw a grant");
  await page.evaluate(() => window.fixture.advanceToExpiry());
  await row("brief").waitFor({ state: "detached" });
  await region.getByRole("button", { name: "Refresh permissions" }).tap();
  assert.equal(await rows.count(), 1);

  // A grant with no outer expiry can still lose individual scopes.
  assert.equal(await open("staggered"), "standing");
  const staggered = row("staggered");
  assert.equal(await staggered.locator("li").count(), 2);
  assert.equal(await staggered.locator("dd").first().locator("time").count(), 1);
  await page.evaluate(() => window.fixture.advanceToExpiry());
  await staggered.getByText(/Receive clock ticks/).waitFor({ state: "detached" });
  assert.equal(await staggered.locator("code").textContent(), ref);
  await page.evaluate(() => window.fixture.advanceToExpiry());
  await staggered.waitFor({ state: "detached" });
  assert.equal(await rows.count(), 1);

  await page.evaluate(() => { window.result = window.fixture.open("reading"); });
  await page.waitForFunction(() => window.fixture.ready);
  const read = row("reading");
  assert.match(await read.innerText(), /cannot request additional access/);
  assert.equal(await read.locator("code").textContent(), ref);
  assert.equal(await read.locator("dd").nth(1).innerText(), "0");
  await read.getByRole("button").tap();
  assert.equal(await page.evaluate(() => window.result), "revoked");
  await page.getByText("Grant revoked.", { exact: true }).waitFor();
  assert.ok(await page.evaluate(() => window.fixture.halted && window.fixture.signedRevocation()));
  assert.equal(await rows.count(), 1);

  assert.equal(await open("unsaved"), "standing");
  await row("unsaved").getByRole("button").tap();
  await page.getByText(/revocation record could not be saved/).waitFor();
  assert.equal(await rows.count(), 1);
  assert.doesNotMatch(await region.innerText(), /private-|<img/);
  await page.evaluate(() => window.fixture.usage());
  assert.match(await region.innerText(), /Attempts in successful launches · 7/);
  await region.getByText("Signed usage records").tap();
  assert.ok((await region.innerText()).includes("Capability " + ref));
  assert.ok((await region.innerText()).includes("Latest use content/raw-blake3-256." + "b".repeat(64)));
  await page.evaluate(() => window.fixture.saved());
  await region.getByText("When you revoke it", { exact: true }).waitFor();
  // A null expiry must not be interpreted as a zero-delay timer.
  await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 100)));
  assert.equal(await page.evaluate(() => window.fixture.savedReads()), 1);
  await page.evaluate(() => window.fixture.replace());
  assert.match(await region.innerText(), /No standing app permissions/);
  await page.evaluate(() => window.fixture.clear());
  assert.equal(await region.textContent(), "");
  assert.deepEqual(errors, []);
  console.log("PASS standing grants, live usage, expiry, trusted withdrawal, storage failure and session cleanup");
} finally { await browser.close(); }
