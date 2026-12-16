// Usage after staging: node --experimental-transform-types test/vale-browser.mjs [--iroh]
// PARTY_BROWSER selects chromium (default), firefox or webkit.
// VALE_DEEP=1 plays through an encounter and a two-seat bazaar sale on either channel.
// VALE_STORY=1 also exercises a separate character on map 16, then cooperative
// building and private chat in the map 17 expedition. These flags can be combined.
// Oracles: walking changes tiles without changing inventories. The guide's
// starting route pays for a quest, a companion and the bridge to crystal.
// Gifts conserve timber across seats. Reloading preserves each separate save.
// Serve the release files under the real CSP. No public game requests.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { chromium, firefox, webkit } from "playwright-core";
import { starterResponse } from "../src/starter.ts";
import { relayHosts } from "../player/club/iroh-relays.mjs";

const internet = process.argv[2] === "--iroh";
const deep = process.env.VALE_DEEP === "1";
const story = process.env.VALE_STORY === "1";
if (process.argv.length !== (internet ? 3 : 2))
  throw new Error("Usage: node --experimental-transform-types test/vale-browser.mjs [--iroh]");
const name = process.env.PARTY_BROWSER ?? "chromium";
if (!["chromium", "firefox", "webkit"].includes(name))
  throw new Error("PARTY_BROWSER must be chromium, firefox or webkit");
const channel = internet ? "iroh" : "local";
const errors = [], workers = new Set();
let modules = 0, browser, origin, phase = "start";
const mime = {html:"text/html", css:"text/css", mjs:"text/javascript", js:"text/javascript",
  wasm:"application/wasm", json:"application/json", svg:"image/svg+xml", png:"image/png"};
const server = createServer(async (req, res) => {
  const path = new URL(req.url, "http://localhost").pathname;
  if (path === "/favicon.ico") return res.writeHead(204).end();
  const file = path.endsWith("/") ? path + "index.html" : path;
  if (req.method !== "GET" || !/^\/try\/(?:[a-z0-9_-]+\/)*[a-z0-9_-]+\.(?:html|css|m?js|wasm|json|svg|png)$/.test(file)) {
    errors.push("non-asset request");
    return res.writeHead(404).end();
  }
  if (file.endsWith("/iroh-web.wasm")) modules++;
  try {
    const response = await starterResponse(new Request("http://localhost" + req.url), {
      fetch: async () => new Response(await readFile("built" + file),
        {headers: {"content-type": mime[file.split(".").at(-1)]}}),
    });
    res.writeHead(response.status, Object.fromEntries(response.headers));
    res.end(Buffer.from(await response.arrayBuffer()));
  } catch {
    errors.push("missing " + file);
    res.writeHead(404).end();
  }
});

async function profile() {
  const context = await browser.newContext({viewport:{width:360,height:820}, hasTouch:true,
    serviceWorkers:"block", reducedMotion:"reduce"});
  context.setDefaultTimeout(internet ? 55000 : 15000);
  await context.route("**/*", route => {
    const url = new URL(route.request().url());
    if (url.origin === origin && url.pathname !== "/try/realms/api") return route.continue();
    if (internet && url.protocol === "https:" && relayHosts.includes(url.host) &&
        url.pathname === "/ping") return route.continue();
    errors.push("unexpected network access");
    return route.abort();
  });
  context.on("page", page => {
    page.on("pageerror", e => errors.push(e.name));
    page.on("worker", worker => {
      if (new URL(worker.url()).pathname === "/try/player/club/iroh-worker.mjs") workers.add(page);
    });
  });
  return context;
}

const rev = (page, n) => page.locator('#valeGame[data-rev="' + n + '"][data-wood]:visible').waitFor();
const wood = async page => {
  const count = await page.getAttribute("#valeGame", "data-wood");
  assert.match(count ?? "", /^\d+$/);
  return Number(count);
};
async function crowns(page) {
  const stat = page.locator("#valeGame .v-stats > div").filter({hasText:"Crowns"});
  const count = await stat.locator("strong").innerText();
  assert.match(count, /^\d+$/);
  return Number(count);
}
const fits = async page => assert.ok(await page.evaluate(() =>
  document.documentElement.scrollWidth <= innerWidth), "overflow at 360px");
