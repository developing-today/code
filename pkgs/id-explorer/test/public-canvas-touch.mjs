// Actual published canvas controls. No shared account, score submissions,
// WebSockets, service workers, or remote writes; compare two fresh contexts.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { allowed, parseArgs } from "./public-player-interactions.mjs";
import { TAP_CASES } from "./tap-browser.mjs";

const args=process.argv.slice(2);
const candidateMorris=args[0]==="--candidate-morris";
const candidatePairs=args[0]==="--candidate-pairs";
const candidate=candidateMorris || candidatePairs;
if(candidate) args.shift();
let selected=null;
if(!candidate && args[0]==="--only") {
  const ids=(args[1]??"").split(",");
  assert.ok(ids.length && new Set(ids).size===ids.length &&
    ids.every(id=>TAP_CASES.some(([known])=>known===id)),
    "Use --only with distinct known case IDs");
  selected=new Set(ids);
  args.splice(0,2);
}
const version = parseArgs(args);
// Candidate-only browser rehearsal: serve exactly one local renderer
// module in this isolated page. Actual-public mode never overrides assets.
const overlayPath=candidateMorris?"boards.mjs":"cards.mjs";
const overlay = candidate ? await readFile(new URL("../player/club/"+overlayPath,import.meta.url)) : null;
let overlayLoads=0;
const origin = "https://id-launchpad.developing-today.workers.dev";
const get = async path => {
  const r = await fetch(origin+path, { credentials: "omit", cache: "no-store",
    redirect: "error", signal: AbortSignal.timeout(20000) });
  assert.equal(r.status, 200, path);
  return r;
};
const exact = async () => assert.equal((await (await get("/version")).json()).version, version);
const digest = bytes => createHash("sha256").update(bytes).digest("hex");
await exact();
const catalog = await (await get("/try/player/catalog.json")).json();
const { chromium } = await import(process.env.PLAYWRIGHT_CORE || "playwright-core");
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN });
const receipts = [];
const cases=candidate?TAP_CASES.filter(([id])=>id===(candidateMorris?"morris-mill":"pairs-parlor")):
  selected?TAP_CASES.filter(([id])=>selected.has(id)):TAP_CASES;
