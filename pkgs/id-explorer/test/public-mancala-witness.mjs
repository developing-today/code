// Public, read-only browser acceptance; no sign-in, score or account writes.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const origin = "https://id-launchpad.developing-today.workers.dev";
const id = "mancala";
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
const oracles=[
        {row:[4,4,4,4,4,4],moves:"441364534551623316314114351662264431",x:26,o:22},
        {row:[3,4,5,3,4,5],moves:"112314151611211231415161121314213516",x:20,o:28},
        {row:[5,4,3,5,4,3],moves:"1123141516",x:12,o:36},
      ];
// Verify every deterministic variant directly against the same published
// module, in addition to the live browser's selected variant.
const guestBytes=Buffer.from(await (await get("/try/player/apps/"+id+"-web.wasm")).arrayBuffer());
assert.equal(digest(guestBytes),entry.wasmSha256);
const module=await WebAssembly.compile(guestBytes);
for(const [variant,oracle] of oracles.entries()) {
  const guest=await WebWasmApp.fromModule(module,BigInt(variant));
  assert.equal(guest.records().variant,variant);
  assert.deepEqual(guest.records().pits,[...oracle.row,0,...oracle.row,0]);
  guest.update(1,"duo");
  for(const command of oracle.moves) {
    const before=guest.records();
    guest.update(1,command);
    assert.equal(guest.records().plays,before.plays+1);
  }
  const result=guest.records();
  const winner=oracle.x>oracle.o?"X":"O";
  assert.equal(result.winner,winner);
  assert.deepEqual(result.pits,[0,0,0,0,0,0,oracle.x,0,0,0,0,0,0,oracle.o]);
  guest.update(1,"next");
  assert.equal(guest.records().wins_x,Number(winner==="X"));
  assert.equal(guest.records().wins_o,Number(winner==="O"));
  assert.equal(guest.records().round,2);
  assert.deepEqual(guest.records().pits,[...oracle.row,0,...oracle.row,0]);
}
console.log("MANCALA_ALL_VARIANTS_GUEST_OK",3);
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
        const before=await records();
        const index=Number(command)-1+(before.turn==="O"?7:0);
        assert.ok(before.pits[index]>0,"oracle pit must be nonempty");
        await activate(page.locator('#surface .tabletop.cups button[data-square="'+index+'"]'));
        assert.equal((await records()).plays,before.plays+1,"one move per pit");
      };
      const action=async name=>{
        const button=page.locator(".board-actions").getByRole("button",{name:new RegExp("^"+name+"$","i")});
        if(width===390) await button.tap(); else await button.click();
      };
      await ready();
      assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),"viewport overflow");
      const initial=await records();
      // Board players historically ignore URL seed; pin the oracle to the
      // actual declared variant rather than retrying until a lucky layout.
      // Variant zero is the Roc core's 36-move oracle; variants 1/2 are
      // separately derived deterministic first-nonempty-pit sequences.
      const oracle=oracles[initial.variant];
      assert.ok(oracle,"known variant");
      assert.deepEqual(initial.pits,[...oracle.row,0,...oracle.row,0]);
      assert.equal(initial.mode,"cpu");assert.equal(initial.round,1);
      const opponent=page.locator(".board-actions").getByLabel("Opponent",{exact:true});
      assert.equal(await opponent.inputValue(),"native","mode must reflect native CPU");
      await opponent.selectOption("shared");
      assert.equal((await records()).mode,"duo");
      const moves=oracle.moves, mid=Math.floor(moves.length/2);
      for(const command of moves.slice(0,mid)) await move(command);
      const midway=await records();
      assert.equal(midway.plays,mid);assert.equal(midway.mode,"duo");
      assert.ok(await opponent.locator('option[value="native"]').isDisabled());
      await ready(true);
      assert.deepEqual(await records(),midway,"cold mid-round reload");
      for(const command of moves.slice(mid)) await move(command);
      const won=await records();
      assert.deepEqual(won.pits,[0,0,0,0,0,0,oracle.x,0,0,0,0,0,0,oracle.o]);
      const winner=oracle.x>oracle.o?"X":"O";
      assert.equal(won.winner,winner);assert.equal(won.turn,"-");assert.equal(won.plays,moves.length);
      assert.equal(won.wins_x,Number(winner==="X"));assert.equal(won.wins_o,Number(winner==="O"));
      await ready(true);
      assert.deepEqual(await records(),won,"cold terminal reload");
      await action("Next round");
      const next=await records();
      assert.deepEqual(next.pits,initial.pits);assert.equal(next.plays,0);assert.equal(next.mode,"duo");
      assert.equal(next.wins_x,Number(winner==="X"));assert.equal(next.wins_o,Number(winner==="O"));assert.equal(next.round,2);
      await ready(true);
      assert.deepEqual(await records(),next,"fresh round and tally persisted");
      await opponent.selectOption("native");
      assert.equal((await records()).mode,"cpu");
      await activate(page.locator('#surface .tabletop.cups button[data-square="2"]'));
      assert.ok((await records()).plays>0);
      assert.ok(await opponent.isDisabled(),"native CPU choice locks after first move");
      assert.deepEqual(errors,[]);
      await exact();
      console.log(JSON.stringify({id,version,width,wasmSha256:entry.wasmSha256,duoWin:true,variant:initial.variant,localReload:true,blockedRequests:denied}));
    } finally {await context.close();}
  }
} finally {await browser.close();}
if(candidate) {
  assert.ok(overlayLoads>=2,"candidate board loaded in both contexts");
  console.log("CANDIDATE_MANCALA_BROWSER_OK",2,digest(overlay));
} else console.log("PUBLIC_MANCALA_BROWSER_OK",2);
