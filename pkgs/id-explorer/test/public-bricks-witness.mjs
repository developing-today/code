// Read-only public guest browser witness. No production account or score writes.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createHash } from "node:crypto";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const id="bricks", origin="https://id-launchpad.developing-today.workers.dev";
const args=process.argv.slice(2);
const candidate=args[0]==="--candidate";
if(candidate) args.shift();
const version=parseArgs(args);
const overlay=candidate?await readFile(new URL("../player/club/retro.mjs",import.meta.url)):null;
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
      let overlayLoads=0;
      await context.route("**/*",async route=>{
        const req=route.request();
        if(!allowed(req.method(),req.url())){
          denied.push({method:req.method(),path:new URL(req.url()).pathname});return route.abort();
        }
        if (overlay && new URL(req.url()).pathname==="/try/player/club/retro.mjs") {
          overlayLoads++;
          return route.fulfill({status:200,contentType:"text/javascript",body:overlay});
        }
        return route.continue();
      });
      await context.routeWebSocket("**/*",socket=>socket.close());
      const page=await context.newPage();
      page.setDefaultTimeout(15000);
      page.on("pageerror",e=>errors.push(e.message));
      const board=page.locator("canvas.atlas-art");
      const activate=async (loc,options={})=> width===390 ? loc.tap(options) : loc.click(options);
      const ready=async(reload=false)=>{
        const loaded=page.waitForResponse(r=>r.url()===wasmUrl);
        if(reload) await page.reload({waitUntil:"domcontentloaded"});
        else await page.goto(origin+"/try/player/?app="+id+"&seed=0",{waitUntil:"domcontentloaded"});
        await page.waitForSelector('body[data-state="ready"] #surface');
        const response=await loaded;assert.equal(response.status(),200);assert.equal(digest(await response.body()),entry.wasmSha256);
        if(!await board.isVisible() && await page.isVisible("#board-style")) await activate(page.locator("#board-style"));
        await board.waitFor({state:"visible"});
        assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),"viewport overflow");
      };
      const records=async()=>JSON.parse(await page.textContent("#records"));
      const grid=async()=>{
        const rows=(await page.textContent("#surface .plain-pre")).split("\n").filter(row=>/^[ \[\]=o-]{40}$/.test(row));
        assert.equal(rows.length,20,"actual court has exactly twenty rows");
        return rows;
      };
      const tapCourt=async(i,j)=>{
        const position=await board.evaluate((el,[i,j])=>{
          const r=el.getBoundingClientRect(),u=Math.min(r.width/480,r.height/288);
          return {x:r.width/2+u*(10+(i+.5)*11.5-240),y:r.height/2+u*(36+(j+.5)*12-144)};
        },[i,j]);
        await activate(board,{position});
      };
      const pause=page.locator("#pause"),step=page.locator("#step");
      const stepOnce=async()=>{
        // Standalone games keep single-step in the visible Options panel.
        const tools=page.locator("#cabinet-tools");
        const opened=!await step.isVisible();
        if(opened) {
          assert.equal(await tools.getAttribute("aria-expanded"),"false");
          await activate(tools);
          assert.equal(await tools.getAttribute("aria-expanded"),"true");
        }
        await activate(step);
        if(opened) await activate(tools);
      };
      await ready();
      const initial=await records();
      assert.equal(initial.app_result.app_id,id);
      assert.equal(initial.ticks,0,"manual clock begins idle");
      assert.match(await pause.textContent(),/Start|Resume/);
      assert.equal(initial.bricks_left,40);
      assert.equal(initial.lives,3);
      assert.equal(initial.score,0);
      const verifyCourt=async(left)=>{
        const rows=await grid();
        assert.equal(rows[19].indexOf("-"),left,"pointer clamp/placement");
        assert.equal(rows[19].match(/-/g)?.length,6);
        const figures=await board.evaluate(el=>el.midwayFigures);
        const ball=rows.flatMap((row,y)=>[...row].flatMap((c,x)=>c==="o"?[[x,y]]:[]));
        assert.equal(ball.length,1);
        assert.deepEqual(figures.filter(f=>f.kind==="actor").map(f=>[f.value,f.x,f.y]),
          [["bat",10+(left+3)*11.5,270],["ball",10+(ball[0][0]+.5)*11.5,36+(ball[0][1]+.5)*12]]);
        const bricks=figures.filter(f=>f.kind==="brick");
        assert.equal(bricks.length,40);
        assert.equal(bricks.filter(f=>f.value).length,40);
        for(let y=2;y<=5;y++) for(let x=0;x<10;x++) {
          const f=bricks[(y-2)*10+x];
          assert.deepEqual([f.value,f.x,f.y],[rows[y].slice(x*4,x*4+4).includes("="),33+46*x,41+12*y]);
        }
        assert.equal((await records()).ticks,0,"pointer input does not advance clock");
        return rows;
      };
      await tapCourt(0,14);
      await verifyCourt(0);
      await tapCourt(39,14);
      await verifyCourt(34);
      await tapCourt(4,14);
      const placed=await verifyCourt(1);
      await stepOnce();
      const stepped=await records();
      assert.equal(stepped.ticks,1,"manual step advances exactly once");
      assert.notDeepEqual(await grid(),placed,"guest court changes on step");
      await activate(pause);
      await page.waitForFunction(t=>JSON.parse(document.querySelector("#records").textContent).ticks>=t+3,stepped.ticks);
      await activate(pause);
      assert.match(await pause.textContent(),/Resume/);
      const frozen=await records(),frozenGrid=await grid();
      assert.ok(frozen.ticks>=stepped.ticks+3);
      await page.waitForTimeout(350);
      assert.deepEqual(await records(),frozen,"host pause freezes guest records");
      assert.deepEqual(await grid(),frozenGrid,"host pause freezes court");
      await ready(true);
      assert.deepEqual(await records(),frozen,"cold restore retains clock and score");
      assert.deepEqual(await grid(),frozenGrid,"cold restore retains court");
      assert.match(await pause.textContent(),/Start|Resume/);
      await stepOnce();
      assert.equal((await records()).ticks,frozen.ticks+1,"step resumes from exact saved tick");
      assert.deepEqual(errors,[]);
      assert.ok(candidate ? overlayLoads>=2 : overlayLoads===0,"candidate overlay scope");
      await exact();
      console.log(JSON.stringify({id,version,width,wasmSha256:entry.wasmSha256,ticks:frozen.ticks,localReload:true,blockedRequests:denied}));
    } finally {await context.close();}
  }
} finally {await browser.close();}
console.log(candidate?"CANDIDATE_BRICKS_BROWSER_OK":"PUBLIC_BRICKS_BROWSER_OK",2);
