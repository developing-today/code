// GET-only published browser validation, or explicitly labeled staged overlays.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const origin="https://id-launchpad.developing-today.workers.dev", id="cal-shared";
const args=process.argv.slice(2), candidate=args[0]==="--candidate";
const version=parseArgs(candidate?args.slice(1):args);
const wasmUrl=origin+"/try/player/apps/"+id+"-web.wasm";
const digest=bytes=>createHash("sha256").update(bytes).digest("hex");
const get=async path=>{
  const r=await fetch(origin+path,{method:"GET",credentials:"omit",cache:"no-store",redirect:"error",signal:AbortSignal.timeout(20000)});
  assert.equal(r.status,200,path);return r;
};
const exact=async()=>assert.equal((await(await get("/version")).json()).version,version,"publication revision changed");
await exact();
const catalog=await(await get("/try/player/catalog.json")).json();
const entries=catalog.filter(e=>e.id===id);assert.equal(entries.length,1);
const entry=entries[0];assert.equal(entry.sourceCommit,version);assert.match(entry.wasmSha256,/^[a-f0-9]{64}$/);
const wasm=candidate?await readFile(new URL("../../id/apps/cal-shared/web/cal-shared-web.wasm",import.meta.url)):null;
const forms=candidate?await readFile(new URL("../player/touch/semantic-fallback.mjs",import.meta.url)):null;
let wasmLoads=0, formLoads=0, catalogLoads=0;
const expectedWasm=candidate?digest(wasm):entry.wasmSha256;
const {chromium}=await import(process.env.PLAYWRIGHT_CORE||"playwright-core");
const browser=await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for(const width of [390,1280]) {
    const context=await browser.newContext({viewport:{width,height:844},hasTouch:width===390,serviceWorkers:"block"});
    const errors=[], denied=[];
    try {
      await context.route("**/*",async route=>{
        const req=route.request();
        if(!allowed(req.method(),req.url())) {
          denied.push({method:req.method(),path:new URL(req.url()).pathname});
          return route.abort();
        }
        // Preserve the player's digest gate in candidate mode by staging
        // a coherent catalog row for the exact local guest bytes only.
        if(candidate && new URL(req.url()).pathname==="/try/player/catalog.json") {
          catalogLoads++;
          return route.fulfill({contentType:"application/json",body:JSON.stringify(catalog.map(row=>row.id===id?{...row,wasmSha256:expectedWasm}:row))});
        }
        if(candidate && req.url()===wasmUrl) {
          wasmLoads++;return route.fulfill({contentType:"application/wasm",body:wasm});
        }
        if(candidate && new URL(req.url()).pathname==="/try/player/touch/semantic-fallback.mjs") {
          formLoads++;return route.fulfill({contentType:"text/javascript",body:forms});
        }
        return route.continue();
      });
      const page=await context.newPage();
      page.setDefaultTimeout(15000);page.on("pageerror",e=>errors.push(e.message));
      const ready=async(reload=false)=>{
        const loaded=page.waitForResponse(r=>r.url()===wasmUrl);
        if(reload) await page.reload({waitUntil:"domcontentloaded"});
        else await page.goto(origin+"/try/player/?app="+id+"&seed=0",{waitUntil:"domcontentloaded"});
        try { await page.waitForSelector('body[data-state="ready"] #surface'); }
        catch(error) {
          console.error("SHARED_FORM_BOOT_DIAGNOSTIC",await page.locator("body").getAttribute("data-state"),(await page.locator("#surface").textContent().catch(()=>"missing")).slice(0,500),errors.slice(0,5),{catalogLoads,wasmLoads,formLoads});
          throw error;
        }
        const r=await loaded;assert.equal(r.status(),200);assert.equal(digest(await r.body()),expectedWasm);
      };
      const records=async()=>JSON.parse(await page.textContent("#records"));
      const click=async loc=>width===390?loc.tap():loc.click();
      const panel=page.locator('.tool-form[data-tool-id="cal-shared"]');
      const form=panel.locator("form");
      const job=async(name,fields=[])=>{
        const tab=panel.getByRole("group",{name:"Actions",exact:true}).getByRole("button",{name,exact:true});
        await click(tab);assert.equal(await tab.getAttribute("aria-pressed"),"true",name);
        for(const [label,value,tag] of fields) {
          const row=form.locator("label").filter({has:page.getByText(label,{exact:true})});
          assert.equal(await row.count(),1,label);
          const control=row.locator(tag);assert.equal(await row.getAttribute("for"),await control.getAttribute("id"),label);
          if(tag==="select") await control.selectOption(value);else await control.fill(value);
        }
        await click(form.locator('button[type="submit"]'));
      };
      await ready();
      assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),"viewport overflow");
      await job("Add event",[["Title","Synthetic Team Event","input"]]);
      await job("Window");
      assert.equal((await records()).visible,1);
      await job("Repeat event");
      assert.equal((await records()).visible,3);
      await job("Access");
      await job("View as",[["Viewer","bob","input"]]);
      const busy=await records();
      assert.equal(busy.viewer,"bob");assert.equal(busy.replica,"alice");assert.equal(busy.visible,3);
      assert.doesNotMatch(JSON.stringify(busy),/Synthetic Team Event|ev1/);
      assert.doesNotMatch(await page.locator("#surface").textContent(),/Synthetic Team Event/);
      assert.match(busy.freebusy,/FREEBUSY:20261215T090000Z\/20261215T093000Z/);
      await ready(true);assert.deepEqual(await records(),busy);
      await job("View as",[["Viewer","alice","input"]]);
      assert.equal((await records()).visible,3);
      await job("Stop repeating");
      assert.equal((await records()).visible,1);
      assert.match(await page.locator("#surface").textContent(),/Synthetic Team Event/);
      assert.deepEqual(errors,[]);
      await exact();
      console.log(JSON.stringify({id,version,width,wasmSha256:expectedWasm,candidate,localReload:true,blockedRequests:denied}));
    } finally {await context.close();}
  }
} finally {await browser.close();}
if(candidate) {
  assert.ok(wasmLoads>=4 && formLoads>=2 && catalogLoads>=2,"staged guest and forms must have loaded in both contexts");
  console.log("CANDIDATE_SHARED_CALENDAR_FORMS_OK",2,expectedWasm,digest(forms));
} else console.log("PUBLIC_SHARED_CALENDAR_FORMS_OK",2);
