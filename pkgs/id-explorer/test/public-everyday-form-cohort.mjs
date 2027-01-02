// Public, read-only browser acceptance; no sign-in, score or account writes.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { parseArgs, allowed } from "./public-player-interactions.mjs";
const origin = "https://id-launchpad.developing-today.workers.dev";
const everydayCases = [
  {id:"screen-dpi-aspect",cases:[
    [{"Width, pixels":"1280","Height, pixels":"720","Diagonal, in":"15.60","Scaling, %":"50"},
      ["Density: 94.1 PPI","Aspect ratio: 16:9","Physical size: 13.60 by 7.65 in","At 50%: 640 by 360 px (47.1 PPI on this panel)"]],
    [{"Width, pixels":"3","Height, pixels":"4","Diagonal, in":"5","Scaling, %":"100"},
      ["Density: 1.0 PPI","Aspect ratio: 3:4","Physical size: 3.00 by 4.00 in","At 100%: 3 by 4 px (1.0 PPI on this panel)"]]
  ]},
  {id:"drive-time",cases:[
    [{"Leave at":"22:15","Miles":"180","Average mph":"60","Stops, minutes":"30"},
      ["Arrival: 01:45 next day","Driving: 3 h 0 min","Stops: 30 min","Total: 3 h 30 min"]],
    [{"Leave at":"23:59","Miles":"0.01","Average mph":"60","Stops, minutes":"0"},
      ["Arrival: 00:00 next day","Driving: 0 h 1 min","Stops: 0 min","Total: 0 h 1 min"]]
  ]},
  {id:"power-cost",cases:[
    [{"Watts":"1500","Hours a day":"4","Days":"30","Price, cents per kWh":"16.5"},
      ["Cost: $29.70","Energy: 180.000 kWh","Daily use: 6.000 kWh"]],
    [{"Watts":"500","Hours a day":"1","Days":"1","Price, cents per kWh":"1"},
      ["Cost: $0.01","Energy: 0.500 kWh","Daily use: 0.500 kWh"]]
  ]}
];

