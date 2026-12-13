// Usage after staging: node --experimental-transform-types test/party-browser.mjs [--iroh]
// Oracle: the staged Roc guest and host agree on visible hall state after
// orders, time, eviction and cold resume. Never touch a public world.
// Default: four tabs, no external network. PARTY_BROWSER selects chromium,
// firefox or webkit. --iroh: two independent profiles (four if PARTY_FULL=1),
// real staged Iroh workers and relays. No simulated transport or fallback.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { chromium, firefox, webkit } from "playwright-core";
import { starterResponse } from "../src/starter.ts";
import { relayHosts } from "../player/club/iroh-relays.mjs";

const internet = process.argv[2] === "--iroh";
if (process.argv.length !== (internet ? 3 : 2))
  throw new Error("Usage: node --experimental-transform-types test/party-browser.mjs [--iroh]");
const channel = internet ? "iroh" : "local";
const problems = [];
const assets = [];
const mime = {html:"text/html", css:"text/css", js:"text/javascript", mjs:"text/javascript",
  wasm:"application/wasm", json:"application/json"};

// Preserve deployed MIME types and CSP, including the separate worker policy.
// There is no API backend. Even a failed API call is a test failure.
const server = createServer(async (req, res) => {
  const path = new URL(req.url, "http://localhost").pathname;
  if (path === "/favicon.ico") return res.writeHead(204).end();
  const file = path.endsWith("/") ? path + "index.html" : path;
  if (req.method !== "GET" || !/^\/try\/(?:[a-z0-9_-]+\/)*[a-z0-9_-]+\.(?:html|css|m?js|wasm|json)$/.test(file)) {
    problems.push("Unexpected private game request " + path);
    return res.writeHead(404).end();
  }
  assets.push(file);
  try {
    const result = await starterResponse(new Request("http://localhost" + path), {
      fetch: async () => new Response(await readFile("built" + file),
        {headers: {"content-type": mime[file.split(".").at(-1)]}}),
    });
    res.writeHead(result.status, Object.fromEntries(result.headers));
    res.end(Buffer.from(await result.arrayBuffer()));
  } catch {
    problems.push("Missing staged asset " + file);
    res.writeHead(404).end();
  }
});

let browser, origin;
const workers = [];
async function profile() {
  const context = await browser.newContext({viewport:{width:360, height:820}, hasTouch:true,
    reducedMotion:"reduce", serviceWorkers:"block"});
  context.setDefaultTimeout(internet ? 55000 : 15000);
  await context.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin === origin && url.pathname !== "/try/realms/api") return route.continue();
    if (internet && url.protocol === "https:" && relayHosts.includes(url.host) &&
        url.pathname === "/ping") return route.continue();
    problems.push("Blocked request " + url.pathname);
    return route.abort();
  });
  context.on("page", page => {
    page.on("pageerror", err => problems.push(err.name + " in browser"));
    page.on("worker", worker => {
      const {pathname} = new URL(worker.url());
      if (pathname === "/try/player/club/iroh-worker.mjs") workers.push(page);
    });
  });
  return context;
}

const hasText = (page, selector, text) => page.waitForFunction(
  ([selector,text]) => document.querySelector(selector)?.textContent.includes(text), [selector,text]);
const day = (page, value) => page.waitForFunction(n =>
  document.querySelector("#day")?.textContent === "Day " + n, value);
const fits = async page => assert.ok(await page.evaluate(() =>
  document.documentElement.scrollWidth <= innerWidth), "party UI overflows a 360px screen");
async function ready(page, seat) {
  await page.locator('body[data-state="ready"][data-seat="' + seat + '"]').waitFor();
  await page.locator("#orders").waitFor();
  assert.equal(await page.textContent("#count"), "512/512");
  assert.equal(await page.locator("#site option").count(), 512);
  await fits(page);
}
async function inspect(page, seat) {
  await page.selectOption("#site", String(seat));
  return page.evaluate(() => ["day","count","location","stats","state","affiliation","beacon","code","workers"]
    .map(id => document.getElementById(id).textContent));
}

