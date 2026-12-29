// Build the Mexican Train guest first; run from pkgs/id-explorer.
// The real player and guest are served from an isolated fixture; no network mutations.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";

const ids = ["mexican-train"];
const origin = "https://id.test";
const url = origin + "/try/player/?app=mexican-train";

async function stagePlayer() {
  await mkdir("built", { recursive: true });
  const stage = await mkdtemp("built/mexican-train-");
  const player = join(stage, "try/player");
  await mkdir(join(player, "apps"), { recursive: true });
  await cp("player", player, { recursive: true });
  await cp("community", join(stage, "try/community"), { recursive: true });
  await mkdir(join(stage, "try/platforms"), { recursive: true });
  for (const file of ["diagnostics-panel.mjs", "notices-panel.mjs", "system-registry.mjs", "first-load-notice.mjs"]) {
    await cp(join("platforms", file), join(stage, "try/platforms", file));
  }
  await cp("platforms/notices", join(stage, "try/platforms/notices"), { recursive: true });
  const web = "../id/examples/roc-web-wasm/web";
  for (const file of ["renderer.mjs", "runtime.mjs", "live-session.mjs", "run-replay.mjs", "midway.mjs", "styles.css"]) {
    await cp(join(web, file), join(player, file));
  }
  await cp(join(web, "runtime.mjs"), join(stage, "try/runtime.mjs"));
  await mkdir(join(stage, "try/store"), { recursive: true });
  await cp("store/icon.svg", join(stage, "try/store/icon.svg"));
  const packaged = JSON.parse(await readFile("src/packaged.json", "utf8"));
  const catalog = [];
  for (const id of ids) {
    const source = `../id/apps/${id}/web/${id}-web.wasm`;
    const wasm = await readFile(source);
    await writeFile(join(player, "apps", `${id}-web.wasm`), wasm);
    const entry = packaged.find(app => app.id === id);
    assert.ok(entry, `packaged app ${id}`);
    catalog.push({
      ...entry,
      wasmSha256: createHash("sha256").update(wasm).digest("hex"),
    });
  }
  await writeFile(join(player, "catalog.json"), JSON.stringify(catalog));
  return stage;
}
const root = await stagePlayer();
const mime = { svg: "image/svg+xml", html: "text/html", mjs: "text/javascript", css: "text/css", wasm: "application/wasm", json: "application/json" };
const assets = {
  async fetch(req) {
    const path = new URL(req.url).pathname;
    assert.ok(path.startsWith("/try/player/") || path.startsWith("/try/community/") ||
      path.startsWith("/try/platforms/") || path.startsWith("/try/store/") || path === "/try/runtime.mjs", req.url);
    const file = root + (path.endsWith("/") ? path + "index.html" : path);
    return new Response(await readFile(file), { headers: { "content-type": mime[file.split(".").pop()] } });
  },
};
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || "chromium" });


async function exercise(width) {
  const context = await browser.newContext({ viewport: { width, height: 860 }, serviceWorkers: "block" });
  const errors = [];
  try {
    await context.routeWebSocket("**/*", socket => socket.close());
    await context.route("**/*", async route => {
      const req = route.request();
      if (new URL(req.url()).origin !== origin || req.method() !== "GET") return route.abort();
      try {
        const response = await starterResponse(new Request(req.url()), assets);
        await route.fulfill({
          status: response.status, headers: Object.fromEntries(response.headers),
          body: Buffer.from(await response.arrayBuffer()),
        });
      } catch {
        return route.fulfill({ status: 404, body: "Not found in fixture" });
      }
    });
    const page = await context.newPage();
    page.on("pageerror", error => errors.push(error.message));
    page.setDefaultTimeout(15000);
    const ready = () => page.waitForSelector('body[data-state="ready"]');
    const command = async text => {
      const entry = page.getByRole("textbox", { name: "Command", exact: true });
      await entry.fill(text);
      await entry.press("Enter");
    };
    const records = async () => JSON.parse(await page.locator("#records").textContent());
    const plays = page.getByRole("button", { name: /^Play \d+-\d+ / });
    await page.goto(url);
    await ready();
    await command("new 42 2 13");
    await plays.first().waitFor();
    assert.equal(await page.getByRole("button", { name: "Play tile", exact: true }).count(), 0);
    const before = await records();
    await command("play 99");
    assert.match((await records()).last_msg, /^ERROR: unknown_tile/);
    assert.deepEqual((await records()).tiles_held, before.tiles_held);
    const move = await plays.first().getAttribute("data-action");
    assert.match(move, /^play \d+-\d+ /);
    await plays.first().click();
    await page.waitForFunction(() => JSON.parse(document.querySelector("#records").textContent).turn === "p2");
    const after = await records();
    assert.equal(after.steps, before.steps + 1);
    assert.deepEqual(after.tiles_held, [14, 15]);
    assert.equal(await plays.count(), 0, "waiting p1 has no legal-play controls");
    await page.waitForFunction(m => Object.entries(localStorage).some(([key, value]) => {
      if (!key.startsWith("id-activity/v1/mexican-train")) return false;
      try { return JSON.parse(JSON.parse(value).state).moves?.includes("p1 " + m); }
      catch { return false; }
    }), move);
    await page.reload();
    await ready();
    const reopened = await records();
    assert.deepEqual(reopened.trains, after.trains);
    assert.deepEqual(reopened.tiles_held, after.tiles_held);
    assert.equal(reopened.turn, "p2");
    assert.equal(await plays.count(), 0);
    await command("as spectator");
    assert.equal(await plays.count(), 0);
    assert.equal(await page.getByText(/^your hand:/).count(), 0);
    assert.deepEqual(errors, []);
    console.log("Mexican Train legal play and save verified at", width);
  } finally {
    await context.close();
  }
}
try {
  for (const width of [1363, 390]) await exercise(width);
} finally {
  await browser.close();
  await rm(root, { recursive: true, force: true });
}
