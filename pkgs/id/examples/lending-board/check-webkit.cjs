// Usage: node check-webkit.cjs GENERATED_FILE.html
// ABI boundary: Playwright WebKit offline-HTML check; invokes no Wasm guest
// exports from ../roc-world/ABI.md (`plaza_*`, v1), ../roc-web-wasm/ABI.md
// (`web_*`, v1), or ../roc-stdio/platform.roc.
const { webkit } = require("../../e2e/node_modules/@playwright/test");
const { readFileSync } = require("node:fs");
const { strict: assert } = require("node:assert");
const { execFileSync } = require("node:child_process");

async function run() {
  assert.equal(process.argv.length, 3, "expected generated Toolroom HTML");
  const artifact = readFileSync(process.argv[2], "utf8");
  const browser = await webkit.launch();
  try {
    for (const touch of [false, true]) {
      const context = await browser.newContext({
        offline: true, acceptDownloads: true, hasTouch: touch, isMobile: touch,
        viewport: { width: touch ? 360 : 1100, height: 800 },
      });
      try {
        const page = await context.newPage();
        page.setDefaultTimeout(8000);
        const requests = [];
        const errors = [];
        page.on("request", request => {
          if (/^https?:/.test(request.url())) requests.push(request.url());
        });
        page.on("pageerror", error => errors.push(error.message));
        // Linux Playwright WebKit rejected file: navigation in an offline
        // context. Load the unmodified standalone document without a server.
        await page.setContent(artifact);
        const drill = page.locator("#DRILL-01 button");
        await drill.waitFor();
        assert.equal(await page.locator("#summary").textContent(), "3 of 3 available");
        const search = page.getByRole("searchbox", { name: "Find equipment" });
        await search.fill(" drill-01 ");
        await search.press("Enter");
        assert.equal(await page.locator(":focus").textContent(), "Cordless drill");
        assert.equal(await drill.textContent(), "Check out");
        const press = locator => touch ? locator.tap() : locator.click();
        await press(drill);
        assert.equal(await page.locator("#summary").textContent(), "2 of 3 available");

        const [download] = await Promise.all([page.waitForEvent("download"), press(page.locator("#save"))]);
        const html = readFileSync(await download.path(), "utf8");
        assert.doesNotMatch(html, /borrower|alice|bob|script|wasm|checkout|<button|<form/i);
        const card = await context.newPage();
        await card.setContent(html);
        const rows = await card.locator("article").evaluateAll(elements =>
          elements.map(element => [...element.children].map(child => child.textContent)));
        const native = execFileSync("../../apps/lending/stdio/lending-stdio", [], {
          input: "checkout DRILL-01 BORROWER-ALICE\ncsv\n", encoding: "utf8",
        });
        const csv = native.split("equipment_code,name,available\n")[1].split("\n").slice(0, 3);
        assert.equal(rows.length, 3);
        assert.deepEqual(rows.map(([code, name, state]) =>
          JSON.stringify(code) + "," + JSON.stringify(name) + "," + (state === "Available")), csv);
        assert.equal(rows[0][2], "On loan");
        page.once("dialog", dialog => dialog.accept());
        await press(drill);
        assert.equal(await page.locator("#summary").textContent(), "3 of 3 available");
        assert.equal(await drill.textContent(), "Check out");
        assert.deepEqual(requests, []);
        assert.deepEqual(errors, []);
        console.log("TOOLROOM_WEBKIT_OFFLINE_OK", touch ? "touch" : "desktop");
      } finally {
        await context.close();
      }
    }
  } finally {
    await browser.close();
  }
}
run().catch(error => { console.error(error); process.exitCode = 1; });
