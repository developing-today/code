// Run through verify-live.sh after building the real guest and native reference.
// Exercises ../roc-web-wasm/web/runtime.mjs with the wasm32 build of
// ../flock-roc/web/main.roc; see ../roc-web-wasm/ABI.md for web_* ABI v1.
const { chromium } = require("../../e2e/node_modules/@playwright/test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const { join } = require("node:path");
const { pathToFileURL } = require("node:url");

async function check(root, expected) {
  const offline = fs.statSync(root).isFile();
  const server = offline ? null : Bun.serve({
    hostname: "127.0.0.1", port: 0,
    fetch(request) {
      const path = new URL(request.url).pathname;
      if (!/^\/(flock-view|roc-web-wasm\/web|flock-roc\/web)\/[a-z-]+\.(html|mjs|js|css|wasm)$/.test(path)) {
        return new Response(null, { status: 404 });
      }
      return new Response(Bun.file(join(root, path)));
    },
  });
  const url = offline ? pathToFileURL(root).href : "http://127.0.0.1:" + server.port + "/flock-view/live.html";
  const browser = await chromium.launch();
  const errors = [];
  async function open(options) {
    const page = await browser.newPage({ ...options, offline });
    page.on("pageerror", error => errors.push(error.message));
    if (offline) page.on("request", req => {
      if (!req.url().startsWith("file:") || !req.isNavigationRequest()) errors.push(req.url());
    });
    return page;
  }
  try {
    const page = await open({ viewport: { width: 1080, height: 900 }, reducedMotion: "reduce" });
    await page.goto(url);
    const get = id => page.locator("#" + id);
    const label = id => get(id).textContent();
    // The module awaits fetch and instantiation after the document load event.
    await page.waitForFunction(() => !document.querySelector("#status").textContent.startsWith("Loading"));
    assert.equal(await label("status"), "");
    const { parseRow, Flock } = await import("./flock.mjs");
    const fixture = new Flock(6);
    fixture.positions.set([1, 0, 1023, 1, 32, 32, 255, 255, 256, 255, 1023, 1023]);
    fixture.velocities.set([12, -4, -10, 4, 2, 0, 0, -8, -2, 3, 6, -7]);
    assert.equal(fixture.observation(31), "observe:31:6:4:3:3:8:-12");
    const badRows = ["FLOCK1 1 0 8 16 -8 0", "FLOCK1 0 0 8 16 -9 0", "FLOCK1 0 17 8 16 -8 0",
      "FLOCK1 0 0 8 16 -8 0 extra", "FLOCK1 0 0 8 16 -8 0\nFLOCK1 1 0 8 16 -8 0"];
    for (const line of badRows) assert.throws(() => parseRow(line, 0), /Invalid Roc/);
    assert.equal(await label("badge"), "Paused · migrate");
    assert.ok(await get("save").isDisabled());
    const press = key => page.keyboard.press(key);
    const save = async () => {
      const next = page.waitForEvent("download");
      await get("save").click();
      return fs.readFileSync(await (await next).path());
    };
    await press("g");
    await press("s");
    await press("ArrowRight");
    assert.equal(await label("badge"), "Paused · migrate");
    assert.equal(await label("hint"), "Queued scatter for tick 2.");
    await press("ArrowRight");
    assert.equal(await label("badge"), "Paused · scatter");
    for (let row = 2; row < 120; row++) {
      if (row === 21) await press("c");
      if (row === 42) await press("g");
      if (row === 63) await press("m");
      await press("ArrowRight");
    }
    assert.equal(await label("frame"), "Tick 120");
    const capture = await save();
    const native = fs.readFileSync(expected);
    assert.equal(capture.length, 9600020);
    assert.ok(capture.equals(native), "browser recording differs from native Rust");
    console.log("PASS all 120 frames, 10,000 birds, 9,600,020 identical bytes after four mode changes");
    if (process.env.FLIGHT_SCREENSHOT) await page.screenshot({ path: process.env.FLIGHT_SCREENSHOT, type: "jpeg", quality: 82, fullPage: true });
    assert.ok(await get("sky").evaluate(canvas => {
      const data = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height).data;
      let bright = 0;
      for (let i = 1; i < data.length; i += 4) if (data[i] > 200) bright++;
      return bright > 10000;
    }));
    await press("ArrowRight");
    const rolling = await save();
    assert.equal(rolling.length, capture.length);
    assert.ok(rolling.subarray(20, -80000).equals(capture.subarray(80020)));
    await press("r");
    await page.waitForFunction(() => document.querySelector("#frame").textContent === "Tick 0");
    await press("ArrowRight");
    assert.ok((await save()).subarray(20).equals(native.subarray(20, 80020)));
    await get("sky").focus();
    await press("Space");
    await page.waitForFunction(() => document.querySelector("#frame").textContent !== "Tick 1");
    await press("Space");
    assert.equal(await label("badge"), "Paused · migrate");
    await press("r");
    await get("feedback").waitFor();
    await page.waitForFunction(() => !document.querySelector("#feedback").disabled);
    await press("f");
    assert.equal(await get("feedback").getAttribute("aria-pressed"), "true");
    await press("g");
    const separation = () => get("separation").evaluate(el => el.value);
    await press("ArrowRight");
    assert.equal(await separation(), 16); // Guest tick zero
    await press("ArrowRight");
    assert.equal(await separation(), 0); // Queued glide wins over an observation
    await press("ArrowRight");
    assert.equal(await separation(), 2); // Crowding feedback boosts separation
    await press("f");
    await press("ArrowRight");
    assert.equal(await separation(), 0);
    await press("f");
    await get("birds").selectOption("50000");
    await get("step").click();
    assert.equal((await save()).length, 400020);
    assert.equal(await get("feedback").getAttribute("aria-pressed"), "false");
    await page.locator("header a").click();
    await get("file").setInputFiles({ name: "live.flock", mimeType: "application/octet-stream", buffer: capture });
    await page.waitForFunction(() => document.querySelector("#badge").textContent === "IDFLOCK1");
    assert.equal(await label("duration"), "120");
    console.log("PASS rolling export, pixels, reset, clock, 50,000 birds, player round trip");

    const phone = await open({ viewport: { width: 360, height: 740 }, hasTouch: true, isMobile: true, reducedMotion: "reduce" });
    await phone.goto(url);
    await phone.locator("#feedback").tap();
    await phone.locator('[data-mode="glide"]').tap();
    await phone.locator("#step").tap();
    await phone.locator("#step").tap();
    assert.equal(await phone.locator("#badge").textContent(), "Paused · glide");
    await phone.locator("#step").tap();
    assert.equal(await phone.locator("#separation").evaluate(el => el.value), 2);
    console.log("PASS real Roc feedback, six-bird fixture, preset precedence, reset and touch");
    assert.ok(await phone.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await phone.locator("#sky").tap();
    assert.equal(await phone.locator("#badge").textContent(), "Flying · glide");
    await phone.locator("#sky").tap();
    if (offline) {
      await phone.locator("header a").tap();
      await phone.locator("#open").waitFor();
      await phone.locator("header a").tap();
      await phone.locator("#play:enabled").waitFor();
      console.log("PASS desktop and touch offline file, no network");
    } else {
      await phone.route("**/flock.wasm", route => route.fulfill({ status: 404 }));
      await phone.reload();
      await phone.waitForFunction(() => !document.querySelector("#status").textContent.startsWith("Loading"));
      assert.match(await phone.locator("#status").textContent(), /HTTP 404/);
      assert.ok(await phone.locator("#play").isDisabled());
    }
    assert.deepEqual(errors, []);
    console.log("PASS mobile touch and narrow layout");
  } finally {
    await browser.close();
    server?.stop(true);
  }
}

check(...process.argv.slice(2)).catch(error => {
  console.error(error);
  process.exit(1);
});
