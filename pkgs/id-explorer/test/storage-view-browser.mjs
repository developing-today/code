// Private Chromium proof. SQLite, the authenticated session, the signer and
// the actual allowance authority stay on the host side of this test bridge.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import { descriptor, digest } from "../graph/pack.mjs";
import { storageClient } from "../player/isolation/storage-view.mjs";
import { StorageAllowances } from "../src/storage-allowances.mjs";
import { StorageUsage } from "../src/storage-usage.mjs";
import { sign, verifies } from "../src/payments/signing.mjs";
import { catalogDb } from "./catalog-db.mjs";
import { privateStorageBrowser } from "./private-storage-browser.mjs";
import { signer } from "./payments/conformance.mjs";

const id = name => digest(new TextEncoder().encode(name));
const user = "u-" + "a".repeat(64), group = "group:" + id("group");
const first = id("first"), second = id("second"), third = id("third");
const owners = new Map([[first, user], [second, user], [third, group]]);
const publisher = namespace => owners.get(namespace);
const db = catalogDb(), site = await signer();
const admin = {}, author = {};
const now = () => 1800000000000;
const usage = new StorageUsage(db, { publisher, now, retentionMs: 3600000 });
const allowances = new StorageAllowances(db, { publisher, now, usage, operator: () => site.id,
  access: (session, account) => session === admin ? "operator" :
    session === author && account === user ? "publisher" : null });
const initial = { storedBytes: 1000, egressBytes: 500, replicaRequests: 10, pinRequests: 6,
  requestsPerMinute: 20, uploadsPerMinute: 5 };
async function provision(account, limits) {
  const record = { account, limits, at: now(), actor: site.id, previous: allowances.head(admin, account)?.id ?? null };
  return allowances.configure({ record, signature: await sign(site.key, "storage-allowance", record) });
}
await provision(null, initial);
function store(namespace, size) {
  const bytes = new Uint8Array(size);
  const file = { kind: "file", label: "hidden-object-name", format: "bytes",
    hash: digest(bytes), size: bytes.length, sources: [] };
  const object = descriptor(file);
  usage.store({ id: id("store-" + size), namespace, object, bytes, file }, allowances.admit);
  return object;
}
const item = store(first, 90);
store(second, 30);
store(third, 70);
for (const kind of ["pin", "replica"])
  usage.apply({ id: id(kind), kind, namespace: first, object: item }, allowances.admit);
usage.apply({ id: id("egress"), namespace: first, bytes: 113, kind: "egress" }, allowances.admit);
const script = (await build({ entryPoints: ["player/isolation/storage-view.mjs"], bundle: true,
  write: false, platform: "browser", format: "esm" })).outputFiles[0].text;
