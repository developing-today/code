// After build-starter.sh, run in the same disposable Fleet browser shell
// as public-browser.mjs. Exercise real session handling and the released Wasm.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { execFileSync } from "node:child_process";
import { releaseHost } from "./staged-launchpad-worker.mjs";
import { chromium } from "playwright-core";
import { playHollow } from "./hollow-play.mjs";

if (process.argv.length !== 2) throw new Error("Usage: node test/realms-browser.mjs");
const candidateSha = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
if (!/^[0-9a-f]{40}$/.test(candidateSha)) throw new Error("could not identify the full candidate commit SHA");
if (process.env.ID_CANDIDATE_SHA && process.env.ID_CANDIDATE_SHA !== candidateSha) {
  throw new Error(`ID_CANDIDATE_SHA ${process.env.ID_CANDIDATE_SHA} does not match checkout ${candidateSha}`);
}
const packaged = JSON.parse(await readFile("src/packaged.json", "utf8"));
const coveredApps = packaged.filter(app => app.id === "loomdeep");
assert.equal(coveredApps.length, 1, "Loomdeep must occur exactly once in the candidate packaged catalog");
assert.equal(coveredApps[0].title, "Loomdeep");
const expectedApps = ["loomdeep"];
assert.deepEqual(coveredApps.map(app => app.id), expectedApps, "behavior coverage set must match its declared denominator");
const require = createRequire(import.meta.url);
const { Miniflare, convertV4MiniflareOptions } = createRequire(require.resolve("wrangler"))("miniflare");
const origin = "https://id.test";
const home = origin + "/try/realms/?world=3";
const types = {
  html: "text/html", js: "text/javascript", mjs: "text/javascript",
  css: "text/css", svg: "image/svg+xml", wasm: "application/wasm", json: "application/json",
};
async function assets(req) {
  let path = new URL(req.url).pathname;
  if (path.endsWith("/")) path += "index.html";
  if (!path.startsWith("/try/")) return new Response(null, {status: 404});
  const type = types[path.split(".").pop()] ?? "application/octet-stream";
  try {
    return new Response(await readFile("built" + path), {headers: {"content-type": type}});
  } catch (error) {
    if (error.code === "ENOENT") return new Response(null, {status: 404});
    throw error;
  }
}
// Model elapsed time in this isolated capacity test. The production Worker,
// admission policy, per-user key exchange, signature checks and stored limits
// are unchanged. Only this test process can advance the fixture clock.
const host = await releaseHost(candidateSha);
let elapsedMs = 0;
const startOfMinute = Math.floor(Date.now() / 60000) * 60000;
let enrolling = true;
host.modules.unshift({
  type: "ESModule", path: "realms-clock.mjs",
  contents: `
    import worker from "./release.mjs";
    export * from "./release.mjs";
    const wallNow = Date.now.bind(Date);
    let epoch = null;
    Date.now = () => epoch ?? wallNow();
    export default {
      ...worker,
      async fetch(request, env, ctx) {
        if (new URL(request.url).pathname === "/try/store/auth") {
          const sample = await env.TEST_CLOCK.fetch("https://clock.invalid/");
          epoch = await sample.json();
        }
        return worker.fetch(request, env, ctx);
      },
    };
  `,
});
const options = {
  host: "127.0.0.1", port: 0, https: true, cf: {},
  workers: [{
    name: "launchpad",
    ...host,
    compatibilityDate: "2026-10-01",
    compatibilityFlags: ["nodejs_compat"],
    serviceBindings: {
      STARTER: assets,
      TEST_CLOCK: () => Response.json(enrolling ? startOfMinute + elapsedMs : null),
    },
    d1Databases: {GRAPH:"demo-test"},
    r2Buckets: {GRAPH_BLOBS:"public-test", PACKAGES: "launchpad-test-packages"},
  }],
};

async function ok(pending) {
  const response = await pending;
  if (!response.ok) assert.fail(response.status + " " + await response.text());
  return response;
}

