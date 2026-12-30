// Oracle: the committed IndexedDB row for this wallet survives reload and
// stale, failed or revoked operations cannot silently replace that choice.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";

const origin = "https://preferences.test";
const scripts = new Map();
for (const file of ["notification-policy.mjs", "notification-view.mjs", "preference-store.mjs"]) {
  scripts.set(origin + "/" + file, await readFile(new URL("../player/isolation/" + file, import.meta.url), "utf8"));
}
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const page = await browser.newPage({ viewport: { width: 400, height: 750 }, hasTouch: true });
  const errors = [];
  page.on("pageerror", error => errors.push(String(error)));
  await page.route("**/*", route => {
    const url = route.request().url();
    if (url === origin + "/") return route.fulfill({ contentType: "text/html",
      body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><main></main>',
      headers: { "content-security-policy": "default-src 'self'; connect-src 'none'" } });
    if (!scripts.has(url)) return route.abort();
    return route.fulfill({ contentType: "text/javascript", body: scripts.get(url) });
  });
  async function setup() {
    await page.goto(origin + "/");
    await page.evaluate(async () => {
      const { browserNotificationStore, transactionNotifications } = await import("./notification-policy.mjs");
      const { showTransactionNotifications } = await import("./notification-view.mjs");
      const db = browserNotificationStore();
      const session = user => transactionNotifications({ user, signal: new AbortController().signal });
      const region = document.querySelector("main");
      let live, resume;
      window.fixture = {
        mount(user, problem) {
          const previous = live;
          live = new AbortController();
          const store = { ...db };
          const fail = () => { throw Error("account-secret <img src=x>"); };
          if (problem === "read") {
            store.read = () => { store.read = db.read; return fail(); };
          }
          if (problem === "save") store.commit = fail;
          if (problem === "delayed") store.commit = (...args) => new Promise((resolve, reject) => {
            resume = async () => {
              try { resolve(await db.commit(...args)); }
              catch (error) { reject(error); }
            };
          });
          showTransactionNotifications(region, {
            user, label: user === "a" ? "<img src=x>\u202EAccount A" : "Account B",
            signal: live.signal, store,
          });
          previous?.abort();
        },
        end: () => live.abort(),
        resume: () => resume(),
        read: user => session(user).read(),
        async concurrent() {
          const other = session("a");
          await other.save(await other.read(), { enabled: true, mode: "multi-stage" });
        },
      };
    });
  }
  const mount = (user, problem) => page.evaluate(([user, problem]) => window.fixture.mount(user, problem), [user, problem]);
  const read = user => page.evaluate(user => window.fixture.read(user), user);
  const region = page.getByRole("region", { name: "Transaction notifications" });
  const master = region.getByRole("checkbox", { name: "Enable transaction notifications" });
  const all = region.getByRole("radio", { name: "All transactions" });
  const failures = region.getByRole("radio", { name: "Failures only" });
  const offline = region.getByRole("radio", { name: "Transactions with an offline party" });
  const stages = region.getByRole("radio", { name: "Multi-stage transactions" });
  const save = region.getByRole("button", { name: "Save preferences" });
  const retry = region.getByRole("button", { name: "Reload preferences" });
  async function commit() {
    await save.tap();
    await region.getByText("Preferences saved.", { exact: true }).waitFor();
  }

  await setup();
  await mount("a");
  assert.equal(await master.isChecked(), true);
  assert.equal(await all.isChecked(), true);
  assert.equal(await region.locator("bdi").textContent(), "<img src=x> Account A");
  assert.equal(await region.locator("img").count(), 0);
  await failures.tap();
  await save.evaluate(node => node.click());
  assert.deepEqual(await read("a"), { enabled: true, mode: "all", revision: 0 });
  await commit();
  await master.tap();
  assert.equal(await failures.isDisabled(), true);
  await commit();
  await setup();
  await mount("a");
  assert.equal(await master.isChecked(), false);
  assert.equal(await failures.isChecked(), true);
  await mount("b");
  assert.equal(await master.isChecked(), true);
  assert.equal(await all.isChecked(), true);
  await offline.tap();
  await commit();
  assert.deepEqual(await read("b"), { enabled: true, mode: "offline-party", revision: 1 });
  await mount("a");
  assert.equal(await master.isChecked(), false);
  await master.tap();
  await page.evaluate(() => window.fixture.concurrent());
  await save.tap();
  await retry.waitFor();
  assert.match(await region.innerText(), /Could not confirm/);
  await retry.tap();
  assert.equal(await stages.isChecked(), true);

  await mount("a", "read");
  await retry.waitFor();
  assert.equal(await master.count(), 0);
  assert.doesNotMatch(await region.innerText(), /account-secret/);
  await retry.tap();
  assert.equal(await stages.isChecked(), true);
  await mount("a", "save");
  await failures.tap();
  await save.tap();
  await retry.waitFor();
  assert.doesNotMatch(await region.innerText(), /account-secret|Preferences saved/);
  const stored = { enabled: true, mode: "multi-stage", revision: 3 };
  assert.deepEqual(await read("a"), stored);

  for (const replace of [true, false]) {
    await mount("a", "delayed");
    await failures.tap();
    await save.tap();
    await region.getByText("Saving preferences…").waitFor();
    if (replace) await mount("b");
    else await page.evaluate(() => window.fixture.end());
    await page.evaluate(() => window.fixture.resume());
    assert.deepEqual(await read("a"), stored);
    if (replace) {
      assert.equal(await offline.isChecked(), true);
      assert.deepEqual(await region.locator("bdi").allTextContents(), ["Account B"]);
      assert.equal(await region.getByRole("status").textContent(), "");
      assert.doesNotMatch(await region.innerText(), /\bAccount A\b|Could not confirm/);
    } else assert.equal(await page.locator("main").textContent(), "");
  }
  assert.deepEqual(errors, []);
  console.log("PASS touch, identity isolation, reload, conflict, read and write failures, live withdrawal");
} finally { await browser.close(); }
