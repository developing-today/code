// Test a staged Player and real guest with local-only saves.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

const origin = "https://id.test";
const mime = {html:"text/html",css:"text/css",mjs:"text/javascript",wasm:"application/wasm",json:"application/json",svg:"image/svg+xml"};
const bytes = await readFile("built/try/player/apps/mastermind-web.wasm");
const seed = await WebWasmApp.instantiate(bytes,3n);
seed.reset(3);
const envelope = JSON.stringify({format:"id.activity/v1",id:"mastermind",version:"0.1.0",state:seed.snapshot(),player:1,seats:[1],alarms:[]});
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page = await browser.newPage({viewport:{width:390,height:800},hasTouch:true,serviceWorkers:"block"});
  page.setDefaultTimeout(11000);
  await page.addInitScript(save=>{
    if (sessionStorage.getItem("fixture-seeded")) return;
    localStorage.setItem("id-activity/v1/mastermind",save);
    sessionStorage.setItem("fixture-seeded","1");
  },envelope);
  await page.route("**/*",async route=>{
    const request = route.request(), u = new URL(request.url());
    if (request.method()!=="GET" || u.origin!==origin || !u.pathname.startsWith("/try/")) return route.abort();
    const file = "built"+u.pathname+(u.pathname.endsWith("/")?"index.html":"");
    const type = mime[file.split(".").at(-1)];
    if (!type) return route.abort();
    try { await route.fulfill({body:await readFile(file),contentType:type}); }
    catch (error) { if (error.code!=="ENOENT") throw error; await route.abort(); }
  });
  await page.goto(origin+"/try/player/?app=mastermind");
  await page.waitForSelector('body[data-state="ready"]');
  const deck = page.locator("#surface .puzzle-deck");
  const button = name=>deck.getByRole("button",{name,exact:true});
  const note = deck.getByRole("status");
  assert.equal(await deck.locator(".deck-tools").count(),0,"do not use the fixed-height card editor control frame");
  assert.equal(await deck.locator(".puzzle-deck-tools").count(),1);
  const records = async()=>JSON.parse(await page.locator("#records").textContent());
  const initial = await records();
  assert.equal(initial.secret,"????");
  assert.equal(initial.guesses.length,0);
  const suggest = button("Suggest");
  await suggest.focus();
  await page.keyboard.press("Enter");
  assert.match(await note.textContent(),/^SUGGEST [ROYGBP]{4}: 1296 codes fit/);
  assert.equal(await suggest.evaluate(el=>el===document.activeElement),true);
  assert.deepEqual((await records()).guesses,[]);
  assert.equal((await records()).score,initial.score);
  await button("Auto guess").tap();
  const auto = await records();
  assert.equal(auto.guesses.length,1);
  assert.equal(auto.score,initial.score-80);
  assert.equal(auto.app_result.outcome,"in_progress");
  await button("Hint (−150 score)").tap();
  const hinted=await records();
  assert.equal(hinted.score,auto.score-150);
  assert.match(hinted.secret,/^[ROYGBP]\?{3}$/);
  assert.match(await note.textContent(),/^HINT peg 1 is [ROYGBP] \(-150 score\)$/);
  await button("Undo (−50 score)").tap();
  const undone=await records();
  assert.equal(undone.score,hinted.score+80-50);
  assert.equal(undone.hints,1);
  assert.deepEqual(undone.guesses,[]);
  await page.reload();
  await page.waitForSelector('body[data-state="ready"]');
  assert.equal((await records()).score,undone.score);
  assert.equal((await records()).hints,1);
  await button("Hint (−150 score)").tap();
  assert.equal(await button("Hint (−150 score)").isDisabled(),true);
  for(let turn=0; turn<9 && (await records()).app_result.outcome==="in_progress"; turn++) await button("Auto guess").tap();
  assert.equal((await records()).app_result.outcome,"won");
  for(const label of ["Auto guess","Suggest","Hint (−150 score)","Undo (−50 score)"]) assert.equal(await button(label).count(),0);
  await button("Next code").tap();
  assert.equal((await records()).level,2);
  assert.equal((await records()).secret,"????");
  console.log("MASTERMIND_ASSISTS_BROWSER_OK");
} finally { await browser.close(); }
