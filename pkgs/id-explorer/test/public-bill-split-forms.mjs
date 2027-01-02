// Public, read-only browser acceptance; no sign-in, score or account writes.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const origin = "https://id-launchpad.developing-today.workers.dev";
const id = "bill-split";
const version = parseArgs(process.argv.slice(2));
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
      const activate=async control=>width===390?control.tap():control.click();
      const surface=page.locator("#surface");
      const form=page.locator('.tool-form[data-tool-id="bill-split"] form');
      const compare=async(values,expected)=>{
        for(const [label,value] of Object.entries(values)) {
          const wrapper=form.locator("label").filter({has:page.getByText(label,{exact:true})});
          assert.equal(await wrapper.count(),1,label);
          const input=wrapper.locator("input");
          assert.equal(await wrapper.getAttribute("for"),await input.getAttribute("id"));
          await input.fill(value);
        }
        await activate(form.locator('button[type="submit"]'));
        for(const line of expected) await surface.getByText(line,{exact:true}).waitFor();
        assert.equal((await records()).ok,true);
      };
      await ready();
      assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),"viewport overflow");
      await compare({"Bill":"42.50","People":"3","Tip, %":"18"},
        ["Total: $50.15","Tip: $7.65","2 people pay $16.72","1 person pays $16.71"]);
      await compare({"Bill":"0.05","People":"2","Tip, %":"10"},
        ["Total: $0.06","Tip: $0.01","2 people pay $0.03"]);
      const after=await records();
      await ready(true);
      assert.deepEqual(await records(),after,"cold result persisted");
      for(const line of ["Total: $0.06","Tip: $0.01","2 people pay $0.03"]) {
        await surface.getByText(line,{exact:true}).waitFor();
      }
      assert.deepEqual(errors,[]);
      await exact();
      console.log(JSON.stringify({id,version,width,wasmSha256:entry.wasmSha256,remaindersAndHalfUp:true,localReload:true,blockedRequests:denied}));
    } finally {await context.close();}
  }
} finally {await browser.close();}
console.log("PUBLIC_BILL_SPLIT_FORMS_OK",2);
