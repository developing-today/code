// Run after the subnet-cidr and resistor-code WASM modules are built in
// starter-tools.nix with browser=true. This stages the real player sources.
// Oracle: the staged player restores the committed tool command and result
// together after a cold reload, while reset/invalid edits do not replace it.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { cp, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";

const base = "https://id.test/try/player/";
const ids = ["subnet-cidr", "resistor-code"];
async function stagePlayer() {
  await mkdir("built", { recursive: true });
  const stage = await mkdtemp("built/tool-restore-");
  const player = join(stage, "try/player");
  await mkdir(join(player, "apps"), { recursive: true });
  await cp("player", player, { recursive: true });
  await cp("community", join(stage, "try/community"), { recursive: true });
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
    const source = `../id/examples/roc-web-wasm/web/apps/${id}-web.wasm`;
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
const mime = { html: "text/html", mjs: "text/javascript", css: "text/css", wasm: "application/wasm", json: "application/json" };
const assets = {
  async fetch(req) {
    const path = new URL(req.url).pathname;
    assert.ok(path.startsWith("/try/player/") || path.startsWith("/try/community/") ||
      path.startsWith("/try/store/") || path === "/try/runtime.mjs", req.url);
    const file = root + (path.endsWith("/") ? path + "index.html" : path);
    return new Response(await readFile(file), { headers: { "content-type": mime[file.split(".").pop()] } });
  },
};
if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({ executablePath: process.env.CHROME_BIN || "chromium" });

async function exercise() {
  // A separate context has a clean local activity store and no starter-list
  // cleanup script, so reload exercises the actual committed recovery path.
  const page = await browser.newPage({ viewport: { width: 1363, height: 900 } });
  page.setDefaultTimeout(15000);
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", message => {
    if (message.type() === "error") errors.push("console · " + message.text());
  });
  await page.route("**/*", async route => {
    const url = route.request().url();
    try {
      const response = await starterResponse(new Request(url), assets);
      await route.fulfill({
        status: response.status,
        headers: Object.fromEntries(response.headers),
        body: Buffer.from(await response.arrayBuffer()),
      });
    } catch (error) {
      errors.push(url + " · " + error.message);
      await route.abort();
    }
  });
  const open = async id => {
    await page.goto(base + "?app=" + encodeURIComponent(id));
    await page.waitForFunction(
      () => ["ready", "error"].includes(document.body.dataset.state),
      null,
      { timeout: 15000 },
    ).catch(() => {});
    const state = await page.getAttribute("body", "data-state");
    const status = await page.locator("#status").textContent().catch(() => "");
    assert.equal(state, "ready", `${id} · state=${state} · ${status} · ${errors.join("; ")}`);
    assert.ok(await page.locator(".tool-form").count(), id + " form");
  };
  const records = async () => JSON.parse(await page.textContent("#records"));
  const activeJob = async () => page.locator(".tool-jobs button[aria-pressed=true]").textContent();
  const submit = () => page.locator(".tool-form form button[type=submit]").click();
  const waitForToolCommand = async (id, command) => {
    try {
      await page.waitForFunction(
        ({ id, command }) => Object.entries(localStorage).some(([key, text]) => {
          if (!key.startsWith("id-activity/v1/" + id)) return false;
          try { return JSON.parse(text).toolCommand === command; }
          catch { return false; }
        }),
        { id, command },
      );
    } catch (error) {
      const entries = await page.evaluate(() => Object.entries(localStorage)
        .filter(([key]) => key.startsWith("id-activity/v1/"))
        .map(([key, text]) => ({ key, text: text.slice(0, 2000) })));
      console.log("TOOL_ACTIVITY_DEBUG", JSON.stringify(entries));
      console.log("TOOL_RECORD_DEBUG", JSON.stringify(await records()));
      throw error;
    }
  };

  try {
    await open("subnet-cidr");
    await page.getByLabel("Address and prefix").fill("192.0.2.129/26");
    await submit();
    await page.waitForFunction(() => JSON.parse(document.querySelector("#records").textContent)
      .lines.includes("Network: 192.0.2.128/26"));
    await waitForToolCommand("subnet-cidr", "cidr 192.0.2.129/26");
    const subnetResult = (await records()).lines;
    assert.ok(subnetResult.includes("Broadcast: 192.0.2.191"));

    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await activeJob(), "Network");
    assert.equal(await page.getByLabel("Address and prefix").inputValue(), "192.0.2.129/26");
    assert.deepEqual((await records()).lines, subnetResult);
    await submit();
    await page.waitForFunction(() => JSON.parse(document.querySelector("#records").textContent)
      .lines.includes("Network: 192.0.2.128/26"));

    await page.getByLabel("Address and prefix").fill("not-a-network");
    await submit();
    await page.waitForFunction(() => JSON.parse(document.querySelector("#records").textContent).ok === false);
    assert.deepEqual((await records()).lines, subnetResult, "invalid CIDR keeps the previous result");
    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await page.getByLabel("Address and prefix").inputValue(), "192.0.2.129/26");

    await open("resistor-code");
    await page.getByRole("button", { name: "Value to colours", exact: true }).click();
    await page.getByLabel("Ohms").fill("2200");
    await submit();
    await page.waitForFunction(() => JSON.parse(document.querySelector("#records").textContent)
      .lines.includes("Resistance: 2200 Ω"));
    await waitForToolCommand("resistor-code", "encode 2200");
    const resistorResult = (await records()).lines;
    assert.ok(resistorResult.includes("Tolerance: ±5%"));

    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await activeJob(), "Value to colours");
    assert.equal(await page.getByLabel("Ohms").inputValue(), "2200");
    assert.deepEqual((await records()).lines, resistorResult);

    // Reset returns to the example without overwriting the saved result or
    // turning an unsubmitted starter value into a new recovery input.
    await page.locator(".tool-form .tool-reset").click();
    assert.equal(await page.getByLabel("Ohms").inputValue(), "4700");
    assert.deepEqual((await records()).lines, resistorResult);
    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await page.getByLabel("Ohms").inputValue(), "2200");

    await page.getByLabel("Ohms").fill("473");
    await submit();
    await page.waitForFunction(() => JSON.parse(document.querySelector("#records").textContent).ok === false);
    assert.deepEqual((await records()).lines, resistorResult, "invalid resistance keeps the previous result");
    await page.reload();
    await page.waitForSelector('body[data-state="ready"]');
    assert.equal(await activeJob(), "Value to colours");
    assert.equal(await page.getByLabel("Ohms").inputValue(), "2200");
    assert.deepEqual((await records()).lines, resistorResult);
    assert.deepEqual(errors, []);
    console.log("TOOL_RESTORE_OK subnet-cidr/resistor-code · submitted inputs, job selection, result, reset and invalid input");
  } finally {
    await page.close();
  }
}

try {
  await exercise();
} finally {
  await browser.close();
  await rm(root, { recursive: true, force: true });
}
