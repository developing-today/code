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
      assert.ok(url.startsWith(base) || ["target","portraits","audio"].some(name=>url===new URL("../community/"+name+".mjs",base).href),url);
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
      assert.equal(new Set(ids).size,55);
      titles.push(...ids.filter(id=>!titles.includes(id)));
      assert.equal(titles.length,55);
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
        // Close all boxes in order for a draw, including extra turns after
        // captures. In Connect Four, X wins vertically on the seventh move.
        const boxes=id==="lantern-boxes";
        const moves=boxes
          ? [host,guest,host,guest,guest,guest,host,guest,host,host]
          : [host,guest,host,guest,host];
        for (const [index,side] of moves.entries()) {
          await key(side,boxes?"x":side===host?"0":"1");
          await host.waitForFunction(([k,n])=>JSON.parse(document.querySelector("#records").textContent)[k]===n,[field,index+3]);
          await agree(host,guest);
        }
        const finished=await state(host);
        assert.equal(JSON.parse(finished).app_result.outcome,boxes?"draw":"X");
        assert.ok((await host.textContent("#pair-box summary")).endsWith(boxes?"Draw.":"You won!"));
        assert.ok((await guest.textContent("#pair-box summary")).endsWith(boxes?"Draw.":"Your friend won."));
        assert.match(await host.textContent("#pair-note"),/Tap Restart/);
        assert.match(await guest.textContent("#pair-note"),/host can restart/);
        await key(guest,first);
        await key(host,first);
        assert.equal(await state(host),finished);
        if (!boxes) {
          // Restoring the finished round must not reopen it for another
          // move. Both guests still agree on the result before a rematch.
          await guest.tap("#pair-leave");
          await host.waitForSelector("#pair-resume-local:visible");
          await host.tap("#pair-resume-local");
          await host.waitForSelector("#pair-url:visible");
          await guest.goto(await host.inputValue("#pair-url"));
          await guest.tap("#pair-join");
          await guest.waitForSelector("body[data-paired=guest]");
          await host.waitForSelector("body[data-paired=host]");
          await agree(host,guest);
          assert.equal(await state(host),finished);
          assert.match(await host.textContent("#pair-note"),/Round restored.*You won!/);
          assert.match(await guest.textContent("#pair-note"),/Round restored.*Your friend won/);
        }
        await host.tap("#restart");
        await agree(host,guest);
        assert.equal(JSON.parse(await state(guest))[field],0);
        assert.match(await host.textContent("#pair-box summary"),/Your turn\.$/);
        assert.match(await guest.textContent("#pair-box summary"),/Friend’s turn\.$/);
        await key(host,first);
        await agree(host,guest);
        assert.equal(JSON.parse(await state(guest))[field],1);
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
      assert.equal(new URL(guest.url()).hash,"");
      assert.ok(await guest.isVisible("#pair-local"));
      assert.ok(await guest.isVisible("#pair-host"));
      assert.equal(await guest.isVisible("#pair-join"),false);
      if (id==="connect-four") {
        // A second invite in the same tab must not join by itself. Dismissing
        // it preserves the original game and unrelated fragment parameters.
        const parked=await state(guest);
        await host.tap("#pair-local");
        await host.waitForSelector("#pair-url:visible");
        const fresh=await host.inputValue("#pair-url");
        await guest.goto(fresh+"&view=board");
        await guest.waitForSelector("#pair-dismiss:visible");
        assert.ok(await guest.isVisible("#pair-join"));
        assert.equal(await guest.getAttribute("body","data-paired"),null);
        await guest.tap("#pair-dismiss");
        assert.equal(new URL(guest.url()).hash,"#view=board");
        assert.equal(await state(guest),parked);
        assert.equal(await guest.isVisible("#pair-join"),false);
        assert.ok(await guest.isVisible("#pair-host"));
        await host.tap("#pair-leave");
        await guest.tap("#pair-local");
        await guest.waitForSelector("#pair-url:visible");
        // A new link for the same game can arrive during a pending table.
        // It should be offered only after that table has closed.
        await host.tap("#pair-local");
        await host.waitForSelector("#pair-url:visible");
        await guest.goto(await host.inputValue("#pair-url"));
        assert.equal(await guest.isVisible("#pair-join"),false);
        await guest.tap("#pair-leave");
        await guest.waitForSelector("#pair-join:visible");
        assert.equal(await guest.getAttribute("body","data-paired"),null);
        await guest.tap("#pair-dismiss");
        await host.tap("#pair-leave");
      }
      assert.deepEqual(errors,[]);
      console.log("Two-tab game OK",id);
    }
  } finally { await context.close(); }
}