const homeCases = [
  {id:"floor-pack",cases:[
    [{"Length, ft":"15","Width, ft":"12","Sq ft in a box":"20","Price of a box":"36.50","Spare, %":"10"},
      ["Buy 10 boxes","Total: $365.00","Floor area: 180.00 sq ft","Extra area: 20.00 sq ft"]],
    [{"Length, ft":"0.01","Width, ft":"0.01","Sq ft in a box":"0.01","Price of a box":"2","Spare, %":"0"},
      ["Buy 1 box","Total: $2.00","Floor area: 0.0001 sq ft","Extra area: 0.0099 sq ft"]]
  ]},
  {id:"paint-plan",cases:[
    [{"Wall area, sq ft":"420","Coats":"2","A can covers, sq ft":"350","Spare, %":"10"},
      ["Buy 3 cans","Area with extra: 924.00","Coverage left: 126.00"]],
    [{"Wall area, sq ft":"0.01","Coats":"1","A can covers, sq ft":"0.01","Spare, %":"1"},
      ["Buy 2 cans","Area with extra: 0.0101","Coverage left: 0.0099"]]
  ]},
  {id:"print-fit",cases:[
    [{"Picture width, pixels":"3600","Picture height, pixels":"2400","Paper width, in":"10","Paper height, in":"8"},
      ["Fit the full photo at 10.00 by 6.67 in","Fit resolution is 360 ppi","Fill the paper at 10.00 by 8.00 in","Fill resolution is 300 ppi","Filling trims 16.67% of the image width"]],
    [{"Picture width, pixels":"2400","Picture height, pixels":"3600","Paper width, in":"8","Paper height, in":"10"},
      ["Fit the full photo at 6.67 by 10.00 in","Fit resolution is 360 ppi","Fill the paper at 8.00 by 10.00 in","Fill resolution is 300 ppi","Filling trims 16.67% of the image height"]]
  ]}
];
const planningCases = [
  {id:"focus-blocks",cases:[
    [{"Start":"23:50","Work, minutes":"10","Break, minutes":"5","Blocks":"2"},
      ["Finish at 00:15 (+1 day)","Focus for 20 min and rest for 5 min","Block 1 from 23:50 to 00:00 (+1 day)","Block 2 from 00:05 (+1 day) to 00:15 (+1 day)"]],
    [{"Start":"00:00","Work, minutes":"1","Break, minutes":"120","Blocks":"1"},
      ["Finish at 00:01","Focus for 1 min and rest for 0 min","Block 1 from 00:00 to 00:01"]]
  ]},
  {id:"reading-pace",cases:[
    [{"Pages in the book":"320","Pages read":"72","Days left":"14","Pages an hour":"30"},
      ["248 pages left","Today, read pages 73 to 90","Estimated time remaining is 8 h 16 min","Days 1 to 10 at 18 pages per day (36 min). Finish page 252.","Days 11 to 14 at 17 pages per day (34 min). Finish page 320."]],
    [{"Pages in the book":"50","Pages read":"49","Days left":"4","Pages an hour":"20"},
      ["1 page left","Today, read page 50","Estimated time remaining is 3 min","Day 1 at 1 page per day (3 min). Finish page 50.","Finish early on day 1"]]
  ]},
  {id:"sale-price",cases:[
    [{"Price":"60","Discount, %":"10","Sales tax, %":"5"},
      ["Total: $56.70","You save $6.00","Sale price: $54.00","Sales tax: $2.70"]],
    [{"Price":"0.03","Discount, %":"50","Sales tax, %":"50"},
      ["Total: $0.02","You save $0.02","Sale price: $0.01","Sales tax: $0.01"]]
  ]}
];
const args = process.argv.slice(2);
const candidate = args[0] === "--candidate-home-tools";
const home = candidate || args[0] === "--home-tools";
const candidatePlanning = args[0] === "--candidate-planning-tools";
const planning = candidatePlanning || args[0] === "--planning-tools";
const cases = home ? homeCases : planning ? planningCases : everydayCases;
const version = parseArgs(home || planning ? args.slice(1) : args);
const get = async path => {
  const r = await fetch(origin + path, {method:"GET",credentials:"omit",cache:"no-store",redirect:"error",signal:AbortSignal.timeout(20000)});
  assert.equal(r.status,200,path); return r;
};
const exact = async () => assert.equal((await (await get("/version")).json()).version,version,"publication revision changed");
const digest = bytes => createHash("sha256").update(bytes).digest("hex");
await exact();
const catalog = await (await get("/try/player/catalog.json")).json();
const overlays = new Map();
if (candidate) for (const path of ["player.mjs","activity.mjs"]) {
  overlays.set("/try/player/"+path,await readFile(new URL("../player/"+path,import.meta.url)));
}
const overlayLoads = new Set();
const focusWasm = candidatePlanning ? await readFile(new URL("../../id/apps/focus-blocks/web/focus-blocks-web.wasm",import.meta.url)) : null;
let focusLoads=0,focusCatalogLoads=0;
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
    const expectedWasm = candidatePlanning && id==="focus-blocks" ? digest(focusWasm) : entry.wasmSha256;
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
        const path=new URL(req.url()).pathname;
        if(candidatePlanning && id==="focus-blocks" && path==="/try/player/catalog.json") {
          focusCatalogLoads++;
          return route.fulfill({contentType:"application/json",body:JSON.stringify(catalog.map(row=>row.id===id?{...row,wasmSha256:expectedWasm}:row))});
        }
        if(candidatePlanning && id==="focus-blocks" && req.url()===wasmUrl) {
          focusLoads++;
          return route.fulfill({contentType:"application/wasm",body:focusWasm});
        }
        if (candidate && overlays.has(path)) {
          overlayLoads.add(path);
          return route.fulfill({contentType:"text/javascript",body:overlays.get(path)});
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
if (candidate) assert.equal(overlayLoads.size,overlays.size,"both candidate modules loaded");
if(candidatePlanning) assert.ok(focusLoads>=2 && focusCatalogLoads>=2,"candidate guest and coherent catalog loaded");
console.log(candidatePlanning?"CANDIDATE_PLANNING_FORM_COHORT_OK":candidate?"CANDIDATE_HOME_FORM_COHORT_OK":home?"PUBLIC_HOME_FORM_COHORT_OK":planning?"PUBLIC_PLANNING_FORM_COHORT_OK":"PUBLIC_EVERYDAY_FORM_COHORT_OK",cases.length*2);
