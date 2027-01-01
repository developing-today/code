import assert from "node:assert/strict";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { pathToFileURL } from "node:url";
import { chromium } from "playwright-core";
import { cartridgeDocument, withCartridges } from "../offline-machines.mjs";
import { BUILTIN_SYSTEMS } from "../platforms/system-registry.mjs";

test("oracle: recovery uses exactly one inline script and no remote script or stylesheet", async () => {
  const page = await cartridgeDocument();
  assert.equal(page.match(/<script>/g)?.length, 1);
  assert.equal(page.match(/<\/script>/g)?.length, 1);
  assert.match(page, /default-src 'none'/);
  assert.doesNotMatch(page, /<script\s+src|<link\b|\bimport\s*\(/i);
  assert.equal(await cartridgeDocument(), page);
  const script = await withCartridges("window.started = true;");
  assert.doesNotMatch(script, /\b(?:href|src)="(?!#|data:)/);
  assert.ok(script.includes("window.started = true;"));
});

test("oracle: a disconnected browser boots each bundled system and can read the complete notices",
  { timeout: 180000 }, async t => {
    const dir = await mkdtemp(join(tmpdir(), "recovery-"));
    t.after(() => rm(dir, { recursive: true, force: true }));
    const path = join(dir, "Cartridges.html");
    await writeFile(path, await cartridgeDocument());
    const url = pathToFileURL(path).href;
    const expected = await readFile(new URL("../platforms/notices/THIRD_PARTY_NOTICES.md", import.meta.url), "utf8");
    const browser = await chromium.launch({
      executablePath: process.env.CHROME_BIN || (process.env.GITHUB_ACTIONS ? "/usr/bin/google-chrome" : undefined),
    });
    t.after(() => browser.close());
    assert.equal(BUILTIN_SYSTEMS.length, 25);
    for (const { systemId } of BUILTIN_SYSTEMS) {
      await t.test(systemId, async () => {
        const page = await browser.newPage({ offline: true, serviceWorkers: "block" });
        const problems = [];
        page.on("pageerror", error => problems.push(error.message));
        page.on("request", req => {
          if (req.url().split("#")[0] !== url) problems.push("unexpected " + req.url());
        });
        page.setDefaultTimeout(4000);
        try {
          await page.goto(url + "#cartridges/" + systemId);
          await page.waitForSelector('body[data-state="ready"]');
          assert.equal(await page.locator("#system-select").inputValue(), systemId);
          const status = page.locator("#console-status");
          assert.equal(await status.getAttribute("data-mode"), "supported", await status.textContent());
          await page.waitForSelector("[data-first-load-notice]", { state: "attached" });
          await page.waitForSelector("#notices-mount .notice-license-text", { state: "attached" });
          await page.locator("#offline-attribution").click();
          // The click starts asynchronous decompression. The dialog opens after the full text arrives.
          await page.locator("#offline-notices[open]").waitFor({ state: "visible" });
          assert.equal(await page.locator("#offline-source").textContent(), expected);
          await page.locator("#offline-close").click();
          const click = name => page.evaluate(key => {
            document.getElementById("btn-" + key).click();
            return document.getElementById("console-status").textContent;
          }, name);
          await click("pause");
          assert.match(await click("save"), /^Saved state /);
          await click("step");
          assert.equal(await status.getAttribute("data-mode"), "supported", await status.textContent());
          assert.equal(await click("restore"), "Restored saved state.");
          assert.deepEqual(problems, []);
        } catch (error) {
          console.error(systemId, problems, await page.locator("body").getAttribute("data-state"));
          throw error;
        } finally {
          await page.close();
        }
      });
    }
  });
