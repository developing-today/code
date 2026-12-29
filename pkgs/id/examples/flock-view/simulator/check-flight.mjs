// Run after staging with id-explorer's playwright-core and CHROME_BIN.
// Oracles: moving pixels, true input on a phone viewport, exact snapshots
// after edits and reload, and a normal physics tick after resuming a file.
// ABI boundary: Playwright browser oracle for the pure-JS simulator (./sim.mjs,
// ./engine.mjs); exercises Canvas/DOM state and saves without directly invoking
// Wasm guest exports from ../../roc-web-wasm/ABI.md (`web_*`, v1).
import assert from "node:assert/strict";
import { once } from "node:events";
import { copyFile, mkdir, mkdtemp, readFile, rm } from "node:fs/promises";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { pathToFileURL } from "node:url";

import { WIDTH, HEIGHT, stepScene } from "./engine.mjs";
import { decode } from "./saves.mjs";

const root = process.argv[2];
if (process.argv.length !== 3 || !isAbsolute(root)) {
  throw new Error("Usage: node check-flight.mjs ABSOLUTE_TRY_DIR");
}
const { chromium } = createRequire(new URL("../../../../id-explorer/package.json", import.meta.url))("playwright-core");
const temp = await mkdtemp(join(tmpdir(), "flight-"));
const out = process.env.FLEET_OUTPUT_DIR ?? temp;
const mime = {html: "text/html", css: "text/css", js: "text/javascript", mjs: "text/javascript"};
const policy = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'";
const errors = [];
const server = createServer(async (request, response) => {
  const path = new URL(request.url, "http://localhost").pathname;
  if (path === "/favicon.ico") return response.writeHead(204).end();
  const file = path.endsWith("/") ? path + "index.html" : path;
  const type = mime[file.split(".").at(-1)];
  if (request.method !== "GET" || !type || !/^\/try\/flight\/(?:[\w-]+\/)*[\w-]+\.\w+$/.test(file)) {
    return response.writeHead(404).end();
  }
  try {
    const bytes = await readFile(join(root, file.slice("/try/".length)));
    response.writeHead(200, {"Content-Type": type, "Content-Security-Policy": policy}).end(bytes);
  } catch {
    errors.push("Missing " + file);
    response.writeHead(404).end();
  }
});
let browser, origin, page, phase;
async function open({phone = false, offline = false} = {}) {
  const context = await browser.newContext({
    viewport: phone ? {width: 375, height: 812} : {width: 1366, height: 900},
    hasTouch: phone, isMobile: phone, serviceWorkers: "block", offline,
  });
  context.setDefaultTimeout(15_000);
  // A WebView may have no GPU surface. Exercise Canvas on the phone profile.
  if (phone) await context.addInitScript(() => {
    const get = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function(type, ...args) {
      return type.includes("webgl") ? null : get.call(this, type, ...args);
    };
  });
  await context.route("**/*", route => {
    const url = new URL(route.request().url());
    if (offline ? url.protocol === "file:" : url.origin === origin) return route.continue();
    errors.push("External request to " + url.origin);
    return route.abort();
  });
  page = await context.newPage();
  page.on("pageerror", error => errors.push(error.message));
  await page.goto(offline ? pathToFileURL(join(temp, "Flight.html")).href : origin + "/try/flight/");
  await page.locator("#sky").waitFor();
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), "horizontal overflow");
  return context;
}

async function picture(name) {
  await page.screenshot({path: join(out, "flight-" + name + ".jpg"), quality: 90});
}

const click = id => page.locator("#" + id).click();
const choose = (id, value) => page.selectOption("#" + id, String(value));
const tick = async () => Number(await page.getAttribute("#tick", "data-tick"));
const advance = n => page.waitForFunction(n => Number(document.querySelector("#tick")?.dataset.tick) >= n, n);
const writeCount = async n => {
  await page.fill("#count", String(n));
  await page.locator("#count").blur();
};
const unpack = bytes => decode(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.length));

async function snapshot() {
  await click("files");
  const [download] = await Promise.all([page.waitForEvent("download"), click("export")]);
  const bytes = await readFile(await download.path());
  await click("closeFiles");
  return {bytes, name: download.suggestedFilename(), world: unpack(bytes)};
}

async function place(button, x, y, touch = false) {
  const sky = page.locator("#sky");
  const target = await sky.evaluate((el, [x, y]) => ({x: x * el.clientWidth, y: y * el.clientHeight}), [x, y]);
  if (touch) {
    await page.tap("#" + button);
    await sky.tap({position: target});
  } else {
    await click(button);
    await sky.click({position: target});
  }
}

function near(point, x, y) {
  assert.ok(Math.hypot(point.x - x * WIDTH, point.y - y * HEIGHT) < 8, JSON.stringify(point));
}

