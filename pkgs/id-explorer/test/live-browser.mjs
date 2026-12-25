// Usage: LIVE_ORIGIN=http://127.0.0.1:8787 node test/live-browser.mjs
// Run against Wrangler dev serving Launchpad. Optional LIVE_PORTABLE points to
// an offline HTML file and LIVE_SCREENSHOTS to a directory for solo captures.
// LIVE_IROH=1 also exercises the opt-in Iroh relay between isolated profiles.
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import { pathToFileURL } from "node:url";
import { relayHosts } from "../player/club/iroh-relays.mjs";

function usage(reason) {
  console.error(reason, "\nUsage: LIVE_ORIGIN=http://127.0.0.1:8787 node test/live-browser.mjs");
  process.exit(2);
}
if (process.argv.length !== 2) usage("Unexpected argument " + process.argv[2]);
const { LIVE_ORIGIN, LIVE_PORTABLE, LIVE_SCREENSHOTS } = process.env;
if (!URL.canParse(LIVE_ORIGIN)) usage("Set LIVE_ORIGIN to a local Wrangler origin.");
const base = new URL(LIVE_ORIGIN);
if (!["127.0.0.1", "localhost", "[::1]"].includes(base.hostname) ||
    !["http:", "https:"].includes(base.protocol) || base.username || base.password ||
    base.pathname !== "/" || base.search || base.hash) usage("Use a loopback origin without a path.");
if (LIVE_PORTABLE !== undefined && !isAbsolute(LIVE_PORTABLE)) usage("LIVE_PORTABLE must be an absolute path.");
const live = new URL("/try/live/", base).href;
const { chromium } = await import("playwright");
if (LIVE_SCREENSHOTS) await mkdir(LIVE_SCREENSHOTS, { recursive: true });
const desktop = { viewport: { width: 1280, height: 840 } };
const mobile = { viewport: { width: 360, height: 760 }, isMobile: true, hasTouch: true };
const browser = await chromium.launch({
  executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH || process.env.CHROME_BIN,
});

// Observe the unmodified browser and real sockets. Keep room ids and invites
// out of logs, screenshots and assertion messages.
const observations = new WeakMap();
async function open(context, url, allowPeer = false) {
  const page = await context.newPage();
  page.setDefaultTimeout(allowPeer ? 60000 : 12000);
  const log = { errors: [], sockets: 0, workers: 0, frames: new Map() };
  observations.set(page, log);
  page.on("pageerror", error => log.errors.push(error.name + ": " + error.message.slice(0, 150)));
  page.on("worker", worker => {
    if (!allowPeer || !new URL(worker.url()).pathname.endsWith("/player/club/iroh-worker.mjs"))
      log.errors.push("Unexpected peer worker startup");
    log.workers++;
  });
  page.on("request", req => {
    const target = new URL(req.url());
    if (allowPeer && log.workers && target.protocol === "https:" &&
        relayHosts.includes(target.host) && target.pathname === "/ping") return;
    if (/^https?:$/.test(target.protocol) && (url.startsWith("file:") || target.origin !== base.origin))
      log.errors.push("Unexpected network request " + target.pathname);
  });
  page.on("websocket", socket => {
    const target = new URL(socket.url());
    if (allowPeer && log.workers && target.protocol === "wss:" &&
        relayHosts.includes(target.host) && target.pathname === "/relay") return;
    if (target.host !== base.host || target.pathname !== "/try/live/ws") {
      log.errors.push("Unexpected socket " + target.pathname);
      return;
    }
    log.sockets++;
    socket.on("framereceived", ({ payload }) => {
      const packet = JSON.parse(payload);
      if (packet.t === "frame" && packet.state.phase === "running") {
        const { tick, score, lives, pilots } = packet.state;
        log.frames.set(tick, [score, lives, pilots.map(p => [p.x, p.y])]);
      }
    });
  });
  await page.goto(url);
  await page.locator("#course").waitFor();
  return page;
}

async function layout(page, label) {
  const metrics = await page.evaluate(() => {
    const box = document.querySelector("#course").getBoundingClientRect();
    const root = document.documentElement;
    return { w: root.clientWidth, overflow: root.scrollWidth - root.clientWidth,
      left: box.left, right: box.right, width: box.width, height: box.height };
  });
  assert.equal(metrics.w, page.viewportSize().width, label + " viewport");
  assert.ok(metrics.overflow <= 1 && metrics.left >= -1 && metrics.right <= metrics.w + 1 &&
    metrics.width >= 200 && metrics.height >= 200, label + " layout " + JSON.stringify(metrics));
  if (LIVE_SCREENSHOTS)
    await page.screenshot({ path: join(LIVE_SCREENSHOTS, label + ".png"), fullPage: true });
}

const phase = (page, value) => page.locator(`#course[data-phase="${value}"]`).waitFor();
const metric = (page, key) => page.locator("#course").evaluate((c, name) => Number(c.dataset[name]), key);
const advancing = async page => {
  const before = await metric(page, "tick");
  await page.waitForFunction(n => Number(document.querySelector("#course").dataset.tick) >= n + 5, before);
};
const moved = (page, field, from, sign) => page.waitForFunction(([field, from, sign]) =>
  sign * (Number(document.querySelector("#course").dataset[field]) - from) > 20, [field, from, sign]);