const previous = new Set();
async function join(host, guests, seat, count, previousPage) {
  await host.selectOption("#guestSeat", String(seat));
  await host.selectOption("#channel", channel);
  await host.click("#inviteFriend");
  await host.waitForFunction(seen => {
    const value = document.querySelector("#inviteURL")?.value;
    return value?.includes("#") && !seen.includes(value);
  }, [...previous]);
  const link = await host.inputValue("#inviteURL");
  previous.add(link);
  const url = new URL(link);
  assert.ok(url.origin === origin && url.pathname === "/try/realms/" &&
    url.searchParams.has("party") && url.hash.includes(internet ? "i1." : "l1."),
    "Expected private invitation with the selected transport in the fragment");
  await fits(host);
  const guest = previousPage ?? await guests.newPage();
  const before = workers.filter(page => page === guest).length;
  await guest.goto(link);
  await guest.locator("#enterParty").waitFor();
  assert.equal(await guest.isVisible("#orders"), false);
  assert.equal(workers.filter(page => page === guest).length, before, "Opening a link must not join or contact Iroh");
  await guest.click("#enterParty");
  await ready(guest, seat);
  await hasText(host,"#partyPeers",count + "/3 connected");
  await guest.waitForFunction(n =>
    document.querySelectorAll('#partyRoster [data-online="true"]').length === n, count + 1);
  if (internet) assert.ok(workers.includes(host) && workers.includes(guest),
    "Both isolated contexts must run an Iroh worker");
  return guest;
}

async function setStyle(page, style) {
  const button = '#styles [data-style="' + style + '"]';
  await page.click(button);
  await page.locator(button + '[aria-pressed=true]').waitFor();
}