const press = (page, selector) => page.locator("#valeGame " + selector + ":visible").first().tap();
const tab = (page, id) => press(page, '[data-tab="' + id + '"]');
async function visit(page, id, order, atlas = true) {
  if (atlas) await tab(page, "atlas");
  await press(page, (atlas ? "#valeAtlas " : "") + '[data-visit="' + id + '"]');
  await press(page, '#valeObject [data-cmd="' + order + '"]');
}
async function travel(page) {
  const map = page.locator("#valeMap");
  await map.scrollIntoViewIfNeeded();
  await page.waitForFunction(() => {
    const canvas = document.querySelector("#valeMap");
    if (!canvas?.dataset.x || !canvas.dataset.y || canvas.width < 160 || canvas.height < 120) return false;
    const {data} = canvas.getContext("2d").getImageData(0,0,canvas.width,canvas.height);
    const colors = new Set();
    for (let i = 0; i < data.length; i += 4 * 7) {
      if (data[i+3]) colors.add(data[i]*65536 + data[i+1]*256 + data[i+2]);
      if (colors.size >= 32) return true;
    }
    return false;
  });
  const x = async () => Number(await map.getAttribute("data-x"));
  const start = await x();
  await map.focus();
  await page.keyboard.down("d");
  try {
    await page.waitForFunction(start => Number(document.querySelector("#valeMap").dataset.x) > start, start);
  } finally { await page.keyboard.up("d"); }
  const left = page.locator('#valeGame [data-step="left"]:visible').first();
  await left.hover();
  const east = await x();
  await page.mouse.down();
  try {
    await page.waitForFunction(east => Number(document.querySelector("#valeMap").dataset.x) < east, east);
  } finally { await page.mouse.up(); }
  assert.equal(await page.getAttribute("#valeGame", "data-rev"), "0");
}

const mill = '#valeObject [data-plot="plot1"][data-level="1"][data-type="mill"][data-trim="jade"]';
async function steer(page) {
  phase = "drag steering and release";
  const map = page.locator("#valeMap");
  await map.scrollIntoViewIfNeeded();
  const rect = await map.boundingBox();
  assert.ok(rect && rect.width >= 160);
  const xy = () => map.evaluate(el => [Number(el.dataset.x),Number(el.dataset.y)]);
  const [x,y] = await xy();
  const cx = rect.x + rect.width/2, cy = rect.y + rect.height/2;
  await page.mouse.move(cx,cy);
  await page.mouse.down();
  try {
    await page.mouse.move(cx+60,cy,{steps:4});
    await page.waitForFunction(x => Number(document.querySelector("#valeMap").dataset.x)>x,x);
  } finally { await page.mouse.up(); }
  // One tile may already be in flight. After that, releasing the stick
  // must neither keep walking nor dispatch an extra tap-to-walk route.
  const [released] = await xy();
  await page.waitForTimeout(350);
  const [resting, row] = await xy();
  assert.ok(resting>=released && resting<=released+1 && row===y);
  await page.waitForTimeout(400);
  assert.deepEqual(await xy(),[resting,row]);
  assert.ok(await page.isHidden("#valeObject"));
  phase = "run toggle";
  assert.equal(await page.getAttribute("#vRun","aria-pressed"),"false");
  for (const state of ["true","false"]) {
    await press(page,"#vRun");
    assert.equal(await page.getAttribute("#vRun","aria-pressed"),state);
  }
  assert.equal(await page.getAttribute("#valeGame","data-rev"),"0");
}

