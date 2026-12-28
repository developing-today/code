// Fleet-only oracle used by roc-supervisor-smoke.mjs --preview. The
// browser sees a signed packet and a status result, never the device
// session, builder, publication API, dependency archive or source files.
import assert from "node:assert/strict";
import { build as bundle } from "esbuild";
import { chromium } from "playwright-core";

export async function verifyAuthorPreview(preview, key, { origin, cookie, accounts, catalog, draft }) {
  const { app, author, build, expires } = preview;
  assert.equal(app, draft.id);
  assert.equal(author, draft.actor);
  assert.equal(preview.publishFirst, undefined);
  const unpublished = () => {
    for (const table of ["releases", "release_history"])
      assert.equal(catalog.one("SELECT count(*) AS n FROM " + table).n, 0);
    assert.equal(catalog.publicationAllowance({ id: author }, {
      op: "allowance", namespace: author,
    }).usage.apps, 0);
  };
  unpublished();
  const post = () => new Request(origin + "/draft", { method: "POST", headers: { origin, cookie } });
  const publicKey = Array.from(new Uint8Array(await crypto.subtle.exportKey("raw", key)));
  const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || undefined });
  try {
    const { page, stats } = await previewPage(browser, origin);
    let remainingChecks, loggedOut = false;
    const receipts = [];
    await page.exposeBinding("host", async ({ frame }, op) => {
      assert.equal(frame.url(), origin + "/");
      if (op === "read") {
        const packet = await preview.read(post());
        return { bytes: Buffer.from(packet.bytes).toString("base64"), record: packet.record,
          signature: Array.from(packet.signature) };
      }
      assert.equal(op, "current");
      if (remainingChecks !== undefined && --remainingChecks === 0) {
        // The last status check is after a completed worker reply.
        const result = await accounts.handle(new Request(origin + "/try/store/auth", {
          method: "POST", headers: { origin, cookie, "content-type": "application/json" },
          body: JSON.stringify({ op: "logout" }),
        }));
        assert.equal(result.status, 200);
        loggedOut = true;
      }
      return preview.current(post());
    });
    await page.exposeFunction("observe", row => { receipts.push(row); });
    await page.goto(origin + "/");
    const open = mode => page.evaluate(async ({ app, author, build, expires, publicKey, mode }) => {
      const { mountAuthorPreview } = await import("/author-preview.mjs");
      const authority = await crypto.subtle.importKey("raw", new Uint8Array(publicKey), "Ed25519", false, ["verify"]);
      const preview = {
        app, author, build: mode === "changed" ? build + "0" : build, expires,
        current: () => window.host("current"),
        async read() {
          const packet = await window.host("read");
          const bytes = Uint8Array.from(atob(packet.bytes), ch => ch.charCodeAt(0));
          const signature = new Uint8Array(packet.signature);
          if (mode === "wasm") bytes[0] ^= 1;
          if (mode === "signature") signature[0] ^= 1;
          return { bytes, signature, record: packet.record };
        },
      };
      try {
        await mountAuthorPreview(document.querySelector("main"), {
          preview, authority, reader: mode === "other" ? "other" : author,
          budget: { source: "draft-oracle", timeMs: 10000, ...(mode === "fuel" ? { fuel: 1 } : {}) },
          signal: new AbortController().signal, observe: window.observe,
        });
        return true;
      } catch { return false; }
    }, { app, author, build, expires, publicKey, mode });
    const main = page.locator("main");
    for (const mode of ["changed", "other", "signature", "wasm"]) {
      assert.equal(await open(mode), false, mode);
      assert.equal(await main.textContent(), "");
    }
    assert.equal(stats.workers, 0);
    const button = name => page.getByRole("button", { name, exact: true });
    assert.equal(await open("fuel"), true);
    await button("Start app").tap();
    await page.getByText("The host stopped this run.").waitFor();
    await button("End session").tap();
    assert.equal(await main.textContent(), "");
    assert.equal(receipts[0].outcome, "fuel");

    assert.equal(await open("run"), true);
    assert.match(await main.innerText(), /Private draft/);
    assert.ok((await main.innerText()).includes(build));
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    await button("Start app").evaluate(el => el.click());
    assert.equal(stats.workers, 1);
    const ready = () => page.getByText("Ready", { exact: true }).waitFor();
    await button("Start app").tap();
    await ready();
    const command = page.getByRole("textbox", { name: "App command" });
    await command.fill("add one Milk");
    await command.press("Enter");
    await ready();
    const initial = await main.locator("pre").textContent();
    assert.match(initial, /Milk/);
    await command.fill("check one");
    await button("Send touch").tap();
    await ready();
    assert.notEqual(await main.locator("pre").textContent(), initial);
    await page.evaluate(() => { window.prior = document.querySelector("main pre"); });
    await command.fill("add two Bread");
    remainingChecks = 2;
    await button("Send command").tap();
    await main.locator("section").first().waitFor({ state: "detached" });
    assert.equal(loggedOut, true);
    assert.equal(await page.evaluate(() => window.prior.textContent), "");
    assert.equal(await main.textContent(), "");
    assert.equal(await open("run"), false);
    assert.equal(stats.workers, 5);
    assert.deepEqual(receipts.map(row => row.outcome), ["fuel", "complete", "complete", "complete"]);
    assert.ok(receipts.slice(1).every(row => row.fuel > 0 && row.bandwidthBytes === 0 && row.effects === 0));
    assert.doesNotMatch(JSON.stringify(receipts), /Milk|Bread|sessionHash|https:/);
    assert.equal(stats.failures, 0);
    unpublished();
    console.log("Author preview passed", { workers: stats.workers, current: !loggedOut, published: false, publicRequests: stats.failures });
  } finally {
    await browser.close();
  }
}

export async function previewPage(browser, origin, paths = ["store/author-preview.mjs", "player/isolation/worker.mjs"]) {
  const modules = new Map();
  for (const path of paths) {
    const result = await bundle({ entryPoints: [path], bundle: true, write: false, format: "esm" });
    modules.set(origin + "/" + path.split("/").pop(), result.outputFiles[0].contents);
  }
  const page = await browser.newPage({ hasTouch: true, viewport: { width: 390, height: 844 } });
  page.setDefaultTimeout(12000);
  const stats = { failures: 0, workers: 0 };
  page.on("pageerror", () => ++stats.failures);
  page.on("worker", () => ++stats.workers);
  await page.route("**/*", route => {
    const address = route.request().url();
    if (address === origin + "/") return route.fulfill({ contentType: "text/html",
      headers: { "cache-control": "no-store", "content-security-policy":
        "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; style-src 'unsafe-inline'" },
      body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><main></main>' });
    if (modules.has(address)) return route.fulfill({
      contentType: "text/javascript", body: Buffer.from(modules.get(address)),
    });
    ++stats.failures;
    return route.abort();
  });
  return { page, stats };
}
