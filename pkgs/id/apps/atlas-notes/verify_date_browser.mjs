#!/usr/bin/env node
// Run with playwright-core and matching browsers installed, from the source tree.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { readFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { fileURLToPath } from "node:url";
import { chromium, firefox, webkit } from "playwright-core";

const cwd = fileURLToPath(new URL("./", import.meta.url));
for (const engine of [chromium, firefox, webkit]) {
  const browser = await engine.launch();
  const service = spawn("python3", ["-B", "-c",
    "from verify_date import server; s=server(); print(s.server_port, flush=True); s.serve_forever()",
  ], { cwd, stdio: ["ignore", "pipe", "inherit"] });
  try {
    const [port] = await once(createInterface({ input: service.stdout }), "line",
      { signal: AbortSignal.timeout(10000) });
    const page = await browser.newPage({ viewport: { width: 360, height: 810 }, hasTouch: true });
    page.setDefaultTimeout(10000);
    let downloads = 0;
    page.on("download", () => downloads++);
    const url = "http://127.0.0.1:" + port + "/atlas-notes";
    await page.goto(url);
    await page.getByText("Reader A ID session active.", { exact: false }).waitFor();
    await page.selectOption("#reader", "reader-b");
    await page.getByText("Reader B session active", { exact: false }).waitFor();
    await page.fill("#query", "orchard");
    await page.tap("#search button");
    await page.tap("summary");
    await page.getByRole("button", { name: "Open exact revision" }).tap();
    const select = page.locator("#meeting-date");
    await select.waitFor();
    assert.deepEqual(await select.locator("option").allTextContents(),
      ["Choose a date", "2027-01-09", "2028-02-29"]);
    assert.equal(await select.inputValue(), "");
    const preview = async (date) => {
      await select.selectOption(date);
      await page.tap("#date-form button");
      await page.locator("#date-summary").filter({ hasText: date }).waitFor();
    };
    await preview("2027-01-09");
    await page.tap("#cancel-date");
    await page.getByText("Date preview cancelled.").waitFor();
    assert.equal(downloads, 0);
    await preview("2027-01-09");
    await select.selectOption("2028-02-29");
    assert.equal(await page.locator("#date-review").isVisible(), false);
    await preview("2028-02-29");
    const [download] = await Promise.all([page.waitForEvent("download"), page.tap("#save-date")]);
    assert.equal(download.suggestedFilename(), "meeting-date.json");
    const path = await download.path();
    const value = JSON.parse(readFileSync(path));
    assert.deepEqual(value, {
      version: 1, content_type: "application/vnd.id.calendar-date+json",
      action: "meeting.create-draft", selection: { date: "2028-02-29" }, expires_at: value.expires_at,
    });
    const result = execFileSync("python3", ["-B", "../meeting-planner/planner.py", "draft",
      "--selection-file", path], { cwd, encoding: "utf8", timeout: 10000 });
    assert.match(result, /Local meeting draft for 2028-02-29 \(meeting-planner\)/);

    await preview("2027-01-09");
    const owner = await browser.newPage();
    await owner.goto(url);
    await owner.locator("#revoke").click({ timeout: 10000 });
    await owner.getByText("Revoked Reader B", { exact: false }).waitFor({ timeout: 10000 });
    const [response] = await Promise.all([
      page.waitForResponse(r => r.url().endsWith("/date")), page.tap("#save-date"),
    ]);
    assert.equal(response.status(), 409);
    await page.getByText("Date unavailable.", { exact: false }).waitFor();
    assert.equal(downloads, 1);
    await page.selectOption("#reader", "reader-a");
    assert.equal(await select.locator("option").count(), 0);
    console.log(engine.name(), "PASS date choice, cancellation, planner import, revocation and reader switch");
  } finally {
    service.kill();
    await browser.close();
  }
}