async function journey(host, guests) {
  const first = "#journeys [data-journey='1']";
  await host.click(first);
  const target = await host.locator("#journeyPreview").evaluate(el => [el.dataset.x, el.dataset.y]);
  assert.ok(target.every(s => /^\d+$/.test(s) && Number(s) < 4096));
  const route = await host.textContent("#route");
  await host.click("#journeyPreview");
  assert.deepEqual([await host.inputValue("#x"),await host.inputValue("#y")],target);
  assert.equal(await host.textContent("#route"), route, "Preview must not issue a move");
  await host.click("#move button");
  await hasText(host, "#route", target.join(", "));
  await host.click("#nextDay");
  await Promise.all([host,...guests].map(page => day(page,1)));
  await host.click("#banner");
  await host.selectOption("#signal","3");
  await host.click("#sendSignal");
  await hasText(host, "#signalNow", "Rally here");
  await host.click("#heraldry [data-close]");
  await host.locator(first + '[data-complete="true"]').waitFor();
  const rallied = await inspect(host,1);
  for (const page of guests) {
    await page.selectOption("#site","1");
    await hasText(page,"#beacon","Rally here");
    await page.locator(first + '[data-complete="true"]').waitFor();
    assert.deepEqual(await inspect(page,1), rallied);
  }
}

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
let phase = "lobby";
try {
  await new Promise((resolve,reject) => server.once("error", reject).listen(0, "127.0.0.1", resolve));
  origin = "http://127.0.0.1:" + server.address().port;
  const name = process.env.PARTY_BROWSER || "chromium";
  const engine = {chromium,firefox,webkit}[name];
  browser = await engine.launch({executablePath: name === "chromium" ? process.env.CHROME_BIN : undefined});
  const hosts = await profile();
  const guests = internet ? await profile() : hosts;
  const host = await hosts.newPage();
  await host.goto(origin + "/try/realms/?world=17&party=1");
  await host.selectOption("#partySize", "512");
  await host.click("#startParty");
  await ready(host,1);
  assert.equal(await host.getAttribute('a[href="./expedition.html"]', "target"), "_blank");
  await day(host,0);
  const back = new URL(await host.getAttribute("#publicRealm","href"),host.url());
  assert.ok(back.origin === origin && back.pathname === "/try/realms/" &&
    !back.searchParams.has("party") && !back.hash);
  assert.ok(!assets.some(path => path.endsWith("/iroh-web.wasm")) && !workers.length);
  const far = await inspect(host,512);
  phase = "invite and sync";
  const players = [await join(host,guests,2,1)];
  const full = !internet || process.env.PARTY_FULL === "1";
  if (full) {
    players.push(await join(host,internet ? await profile() : guests,3,2));
    players.push(await join(host,internet ? await profile() : guests,4,3));
  }
  const caughtUp = async () => {
    const seq = await host.getAttribute("body", "data-event");
    await Promise.all(players.map(p => p.waitForFunction(s => document.body.dataset.event === s, seq)));
  };
  await players[0].click('#partyRoster [data-seat="1"]');
  assert.equal(await players[0].inputValue("#site"), "1");
  assert.equal(await players[0].getAttribute("#follow","aria-pressed"), "true");
  for (const player of players) assert.deepEqual(await inspect(player,512),far);
  phase = "guest orders";
  await setStyle(players[0],"Keep");
  await host.selectOption("#site","2");
  await hasText(host,"#code","FMMGPJMF?FBJ");
  assert.equal(await host.inputValue("#plan"), "FMFMBJMGFMPJ", "Guest replaced the host's orders");
  if (full) {
    await caughtUp();
    await setStyle(players[1],"Works");
    await host.selectOption("#site","3");
    await hasText(host,"#code","FMVMBJMGFMPJ");
    await caughtUp();
    await players[2].selectOption("#link","1");
    await players[2].click("#setLink");
    for (const page of [host,...players]) {
      await page.selectOption("#site","3");
      await hasText(page,"#code","FMVMBJMGFMPJ");
      await page.selectOption("#site","4");
      await hasText(page,"#state","Link #1");
    }
  }
  phase = "journey";
  await journey(host, players);
  phase = "disconnect";
  await host.selectOption("#guestSeat","2");
  await host.click("#disconnectSeat");
  const left = players.shift();
  await left.locator("body[data-state=disconnected]").waitFor();
  assert.ok(!await left.isVisible("#move button") || await left.isDisabled("#move button"),
    "A disconnected player must not be able to issue orders");
  await hasText(host, "#partyPeers", players.length + "/3 connected");
  await host.click("#nextSeason");
  await Promise.all([host,...players].map(page => day(page,13)));
  assert.equal(await left.textContent("#day"), "Day 1");
  await hasText(host,'#partyRoster [data-seat="2"]', "Away");
  const after = await inspect(host,2);
  for (const page of players) assert.deepEqual(await inspect(page,2),after);
  const lastHall = await inspect(host,512);
  phase = "cold resume";
  for (const page of players) await page.close();
  await host.reload();
  await host.click("#resumeParty");
  await ready(host,1);
  assert.deepEqual(await inspect(host,2), after);
  assert.deepEqual(await inspect(host,512), lastHall);
  phase = "fresh invitation";
  const restored = await join(host,guests,2,1,left);
  assert.deepEqual(await inspect(restored,2), after);
  const style = await restored.inputValue("#plan") === "FMVMBJMGFMPJ" ? "Keep" : "Works";
  await setStyle(restored,style);
  await host.selectOption("#site","2");
  await hasText(host, "#code", await restored.inputValue("#plan"));
  await host.click("#nextDay");
  await Promise.all([host,restored].map(page => day(page,14)));
  assert.deepEqual(await inspect(restored,2), await inspect(host,2));
  assert.deepEqual(await inspect(restored,512), await inspect(host,512));
  await fits(restored);
  await fits(host);
  const modules = assets.filter(path => path.endsWith("/iroh-web.wasm")).length;
  if (internet) assert.ok(modules >= previous.size * 2, "Two Iroh endpoints must start for each invitation");
  else assert.equal(workers.length + modules, 0, "A local game should not start Iroh");
  assert.ok(assets.includes("/try/realms/realm.wasm"), "Realms guest did not load");
  assert.deepEqual(problems, []);
  console.log("PARTY verified", {channel, browser:name, profiles:internet ? (full ? 4 : 2) : 1, humanSeats:full ? 4 : 2,
    halls:512, day:14, privateInvites:previous.size, irohModules:modules, cloudCalls:0});
} catch (error) {
  // Playwright diagnostics can include invite URLs. Do not publish invite codes.
  const clean = String(error.message).replace(/(?:i1|l1)\.[a-z0-9-]+\.[a-z0-9.]+/gi, "<invite>");
  const tabs = [];
  for (const ctx of browser?.contexts() || []) {
    for (const page of ctx.pages()) {
      try {
        tabs.push(await page.evaluate(() => [
          document.body.dataset.state, document.body.dataset.seat, document.body.dataset.event,
          document.querySelector("#clock")?.textContent,
          document.querySelector("#partyStatus")?.textContent,
        ]));
      } catch { /* Page closed during a disconnect. */ }
    }
  }
  throw new Error("Party " + (process.env.PARTY_BROWSER || "chromium") + " " + channel + ", " +
    phase + ". " + clean + " " + JSON.stringify({problems,tabs}));
} finally {
  await browser?.close();
  server.close();
}
