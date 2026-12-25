// Run on a Fleet runner with the ID e2e Playwright version and Chromium.
// Exercise the actual build under the same policy as the static binding.
import { chromium } from "playwright-core";
import assert from "node:assert/strict";
import { copyFile, readFile, mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { pathToFileURL } from "node:url";
import { starterResponse } from "../src/starter.ts";

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
try {
  const dir = await mkdtemp(tmpdir() + "/id-browser-");
  try {
    const page = await browser.newPage();
    const file = dir + "/Everyday.html";
    await copyFile("built/try/everyday.download", file);
    await page.context().setOffline(true);
    await page.goto(pathToFileURL(file).href);
    await page.getByText("Total: $50.15").waitFor({ timeout: 8000 });
    await page.click('a[href="#recipe-scaler"]');
    await page.getByText("2.25 cups flour").waitFor({ timeout: 8000 });
    await page.click('a[href="#unit-price"]');
    await page.getByText("B costs less per unit").waitFor({ timeout: 8000 });
    await page.click('a[href="#savings-goal"]');
    await page.getByText("$46.88 a week for 4 weeks").waitFor({ timeout: 8000 });
    for (const [id,answer] of [
      ["floor-pack","Buy 10 boxes"],
      ["drive-time","Arrival: 01:45 next day"],
      ["power-cost","Cost: $29.70"],
      ["focus-blocks","Finish at 10:55"],
      ["reading-pace","248 pages left"],
      ["print-fit","Fill resolution is 300 ppi"],
      ["sale-price","Total: $63.30"],["trip-cost","Fuel cost: $35.00"],
      ["shift-hours","Total: 29 h 0 min (29.00 hours)"],["paint-plan","Buy 3 cans"],
    ]) {
      await page.click('a[href="#'+id+'"]');
      await page.locator("#result").getByText(answer,{exact:true}).waitFor({timeout:8000});
    }
    await page.click("#pin");
    await page.getByRole("button",{name:"Use inputs from Option 1"}).click();
    await page.locator("#result").getByText("Buy 3 cans").waitFor();
    await page.setInputFiles("#file", { name:"drive.json",mimeType:"application/json",buffer:Buffer.from(
      JSON.stringify({version:1,app:"trip-cost",miles:"600",mpg:"30",fuel:"3.5",travelers:"2"})) });
    await page.locator("#result").getByText("Fuel cost: $70.00").waitFor({ timeout:8000 });
    assert.equal(await page.inputValue("#trip-cost [name=miles]"),"600");
    assert.equal(await page.locator("a[href]:not([href^='#'])").count(),0);
    await page.click("#pin");
    await page.reload();
    await page.locator("#options").getByText("Fuel cost: $70.00").waitFor({timeout:8000});
    assert.equal(await page.inputValue("#trip-cost [name=miles]"),"600");
    const [download] = await Promise.all([page.waitForEvent("download"),page.click("#export-options")]);
    const tableFile = dir+"/Tables.html";
    await copyFile("built/try/tables.download",tableFile);
    await page.goto(pathToFileURL(tableFile).href);
    assert.equal(await page.locator("a[href],link[href],script[src]").count(),0);
    await page.setInputFiles("#file",{name:"trip.csv",mimeType:"text/csv",buffer:await readFile(await download.path())});
    await page.click("#apply");
    await page.locator("#workshop tbody tr").filter({hasText:"70.00"}).waitFor({timeout:8000});
    const [json] = await Promise.all([page.waitForEvent("download"),page.click("#json")]);
    assert.match(await readFile(await json.path(),"utf8"), /Fuel cost: \$70\.00/);
    await page.close();
    console.log("Verified all 14 calculators in a disconnected file");
  } finally {
    await rm(dir, { recursive: true });
  }
  for (const width of [360, 1200]) {
    const context = await browser.newContext({ viewport: { width, height: 860 } });
    const page = await context.newPage();
    page.setDefaultTimeout(8000);
    const errors = [];
    page.on("pageerror", err => errors.push(err.message));
    page.on("console", msg => { if (msg.type() === "error") console.warn(msg.text()); });
    await page.context().route("**/*", async route => {
      const url = route.request().url();
      if (!url.startsWith("https://id.test/try/")) {
        errors.push(url);
        return route.abort();
      }
      const response = await starterResponse(new Request(url), {
        async fetch(req) {
          let path = new URL(req.url).pathname;
          if (path.endsWith("/")) path += "index.html";
          const type = { html: "text/html", js: "text/javascript", css: "text/css", wasm: "application/wasm" }[path.split(".").pop()];
          return new Response(await readFile("built" + path), { headers: { "content-type": type || "application/octet-stream" } });
        },
      });
      await route.fulfill({ status: response.status, headers: Object.fromEntries(response.headers), body: Buffer.from(await response.arrayBuffer()) });
    });
    // Oracle: independently worked examples. Edited input must invalidate,
    // saving and file transfer must restore the editable originals.
    await page.goto("https://id.test/try/");
    const output = page.locator("#result");
    await output.getByText("2 people pay $16.72").waitFor();
    await page.click("#save");
    await page.fill("[name=bill]", "10");
    assert.ok(await page.isDisabled("#copy"));
    await page.click("#bill-split .primary");
    await output.getByText("Total: $11.80").waitFor();
    await page.click("#load");
    await output.getByText("Total: $50.15").waitFor();
    await page.click('a[href="#recipe-scaler"]');
    await output.getByText("2.25 cups flour").waitFor();
    await page.click("#add");
    const row = page.locator(".row").last();
    await row.locator("input").first().fill("2");
    await row.locator("input").last().fill("tbsp oil");
    await page.click("#recipe-scaler .primary");
    await output.getByText("3 tbsp oil").waitFor();
    const [download] = await Promise.all([page.waitForEvent("download"), page.click("#download")]);
    await row.locator("button").click();
    await page.click("#recipe-scaler .primary");
    await output.getByText("3 eggs").waitFor();
    assert.doesNotMatch(await output.innerText(), /oil/);
    await page.setInputFiles("#file", await download.path());
    await output.getByText("3 tbsp oil").waitFor();
    await page.setInputFiles("#file", { name: "bad.json", mimeType: "application/json", buffer: Buffer.from("{}") });
    // The live region itself holds a text node, not a matching child.
    await page.waitForFunction(() => document.getElementById("notice").textContent.includes("unchanged"));
    const box = await page.locator("#notice").boundingBox();
    assert.ok(box && box.width > 0 && box.height > 0, JSON.stringify(box));
    assert.match(await output.innerText(), /3 tbsp oil/);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await page.click('a[href="#unit-price"]');
    await output.getByText("B costs less per unit").waitFor();
    await page.fill("[name=sizeB]", "12");
    await page.click("#unit-price .primary");
    await output.getByText("A costs less per unit").waitFor();
    await page.click("#save");
    await page.goto("https://id.test/try/#savings-goal");
    await output.getByText("$46.88 a week for 4 weeks").waitFor();
    assert.ok(await page.isDisabled("#load"));
    await page.fill("[name=weeks]", "3");
    await page.click("#savings-goal .primary");
    await output.getByText("$125.00 a week for 3 weeks").waitFor();
    await page.click('a[href="#unit-price"]');
    await page.reload();
    await page.click("#load");
    await output.getByText("A costs less per unit").waitFor();
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    // Oracle: known results from independent worked examples. A pin must
    // retain the original result and inputs even after switching forms.
    for (const [id,answer] of [
      ["floor-pack","Buy 10 boxes"],
      ["drive-time","Arrival: 01:45 next day"],
      ["power-cost","Cost: $29.70"],
      ["focus-blocks","Finish at 10:55"],
      ["reading-pace","248 pages left"],
      ["print-fit","Fill resolution is 300 ppi"],
      ["sale-price","Total: $63.30"],["paint-plan","Buy 3 cans"],["shift-hours","Overnight shift"],
    ]) {
      await page.click('a[href="#'+id+'"]');
      await output.getByText(answer,{exact:true}).waitFor();
      await page.click("#save");
      assert.ok(await page.isEnabled("#load"));
      assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth <= innerWidth));
    }
    await page.fill('[name="unpaid"]',"465");
    await page.click("#shift-hours .primary");
    await output.filter({hasText:/shorter than the shift/}).waitFor();
    assert.ok(await page.isDisabled("#pin"));
    await page.click("#load");
    await output.getByText("Total: 29 h 0 min (29.00 hours)").waitFor();
    await page.click('a[href="#trip-cost"]');
    await output.getByText("Fuel cost: $35.00").waitFor();
    await page.click("#pin");
    assert.ok(await page.isDisabled("#pin"));
    await page.fill('#trip-cost [name="miles"]',"600");
    assert.ok(await page.isDisabled("#pin"));
    await page.click("#trip-cost .primary");
    await output.getByText("Fuel cost: $70.00").waitFor();
    await page.click("#pin");
    assert.equal(await page.locator("#options article").count(),2);
    await page.reload();
    await output.getByText("Fuel cost: $70.00").waitFor();
    const options = page.locator("#options");
    await options.getByText("Fuel cost: $35.00").waitFor();
    await options.getByText("Fuel cost: $70.00").waitFor();
    assert.ok(await page.isDisabled("#pin"));
    assert.equal(await page.inputValue("#trip-cost [name=miles]"),"600");
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth <= innerWidth));
    if (process.env.STORE_SCREENSHOTS)
      await page.screenshot({path:process.env.STORE_SCREENSHOTS+"/trip-"+width+".png",fullPage:true});
    await page.click('a[href="#sale-price"]');
    // A hash navigation completes on the next hashchange event.
    await output.getByText("Total: $63.30").waitFor();
    await page.locator("#comparison").waitFor({state:"hidden"});
    await page.click('a[href="#trip-cost"]');
    await page.getByRole("button",{name:"Use inputs from Option 1"}).click();
    await output.getByText("Fuel cost: $35.00").waitFor();
    assert.equal(await page.inputValue('#trip-cost [name="miles"]'),"300");
    const [sheet] = await Promise.all([page.waitForEvent("download"),page.click("#export-options")]);
    assert.equal(sheet.suggestedFilename(),"trip-cost-comparison.csv");
    const [workshop] = await Promise.all([
      page.context().waitForEvent("page"), page.click("#inspect-csv a")
    ]);
    workshop.setDefaultTimeout(8000);
    await workshop.setInputFiles("#file",{name:sheet.suggestedFilename(),mimeType:"text/csv",buffer:await readFile(await sheet.path())});
    await workshop.click("#apply");
    const rows = workshop.locator("#workshop table tbody tr");
    await rows.first().waitFor();
    assert.equal(await rows.count(),2);
    await workshop.fill("#find","70.00");
    assert.equal(await rows.count(),1);
    assert.match(await rows.first().innerText(),/Option 2/);
    assert.ok(await workshop.evaluate(()=>document.documentElement.scrollWidth <= innerWidth));

    // Files stay ephemeral until their owner opts in. Browser saves capture
    // the original data, projection, filter and incomplete pasted rows.
    const tableKey = "id.tables.workspace.v1";
    const stored = () => workshop.evaluate(key=>localStorage.getItem(key),tableKey);
    assert.equal(await stored(),null);
    workshop.once("dialog",dialog=>dialog.accept());
    await workshop.click("#keep-file");
    await workshop.reload();
    await rows.first().waitFor();
    assert.equal(await rows.count(),1);
    assert.equal(await workshop.inputValue("#find"),"70.00");
    await workshop.click("#paste");
    await workshop.fill("#text","City;Cost\nYork;");
    await workshop.selectOption("#separator",";");
    await workshop.reload();
    assert.equal(await workshop.inputValue("#text"),"City;Cost\nYork;");
    assert.equal(await workshop.inputValue("#separator"),";");
    await workshop.fill("#text","City;Cost\nYork;5\nYork;5\nPerth;2");
    await workshop.click("#apply");
    await workshop.check("#dedup");
    await workshop.click("#selection");
    await workshop.locator("#columns input").last().uncheck();
    await workshop.fill("#find","York");
    await workshop.reload();
    await rows.first().waitFor();
    assert.equal(await rows.count(),1);
    assert.equal(await rows.first().innerText(),"York");
    assert.ok(await workshop.isChecked("#dedup"));
    assert.ok(await workshop.evaluate(()=>document.documentElement.scrollWidth <= innerWidth));
    workshop.once("dialog",dialog=>dialog.accept());
    await workshop.click("#clear");
    assert.equal(await stored(),null);
    await workshop.close();
    assert.equal(await page.locator("#options article").count(),2);
    await page.getByRole("button",{name:"Remove Option 2"}).click();
    assert.equal(await page.locator("#options article").count(),1);
    console.log("Verified comparison CSV handoff at width",width);

    // An unfinished calculation and one remaining complete pin must round-trip
    // independently through a reload and a full backup. Reset keeps checkpoints.
    await page.click("#save");
    const miles = page.locator("#trip-cost [name=miles]");
    await miles.fill("");
    const [backup] = await Promise.all([page.waitForEvent("download"),page.click("#backup")]);
    await page.reload();
    await options.getByText("Fuel cost: $35.00").waitFor();
    assert.equal(await miles.inputValue(),"");
    assert.equal(await options.locator("article").count(),1);
    page.once("dialog",dialog=>dialog.accept());
    await page.click("#reset-workspace");
    await output.getByText("Fuel cost: $35.00").waitFor();
    assert.equal(await miles.inputValue(),"300");
    assert.equal(await options.locator("article").count(),0);
    assert.ok(await page.isEnabled("#load"));
    page.once("dialog",dialog=>dialog.accept());
    await page.setInputFiles("#file",await backup.path());
    await options.getByText("Fuel cost: $35.00").waitFor();
    assert.equal(await miles.inputValue(),"");

    // A second tab's persisted update must survive edits in a stale one.
    const other = await page.context().newPage();
    await other.goto(page.url());
    await other.fill("#trip-cost [name=miles]","600");
    await page.locator("#conflict").waitFor();
    await miles.fill("42");
    page.once("dialog",dialog=>dialog.accept());
    await page.click("#latest");
    await output.getByText("Fuel cost: $70.00").waitFor();
    assert.equal(await miles.inputValue(),"600");
    await other.close();
    console.log("Verified draft, pin, backup, reset and two-tab recovery at width",width);
    await page.goto("https://id.test/try/");
    await page.click('nav a[href="./peers/"]');
    await page.getByText("4 changes", {exact:true}).waitFor();
    await page.selectOption("#kind", "document.put");
    assert.equal(await page.locator("#results button").count(), 3);
    const [filter] = await Promise.all([page.waitForEvent("download"), page.click("#save-view")]);
    await page.selectOption("#kind", "");
    await page.setInputFiles("#open-view", await filter.path());
    await page.getByText("3 changes", {exact:true}).waitFor();
    await page.click('a[href="/try/"]');
    await page.click('a[href="./flight/"]');
    await page.locator("#sky").waitFor();
    assert.deepEqual(errors, []);
    console.log("Verified browser workflow at width", width);
    await context.close();
  }
} finally {
  await browser.close();
}
