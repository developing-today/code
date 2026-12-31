// Optional local report. Oracle: staged guest records after one named activation.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";
import { compare, contract, effect } from "./action-parity.mjs";
import { checkDockyard } from "./dockyard-browser.mjs";

const base = "https://id.test/try/player/";
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
async function open(width) {
  const page = await browser.newPage({viewport:{width,height:800},hasTouch:true,serviceWorkers:"block"});
  page.setDefaultTimeout(5000);
  await page.route("**/*",async route => {
    const request = route.request();
    if (request.method() !== "GET" || !request.url().startsWith("https://id.test/try/"))
      return route.abort();
    const response = await starterResponse(new Request(request.url()),{
      async fetch(req) {
        const path = new URL(req.url).pathname.replace(/\/$/,"/index.html");
        const mime = {html:"text/html",mjs:"text/javascript",css:"text/css",wasm:"application/wasm",json:"application/json"};
        try {
          return new Response(await readFile("built"+path),{headers:{"content-type":mime[path.split(".").pop()]}});
        } catch { return new Response(null,{status:404}); }
      },
    });
    await route.fulfill({status:response.status,headers:Object.fromEntries(response.headers),
      body:Buffer.from(await response.arrayBuffer())});
  });
  return page;
}

async function run(page,app,width,fault=false) {
  const keys = page.locator("#keys");
  const button = name => keys.getByRole("button",{name,exact:true});
  const records = async () => JSON.parse(await page.textContent("#records"));
  const ready = () => page.waitForSelector("body[data-state=ready]");
  if (app === "wildfire-spread") await page.clock.setFixedTime(new Date(1797646291436));
  await page.goto(base+"?app="+app);
  await ready();
  await page.evaluate(() => document.fonts.ready.then(() => true));
  async function inspect(context,expected) {
    const state = await records();
    const names = contract(app,state,width);
    const controls = [];
    for (const node of await keys.locator("button:visible").all()) {
      const key = await node.getAttribute("data-key");
      const named = names.has(key) && await node.and(button(names.get(key))).count() === 1;
      controls.push({key,named,disabled:await node.isDisabled()});
    }
    const report = compare(app,state,await page.textContent("#surface"),controls);
    const mismatch = effect(state,expected);
    const observed = Object.fromEntries(mismatch.map(field=>[field,state[field]]));
    console.log(JSON.stringify({app,width,context,...report,mismatch,observed}));
    if (app === "wildfire-spread") {
      assert.deepEqual(report.findings,[]);
      assert.deepEqual(report.unknown,[]);
      assert.deepEqual(mismatch,[]);
    }
    return {report,mismatch};
  }
  async function activate(key,context,expected) {
    const name = contract(app,await records(),width).get(key);
    const target = button(name);
    if (await target.count() !== 1 || !await target.isEnabled()) {
      throw Error("Cannot activate "+context+" via "+name);
    }
    if (width === 1280) await target.press("Enter");
    else {
      // Center a wrapped mobile deck before hit testing (including after reflow).
      await target.evaluate(node => node.scrollIntoView({block:"center",behavior:"instant"}));
      await target.tap({trial:true});
      await target.tap();
    }
    // Give asynchronous presenters time to paint without ever activating twice.
    await page.waitForFunction(want => {
      const state = JSON.parse(document.querySelector("#records").textContent);
      return Object.entries(want).every(([field,value]) => state[field] === value);
    },expected,{timeout:1500}).catch(error => {
      if (error.name !== "TimeoutError") throw error;
    });
    return inspect(context,expected);
  }
  if (app === "wildfire-spread") {
    const surface = page.locator("#surface");
    const level = keys.locator('[data-key="v"]:visible');
    await inspect("initial",{ticks:0});
    assert.equal(await level.count(),1);
    await activate("n","step",{ticks:1});
    const {score,saved} = await records();
    assert.equal(await level.count(),0);
    await page.reload();
    await ready();
    await inspect("reload",{ticks:1,score,saved});
    assert.equal(await level.count(),0);
    const paid = {ticks:1,score:score-50,saved};
    if (width === 1280) {
      await surface.press("h");
      await inspect("keyboard-hint",paid);
    } else {
      await activate("h","hint",paid);
    }
    assert.match(await surface.textContent(),/nearest legal ring square/);
    await activate("help","help",paid);
    assert.match(await surface.textContent(),/Cut downwind first/);
    assert.equal(await keys.locator('[data-key="h"]:visible').count(),0);
  } else if (fault) {
    const launch = button("Launch");
    await launch.evaluate(node => { node.hidden = true; });
    assert.ok((await inspect("negative-hidden",{})).report.findings.includes("missing:launch"));
    await keys.locator('[data-key="launch"]').evaluate(node => {
      node.hidden = false;
      node.addEventListener("keydown",event => {
        event.preventDefault();
        event.stopImmediatePropagation();
        document.querySelector('#keys [data-key="solo"]').click();
      },{capture:true,once:true});
    });
    assert.deepEqual((await activate("launch","negative-route",{mode:"2p"})).mismatch,["mode"]);
    assert.equal((await records()).mode,"solo");
  } else if (app === "dockyard-dash") {
    await inspect("moored",{mode:"moored"});
    await activate("solo","solo",{mode:"solo"});
    await page.reload();
    await ready();
    await inspect("reload",{mode:"solo"});
    await activate("reset","reset",{mode:"moored"});
    await activate("launch","launch",{mode:"2p"});
    const step = page.getByRole("button",{name:"Step",exact:true});
    for (let i=0; i<40 && (await records()).app_result.outcome==="in_progress"; i++)
      await step.press("Enter");
    const final = await records();
    if (final.app_result.outcome === "in_progress") throw Error("Race did not finish");
    await inspect("terminal",{});
    const next = await activate("next","next",{level:final.level+1,course:(final.course+1)%5,mode:"2p"});
    assert.deepEqual(next.mismatch,[]);
    assert.equal((await records()).app_result.outcome,"in_progress");
    assert.equal(await button("Next").count(),0);
  } else if (app === "crank-castle") {
    await inspect("initial",{solo:false,hints:0,debt:0});
    await activate("solo","cpu",{solo:true});
    await activate("hint","paid",{hints:1,debt:50});
  } else {
    await inspect("initial",{hints:0});
    for (let hints=1; hints<=3; hints++) {
      const result = await activate("hint","hint-"+hints,{hints});
      if (result.mismatch.length) break;
    }
  }
}

