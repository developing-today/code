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
  await open("");
  assert.equal(await page.getAttribute("body","data-cabinet"),"play");
  assert.deepEqual((await state()).initial,{action:"pacifism.start",walls:"classic",curve:"ramp-v1"});
  // The deployed cabinet deliberately hides the staged debug Step control.
  // Advance via the user's actual Start/Pause controls instead.
  await page.tap("#pause");
  await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).ticks>=2);
  await page.tap("#pause");
  const beforeNew=await state();
  assert(beforeNew.ticks>=2);
  assert.equal(await page.locator("#pause").textContent(),"Resume");
  await page.waitForFunction(()=>document.fullscreenElement===document.documentElement);
  for (const size of [{width:360,height:756},{width:760,height:360}]) {
    await page.setViewportSize(size);
    await page.waitForFunction(({width,height})=>innerWidth===width && innerHeight===height,size);
    assert(await page.evaluate(()=>document.fullscreenElement===document.documentElement));
    for(const selector of ["#cabinet-tools","#pause","#surface canvas",".thumbstick",".direction-pad button"]) {
      const controls=await page.locator(selector).all();
      assert(controls.length>0,selector);
      for(const control of controls) {
        const box=await control.boundingBox();
        assert(box && box.height>=43.9 && box.x>=0 && box.y>=0 &&
          box.x+box.width<=size.width+1 && box.y+box.height<=size.height+1,selector+" "+JSON.stringify(box));
      }
    }
  }
  await page.setViewportSize({width:360,height:756});
  await page.tap("#cabinet-tools");
  await page.waitForSelector('body[data-cabinet="tools"]');
  assert.equal(await page.locator("#restart").textContent(),"New run");
  await page.tap("#restart");
  await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).ticks===0);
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
  await page.tap("#cabinet-tools");
  await page.waitForSelector('body[data-cabinet="tools"]');
  const panel=page.locator("#autosave");
  if (!await panel.evaluate(el=>el.open)) await panel.locator("summary").tap();
  page.once("dialog",dialog=>dialog.accept());
  await page.tap("#auto-previous");
  await page.waitForFunction(expected=>JSON.stringify(JSON.parse(document.querySelector("#records").textContent))===expected,JSON.stringify(beforeNew));
  await page.tap("#cabinet-tools");
  await page.waitForSelector('body[data-cabinet="play"] #surface canvas');
  assert.equal(await page.locator("#pause").textContent(),"Resume");
  assert.equal(await page.evaluate(()=>document.fullscreenElement),null);
  await open("&seed=4001&walls=safe");
  assert.equal((await state()).seed,"4001");
  assert.equal((await state()).initial.walls,"safe");
  assert.equal((await state()).ticks,0);
  assert.deepEqual(errors,[]);
  await exact();
  console.log(JSON.stringify({version,wasmSha256:entry.wasmSha256,checkpoint:true,newRun:true,resume:true,fullscreen:true,physical:false}));
  console.log("PUBLIC_PACIFISM_CHECKPOINT_FULLSCREEN_OK");
} finally {
  await browser.close();
}