// Oracle: five nominal 40 ms ticks pass without the stopped simulation advancing.
async function stopped(page, state) {
  await phase(page, state);
  const tick = await metric(page, "tick");
  await page.waitForTimeout(240);
  assert.equal(await metric(page, "tick"), tick, state + " leaked ticks");
}

// Hold a physical pointer across simulation ticks. A click alone would not
// distinguish this game from a one-action-per-turn implementation.
async function touch(page, selector, fractionX, fractionY, check) {
  const target = page.locator(selector);
  await target.scrollIntoViewIfNeeded();
  const box = await target.boundingBox();
  const session = await page.context().newCDPSession(page);
  try {
    const x = box.x + box.width * fractionX, y = box.y + box.height * fractionY;
    await session.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
    await check();
  } finally {
    await session.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
    await session.detach();
  }
}

// Fetch an actual browser download and pass its bytes through the same file
// picker a player uses. No direct calls to the simulator or replay module.
async function exportRun(page) {
  await page.locator("#audit summary").click();
  const [file] = await Promise.all([
    page.waitForEvent("download"),
    page.locator("#audit-save").click(),
  ]);
  assert.match(file.suggestedFilename(), /-replay\.json$/);
  const parts = [];
  for await (const chunk of await file.createReadStream()) parts.push(chunk);
  const bytes = Buffer.concat(parts);
  assert.ok(bytes.length > 0 && bytes.length <= 512 * 1024);
  const contents = JSON.parse(bytes.toString("utf8"));
  assert.equal(contents.run.format, "id.live.v1");
  assert.ok(contents.run.actions.length);
  assert.deepEqual(Object.keys(contents.run), ["format","build","hz","actions","checks","end"]);
  assert.match(await page.locator("#verdict").textContent(), /^Replay matched/);
  return bytes;
}

async function checkFile(page, bytes, match) {
  await page.locator("#audit-file").setInputFiles({
    name: "recording.json", mimeType: "application/json", buffer: bytes,
  });
  await page.waitForFunction(ok => {
    const verdict = document.querySelector("#verdict").textContent;
    return verdict.startsWith(ok ? "Replay matched" : "Could not verify");
  }, match);
}

async function soloReplay(page, label) {
  assert.match(await page.locator("#audit-title").textContent(), /Pure game/);
  const state = () => page.locator("#course").evaluate(c => [c.dataset.tick,c.dataset.x,c.dataset.score]);
  const before = await state();
  const bytes = await exportRun(page);
  const verdict = await page.locator("#verdict").textContent();
  assert.ok(verdict.includes("tick " + before[0] + " · " + before[2] + " points"));
  const edited = JSON.parse(bytes.toString("utf8"));
  edited.run.end += "0";
  // Oracle: the bad file fails, the original succeeds, and neither import
  // changes the paused game. The success cannot be a stale export message.
  await checkFile(page, Buffer.from(JSON.stringify(edited)), false);
  await checkFile(page, bytes, true);
  assert.equal(await page.locator("#verdict").textContent(), verdict);
  assert.deepEqual(await state(), before);
  await phase(page, "paused");
  console.log(label + " replay download, altered checkpoint rejection and fresh import passed");
}

async function solo(url, device, label, offline = false) {
  const context = await browser.newContext({ ...device, offline });
  try {
    const page = await open(context, url);
    await phase(page, "ready");
    await layout(page, label + "-ready");
    await page.locator("#start").click();
    await phase(page, "running");
    // Oracle: no input is required for clock progression. Steering changes
    // position while held and triggering a dash starts a nonzero cooldown.
    await advancing(page);
    const x = await metric(page, "x");
    const cooldown = () => page.waitForFunction(() => Number(document.querySelector("#course").dataset.cool) > 0);
    if (device.hasTouch) {
      await touch(page, "#course", 0.81, 0.74, () => moved(page, "x", x, 1));
      await touch(page, "#dash", 0.5, 0.5, cooldown);
    } else {
      await page.keyboard.down("ArrowLeft");
      await moved(page, "x", x, -1);
      await page.keyboard.up("ArrowLeft");
      await page.keyboard.down("Space");
      await cooldown();
      await page.keyboard.up("Space");
      // Feed a standard controller via the browser's Gamepad API. A right
      // axis must reverse the leftward momentum from the keyboard.
      const beforePad = await metric(page, "x");
      await page.evaluate(() => {
        Object.defineProperty(navigator, "getGamepads", {
          configurable: true,
          value: () => [{ connected: true, mapping: "standard", axes: [1,0], buttons: [] }],
        });
      });
      await moved(page, "x", beforePad, 1);
      await page.evaluate(() => { delete navigator.getGamepads; });
    }
    await layout(page, label + "-playing");
    await page.locator("#pause").click();
    await stopped(page, "paused");
    await page.locator("#pause").click();
    await advancing(page);
    await page.evaluate(() => window.dispatchEvent(new Event("blur")));
    await stopped(page, "paused");
    await soloReplay(page, label);
    const log = observations.get(page);
    assert.equal(log.sockets, 0);
    assert.deepEqual(log.errors, []);
    console.log(label + " continuous clock, steering, dash, pause and blur passed");
  } finally { await context.close(); }
}