async function desktop() {
  phase = "desktop animation";
  const context = await open();
  const sky = page.locator("#sky");
  await advance(5);
  await picture("desktop");
  // Exclude the changing FPS text so a frozen flock cannot pass.
  const shot = () => sky.screenshot({mask: [page.locator(".instruments")]});
  const before = await shot();
  await advance(await tick() + 10);
  assert.ok(!before.equals(await shot()), "birds should move on screen");
  await click("play");
  await page.locator("#step:enabled").waitFor();
  const initial = (await snapshot()).world;
  assert.equal(initial.flocks.length, 2);
  assert.equal(initial.flocks[0].config.centers.length, 3);

  phase = "edit a new flock and drag its additional center";
  await click("newFlock");
  await writeCount(73);
  await choose("mode", "split");
  const index = await page.locator("#center option").count();
  await place("addCenter", .73, .42);
  await choose("center", index);
  await sky.scrollIntoViewIfNeeded();
  const box = await sky.boundingBox();
  await page.mouse.move(box.x + .73 * box.width, box.y + .42 * box.height);
  await page.mouse.down();
  await page.mouse.move(box.x + .55 * box.width, box.y + .34 * box.height, {steps: 5});
  await page.mouse.up();
  await place("placeStart", .29, .74);
  await click("restart");
  const saved = await snapshot();
  const {flocks, selected} = saved.world;
  assert.equal(flocks.length, 3);
  assert.equal(selected, 2);
  assert.deepEqual(flocks.slice(0, 2), initial.flocks, "restart should affect only the edited flock");
  const f = flocks[selected];
  assert.equal(f.config.count, 73);
  assert.equal(f.config.mode, "split");
  assert.equal(f.config.centers.length, index + 1);
  near(f.config.centers[index], .55, .34);
  near(f.config.start, .29, .74);
  assert.equal(f.tick, 0);

  phase = "named IndexedDB save, reload and restore";
  const name = "Turning point";
  await click("files");
  await page.fill("#saveName", name);
  await click("saveNow");
  const slot = page.locator('#saved option[value="Turning point"]');
  await slot.waitFor({state: "attached"});
  await click("closeFiles");
  await writeCount(319);
  await page.reload();
  await page.locator("#play:enabled").waitFor();
  await click("files");
  await slot.waitFor({state: "attached"});
  await choose("saved", name);
  await click("load");
  await page.locator("#step:enabled").waitFor();
  assert.deepEqual((await snapshot()).world, saved.world, "positions and settings should survive reload");

  phase = "corrupt file must preserve the active simulation";
  const damaged = Buffer.from(saved.bytes);
  damaged[damaged.length - 1] ^= 1;
  await click("files");
  await page.setInputFiles("#importFile", {name: saved.name, mimeType: "application/octet-stream", buffer: damaged});
  await page.locator("#fileStatus").filter({hasText: /damaged|corrupt|incomplete/i}).waitFor();
  await click("closeFiles");
  assert.deepEqual((await snapshot()).world, saved.world);

  phase = "100k paused worker step and committed autosave";
  await writeCount(100000);
  const large = (await snapshot()).world;
  assert.equal(large.flocks[large.selected].data.length, 400000);
  const birds = large.flocks.reduce((n, flock) => n + flock.config.count, 0);
  await click("files");
  await page.fill("#saveName", "Paused large baseline");
  await click("saveNow");
  await page.locator('#saved option[value="Paused large baseline"]').waitFor({state: "attached"});
  // Close and step in the same task to exercise a queued close event.
  // Observe the real Worker message without changing its scheduling. A
  // second synchronous click must not queue another step or run locally.
  const probe = await page.evaluate(() => {
    document.getElementById("closeFiles").click();
    const button = document.getElementById("step"), posts = [];
    const post = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function(message, ...rest) {
      posts.push(message.steps);
      return post.call(this, message, ...rest);
    };
    try {
      button.click();
      const disabled = button.disabled;
      button.click();
      return {disabled, posts};
    } finally { Worker.prototype.postMessage = post; }
  });
  assert.deepEqual(probe, {disabled: true, posts: [1]});
  await advance(large.tick + 1);
  await page.locator("#step:enabled").waitFor();
  const committed = (await snapshot()).world;
  assert.equal(committed.tick, large.tick + 1);

  // The exact engine state (all positions/velocities/metadata) must be in
  // the recovery slot, not just in the live drawing. Use the same browser
  // engine as the reference so Float32 comparisons are byte-for-byte.
  // A different autosave can share the same tick after a restore. Wait
  // for this precise committed state, including its population and bytes.
  const mismatch = await page.evaluate(async () => {
    const {decode, encode, getSave} = await import("/try/flight/saves.mjs");
    const {stepScene} = await import("/try/flight/engine.mjs");
    const expected = decode(await getSave("Paused large baseline"));
    expected.tick++;
    stepScene(expected.flocks);
    const a = new Uint8Array(encode(expected));
    let b;
    for (let attempt = 0; attempt < 40; attempt++) {
      b = new Uint8Array(await getSave("@auto"));
      if (a.length === b.length && a.every((value, i) => value === b[i])) return null;
      await new Promise(resolve => setTimeout(resolve, 125));
    }
    const offset = a.findIndex((value,i) => i >= 12 && value !== b[i]);
    const summary = bytes => {
      if (!bytes.length) return null;
      const w = decode(bytes.buffer);
      return {tick: w.tick, counts: w.flocks.map(f => f.config.count), bytes: bytes.length,
        sample: Array.from(bytes.slice(offset,offset+16))};
    };
    return {offset, expected: summary(a), actual: summary(b)};
  });
  assert.deepEqual(mismatch, null, "recovery should match one engine step: " + JSON.stringify(mismatch));

  phase = "cancel paused worker step when opening the save dialog";
  await page.evaluate(() => {
    document.getElementById("step").click();
    document.getElementById("files").click();
  });
  await page.locator("#library[open]").waitFor();
  await page.locator("#step:enabled").waitFor();
  await click("closeFiles");
  assert.deepEqual((await snapshot()).world, committed, "dialog must not expose a stale worker reply");

  phase = "cancel paused worker step when resuming and pausing";
  await page.evaluate(() => {
    document.getElementById("step").click();
    const play = document.getElementById("play");
    play.click();
    play.click();
  });
  await page.locator("#step:enabled").waitFor();
  assert.deepEqual((await snapshot()).world, committed, "cancelled manual step must not commit after play/pause");

  phase = "cancel paused worker step when editing the active flock";
  await page.evaluate(() => {
    document.getElementById("step").click();
    const select = document.getElementById("flock");
    select.value = "0";
    select.dispatchEvent(new Event("change", {bubbles: true}));
  });
  await page.locator("#step:enabled").waitFor();
  assert.deepEqual((await snapshot()).world, {...committed, selected: 0},
    "changing flock must keep the edit and reject the pending frame");

  phase = "100k in a running browser";
  const start = await tick();
  const began = performance.now();
  await click("play");
  await advance(start + 30);
  const elapsed = performance.now() - began;
  console.log("Browser sample", {birds, observedTicks: await tick() - start, elapsedMs: Math.round(elapsed)});
  phase = "existing recording inspector";
  await click("archive");
  await page.locator("#open").waitFor();
  await page.locator("#scrub").waitFor();
  await context.close();
  return saved;
}