try {
  for (const [id, steps] of cases) {
    const entries = catalog.filter(row => row.id === id);
    assert.equal(entries.length, 1, id);
    const entry = entries[0];
    assert.equal(entry.sourceCommit, version, id);
    assert.match(entry.wasmSha256, /^[a-f0-9]{64}$/);
    const moduleUrl = origin+"/try/player/apps/"+id+"-web.wasm";
    const contexts = [], errors = [], blocked = [], rendererWarnings=[];
    console.log("PUBLIC_CANVAS_CASE_BEGIN",id,version);
    const open = async () => {
      const context = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, serviceWorkers: "block" });
      contexts.push(context);
      await context.routeWebSocket("**/*", socket => socket.close());
      await context.route("**/*", route => {
        const req = route.request();
        if (!allowed(req.method(), req.url())) {
          blocked.push({ method: req.method(), path: new URL(req.url()).pathname });
          return route.abort();
        }
        if (overlay && new URL(req.url()).pathname === "/try/player/club/"+overlayPath) {
          overlayLoads++;
          return route.fulfill({status:200,contentType:"text/javascript",body:overlay});
        }
        return route.continue();
      });
      const page = await context.newPage();
      page.setDefaultTimeout(15000);
      page.on("pageerror", err => errors.push(err.message));
      page.on("console",msg=>{if(msg.type()==="warning"&&msg.text().includes("Using the text board")) rendererWarnings.push(msg.text().slice(0,300));});
      await load(page, false);
      return page;
    };
    const load = async (page, reload) => {
      const response = page.waitForResponse(r => r.url() === moduleUrl);
      if (reload) await page.reload({ waitUntil: "domcontentloaded" });
      else await page.goto(origin+"/try/player/?app="+id+"&seed=0", { waitUntil: "domcontentloaded" });
      await page.waitForSelector('body[data-state="ready"]');
      try {
        await page.locator("#surface canvas.club-art.selectable").waitFor({ state: "visible" });
      } catch(error) {
        const diagnostic=await page.evaluate(()=>({
          view:(document.querySelector("#surface")?.textContent??"").slice(0,2000),
          state:document.body.dataset.state,
          canvases:[...document.querySelectorAll("#surface canvas")].map(c=>({className:c.className,width:c.width,height:c.height})),
        }));
        console.log("PUBLIC_CANVAS_NOT_RENDERED",id,JSON.stringify({diagnostic,rendererWarnings,errors}));
        throw error;
      }
      // Use the real user-facing notice control, not hidden DOM or forced taps.
      const notice = page.locator('[data-first-load-notice="web-toast"]');
      if (await notice.isVisible()) {
        await notice.getByRole("button", { name: "Dismiss", exact:true }).tap();
        await notice.waitFor({ state:"hidden" });
      }
      const wasm = await response;
      assert.equal(wasm.status(), 200);
      assert.equal(digest(await wasm.body()), entry.wasmSha256, id+" Wasm bytes");
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), id+" viewport");
    };
    const state = async page => ({ view: await page.textContent("#surface"), records: JSON.parse(await page.textContent("#records")) });
    const tap = async (page,x,y) => {
      const board = page.locator("#surface canvas.club-art.selectable");
      const pos = await board.evaluate((el,[x,y]) => {
        const r=el.getBoundingClientRect(), scale=Math.min(r.width/480,r.height/288);
        return { x:r.width/2+(x-240)*scale, y:r.height/2+(y-144)*scale };
      },[x,y]);
      await board.evaluate(el => {
        window.__publicCanvasTrace = [];
        for (const type of ["pointerdown","pointerup","pointercancel","lostpointercapture","click"]) {
          el.addEventListener(type, event => {
            const r=el.getBoundingClientRect();
            window.__publicCanvasTrace.push({type, pointerType:event.pointerType,
              x:Math.round(event.clientX-r.left), y:Math.round(event.clientY-r.top)});
          }, {capture:true, passive:true, once:true});
        }
      });
      await board.tap({position:pos});
    };
    try {
      const canvas = await open(), pad = await open();
      // Mobile defaults to a virtual stick; choose D-pad through the real
      // control before comparing the visible button sequence with canvas taps.
      if (await pad.locator("#keys").getAttribute("data-pad-style") === "stick") {
        await pad.locator("#pad-style-toggle").tap();
        assert.equal(await pad.locator("#keys").getAttribute("data-pad-style"),"dpad");
      }
      let before = await state(canvas);
      assert.deepEqual(await state(pad), before, id+" fresh deal");
      await tap(canvas,12,14);
      assert.deepEqual(await state(canvas), before, id+" background tap");
      for (const [x,y,keys] of steps) {
        await tap(canvas,x,y);
        for (const key of keys) await pad.locator('#keys [data-key="'+key+'"]').tap();
        // An actual guest update may finish after the pointer event. Wait
        // for a change, but still require the entire expected pad state.
        try {
          await canvas.waitForFunction(old => document.querySelector("#surface").textContent !== old, before.view, {timeout:3000});
        } catch {
          const diagnostic = await canvas.locator("#surface canvas.club-art.selectable").evaluate(el => ({
            trace:window.__publicCanvasTrace,
            rect:{width:el.getBoundingClientRect().width,height:el.getBoundingClientRect().height},
            figures:(el.midwayFigures || []).map(({kind,x,y,w,h,selected})=>({kind,x,y,w,h,selected}))
          }));
          console.log("PUBLIC_CANVAS_NO_CHANGE",id,JSON.stringify(diagnostic));
        }
        const frame = await state(canvas);
        assert.notEqual(frame.view, before.view, id+" canvas tap");
        assert.equal(frame.records.app_result.app_id,id);
        assert.deepEqual(await state(pad), frame, id+" canvas/pad parity");
        before = frame;
      }
      await load(canvas, true);
      assert.deepEqual(await state(canvas), before, id+" cold local reload");
      assert.deepEqual(errors, [], id+" page errors");
      await exact();
      receipts.push({id, version, wasmSha256:entry.wasmSha256, steps:steps.length, localReload:true, blockedRequests:blocked});
      console.log("PUBLIC_CANVAS_CASE_OK",id,version);
    } finally {
      for (const ctx of contexts) await ctx.close();
    }
  }
} finally { await browser.close(); }
for (const r of receipts) console.log(JSON.stringify(r));
if(candidate) {
  assert.ok(overlayLoads>=2,"candidate renderer not loaded in both contexts");
  console.log(candidateMorris?"CANDIDATE_MORRIS_TOUCH_OK":"CANDIDATE_PAIRS_TOUCH_OK", receipts.length, digest(overlay));
} else if(selected) {
  assert.equal(receipts.length,selected.size);
  console.log("PUBLIC_CANVAS_TOUCH_SELECTED_OK",receipts.length,receipts.map(r=>r.id).join(","));
} else {
  assert.equal(receipts.length,TAP_CASES.length);
  console.log("PUBLIC_CANVAS_TOUCH_OK", receipts.length);
}
