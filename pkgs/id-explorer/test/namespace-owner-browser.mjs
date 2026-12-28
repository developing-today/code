// Private Chromium + workerd oracle. PM and ID read one authenticated
// inbox, with no reporter, signer, evidence or cookie exposed to the page.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { ownerFixture, proof } from "./namespace-owner-fixture.mjs";

test("Chromium: an owner sees the extended deadline in PM and ID, stale cards deny access", async t => {
  const f = await ownerFixture(t);
  const { owner, admin, reporter, act, file, screen, send, scope } = f;
  const { caseId } = await file();
  const accepted = await screen(caseId);
  const bundle = (await build({ entryPoints: ["src/account-review.mjs"], bundle: true,
    format: "esm", platform: "browser", write: false })).outputFiles[0].text;
  const css = await readFile(new URL("../src/account-review.css", import.meta.url), "utf8");
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  t.after(() => browser.close());
  const errors = [];
  async function surface(app, user) {
    const page = await browser.newPage({ hasTouch: true, viewport: { width: 375, height: 812 },
      locale: "en-US", timezoneId: "America/Chicago" });
    const site = "https://" + app + ".test";
    page.setDefaultTimeout(8000);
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
    await page.goto(site + "/account");
    await page.evaluate(async ({ app, actor }) => {
      const { mountAccountReview } = await import("/view.mjs");
      const host = { principal: () => ({ actor }), call: window.inbox };
      await mountAccountReview(document.querySelector("main"), { app, host, signal: new AbortController().signal });
    }, { app, actor: user.actor });
    return page;
  }
  const button = (page, name) => page.getByRole("button", { name, exact: true });
  const body = page => page.locator("main").innerText();
  const pm = await surface("pm", owner);
  await pm.getByText("Namespace dispute opened").waitFor();
  const old = await pm.getByText(/Evidence due/).innerText();
  await act(admin, "extend", { caseId, rationale: "Reviewed" });
  await button(pm, "View namespace notice").tap();
  await pm.getByText(accepted.id, { exact: true }).waitFor();
  await pm.getByText(scope.namespace, { exact: true }).waitFor();
  const next = await pm.getByRole("region", { name: "Review" }).getByText(/Evidence due/).innerText();
  assert.notEqual(old, next);
  await button(pm, "Mark read").tap();
  await pm.getByText("Evidence deadline extended").waitFor();
  const id = await surface("id", owner);
  await id.getByText("1 unread on this page").waitFor();
  assert.equal(await id.getByText(next, { exact: true }).count(), 2);
  assert.equal(await id.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
  const visible = await body(id);
  for (const secret of [reporter.actor, admin.actor, caseId, proof(3), "Reviewed", "abuse"])
    assert.equal(visible.includes(secret), false);
  const other = await surface("id", reporter);
  await other.getByText("No notifications to show.").waitFor();
  await send(admin, "restrict", owner.actor);
  await button(id, "View namespace notice").first().tap();
  await id.getByText(/Could not confirm this action/).waitFor();
  assert.equal((await body(id)).includes("Maple"), false);
  assert.deepEqual(errors, []);
});
