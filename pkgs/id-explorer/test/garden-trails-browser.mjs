// Usage on Fleet with Playwright browsers installed: node test/garden-trails-browser.mjs
// Two isolated browser profiles share a synthetic garden. All URLs are intercepted.
import assert from "node:assert/strict";
import { mkdir, readFile } from "node:fs/promises";
import { chromium, firefox, webkit } from "playwright-core";
import { tendPlot } from "../src/garden.mjs";
import { checkGarden } from "./garden-browser.mjs";

if (process.argv.length !== 2) throw Error("usage: node test/garden-trails-browser.mjs");
const origin = "https://garden.test";
const base = origin + "/try/player/";
const api = origin + "/try/garden/api";
const html = `<!doctype html><html lang="en"><meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1"><link rel="icon" href="data:,">
  <link rel="stylesheet" href="./styles.css"><link rel="stylesheet" href="./player.css">
  <link rel="stylesheet" href="./club/garden.css"><main></main>
  <script type="module">
    import { mountGarden } from "./club/garden.mjs";
    Object.defineProperty(navigator,"clipboard",{value:{async writeText(text){window.copied=text}}});
    await mountGarden(document.querySelector("main"));
  </script></html>`;
const assets = new Map([[base + "styles.css", {
  contentType:"text/css", body:await readFile("../id/examples/roc-web-wasm/web/styles.css"),
}]]);
for (const file of ["player.css", "club/garden.mjs", "club/garden.css"]) {
  assets.set(base + file, {
    contentType: file.endsWith(".css") ? "text/css" : "text/javascript",
    body: await readFile("player/" + file),
  });
}

async function play(browser, engine) {
  const errors = [], writers = new Set(), plots = new Map();
  let day = "2026-12-12", total = 0, unchanged = 0;
  const read = plot => plots.get(plot) || {
    plot, day, revision:2048, planted:1024, bloomed:1024, nectar:0,
    cells:"5678".repeat(256), harvested:"0".repeat(1024),
  };
  async function routeRequest(route, name) {
    const req = route.request(), url = new URL(req.url());
    if (assets.has(url.href)) return route.fulfill(assets.get(url.href));
    if (url.origin + url.pathname === base) return route.fulfill({ contentType:"text/html", body:html });
    assert.equal(url.origin + url.pathname, api, "Unexpected external request");
    if (req.method() === "POST") {
      const batch = req.postDataJSON();
      assert.equal(batch.day, day);
      assert.equal(batch.moves.length, 1);
      assert.equal(batch.moves[0][1], 6, "Guide should select Nectar on an open flower");
      const next = tendPlot(read(batch.plot), batch.moves);
      assert.equal(next.collected, 1, "Every guided move must collect a different flower");
      plots.set(batch.plot, next);
      writers.add(name);
      total++;
      return route.fulfill({ json:{ ...next, guest:true } });
    }
    const plot = url.searchParams.get("plot");
    const row = plot === null ? null : read(Number(plot));
    const etag = row ? `W/"${day}-${plot}-${row.revision}"` : `W/"world-${day}-${total}"`;
    const headers = { etag, "cache-control":"no-store" };
    if (req.headers()["if-none-match"] === etag) {
      if (row) unchanged++;
      return route.fulfill({ status:304, headers });
    }
    if (row) return route.fulfill({ headers, json:row });
    const rows = Array.from({length:1024}, (_, i) => [1024,1024,plots.get(i)?.nectar || 0]);
    return route.fulfill({ headers, json:{ plots:rows, planted:1048576, bloomed:1048576, nectar:total } });
  }
  async function player(name, width) {
    const page = await browser.newPage({
      hasTouch:true, viewport:{ width, height:840 }, serviceWorkers:"block",
      reducedMotion: name === "phone" ? "reduce" : "no-preference",
    });
    page.setDefaultTimeout(10000);
    page.on("pageerror", error => errors.push(error.message));
    await page.context().route("**/*", async route => {
      try { await routeRequest(route, name); }
      catch (error) { console.error(error); errors.push(error.message); await route.abort(); }
    });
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
  const quiet = desktop.waitForResponse(r => r.url() === api + "?plot=" + params.get("plot") && r.status() === 304);
  await refresh(desktop);
  await quiet;
  assert.ok(unchanged > 0);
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
  assert.equal(writers.size, 2);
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
  try { await play(browser, engine); }
  finally { await browser.close(); }
}
