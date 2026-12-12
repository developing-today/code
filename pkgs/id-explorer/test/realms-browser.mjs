// After build-starter.sh, run in the same disposable Fleet browser shell
// as public-browser.mjs. Exercise real session handling and the released Wasm.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { execFileSync } from "node:child_process";
import { build } from "esbuild";
import { chromium } from "playwright-core";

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
const { outputFiles } = await build({
  entryPoints: ["src/realms-release.ts"], format: "esm", bundle: true,
  write: false, external: ["cloudflare:*", "node:*", "*.wasm"],
});
const origin = "https://id.test";
const home = origin + "/try/realms/?world=3";
const types = {
  html: "text/html", js: "text/javascript", mjs: "text/javascript",
  css: "text/css", wasm: "application/wasm", json: "application/json",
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
const options = {
  host: "127.0.0.1", port: 0, https: true, cf: {},
  workers: [{
    name: "launchpad",
    modules: [{type: "ESModule", path: "src/public.mjs", contents: outputFiles[0].text},
      { type: "CompiledWasm", path: "built/try/garden/rules.wasm", contents: await readFile("built/try/garden/rules.wasm") },
      { type: "CompiledWasm", path: "built/try/realms/realm.wasm", contents: await readFile("built/try/realms/realm.wasm") }],
    compatibilityDate: "2026-10-01",
    compatibilityFlags: ["nodejs_compat"],
    durableObjects: {STORE: {className: "PublicLaunchpad", useSQLite: true}},
    serviceBindings: {STARTER: assets},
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

async function verify(mf, world, limit) {
  const url = origin + "/try/realms/api?world=" + world;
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
  while (users.length < limit) users.push(...await Promise.all(
    Array.from({length: Math.min(8,limit-users.length)}, () => signIn(mf))));
  const join = async user => (await ok(order(user.cookie))).json();
  const seats = [];
  for (let i = 0; i < limit; i += 32) {
    seats.push(...(await Promise.all(users.slice(i, i + 32).map(join))).map(s => s.me));
  }
  assert.equal(new Set(seats).size, limit);
  assert.equal((await join(first)).me, seats[0]);
  assert.equal((await order((await signIn(mf)).cookie)).status, 409);
  const races = await Promise.all(["go 1 2","go 3 4"].map(k => order(first.cookie, k, seats[0])));
  assert.deepEqual(races.map(r=>r.status).sort(), [200,409]);
  const moves = await Promise.all(users.slice(1).map(async (u,i) =>
    (await ok(order(u.cookie, "go " + (i+1) + " 43", seats[i+1]))).json()));
  assert.ok(moves.every((v,i) => v.me === seats[i+1] && v.version === seats[i+1] + limit));
  const publicView = await read(url);
  assert.equal(publicView.me, 0);
  assert.equal(publicView.signedIn, false);
  assert.equal(publicView.sites.length, limit);
  assert.ok(!JSON.stringify(publicView).includes(first.actor));
  assert.equal((await read(origin + "/try/realms/api?world=9", first.cookie)).me, 0);
  assert.equal((await read(url, first.cookie)).me, seats[0]);
  assert.equal(publicView.capacity, limit);
  assert.equal((await check("", oldTag)).status, 200);
  const tag = (await ok(mf.dispatchFetch(url, {headers: {cookie: first.cookie}}))).headers.get("etag");
  assert.ok(tag && !tag.includes(first.actor));
  assert.equal((await check(first.cookie, tag)).status, 304);
  assert.equal((await check(users[1].cookie, tag)).status, 200);
  console.log("REALM WORKER verified concurrent joins, orders, isolated worlds and private refreshes", {world, owners: limit});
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
    assert.match(checkpoint, /^LT1\|/);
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
    await page.reload();
    await ready();
    assert.equal(await attr("stage"), "2");
    await page.click("#planner");
    await page.click("#auto");
    assert.ok(await page.isEnabled("#run"));
    await page.click("#planner");
    assert.equal(await attr("day"), "3");
    await page.click("#menu");
    const [download] = await Promise.all([page.waitForEvent("download"), page.click("#export")]);
    const path = await download.path();
    const backup = await readFile(path, "utf8");
    assert.match(backup, /^LT1\|/);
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
    await job("mine");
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
    await page.locator("#midway a[href='/try/realms/expedition.html']").click();
    await ready();
    assert.equal(await attr("stage"), "2");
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
    await page.click("#join");
    await page.click("#register");
    await page.getByText("Claim a hall", {exact:true}).waitFor();
    await page.click("#join");
    await page.locator("#orders").waitFor();
    await fits();
    await page.locator("#mission").waitFor();
    await page.click("#styles [data-style=Keep]");
    await page.locator("#styles [data-style=Keep][aria-pressed=true]").waitFor();
    await page.click("#seek [data-site='0']");
    await page.click("#advanced summary");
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
    await page.selectOption("#world", "8");
    await ready();
    await page.waitForFunction(() => document.querySelector("#site").options.length === 128);
    await fits();
    await page.locator("#chronicle").waitFor();
    await page.click("#in");
    await page.selectOption("#site","120");
    await page.click("#locate");
    await page.selectOption("#world", "17");
    await page.waitForFunction(() => document.querySelector("#site")?.options.length === 256);
    await fits();
    assert.equal(await page.textContent("#count"), "256/256");
    assert.equal(await page.isDisabled("#join"), true);
    await page.selectOption("#site", "256");
    await page.click("#locate");
    const idle = page.waitForResponse(r => r.url().endsWith("/api?world=17"));
    await page.click("#refresh");
    assert.equal((await idle).status(), 304);
    assert.equal(await page.inputValue("#site"), "256");
    await page.selectOption("#world", "20");
    await page.getByText("Claim a hall", {exact:true}).waitFor();
    await page.click("#join");
    await page.locator("#orders").waitFor();
    const neighbor = await signIn(mf);
    await ok(mf.dispatchFetch(origin + "/try/realms/api?world=20", {
      method: "POST", headers: {origin, cookie: neighbor.cookie, "content-type":"application/json"},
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
    console.log("REALM MOBILE verified passkey, orders, reload, both atlas sizes, 304 refresh, nearest link and guide");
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
  await verify(mf, 8, 128);
  await verify(mf, 17, 256);
  browser = await chromium.launch({
    executablePath: process.env.CHROME_BIN,
    args: ["--no-proxy-server", "--host-resolver-rules=MAP id.test 127.0.0.1:" + port + ", MAP * ~NOTFOUND"],
  });
  const context = await browser.newContext({ignoreHTTPSErrors: true, serviceWorkers: "block"});
  await lantern(await context.newPage());
  await exercise(await context.newPage(), mf);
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
