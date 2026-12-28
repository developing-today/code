// Authenticated SQLite workerd and private ID/PM origins. The harness
// controls presentation only. No provider, public route or wallet key.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { signControl } from "../src/namespace-control-signatures.mjs";
import { transactionFixture } from "./transaction-fixture.mjs";

test("#32438 #32561 ID and PM deliver scoped transaction notices with per-wallet settings", async t => {
  const f = await transactionFixture(t);
  const { payer, seller, send, change, settled, failed, staged } = f;
  const bundle = (await build({ entryPoints: ["src/account-review.mjs"], bundle: true,
    format: "esm", platform: "browser", write: false })).outputFiles[0].text;
  const css = await readFile(new URL("../src/account-review.css", import.meta.url), "utf8");
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const context = await browser.newContext({ hasTouch: true, viewport: { width: 375, height: 812 } });
  const errors = [], opened = [];
  let approvals = 0;
  async function surface(app, user, broken = false, shared = false) {
    const page = await context.newPage();
    const site = "https://" + app + ".test";
    page.setDefaultTimeout(7000);
    page.on("pageerror", () => errors.push("page error"));
    await page.route("**/*", route => {
      const url = route.request().url();
      if (url === site + "/account") return route.fulfill({ contentType: "text/html",
        body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">' +
          '<link rel="stylesheet" href="/style.css"><main data-account-ui></main>',
        headers: { "content-security-policy": "default-src 'self'; connect-src 'none'", "cache-control": "no-store" } });
      if (url === site + "/view.mjs") return route.fulfill({ contentType: "text/javascript", body: bundle });
      if (url === site + "/style.css") return route.fulfill({ contentType: "text/css", body: css });
      if (url === site + "/favicon.ico") return route.fulfill({ status: 204 });
      errors.push("unexpected network");
      return route.abort();
    });
    await page.exposeBinding("inbox", async ({ frame }, op, data) => {
      assert.equal(frame.url(), site + "/account");
      assert.equal(op, "notifications");
      assert.equal(data.owner, user.actor);
      return send(user, "notify", data);
    });
    await page.exposeBinding("showTransaction", async ({ frame }, row) => {
      assert.equal(frame.url(), site + "/account");
      assert.equal(row.destination, "transaction");
      opened.push(row.tx_id);
    });
    const scope = await send(user, "principal");
    if (shared) await page.exposeBinding("approve", async ({ frame }, command) => {
      assert.equal(frame.url(), site + "/account");
      assert.equal(command.operation, "set-transaction-notifications");
      assert.equal(command.actor, user.actor);
      assert.equal(command.data.wallet, user.id);
      ++approvals;
      return signControl(user.key, command);
    });
    await page.goto(site + "/account");
    await page.evaluate(async ({ app, actor, wallet, broken, scope }) => {
      const { mountAccountReview } = await import("/view.mjs");
      const controller = new AbortController();
      const host = { principal: () => ({ actor, ...scope }), call: window.inbox,
        ...(window.approve && { sign: event => window.approve(event) }),
        open: row => window.showTransaction(row), transactions: {
          user: wallet, label: "Private wallet",
          ...(broken && { store: { read: async () => { throw Error("unavailable"); } } }),
        } };
      window.retire = () => controller.abort();
      await mountAccountReview(document.querySelector("main"), { app, host, signal: controller.signal });
    }, { app, actor: user.actor, wallet: user.id, broken, scope });
    return page;
  }
  const button = (p, name) => p.getByRole("button", { name, exact: true });
  const tap = (p, name) => button(p, name).tap();
  const cards = p => p.locator("article");
  const card = (p, id) => cards(p).filter({ hasText: id.slice(-12) });
  async function expectOnly(p, id) {
    await card(p, id).first().waitFor();
    assert.equal(await cards(p).count(), 1);
  }
  const id = await surface("id", payer);
  const queue = () => send(payer, "queue");
  const before = await queue();
  assert.equal(await cards(id).count(), 4);
  assert.equal(await id.getByText("Transaction failed", { exact: true }).count(), 1);
  assert.ok(await id.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  const body = await id.locator("main").innerText();
  for (const forbidden of [payer.id, seller.id, "private instructions", "underfunded", "signature", "counterparties"])
    assert.ok(!body.includes(forbidden));
  async function choose(name) {
    await tap(id, "Transaction settings");
    const enabled = id.getByLabel("Enable transaction notifications");
    await enabled.waitFor();
    if (name) {
      await enabled.check();
      await id.getByLabel(name, { exact: true }).check();
    } else await enabled.uncheck();
    await tap(id, "Save preferences");
    await id.getByText("Preferences saved.", { exact: true }).waitFor();
    await tap(id, "Back to inbox");
  }
  await choose("Failures only");
  await expectOnly(id, failed);
  await tap(id, "Mark read");
  await button(id, "Mark unread").waitFor();
  const second = await surface("id", payer);
  await expectOnly(second, failed);
  const pm = await surface("pm", payer);
  assert.equal(await cards(pm).count(), 4);
  await card(pm, failed).getByRole("button", { name: "Mark unread" }).waitFor();
  await tap(id, "Open transaction");
  await id.getByText("Opened the selected record.").waitFor();
  assert.deepEqual(opened, [failed]);
  await choose("Multi-stage transactions");
  await expectOnly(id, staged);
  await choose("Transactions with an offline party");
  await expectOnly(id, settled);
  await change({ blocked: settled });
  await tap(id, "Open transaction");
  await id.getByText(/Could not confirm this action/).waitFor();
  assert.deepEqual(opened, [failed]);
  await change({ blocked: null });
  await choose(null);
  await id.getByText("No notifications to show.").waitFor();
  assert.equal(await cards(id).count(), 0);
  const disabled = await surface("id", payer);
  assert.equal(await cards(disabled).count(), 0);
  const different = await surface("id", seller);
  assert.equal(await cards(different).count(), 2);
  assert.equal(await card(different, failed).count(), 0);
  const broken = await surface("id", seller, true);
  assert.equal(await cards(broken).count(), 0);
  await broken.getByText("Could not refresh transaction notices.").waitFor();
  // The first signed panel preserves a local opt-out. A deliberate save
  // shares it across separate ID and PM origins, even after a restart.
  const sharedID = await surface("id", payer, false, true);
  const sharedPM = await surface("pm", payer, false, true);
  assert.equal(await cards(sharedID).count(), 0);
  assert.equal(await cards(sharedPM).count(), 4);
  assert.equal(approvals, 0);
  const save = "Sign and save preferences";
  await tap(sharedID, "Transaction settings");
  await tap(sharedPM, "Transaction settings");
  await tap(sharedID, save);
  await sharedID.getByText("Preferences saved.").waitFor();
  assert.equal(approvals, 1);
  await sharedPM.getByLabel("Failures only").check();
  await tap(sharedPM, save);
  await sharedPM.getByText(/Could not confirm the save/).waitFor();
  assert.equal(approvals, 1);
  await tap(sharedPM, "Reload preferences");
  const enabled = sharedPM.getByLabel("Enable transaction notifications");
  await enabled.waitFor();
  assert.equal(await enabled.isChecked(), false);
  await enabled.check();
  await sharedPM.getByLabel("Failures only").check();
  await tap(sharedPM, save);
  await sharedPM.getByText("Preferences saved.").waitFor();
  assert.equal(approvals, 2);
  await f.restart();
  await tap(sharedID, "Back to inbox");
  await expectOnly(sharedID, failed);
  await tap(sharedPM, "Back to inbox");
  await expectOnly(sharedPM, failed);
  assert.equal(await queue(), before);
  await pm.evaluate(() => window.retire());
  assert.equal(await pm.locator("main").innerText(), "");
  assert.deepEqual(errors, []);
});
