// Usage: bun check.cjs GENERATED_FILE.html
const { chromium } = require("../../e2e/node_modules/@playwright/test");
const { pathToFileURL } = require("node:url");
const fs = require("node:fs");
const assert = require("node:assert/strict");
const {execFileSync} = require("node:child_process");
if (process.argv.length !== 3) throw Error("Expected Toolroom HTML file");

async function run() {
 const browser = await chromium.launch({args:["--no-sandbox"]});
 try {
  for (const mobile of [false,true]) {
    const settings = {offline:true,hasTouch:mobile,isMobile:mobile,viewport:{width:mobile?360:1100,height:800}};
    const context = await browser.newContext(settings);
    const page = await context.newPage();
    page.on("pageerror", e => console.error(e));
    const bad = [];
    page.on("request", req => {if (/^https?:/.test(req.url())) bad.push(req.url());});
    page.setDefaultTimeout(8000);
    await page.goto(pathToFileURL(process.argv[2]).href);
    const click = async sel => mobile ? page.tap(sel) : page.click(sel);
    await page.waitForSelector("#DRILL-01 button");
    assert.equal(await page.innerText("#summary"), "3 of 3 available");
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    const row="#DRILL-01 button";
    const filterCount = page.locator("#filter-count");
    const originalStatus = await filterCount.elementHandle();
    assert.equal(await filterCount.getAttribute("role"), "status");
    assert.equal(await filterCount.innerText(), "Showing 3 of 3 items.");
    await page.selectOption("#availability", "loaned");
    await page.getByText("No equipment matches this filter.").waitFor();
    assert.equal(await filterCount.innerText(), "Showing 0 of 3 items.");
    await page.selectOption("#availability", "available");
    await click(row);
    assert.equal(await page.locator("#DRILL-01").count(), 0);
    assert.equal(await page.evaluate(() => document.activeElement.id), "availability");
    await page.selectOption("#availability", "loaned");
    assert.equal(await page.locator("#list article").count(), 1);
    assert.equal(await page.innerText("#summary"), "2 of 3 available");
    assert.equal(await filterCount.innerText(), "Showing 1 of 3 items.");
    assert.equal(await originalStatus.evaluate(e => e.isConnected), true);
    page.once("dialog", dlg=>dlg.dismiss());
    await click(row);
    assert.equal(await page.innerText(row),"Return");
    await page.selectOption("#person","BORROWER-BOB");
    assert(await page.isDisabled(row));
    const [download] = await Promise.all([page.waitForEvent("download"), click("#save")]);
    const path = await download.path();
    assert(!/borrower|alice|bob|script|wasm|checkout|<button|<form/i.test(fs.readFileSync(path,"utf8")));
    const card = await context.newPage();
    await card.setContent(fs.readFileSync(path,"utf8"));
    const rows = await card.locator("article").evaluateAll(els=>els.map(el=>[...el.children].map(node=>node.textContent)));
    const native = execFileSync("../../apps/lending/stdio/lending-stdio",[],{input:"checkout DRILL-01 BORROWER-ALICE\ncsv\n",encoding:"utf8"});
    const lines=native.split("equipment_code,name,available\n")[1].split("\n").slice(0,3);
    assert.equal(rows.length,3);
    assert.deepEqual(rows.map(([code,name,state])=>JSON.stringify(code)+","+JSON.stringify(name)+","+(state==="Available")),lines);
    assert.equal(rows[0][2],"On loan");
    await page.selectOption("#person","BORROWER-ALICE");
    page.once("dialog", dlg=>dlg.accept());
    await click(row);
    assert.equal(await page.innerText("#summary"),"3 of 3 available");
    await page.getByText("No equipment matches this filter.").waitFor();
    assert.equal(await page.evaluate(() => document.activeElement.id), "availability");
    await page.selectOption("#availability", "all");
    assert.equal(await card.locator("strong").first().textContent(),"On loan");
    await click(row);
    const [privateFile] = await Promise.all([page.waitForEvent("download"), click("#save-desk")]);
    assert.equal(privateFile.suggestedFilename(), "Toolroom-private-desk.json");
    const saved = JSON.parse(fs.readFileSync(await privateFile.path(), "utf8"));
    assert.equal(saved.format, "id.lending-desk.loans.v1");
    assert.deepEqual(saved.loans, [{equipment:"DRILL-01", borrower:"BORROWER-ALICE"}]);
    await page.reload();
    await page.waitForSelector(row);
    assert.equal(await page.innerText("#summary"),"3 of 3 available");
    const input = page.locator("#load-desk");
    await input.setInputFiles({
      name:"saved.json", mimeType:"application/json", buffer:Buffer.from(JSON.stringify(saved)),
    });
    await page.getByText("Cordless drill: Loan added").waitFor();
    assert.equal(await page.innerText("#summary"),"3 of 3 available");
    await click("#apply-desk");
    await page.getByText("Private desk restored.").waitFor();
    assert.equal(await page.innerText("#summary"),"2 of 3 available");
    assert.equal(await page.innerText(row),"Return");
    const invalid = {...saved, loans:[...saved.loans, ...saved.loans]};
    await input.setInputFiles({
      name:"invalid.json", mimeType:"application/json", buffer:Buffer.from(JSON.stringify(invalid)),
    });
    await page.getByText("Could not load that desk file. Current loans were kept.").waitFor();
    assert.equal(await page.innerText("#summary"),"2 of 3 available");
    // Generate the conflicting save from a second independently prepared desk,
    // not by editing the first desk's file. Both contexts are offline.
    const secondContext = await browser.newContext(settings);
    const second = await secondContext.newPage();
    second.on("request", req => {if (/^https?:/.test(req.url())) bad.push(req.url());});
    second.setDefaultTimeout(8000);
    await second.goto(pathToFileURL(process.argv[2]).href);
    await second.waitForSelector(row);
    assert.equal(await second.innerText("#summary"),"3 of 3 available");
    await second.selectOption("#person","BORROWER-BOB");
    const clickSecond = sel => mobile ? second.tap(sel) : second.click(sel);
    await clickSecond(row);
    assert.equal(await second.innerText(row),"Return");
    const [otherDownload] = await Promise.all([second.waitForEvent("download"), clickSecond("#save-desk")]);
    const otherBytes = fs.readFileSync(await otherDownload.path());
    assert.deepEqual(JSON.parse(otherBytes).loans, [{equipment:"DRILL-01", borrower:"BORROWER-BOB"}]);
    const conflict = {name:"conflict.json", mimeType:"application/json", buffer:otherBytes};
    await input.setInputFiles(conflict);
    await page.getByText("Cordless drill: Different borrower").waitFor();
    assert.equal(await page.innerText(row),"Return");
    assert.doesNotMatch(await page.innerText("#desk-review"), /BORROWER-|Alice|Bob/);
    assert.equal(await page.evaluate(() => document.activeElement.id), "cancel-desk");
    await page.keyboard.press("Enter");
    await page.getByText("Replacement canceled. Current loans were kept.").waitFor();
    assert.equal(await page.evaluate(() => document.activeElement.id), "load-desk");
    assert.equal(await page.innerText(row),"Return");
    assert.equal(await second.innerText(row),"Return");
    await input.setInputFiles(conflict);
    await page.getByText("Cordless drill: Different borrower").waitFor();
    page.once("dialog", dlg=>dlg.accept());
    await click(row);
    await click("#apply-desk");
    await page.getByText("Desk changed during review. Choose the file again.").waitFor();
    assert.equal(await page.innerText("#summary"),"3 of 3 available");
    assert.equal(await second.innerText(row),"Return");
    await input.setInputFiles(conflict);
    await page.getByText("Cordless drill: Loan added").waitFor();
    await click("#apply-desk");
    await page.getByText("Private desk restored.").waitFor();
    assert(await page.isDisabled(row));
    await page.selectOption("#person","BORROWER-BOB");
    assert.equal(await page.innerText(row),"Return");
    page.once("dialog", dlg=>dlg.accept());
    await click(row);
    assert.equal(await page.innerText("#summary"),"3 of 3 available");
    assert.equal(await second.innerText("#summary"),"2 of 3 available");
    assert.equal(await second.innerText(row),"Return");
    assert.deepEqual(bad,[]);
    console.log("TOOLROOM_TWO_DESKS_OK", mobile?"touch":"desktop");
    await secondContext.close();
    console.log("TOOLROOM_OK", mobile?"touch":"desktop", JSON.stringify(rows));
    await context.close();
  }
 } finally { await browser.close(); }
}
run().catch(e=>{console.error(e);process.exitCode=1;});
