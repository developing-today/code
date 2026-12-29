// Trusted host fixture only. Every request including the simulated hosted
// checkout is intercepted. No external endpoint or provider credentials.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { PURCHASE_NOTICE } from "../player/isolation/purchase-view.mjs";
import { commitment, sign, verifies } from "../src/payments/signing.mjs";
import { purchaseFixture } from "./payments/purchase-fixture.mjs";
import { privateCheckoutBrowser } from "./payments/checkout-through-host.mjs";

const view = (await build({ entryPoints: ["player/isolation/purchase-view.mjs"], bundle: true, write: false,
  platform: "browser", format: "esm" })).outputFiles[0].text;
const origin = "https://wallet.test/", provider = "https://store.steampowered.com";
const cleanup = [];
const { buyer: pair, host: { service }, steam, state, ledger } = await purchaseFixture({
  after: callback => cleanup.push(callback),
});
const record = service.quote({ buyer: pair.id, method: "steam", sku: "pack", idempotency_key: "first",
  valid_until: Date.now() + 300_000 });
const id = commitment("purchase-intent", record);
let checkout;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const context = await browser.newContext({ viewport: { width: 390, height: 810 }, hasTouch: true });
  const page = await context.newPage();
  page.setDefaultTimeout(12_000);
  const errors = [], visits = [], attempts = [];
  page.on("pageerror", error => errors.push(String(error)));
  await context.route("**/*", route => {
    const request = route.request();
    if (request.url() === origin) return route.fulfill({ contentType: "text/html",
      headers: { "content-security-policy": "default-src 'self'; connect-src 'none'" },
      body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><main></main>' });
    if (request.url() === origin + "view.mjs")
      return route.fulfill({ contentType: "text/javascript", body: view });
    if (request.url() === checkout) {
      visits.push(request.headers().referer ?? null);
      return route.fulfill({ contentType: "text/html", body: '<!doctype html><p>Hosted fixture</p>' });
    }
    errors.push("unexpected navigation");
    return route.abort();
  });

  let url, returned = 0, approvals = 0, approved, unlock;
  let stopAfterStart = false, wrongReceipt = false, disapprove = false, stale = false, repriced = false;
  await page.exposeBinding("hostCall", async ({ frame }, method, ...args) => {
    assert.equal(frame.url(), origin);
    if (method === "quote") {
      const offer = service.quote(args[0]);
      return repriced ? { ...offer, price: "300" } : offer;
    }
    if (method === "validatesURL") return steam.validatesURL(...args);
    if (method === "approve") {
      const [intent] = args;
      assert.deepEqual(intent, record);
      ++approvals;
      if (approved) await new Promise(resolve => { unlock = resolve; approved(); });
      return sign(pair.key, disapprove ? "different-domain" : "purchase-intent", intent);
    }
    if (method === "start") {
      const [{ record: intent, signature }] = args;
      assert.equal(commitment("purchase-intent", intent), id);
      assert.equal(await verifies(pair.id, signature, "purchase-intent", intent), true);
      attempts.push(signature);
      const result = await service.start(args[0]);
      checkout = result.url;
      assert.ok(steam.validatesURL(checkout, id));
      if (stopAfterStart) throw Error("private-provider-reference");
      return url ? { ...result, url } : result;
    }
    assert.deepEqual(args, [id, pair.id]);
    if (method === "returned") {
      ++returned;
      return service.returned(...args);
    }
    assert.equal(method, "status");
    const receipt = service.status(...args);
    if (wrongReceipt) return { ...receipt, purchase_id: commitment("other", id) };
    return stale ? { purchase_id: id, status: "pending" } : receipt;
  });
  async function mount(options = {}) {
    return page.evaluate(async ({ record, provider, id, options }) => {
      const { showPurchase } = await import("./view.mjs");
      const session = new AbortController();
      let active = true, time = Date.now(), approvedRoute = true;
      const region = document.querySelector("main");
      try {
        const result = showPurchase(region, {
          record: { ...record, ...options }, buyer: record.buyer, signal: session.signal,
          method: { id: record.method, label: "Steam", origin: provider,
            validatesURL: (url, purchase) => approvedRoute && window.hostCall("validatesURL", url, purchase) },
          now: () => time, current: purchase => active && purchase === id,
          approve: intent => window.hostCall("approve", intent),
          service: Object.fromEntries(["quote", "start", "status", "returned"].map(name =>
            [name, (...args) => window.hostCall(name, ...args)])),
        });
        await result.ready;
        window.fixture = {
          expire() { time = record.valid_until; }, retire() { active = false; },
          revoke() { session.abort(); }, reroute() { approvedRoute = false; },
        };
        return result.purchase_id;
      } catch { return null; }
    }, { record, provider, id, options });
  }
  const text = () => page.locator("main").innerText();
  const button = name => page.getByRole("button", { name, exact: true });
  const accept = button("Accept terms and continue"), open = button("Open Steam checkout");
  const refresh = button("Refresh receipt"), resume = button("Resume checkout");
  const unavailable = page.getByText(/Purchase unavailable/);
  await page.goto(origin);
  // A display-only fixture guards exact large integers and text escaping.
  const unusual = { ...record, amount: "9007199254740993", label: 'Credits <img src=x onerror="window.leak=1">',
    price: "900719925474099301" };
  await page.evaluate(async ({ unusual, provider }) => {
    const { showPurchase } = await import("./view.mjs");
    await showPurchase(document.querySelector("main"), { record: unusual, buyer: unusual.buyer,
      signal: new AbortController().signal, current: () => true, approve: () => null, service: { status: () => null },
      method: { id: "steam", label: "Steam", origin: provider, validatesURL: () => false } }).ready;
  }, { unusual, provider });
  assert.equal(await page.locator("main strong").innerText(), PURCHASE_NOTICE);
  assert.match(PURCHASE_NOTICE, /no monetary value.*No withdrawal.*revocable/);
  assert.match(await text(), /USD 9007199254740993\.01/);
  assert.match(await text(), /9007199254740993 Credits <img/);
  assert.match(await text(), /Steam \(steam\)/);
  assert.equal(await page.locator("img, input, form, a").count(), 0);
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  assert.equal(await mount(), id);
  assert.match(await text(), /USD 2\.99/);
  assert.match(await text(), /30 Pending credits/);
  await accept.evaluate(node => node.click());
  assert.equal(approvals, 0);
  await page.locator("strong").evaluate(node => { node.textContent = "Different terms"; });
  await accept.tap();
  await unavailable.waitFor();
  assert.equal(approvals, 0);
  assert.equal(await mount({ notice: "" }), null);
  assert.equal(await mount({ buyer: "0".repeat(64) }), null);
  assert.equal(await mount({ minor_units: 7 }), null);

  // Expiry, account switch and a revoked session all retire a delayed
  // wallet signature before it can cross the service boundary.
  for (const action of ["expire", "retire", "revoke"]) {
    await mount();
    const entered = new Promise(resolve => { approved = resolve; });
    await accept.tap();
    await Promise.race([entered, unavailable.waitFor().then(() => { throw Error("approval not reached"); })]);
    await page.evaluate(action => window.fixture[action](), action);
    approved = null;
    unlock();
    if (action === "expire") await unavailable.waitFor();
    else await page.locator("main section").waitFor({ state: "hidden" });
    assert.equal(attempts.length, 0);
  }
  disapprove = true;
  await mount();
  await accept.tap();
  await unavailable.waitFor();
  assert.equal(attempts.length, 0);
  disapprove = false;

  // Simulate a lost response after the method accepted the exact intent.
  stopAfterStart = true;
  await refresh.tap();
  await accept.tap();
  await unavailable.waitFor();
  assert.doesNotMatch(await text(), /private-provider-reference/);
  assert.equal(attempts.length, 1);
  stopAfterStart = false;
  await refresh.tap();
  await resume.waitFor();
  for (url of ["javascript:alert(1)", "https://store.steampowered.com.attacker.test/",
    "https://user@store.steampowered.com/", provider + "/checkout/approvetxn/other/", checkout + "#bad"]) {
    await resume.tap();
    await unavailable.waitFor();
    assert.equal(await open.count(), 0);
    await refresh.tap();
    await resume.waitFor();
  }
  url = null;
  await resume.tap();
  await open.waitFor();
  repriced = true;
  await open.tap();
  await unavailable.waitFor();
  assert.equal(visits.length, 0);
  repriced = false;
  await refresh.tap();
  await resume.tap();
  await open.waitFor();
  await open.evaluate(node => node.click());
  assert.equal(visits.length, 0);
  await page.evaluate(() => window.fixture.reroute());
  await open.tap();
  await unavailable.waitFor();
  assert.equal(visits.length, 0);

  await page.reload();
  await mount();
  await resume.tap();
  await open.waitFor();
  assert.equal(await page.locator("a").count(), 0);
  await Promise.all([page.waitForURL(url => url.href === checkout), open.tap()]);
  assert.deepEqual(visits, [null]);
  assert.equal(new Set(attempts).size, 1);
  await page.goto(origin);
  await mount();
  assert.equal(returned, 0);
  await button("I returned from Steam").tap();
  await resume.waitFor();
  assert.equal(returned, 1);
  assert.match(await text(), /Waiting for the payment method/);
  await resume.tap();
  await open.waitFor();
  const starts = attempts.length;
  state.status = "Approved";
  const { status, tx_id: tx } = await service.returned(id, pair.id);
  assert.equal(status, "issued");
  assert.equal(state.captures, 1);
  assert.equal((await ledger.account(pair.id)).available, record.amount);
  await open.tap();
  await page.getByText(/Purchase complete/).waitFor();
  assert.deepEqual(visits, [null]);
  assert.equal(await open.count(), 0);
  assert.ok((await text()).includes(tx));
  await page.reload();
  await mount();
  assert.equal(attempts.length, starts);
  assert.equal(await page.getByRole("button").count(), 1);
  wrongReceipt = true;
  await refresh.tap();
  await unavailable.waitFor();
  assert.equal(await resume.count(), 0);
  wrongReceipt = false;
  state.status = "Refunded";
  const { reversal_tx_id: reversal } = await service.refresh(id);
  assert.ok(reversal);
  assert.equal((await ledger.account(pair.id)).available, "0");
  await refresh.tap();
  await page.getByText(/reversal is complete/).waitFor();
  assert.ok((await text()).includes(reversal));
  stale = true;
  await refresh.tap();
  await unavailable.waitFor();
  assert.equal(await resume.count(), 0);
  assert.deepEqual(errors, []);
  console.log("PASS private hosted purchase notice, buyer proof, safe redirect, retry and receipt recovery");
  await privateCheckoutBrowser(browser);
  await privateCheckoutBrowser(browser, { marketplace: true });
  await privateCheckoutBrowser(browser, { marketplace: true, interrupted: true });
} finally {
  await browser.close();
  for (const fn of cleanup.reverse()) await fn();
}
