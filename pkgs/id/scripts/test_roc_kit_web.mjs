// Usage: node scripts/test_roc_kit_web.mjs field-notes.html bill-split.html recipe-scaler.html [stitch-row-counter.html]
//        node scripts/test_roc_kit_web.mjs --seed-germination seed-germination-planner.html
// Reject bad arguments before launching Chromium or writing images.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import { mkdir, readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const paths = process.argv.slice(2);
const seedOnly = paths[0] === "--seed-germination";
if ((seedOnly ? paths.length !== 2 : paths.length !== 3 && paths.length !== 4) || paths.some((path, index) => !path || path.startsWith("-") && !(seedOnly && index === 0 && path === "--seed-germination"))) {
  console.error("Usage: node scripts/test_roc_kit_web.mjs field-notes.html bill-split.html recipe-scaler.html [stitch-row-counter.html]");
  console.error("   or: node scripts/test_roc_kit_web.mjs --seed-germination seed-germination-planner.html");
  process.exit(2);
}
const [notes, bill, recipe, stitchCounter] = seedOnly ? [] : paths.map(path => pathToFileURL(path).href);
const seedPlanner = seedOnly ? pathToFileURL(paths[1]).href : null;
let chromium;
if (process.env.PLAYWRIGHT_CORE) {
  ({ chromium } = await import(pathToFileURL(resolve(process.env.PLAYWRIGHT_CORE)).href));
} else {
  const requireFromCwd = createRequire(join(process.cwd(), "package.json"));
  try {
    ({ chromium } = requireFromCwd("playwright"));
  } catch {
    ({ chromium } = await import("playwright"));
  }
}
const screenshots = process.env.ROC_KIT_SCREENSHOTS;
// Optional complete set built from the same Explorer definitions, from pkgs/id.
const all = process.env.ROC_KIT_EVERYDAY;
const tools = all ? (await import(pathToFileURL("../id-explorer/starter/tools.mjs"))).tools : [];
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
    await entry.fill("Keep this pending edit");
    await action("help");
    await contains("120 UTF-8 bytes");
    assert.equal(await entry.inputValue(),"Keep this pending edit");
    assert.match(await page.locator("#notice").innerText(),/last saved draft is unchanged/);
    assert.equal(await page.evaluate(() => document.activeElement.dataset.action),"help");
    cancelNext = true;
    await action("undo");
    assert.equal(cancelNext,false);
    assert.equal(await entry.inputValue(),"Keep this pending edit");
    await capture("field-notes");

    // Oracle: the meter counts UTF-8 bytes. Rejecting a paste or oversized
    // edit cannot overwrite either the current view or its saved copy.
    const full = "é".repeat(60);
    await entry.fill(full);
    assert.match(await page.locator("#meter").innerText(), /\b120\b/);
    await submit.click();
    await contains(full);
    assert.match(await page.locator("#notice").innerText(),/^Saved in this browser/);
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
    const prevented = await page.locator("[name=bill]").evaluate(input => {
      const clipboardData = new DataTransfer();
      clipboardData.setData("text/plain","4\n2");
      return !input.dispatchEvent(new ClipboardEvent("paste",{clipboardData,cancelable:true}));
    });
    assert.equal(prevented,true,"Reject line joins before the browser strips newlines");
    for (const [name, value] of Object.entries({ bill: "42.50", people: "3", tip: "18" })) {
      await page.locator(`[name="${name}"]`).fill(value);
    }
    await submit.click();
    await contains("$50.15");
    await contains("2 people pay $16.72");
    await contains("1 person pays $16.71");
    await capture("bill-split");
    await page.reload();
    await contains("$50.15");
    assert.equal(await page.locator("[name=bill]").inputValue(),"42.50");

    // Oracle: edit from original quantities, rescale from the source and
    // remove by exact label. Verify all changes persist over a fresh launch.
    await open(recipe,"Recipe Scaler");
    await action("example");
    await contains("2.25 cups flour");
    await page.getByRole("button",{name:"Edit cups flour"}).click();
    assert.equal(await page.locator("[name=amount]").inputValue(),"1.5");
    await page.locator("[name=amount]").fill("2");
    await submit.click();
    await contains("3 cups flour");
    await page.locator("[name=amount]").fill("1");
    await page.locator("[name=ingredient]").fill("tsp salt");
    await submit.click();
    await page.locator("[name=target]").fill("8");
    await page.locator("#rescale").click();
    await contains("4 cups flour");
    await contains("2 tsp salt");
    await capture("recipe-scaler");
    await page.getByRole("button",{name:"Remove tsp salt"}).click();
    await contains("Ingredient removed");
    await page.reload();
    await contains("4 cups flour");
    assert.equal(await stage.getByText("2 tsp salt").count(),0);

    if (stitchCounter) {
      // Oracle: 20 stitches and 10 rows across a 100 mm swatch scale to
      // 100 stitches and 50 rows on a 500 mm panel. The button actions and
      // line commands share state; three 8-row repeats end at row 24.
      await open(stitchCounter,"Stitch & Row Counter");
      await action("example");
      await contains("100 stitches across");
      await contains("50 rows high");
      await contains("Repeat 3 complete at row 24");
      await entry.fill("counter 8");
      await submit.click();
      await contains("Saved counter: row 0, stitches 0.");
      for (let row = 0; row < 24; row++) await action("row");
      await action("stitch");
      await contains("Saved counter: row 24, stitches 1.");
      await contains("Repeat 3 complete at row 24");
      const knittingResult = await stage.innerText();
      await capture("stitch-row-counter");
      await page.reload();
      await contains("Saved counter: row 24, stitches 1.");
      await contains("100 stitches across");
      assert.equal(await stage.innerText(),knittingResult,"Gauge and counter restore to the same visible session");
    }

    for (const tool of tools) {
      if (tool.id === "recipe-scaler" || tool.id === "bill-split") continue;
      await open(pathToFileURL(join(all,tool.id + ".html")).href,tool.title);
      for (const field of tool.fields) {
        await page.locator(`[name="${field.name}"]`).fill(field.example);
      }
      assert.equal(await submit.innerText(),tool.action);
      await submit.click();
      await stage.locator('[data-action="help"]').waitFor();
      assert.equal(await stage.locator(".sem-alert").count(),0,tool.id);
      await fit();
      const lines = await stage.locator(".sem-text").allTextContents();
      assert.ok(lines.length > 1,tool.id);
      await page.reload();
      await stage.locator('[data-action="help"]').waitFor();
      assert.deepEqual(await stage.locator(".sem-text").allTextContents(),lines,tool.id);
      for (const field of tool.fields) {
        const value = await page.locator(`[name="${field.name}"]`).inputValue();
        if (field.type === "time") assert.equal(value,field.example,tool.id);
        else assert.equal(parseFloat(value),parseFloat(field.example),tool.id);
      }
      console.log(`${device}: verified ${tool.id} form and restored values`);
    }
    await open(notes, "Field Notes");
    await contains(literal);
    assert.deepEqual(errors, [], "Offline page exceptions or network activity");
    console.log(`${device}: offline editor, backup, Bill Split, Recipe Scaler and Stitch & Row Counter passed`);
  } finally {
    await context.close();
  }
}