async function checkMovingLoad(page, width) {
  const toolbar = page.locator(".sem-doc-actions");
  const tap = name => toolbar.getByRole("button", {name, exact:true}).tap();
  const message = async () => JSON.parse(await page.textContent("#records")).message;
  const choices = () => toolbar.getByRole("button", {name:/^Answer /}).allTextContents();
  const ready = () => page.waitForSelector("body[data-state=ready]");
  await page.clock.setFixedTime(new Date(1797646291435)); // Start with variant zero.
  await page.goto(base+"?app=moving-load-estimator");
  await ready();
  await tap("Items");
  assert.match(await page.textContent("#records"), /wardrobe-box/);
  await tap("Challenge");
  assert.deepEqual(await choices(), ["Answer 68","Answer 56","Answer 62"]);
  await tap("Answer 62");
  assert.match(await message(), /Correct!.*Score 100/);
  assert.deepEqual(await choices(), []);
  await tap("Next");
  assert.deepEqual(await choices(), ["Answer 4","Answer 5","Answer 6"]);
  await tap("Hint");
  assert.match(await message(), /Hint \(-40 pts\).*Score 60/);
  await tap("Hint");
  assert.match(await message(), /already paid/);
  await tap("Quit");
  assert.match(await message(), /Challenge quit - score 60 forfeited/);
  await page.reload();
  await ready();
  assert.deepEqual(await choices(), []);
  await tap("Challenge");
  await tap((await choices())[0]);
  assert.match(await message(), /Wrong!|Correct!/);
  await tap("Quit");
  console.log("Moving Load Estimator passed at", width);
}

try {
  if (process.argv.includes("--moving-load")) {
    for (const width of [360,390,1280]) {
      const page = await open(width);
      try { await checkMovingLoad(page,width); }
      finally { await page.close(); }
    }
  } else if (process.argv.includes("--self-test")) {
    const page = await open(1280);
    await run(page,"dockyard-dash",1280,true);
    await page.close();
    await checkDockyard(await open(360),base);
  } else {
    const focused = process.argv.includes("--wildfire");
    for (const width of [360,390,1280]) {
      for (const app of focused ? ["wildfire-spread"] : ["dockyard-dash","crank-castle","drift-salvage","wildfire-spread"]) {
        const page = await open(width);
        try { await run(page,app,width); }
        catch (error) { if (focused) throw error; console.log(JSON.stringify({app,width,unsupported:error.message.split("\n")[0]})); }
        finally { await page.close(); }
      }
    }
  }
} finally { await browser.close(); }
