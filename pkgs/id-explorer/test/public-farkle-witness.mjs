// Read-only public guest browser witness. No production account or score writes.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const id="farkle", origin="https://id-launchpad.developing-today.workers.dev";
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
      const nextSeat=seat=>seat==="X"?"O":"X";
      const choose=faces=>{
        const single=faces.findIndex(d=>d===1||d===5);
        if(single>=0)return {ids:[single],points:faces[single]===1?100:50};
        for(const face of [2,3,4,6]){
          const ids=faces.map((d,i)=>d===face?i:-1).filter(i=>i>=0);
          if(ids.length>=3)return {ids:ids.slice(0,3),points:face*100};
        }
        const groups=[1,2,3,4,5,6].map(face=>faces.filter(d=>d===face).length);
        assert.ok(groups.every(n=>n===1)||groups.filter(n=>n===2).length===3,"remaining scoring set");
        return {ids:[0,1,2,3,4,5],points:1500};
      };
      await ready();
      let before=await records();
      assert.equal(before.app_result.app_id,id);
      assert.equal(before.phase,"roll");assert.equal(before.turn,"X");
      assert.deepEqual(before.scores,{X:0,O:0});
      let rolled=null,farkles=0;
      for(let i=0;i<8;i++){
        const current=await tap(124,244);
        assert.deepEqual(current.scores,before.scores);
        assert.equal(current.turn_points,0);
        if(current.phase==="keep"){assert.equal(current.turn,before.turn);rolled=current;break;}
        assert.equal(current.phase,"roll");assert.equal(current.turn,nextSeat(before.turn));
        assert.deepEqual(current.dice,[]);
        farkles++;before=current;
      }
      assert.ok(rolled,"a bounded sequence must reach a scoring roll");
      assert.equal(rolled.dice.length,6);
      assert.ok(rolled.dice.every(d=>Number.isInteger(d)&&d>=1&&d<=6));
      await ready(true);assert.deepEqual(await records(),rolled,"cold rolled dice");
      const {ids,points}=choose(rolled.dice);
      for(const i of ids){
        const selected=await tap(240+(i-2.5)*74,133);
        assert.deepEqual(selected,rolled,"canvas pick is not a committed keep");
      }
      const kept=await tap(381,244);
      assert.equal(kept.phase,"decide");assert.equal(kept.turn,rolled.turn);
      assert.equal(kept.turn_points,points);
      assert.deepEqual(kept.dice,rolled.dice.filter((_,i)=>!ids.includes(i)));
      assert.deepEqual(kept.scores,rolled.scores);
      await ready(true);assert.deepEqual(await records(),kept,"cold unbanked points and remaining dice");
      const banked=await tap(355,244);
      assert.equal(banked.turn,nextSeat(kept.turn));assert.equal(banked.phase,"roll");
      assert.equal(banked.turn_points,0);assert.deepEqual(banked.dice,[]);
      assert.deepEqual(banked.scores,{...kept.scores,[kept.turn]:points});
      await ready(true);assert.deepEqual(await records(),banked,"cold banked score and other seat");
      assert.deepEqual(errors,[]);
      await exact();
      console.log(JSON.stringify({id,version,width,wasmSha256:entry.wasmSha256,roll:rolled.dice,kept:ids.map(i=>rolled.dice[i]),points,farkles,localReload:true,blockedRequests:denied}));
    } finally {await context.close();}
  }
} finally {await browser.close();}
console.log("PUBLIC_FARKLE_BROWSER_OK",2);
