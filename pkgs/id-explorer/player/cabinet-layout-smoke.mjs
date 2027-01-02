// Run against a staged Launchpad origin with the real Lantern Karts guest:
// node player/cabinet-layout-smoke.mjs http://127.0.0.1:8080
import assert from "node:assert/strict";
import { chromium } from "playwright-core";

const url = new URL("/try/player/?app=lantern-karts", process.argv[2]);
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });

// Geometry oracle: the game scrollport and toolbar occupy disjoint tracks.
// Check text ranges too, since accessible names survive visual occlusion.
async function check(frame, bottom) {
  const result = await frame.evaluate(() => {
    const box = selector => document.querySelector(selector).getBoundingClientRect();
    const surface = box("#surface");
    const bar = box("main > header");
    const text = document.querySelector("#surface pre");
    const range = document.createRange();
    range.selectNodeContents(text);
    if (text.firstChild.nodeType === Node.TEXT_NODE) range.setEnd(text.firstChild, text.firstChild.data.split("\n", 2).join("\n").length);
    const lines = text.textContent.startsWith("LANTERN KARTS —") ? range.getBoundingClientRect() : range.getClientRects()[0];
    return {
      topGap: surface.top - bar.bottom,
      bottomGap: bar.top - surface.bottom,
      visible: lines.top >= surface.top && lines.bottom <= surface.bottom && lines.height > 0,
      fits: bar.top >= 0 && bar.bottom <= innerHeight && surface.bottom <= innerHeight &&
        document.documentElement.scrollWidth <= innerWidth && (document.body.dataset.superCabinet === "1" || bar.height > 0),
      clickable: document.body.dataset.superCabinet === "1" || [...document.querySelectorAll("#leave-game, #cabinet-tools, body[data-direct-game] main #title")].every(el => {
        const r = el.getBoundingClientRect();
        return r.width > 0 && el.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
      }),
    };
  });
  assert.ok(result[bottom ? "bottomGap" : "topGap"] >= 0 &&
    result.visible && result.fits && result.clickable, JSON.stringify(result));
}

try {
  for (const mode of ["page", "store", "cabinet"]) for (const bottom of [false, true]) {
    const page = await browser.newPage({ serviceWorkers: "block" });
    page.setDefaultTimeout(10000);
    if (bottom) await page.addInitScript(() =>
      localStorage.setItem("id.deck.v1.lantern-karts", JSON.stringify({ bottom: true })));
    if (mode === "page") await page.goto(url.href);
    else {
      const host = new URL("/cabinet-test", url);
      await page.route(host.href, route => route.fulfill({ contentType: "text/html",
        body: `<div id="player" class="immersive"><iframe id="session"
          style="position:fixed;inset:0;width:100%;height:100%;border:0"
          src="${url.href}${mode === "cabinet" ? "&cabinet=1" : ""}"></iframe></div>` }));
      await page.goto(host.href);
    }
    const frame = mode === "page" ? page.mainFrame() : page.frame({ name: "session" });
    const surface = frame.locator("#surface");
    const help = frame.getByRole("button", { name: "Help", exact: true });
    await help.waitFor();
    const dismiss = frame.locator(".id-first-load-toast [data-action=dismiss]");
    if (await dismiss.isVisible()) await dismiss.click();
    const board = await surface.innerText();
    await check(frame, bottom);
    await help.press("Enter");
    const close = frame.getByRole("button", { name: "Close help" });
    await close.waitFor();
    await frame.evaluate(async () => { if (document.fullscreenElement) await document.exitFullscreen(); });
    assert.match(await surface.innerText(), /^LANTERN KARTS — CONTROLS & LEGEND\nGOAL\/DANGER\/SCORE\/GRADE/);
    for (const [width, height] of [[1280, 720], [390, 844], [844, 390], [390, 660]]) {
      await page.setViewportSize({ width, height });
      await frame.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
      await check(frame, bottom);
      if (process.env.CABINET_SHOTS) await page.screenshot({
        path: `${process.env.CABINET_SHOTS}/${mode}-${bottom ? "bottom" : "top"}-${width}x${height}.png`,
      });
      await surface.evaluate(el => { el.scrollTop = el.scrollHeight; });
      assert.ok(await frame.evaluate(() => document.scrollingElement.scrollTop === 0));
      await surface.evaluate(el => { el.scrollTop = 0; });
      await check(frame, bottom);
      assert.ok(await surface.evaluate(el => el === document.activeElement));
    }
    await close.press("Enter");
    await help.waitFor();
    assert.equal(await surface.innerText(), board);
    await check(frame, bottom);
    assert.ok(await surface.evaluate(el => el === document.activeElement));
    await page.close();
    console.log(mode, bottom ? "bottom" : "top", "passed");
  }
} finally {
  await browser.close();
}
