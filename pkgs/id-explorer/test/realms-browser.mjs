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

async function verify(mf) {
  const url = origin + "/try/realms/api?world=8";
  const order = (cookie, command = "join", version = 0, extra = {}, from = origin) =>
    mf.dispatchFetch(url, {method: "POST", headers: {origin: from, cookie, "content-type":"application/json"},
      body: JSON.stringify({command, version, ...extra})});
  const read = async (target, cookie) => (await ok(mf.dispatchFetch(target, {headers: cookie ? {cookie} : {}}))).json();
  const first = await signIn(mf);
  assert.equal((await order("")).status, 401);
  assert.equal((await order(first.cookie, "day")).status, 400);
  assert.equal((await order(first.cookie, "join", 0, {me: 3})).status, 400);
  assert.equal((await order(first.cookie, "join", 0, {}, "https://other.test")).status, 403);
  assert.equal((await mf.dispatchFetch(url + "0")).status, 400);
  assert.equal((await read(url)).sites.length, 0);
  const users = [first];
  while (users.length < 128) users.push(...await Promise.all(
    Array.from({length: Math.min(8,128-users.length)}, () => signIn(mf))));
  const join = async user => (await ok(order(user.cookie))).json();
  const seats = [];
  for (let i = 0; i < 128; i += 32) {
    seats.push(...(await Promise.all(users.slice(i, i + 32).map(join))).map(s => s.me));
  }
  assert.equal(new Set(seats).size, 128);
  assert.equal((await join(first)).me, seats[0]);
  assert.equal((await order((await signIn(mf)).cookie)).status, 409);
  const races = await Promise.all(["go 1 2","go 3 4"].map(k => order(first.cookie, k, seats[0])));
  assert.deepEqual(races.map(r=>r.status).sort(), [200,409]);
  const moves = await Promise.all(users.slice(1).map(async (u,i) =>
    (await ok(order(u.cookie, "go " + (i+1) + " 43", seats[i+1]))).json()));
  assert.ok(moves.every((v,i) => v.me === seats[i+1] && v.version === seats[i+1] + 128));
  const publicView = await read(url);
  assert.equal(publicView.me, 0);
  assert.equal(publicView.signedIn, false);
  assert.equal(publicView.sites.length, 128);
  assert.ok(!JSON.stringify(publicView).includes(first.actor));
  assert.equal((await read(url.replace("8", "9"), first.cookie)).me, 0);
  assert.equal((await read(url, first.cookie)).me, seats[0]);
  console.log("REALM WORKER verified 128 signed-in owners, concurrent join and orders, isolated worlds");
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
    await page.click("#guide");
    await page.locator("#manual[open]").waitFor();
    await page.keyboard.press("Escape");
    assert.deepEqual(errors, []);
    console.log("REALM MOBILE verified passkey, orders, reload, 128-hall atlas and guide");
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
  browser = await chromium.launch({
    executablePath: process.env.CHROME_BIN,
    args: ["--no-proxy-server", "--host-resolver-rules=MAP id.test 127.0.0.1:" + port + ", MAP * ~NOTFOUND"],
  });
  const context = await browser.newContext({ignoreHTTPSErrors: true, serviceWorkers: "block"});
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
