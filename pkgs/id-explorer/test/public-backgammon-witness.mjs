// Read-only public guest browser witness. No production account or score writes.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const id="backgammon", origin="https://id-launchpad.developing-today.workers.dev";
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
        else await page.goto(origin+"/try/player/?app="+id+"&seed=3",{waitUntil:"domcontentloaded"});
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
      const point=async n=>{
        assert.ok(n>=1&&n<=24);
        const i=n>12?n-13:12-n;
        return tap(31+37*i+(i>=6?11:0),n>12?56:228);
      };
      await ready();
      const initial=await records();
      assert.equal(initial.app_result.app_id,id);
      assert.equal(initial.phase,"roll");assert.equal(initial.turn,"X");
      assert.deepEqual(initial.pip,{X:167,O:167});
      assert.deepEqual(initial.score,{X:0,O:0});
      const rolled=await tap(240,144);
      assert.equal(rolled.phase,"move");assert.equal(rolled.turn,"X");
      assert.ok([2,4].includes(rolled.dice.length));
      assert.ok(rolled.dice.every(d=>Number.isInteger(d)&&d>=1&&d<=6));
      assert.ok(rolled.moves.length);
      assert.deepEqual(rolled.pip,initial.pip);
      await ready(true);assert.deepEqual(await records(),rolled,"cold roll and legal moves");
      const command=rolled.moves[0];
      assert.match(command,/^\d{1,2}\/\d{1,2}$/);
      const [from,to]=command.split("/").map(Number);
      const spent=from-to;
      assert.ok(rolled.dice.includes(spent),"legal move spends an offered die");
      const picked=await point(from);
      assert.deepEqual(picked.dice,rolled.dice);
      assert.deepEqual(picked.pip,rolled.pip);
      const moved=await point(to);
      const remaining=[...rolled.dice];remaining.splice(remaining.indexOf(spent),1);
      assert.deepEqual(moved.dice,remaining);
      assert.deepEqual(moved.pip,{X:167-spent,O:167});
      assert.deepEqual(moved.bar,initial.bar);assert.deepEqual(moved.off,initial.off);
      assert.deepEqual(moved.score,initial.score);
      await ready(true);assert.deepEqual(await records(),moved,"cold moved board, dice and pip totals");
      assert.deepEqual(errors,[]);
      await exact();
      console.log(JSON.stringify({id,version,width,wasmSha256:entry.wasmSha256,roll:rolled.dice,command,pip:moved.pip,localReload:true,blockedRequests:denied}));
    } finally {await context.close();}
  }
} finally {await browser.close();}
console.log("PUBLIC_BACKGAMMON_BROWSER_OK",2);