async function storyRoute(page) {
  phase = "fresh character";
  await page.goto(origin + "/try/realms/?world=16&vale=1");
  await rev(page,0);
  await steer(page);
  phase = "coat preview and save";
  await tab(page,"style");
  const portrait = () => page.locator("#vPortrait").evaluate(el => el.toDataURL());
  const plain = await portrait();
  await press(page,'[data-look="coat"][data-pick="1"]');
  await page.locator('#vPortrait[data-look-code="216"]').waitFor();
  const changed = await portrait();
  assert.ok(plain!==changed,"choosing a coat should redraw the character");
  assert.equal(await page.getAttribute("#valeGame","data-rev"),"0");
  await press(page,'#vApplyLook[data-cmd="dress 216"]');
  let changes = 1;
  await rev(page,changes);
  assert.equal(await page.getAttribute("#valeGame","data-look"),"216");
  await fits(page);
  for (const [id,cmd] of [
    ["mira","reply mira 1"], ["wood2","gather wood2"], ["herb2","gather herb2"],
    ["mira","reply mira 3"], ["mira","errand mira"], ["mira","bring mira herb"],
    ["stone1","gather stone1"], ["plot1","plan plot1 mill"], ["plot1","supply plot1 wood"],
    ["plot1","supply plot1 stone"], ["plot1","trim plot1 jade"],
  ]) {
    phase = "personal story " + cmd;
    await visit(page,id,cmd);
    await rev(page,++changes);
    await fits(page);
  }
  await page.locator(mill).waitFor();
  phase = "cold character reload";
  await page.reload();
  await rev(page,changes);
  assert.equal(await page.getAttribute("#valeGame","data-look"),"216");
  await tab(page,"style");
  await page.locator('[data-look="coat"][data-pick="1"][aria-pressed="true"]').waitFor();
  await page.locator('#vPortrait[data-look-code="216"]').waitFor();
  assert.ok(await portrait()===changed,"restored portrait should match the saved preview");
  assert.ok(await page.isDisabled("#vApplyLook"));
  phase = "restored friendship";
  await tab(page,"atlas");
  await press(page,'#valeAtlas [data-visit="mira"]');
  await page.locator('#valeObject [aria-label="4 of 5 hearts"]').waitFor();
  assert.match(await page.innerText("#valeObject"),/mint each dawn/);
  assert.equal(await page.locator('#valeObject [data-cmd="bring mira herb"]').count(),0);
  phase = "restored mill";
  await tab(page,"atlas");
  await press(page,'#valeAtlas [data-visit="plot1"]');
  await page.locator(mill).waitFor();
  assert.ok(await page.isDisabled('#valeObject [data-cmd="trim plot1 jade"]'));
  await fits(page);
  phase = "daily mill exchange";
  const logs = await wood(page);
  await press(page,'#valeObject [data-cmd="tend plot1"]');
  await rev(page,++changes);
  assert.equal(await wood(page),logs+2);
  assert.ok(await page.isDisabled('#valeObject [data-cmd="tend plot1"]'));
  return changes;
}

