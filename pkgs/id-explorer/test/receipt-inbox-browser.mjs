// Real private HTTP boundary and Chromium, SQLite journal, graph objects
// and isolated Ed25519 keys. No app or third-party origin receives a call.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { AccountNotifications } from "../src/account-notifications.mjs";
import { setupPhaseSigner } from "../src/payments/phase-signer.mjs";
import { contestPhase, reviewPhase } from "../src/payments/phase-verify.mjs";
import { sign } from "../src/payments/signing.mjs";
import { origin } from "./payments/checkout-fixture.mjs";
import { path, receiptFixture } from "./payments/receipt-fixture.mjs";

test("#32538 a wallet checks published recordings, escalates, signs late and contests a matching payment", async t => {
  const f = await receiptFixture(t);
  const { buyer, account, authority, unit, currency, load, state, route, first, second } = f;
  state.blocked.add(f.issue);
  const failed = await f.pay("declined", "999", "failed");
  await currency.checkpoint();
  const original = await currency.verify(first);
  const css = await readFile(new URL("../src/account-review.css", import.meta.url), "utf8");
  const source = (await build({ stdin: { resolveDir: process.cwd(), contents: `
    export { mountReceiptInbox } from "./src/payments/receipt-inbox.mjs";
    export { mountAccountReview } from "./src/account-review.mjs";
  ` },
    platform: "browser", format: "esm", bundle: true, write: false })).outputFiles[0].text;
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const context = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true });
  await context.addCookies([{ name: "__Host-launchpad", value: f.token, url: origin, secure: true, httpOnly: true }]);
  const page = await context.newPage();
  const url = origin + "/wallet", errors = [], calls = [], reads = [];
  page.setDefaultTimeout(8000);
  page.on("pageerror", () => errors.push("page error"));
  await context.route("**/*", async request => {
    const req = request.request();
    if (req.url() === url) return request.fulfill({ contentType: "text/html",
      headers: { "content-security-policy": "default-src 'self'; connect-src 'self'" },
      body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">' +
        '<link rel="stylesheet" href="/account.css"><main data-account-ui></main>' });
    if (req.url() === origin + "/account.css") return request.fulfill({ contentType: "text/css", body: css });
    if (req.url() === origin + "/inbox.mjs") return request.fulfill({ contentType: "text/javascript", body: source });
    if (req.url() !== origin + path) {
      errors.push("unexpected request");
      return request.abort();
    }
    const { action, input } = req.postDataJSON();
    reads.push([action, input.tx_id]);
    const response = await route.fetch(new Request(req.url(), { method: req.method(),
      headers: await req.allHeaders(), body: req.postData() }));
    return request.fulfill({ status: response.status, headers: Object.fromEntries(response.headers),
      body: await response.text() });
  });
  const signer = await setupPhaseSigner(f.journal, { user: account, active: id => id === state.wallet,
    ledger: selected => selected === unit && currency,
    sign(id, domain, record) {
      assert.equal(id, account);
      calls.push(domain);
      return sign(buyer.key, domain, record);
    } });
  await page.exposeBinding("trusted", async ({ frame }, method, tx_id, value, options) => {
    assert.equal(frame.url(), url);
    assert.equal(state.wallet, account);
    assert.ok(!state.blocked.has(tx_id));
    if (method === "load") return load(tx_id);
    if (method === "settings") return signer.settings();
    if (method === "escalate") {
      assert.equal(value.account, account);
      assert.equal(value.target, "both");
      assert.equal(value.digest, (await currency.verify(tx_id)).digest);
      calls.push("escalate");
      return sign(buyer.key, "escalate", value);
    }
    assert.equal(method, "manual");
    let fresh = await reviewPhase({ unit, tx_id, account, authority: authority.id, ...await load(tx_id) });
    if (fresh.action === "after" && value.action === "contest") fresh = contestPhase(fresh);
    for (const key of ["account", "authority", "tx_id", "action", "digest", "matches", "reason"])
      assert.equal(fresh[key], value[key]);
    return signer.manual(fresh, options);
  });
  const { publisher, accounts, cookie } = f;
  const { genesis, proof } = await accounts.namespaces.primary(publisher);
  // Node SQLite treats numbered parameters as named parameters. Expand
  // repeated positions for this local catalog as in the graph fixture.
  const { sql } = accounts.namespaces;
  accounts.namespaces.sql = (query, ...args) => {
    const params = [];
    const text = query.replace(/\?(\d+)/g, (_, i) => { params.push(args[i - 1]); return "?"; });
    return sql(text, ...(params.length ? params : args));
  };
  const notifications = new AccountNotifications(accounts, {
    operator: () => false, ceiling: () => "private",
    transactions: { ledger: currency, authority: authority.id, walletFor: f.wallet.walletFor,
      canRead: (id, ...args) => id === publisher && f.wallet.allowed(...args) },
  });
  await page.exposeBinding("inbox", async ({ frame }, op, data) => {
    assert.equal(frame.url(), url);
    assert.equal(op, "notifications");
    return notifications.handle(new Request(url, { method: "POST", headers: { origin, cookie } }), data);
  });
  await page.goto(url);
  async function mount(app) {
    await page.evaluate(async args => {
      window.retire?.();
      const { mountReceiptInbox, mountAccountReview } = await import("./inbox.mjs");
      const controller = new AbortController();
      window.retire = () => controller.abort();
      const main = document.querySelector("main");
      const receipts = { unit: args.unit, authority: args.authority,
        current: (account, unit) => account === args.account && unit === args.unit,
        phase: tx_id => ({ load: () => window.trusted("load", tx_id),
          signer: Object.fromEntries(["settings", "manual"].map(name =>
            [name, (...values) => window.trusted(name, tx_id, ...values)])) }),
        signEscalation: record => window.trusted("escalate", record.tx_id, record),
      };
      if (args.app) {
        const host = { principal: () => args.scope, call: window.inbox,
          transactions: { user: args.account, receipts } };
        window.switchWallet = () => { host.transactions.user = ""; };
        await mountAccountReview(main, { app: args.app, host, signal: controller.signal });
      } else {
        await mountReceiptInbox(main, { ...receipts, account: args.account, signal: controller.signal }).ready;
      }
    }, { unit, account, authority: authority.id, app,
      scope: { actor: publisher, namespace: genesis.id, era: proof.id } });
  }
  const button = name => page.getByRole("button", { name, exact: true });
  const tap = name => button(name).tap();
  const wait = text => page.getByText(text, { exact: true }).first().waitFor();
  const open = async tx_id => {
    await page.locator("article").filter({ hasText: tx_id }).getByText("Review receipt").tap();
    await wait("Recording verified.");
    await wait("Result matches the signed intent.");
  };
  const card = id => page.locator("article").filter({ hasText: id.slice(-12) });
  const review = id => card(id).getByRole("button", { name: "Review receipt" }).tap();
  await mount("pm");
  assert.equal(await card(failed).getByRole("button", { name: "Review receipt" }).count(), 0);
  await review(second);
  await wait("Recording verified.");
  await wait("Result matches the signed intent.");
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  assert.deepEqual(reads, [["locate", second], ["verify", second], ["locate", second]]);
  assert.deepEqual(calls, []);
  state.blocked.add(second);
  await tap("Sign receipt");
  await wait("Review unavailable. Refresh to check this wallet again.");
  assert.deepEqual(calls, []);
  state.blocked.delete(second);
  await tap("Refresh");
  await wait("Transaction failed");
  assert.equal(await button("Sign receipt").count(), 0);
  state.blocked.add(second);
  await review(second);
  await page.getByText(/Could not confirm this action/).waitFor();
  assert.equal(reads.length, 4);
  state.blocked.delete(second);
  await mount();
  assert.equal(await button("Review receipt").count(), 2);
  await wait("Deadline passed. Still awaiting your response.");
  await open(first);
  await page.getByText("Publication checks", { exact: true }).tap();
  await wait("checkpoint · verified");
  await wait("Signatures · unsigned");
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  const escalate = "Sign escalation to world owners and site admins";
  await button(escalate).evaluate(el => el.click());
  assert.deepEqual(calls, []);
  await tap(escalate);
  await wait("Escalated to world owners and site admins.");
  assert.equal(await button("Review receipt").count(), 2);
  assert.equal((await currency.escalations(f.owner.id)).items.length, 1);
  await open(first);
  assert.equal(await button(escalate).count(), 0);
  await tap("Sign receipt");
  await wait("Receipt signed");
  await tap("Back to receipts");
  await wait("Choose a receipt to review.");
  assert.equal(await button("Review receipt").count(), 1);
  assert.equal((await currency.escalations(f.owner.id)).items.length, 0);
  const verified = await currency.verify(first);
  assert.equal(verified.recording, original.recording);
  assert.equal(verified.receipts.find(r => r.account === account).evidence.record.detail.late, true);
  await mount("id");
  await review(first);
  await wait("No pending receipt for this transaction.");
  assert.equal(await button("Sign receipt").count(), 0);
  await review(second);
  await wait("Result matches the signed intent.");
  await page.evaluate(() => window.switchWallet());
  await tap("Sign receipt");
  await page.locator(".account-review").waitFor({ state: "detached" });
  assert.deepEqual(calls, ["escalate", "after"]);
  await mount("id");
  await review(second);
  await wait("Result matches the signed intent.");
  await tap(escalate);
  await wait("Escalated to world owners and site admins. Refresh to check the queue.");
  assert.deepEqual(reads.slice(-2), [["locate", second], ["escalate", second]]);
  assert.equal((await currency.pendingReceipt(account, second)).item.escalations.length, 1);
  await tap("Refresh receipt");
  await wait("Result matches the signed intent.");
  assert.equal(await button(escalate).count(), 0);
  await tap("Contest this receipt");
  await tap("Sign contestation");
  await wait("Select a reason before signing.");
  await page.getByLabel("Reason").selectOption("unauthorized");
  await tap("Sign contestation");
  await wait("Contestation recorded");
  await tap("Refresh receipt");
  await wait("No pending receipt for this transaction.");
  await mount();
  await wait("No pending receipts on this page.");
  assert.equal((await currency.verify(second)).contests.length, 1);
  assert.deepEqual(calls, ["escalate", "after", "escalate", "contest"]);
  assert.equal((await currency.queue(f.seller.id)).items.length, 2);
  state.wallet = f.seller.id;
  await tap("Refresh receipts");
  await wait("Could not confirm this receipt. Reload to check its current state.");
  await page.evaluate(() => window.retire());
  assert.equal(await page.locator("main").innerText(), "");
  assert.deepEqual(errors, []);
});