async function exerciseSeed(browser, url) {
  const candidateSha = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
  assert.match(candidateSha, /^[0-9a-f]{40}$/);
  if (process.env.ID_CANDIDATE_SHA) assert.equal(process.env.ID_CANDIDATE_SHA, candidateSha);
  const context = await browser.newContext({ viewport: { width: 360, height: 800 }, isMobile: true, hasTouch: true, offline: true });
  const page = await context.newPage();
  page.setDefaultTimeout(10000);
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("request", req => { if (/^(https?|wss?):/.test(req.url())) errors.push(req.url()); });
  page.on("websocket", socket => errors.push(socket.url()));
  try {
    await page.goto(url);
    const stage = page.locator("#stage");
    await stage.locator("h1").first().waitFor();
    assert.deepEqual(await stage.locator("h1").allTextContents(), ["Seed Germination Planner"]);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true, "narrow planner page must not overflow");
    await stage.locator('[data-action="example"]').click();
    const visible = await stage.innerText();
    assert.ok(visible.includes("Indoor sow date: 2026-02-18"), visible);
    assert.ok(visible.includes("Expected germination: 2026-02-25"), visible);
    assert.ok(visible.includes("Approximate maturity: 2026-06-19"), visible);
    assert.ok(visible.includes("Expected seedlings: 43 of 50"), visible);
    await page.reload();
    await stage.locator("h1").first().waitFor();
    const restored = await stage.innerText();
    assert.ok(restored.includes("Indoor sow date: 2026-02-18"), restored);
    assert.ok(restored.includes("Expected seedlings: 43 of 50"), restored);
    assert.deepEqual(errors, [], "offline page must not throw or request network resources");
    console.log("Verified packaged Seed Germination Planner at 360px", JSON.stringify({ candidateSha, appId: "seed-germination-planner", sowDate: "2026-02-18", seedlings: 43 }));
  } finally {
    await context.close();
  }
}

// Use the pinned test fonts when running in the browser Nix shell. A
// minimal runner may otherwise lay out text with zero-height line boxes.
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;

const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN ?? process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH });
try {
  if (seedOnly) {
    await exerciseSeed(browser, seedPlanner);
  } else {
    await exercise(browser, "desktop", { viewport: { width: 1280, height: 850 } });
    await exercise(browser, "phone", { viewport: { width: 360, height: 800 }, isMobile: true, hasTouch: true });
    await exercise(browser, "narrow-dark", { viewport: { width: 320, height: 640 }, isMobile: true, hasTouch: true, colorScheme: "dark" });
  }
} finally {
  await browser.close();
}
