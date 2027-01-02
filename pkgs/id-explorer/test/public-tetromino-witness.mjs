// Read-only public guest browser witness. No production account or score writes.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createHash } from "node:crypto";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const id="tetromino-well", origin="https://id-launchpad.developing-today.workers.dev";
const args=process.argv.slice(2);
const candidate=args[0]==="--candidate";
if(candidate) args.shift();
const version=parseArgs(args);
const overlays = new Map();
if(candidate) for(const file of ["touch/arcade.mjs","touch/view.mjs"]) overlays.set("/try/player/"+file,await readFile(new URL("../player/"+file,import.meta.url)));
const wasmUrl=origin+"/try/player/apps/"+id+"-web.wasm";
const digest=bytes=>createHash("sha256").update(bytes).digest("hex");
const get=async path=>{
  const r=await fetch(origin+path,{method:"GET",credentials:"omit",cache:"no-store",redirect:"error",signal:AbortSignal.timeout(20000)});
  assert.equal(r.status,200,path);return r;
};
const exact=async()=>assert.equal((await(await get("/version")).json()).version,version,"publication revision changed");
await exact();
const catalog=await(await get("/try/player/catalog.json")).json();
const entries=catalog.filter(row=>row.id===id);
assert.equal(entries.length,1);const entry=entries[0];
assert.equal(entry.sourceCommit,version);assert.match(entry.wasmSha256,/^[a-f0-9]{64}$/);
const {chromium}=await import(process.env.PLAYWRIGHT_CORE||"playwright-core");
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for(const width of [390]) {
    const context=await browser.newContext({viewport:{width,height:844},hasTouch:width===390,serviceWorkers:"block"});
    const errors=[],denied=[];
    try {
      const overlayLoads=new Set();
      await context.addInitScript(()=>localStorage.setItem("id.player.pad-style.v1","dpad"));
      await context.route("**/*",async route=>{
        const req=route.request();
        if(!allowed(req.method(),req.url())){
          denied.push({method:req.method(),path:new URL(req.url()).pathname});return route.abort();
        }
        const path=new URL(req.url()).pathname;
        if (overlays.has(path)) {
          overlayLoads.add(path);
          return route.fulfill({status:200,contentType:"text/javascript",body:overlays.get(path)});
        }
        return route.continue();
      });
      await context.routeWebSocket("**/*",socket=>socket.close());
      const page=await context.newPage();
      page.setDefaultTimeout(15000);
      page.on("pageerror",e=>errors.push(e.message));
      const deck=page.locator(".touch-screen");
      const control=name=>deck.getByRole("button",{name,exact:true});
      const records=async()=>JSON.parse(await page.textContent("#records"));
      const ready=async(reload=false)=>{
        const loaded=page.waitForResponse(r=>r.url()===wasmUrl);
        if(reload) await page.reload({waitUntil:"domcontentloaded"});
        else await page.goto(origin+"/try/player/?app="+id+"&seed=0",{waitUntil:"domcontentloaded"});
        await page.waitForSelector('body[data-state="ready"] #surface');
        const response=await loaded;assert.equal(response.status(),200);assert.equal(digest(await response.body()),entry.wasmSha256);
        await deck.waitFor({state:"visible"});
        assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),"viewport overflow");
      };
      const ptr={pointerId:7,pointerType:"touch",isPrimary:true,button:0,bubbles:true};
      const down=async name=>control(name).dispatchEvent("pointerdown",{...ptr,buttons:1});
      const up=async name=>control(name).dispatchEvent("pointerup",{...ptr,buttons:0});
      const click=async name=>control(name).dispatchEvent("click",{detail:1,bubbles:true});
      await ready();
      const initial=await records();
      assert.equal(initial.cursor.column,3);
      assert.equal(initial.turns,0);
      assert.equal(initial.paused,false);
      await down("Left");
      await page.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).cursor.column===0);
      await up("Left");await click("Left");
      const left=await records();
      assert.equal(left.cursor.column,0);assert.equal(left.turns,0);
      await page.waitForTimeout(450);assert.deepEqual(await records(),left,"release stops movement");
      await down("Up");await page.waitForTimeout(550);
      assert.deepEqual(await records(),left,"rotation remains edge triggered while held");
      await up("Up");await click("Up");
      const turned=await records();
      assert.equal(turned.cursor.rot,(left.cursor.rot+1)%4);assert.equal(turned.turns,0);
      await down("Down");await page.waitForTimeout(550);
      assert.deepEqual(await records(),turned,"drop remains edge triggered while held");
      await up("Down");await click("Down");
      const dropped=await records();assert.equal(dropped.turns,1);
      await control("Pause").tap();
      const paused=await records();assert.equal(paused.paused,true);
      assert.equal(await control("Left").count(),0);assert.equal(await control("Down").count(),0);
      await ready(true);
      assert.deepEqual(await records(),paused,"cold reload restores frozen guest");
      await control("Resume").tap();
      assert.equal((await records()).paused,false);
      assert.equal((await records()).turns,1);
      assert.deepEqual(errors,[]);
      assert.equal(overlayLoads.size,candidate?2:0,"exact candidate module set");
      await exact();
      console.log(JSON.stringify({id,version,width,wasmSha256:entry.wasmSha256,turns:1,edgeTriggered:true,coldPausedRestore:true,blockedRequests:denied}));
    } finally {await context.close();}
  }
} finally {await browser.close();}
console.log(candidate?"CANDIDATE_TETROMINO_BROWSER_OK":"PUBLIC_TETROMINO_BROWSER_OK",1);
