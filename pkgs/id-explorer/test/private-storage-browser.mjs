// Two independent Chromium profiles sign in through the store and talk
// only to the private fixture. No exposed binding supplies a browser role,
// a session, an approval or an allowance result.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { digest } from "../graph/pack.mjs";
import { readFile } from "node:fs/promises";
import { endpoint, item, origin, storageFixture } from "./private-storage-fixture.mjs";

export async function privateStorageBrowser(browser) {
  const after = [], errors = [];
  try {
    const f = await storageFixture({ after: fn => after.push(fn) });
    const css = await readFile(new URL("../src/account-review.css", import.meta.url), "utf8");
    const modules = new Map();
    for (const [path, file] of [["/storage.mjs", "player/isolation/private-storage.mjs"],
      ["/review.mjs", "src/account-review.mjs"],
      ["/try/store/account.mjs", "store/account.mjs"], ["/try/store/device-id.mjs", "store/device-id.mjs"]]) {
      const bundle = await build({ entryPoints: [file], external: ["/try/*"],
        bundle: true, write: false, platform: "browser", format: "esm" });
      modules.set(origin + path, bundle.outputFiles[0].text);
    }
    const file = item(180000);
    async function login() {
      const context = await browser.newContext({ viewport: { width: 360, height: 780 }, hasTouch: true });
      after.push(() => context.close());
      const page = await context.newPage();
      page.setDefaultTimeout(10000);
      page.on("pageerror", () => errors.push("page error"));
      let id;
      await context.route("**/*", async route => {
        const req = route.request(), url = req.url();
        if (url === origin + "/") return route.fulfill({ contentType: "text/html",
          headers: { "content-security-policy": "default-src 'self'; connect-src 'self'; style-src 'unsafe-inline'" },
          body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1">' +
            '<style>' + css + '</style><main data-account-ui></main><dialog id="modal"><div id="form"></div></dialog>' });
        if (modules.has(url)) return route.fulfill({ contentType: "text/javascript", body: modules.get(url) });
        if (url === origin + "/favicon.ico") return route.fulfill({ status: 204 });
        if (url === origin + "/try/player/profile") {
          const actor = await f.accounts.actor(new Request(url, { headers: await req.allHeaders() }));
          return route.fulfill({ json: { id: actor.id } });
        }
        if (req.method() === "POST") {
          const request = new Request(url, { method: "POST", headers: await req.allHeaders(), body: req.postData() });
          if (url === endpoint || url === origin + "/try/store/auth") {
            const response = await (url === endpoint ? f.host.fetch(request) : f.accounts.handle(request));
            const body = await response.text();
            if (url !== endpoint && req.postDataJSON().op === "finish" && response.ok) id = JSON.parse(body).id;
            return route.fulfill({ status: response.status, headers: Object.fromEntries(response.headers), body });
          }
          // Stand in for the trusted file transport, with a known payload.
          // The service authenticates each actual cookie before any operation.
          if (url === origin + "/fixture/file") {
            const { action, namespace } = req.postDataJSON();
            try {
              const files = await f.host.bind(request);
              if (action === "store") files.store(namespace, file);
              else if (action === "serve") assert.deepEqual((await files.serve(namespace, file.object)).bytes, file.bytes);
              else files.request(namespace, file.object, action);
              return route.fulfill({ status: 204 });
            } catch { return route.fulfill({ status: 403 }); }
          }
        }
        errors.push("unexpected request");
        return route.abort();
      });
      const cdp = await context.newCDPSession(page);
      await cdp.send("WebAuthn.enable");
      await cdp.send("WebAuthn.addVirtualAuthenticator", { options: {
        protocol: "ctap2", transport: "internal", hasResidentKey: true,
        hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true,
      } });
      await page.goto(origin);
      assert.equal(await page.evaluate(async () => (await fetch("/private/storage", { method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ method: "open", view: null, input: null }) })).status), 403);
      await page.evaluate(async () => (await import("/try/store/account.mjs")).accountDialog());
      const button = name => page.getByRole("button", { name, exact: true });
      const input = name => page.getByRole("textbox", { name, exact: true });
      const see = text => page.getByText(text, { exact: true }).first().waitFor();
      await Promise.all([page.waitForEvent("load"), button("Create a publisher ID").click()]);
      assert.ok(id);
      const namespace = (await f.accounts.namespaces.primary(id)).genesis.id;
      const perform = (action, target = namespace) => page.evaluate(async data =>
        (await fetch("/fixture/file", { method: "POST", headers: { "content-type": "application/json" },
          body: JSON.stringify(data) })).status, { action, namespace: target });
      const mount = () => page.evaluate(async () => {
        const { mountPrivateStorage } = await import("/storage.mjs");
        const session = new AbortController();
        window.retire = () => session.abort();
        await mountPrivateStorage(document.querySelector("main"), { signal: session.signal,
          current: () => !session.signal.aborted }).ready;
      });
      const review = async (app, actor = id, storage = true) => {
        await page.evaluate(async ({ app, actor, storage, namespace }) => {
          window.retire?.();
          const { mountAccountReview } = await import("/review.mjs");
          const life = new AbortController();
          window.retire = () => life.abort();
          const host = {
            storage,
            principal: () => ({ actor, namespace, era: namespace }),
            async call(op, data) {
              if (op === "notifications" && data.op === "inbox") return [];
              throw Error("Unexpected account operation");
            },
          };
          await mountAccountReview(document.querySelector("main"), { app, host, signal: life.signal });
        }, { app, actor, storage, namespace });
        if (!storage) {
          assert.equal(await button("Storage").count(), 0);
          return;
        }
        await button("Storage").tap();
        await page.locator(".account-review:not([inert])").waitFor();
      };
      const fits = async () => assert.ok(await page.evaluate(() =>
        document.documentElement.scrollWidth <= innerWidth &&
        [...document.querySelectorAll("button")].every(b => !b.offsetHeight || b.offsetHeight >= 44)));
      return { id, page, button, input, see, namespace, perform, mount, review, fits };
    }

    const user = await login(), admin = await login();
    assert.notEqual(user.id, admin.id);
    f.elevate(admin.id);
    for (const action of ["store", "pin", "replica", "serve"]) assert.equal(await user.perform(action), 204);
    assert.equal(await admin.perform("serve", user.namespace), 403);
    await user.review("id", user.id, false);
    // The review principal and storage cookie disagree. Neither a report
    // nor operator controls may appear, even on an elevated session.
    await admin.review("pm", user.id);
    await admin.see("Could not confirm this action. Refresh to check your account and access.");
    assert.equal(await admin.page.locator('[aria-label="Storage usage"]').count(), 0);
    await user.review("id");
    await user.see("Your storage");
    await user.fits();
    // Intercept an actual usage read while leaving storage. The panel
    // must cancel the request even though the account remains signed in.
    const started = Promise.withResolvers(), release = Promise.withResolvers();
    await user.page.route(endpoint, async route => {
      assert.equal(route.request().postDataJSON().method, "account");
      started.resolve();
      await release.promise;
      await route.abort().catch(() => {});
    }, { times: 1 });
    const cancelled = user.page.waitForEvent("requestfailed", req => req.url() === endpoint);
    try {
      await user.button("Refresh usage").tap();
      await started.promise;
      await user.button("Back to inbox").tap();
      await cancelled;
    } finally { release.resolve(); }
    await user.see("No notifications to show.");
    assert.equal(await user.page.locator('[aria-label="Storage usage"]').count(), 0);
    await user.button("Storage").tap();
    await user.see("Your storage");
    await user.see("Account uses 180000 of 300000. 120000 remaining.");
    assert.equal(await user.button("Edit account limits").count(), 0);
    const group = "group:" + digest(Uint8Array.of(7));
    await user.input("Publisher group ID").fill(group);
    await user.button("View group").tap();
    await user.see("Usage unavailable. Check the identifier or refresh.");
    f.state.members.set(group, user.id);
    await user.button("View group").tap();
    await user.see(group);
    assert.equal(await user.button("Edit account limits").count(), 0);
    f.state.members.clear();
    await user.button("Refresh usage").tap();
    await user.see("Usage unavailable. Check the identifier or refresh.");
    assert.equal(await user.page.getByText(group, { exact: true }).count(), 0);
    await user.button("View account").tap();
    await user.see("Account uses 180000 of 300000. 120000 remaining.");
    await user.input("Namespace ID").fill(user.namespace);
    await user.button("View namespace").tap();
    await user.see("This namespace uses 180000");
    await user.see("This namespace uses " + f.state.bytes);
    assert.equal(await user.page.getByText("This namespace uses 1", { exact: true }).count(), 2);
    assert.ok(!(await user.page.locator("main").innerText()).includes(file.file.label));
    await user.input("Namespace ID").fill(admin.namespace);
    await user.button("View namespace").tap();
    await user.see("Usage unavailable. Check the identifier or refresh.");

    await admin.review("pm");
    await admin.see("Review publisher storage");
    await admin.fits();
    await admin.input("Namespace ID").fill(user.namespace);
    await admin.button("View namespace").tap();
    await admin.see("This namespace uses 180000");
    await admin.button("Edit account limits").tap();
    await admin.input("Pin requests").fill("1");
    await admin.button("Review changes").tap();
    await admin.see("Pin requests from 2 to 1");
    await admin.fits();
    await admin.button("Sign and save account limits").tap();
    await admin.see("Limits saved. Usage refreshed.");
    assert.equal(f.state.actions.length, 1);
    assert.equal(f.state.actions[0].account, user.id);
    assert.equal(await user.perform("pin"), 403);
    f.host = f.open();
    await user.page.reload();
    await user.review("pm");
    await user.see("Account uses 1 of 1. At limit.");
    await admin.page.reload();
    await admin.review("id");
    await admin.input("Account or group ID").fill(user.id);
    await admin.button("View account").tap();
    await admin.see("Account uses 1 of 1. At limit.");
    await admin.button("Edit account limits").tap();
    await admin.button("Restore defaults").tap();
    await admin.button("Sign and restore defaults").tap();
    await admin.see("Limits saved. Usage refreshed.");
    assert.equal(await user.perform("pin"), 204);
    assert.equal(f.state.actions.length, 2);
    await user.button("Refresh usage").tap();
    await user.see("Account uses 2 of 2. At limit.");
    f.state.approved = () => f.elevate(admin.id, false);
    await admin.button("Edit default limits").tap();
    await admin.input("Stored bytes").fill("0");
    await admin.button("Review changes").tap();
    await admin.button("Sign and save defaults").tap();
    await admin.see("Save could not be confirmed. Refresh usage before retrying.");
    assert.equal(f.state.actions.length, 3);
    await user.button("Refresh usage").tap();
    await user.see("Account uses 180000 of 300000. 120000 remaining.");
    await user.page.evaluate(() => window.retire());
    assert.equal(await user.page.locator("main").innerText(), "");
    await user.mount();
    await user.see("Your storage");
    await user.page.evaluate(() => window.retire());
    assert.equal(await user.page.locator("main").innerText(), "");
    assert.deepEqual(errors, []);
    console.log("PASS two passkeys, metered file delivery, private reports, signed override, restart, restore and role loss");
  } finally {
    for (const cleanup of after.reverse()) await cleanup();
  }
}
