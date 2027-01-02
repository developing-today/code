// Actual public no-overlay anonymous form witness, production writes denied.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const origin="https://id-launchpad.developing-today.workers.dev";
const version=parseArgs(process.argv.slice(2));
const cases=[
  {id:"seed-germination-planner",cases:[
    [{"Last frost":"2026-04-15","Start indoors, weeks before":"8","Days to sprout":"7","Days to harvest":"65","Seeds":"50","Seeds that sprout, %":"85","Seed age, years":"2"},
      ["Last frost: 2026-04-15","Indoor sow date: 2026-02-18 (8 weeks before last frost)","Expected germination: 2026-02-25 (7 days after sowing)","Approximate maturity: 2026-06-19 (65 days after last frost)","Expected seedlings: 43 of 50","Packet age: 2 years; current viability: 85%"]],
    [{"Last frost":"2028-03-01","Start indoors, weeks before":"1","Days to sprout":"0","Days to harvest":"0","Seeds":"1","Seeds that sprout, %":"0","Seed age, years":"0"},
      ["Last frost: 2028-03-01","Indoor sow date: 2028-02-23 (1 weeks before last frost)","Expected germination: 2028-02-23 (0 days after sowing)","Approximate maturity: 2028-03-01 (0 days after last frost)","Expected seedlings: 0 of 1","Packet age: 0 years; current viability: 0%"]]
  ]}
];
const get = async path => {
  const r = await fetch(origin + path, {method:"GET",credentials:"omit",cache:"no-store",redirect:"error",signal:AbortSignal.timeout(20000)});
  assert.equal(r.status,200,path); return r;
};
const exact = async () => assert.equal((await (await get("/version")).json()).version,version,"publication revision changed");
const digest = bytes => createHash("sha256").update(bytes).digest("hex");
await exact();
const catalog = await (await get("/try/player/catalog.json")).json();
const {chromium} = await import(process.env.PLAYWRIGHT_CORE || "playwright-core");
const browser = await chromium.launch({executablePath:process.env.CHROME_BIN});
try {
  for (const item of cases) {
    const {id}=item;
    const entries = catalog.filter(row=>row.id===id);
    assert.equal(entries.length,1);
    const entry = entries[0];
    assert.equal(entry.sourceCommit,version);
    assert.match(entry.wasmSha256,/^[a-f0-9]{64}$/);
    const wasmUrl = origin + "/try/player/apps/" + id + "-web.wasm";
    const expectedWasm = entry.wasmSha256;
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
      await context.routeWebSocket("**/*",socket=>socket.close());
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
        assert.equal(digest(await response.body()),expectedWasm);
      };
      const records=async()=>JSON.parse(await page.textContent("#records"));
      const activate=async control=>width===390?control.tap():control.click();
      const surface=page.locator("#surface");
      const form=page.locator('.tool-form[data-tool-id="'+id+'"] form');
      const compare=async(values,expected)=>{
        for(const [label,value] of Object.entries(values)) {
          const wrapper=form.locator("label").filter({has:page.getByText(label,{exact:true})});
          assert.equal(await wrapper.count(),1,label);
          const input=wrapper.locator("input");
          assert.equal(await wrapper.getAttribute("for"),await input.getAttribute("id"));
          await input.fill(value);
        }
        await activate(form.locator('button[type="submit"]'));
        try {
          for(const line of expected) await surface.getByText(line,{exact:true}).waitFor();
          assert.equal((await records()).ok,true);
        } catch(error) {
          console.error("PUBLIC_FORM_DIAGNOSTIC",JSON.stringify({id,width,values,expected,actual:await records().catch(()=>null),surface:(await surface.textContent()||"").slice(0,1500)}));
          throw error;
        }
      };
      await ready();
      assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),"viewport overflow");
      for (const [values,expected] of item.cases) await compare(values,expected);
      const after=await records();
      await ready(true);
      assert.deepEqual(await records(),after,"cold result persisted");
      for(const line of item.cases.at(-1)[1]) {
        await surface.getByText(line,{exact:true}).waitFor();
      }
      assert.deepEqual(errors,[]);
      await exact();
      console.log(JSON.stringify({id,version,width,wasmSha256:expectedWasm,allCases:item.cases.length,localReload:true,blockedRequests:denied}));
    } finally {await context.close();}
  }
  }
} finally {await browser.close();}
console.log("PUBLIC_SEED_GERMINATION_FORMS_OK",cases.length*2);
