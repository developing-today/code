// Read-only public guest browser witness. No production account or score writes.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const id="craps", origin="https://id-launchpad.developing-today.workers.dev";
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
      const expected=(before,total)=>{
        const pass=before.bet==="pass";
        let result="";
        if(before.point===0) {
          if(total===7||total===11)result=pass?"win":"lose";
          else if(total===2||total===3)result=pass?"lose":"win";
          else if(total===12)result=pass?"lose":"push";
        } else if(total===before.point)result=pass?"win":"lose";
        else if(total===7)result=pass?"lose":"win";
        return {
          bank:before.bank+(result==="win"?10:result==="lose"?-10:0),
          wins:before.wins+(result==="win"?1:0),
          losses:before.losses+(result==="lose"?1:0),
          bet:result?"":before.bet,
          point:result?0:before.point||total,
          result
        };
      };
      await ready();
      const initial=await records();
      assert.equal(initial.app_result.app_id,id);
      assert.equal(initial.bank,100);assert.equal(initial.bet,"");
      assert.equal(initial.point,0);assert.deepEqual(initial.dice,[0,0]);
      assert.equal(initial.wins,0);assert.equal(initial.losses,0);
      const rounds=[];
      for(const [side,x] of [["pass",87],["dont",239]]) {
        const start=await records();
        const selected=await tap(x,245);
        assert.equal(selected.bet,side);assert.equal(selected.point,0);
        assert.equal(selected.bank,start.bank);assert.equal(selected.wins,start.wins);assert.equal(selected.losses,start.losses);
        await ready(true);assert.deepEqual(await records(),selected,"cold in-game chip selection");
        let prior=selected,finished=false;
        const totals=[];
        for(let i=0;i<32;i++){
          const rolled=await tap(391,245);
          assert.equal(rolled.dice.length,2);
          assert.ok(rolled.dice.every(d=>Number.isInteger(d)&&d>=1&&d<=6));
          const total=rolled.dice[0]+rolled.dice[1];
          const e=expected(prior,total);
          for(const key of ["bet","point","bank","wins","losses"])assert.equal(rolled[key],e[key],side+" "+key);
          assert.equal(rolled.app_result.score,rolled.bank);
          assert.equal(rolled.app_result.outcome,"in_progress");
          totals.push(total);
          if(i===0||e.result){await ready(true);assert.deepEqual(await records(),rolled,"cold point or settlement");}
          if(e.result){rounds.push({side,totals,result:e.result,bank:rolled.bank});finished=true;break;}
          prior=rolled;
        }
        assert.ok(finished,"bounded round must settle");
      }
      assert.deepEqual(errors,[]);
      await exact();
      console.log(JSON.stringify({id,version,width,wasmSha256:entry.wasmSha256,rounds,localReload:true,blockedRequests:denied}));
    } finally {await context.close();}
  }
} finally {await browser.close();}
console.log("PUBLIC_CRAPS_PLAY_CHIP_BROWSER_OK",2);
