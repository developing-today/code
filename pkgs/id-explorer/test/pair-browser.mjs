// Oracle: two actual tabs running independent WASM guests use the same
// host-ordered game, while retaining their separate local games on leave.
import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {starterResponse} from "../src/starter.ts";

export async function checkPair(page,base) {
  const root = process.env.MIDWAY_STAGE || "built";
  const context = await page.context().browser().newContext({
    hasTouch:true,viewport:{width:360,height:820},
  });
  const errors = [];
  context.setDefaultTimeout(8000);
  await context.route("**/*",async route=>{
    try {
      const url=route.request().url();
      assert.ok(url.startsWith(base) || url===new URL("../community/target.mjs",base).href,url);
      assert.ok(!url.includes("iroh"),"No relay for a local table");
      const reply=await starterResponse(new Request(url),{
        fetch:async req=>{
          const path=new URL(req.url).pathname;
          const mime={html:"text/html",mjs:"text/javascript",css:"text/css",wasm:"application/wasm",json:"application/json"};
          const file=root+path+(path.endsWith("/")?"index.html":"");
          return new Response(await readFile(file),{headers:{"Content-Type":mime[file.split(".").pop()]}});
        },
      });
      await route.fulfill({status:reply.status,headers:Object.fromEntries(reply.headers),body:Buffer.from(await reply.arrayBuffer())});
    } catch (e) { errors.push(e.message);await route.abort(); }
  });
  const state=p=>p.textContent("#records");
  const key=(p,k)=>p.tap('#keys [data-key="'+k+'"]');
  const agree=async (first,second)=>{
    const records=await state(first);
    await second.waitForFunction(s=>document.querySelector("#records").textContent===s,records);
  };
  try {
    const host=await context.newPage(), guest=await context.newPage();
    for (const p of [host,guest]) p.on("pageerror",e=>errors.push(e.message));
    const titles=["lantern-boxes","fleet-five","connect-four","crank-castle"];
    if (process.env.MIDWAY_ALL_PAIRS) {
      await host.goto(base+"?app=midway");
      await host.waitForSelector("body[data-state=library]");
      await host.tap(".shelf-invites");
      const ids=await host.locator(".shelf-card:visible").evaluateAll(nodes=>nodes.map(n=>n.dataset.game));
      assert.equal(new Set(ids).size,54);
      titles.push(...ids.filter(id=>!titles.includes(id)));
      assert.equal(titles.length,54);
    }
    for (const id of titles) {
      await host.goto(base+"?app="+id+"&seed=10");
      await host.waitForSelector("body[data-state=ready]");
      if (id==="lantern-boxes") await key(host,"x");
      const freeze=async()=>{
        const pause=host.locator("#pause");
        if(await pause.isVisible() && await pause.textContent()==="Pause") await pause.click();
      };
      if(titles.length>4) await freeze();
      const solo=await state(host);
      await host.tap("#pair-box summary");
      await host.tap("#pair-local");
      await host.waitForSelector("#pair-url:visible");
      const url=await host.inputValue("#pair-url");
      assert.ok(url.startsWith(base+"?app="+id+"#peer=l1."+id+"."));
      await guest.goto(url);
      await guest.waitForSelector("body[data-state=ready]");
      assert.equal(await guest.getAttribute("body","data-paired"),null);
      await guest.tap("#pair-join");
      await guest.waitForSelector("body[data-paired=guest]");
      await host.waitForSelector("body[data-paired=host]");
      assert.equal(await host.isVisible("#resume"),false);
      assert.equal(await guest.isVisible("#restart"),false);
      if(titles.indexOf(id)>=4) await freeze();
      await agree(host,guest);
      if (id==="lantern-boxes" || id==="connect-four") {
        const field=id==="lantern-boxes"?"turns":"plays";
        assert.equal(JSON.parse(await state(host))[field],0);
        const first=id==="lantern-boxes"?"x":"0";
        await key(guest,first);
        await key(host,first);
        await agree(host,guest);
        assert.equal(JSON.parse(await state(host))[field],1);
        await key(guest,id==="lantern-boxes"?"x":"1");
        await host.waitForFunction(k=>JSON.parse(document.querySelector("#records").textContent)[k]===2,field);
        await agree(host,guest);
        await host.tap("#restart");
        await agree(host,guest);
        assert.equal(JSON.parse(await state(guest))[field],0);
      } else if (id==="fleet-five") {
        const before=await state(host);
        await key(guest,"z");
        await host.waitForFunction(s=>document.querySelector("#records").textContent!==s,before);
        await agree(host,guest);
      } else if(id==="crank-castle") {
        await key(host,"a");
        await guest.waitForSelector("#step",{state:"hidden"});
        await key(guest,"l");
        await host.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).beats>0);
        await guest.waitForFunction(()=>JSON.parse(document.querySelector("#records").textContent).beats>0);
      } else {
        await host.tap("#restart");
        await agree(host,guest);
      }
      assert.ok(await guest.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
      await guest.tap("#pair-leave");
      await host.waitForSelector("body:not([data-paired])");
      assert.equal(await state(host),solo,id+" local state");
      assert.deepEqual(errors,[]);
      console.log("Two-tab game OK",id);
    }
  } finally { await context.close(); }
}