async function signIn(mf) {
  const auth = command => ok(mf.dispatchFetch(origin + "/try/store/auth", {
    method: "POST", body: JSON.stringify(command), headers: { origin, "content-type": "application/json" },
  }));
  const { ticket, options } = await (await auth({ op: "key" })).json();
  const keys = await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);
  const id = Buffer.from(await crypto.subtle.exportKey("raw", keys.publicKey)).toString("hex");
  const signature = Buffer.from(await crypto.subtle.sign(
    "Ed25519", keys.privateKey, Buffer.from(options.challenge),
  )).toString("hex");
  const session = await auth({ op: "finish", ticket, response: { id, signature } });
  return { actor: "u-" + id, cookie: session.headers.get("set-cookie").split(";")[0] };
}

async function verify(mf) {
  const url = origin + "/try/realms/api?world=8";
  const order = (cookie, command = "join", version = 0, extra = {}, from = origin) =>
    mf.dispatchFetch(url, {method: "POST", headers: {origin: from, cookie, "content-type":"application/json"},
      body: JSON.stringify({command, version, ...extra})});
  const read = async (target, cookie) => (await ok(mf.dispatchFetch(target, {headers: cookie ? {cookie} : {}}))).json();
  const first = await signIn(mf);
  const check = (cookie, tag) => mf.dispatchFetch(url, {
    headers: { ...(cookie ? {cookie} : {}), "if-none-match": tag },
  });
  const guest = await ok(mf.dispatchFetch(url));
  const oldTag = guest.headers.get("etag");
  assert.ok(oldTag);
  assert.equal((await check("", oldTag)).status, 304);
  assert.equal((await check(first.cookie, oldTag)).status, 200);
  assert.equal((await order("")).status, 401);
  assert.equal((await order(first.cookie, "day")).status, 400);
  assert.equal((await order(first.cookie, "join", 0, {me: 3})).status, 400);
  assert.equal((await order(first.cookie, "join", 0, {}, "https://other.test")).status, 403);
  assert.equal((await mf.dispatchFetch(url + "0")).status, 400);
  assert.equal((await read(url)).sites.length, 0);
  const users = [first];
  const base = 2 ** 46;
  const capacity = 512;
  const windowSize = 8;
  while (users.length < capacity) {
    const room = windowSize - (users.length % windowSize);
    users.push(...await Promise.all(
      Array.from({length: Math.min(room, capacity-users.length)}, () => signIn(mf))));
    if (users.length === windowSize) {
      const refused = await mf.dispatchFetch(origin + "/try/store/auth", {
        method: "POST", headers: { origin, "content-type": "application/json" },
        body: JSON.stringify({ op: "key" }),
      });
      assert.equal(refused.status, 429, "ninth challenge in one admission window must be refused");
      assert.match((await refused.json()).error, /Sign-in is busy/);
    }
    elapsedMs += 180001;
  }
  assert.equal(new Set(users.map(user => user.actor)).size, capacity);
  console.log("Verified eight accepted challenges and ninth refusal before advancing test time");
  const join = async user => (await ok(order(user.cookie))).json();
  const seats = [];
  for (let i = 0; i < capacity; i += 16) {
    seats.push(...await Promise.all(users.slice(i, i + 16).map(async u => (await join(u)).me)));
  }
  assert.equal(new Set(seats).size, capacity);
  assert.equal((await join(first)).me, seats[0]);
  assert.equal((await order((await signIn(mf)).cookie)).status, 409);
  const races = await Promise.all(["go 1 2","go 3 4"].map(k => order(first.cookie, k, base + seats[0])));
  assert.deepEqual(races.map(r=>r.status).sort(), [200,409]);
  // Bound retained frames independently of roster size.
  for (let i = 1; i < capacity; i += 16) {
    await Promise.all(users.slice(i,i+16).map(async (u,j) => {
      const seat = seats[i+j];
      const v = await (await ok(order(u.cookie, "go " + (i+j) + " 43", base + seat))).json();
      assert.equal(v.me, seat);
      assert.equal(v.version, base + seat + capacity);
    }));
  }
  const commit = async (i, key, changes) => {
    const data = await (await ok(order(users[i].cookie, key, base + seats[i] + changes*capacity))).json();
    assert.equal(data.version, base + seats[i] + (changes+1)*capacity);
  };
  const team = [0,1,2,3,4,5];
  await Promise.all(team.map(i => commit(i,"guild 2",1)));
  await Promise.all(team.map(i => commit(i,"pledge",2)));
  assert.equal((await order(first.cookie,"pledge",base+seats[0]+3*capacity)).status,422);
  assert.equal((await order(first.cookie,"guild 1",base+seats[0]+3*capacity)).status,422);
  assert.equal((await order(first.cookie,"crest 64",base+seats[0]+3*capacity)).status,400);
  const beforeSignal = (await ok(mf.dispatchFetch(url))).headers.get("etag");
  await commit(0,"crest 63",3);
  await commit(0,"signal 3",4);
  const changed = await check("", beforeSignal);
  assert.equal(changed.status, 200);
  await changed.arrayBuffer();
  const publicView = await read(url);
  assert.equal(publicView.me, 0);
  assert.equal(publicView.signedIn, false);
  assert.equal(publicView.sites.length, capacity);
  assert.equal(publicView.guilds[1].level, 1);
  assert.equal(publicView.guilds[1].total, 6);
  assert.ok(team.every(i => publicView.sites[seats[i]-1].pledges === 1 && publicView.sites[seats[i]-1].ore === 8));
  assert.equal(publicView.sites[seats[0]-1].crest, 63);
  assert.equal(publicView.sites[seats[0]-1].signal, 3);
  const tag = changed.headers.get("etag");
  assert.ok(tag);
  assert.equal((await check("", tag)).status, 304);
  assert.equal((await check(first.cookie, tag)).status, 200);
  assert.equal((await check("", oldTag)).status, 200);
  const privateTag = (await ok(mf.dispatchFetch(url, {headers: {cookie:first.cookie}}))).headers.get("etag");
  assert.ok(privateTag && !privateTag.includes(first.actor));
  assert.equal((await check(first.cookie, privateTag)).status, 304);
  assert.equal((await check(users[1].cookie, privateTag)).status, 200);
  assert.equal((await read(url.replace("8","64"))).world, 64);
  assert.equal((await read(url.replace("8","17"))).capacity, capacity);
  assert.equal((await mf.dispatchFetch(url.replace("8","65"))).status, 400);
  assert.ok(!JSON.stringify(publicView).includes(first.actor));
  assert.equal((await read(url.replace("8", "9"), first.cookie)).me, 0);
  assert.equal((await read(url, first.cookie)).me, seats[0]);
  console.log("REALM WORKER verified 512 signed-in owners, concurrent orders, guild delivery, signals, polling and isolated worlds");
}