async function mobile() {
  phase = "phone touch input";
  const context = await open({phone: true});
  await advance(5);
  await picture("phone");
  await page.tap("#play");
  await page.locator("#step:enabled").waitFor();
  await choose("flock", 1);
  await place("placeStart", .33, .62, true);
  const {world} = await snapshot();
  assert.equal(world.selected, 1);
  near(world.flocks[1].config.start, .33, .62);
  await context.close();
}

async function portable(saved) {
  phase = "offline HTML, restored positions and one deterministic step";
  await copyFile(join(root, "flight.download"), join(temp, "Flight.html"));
  const context = await open({offline: true});
  await advance(4);
  await click("files");
  await page.setInputFiles("#importFile", {name: saved.name, mimeType: "application/octet-stream", buffer: saved.bytes});
  await page.locator("#closeFiles").waitFor({state: "hidden"});
  await page.locator("#step:enabled").waitFor();
  assert.deepEqual((await snapshot()).world, saved.world);
  await click("step");
  await advance(saved.world.tick + 1);
  const next = (await snapshot()).world;
  assert.equal(next.tick, saved.world.tick + 1);
  stepScene(saved.world.flocks);
  for (const [i, flock] of saved.world.flocks.entries()) {
    assert.equal(next.flocks[i].tick, flock.tick);
    assert.equal(next.flocks[i].target, flock.target);
    assert.equal(next.flocks[i].data.length, flock.data.length);
    assert.ok(flock.data.every((x, k) => Math.abs(x - next.flocks[i].data[k]) < 0.001),
      "resumed positions and velocities should match the engine");
  }
  await context.close();
}

try {
  await mkdir(out, {recursive: true});
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  origin = "http://127.0.0.1:" + server.address().port;
  browser = await chromium.launch({executablePath: process.env.CHROME_BIN, args: ["--no-sandbox"]});
  const saved = await desktop();
  await mobile();
  await portable(saved);
  assert.deepEqual(errors, []);
  console.log("Flight passed desktop, touch, local save and offline continuation checks.");
} catch (error) {
  console.error("Flight check failed", phase, errors);
  if (page && !page.isClosed()) {
    await picture("failure").catch(() => {});
    console.error((await page.locator("body").innerText()).slice(0, 1300));
  }
  throw error;
} finally {
  await browser?.close();
  server.close();
  await rm(temp, {recursive: true, force: true});
}