const origin = "https://storage.test/";
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const context = await browser.newContext({ viewport: { width: 360, height: 780 }, hasTouch: true });
  const page = await context.newPage();
  page.setDefaultTimeout(12000);
  const errors = [], signed = [];
  page.on("pageerror", e => errors.push(String(e)));
  await context.route("**/*", route => {
    const path = route.request().url();
    if (path === origin) return route.fulfill({ contentType: "text/html",
      headers: { "content-security-policy": "default-src 'self'; connect-src 'none'; style-src 'unsafe-inline'" },
      body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><main></main>' });
    if (path === origin + "view.mjs") return route.fulfill({ contentType: "text/javascript", body: script });
    if (path === origin + "favicon.ico") return route.fulfill({ status: 204 });
    errors.push("unexpected navigation");
    return route.abort();
  });
  let active, client, corrupt, retire, sessionSignal;
  await page.exposeBinding("hostCall", ({ frame }, method, arg) => {
    assert.equal(frame.url(), origin);
    assert.ok(["account", "namespace", "head", "configure"].includes(method));
    const output = client[method](arg, sessionSignal.signal);
    if (method === "namespace" && corrupt) return { ...output, account: group, usage: { storedBytes: "<img>" } };
    return output;
  });
  async function mount(operator = false) {
    sessionSignal?.abort();
    active = operator ? admin : author;
    sessionSignal = new AbortController();
    client = storageClient(allowances, { session: active, current: session => active === session,
      signal: sessionSignal.signal, now, ...(operator && { operator: site.id, approve: async record => {
        signed.push(record);
        const signature = await sign(site.key, "storage-allowance", record);
        if (retire) active = null;
        return signature;
      } }) });
    await page.evaluate(async ({ user, operator }) => {
      const { showStorageUsage } = await import("./view.mjs");
      const session = new AbortController();
      window.retire = () => session.abort();
      const client = Object.fromEntries((operator ? ["account", "namespace", "head", "configure"] :
        ["account", "namespace"]).map(method => [method, arg => window.hostCall(method, arg)]));
      const view = showStorageUsage(document.querySelector("main"), { account: user, operator, client,
        current: () => !session.signal.aborted, signal: session.signal });
      await view.ready;
    }, { user, operator });
  }
  const text = () => page.locator("main").innerText();
  const button = name => page.getByRole("button", { name, exact: true });
  const input = name => page.getByRole("textbox", { name, exact: true });
  const see = value => page.getByText(value, { exact: true }).first().waitFor();
  const namespace = async value => {
    await input("Namespace ID").fill(value);
    await button("View namespace").tap();
  };
  const review = button("Review changes"), save = button("Sign and save account limits");
  const refuse = "Save could not be confirmed. Refresh usage before retrying.";
  await page.goto(origin);
  await mount();
  assert.match(await text(), /Account uses 120 of 1000\. 880 remaining/);
  assert.match(await text(), /Account uses 113 of 500/);
  assert.match(await text(), /Account uses 1 of 10/);
  assert.match(await text(), /Account uses 1 of 6/);
  assert.match(await text(), /Account uses 2 of 5/);
  assert.match(await text(), /last 1 hour/);
  assert.doesNotMatch(await text(), /hidden-object-name/);
  assert.equal(await button("Edit account limits").count(), 0);
  assert.equal(typeof client.configure, "undefined");
  await namespace(first);
  await see("This namespace uses 90");
  assert.match(await text(), /Account uses 120 of 1000/);
  await namespace(third);
  await see("Usage unavailable. Check the identifier or refresh.");
  assert.ok(!(await text()).includes(group));
  assert.doesNotMatch(await text(), /Account uses|This namespace uses/);
  corrupt = true;
  await namespace(first);
  await see("Usage unavailable. Check the identifier or refresh.");
  assert.equal(await page.locator("img").count(), 0);
  corrupt = false;

  await mount(true);
  await input("Account or group ID").fill(group);
  await button("View account").press("Enter");
  await see("Account uses 70 of 1000. 930 remaining.");
  await namespace(third);
  await see("This namespace uses 70");
  await button("Edit account limits").tap();
  await input("Stored bytes").fill("9007199254740992");
  await review.tap();
  await see("Enter a whole number from 0 to 9007199254740991.");
  assert.equal(signed.length, 0);
  await input("Stored bytes").press("Control+a");
  await input("Stored bytes").pressSequentially("40");
  await input("Uploads per minute").fill("0");
  await review.press("Enter");
  await see("Stored bytes from 1000 to 40");
  await see("Uploads per minute from 5 to 0");
  await save.evaluate(node => node.click());
  assert.equal(signed.length, 0);
  await save.tap();
  await see("Limits saved. Usage refreshed.");
  await see("Account uses 70 of 40. Over by 30.");
  assert.equal(signed.length, 1);
  const receipt = allowances.head(admin, group);
  assert.ok(await verifies(site.id, receipt.signature, "storage-allowance", receipt.record));
  assert.equal(receipt.record.limits.storedBytes, 40);
  assert.equal(receipt.record.limits.uploadsPerMinute, 0);
  assert.equal(allowances.head(admin, user), null);
  assert.throws(() => store(third, 10));
  assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);

  await page.reload();
  await mount(true);
  await namespace(third);
  await see("Account uses 70 of 40. Over by 30.");
  await button("Edit account limits").tap();
  await button("Restore defaults").tap();
  await button("Sign and restore defaults").tap();
  await see("Account uses 70 of 1000. 930 remaining.");
  assert.equal(allowances.head(admin, group).record.limits, null);
  assert.equal(signed.length, 2);
  await button("Edit default limits").tap();
  await input("Egress bytes").fill("600");
  await review.tap();
  await button("Sign and save defaults").tap();
  await see("Limits saved. Usage refreshed.");
  assert.equal(allowances.account(author, user).limits.egressBytes, 600);
  assert.equal(signed.length, 3);

  // Concurrent policy and ownership changes invalidate the exact review.
  await button("Edit account limits").tap();
  await review.tap();
  await provision(group, initial);
  await save.tap();
  await see(refuse);
  assert.equal(signed.length, 3);
  await button("Refresh usage").tap();
  await button("Edit account limits").tap();
  await review.tap();
  owners.set(third, user);
  await save.tap();
  await see(refuse);
  assert.equal(signed.length, 3);
  owners.set(third, group);

  // Retiring the host session after signing prevents submission.
  await button("Refresh usage").tap();
  await button("Edit account limits").tap();
  await input("Stored bytes").fill("250");
  await review.tap();
  retire = true;
  await save.tap();
  await see(refuse);
  assert.equal(signed.length, 4);
  assert.equal(allowances.head(admin, group).record.limits.storedBytes, 1000);
  await page.evaluate(() => window.retire());
  assert.equal(await text(), "");
  assert.deepEqual(errors, []);
  console.log("Storage view passed with shared limits, denied reads, signed overrides, defaults and stale-session checks");
  await context.close();
  await privateStorageBrowser(browser);
} finally {
  await browser.close();
  db.close();
}
