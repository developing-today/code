// Exercise the local page without a web server. Use ID's pinned Playwright installation.
// ABI boundary: offline Playwright Chromium harness testing index.html with
// synthetic IDFLOCK1 recordings; invokes no Wasm guest exports from
// ../roc-world/ABI.md (`plaza_*`, v1), ../roc-web-wasm/ABI.md (`web_*`, v1),
// or ../roc-stdio/platform.roc.
const { chromium } = require("../../e2e/node_modules/@playwright/test");
const { pathToFileURL } = require("node:url");
const { join } = require("node:path");
const assert = require("node:assert/strict");

function recording(count, frames) {
  const data = Buffer.alloc(20 + 8 * count * frames);
  data.write("IDFLOCK1");
  data.writeUInt32LE(count, 8);
  data.writeUInt32LE(frames, 12);
  data.writeUInt32LE(1024, 16);
  for (let i = 0; i < count * frames; i++) {
    data.writeInt32LE((i % count * 17 + Math.floor(i / count)) % 1024, 20 + i * 8);
    data.writeInt32LE((i % count * 91) % 1024, 24 + i * 8);
  }
  return data;
}

(async () => {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ reducedMotion: "reduce", viewport: {width: 1280, height: 890} });
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    page.on("console", entry => { if (entry.type() === "error") errors.push(entry.text()); });
    page.on("request", req => { if (!req.url().startsWith("file:")) errors.push(req.url()); });
    await page.goto(pathToFileURL(join(__dirname, "index.html")).href);
    const text = id => page.locator("#" + id).textContent();
    const load = async (name, buffer) => {
      await page.locator("#file").setInputFiles({ name, buffer, mimeType: "application/octet-stream" });
      await page.waitForFunction(() => document.querySelector("#status").textContent !== "Reading recording…");
    };
    const ink = () => page.locator("#sky").evaluate(canvas => {
      const pixels = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height).data;
      let birds = 0, amber = 0;
      for (let i = 0; i < pixels.length; i += 4) {
        if (pixels[i] === 117 && pixels[i+1] === 235) birds++;
        if (pixels[i] === 255 && pixels[i+1] === 199) amber++;
      }
      return { birds, amber };
    });
    assert.deepEqual(errors, []);
    assert.equal(await text("frame"), "37 / 240");
    assert.equal(await page.locator("#play").getAttribute("aria-label"), "Play");
    const colors = await ink();
    assert(colors.birds > 1000 && colors.amber > 10);
    console.log("Preview ink", colors);
    await page.screenshot({path: "/tmp/id-flight-desktop.png", fullPage: true});
    await load("dense.flock", recording(100000, 3));
    assert.equal(await text("count"), "100,000");
    assert.equal(await text("frame"), "1 / 3");
    assert((await ink()).birds > 300);
    await page.locator("#next").click();
    assert.equal(await text("x"), "1");
    await page.locator("#scrub").press("End");
    assert.equal(await text("frame"), "3 / 3");
    await page.locator("#bird").fill("2");
    await page.locator("#bird").press("Tab");
    assert.equal(await text("x"), "19");
    assert.equal(await text("y"), "91");
    await page.locator("#sky").press("ArrowRight");
    assert.equal(await text("x"), "17");
    const invalid = recording(2, 3);
    invalid.writeInt32LE(-1, invalid.length - 4);
    for (const corrupt of [Buffer.alloc(5), recording(0, 2), invalid.subarray(0, 32), invalid]) {
      await load("bad.flock", corrupt);
      assert(await text("status"));
      assert.equal(await text("title"), "dense.flock");
      assert.equal(await text("x"), "17");
    }
    await page.setViewportSize({width: 375, height: 812});
    await load("single.flock", recording(3, 1));
    assert.equal(await page.locator("#play").isDisabled(), true);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth), 375);
    const box = await page.locator("#sky").boundingBox();
    await page.mouse.click(box.x + box.width * 34 / 1024, box.y + box.height * 182 / 1024);
    assert.equal(await page.locator("#bird").inputValue(), "3");
    await page.locator("#demo").click();
    await page.screenshot({path: "/tmp/id-flight-phone.png", fullPage: true});
    await page.locator("#play").click();
    await page.waitForFunction(() => document.querySelector("#frame").textContent !== "37 / 240");
    await page.locator("#play").click();
    if (process.env.FLOCK_CAPTURE) {
      await page.locator("#file").setInputFiles(process.env.FLOCK_CAPTURE);
      await page.waitForFunction(() => document.querySelector("#badge").textContent === "IDFLOCK1");
      assert.equal(await text("status"), "");
      assert((await ink()).birds > 0);
      console.log("Loaded actual recording", await text("count"), "birds", await text("duration"), "frames");
    }
    assert.deepEqual(errors, []);
    console.log("PASS local playback, 100000 birds, pixel checks, keyboard, pointer, phone layout and malformed captures");
  } finally {
    await browser.close();
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
