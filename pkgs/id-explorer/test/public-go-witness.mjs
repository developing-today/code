// Public, read-only browser acceptance; no sign-in, score or account writes.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const origin = "https://id-launchpad.developing-today.workers.dev";
const id = "go";
const argv = process.argv.slice(2);
const candidate = argv[0]==="--candidate-board";
const version = parseArgs(candidate?argv.slice(1):argv);
const overlay = candidate?await readFile(new URL("../player/boards.mjs",import.meta.url)):null;
let overlayLoads=0;
const get = async path => {
  const r = await fetch(origin + path, {method:"GET",credentials:"omit",cache:"no-store",redirect:"error",signal:AbortSignal.timeout(20000)});
  assert.equal(r.status,200,path); return r;
};
const exact = async () => assert.equal((await (await get("/version")).json()).version,version,"publication revision changed");
const digest = bytes => createHash("sha256").update(bytes).digest("hex");
await exact();
const catalog = await (await get("/try/player/catalog.json")).json();
const entries = catalog.filter(row=>row.id===id);
assert.equal(entries.length,1);
const entry = entries[0];
assert.equal(entry.sourceCommit,version);
assert.match(entry.wasmSha256,/^[a-f0-9]{64}$/);
const wasmUrl = origin + "/try/player/apps/" + id + "-web.wasm";
const {chromium} = await import(process.env.PLAYWRIGHT_CORE || "playwright-core");
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for (const width of [390,1280]) {
    const context = await browser.newContext({viewport:{width,height:844},hasTouch:width===390,serviceWorkers:"block"});
    const errors=[], denied=[];
    try {
      await context.route("**/*",async route=>{
        const req=route.request();
        if (!allowed(req.method(),req.url())) {
          denied.push({method:req.method(),path:new URL(req.url()).pathname});
          return route.abort();
        }
        if(candidate && new URL(req.url()).pathname==="/try/player/boards.mjs") {
          overlayLoads++;
          return route.fulfill({contentType:"text/javascript",body:overlay});
        }
        return route.continue();
      });
      const page=await context.newPage();
      page.setDefaultTimeout(15000);
      page.on("pageerror",e=>errors.push(e.message));
      const ready=async (reload=false)=>{
        const loaded=page.waitForResponse(r=>r.url()===wasmUrl);
        if (reload) await page.reload({waitUntil:"domcontentloaded"});
        else await page.goto(origin+"/try/player/?app="+id+"&seed=0",{waitUntil:"domcontentloaded"});
        await page.waitForSelector('body[data-state="ready"] #surface');
        const response=await loaded;
        assert.equal(response.status(),200);
        assert.equal(digest(await response.body()),entry.wasmSha256);
      };
      const records=async()=>JSON.parse(await page.textContent("#records"));
      const activate=async control=>{
        assert.ok(await control.isEnabled());
        if(width===390) await control.tap(); else await control.click();
      };
      const move=async command=>{
        const i=Number(command[0])*9+Number(command[1]);
        await activate(page.locator('#surface .tabletop.go button[data-square="'+i+'"]'));
      };
      const pass=async()=>activate(page.locator('#keys button[data-key="pass"]'));
      const action=async name=>{
        const button=page.locator(".board-actions").getByRole("button",{name:new RegExp("^"+name+"$","i")});
        if(width===390) await button.tap(); else await button.click();
      };
      await ready();
      assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),"viewport overflow");
      const initial=await records();
      const board="-".repeat(40)+"XO"+"-".repeat(39);
      assert.equal(initial.board,"-".repeat(81));
      assert.equal(initial.cpu,false); assert.equal(initial.wins_x,0); assert.equal(initial.wins_o,0);
      await move("44");
      await move("45");
      const midway=await records();
      assert.equal(midway.board,board); assert.equal(midway.plays,2);
      assert.equal(midway.turn,"X"); assert.equal(midway.passes,0);
      await ready(true);
      assert.deepEqual(await records(),midway,"cold mid-round reload");
      await pass();
      assert.equal((await records()).passes,1);
      await pass();
      const won=await records();
      assert.equal(won.board,board); assert.equal(won.plays,4);
      assert.equal(won.winner,"O"); assert.equal(won.turn,"-");
      assert.equal(won.wins_x,0); assert.equal(won.wins_o,1);
      await ready(true);
      assert.deepEqual(await records(),won,"cold terminal reload");
      await action("Next round");
      const next=await records();
      assert.equal(next.board,initial.board); assert.equal(next.plays,0);
      assert.equal(next.passes,0); assert.equal(next.turn,"X"); assert.equal(next.cpu,false);
      assert.equal(next.wins_x,0); assert.equal(next.wins_o,1);
      await ready(true);
      assert.deepEqual(await records(),next,"fresh round and tally persisted");
      assert.deepEqual(errors,[]);
      await exact();
      console.log(JSON.stringify({id,version,width,wasmSha256:entry.wasmSha256,komiWin:true,localReload:true,blockedRequests:denied}));
    } finally {await context.close();}
  }
} finally {await browser.close();}
if(candidate) {
  assert.ok(overlayLoads>=2,"candidate board loaded in both contexts");
  console.log("CANDIDATE_GO_BROWSER_OK",2,digest(overlay));
} else console.log("PUBLIC_GO_BROWSER_OK",2);
