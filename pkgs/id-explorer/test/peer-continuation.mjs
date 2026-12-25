// Usage: node --experimental-transform-types test/peer-continuation.mjs [--iroh]
// Set MIDWAY_PEER_BROWSER=firefox or webkit to run with another Playwright engine.
// Requires a staged player. The only optional flag enables real relay traffic.
// Oracle: each fresh guest sees exactly the host's accepted moves and both
// personal games survive disconnect, a transport change and a fresh restart.
import assert from "node:assert/strict";
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { chromium, firefox, webkit } from "playwright-core";
import { starterResponse } from "../src/starter.ts";

const relay = process.argv[2] === "--iroh";
if (process.argv.length !== (relay ? 3 : 2))
  throw new Error("usage: node --experimental-transform-types test/peer-continuation.mjs [--iroh]");

const browserName = process.env.MIDWAY_PEER_BROWSER ?? "chromium";
const engines = { chromium, firefox, webkit };
if (!Object.hasOwn(engines,browserName)) throw new Error("Unknown MIDWAY_PEER_BROWSER");
const files = [];
const mime = {html:"text/html",mjs:"text/javascript",css:"text/css",wasm:"application/wasm",json:"application/json"};
const server = createServer(async (req,res) => {
  const url = new URL(req.url,"http://localhost");
  const path = url.pathname;
  if (req.method !== "GET" ||
      !(path.startsWith("/try/player/") || ["/try/community/target.mjs","/try/community/portraits.mjs"].includes(path)))
    return res.writeHead(404).end();
  files.push(path);
  try {
    const reply = await starterResponse(new Request(url),{
      fetch: async () => {
        const file = "built" + path + (path.endsWith("/") ? "index.html" : "");
        return new Response(await readFile(file),{headers:{"Content-Type":mime[file.split(".").pop()]}});
      },
    });
    res.writeHead(reply.status,Object.fromEntries(reply.headers));
    res.end(Buffer.from(await reply.arrayBuffer()));
  } catch { res.writeHead(404).end(); }
});