// Oracle: a new guest reaches the first fork in three days without a
// keyboard. An uncommitted plan changes neither the save nor the day.
async function lantern(page) {
  const errors = [];
  page.on("pageerror", err => errors.push(err.message));
  page.setDefaultTimeout(12000);
  const fits = async () => assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  const job = key => page.click('[data-job="' + key + '"]');
  const attr = key => page.getAttribute("body","data-" + key);
  const ready = () => page.locator("body[data-state=ready]").waitFor();
  await page.setViewportSize({width:360,height:800});
  try {
    await page.goto(home);
    await ready();
    await page.click("#solo");
    await page.locator("#cavern").waitFor();
    await ready();
    await fits();
    assert.equal(await attr("day"), "0");
    assert.ok(await page.locator("#cavern").evaluate(canvas => {
      const data = canvas.getContext("2d").getImageData(0,0,canvas.width,canvas.height);
      return new Set(new Uint32Array(data.data.buffer)).size > 25;
    }));
    // A legacy browser save must start the same expedition and stay playable.
    await page.evaluate(() => {
      const key = "id.loomdeep.lantern.LT1";
      const saved = localStorage.getItem(key);
      if (!saved?.startsWith("LT2|")) throw Error("Missing new checkpoint");
      localStorage.setItem(key, saved.split("|").slice(0,-7).join("|").replace(/^LT2/,"LT1"));
    });
    await page.reload();
    await ready();
    await page.click("#village [data-site=mine]");
    await page.locator("#siteForecast").waitFor();
    await page.click("#jobPreview [data-close]");
    assert.equal(await attr("day"), "0");
    await page.click("#camp");
    await page.click("[data-coat='2']");
    await page.locator("[data-coat='2'][aria-pressed=true]").waitFor();
    await page.click("#campPanel [data-close]");
    await job("dig");
    assert.equal(await page.textContent("#prompt"), "Lantern moth");
    await job("share");
    await page.click("#undo");
    await job("take");
    await page.click("#journal");
    assert.match(await page.textContent("#collection"), /1 \/ 15/);
    await page.click("#book [data-close]");
    const persisted = () => page.evaluate(() => localStorage.getItem("id.loomdeep.lantern.LT1"));
    const checkpoint = await persisted();
    assert.match(checkpoint, /^LT2\|/);
    await page.click("#planner");
    await job("dig");
    await job("dig");
    assert.equal(await attr("day"), "1");
    assert.equal(await attr("preview"), "true");
    assert.equal(await persisted(), checkpoint);
    await page.click("#run");
    assert.equal(await attr("preview"), "false");
    assert.notEqual(await persisted(), checkpoint);
    assert.equal(await attr("day"), "3");
    await fits();
    await job("right");
    assert.equal(await attr("stage"), "2");
    await page.click("#camp");
    await page.click("[data-order=mica]");
    assert.equal(await attr("companion"), "2");
    await page.reload();
    await ready();
    assert.equal(await attr("stage"), "2");
    assert.equal(await attr("companion"), "2");
    await page.click("#camp");
    await page.locator("[data-coat='2'][aria-pressed=true]").waitFor();
    await page.click("#campPanel [data-close]");
    await page.click("#planner");
    await page.click("#auto");
    assert.ok(await page.isEnabled("#run"));
    await page.click("#planner");
    assert.equal(await attr("day"), "3");
    await page.click("#menu");
    const [download] = await Promise.all([page.waitForEvent("download"), page.click("#export")]);
    const path = await download.path();
    const backup = await readFile(path, "utf8");
    assert.match(backup, /^LT2\|/);
    await page.setInputFiles("#file", {name:"broken.txt",mimeType:"text/plain",buffer:Buffer.from("bad")});
    await page.locator("#file-status:not(:empty)").waitFor();
    assert.equal(await attr("stage"), "2");
    page.once("dialog", d => d.accept());
    await page.click("#reset");
    assert.equal(await attr("stage"), "1");
    await page.click("#menu");
    page.once("dialog", d => d.accept());
    await page.setInputFiles("#file", path);
    await page.locator("body[data-stage='2']").waitFor();
    await page.emulateMedia({reducedMotion:"reduce"});
    await page.setViewportSize({width:1280,height:900});
    await fits();
    await page.click("#village [data-site=mine]");
    await page.click("#sendJob");
    assert.equal(await attr("day"), "4");
    await page.click("#help");
    await page.locator("#rules[open]").waitFor();
    await page.keyboard.press("Escape");
    await page.goto(origin + "/try/player/?app=loomdeep");
    const step = page.locator(".ld-coach .ld-step");
    await step.waitFor();
    assert.equal(await step.textContent(), "First day");
    await step.click();
    assert.equal(await step.textContent(), "Next day");
    assert.match(await page.locator(".ld > .ld-top").first().textContent(), /Day 1/);
    // Direct play hides Midway. Follow the visible Options route back to
    // Lantern Trail and verify the expedition save survives the round trip.
    const tools = page.locator("#cabinet-tools");
    const trail = page.locator("#midway a[href='/try/realms/expedition.html']");
    assert.equal(await tools.getAttribute("aria-expanded"), "false");
    assert.equal(await trail.isVisible(), false);
    await tools.click();
    assert.equal(await tools.getAttribute("aria-expanded"), "true");
    await trail.click();
    await page.waitForURL(origin + "/try/realms/expedition.html");
    await ready();
    assert.equal(await attr("stage"), "2");
    // Continue a floor-36 save from the previous release. Each rank and
    // lighting a star are separate decisions and each can be undone.
    const legacy = checkpoint.split("|").slice(0,-7);
    legacy[0] = "LT1";
    const hall = legacy[1].split(",");
    hall.splice(8,5,12,20,20,36,0);
    legacy[1] = hall.join(",");
    legacy.splice(3,10,60,10,0,35,45,59,39,0,0,18);
    await page.click("#menu");
    page.once("dialog", d => d.accept());
    await page.setInputFiles("#file", {name:"camp.txt",mimeType:"text/plain",buffer:Buffer.from(legacy.join("|"))});
    await page.locator("body[data-stage='10']").waitFor();
    for (const key of ["garden","ward","forge","beacon"]) {
      await page.click("#camp");
      await page.click("[data-order=" + key + "]");
    }
    assert.equal(await attr("stars"),"1");
    assert.equal(await attr("day"),"60");
    await page.click("#undo");
    assert.equal(await attr("stars"),"0");
    await page.click("#camp");
    assert.equal(await page.locator("#beaconProgress").evaluate(p => p.value),3);
    await page.click("[data-order=beacon]");
    await page.reload();
    await ready();
    assert.equal(await attr("stars"),"1");
    assert.deepEqual(errors, []);
    console.log("TRAIL MOBILE verified guest, art, discovery, undo, planning, gate, file transfer, reload and classic coach");
  } catch (error) {
    console.error("TRAIL failure", page.url(), errors, await page.locator("#status,#prompt,#loading,#notice").allTextContents());
    throw error;
  } finally {
    await page.close();
  }
}

