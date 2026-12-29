// Usage on Fleet with Playwright browsers installed: node test/garden-trails-browser.mjs
// Two isolated browser profiles share a synthetic garden on loopback.
import assert from "node:assert/strict";
import { mkdir, readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { once } from "node:events";
import { chromium, firefox, webkit } from "playwright-core";
import { tendPlot } from "../src/garden.mjs";
import { checkGarden } from "./garden-browser.mjs";

if (process.argv.length !== 2) throw Error("usage: node test/garden-trails-browser.mjs");
const path = "/try/player/";
const endpoint = "/try/garden/api";
const html = `<!doctype html><html lang="en"><meta charset="utf-8">
  <meta http-equiv="Content-Security-Policy" content="default-src 'self'; img-src 'self' data:; script-src 'self' 'unsafe-inline'">
  <meta name="viewport" content="width=device-width, initial-scale=1"><link rel="icon" href="data:,">
  <link rel="stylesheet" href="./styles.css"><link rel="stylesheet" href="./player.css">
  <link rel="stylesheet" href="./club/garden.css"><main></main>
  <script type="module">
    import { mountGarden } from "./club/garden.mjs";
    Object.defineProperty(navigator,"clipboard",{value:{async writeText(text){window.copied=text}}});
    // Record what page JavaScript receives. The WebKit inspector can
    // report revalidation as a cached 200 even when the wire status is 304.
    const original=window.fetch.bind(window);
    window.polls=[];
    window.fetch=async (input,init)=>{
      const result=await original(input,init);
      if(init?.method==="GET" && String(input).includes("?plot="))
        window.polls.push(result.status);
      return result;
    };
    await mountGarden(document.querySelector("main"));
  </script></html>`;
const assets = new Map([[path + "styles.css", {
  contentType:"text/css", body:await readFile("../id/examples/roc-web-wasm/web/styles.css"),
}]]);
for (const file of ["player.css", "club/garden.mjs", "club/garden.css"]) {
  assets.set(path + file, {
    contentType: file.endsWith(".css") ? "text/css" : "text/javascript",
    body: await readFile("player/" + file),
  });
}

async function play(browser, engine, server) {
  const origin="http://127.0.0.1:"+server.address().port;
  const base=origin+path;
  const errors = [], writers = new Set(), plots = new Map();
  let day = "2026-12-12", total = 0, unchanged = 0;
  const read = plot => plots.get(plot) || {
    plot, day, revision:2048, planted:1024, bloomed:1024, nectar:0,
    cells:"5678".repeat(256), harvested:"0".repeat(1024),
  };
  // WebKit cannot fulfill a synthetic 304 through Playwright routing.
  // Exercise the browser's actual HTTP stack on all three engines.
  async function respond(req,res) {
    const url=new URL(req.url,origin);
    const asset=assets.get(url.pathname);
    if(asset) return res.writeHead(200,{"content-type":asset.contentType}).end(asset.body);
    if(url.pathname===path) return res.writeHead(200,{"content-type":"text/html"}).end(html);
    if(url.pathname==="/favicon.ico") return res.writeHead(204).end();
    assert.equal(url.pathname,endpoint);
    const json=(data,headers={})=>res.writeHead(200,{"content-type":"application/json",...headers}).end(JSON.stringify(data));
    if (req.method === "POST") {
      let body="";
      for await(const chunk of req) body+=chunk;
      const batch=JSON.parse(body);
      assert.equal(batch.day, day);
      assert.equal(batch.moves.length, 1);
      assert.equal(batch.moves[0][1], 6, "Guide should select Nectar on an open flower");
      const next = tendPlot(read(batch.plot), batch.moves);
      assert.equal(next.collected, 1, "Every guided move must collect a different flower");
      plots.set(batch.plot, next);
      writers.add(req.headers["x-test-player"]);
      total++;
      return json({ ...next, guest:true });
    }
    const plot = url.searchParams.get("plot");
    const row = plot === null ? null : read(Number(plot));
    const etag = row ? `W/"${day}-${plot}-${row.revision}"` : `W/"world-${day}-${total}"`;
    const headers = { etag, "cache-control":"no-store" };
    if (req.headers["if-none-match"] === etag) {
      if (row) unchanged++;
      return res.writeHead(304,headers).end();
    }
    if (row) return json(row,headers);
    const rows = Array.from({length:1024}, (_, i) => [1024,1024,plots.get(i)?.nectar || 0]);
    return json({ plots:rows, planted:1048576, bloomed:1048576, nectar:total },headers);
  }
  server.on("request",(req,res)=>respond(req,res).catch(error=>{
    console.error(error);
    errors.push(error.message);
    res.writeHead(500).end();
  }));
  async function player(name, width) {
    const page = await browser.newPage({
      hasTouch:true, viewport:{ width, height:840 }, serviceWorkers:"block",
      extraHTTPHeaders:{"X-Test-Player":name},
      reducedMotion: name === "phone" ? "reduce" : "no-preference",
    });
    page.setDefaultTimeout(10000);
    page.on("pageerror", error => errors.push(error.message));
    return page;
  }
  const phone = await player("phone", 320);
  const desktop = await player("desktop", 1200);
  const refresh = page => page.evaluate(() => window.dispatchEvent(new Event("online")));
  const ready = page => page.waitForSelector('body[data-state="ready"] #garden-board[data-revision]');
  const progress = (page, n) => page.waitForFunction(expected => {
    const text = document.querySelector("#garden-trail-count")?.textContent || "";
    return Number(text.match(/(\d+)\s*\/\s*\d+/)?.[1]) === expected;
  }, n);
  const fits = async page => assert.ok(await page.evaluate(() =>
    document.documentElement.scrollWidth <= innerWidth), "Garden overflows viewport");
  async function capture(page, label) {
    if (engine !== chromium || !process.env.GITHUB_ACTIONS) return;
    await mkdir("../../target/fleet-output", { recursive:true });
    await page.screenshot({ path:"../../target/fleet-output/bee-trails-" + label + ".png", fullPage:true });
  }

  if (engine === chromium) await checkGarden(phone, base);
  await phone.goto(base + "?app=garden&plot=0");
  await ready(phone);
  await phone.tap("#garden-meet");
  await phone.waitForSelector('#garden-trail[data-state="active"]');
  await progress(phone, 0);
  await ready(phone);
  await phone.tap("#garden-link");
  await phone.waitForFunction(() => Boolean(window.copied));
  const link = await phone.evaluate(() => window.copied);
  const params = new URL(link).searchParams;
  assert.equal(params.get("app"), "garden");
  assert.match(params.get("plot"), /^\d+$/);
  assert.equal(params.get("trail"), "0");
  assert.deepEqual(Object.fromEntries(params), Object.fromEntries(new URL(phone.url()).searchParams));
  await desktop.goto(link);
  await desktop.waitForSelector('#garden-trail[data-state="active"]');
  await progress(desktop, 0);
  const title = await phone.textContent("#garden-trail-title");
  assert.ok(title.trim());
  assert.equal(await desktop.textContent("#garden-trail-title"), title);
  const target = Number((await phone.textContent("#garden-trail-count")).match(/\/\s*(\d+)/)[1]);
  assert.ok(target >= 2 && target <= 64);
  await fits(phone);
  await fits(desktop);
  await capture(phone, "phone");

  // A quiet plot poll must reuse the saved day and revision without a response body.
  await desktop.bringToFront();
  const before=await desktop.evaluate(()=>window.polls.length);
  const oldCount=unchanged;
  await refresh(desktop);
  await desktop.waitForFunction(n=>window.polls.length>n,before);
  const status=await desktop.evaluate(()=>window.polls.at(-1));
  console.log(engine.name(),"quiet plot, page status",status,"server 304s",unchanged-oldCount);
  assert.ok(unchanged > oldCount, "The server must receive the validator and return an empty 304");
  assert.ok(status===304 || status===200);
  assert.equal(await desktop.locator(".bc-warning").count(),0);
  await progress(desktop,0);
  assert.equal(total, 0, "Opening a shared goal never writes");

  // Oracle: alternate inputs across profiles. Each server acknowledgement advances
  // the same plot by exactly one, and the other player sees the same count.
  for (let i = 0; i < target; i++) {
    const page = i % 2 ? desktop : phone;
    await page.bringToFront();
    if (i) await refresh(page);
    await progress(page, i);
    await page.tap("#garden-guide");
    assert.equal(await page.getAttribute("#garden-tool-6", "aria-pressed"), "true");
    await page.press("#garden-board", "Space");
    await page.waitForSelector(`#garden-board[data-revision="${2049+i}"]`);
    await progress(page, i+1);
  }
  assert.deepEqual(writers, new Set(["phone","desktop"]));
  assert.equal(total, target);
  const final = read(Number(params.get("plot")));
  assert.equal(final.nectar, target);
  assert.equal(final.harvested.split("1").length - 1, target);
  for (const page of [phone, desktop]) {
    await page.bringToFront();
    await page.reload();
    await page.waitForSelector('#garden-trail[data-state="complete"]');
    await progress(page, target);
    await fits(page);
  }
  await capture(desktop, "complete");

  // Oracle: the UTC reset keeps the revision and lifetime nectar, but clears
  // today's mask. The old validator must not hide the new assignment.
  day = "2026-12-13";
  plots.set(final.plot, { ...final, day, harvested:"0".repeat(1024) });
  await refresh(desktop);
  await progress(desktop, 0);
  assert.equal(await desktop.getAttribute("#garden-board", "data-revision"), String(final.revision));
  assert.notEqual(await desktop.getAttribute("#garden-trail", "data-state"), "complete");
  await desktop.tap("#garden-next");
  assert.equal(new URL(desktop.url()).searchParams.get("trail"), "1");
  await desktop.tap("#garden-free");
  assert.equal(new URL(desktop.url()).searchParams.has("trail"), false);
  assert.equal(total, target, "Navigation and rollover must not write");
  assert.deepEqual(errors, []);
  console.log(engine.name(), title, target, "shared harvests, reload, conditional read and UTC rollover OK");
}

for (const engine of [chromium, firefox, webkit]) {
  const browser = await engine.launch();
  const server=createServer();
  try {
    server.listen(0,"127.0.0.1");
    await once(server,"listening");
    await play(browser, engine, server);
  } finally {
    await browser.close();
    server.close();
  }
}