let browser;
try {
  await new Promise(resolve=>server.listen(0,"127.0.0.1",resolve));
  const base = "http://127.0.0.1:"+server.address().port+"/try/player/?app=lantern-boxes";
  browser = await engines[browserName].launch(browserName==="chromium" ? {executablePath:process.env.CHROME_BIN} : {});
  const options = {hasTouch:true,viewport:{width:360,height:820}};
  const local = await browser.newContext(options);
  const host = await local.newPage();
  const tab = await local.newPage();
  const next = relay ? await browser.newPage(options) : tab;
  const errors = [];
  for (const page of new Set([host,tab,next])) {
    page.on("pageerror",e=>errors.push(e.message));
    page.setDefaultTimeout(relay ? 53000 : 9000);
  }

  const records = page=>page.textContent("#records");
  const mark = page=>page.tap('#keys [data-key="x"]');
  const ready = page=>page.waitForSelector("body[data-state=ready]");
  const fits = async page=>assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  const agree = async (guest,n)=>{
    await host.waitForFunction(turns=>JSON.parse(document.querySelector("#records").textContent).turns===turns,n);
    const view = await records(host);
    await guest.waitForFunction(state=>document.querySelector("#records").textContent===state,view);
    return view;
  };
  async function invite(control,guest,mode,resuming) {
    await host.tap("#pair-"+control);
    await host.waitForFunction(()=>document.querySelector("#pair-url").value ||
      !document.querySelector("#pair-box").hasAttribute("data-busy"));
    const url = await host.inputValue("#pair-url");
    assert.ok(url.startsWith(base+"#peer="+mode+".lantern-boxes."),await host.textContent("#pair-note"));
    assert.equal(url.endsWith("&resume=1"),resuming);
    const workers = files.filter(path=>path.endsWith("iroh-worker.mjs")).length;
    await guest.goto(url);
    await ready(guest);
    await guest.waitForSelector("#pair-join:visible");
    assert.equal(await guest.getAttribute("body","data-paired"),null);
    assert.equal(files.filter(path=>path.endsWith("iroh-worker.mjs")).length,workers,"guest connects only on join");
    const solo = await records(guest);
    await guest.tap("#pair-join");
    await guest.waitForFunction(()=>document.body.dataset.paired ||
      !document.querySelector("#pair-box").hasAttribute("data-busy"));
    assert.equal(await guest.getAttribute("body","data-paired"),"guest",await guest.textContent("#pair-note"));
    await host.waitForSelector("body[data-paired=host]");
    assert.equal(new URL(guest.url()).hash,"");
    if (resuming) assert.match(await guest.textContent("#pair-note"),/Round restored/);
    await fits(guest);
    await fits(host);
    return solo;
  }

  await host.goto(base+"&seed=10");
  await ready(host);
  await mark(host);
  const parked = await records(host);
  await host.tap("#pair-box summary");
  await tab.goto(base+"#peer=l1.wrong-game."+"1".repeat(32));
  await ready(tab);
  assert.equal(await tab.isVisible("#pair-join"),false);
  await tab.tap("#pair-dismiss");
  assert.equal(new URL(tab.url()).hash,"");
  const firstSolo = await invite("local",tab,"l1",false);
  await agree(tab,0);
  await mark(host);
  await agree(tab,1);
  await mark(tab);
  const position = await agree(tab,2);
  await tab.tap("#pair-leave");
  await host.waitForSelector("#pair-resume-local");
  assert.equal(await records(tab),firstSolo);
  assert.equal(await records(host),parked);
  await fits(host);
  assert.equal(files.some(path=>path.includes("iroh")),false);

  // Cancelling the replacement invitation must preserve the last round.
  await host.tap("#pair-resume-local");
  await host.waitForSelector("#pair-url:visible");
  await host.tap("#pair-leave");
  const secondSolo = await invite(relay ? "resume-iroh" : "resume-local",next,relay ? "i1" : "l1",true);
  assert.equal(await agree(next,2),position);
  await mark(host);
  await agree(next,3);
  await host.tap("#restart");
  const reset = await agree(next,0);
  await host.tap("#pair-leave");
  await next.waitForSelector("body:not([data-paired])");
  assert.equal(await records(host),parked);
  assert.equal(await records(next),secondSolo);

  // A host restart must cut the previous command history.
  await invite("resume-local",tab,"l1",true);
  assert.equal(await agree(tab,0),reset);
  if (!relay) {
    // Exercise the frame limit on local tabs only. Use actual input events
    // with a turn change as the final marker for the guest's receive queue.
    for (const page of [host,tab]) page.setDefaultTimeout(45000);
    await host.evaluate(()=>{
      const next = document.querySelector('#keys [data-key="d"]');
      for (let i=0; i<1023; i++) next.click();
    });
    await mark(host);
    const full = await agree(tab,1);
    await tab.tap("#pair-leave");
    await host.tap("#pair-resume-local");
    await host.waitForSelector("#pair-url:visible");

    // A fresh-game hello must not authorize replay of the saved commands.
    const link = await host.inputValue("#pair-url");
    await tab.goto(link.replace("&resume=1",""));
    await tab.tap("#pair-join");
    await host.waitForSelector("#pair-resume-local");
    await tab.waitForSelector("#pair-dismiss");
    await tab.tap("#pair-dismiss");
    assert.equal(await records(host),parked);
    assert.equal(await records(tab),firstSolo);

    await invite("resume-local",tab,"l1",true);
    assert.equal(await agree(tab,1),full);
    await mark(tab);
    await agree(tab,2);
    assert.match(await host.textContent("#pair-note"),/too long to resume/);
    await host.tap("#restart");
    await agree(tab,0);
    assert.doesNotMatch(await host.textContent("#pair-note"),/too long to resume/);
    console.log("Replay limits OK · 1,024 restored, fresh join rejected, 1,025 playable, restart recovers");
  }
  await tab.tap("#pair-leave");
  await host.tap("#pair-forget");
  assert.equal(await host.isVisible("#pair-resume-local"),false);
  assert.equal(await records(host),parked);
  assert.deepEqual(errors,[]);
  assert.equal(files.filter(path=>path.endsWith("/iroh-web.wasm")).length,relay ? 2 : 0);
  console.log("Round continuation OK",browserName,relay ? "tabs → real Iroh relay → tabs" : "tabs only",
    "two moves, fresh invite, next turn, reset, forget, both solo games restored");
} finally {
  await browser?.close();
  server.close();
}
