// Usage: node scripts/test_roc_kit_web.mjs field-notes.html bill-split.html
// Two paths only. Reject bad arguments before launching Chromium or writing images.
import assert from "node:assert/strict";
import { mkdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const paths = process.argv.slice(2);
if (paths.length !== 2 || paths.some(path => !path || path.startsWith("-"))) {
  console.error("Usage: node scripts/test_roc_kit_web.mjs field-notes.html bill-split.html");
  process.exit(2);
}
const [notes, bill] = paths.map(path => pathToFileURL(path).href);
const { chromium } = await import("playwright");
const screenshots = process.env.ROC_KIT_SCREENSHOTS;
if (screenshots) await mkdir(screenshots, { recursive: true });

async function exercise(browser, device, options) {
  const context = await browser.newContext({ ...options, offline: true, acceptDownloads: true });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  const errors = [];
  page.on("console", msg => { if (msg.type() === "error") console.error(msg.text().slice(0,300)); });
  page.on("pageerror", error => { console.error(error.message.slice(0,300)); errors.push(error.message); });
  page.on("request", req => {
    if (/^(https?|wss?):/.test(req.url())) errors.push(req.url());
  });
  page.on("websocket", socket => errors.push(socket.url()));
  let cancelNext = false;
  page.on("dialog", async dialog => {
    if (dialog.type() === "beforeunload") return dialog.accept();
    if (dialog.type() !== "confirm") errors.push(dialog.message());
    if (cancelNext) {
      cancelNext = false;
      await dialog.dismiss();
    } else {
      await dialog.accept();
    }
  });

  const stage = page.locator("#stage");
  const entry = page.locator("textarea#entry");
  const submit = page.locator("#submit");
  const action = name => stage.locator(`[data-action="${name}"]`).click();
  const contains = text => stage.getByText(text, { exact: false }).first().waitFor();
  const fit = async () => {
    const [width, viewport] = await page.evaluate(() =>
      [document.documentElement.scrollWidth, document.documentElement.clientWidth]);
    assert.equal(viewport, options.viewport.width, "Missing or incorrect viewport configuration");
    assert.ok(width <= viewport + 1, `${device} layout overflows: ${width} > ${viewport}`);
  };
  async function open(url, title) {
    await page.goto(url);
    await stage.locator("h1").first().waitFor();
    assert.deepEqual(await stage.locator("h1").allTextContents(), [title]);
    await fit();
  }
  async function capture(name) {
    await fit();
    if (screenshots) {
      await page.screenshot({ path: join(screenshots, `${name}-${device}.png`), fullPage: true });
    }
  }
  async function save(text) {
    await entry.fill(text);
    await submit.click();
    await contains(text);
  }
  try {
    // Oracle: persisted content is the last accepted edit. History is session-local.
    await open(notes, "Field Notes");
    assert.equal((await page.locator("#entry-label").textContent()).trim(), "Draft");
    const original = "Pick up bread at the café";
    await save(original);
    await page.reload();
    await contains(original);
    await save("Ask about the train");
    await action("undo");
    await contains(original);
    await action("redo");
    await contains("Ask about the train");
    cancelNext = true;
    await action("reset");
    assert.equal(cancelNext, false, "Reset must ask before discarding the draft");
    await contains("Ask about the train");
    await action("help");
    await contains("120 UTF-8 bytes");
    await capture("field-notes");

    // Oracle: the meter counts UTF-8 bytes. Rejecting a paste or oversized
    // edit cannot overwrite either the current view or its saved copy.
    const full = "é".repeat(60);
    await entry.fill(full);
    assert.match(await page.locator("#meter").innerText(), /\b120\b/);
    await submit.click();
    await contains(full);
    await fit();
    for (const bad of [full + "é", "re\nset"]) {
      await entry.fill(bad);
      if (await submit.isEnabled()) await submit.click();
      await contains(full);
      await page.reload();
      await contains(full);
    }

    // Oracle: markup stays literal through rendering, backup and import.
    const literal = '<img src=x onerror="window.injected=1"> café';
    await save(literal);
    assert.equal(await stage.locator("img[src=x]").count(), 0);
    const [download] = await Promise.all([page.waitForEvent("download"), page.locator("#backup").click()]);
    const bytes = await readFile(await download.path());
    assert.ok(JSON.parse(bytes.toString("utf8")));
    await action("reset");
    await contains("No draft yet.");
    await page.reload();
    await contains("No draft yet.");
    const upload = buffer => page.locator("#import").setInputFiles({
      name: "backup.json", mimeType: "application/json", buffer,
    });
    await upload(bytes);
    await contains(literal);
    assert.equal(await stage.locator("img[src=x]").count(), 0);
    assert.equal(await page.evaluate(() => window.injected), undefined);
    const before = await page.locator("#notice").textContent();
    await upload(Buffer.from('{"format":"invalid","snapshot":"set erased"}'));
    await page.waitForFunction(old => document.querySelector("#notice").textContent !== old, before);
    await contains(literal);
    await page.reload();
    await contains(literal);

    // Oracle: a $42.50 bill + rounded 18% tip is $50.15. Two of the three
    // people pay one cent more. The two apps must not share a storage key.
    await open(bill, "Bill Split");
    for (const [name, value] of Object.entries({ bill: "42.50", people: "3", tip: "18" })) {
      await page.locator(`[name="${name}"]`).fill(value);
    }
    await submit.click();
    await contains("$50.15");
    await contains("2 people pay $16.72");
    await contains("1 person pays $16.71");
    await capture("bill-split");
    await open(notes, "Field Notes");
    await contains(literal);
    assert.deepEqual(errors, [], "Offline page exceptions or network activity");
    console.log(`${device}: offline editor, backup, validation and Bill Split passed`);
  } finally {
    await context.close();
  }
}

const browser = await chromium.launch({ executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH });
try {
  await exercise(browser, "desktop", { viewport: { width: 1280, height: 850 } });
  await exercise(browser, "phone", { viewport: { width: 360, height: 800 }, isMobile: true, hasTouch: true });
} finally {
  await browser.close();
}
