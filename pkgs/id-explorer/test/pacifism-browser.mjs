// Run after building the starter. Oracles: the actual guest's committed
// state and a real touch viewport. No production credentials or network.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length!==2) throw Error("Usage: node test/pacifism-browser.mjs");
const bytes=await readFile("built/try/player/apps/pacifism-web.wasm");
const instantiate=seed=>WebWasmApp.instantiate(bytes,BigInt(seed));

// Every seed starts with the same four chasers at the gate, and both
// post approaches are safe only in Safe Walls. A chaser encountered after
// crossing depends on the seed; pin that separate route to a known seed.
for (const seed of [0n,1234n,0xffffffffffffffffn]) {
  const app=await instantiate(seed);
  const fresh=app.snapshot();
  assert(!Object.hasOwn(JSON.parse(fresh),"walls"),"legacy snapshot bytes");
  for (const walls of ["classic","safe"]) {
    const event=JSON.stringify({cap:"pacifism.start",walls});
    app.update(1,event);
    const opening=app.records();
    assert.equal(opening.seed,String(seed));
    assert.deepEqual(opening.initial, {action:"pacifism.start",walls});
    app.update(1,JSON.stringify(opening.initial));
    assert.deepEqual(app.records(),opening);
    const routes=[["wwddddd","post"],["ssddddd","post"],["ddddd","gate"]];
    if (seed===1234n && walls==="classic") routes.push(["wddddddd","seeded-chaser"]);
    for (const [route,outcome] of routes) {
      app.update(1,"restart");
      for (const ch of route) app.update(1,ch);
      app.update(0,JSON.stringify({cap:"time.tick",interval:100,now:100}));
      const current=app.records();
      assert.equal(current.phase,outcome==="gate" || outcome==="post" && walls==="safe" ? "playing" : "lost");
      assert.equal(current.score,outcome==="gate" || outcome==="seeded-chaser" ? 2250 : 0);
      const snap=app.snapshot();
      app.restore(snap);
      assert.equal(app.snapshot(),snap);
      assert.deepEqual(app.records(),current);
      app.update(1,JSON.stringify(opening.initial));
      assert.deepEqual(app.records(),opening);
    }
  }
  app.restore(fresh);
  assert.equal(app.snapshot(),fresh);
  assert.equal(app.records().initial.walls,"classic");
}
console.log("Verified Pacifism wall rules, score, chasers, seeds, event replay and classic saves");

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({hasTouch:true,viewport:{width:360,height:756}});
  const errors=[];
  page.setDefaultTimeout(9000);
  page.on("pageerror",e=>errors.push(e.message));
  await page.route("**/*",async route=>{
    const url=new URL(route.request().url());
    if (url.origin!=="https://id.test" || !url.pathname.startsWith("/try/")) return route.abort();
    const path="built"+url.pathname+(url.pathname.endsWith("/") ? "index.html" : "");
    const type={html:"text/html",mjs:"text/javascript",css:"text/css",json:"application/json",wasm:"application/wasm"};
    try {
      await route.fulfill({body:await readFile(path),contentType:type[path.split(".").pop()]});
    } catch { await route.abort(); }
  });
  const open=async extra=>{
    await page.goto("https://id.test/try/player/?app=pacifism"+extra);
    await page.waitForSelector('body[data-state="ready"] #surface canvas');
  };
  const state=async()=>JSON.parse(await page.textContent("#records"));
  const settings=page.locator("#pacifism-settings");
  const change=(key,value)=>settings.locator('[name="'+key+'"]').selectOption(value);
  const apply=async()=>{
    await settings.locator(".primary").tap();
    await settings.waitFor({state:"hidden"});
    const expected=await settings.locator('[name="walls"]').inputValue();
    await page.waitForFunction(walls=>document.body.dataset.walls===walls,expected);
  };
  await open("");
  assert.deepEqual((await state()).initial,{action:"pacifism.start",walls:"classic",curve:"ramp-v1"});
  await page.tap("#step");
  assert.equal((await state()).ticks,1);
  await page.tap("#pacifism-options");
  await change("walls","safe");
  await change("hand","right");
  await change("backdrop","contrast");
  await change("feel","fine");
  assert.match(await settings.locator(".primary").textContent(),/Start new run/);
  await apply();
  const start=await state();
  assert.equal(start.initial.walls,"safe");
  assert.equal(start.ticks,0);
  await page.tap("#step");
  const copy=await state();
  await page.tap("#save-local");
  await page.waitForFunction(()=>!document.querySelector("#load-local").disabled);
  await page.tap('#keys [data-key="restart"]');
  assert.deepEqual(await state(),start);
  await page.tap("#pacifism-options");
  await change("walls","classic");
  await apply();
  assert.equal((await state()).initial.walls,"classic");
  await page.tap("#load-local");
  await page.waitForFunction(()=>document.querySelector("#progress-note").textContent.includes("restored"));
  assert.deepEqual(await state(),copy);
  // A deliberate new run retains a manually recovered run, even if it has
  // advanced only by clock ticks since the manual restore.
  await page.tap("#step");
  const beforeNew=await state();
  assert(beforeNew.ticks>0);
  assert.equal(await page.locator("#restart").textContent(),"New run");
  await page.tap("#restart");
  await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).ticks===0);
  assert.equal(await page.locator("#pause").textContent(),"Start");
  // Inspect the saved row, then exercise the real restore UI after a reload.
  const checkpointDeadline=Date.now()+6500;
  let previousStored=false;
  do {
    previousStored=await page.evaluate(ticks=>new Promise((resolve,reject)=>{
      const request=indexedDB.open("id-player-progress",1);
      request.onsuccess=()=>{
        const db=request.result, tx=db.transaction("working","readonly");
        const read=tx.objectStore("working").getAll();
        tx.oncomplete=()=>{
          db.close();
          resolve(read.result.some(row=>row.previous &&
            JSON.parse(JSON.parse(row.previous.payload).state).ticks===ticks &&
            JSON.parse(JSON.parse(row.copy.payload).state).ticks===0));
        };
        tx.onabort=()=>{db.close();reject(tx.error);};
      };
      request.onerror=()=>reject(request.error);
    }),beforeNew.ticks);
    if (previousStored) break;
    await delay(35);
  } while (Date.now()<checkpointDeadline);
  assert(previousStored,"committed previous run and its fresh replacement");
  await open("");
  const panel=page.locator("#autosave");
  if (!await panel.evaluate(el=>el.open)) await panel.locator("summary").tap();
  page.once("dialog",dialog=>dialog.accept());
  await page.tap("#auto-previous");
  await page.waitForFunction(expected=>JSON.stringify(JSON.parse(document.querySelector("#records").textContent))===expected,JSON.stringify(beforeNew));
  assert.equal(await page.locator("#pause").textContent(),"Resume");

  // Regular browser chrome on a broad landscape phone must not leave
  // the arena capped at the desktop midway width.
  await page.setViewportSize({width:960,height:360});
  const arenaBox=await page.locator("#surface canvas").boundingBox();
  const padBox=await page.locator(".direction-pad").boundingBox();
  assert(arenaBox && arenaBox.width>=460,"landscape playfield uses the available width");
  assert(padBox && padBox.x+padBox.width<=961 && padBox.y+padBox.height<=361,"landscape pad stays on screen");
  await page.setViewportSize({width:360,height:756});
  // An explicit replay link opens fresh, never the autosaved board.
  await open("&seed=4001&walls=safe");
  assert.equal((await state()).seed,"4001");
  assert.deepEqual((await state()).initial,{action:"pacifism.start",walls:"safe"});
  await page.tap("#pacifism-options");
  assert.equal(await settings.locator('[name="feel"]').inputValue(),"fine");
  await settings.getByText("Cancel",{exact:true}).tap();
  // Exercise the browser's actual fullscreen path before simulating denial.
  await page.tap("#focus-game");
  await page.waitForFunction(()=>document.fullscreenElement===document.documentElement);
  for (const size of [{width:360,height:756},{width:760,height:360}]) {
    await page.setViewportSize(size);
    await page.waitForFunction(({width,height})=>innerWidth===width && innerHeight===height,size);
    assert(await page.evaluate(()=>document.fullscreenElement===document.documentElement));
    for (const selector of ["#focus-game","#restart","#pause","#pacifism-options","#surface canvas",".thumbstick",".direction-pad button"]) {
      const controls=await page.locator(selector).all();
      assert(controls.length>0,selector+" exists");
      for (const control of controls) {
        const box=await control.boundingBox();
        assert(box && box.height>=43.9 && box.x>=0 && box.y>=0 &&
          box.x+box.width<=size.width+1 && box.y+box.height<=size.height+1,selector+" "+JSON.stringify(box));
      }
    }
  }
  await page.tap("#focus-game");
  await page.waitForFunction(()=>document.fullscreenElement===null &&
    !document.body.hasAttribute("data-pacifism-full"));
  assert.equal(await page.getAttribute("#focus-game","aria-pressed"),"false");
  console.log("PACIFISM_BROWSER_FULLSCREEN_OK");

  // Android can deny the browser API. This must still yield a complete
  // usable layout with an accessible exit, including after rotation.
  await page.evaluate(()=>{document.documentElement.requestFullscreen=()=>Promise.reject(Error("Rejected"));});
  await page.tap("#focus-game");
  await page.waitForSelector('body[data-pacifism-full]');
  for (const size of [{width:320,height:580},{width:760,height:296}]) {
    await page.setViewportSize(size);
    for (const sel of ["#focus-game","#restart","#pause","#pacifism-options","#surface canvas",".thumbstick",".direction-pad button"]) {
      for (const el of await page.locator(sel).all()) {
        const box=await el.boundingBox();
        assert.ok(box && box.height>=43.9 && box.x>=0 && box.y>=0 &&
          box.x+box.width<=size.width+1 && box.y+box.height<=size.height+1,sel+" "+JSON.stringify(box));
      }
    }
    assert((await page.locator(".thumbstick").boundingBox()).x>(await page.locator(".direction-pad").boundingBox()).x);
  }
  await page.tap("#focus-game");
  assert.equal(await page.getAttribute("#focus-game","aria-pressed"),"false");
  assert.equal((await state()).ticks,0);
  assert.deepEqual(errors,[]);
  console.log("Verified Pacifism settings, checkpoint rules, isolated replay, portrait and landscape controls and exit");
} finally {
  await browser.close();
}
