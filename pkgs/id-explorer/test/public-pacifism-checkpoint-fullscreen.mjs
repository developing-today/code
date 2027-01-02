// Actual published no-overlay Pacifism acceptance. Fresh anonymous profile,
// synthetic local progress; all non-GET and cross-origin requests blocked.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { setTimeout as delay } from "node:timers/promises";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const version = parseArgs(process.argv.slice(2));
const origin = "https://id-launchpad.developing-today.workers.dev";
const get = async path => {
  const r = await fetch(origin + path, {method:"GET",credentials:"omit",cache:"no-store",redirect:"error",signal:AbortSignal.timeout(20000)});
  assert.equal(r.status,200,path);
  return r;
};
const exact = async () => assert.equal((await (await get("/version")).json()).version,version);
await exact();
const entries = (await (await get("/try/player/catalog.json")).json()).filter(e=>e.id==="pacifism");
assert.equal(entries.length,1);
const entry=entries[0];
assert.equal(entry.sourceCommit,version);
assert.match(entry.wasmSha256,/^[a-f0-9]{64}$/);
const wasmUrl=origin+"/try/player/apps/pacifism-web.wasm";
const {chromium}=await import(process.env.PLAYWRIGHT_CORE || "playwright-core");
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE=process.env.ID_BROWSER_FONTS;
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  const page=await browser.newPage({hasTouch:true,viewport:{width:360,height:756},serviceWorkers:"block"});
  const errors=[];
  page.setDefaultTimeout(15000);
  page.on("pageerror",e=>errors.push(e.message));
  await page.route("**/*",async route=>{
    const req=route.request();
    if (!allowed(req.method(),req.url())) return route.abort();
    return route.continue();
  });
  await page.routeWebSocket("**/*",socket=>socket.close());
  const open=async extra=>{
    const loaded=page.waitForResponse(r=>r.url()===wasmUrl);
    await page.goto(origin+"/try/player/?app=pacifism"+extra,{waitUntil:"domcontentloaded"});
    await page.waitForSelector('body[data-state="ready"] #surface canvas');
    const response=await loaded;
    assert.equal(response.status(),200);
    assert.equal(createHash("sha256").update(await response.body()).digest("hex"),entry.wasmSha256);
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

  assert.deepEqual(errors,[]);
  await exact();
  console.log(JSON.stringify({version,wasmSha256:entry.wasmSha256,checkpoint:true,newRun:true,resume:true,fullscreen:true,physical:false}));
  console.log("PUBLIC_PACIFISM_CHECKPOINT_FULLSCREEN_OK");
} finally {
  await browser.close();
}
