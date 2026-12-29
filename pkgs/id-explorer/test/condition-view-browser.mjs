// Private wallet fixture. The real host signs settings, commits IndexedDB
// and invalidates other tabs. Nothing is mounted in the public player.
import assert from "node:assert/strict";
import { build } from "esbuild";
import { chromium } from "playwright-core";

const host = (await build({
  stdin: { resolveDir: process.cwd(), contents: [
    'export { conditionWallet } from "./player/isolation/condition-wallet.mjs";',
    'export { createLaunchPolicy, verifyDecision } from "./player/isolation/launch.mjs";',
    'export { showLaunchGrants } from "./player/isolation/grant-view.mjs";',
    'export { browserPreferenceStore } from "./player/isolation/preference-store.mjs";',
  ].join("\n") },
  bundle: true, write: false, format: "esm", platform: "browser",
})).outputFiles[0].text;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
try {
  const context = await browser.newContext({ viewport: { width: 390, height: 810 }, hasTouch: true });
  const errors = [];
  context.on("page", page => page.on("pageerror", error => errors.push(String(error))));
  const origin = "https://conditions.test/";
  await context.route("**/*", route => {
    const url = route.request().url();
    if (url === origin) return route.fulfill({
      contentType: "text/html", headers: { "content-security-policy": "default-src 'self'; connect-src 'none'" },
      body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><main></main>',
    });
    if (url === origin + "host.mjs") return route.fulfill({ contentType: "text/javascript", body: host });
    return route.abort();
  });

  // Keep the ephemeral signer in this process across a real page reload.
  const signer = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const credentials = {
    publicKey: await crypto.subtle.exportKey("jwk", signer.publicKey),
    privateKey: await crypto.subtle.exportKey("jwk", signer.privateKey),
  };
  async function mount(page, user = "alice") {
    await page.evaluate(async ({ credentials, user }) => {
      const { conditionWallet, verifyDecision, browserPreferenceStore, createLaunchPolicy, showLaunchGrants } =
        await import("./host.mjs");
      const keys = {
        publicKey: await crypto.subtle.importKey("jwk", credentials.publicKey, "Ed25519", false, ["verify"]),
        privateKey: await crypto.subtle.importKey("jwk", credentials.privateKey, "Ed25519", false, ["sign"]),
      };
      const lifetime = new AbortController();
      const options = { keys, user, signal: lifetime.signal, prompt: () => null, append: () => true,
        attributes: () => ({ namespace: "studio", path: "art/ink", currency: "coin",
          cap: "9007199254740993", purpose: "print" }) };
      const wallet = await conditionWallet(options);
      const region = document.querySelector("main");
      const prior = window.fixture;
      wallet.show(region);
      prior?.close();
      const store = browserPreferenceStore("id.host.permission-conditions", "id.host.permission-conditions/v1");
      window.fixture = {
        close() { lifetime.abort(); },
        wrongUser() {
          showLaunchGrants(region, createLaunchPolicy({ ...options, user: "other" }),
            lifetime.signal, wallet.settings);
        },
        brokenWriter() {
          const broken = { read: wallet.settings.read, save: async () => { throw Error("private-error"); } };
          showLaunchGrants(region, createLaunchPolicy(options), lifetime.signal, broken);
        },
        async state() {
          const snapshot = await wallet.settings.read();
          const grant = { scope: { op: "graph.get", ref: "content/raw-blake3-256." + "a".repeat(64) },
            maxUses: 3, expires: Date.now() + 1000 };
          const admission = { app: "ink", publisher: "peer", buildSha256: "b".repeat(64) };
          const verdict = snapshot.rideAlong.classify(grant, admission);
          const other = snapshot.rideAlong.classify(grant, { ...admission, publisher: "other" });
          const row = await store.read(user, lifetime.signal);
          const verified = !!row && await verifyDecision(keys.publicKey, row.receipt) &&
            JSON.stringify(JSON.parse(row.receipt.record).rules) === JSON.stringify(snapshot.rules);
          return { revoked: wallet.signal.aborted, rules: snapshot.rules, revision: snapshot.revision,
            verdict, other, verified };
        },
        async replace() {
          const snapshot = await wallet.settings.read();
          const rule = { effect: "block", when: { any: [{ field: "op", is: "graph.get" },
            { not: { field: "purpose", is: '<img src=x onerror="alert(1)">' } }] } };
          await wallet.settings.save(snapshot, [...snapshot.rules, rule]);
        },
      };
    }, { credentials, user });
    await page.getByRole("button", { name: "Review rule", exact: true }).waitFor();
  }

  const page = await context.newPage();
  await page.goto(origin);
  await mount(page);
  const editor = page.getByRole("region", { name: "Additional permission requests" });
  const field = name => editor.getByLabel(name, { exact: true });
  const button = name => editor.getByRole("button", { name, exact: true });
  const state = () => page.evaluate(() => window.fixture.state());
  const review = button("Review rule"), save = button("Save rule");
  const saved = editor.getByText("Rules saved.", { exact: true });
  assert.deepEqual(await state(), { revoked: false, rules: [], revision: 0, verdict: "separate",
    other: "separate", verified: false });
  await field("Decision").selectOption("share");
  await field("Operation").selectOption("graph.get");
  await field("Publisher ID").fill("peer");
  await field("App ID").fill("ink");
  await field("Namespace").fill("studio");
  await field("Path pattern").fill("art/**");
  await field("Maximum uses").fill("0");
  await review.tap();
  await editor.getByText(/Check the whole number/).waitFor();
  await field("Maximum uses").fill("3");
  await editor.locator("summary").tap();
  await field("Maximum per transaction in minor units").fill("9007199254740993");
  await review.tap();
  await editor.getByText(/Enter a currency ID/).waitFor();
  await field("Currency ID").fill("coin");
  await review.tap();
  assert.match(await editor.innerText(), /Allow a shared prompt/);
  await save.evaluate(node => node.click());
  assert.equal((await state()).revision, 0);
  await save.tap();
  await saved.waitFor();
  await page.getByText(/Reopen this wallet/).waitFor();
  const first = await state();
  assert.deepEqual(first, { revoked: true, verified: true, revision: 1, verdict: "share", other: "separate",
    rules: [{ effect: "share", when: { all: [
      { field: "op", is: "graph.get" }, { field: "publisher", is: "peer" }, { field: "app", is: "ink" },
      { field: "namespace", is: "studio" }, { field: "currency", is: "coin" }, { field: "path", like: "art/**" },
      { field: "maxUses", lte: 3 }, { field: "cap", lte: "9007199254740993" },
    ] } }] });

  await page.reload();
  await mount(page);
  assert.deepEqual(await state(), { ...first, revoked: false });
  assert.equal(await editor.locator("li").count(), 1);
  await field("Decision").selectOption("separate");
  await field("Path pattern").fill("art/private/**");
  await field("Exclude matching paths").tap();
  await review.tap();
  assert.match(await editor.innerText(), /Exclude/);

  // A concurrent signed edit invalidates the reviewed copy in this tab.
  const other = await context.newPage();
  await other.goto(origin);
  await mount(other);
  await other.evaluate(() => window.fixture.replace());
  await page.bringToFront();
  await editor.getByText(/Rules changed/).waitFor();
  assert.equal(await save.count(), 0);
  await button("Reload rules").tap();
  await review.waitFor();
  assert.match(await editor.innerText(), /<img src=x/);
  assert.equal(await editor.locator("img").count(), 0);
  const blocked = await state();
  assert.equal(blocked.revision, 2);
  assert.equal(blocked.verdict, "block");
  assert.equal(blocked.verified, true);

  await field("Decision").selectOption("block");
  await field("Operation").selectOption("time.tick");
  await review.tap();
  await save.tap();
  await saved.waitFor();
  assert.deepEqual((await state()).rules.slice(0, 2), blocked.rules);
  await button("Review removal of rule 3").tap();
  await button("Remove rule").evaluate(node => node.click());
  assert.equal((await state()).revision, 3);
  await button("Remove rule").tap();
  await saved.waitFor();
  assert.deepEqual((await state()).rules, blocked.rules);

  await page.evaluate(() => window.fixture.brokenWriter());
  await review.tap();
  await save.tap();
  await editor.getByText(/Could not confirm the save/).waitFor();
  assert.doesNotMatch(await editor.innerText(), /private-error/);
  assert.equal((await state()).revision, 4);
  await page.evaluate(() => window.fixture.wrongUser());
  await editor.getByText(/Could not load your rules/).waitFor();
  assert.equal(await editor.locator("li").count(), 0);

  await mount(page, "bob");
  assert.equal((await state()).revision, 0);
  assert.equal(await editor.locator("li").count(), 0);
  await page.evaluate(() => window.fixture.close());
  assert.equal(await page.locator("main").textContent(), "");
  assert.deepEqual(errors, []);
  console.log("PASS private rule editing, trusted touch, signed reload, conflict, revocation and wallet isolation");
} finally { await browser.close(); }
