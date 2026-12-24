// Usage: node test/checkpoint-browser.mjs (after build-starter.sh in the
// browser shell). Oracle: the actual Roc guest records survive a reload,
// another app cannot see this slot, and invalid input leaves play intact.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";

if (process.argv.length !== 2) throw new Error("usage: node test/checkpoint-browser.mjs");
const base = "https://id.test/try/player/";
const assets = {
  async fetch(req) {
    assert.ok(req.url.startsWith(base) || ["target","portraits"].some(name=>req.url===new URL("../community/"+name+".mjs",base).href),req.url);
    const path = new URL(req.url).pathname;
    const file = "built"+(path.endsWith("/") ? path+"index.html" : path);
    const mime = {html:"text/html",mjs:"text/javascript",css:"text/css",wasm:"application/wasm",json:"application/json"};
    return new Response(await readFile(file),{headers:{"content-type":mime[file.split(".").pop()]}});
  },
};
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page = await browser.newPage({hasTouch:true,viewport:{width:360,height:820}});
  page.setDefaultTimeout(8000);
  const errors = [], requests = [];
  page.on("pageerror",e=>errors.push(e.message));
  await page.route("**/*",async route=>{
    const url = route.request().url();
    requests.push(url);
    try {
      const res = await starterResponse(new Request(url),assets);
      await route.fulfill({status:res.status,headers:Object.fromEntries(res.headers),body:Buffer.from(await res.arrayBuffer())});
    } catch (e) {
      errors.push(e.message);
      await route.abort();
    }
  });
  async function open(id) {
    await page.goto(base+"?app="+id);
    await page.waitForSelector('body[data-state="ready"]');
  }
  const records = ()=>page.textContent("#records");
  const play = cell=>page.locator(".ttt-cell").nth(cell).tap();
  const message = text=>page.locator("#progress-note").filter({hasText:text}).waitFor();
  await open("tic-tac-toe");
  assert.ok(await page.locator("#load-local").isDisabled());
  assert.ok(await page.locator("#progress button").evaluateAll(nodes=>nodes.every(n=>n.offsetHeight>=44)));
  await play(0);
  const first = await records();
  const count = requests.length;
  await page.tap("#save-local");
  await message("Progress saved");
  await play(3);
  assert.notEqual(await records(),first);
  await page.tap("#load-local");
  await message("Progress restored");
  assert.equal(await records(),first);
  assert.equal(requests.length,count);
  await open("connect-four");
  assert.ok(await page.locator("#load-local").isDisabled());
  await open("tic-tac-toe");
  assert.equal(await records(),first);
  await page.waitForSelector("#activity[data-recovered]");
  await play(3);
  assert.notEqual(await records(),first);
  await page.tap("#load-local");
  await message("Progress restored");
  assert.equal(await records(),first);
  await page.evaluate(()=>{
    const key = Object.keys(localStorage).find(key=>key.startsWith("id-progress/v1/tic-tac-toe/"));
    const value = JSON.parse(localStorage.getItem(key));
    localStorage.setItem(key,JSON.stringify({...value,state:"broken"}));
  });
  await open("tic-tac-toe");
  await play(2);
  const live = await records();
  await page.tap("#load-local");
  await message("could not be restored");
  assert.equal(await records(),live);
  await page.tap("#forget-local");
  assert.ok(await page.locator("#load-local").isDisabled());
  await play(4);
  assert.notEqual(await records(),live);
  await open("tic-tac-toe");
  assert.ok(await page.locator("#load-local").isDisabled());
  await open("checklist");
  assert.ok(await page.locator("#copies").isVisible());
  assert.ok(await page.locator("#progress").isHidden());
  await open("timers");
  assert.ok(await page.locator("#progress").isHidden());
  await page.fill("#command","start tea 2s");
  await page.press("#command","Enter");
  await open("timers");
  await page.waitForSelector("#activity[data-recovered]");
  await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).rang===1);
  await open("timers");
  assert.equal(JSON.parse(await records()).rang,1);
  await open("bill-split");
  await page.fill("#command","split 10 2 18");
  await page.press("#command","Enter");
  const split=await records();
  await open("bill-split");
  await page.waitForSelector("#activity[data-recovered]");
  assert.equal(await records(),split);
  await open("faultline");
  assert.ok(await page.locator("#progress").isHidden());
  assert.ok(await page.locator("#save").isVisible());

  // A disabled device store still permits restoring within the same page.
  await page.addInitScript(()=>Object.defineProperty(window,"localStorage",{get(){throw new Error("Unavailable");}}));
  await open("tic-tac-toe");
  await play(0);
  await page.tap("#save-local");
  await message("session only");
  await play(3);
  await page.tap("#load-local");
  await message("Progress restored");
  assert.equal(await records(),first);
  assert.deepEqual(errors,[]);
  console.log("Verified mobile checkpoints, reload, isolation, invalid saves and unavailable storage");
} finally {
  await browser.close();
}