const lines = ['<em data-check="vale">A mill for two</em>', "The river runs clear 🌱"];
async function partyStory(host,guest,both,savedRevision) {
  const timber = await wood(host), gift = await wood(guest);
  for (const [page,id,cmd] of [
    [host,"wood2","gather wood2"], [host,"stone1","gather stone1"],
    [host,"plot1","plan plot1 mill"], [guest,"plot1","supply plot1 wood"],
    [host,"plot1","supply plot1 stone"], [host,"plot1","trim plot1 jade"],
  ]) {
    phase = "cooperative " + cmd;
    await visit(page,id,cmd);
    await both(++savedRevision);
  }
  // Both explorers see the new mill even though only its owner chose the trim.
  for (const page of [host,guest]) await page.locator(mill).waitFor();
  assert.equal(await guest.locator('#valeObject [data-cmd^="trim plot1 "]').count(),0);
  assert.equal(await wood(host),timber+1);
  assert.equal(await wood(guest),gift-1);
  phase = "private town chat";
  const pair = [host,guest];
  for (const page of pair) await tab(page,"people");
  for (const [i,line] of lines.entries()) {
    await pair[i].fill("#vChatInput",line);
    await press(pair[i],"#vChatSend");
    for (const page of pair) {
      await page.locator("#vChatLog").filter({hasText:line}).waitFor();
      assert.equal(await page.locator('#vChatLog [data-check="vale"]').count(),0);
    }
  }
  phase = "live presence and independent chat";
  for (const page of pair) {
    await page.locator('#valeGame[data-live="1"], #valeMap[data-live="1"]').first().waitFor();
    assert.equal(await page.getAttribute("#valeGame","data-rev"),String(savedRevision));
    await fits(page);
  }
  return savedRevision;
}

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
try {
  await new Promise((resolve,reject) => server.once("error", reject).listen(0, "127.0.0.1", resolve));
  origin = "http://127.0.0.1:" + server.address().port;
  browser = await ({chromium,firefox,webkit})[name].launch(
    name === "chromium" ? {executablePath:process.env.CHROME_BIN} : {});
  const hosts = await profile();
  const host = await hosts.newPage();
  const base = origin + "/try/realms/?world=17";
  const storyRev = story ? await storyRoute(host) : 0;
  phase = "solo map and movement";
  await host.goto(base + "&vale=1");
  await rev(host,0);
  await fits(host);
  await travel(host);
  phase = "first quest";
  await visit(host,"mira","talk mira",false);
  await rev(host,1);
  const initial = await wood(host);
  phase = "gather and inspect bag";
  await visit(host,"wood1","gather wood1");
  await rev(host,2);
  const solo = await wood(host);
  assert.equal(solo,initial+2);
  await tab(host,"bag");
  const item = host.locator('#valeGame [data-item="wood"]:visible').first();
  await item.waitFor();
  assert.ok((await item.textContent()).includes(String(solo)), "bag must display the saved count");
  await fits(host);
  phase = "cold solo reload";
  await host.reload();
  await rev(host,2);
  assert.equal(await wood(host),solo);
  // Play through a second loop with no injected saves, inventory or teleports.
  // One mint patch yields two. Repairing the den and feeding the fox use one each.
  let soloRev = 2;
  if (!internet || deep) {
    const doTask = async (id, cmd) => {
      phase = "solo " + cmd;
      await visit(host,id,cmd);
      await rev(host,++soloRev);
    };
    await doTask("herb1","gather herb1");
    await doTask("mira","talk mira");
    assert.equal(await wood(host),solo-2);
    await doTask("fox","bond fox");
    for (const id of ["wood2","wood3","stone1"]) await doTask(id,"gather " + id);
    const timber = await wood(host);
    if (deep) {
      await tab(host,"town");
      await press(host,'[data-track="bridge"]');
      await host.locator('#valeGoal [data-visit="bridge"]').waitFor();
      assert.match(await host.innerText("#valeGoal"),/tier 1/);
    }
    await doTask("bridge","build bridge");
    if (deep) {
      assert.match(await host.innerText("#valeGoal"),/tier 2/);
      await tab(host,"town");
      await press(host,'[data-track="bridge"]');
      assert.match(await host.innerText("#valeGoal"),/Workshop/);
    }
    assert.equal(await wood(host),timber-4);
    await doTask("crystal1","gather crystal1");
    if (deep) {
      const purse = await crowns(host);
      await doTask("slime","face slime");
      const burst = host.locator('#valeObject [data-cmd="move burst"]');
      assert.ok(await burst.isDisabled());
      phase = "counter the pounce";
      await press(host,'#valeObject [data-cmd="move brace"]');
      await rev(host,++soloRev);
      assert.ok(await burst.isEnabled());
      assert.match(await host.innerText("#valeObject h3"),/\b3 HP\b/);
      phase = "strike and collect rewards";
      await press(host,'#valeObject [data-cmd="move strike"]');
      await rev(host,++soloRev);
      assert.equal(await burst.count(),0);
      assert.equal(await crowns(host),purse+4);
      await tab(host,"bag");
      assert.equal(await host.innerText('#vPanel [data-item="spark"] strong'),"1");
    }
    await fits(host);
  }
  const savedWood = await wood(host);
  assert.equal(modules + workers.size,0);

  phase = "expedition invitation";
  await host.goto(base + "&party=1");
  await host.selectOption("#partySize","16");
  await host.tap("#startParty");
  await host.locator('body[data-state="ready"][data-seat="1"]').waitFor();
  await host.selectOption("#guestSeat","2");
  await host.selectOption("#channel",channel);
  await host.tap("#inviteFriend");
  await host.waitForFunction(() => !!document.querySelector("#inviteURL")?.value);
  const invite = new URL(await host.inputValue("#inviteURL"));
  assert.ok(invite.origin === origin && invite.pathname === "/try/realms/" &&
    invite.searchParams.get("party") === "1" && invite.hash.startsWith("#invite=" + (internet ? "i1." : "l1.")));
  const guests = internet ? await profile() : hosts;
  const guest = await guests.newPage();
  await guest.goto(invite.href);
  await guest.locator("#enterParty").waitFor();
  assert.ok(!workers.has(guest), "a guest must join explicitly");
  await guest.tap("#enterParty");
  await guest.locator('body[data-state="ready"][data-seat="2"]').waitFor();
  await host.waitForFunction(() => document.querySelector("#partyPeers")?.textContent.includes("1/3 connected"));
  if (internet) assert.ok(workers.has(host) && workers.has(guest) && modules >= 2);
  else assert.equal(modules + workers.size,0);

  phase = "open shared town";
  const both = async n => Promise.all([rev(host,n), rev(guest,n)]);
  await host.tap("#enterVale");
  await guest.tap("#enterVale");
  await both(0);
  phase = "host and guest quests";
  await visit(host,"mira","talk mira");
  await both(1);
  await visit(guest,"mira","talk mira");
  await both(2);
  phase = "shared gathering";
  const guestStart = await wood(guest);
  await visit(host,"wood1","gather wood1");
  await both(3);
  const beforeGift = await wood(host);
  assert.ok(beforeGift > 0);
  assert.equal(await wood(guest),guestStart);
  phase = "gift to guest";
  await tab(host,"people");
  await fits(host);
  await press(host,'[data-cmd="gift 2 wood"]');
  await both(4);
  assert.equal(await wood(host),beforeGift-1);
  assert.equal(await wood(guest),guestStart+1);
  await fits(guest);
  let savedRevision = 4;
  if (deep) {
    // The guest uses the gift and their own harvest to open the town's stalls.
    for (const id of ["wood1","stone1"]) {
      phase = "guest gathers " + id;
      await visit(guest,id,"gather " + id);
      await both(++savedRevision);
    }
    phase = "guest builds bazaar";
    const guestPurse = await crowns(guest);
    await visit(guest,"market","build market");
    await both(++savedRevision);
    assert.equal(await wood(guest),guestStart);
    assert.equal(await crowns(guest),guestPurse-4);
    phase = "seller posts timber for one crown";
    const sellerPurse = await crowns(host);
    await tab(host,"atlas");
    await press(host,'#valeAtlas [data-visit="market"]');
    await host.selectOption("#vLot","wood");
    await host.fill("#vPrice","1");
    await press(host,"#vList");
    await both(++savedRevision);
    const lot = savedRevision;
    const recover = host.locator('#valeObject [data-cmd="cancel ' + lot + '"]');
    await recover.waitFor();
    assert.equal(await wood(host),beforeGift-2);
    assert.equal(await crowns(host),sellerPurse);
    assert.equal(await wood(guest),guestStart);
    phase = "guest buys listed timber";
    await visit(guest,"market","take " + lot);
    await both(++savedRevision);
    assert.equal(await recover.count(),0);
    assert.equal(await guest.locator('#valeObject [data-cmd^="take "]').count(),0);
    assert.equal(await wood(host),beforeGift-2);
    assert.equal(await wood(guest),guestStart+1);
    assert.equal(await crowns(host),sellerPurse+1);
    assert.equal(await crowns(guest),guestPurse-5);
    await fits(host);
    await fits(guest);
  }
  if (story) savedRevision = await partyStory(host,guest,both,savedRevision);
  const hostWood = await wood(host);
  const hostCrowns = deep ? await crowns(host) : null;
  phase = "cold town reload";
  await guest.close();
  await host.reload();
  await host.tap("#resumeParty");
  await host.locator('body[data-state="ready"][data-seat="1"]').waitFor();
  await host.tap("#enterVale");
  await rev(host,savedRevision);
  assert.equal(await wood(host),hostWood);
  if (deep) assert.equal(await crowns(host),hostCrowns);
  phase = "solo save isolation";
  await host.goto(base + "&vale=1");
  await rev(host,soloRev);
  assert.equal(await wood(host),savedWood);
  if (story) {
    await tab(host,"people");
    for (const line of lines) assert.ok(!(await host.textContent("#valeGame")).includes(line));
    assert.equal(await host.locator("#vChatInput").count(),0);
  }
  assert.deepEqual(errors,[]);
  console.log("VALE verified", {browser:name, channel, width:360, seats:2, modules,
    soloRev, transferred:1, savedRevision, deep, storyRev, cloudCalls:0});
} catch (error) {
  // Do not print Playwright call logs, raw invite URLs or peer identifiers.
  const tabs = [];
  for (const ctx of browser?.contexts() ?? []) {
    for (const page of ctx.pages()) {
      try {
        tabs.push(await page.evaluate(() => {
          const game = document.querySelector("#valeGame");
          const map = document.querySelector("#valeMap");
          return {state:document.body.dataset.state, seat:document.body.dataset.seat,
            rev:game?.dataset.rev, wood:game?.dataset.wood, x:map?.dataset.x, y:map?.dataset.y,
            commands:Array.from(document.querySelectorAll("#valeGame [data-cmd]"))
              .filter(el => el.getClientRects().length).map(el => el.dataset.cmd).slice(0,10)};
        }));
      } catch { /* A closed tab cannot contribute diagnostics. */ }
    }
  }
  const counts = error instanceof assert.AssertionError && typeof error.actual === "number" &&
    typeof error.expected === "number" ? {actual:error.actual, expected:error.expected} : undefined;
  throw new Error("Vale " + name + " " + channel + " failed during " + phase + " " +
    JSON.stringify({failure:error.name,counts,modules,errors,tabs}));
} finally {
  await browser?.close();
  server.close();
}