async function pair(mode) {
  const cloud = mode === "cloud";
  const peer = mode === "iroh";
  const hostContext = await browser.newContext(desktop);
  const guestContext = cloud || peer ? await browser.newContext(desktop) : hostContext;
  try {
    const host = await open(hostContext, live, peer);
    await host.locator("#" + mode).click();
    await host.waitForFunction(() => document.querySelector("#link")?.value);
    const invite = new URL(await host.locator("#link").inputValue());
    assert.ok(invite.origin === base.origin && invite.pathname === "/try/live/" && !invite.search);
    const pattern = cloud ? /^#room=[a-f0-9]{32}$/ : peer ? /^#peer=i1\./ : /^#peer=l1\./;
    assert.ok(pattern.test(invite.hash));
    const guest = await open(guestContext, invite.href, peer);
    // Oracle: opening an invite does not join. The host cannot lose time
    // until both seats are present, and the second player explicitly joins.
    await stopped(host, "waiting");
    assert.equal(observations.get(guest).sockets, 0);
    assert.equal(observations.get(guest).workers, 0);
    await guest.locator("#join").click();
    await Promise.all([host, guest].map((page, i) =>
      page.locator(`#course[data-phase="running"][data-seat="${i + 1}"][data-count="2"]`).waitFor()));
    // Oracle: each participant can move their own pilot. The opposite
    // client also sees the motion, even across isolated browser profiles.
    for (const [page, other, key, sign] of [[guest, host, "ArrowRight", 1], [host, guest, "ArrowLeft", -1]]) {
      const x = await metric(page, "x");
      await page.keyboard.down(key);
      await Promise.all([moved(page, "x", x, sign), moved(other, "otherX", x, sign)]);
      await page.keyboard.up(key);
    }
    await Promise.all([advancing(host), advancing(guest)]);
    // Transport and authority are separate. Only a peer host can record
    // the applied controls. Cloud room creators are also snapshot clients.
    for (const p of [host,guest]) {
      const caption = await p.locator("#audit-title").textContent();
      assert.match(caption, cloud ? /Trust the server/ : p === host ? /Pure game/ : /Trust the inviting player/);
      assert.equal(await p.locator("#audit-save").evaluate(b => b.hidden), cloud || p === guest);
    }
    const a = observations.get(host), b = observations.get(guest);
    assert.equal(a.sockets, cloud ? 1 : 0);
    assert.equal(b.sockets, cloud ? 1 : 0);
    if (peer) assert.ok(a.workers > 0 && b.workers > 0);
    if (cloud) {
      // Compare the authoritative state at matching ticks. Wall-clock
      // screenshots can differ by a frame under normal packet jitter.
      const shared = [...a.frames.keys()].filter(t => b.frames.has(t));
      assert.ok(shared.length >= 2, "Expected shared advancing Cloudflare frames");
      for (const t of shared) assert.deepEqual(a.frames.get(t), b.frames.get(t));
    }
    await guest.locator("#leave").click();
    await phase(guest, "ready");
    if (cloud) {
      await host.locator('#course[data-count="1"]').waitFor();
      await host.locator("#leave").click();
    }
    await phase(host, "ready");
    if (!cloud) {
      // A departing host can still share the recording. The independent
      // guest checks it after disconnecting, without access to host memory.
      const bytes = await exportRun(host);
      assert.ok(!bytes.includes(invite.hash.split("=")[1]), "Invitation leaked into replay");
      await guest.locator("#audit summary").click();
      await checkFile(guest, bytes, true);
      assert.equal(await guest.locator("#verdict").textContent(), await host.locator("#verdict").textContent());
      await phase(guest, "ready");
      console.log(mode + " host replay independently checked by guest");
    }
    if (cloud) {
      // An old invite can open a fresh, empty room. The first pilot must
      // be able to offer the link again instead of watching a spinner.
      await guest.locator("#join").click();
      await guest.locator('#course[data-phase="waiting"][data-seat="1"]').waitFor();
      await guest.locator("#invite").waitFor();
      assert.ok(await guest.locator("#link").inputValue() === invite.href);
      await stopped(guest, "waiting");
      await guest.locator("#leave").click();
    }
    assert.deepEqual([...a.errors, ...b.errors], []);
    console.log(mode + " invitation, two seats, bidirectional movement and leave passed");
  } finally {
    if (guestContext !== hostContext) await guestContext.close();
    await hostContext.close();
  }
}

try {
  await solo(live, desktop, "desktop");
  await solo(live, mobile, "phone");
  if (LIVE_PORTABLE) {
    const file = pathToFileURL(LIVE_PORTABLE).href;
    await solo(file, desktop, "offline-desktop", true);
    await solo(file, mobile, "offline-phone", true);
  }
  await pair("local");
  await pair("cloud");
  if (process.env.LIVE_IROH === "1") await pair("iroh");
} finally { await browser.close(); }
