// Public, read-only browser acceptance; no sign-in, score or account writes.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const origin = "https://id-launchpad.developing-today.workers.dev";
const id = "mancala";
const argv = process.argv.slice(2);
const candidate = argv[0]==="--candidate-player";
const version = parseArgs(candidate?argv.slice(1):argv);
const overlay = candidate?await readFile(new URL("../player/player.mjs",import.meta.url)):null;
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
        if(candidate && new URL(req.url()).pathname==="/try/player/player.mjs") {
          overlayLoads++;
          return route.fulfill({contentType:"text/javascript",body:overlay});
        }
        return route.continue();
      });
      const page=await context.newPage();
      page.setDefaultTimeout(15000);
      page.on("pageerror",e=>errors.push(e.message));
      const ready=async (seed, reload=false)=>{
        const loaded=page.waitForResponse(r=>r.url()===wasmUrl);
        if (reload) await page.reload({waitUntil:"domcontentloaded"});
        else await page.goto(origin+"/try/player/?app="+id+"&seed="+seed,{waitUntil:"domcontentloaded"});
        await page.waitForSelector('body[data-state="ready"] #surface');
        const response=await loaded;
        assert.equal(response.status(),200);
        assert.equal(digest(await response.body()),entry.wasmSha256);
      };
      const records=async()=>JSON.parse(await page.textContent("#records"));
      const activate=async control=>width===390?control.tap():control.click();
      const rowByVariant=[[4,4,4,4,4,4],[3,4,5,3,4,5],[5,4,3,5,4,3]];
      const initial=async variant=>{
        const r=await records(), row=rowByVariant[variant];
        assert.equal(r.variant,variant);
        assert.deepEqual(r.pits,[...row,0,...row,0]);
        assert.equal(r.plays,0);
      };
      const save=page.locator("#save-local"), load=page.locator("#load-local");
      const options=page.locator("#cabinet-tools");
      const saves=page.locator('#session-tabs button[data-session-tab="saves"]');
      const openSaves=async()=>{
        if(await page.locator("body").getAttribute("data-cabinet")==="play") await activate(options);
        if(await saves.isVisible() && await saves.getAttribute("aria-checked")!=="true") await activate(saves);
        await save.waitFor({state:"visible"});
      };
      const returnToPlay=async()=>{
        if(await page.locator("body").getAttribute("data-cabinet")==="tools") await activate(options);
      };
      await ready(0);
      await initial(0);
      await openSaves();
      assert.ok(await load.isDisabled());
      await returnToPlay();
      await activate(page.locator('#surface .tabletop.cups button[data-square="2"]'));
      const played=await records();
      assert.equal(played.plays,1);
      await openSaves();
      await activate(save);
      await page.locator("#progress-note").filter({hasText:"Progress saved"}).waitFor();
      await ready(1);
      await initial(1);
      await openSaves();
      assert.ok(await load.isDisabled(),"seed 0 manual save must not appear on seed 1");
      await ready(2);
      await initial(2);
      await openSaves();
      assert.ok(await load.isDisabled(),"seed 0 manual save must not appear on seed 2");
      await ready(0);
      assert.deepEqual(await records(),played,"seed 0 cold activity");
      await openSaves();
      assert.ok(await load.isEnabled(),"seed 0 manual slot retained");
      await ready(0,true);
      assert.deepEqual(await records(),played,"seed 0 reload");
      const keys=await page.evaluate(()=>Object.keys(localStorage).filter(k=>k.includes("id-progress/v1/mancala/")));
      assert.equal(keys.length,1);
      assert.ok(keys[0].endsWith("/deal-0"),"explicit board checkpoint stored in isolated slot");
      assert.deepEqual(errors,[]);
      await exact();
      console.log(JSON.stringify({id,version,width,wasmSha256:entry.wasmSha256,seeds:[0,1,2],isolated:true,localReload:true,blockedRequests:denied}));
    } finally {await context.close();}
  }
} finally {await browser.close();}
if(candidate) {
  assert.ok(overlayLoads>=2,"candidate player loaded in both contexts");
  console.log("CANDIDATE_NATIVE_BOARD_SEED_OK",2,digest(overlay));
} else console.log("PUBLIC_NATIVE_BOARD_SEED_OK",2);
