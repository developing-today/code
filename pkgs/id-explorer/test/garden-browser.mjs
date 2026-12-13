// Imported by the routed browser smoke test. Seed an isolated garden using
// the actual Worker transition function. No test touches a public plot.
import assert from "node:assert/strict";
import { tendPlot } from "../src/garden.mjs";

export async function checkGarden(page,base) {
  const mask = "**/try/garden/api*";
  const plots = new Map(), calls = [], writes = [];
  const fresh = plot => ({
    plot, day:"2026-12-12", revision:0, planted:0, bloomed:0, nectar:0,
    cells:"0".repeat(1024), harvested:"0".repeat(1024),
  });
  let throttle = true, beforeReply;
  const handle = async route => {
    const req = route.request(), url = new URL(req.url());
    calls.push(req.url());
    if (req.method() === "POST") {
      const move = req.postDataJSON();
      writes.push(move);
      if (throttle) {
        throttle = false;
        return route.fulfill({status:429,headers:{"Retry-After":"1"},json:{}});
      }
      const {plot,moves} = move;
      if (beforeReply) await beforeReply();
      const next = tendPlot(plots.get(plot) || fresh(plot),moves);
      plots.set(plot,next);
      return route.fulfill({json:{...next,guest:true}});
    }
    if (url.searchParams.has("plot")) {
      const plot = Number(url.searchParams.get("plot"));
      return route.fulfill({json:plots.get(plot) || fresh(plot)});
    }
    const rows = Array(1024).fill([0,0,0]);
    let planted = 0, bloomed = 0, nectar = 0;
    for (const [n,p] of plots) {
      rows[n] = [p.planted,p.bloomed,p.nectar];
      planted += p.planted;
      bloomed += p.bloomed;
      nectar += p.nectar;
    }
    await route.fulfill({json:{plots:rows,planted,bloomed,nectar}});
  };
  const original = page.viewportSize();
  await page.route(mask,handle);
  try {
    await page.setViewportSize({width:360,height:820});
    const shared = base+"?app=garden&plot=0";
    await page.goto(shared);
    const board = page.locator("#garden-board");
    const revision = n => page.waitForSelector('#garden-board[data-revision="'+n+'"]');
    const fits = () => page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth);
    // Oracle: one freshly loaded plot, six large touch tools and a readable
    // scene on a narrow phone. The first input is retained through a 429.
    await revision(0);
    assert.ok(await fits());
    assert.equal(await page.locator("[data-tool]").count(),6);
    assert.ok(await page.locator("[data-tool]").evaluateAll(nodes=>nodes.every(el=>el.offsetHeight>=44)));
    await board.focus();
    await page.keyboard.press("Home");
    await page.keyboard.press("Space");
    await revision(1);
    assert.deepEqual(writes[0],writes[1]);
    assert.deepEqual(writes[1].moves,[[0,1]]);
    await page.keyboard.press("5");
    await page.keyboard.press("Space");
    await revision(2);
    await page.tap('[data-tool="6"]');
    await board.tap({position:{x:12,y:12}});
    await revision(3);
    assert.equal(writes.at(-1).day,"2026-12-12");
    assert.deepEqual(writes.at(-1).moves,[[0,6]]);
    assert.equal(plots.get(0).nectar,1);
    // Oracle: drag from the second to the fifth tile. A sparse pointer
    // stream still visits each cell exactly once and keeps the first bloom.
    await page.tap('[data-tool="3"]');
    const rect = await board.boundingBox();
    const pitch = rect.width/8;
    await page.mouse.move(rect.x+pitch*1.5,rect.y+pitch*.5);
    await page.mouse.down();
    await page.mouse.move(rect.x+pitch*4.5,rect.y+pitch*.5);
    await page.mouse.up();
    await revision(7);
    assert.equal(plots.get(0).cells.slice(0,5),"53333");
    assert.ok(writes.every(x=>x.moves.length<=24));
    await page.tap("#garden-zoom-in");
    assert.ok(await page.isDisabled("#garden-zoom-in"));
    await page.tap("#garden-zoom-out");
    await page.tap("#garden-world");
    await board.focus();
    await page.keyboard.press("End");
    await page.keyboard.press("Enter");
    await revision(0);
    assert.equal(new URL(page.url()).searchParams.get("plot"),"1023");
    await page.setViewportSize({width:900,height:580});
    assert.ok(await fits());
    await page.goto(shared);
    await revision(7);
    assert.match(await page.textContent("#garden-cursor"),/Nectar collected/);
    // Oracle: an explicit peer destination must never contact the public
    // game, even when it is empty and unusable.
    await page.waitForFunction(()=>document.querySelector(".bc-goal progress")?.value===1);
    // Oracle: while Water is in flight, queue a harvest and another
    // Water. Only Water may carry over when the first response already
    // belongs to tomorrow. Yesterday's nectar may never be replayed.
    let release;
    const gate = new Promise(resolve=>{ release=resolve; });
    beforeReply=async()=>{
      beforeReply=null;
      await gate;
      plots.set(0,{...plots.get(0),day:"2026-12-13",harvested:"0".repeat(1024)});
    };
    await board.press("ArrowRight");
    await board.press("5");
    const water=page.waitForRequest(req=>req.method()==="POST" && req.url().includes("/garden/api"));
    await board.press("Space");
    await water;
    try {
      await board.press("6");
      await board.press("Space");
      await board.press("ArrowRight");
      await board.press("5");
      await board.press("Space");
    } finally { release(); }
    await revision(9);
    assert.deepEqual(writes.at(-1),{plot:0,moves:[[2,5]],day:"2026-12-13"});
    assert.equal(plots.get(0).nectar,1);
    assert.equal(plots.get(0).harvested,"0".repeat(1024));
    const reads = calls.length;
    await page.goto(shared+"&peer=");
    await page.waitForSelector('body[data-state="unavailable"]');
    assert.equal(calls.length,reads);
    console.log("Bloom Commons touch, retry, drag, nectar, world, delayed rollover and destination checks OK");
  } finally {
    await page.unroute(mask,handle);
    if (original) await page.setViewportSize(original);
  }
}