async function exercise(page, mf) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("WebAuthn.enable");
  await cdp.send("WebAuthn.addVirtualAuthenticator", {
    options: {
      protocol: "ctap2", transport: "internal",
      hasResidentKey: true, hasUserVerification: true, isUserVerified: true,
      automaticPresenceSimulation: true,
    },
  });
  const errors = [];
  page.setDefaultTimeout(20000);
  page.on("pageerror", err => errors.push(err.message));
  await page.setViewportSize({width: 360, height: 800});
  const fits = async () => assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  const ready = () => page.locator("body[data-state=ready]").waitFor();
  try {
    await page.goto(home);
    await ready();
    await fits();
    assert.equal(await page.innerText("#join"), "Sign in to join");
    await page.click("#join");
    await page.click("#register");
    await page.getByText("Claim a hall", {exact:true}).waitFor();
    await page.click("#join");
    await page.locator("#orders").waitFor();
    await fits();
    await page.locator("#mission").waitFor();
    await page.click("#enterVale");
    await page.locator('#valeGame[data-rev="0"]').waitFor();
    await fits();
    await page.locator('#valeGoal [data-visit="mira"]').click();
    await page.locator('#valeObject [data-cmd="talk mira"]').click();
    await page.locator('#valeGame[data-rev="1"]').waitFor();
    await page.click("#vExit");
    await page.click("#enterVale");
    await page.locator('#valeGame[data-rev="1"]').waitFor();
    await page.locator('#valeGoal [data-visit="wood1"]').waitFor();
    await page.click("#vExit");
    await page.locator("#mission").waitFor();
    console.log("VALE PUBLIC verified signed hall, movement, quest and server reload");
    // The connected account stays on its public map while previewing.
    assert.equal(await page.locator("#world option").count(), 64);
    assert.ok(!await page.isVisible("#partyPanel"));
    assert.equal(new URL(await page.getAttribute("#privateWorld", "href"), home).href, home + "&party=1");
    assert.equal(await page.locator("#journeys [data-journey]").count(), 3);
    const oldRoute = await page.textContent("#route");
    for (const id of [1,2,3]) {
      await page.click('#journeys [data-journey="' + id + '"]');
      const point = await page.locator("#journeyPreview").evaluate(el => [el.dataset.x, el.dataset.y]);
      await page.click("#journeyPreview");
      assert.deepEqual([await page.inputValue("#x"), await page.inputValue("#y")], point);
      assert.equal(await page.textContent("#route"), oldRoute);
    }
    await page.click("#guilds");
    await page.click("button[data-guild='1']");
    await page.click("#joinGuild");
    await page.locator("#pledge").waitFor();
    await page.click("#pledge");
    await page.waitForFunction(() => document.querySelector("#pledgeCount").textContent === "1 / 6");
    await fits();
    await page.click("#guildHall [data-close]");
    await page.click("#banner");
    await page.selectOption("#palette", "2");
    await page.selectOption("#symbol", "3");
    await page.click("#saveCrest");
    await page.locator("#crestNow[data-crest='19']").waitFor();
    await page.selectOption("#signal", "1");
    await page.click("#sendSignal");
    await page.waitForFunction(() => /request aid/i.test(document.querySelector("#signalNow").textContent));
    await page.click("#heraldry [data-close]");
    await page.click("#styles [data-style=Keep]");
    await page.locator("#styles [data-style=Keep][aria-pressed=true]").waitFor();
    await page.click("#seek [data-site='0']");
    await page.click("#advanced summary");
    await page.locator("#slots button").nth(2).click();
    await page.selectOption("#instruction","V");
    assert.equal((await page.inputValue("#plan"))[2],"V");
    await page.click("#restorePlan");
    await page.fill("#plan", "FMVMBJMGFMPJ");
    await page.click("#install");
    await page.getByText("Program installed.", {exact:true}).waitFor();
    await page.fill("#x","4095");
    await page.fill("#y","0");
    await page.click("#move button");
    await page.getByText("Course set.", {exact:true}).waitFor();
    await page.reload();
    await ready();
    assert.equal(await page.inputValue("#plan"),"FMVMBJMGFMPJ");
    assert.match(await page.textContent("#route"), /4095, 0/);
    await page.click("#banner");
    await page.locator("#crestNow[data-crest='19']").waitFor();
    await page.click("#heraldry [data-close]");
    // In a second session a new neighbor joins within aid range.
    const neighbor = await signIn(mf);
    const api = origin + "/try/realms/api?world=3";
    const second = await (await ok(mf.dispatchFetch(api,{
      method:"POST", headers:{origin,cookie:neighbor.cookie,"content-type":"application/json"},
      body:JSON.stringify({command:"join",version:0}),
    }))).json();
    assert.equal(second.me,2);
    await page.click("#refresh");
    await page.waitForFunction(() => document.querySelector("#site").options.length === 2);
    await page.selectOption("#site","2");
    await page.click("#copyHall");
    const link = await page.inputValue("#permalink input");
    assert.equal(link,home+"&hall=2");
    await page.goto(link);
    await ready();
    assert.equal(await page.inputValue("#site"),"2");
    assert.equal(await page.getAttribute("#follow","aria-pressed"),"true");
    assert.equal(await page.inputValue("#x"),"4095");
    await page.click("#visit");
    assert.equal(await page.inputValue("#x"),String(second.sites[1].x));
    assert.equal(await page.getAttribute("#follow","aria-pressed"),"false");
    await page.click("#assist");
    assert.equal(await page.inputValue("#link"),"2");
    await page.click("#copyPlan");
    assert.equal(await page.inputValue("#plan"),second.sites[1].plan);
    // All three are previews until someone confirms the corresponding order.
    await page.reload();
    await ready();
    assert.equal(await page.inputValue("#plan"),"FMVMBJMGFMPJ");
    assert.equal(await page.inputValue("#link"),"0");
    assert.equal(await page.inputValue("#x"),"4095");
    await page.selectOption("#world", "8");
    await ready();
    await page.waitForFunction(() => document.querySelector("#site").options.length === 512);
    await fits();
    await page.locator("#chronicle").waitFor();
    await page.click("#directory");
    await page.selectOption("#hallGuild","2");
    await page.selectOption("#hallFilter","3");
    await page.locator("#hallRows button[data-hall]").first().waitFor();
    assert.equal(await page.locator("#hallRows button[data-hall]").count(),1);
    await page.selectOption("#hallGuild","");
    await page.selectOption("#hallFilter","");
    await page.fill("#hallSearch","512");
    await page.click("#hallRows button[data-hall='512']");
    await page.click("#in");
    await page.selectOption("#site","120");
    await page.click("#locate");
    assert.equal(await page.textContent("#count"), "512/512");
    assert.equal(await page.isDisabled("#join"), true);
    await page.selectOption("#site", "512");
    await page.click("#locate");
    const idle = page.waitForResponse(r => r.url().endsWith("/api?world=8"));
    await page.click("#refresh");
    assert.equal((await idle).status(), 304);
    assert.equal(await page.inputValue("#site"), "512");
    await page.selectOption("#world", "20");
    await page.getByText("Claim a hall", {exact:true}).waitFor();
    await page.click("#join");
    await page.locator("#orders").waitFor();
    const other = await signIn(mf);
    await ok(mf.dispatchFetch(origin + "/try/realms/api?world=20", {
      method: "POST", headers: {origin, cookie: other.cookie, "content-type":"application/json"},
      body: JSON.stringify({command:"join", version:0}),
    }));
    await page.click("#refresh");
    await page.click("#nearest");
    assert.equal(await page.inputValue("#site"), "2");
    assert.equal(await page.inputValue("#link"), "2");
    await fits();
    await page.click("#setLink");
    await page.getByText("Link updated.", {exact:true}).waitFor();
    await page.reload();
    await ready();
    assert.equal(await page.inputValue("#link"), "2");
    // The Worker clock is real in this test. Replay three successive
    // browser frames to check the controls and automatic recovery loop.
    const recoveryURL = origin + "/try/realms/api?world=20";
    const profile = await page.evaluate(async url => (await fetch(url)).json(), recoveryURL);
    assert.equal(profile.me, 1);
    const requests = [];
    await page.route(recoveryURL + "*", async route => {
      const request = route.request();
      requests.push([request.url(), request.headers()["if-none-match"]]);
      if (requests.length === 1)
        return route.fulfill({json:{...profile, behind: 80}, headers:{etag:'W/"start"'}});
      if (requests.length === 2)
        return route.fulfill({status:202, json:{behind:16, nextTag:'W/"next"'}});
      return route.fulfill({json:{...profile, behind:0, day:profile.day+80}});
    });
    await page.click("#refresh");
    await page.getByText("Day " + (profile.day+80), {exact:true}).waitFor();
    assert.deepEqual(requests.slice(1), [
      [recoveryURL + "&progress=1", 'W/"start"'],
      [recoveryURL + "&progress=1", 'W/"next"'],
    ]);
    assert.equal(await page.isEnabled("#setLink"), true);
    await page.click("#guide");
    await page.locator("#manual[open]").waitFor();
    await page.keyboard.press("Escape");
    assert.deepEqual(errors, []);
    console.log("REALM MOBILE verified passkey, guild, pledge, heraldry, signals, visual program editor, reload, 512-hall directory and guide");
  } catch (e) {
    console.error(errors, await page.locator("#notice,#form-error,#clock,#count").allTextContents());
    throw e;
  }
}

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const mf = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
let browser;
try {
  // Real HTTPS requests preserve File bodies and Set-Cookie processing.
  // Trust the local Miniflare certificate only in this disposable context.
  const {port} = await mf.ready;
  await verify(mf);
  enrolling = false;
  browser = await chromium.launch({
    executablePath: process.env.CHROME_BIN,
    args: ["--no-proxy-server", "--host-resolver-rules=MAP id.test 127.0.0.1:" + port + ", MAP * ~NOTFOUND"],
  });
  const profile = () => browser.newContext({ignoreHTTPSErrors: true, serviceWorkers: "block"});
  const context = await profile();
  await playHollow(browser,context,origin);
  await lantern(await context.newPage());
  await context.close();
  // Visiting Loomdeep establishes a device session. The passkey journey
  // starts as a new guest, against the very same staged Worker and world.
  const newcomer = await profile();
  await exercise(await newcomer.newPage(), mf);
  await newcomer.close();
  console.log(JSON.stringify({
    acceptance: "launchpad-browser-behavior",
    candidateSha,
    expectedAppIds: expectedApps,
    coveredAppIds: coveredApps.map(app => app.id),
    coverage: `${coveredApps.length}/${expectedApps.length}`,
    surface: "isolated-miniflare-synthetic-user",
  }));
} finally {
  await browser?.close();
  await mf.dispose();
}
