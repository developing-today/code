// Exercise real HTTP requests from the trusted browser wallet with a
// private PublisherAccounts session. All transport stays in this fixture.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { PURCHASE_NOTICE } from "../../player/isolation/purchase-view.mjs";
import { sign } from "../../src/payments/signing.mjs";
import { checkoutFixture, endpoint, origin } from "./checkout-fixture.mjs";

export async function privateCheckoutBrowser(browser) {
  const cleanup = [];
  const context = await browser.newContext();
  try {
    const { open, state, offer, token, buyer, ledger, currency, policy } =
      await checkoutFixture({ after: fn => cleanup.push(fn) }, { exchangeWindow: 0 });
    let host = await open();
    const source = (await build({ entryPoints: ["src/payments/checkout-client.mjs"],
      bundle: true, write: false, platform: "browser", format: "esm" })).outputFiles[0].text;
    const start = origin + "/purchases";
    let checkout, returned, approvals = 0;
    const actions = [], errors = [];
    await context.addCookies([{ name: "__Host-launchpad", value: token, url: origin + "/",
      httpOnly: true, secure: true, sameSite: "Strict" }]);
    await context.route("**/*", async route => {
      const request = route.request(), url = request.url();
      if (url === start || url === returned) return route.fulfill({ contentType: "text/html",
        headers: { "content-security-policy": "default-src 'self'; connect-src 'self'" },
        body: "<!doctype html><main></main>" });
      if (url === origin + "/checkout.mjs") return route.fulfill({ contentType: "text/javascript", body: source });
      if (url === endpoint && request.method() === "POST") {
        const response = await host.fetch(new Request(url, { method: "POST",
          headers: await request.allHeaders(), body: request.postData() }));
        const action = request.postDataJSON().action;
        actions.push(action);
        const body = await response.text();
        if (action === "start") {
          checkout = JSON.parse(body).url;
          returned = new URL(checkout).searchParams.get("returnurl");
        }
        return route.fulfill({ status: response.status, headers: Object.fromEntries(response.headers), body });
      }
      if (url === checkout && !request.headers().referer)
        return route.fulfill({ contentType: "text/html", body: "<!doctype html>Hosted checkout fixture" });
      errors.push("unexpected request");
      return route.abort();
    });
    const page = await context.newPage();
    page.setDefaultTimeout(10_000);
    page.on("pageerror", () => errors.push("page error"));
    await page.exposeBinding("walletApprove", async ({ frame }, record) => {
      assert.equal(frame.url(), start);
      assert.equal(record.notice, PURCHASE_NOTICE);
      assert.equal(record.buyer, buyer.id);
      ++approvals;
      return sign(buyer.key, "purchase-intent", record);
    });
    let exchanges = 0;
    await page.exposeBinding("approveExchange", async ({ frame }, order, hold) => {
      assert.equal(frame.url(), returned);
      assert.equal(order.buyer, buyer.id);
      assert.equal(order.issuer, policy.owner);
      assert.equal(order.take.amount, "30");
      assert.equal(hold.ops[0].amount, "30");
      assert.equal(hold.ops[0].from, buyer.id);
      assert.equal(hold.ops[0].to, policy.owner);
      ++exchanges;
      return { buyerSignature: await sign(buyer.key, "currency-exchange", order),
        holdSignature: await sign(buyer.key, "intent", hold) };
    });
    async function mount() {
      return page.evaluate(async ({ buyer, offer, policy }) => {
        const { mountPrivateCheckout } = await import("/checkout.mjs");
        const purchase = new URL(location.href).searchParams.get("purchase_id");
        const handle = await mountPrivateCheckout(document.querySelector("main"), {
          buyer, balances: true, ...(purchase ? { purchase } : { offer }), signal: new AbortController().signal,
          method: { id: "steam", label: "Steam", origin: "https://store.steampowered.com" },
          approve: record => window.walletApprove(record),
          exchange: { policy, approve: (terms, hold) => window.approveExchange(terms, hold) }, current: id => !purchase || purchase === id,
        });
        await handle.ready;
        return handle.purchase_id;
      }, { buyer: buyer.id, offer, policy });
    }
    await page.goto(start);
    const id = await mount();
    await page.getByText(PURCHASE_NOTICE).waitFor();
    assert.equal(state.orderid, undefined);
    await page.getByRole("button", { name: "Accept terms and continue" }).click();
    await page.getByRole("button", { name: "Open Steam checkout" }).click();
    await page.getByText("Hosted checkout fixture").waitFor();
    assert.equal(state.captures, 0);
    state.status = "Approved";
    host = await open();
    await page.goto(returned);
    assert.equal(await mount(), id);
    assert.equal(state.captures, 0);
    await page.getByRole("button", { name: "I returned from Steam" }).click();
    await page.getByText(/Purchase complete/).waitFor();
    assert.equal(state.captures, 1);
    assert.equal(approvals, 1);
    await page.getByRole("button", { name: "View wallet balances" }).click();
    const balances = page.locator('dl[aria-label="Wallet balances"]');
    await balances.waitFor();
    assert.deepEqual(await balances.locator("dt").allTextContents(),
      ["Credits (credits)", "Pending credits (credits-p)"]);
    assert.deepEqual(await balances.locator("dd").allTextContents(),
      ["0 available, 0 held", "30 available, 0 held"]);
    await page.getByRole("button", { name: "Refresh receipt" }).click();
    await balances.waitFor({ state: "detached" });
    assert.equal((await ledger.account(buyer.id)).available, "30");
    assert.equal((await currency.account(buyer.id)).available, "0");
    await page.reload();
    assert.equal(await mount(), id);
    await page.getByText(/Purchase complete/).waitFor();
    assert.equal(actions.filter(a => a === "start").length, 1);
    assert.equal(actions.filter(a => a === "returned").length, 1);
    assert.ok(actions.includes("destination"));
    assert.equal(actions.filter(a => a === "review").length, 2);
    const review = page.getByRole("button", { name: "Review currency exchange" });
    const confirm = page.getByRole("button", { name: "Confirm exchange" });
    await review.click();
    await page.getByText("You give 30 Pending credits (credits-p).").waitFor();
    await page.getByText("You receive 30 Credits (credits).").waitFor();
    await page.getByRole("button", { name: "Keep current balance" }).click();
    assert.equal(exchanges, 0);
    await review.click();
    await page.getByText(/You give 30/).evaluate(node => { node.hidden = true; });
    await confirm.click();
    await page.getByText(/Exchange unavailable/).waitFor();
    assert.equal(exchanges, 0);
    await review.click();
    await confirm.click();
    await page.getByText("Exchange complete.").waitFor();
    await page.getByRole("button", { name: "View wallet balances" }).click();
    await balances.waitFor();
    assert.deepEqual(await balances.locator("dd").allTextContents(),
      ["30 available, 0 held", "0 available, 0 held"]);
    await currency.checkpoint();
    host = await open();
    await page.reload();
    assert.equal(await mount(), id);
    await review.click();
    await page.getByText("Exchange complete.").waitFor();
    assert.equal(await confirm.count(), 0);
    assert.equal(exchanges, 1);
    assert.equal(state.approvals, 1);
    assert.equal(actions.filter(a => a === "exchange-accept").length, 1);
    assert.equal((await host.history()).trace.plan(id).exchanged, "30");
    assert.equal((await ledger.account("revoked")).available, "30");
    assert.equal((await currency.account("issuance")).available, "-30");
    assert.equal(state.captures, 1);
    assert.deepEqual(errors, []);
    console.log("PASS explicit owner exchange, visible terms, bilateral approval, two balances and restart");
    console.log("PASS private session checkout, restored offer, one capture and separate registry balances");
  } finally {
    await context.close();
    for (const fn of cleanup.reverse()) await fn();
  }
}
