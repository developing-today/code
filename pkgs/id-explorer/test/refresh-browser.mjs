// Run from pkgs/id-explorer with Playwright browsers installed. Load the
// actual embed and panel modules, holding only the graph endpoint at a barrier.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { build } from "esbuild";
import { chromium, firefox, webkit } from "playwright-core";

const engine = process.env.ID_TEST_BROWSER || "chromium";
const pack = (await build({entryPoints:["graph/pack.mjs"],format:"esm",bundle:true,write:false})).outputFiles[0].text;
const browser = await ({chromium,firefox,webkit})[engine].launch({
  executablePath:engine==="chromium" ? process.env.CHROME_BIN : undefined,
});
try {
  const page=await browser.newPage({viewport:{width:390,height:844}});
  const errors=[];
  page.on("pageerror",e=>{ errors.push(e.message); console.error(e); });
  await page.route("https://id.test/**",async route=>{
    const path=new URL(route.request().url()).pathname;
    if (path==="/try/player/") return route.fulfill({contentType:"text/html",
      body:"<!doctype html><body data-launchpad><main></main></body>"});
    if (path==="/try/graph/pack.mjs") return route.fulfill({contentType:"text/javascript",body:pack});
    if (!/^\/try\/community\/[a-z-]+\.(css|mjs)$/.test(path)) return route.fulfill({status:404});
    await route.fulfill({body:await readFile("."+path.slice(4)),
      contentType:path.endsWith(".css") ? "text/css" : "text/javascript"});
  });
  await page.clock.install({time:new Date("2026-01-01T00:00:00Z")});
  await page.goto("https://id.test/try/player/");
  await page.clock.pauseAt(new Date("2026-01-01T00:01:00Z"));
  await page.evaluate(async()=>{
    await import("/try/community/embed.mjs");
    const pending=new Map();
    const counts={started:0, aborted:0, peak:0, writes:0};
    window.stats=()=>({...counts,active:pending.size});
    window.release=()=>{ for (const resolve of [...pending.values()]) resolve(); };
    window.connect=value=>{
      Object.defineProperty(navigator,"onLine",{configurable:true,value});
      dispatchEvent(new Event(value ? "online" : "offline"));
    };
    window.fetch=(input,options={})=>{
      const url=new URL(input,location.href);
      if (options.method==="POST") counts.writes++;
      if (url.pathname!=="/try/graph/api") throw new Error("Unexpected request "+url);
      const target=url.searchParams.get("target");
      if (pending.has(target)) throw new Error("Concurrent request to "+target);
      counts.started++;
      return new Promise((resolve,reject)=>{
        const {signal}=options;
        signal.throwIfAborted();
        const abort=()=>{
          counts.aborted++;
          pending.delete(target);
          reject(signal.reason);
        };
        signal.addEventListener("abort",abort,{once:true});
        pending.set(target,()=>{
          signal.removeEventListener("abort",abort);
          pending.delete(target);
          resolve(Response.json({items:[],viewer:"u-"+"a".repeat(64)}));
        });
        counts.peak=Math.max(counts.peak,pending.size);
      });
    };
    for (let n=0;n<12;n++) {
      const node=document.createElement("id-discussion");
      node.setAttribute("target","id:app/room-"+n);
      document.querySelector("main").append(node);
    }
  });
  const stats=()=>page.evaluate(()=>window.stats());
  const step=async ms=>{ await page.clock.runFor(ms); return stats(); };
  assert.deepEqual(await step(100),{started:4,aborted:0,peak:4,writes:0,active:4});
  for (let n=1;n<=3;n++) {
    await page.evaluate(()=>window.release());
    const {active,started}=await step(100);
    assert.equal(active,n<3 ? 4 : 0);
    assert.equal(started,Math.min(12,4*n+4));
  }
  const rooms=page.locator("id-discussion");
  assert.equal(await rooms.getByText(/No posts yet/).count(),12);
  assert.equal((await step(36500)).active,4);
  await page.evaluate(()=>window.connect(false));
  const offline=await step(65000);
  assert.equal(offline.active,0);
  assert.equal(offline.aborted,4);
  assert.equal(offline.started,16);
  await page.evaluate(()=>window.connect(true));
  assert.equal((await step(5100)).active,4);
  await page.evaluate(()=>document.querySelector("main").replaceChildren());
  const done=await step(70000);
  assert.deepEqual(done,{started:20,aborted:8,peak:4,writes:0,active:0});
  // Start composing while the request is in flight. A matching read should
  // never clear the draft or disable the user's own Refresh action.
  await page.evaluate(()=>{
    const node=document.createElement("id-discussion");
    node.setAttribute("target","id:app/notes");
    node.hidden=true;
    document.querySelector("main").append(node);
  });
  assert.equal((await step(100)).active,0);
  await rooms.first().evaluate(el=>{ el.hidden=false; });
  assert.equal((await step(100)).active,1);
  await page.evaluate(()=>window.release());
  assert.equal((await step(36500)).active,1);
  const input=rooms.locator("textarea").first();
  await input.evaluate(el=>{ el.value="Save my draft"; el.dispatchEvent(new Event("input")); });
  await rooms.getByRole("button",{name:"Refresh",exact:true}).first().evaluate(el=>el.click());
  assert.equal((await step(100)).aborted,9);
  await page.evaluate(()=>window.release());
  const final=await step(70000);
  assert.equal(await input.inputValue(),"Save my draft");
  assert.equal(final.active,0);
  assert.equal(final.writes,0);
  assert.deepEqual(errors,[]);
  console.log("Verified",engine,"mount, resume, abort, draft and teardown",JSON.stringify(final));
} finally {
  await browser.close();
}
