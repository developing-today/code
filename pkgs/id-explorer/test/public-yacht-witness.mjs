// Read-only public guest browser witness. No production account or score writes.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const id="yacht", origin="https://id-launchpad.developing-today.workers.dev";
const version=parseArgs(process.argv.slice(2));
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
  for(const width of [390,1280]) {
    const context=await browser.newContext({viewport:{width,height:844},hasTouch:width===390,serviceWorkers:"block"});
    const errors=[],denied=[];
    try {
      await context.route("**/*",async route=>{
        const req=route.request();
        if(!allowed(req.method(),req.url())){
          denied.push({method:req.method(),path:new URL(req.url()).pathname});return route.abort();
        }
        return route.continue();
      });
      const page=await context.newPage();
      page.setDefaultTimeout(15000);
      page.on("pageerror",e=>errors.push(e.message));
      const board=page.locator("canvas.atlas-art.midway-scene");
      const activate=async (loc,options={})=> width===390 ? loc.tap(options) : loc.click(options);
      const ready=async(reload=false)=>{
        const loaded=page.waitForResponse(r=>r.url()===wasmUrl);
        if(reload) await page.reload({waitUntil:"domcontentloaded"});
        else await page.goto(origin+"/try/player/?app="+id+"&seed=7",{waitUntil:"domcontentloaded"});
        await page.waitForSelector('body[data-state="ready"] #surface');
        const response=await loaded;assert.equal(response.status(),200);assert.equal(digest(await response.body()),entry.wasmSha256);
        if(!await board.isVisible() && await page.isVisible("#board-style")) await activate(page.locator("#board-style"));
        await board.waitFor({state:"visible"});
        assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),"viewport overflow");
      };
      const records=async()=>JSON.parse(await page.textContent("#records"));
      const tap=async(x,y)=>{
        const position=await board.evaluate((el,[x,y])=>{
          const r=el.getBoundingClientRect(),scale=Math.min(r.width/480,r.height/288);
          return {x:r.width/2+(x-240)*scale,y:r.height/2+(y-144)*scale};
        },[x,y]);
        await activate(board,{position});
        assert.equal(await page.getAttribute("body","data-state"),"ready");
        return records();
      };
      await ready();
      const initial=await records();
      assert.equal(initial.app_result.app_id,id);
      assert.equal(initial.rolls,0);
      assert.deepEqual(initial.dice,[0,0,0,0,0]);
      assert.equal(initial.total,0);
      assert.ok(Object.values(initial.scores).every(v=>v===null));
      const rolled=await tap(395,65);
      assert.equal(rolled.rolls,1);
      assert.equal(rolled.dice.length,5);
      assert.ok(rolled.dice.every(d=>Number.isInteger(d)&&d>=1&&d<=6));
      assert.equal(rolled.total,0);
      const held1=await tap(42,64);
      assert.deepEqual(held1,rolled,"holding does not roll or score");
      const held2=await tap(166,64);
      assert.deepEqual(held2,rolled,"second hold leaves public record intact");
      await ready(true);
      assert.deepEqual(await records(),rolled,"cold held turn retains dice and scores");
      const rerolled=await tap(395,65);
      assert.equal(rerolled.rolls,2);
      assert.equal(rerolled.dice.length,5);
      assert.ok(rerolled.dice.every(d=>Number.isInteger(d)&&d>=1&&d<=6));
      assert.equal(rerolled.dice[0],rolled.dice[0],"first held die survives cold resume");
      assert.equal(rerolled.dice[2],rolled.dice[2],"third held die survives cold resume");
      assert.ok([1,3,4].some(i=>rerolled.dice[i]!==rolled.dice[i]),"at least one unheld die rerolls");
      const score=rerolled.dice.reduce((sum,d)=>sum+d,0);
      const scored=await tap(87,257);
      assert.equal(scored.scores.chance,score);
      assert.equal(scored.total,score);
      assert.equal(scored.app_result.score,score);
      assert.equal(scored.rolls,0);
      assert.deepEqual(scored.dice,[0,0,0,0,0]);
      assert.equal(Object.values(scored.scores).filter(v=>v!==null).length,1);
      await ready(true);
      assert.deepEqual(await records(),scored,"cold scorecard and next turn");
      const next=await tap(395,65);
      assert.equal(next.rolls,1);
      assert.equal(next.scores.chance,score);
      assert.equal(next.total,score);
      assert.deepEqual(errors,[]);
      await exact();
      console.log(JSON.stringify({id,version,width,wasmSha256:entry.wasmSha256,roll:rolled.dice,reroll:rerolled.dice,score,localReload:true,blockedRequests:denied}));
    } finally {await context.close();}
  }
} finally {await browser.close();}
console.log("PUBLIC_YACHT_BROWSER_OK",2);
