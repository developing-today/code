// Run from pkgs/id-explorer after building the starter assets. Every context
// is a clean device and only the graph and its static Activity modules may load. No feed calls.
import assert from "node:assert/strict";
import { readFile, writeFile } from "node:fs/promises";
import { chromium } from "playwright-core";
import { starterResponse } from "../src/starter.ts";

const home = "https://id.test/try/graph/";
const allowed = new Map([
  [home, ["index.html", "text/html; charset=utf-8"]],
  [home + "graph.css", ["graph.css", "text/css"]],
  [home + "app.mjs", ["app.mjs", "text/javascript"]],
  [new URL("../community/activity.css", home).href, ["../community/activity.css", "text/css"]],
]);
for (const module of ["activity","discussion","recents","target"]) {
  const file = "../community/" + module + ".mjs";
  allowed.set(new URL(file, home).href, [file, "text/javascript"]);
}
const assets = {
  async fetch(request) {
    const [file, mime] = allowed.get(request.url);
    return new Response(await readFile("built/try/graph/" + file), {
      headers: { "content-type": mime },
    });
  },
};

async function device(browser, width, run) {
  const errors = [];
  const page = await browser.newPage({
    viewport: { width, height: 830 }, serviceWorkers: "block",
  });
  page.setDefaultTimeout(10000);
  page.on("pageerror", error => errors.push(error.message));
  page.on("websocket", socket => errors.push("Unexpected socket " + socket.url()));
  await page.route("**/*", async route => {
    const req = route.request();
    try {
      assert.equal(req.method(), "GET");
      assert.ok(allowed.has(req.url()), "Unexpected request " + req.url());
      const response = await starterResponse(new Request(req.url(), {
        headers: await req.allHeaders(),
      }), assets);
      assert.ok(response.ok);
      await route.fulfill({
        headers: Object.fromEntries(response.headers),
        body: Buffer.from(await response.arrayBuffer()),
      });
    } catch (error) {
      errors.push(String(error));
      await route.abort();
    }
  });
  try {
    await page.goto(home);
    await run(page);
    assert.deepEqual(errors, []);
  } catch (error) {
    console.error("Graph browser", width, errors, (await page.locator("body").innerText()).slice(-1000));
    throw error;
  } finally {
    await page.close();
  }
}

async function checkWidth(page) {
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth),
    "Horizontal overflow at " + page.viewportSize().width);
}

async function download(page, selector) {
  const [file] = await Promise.all([page.waitForEvent("download"), page.click(selector)]);
  return readFile(await file.path());
}

function openPack(page, name, buffer) {
  return page.setInputFiles("#open", { name, buffer, mimeType: "application/octet-stream" });
}

const files = [
  { name: "First.txt", mimeType: "text/plain", buffer: Buffer.from("First private text\n") },
  { name: "Second 墨.txt", mimeType: "text/plain", buffer: Buffer.from("Second private text 🌱") },
];
const relation = "cites";
const note = "See the second file for details.";

async function checkGraph(page) {
  for (const file of files) await page.locator("#list").filter({ hasText: file.name }).waitFor();
  for (const value of [relation, note]) {
    await page.locator("#relations").filter({ hasText: value }).waitFor();
  }
  await checkWidth(page);
}

// Independent wire oracle. References stop at
// the canonical header and the complete pack adds only the sorted bytes.
function parsePack(bytes, version = 1) {
  const magic = Buffer.from("id.graph-pack/v" + version + "\n");
  assert.deepEqual(bytes.subarray(0, magic.length), magic);
  const start = magic.length + 4;
  const end = start + bytes.readUInt32BE(magic.length);
  const header = JSON.parse(bytes.subarray(start, end).toString());
  return { header, contents: bytes.subarray(end) };
}

function inspect(bytes, full, from, to) {
  const { header, contents } = parsePack(bytes);
  assert.equal(header.full, full);
  const objects = Object.values(header.objects);
  assert.equal(objects.length, 3);
  assert.equal(header.objects[from].label, files[0].name);
  assert.equal(header.objects[to].label, files[1].name);
  assert.deepEqual(objects.find(obj => obj.kind === "link"), { kind: "link", from, to, relation, note });
  const byHash = objects.filter(obj => obj.kind === "file").sort((a, b) => a.hash < b.hash ? -1 : 1);
  const payload = byHash.map(obj => files.find(file => file.name === obj.label).buffer);
  assert.deepEqual(contents, full ? Buffer.concat(payload) : Buffer.alloc(0));
  return header.objects;
}

async function exercise(browser, width) {
  let refs, full;
  await device(browser, width, async page => {
    await checkWidth(page);
    await page.setInputFiles("#files", files);
    await page.locator("#list").filter({ hasText: files[1].name }).waitFor();
    const [from] = await page.selectOption("#from", { index: 0 });
    const [to] = await page.selectOption("#to", { index: 1 });
    assert.notEqual(from, to);
    await page.fill("#relation", relation);
    await page.fill("#note", note);
    await page.click("#link");
    await checkGraph(page);
    refs = await download(page, "#refs");
    full = await download(page, "#full");
    assert.deepEqual(inspect(refs, false, from, to), inspect(full, true, from, to));
  });
  await device(browser, width, async page => {
    await openPack(page, "references.idpack", refs);
    await checkGraph(page);
    const missing = page.locator("#missing").filter({ hasText: "2 missing" });
    await missing.waitFor();

    // Fail at the last byte. Even the first valid payload must remain absent.
    const damaged = Buffer.from(full);
    damaged[damaged.length - 1] ^= 1;
    await openPack(page, "damaged.idpack", damaged);
    await page.locator('#status[data-state="error"]').waitFor();
    assert.ok(await missing.isVisible());
    assert.deepEqual(await download(page, "#refs"), refs);

    await openPack(page, "complete.idpack", full);
    await missing.waitFor({ state: "hidden" });
    await checkGraph(page);
    assert.deepEqual(await download(page, "#full"), full);
  });
  console.log("Verified Graph at width", width);
  return full;
}

async function exerciseProperties(browser, width) {
  let full, refs;
  await device(browser, width, async page => {
    await page.setInputFiles("#files", files);
    await page.locator("#list").filter({ hasText: files[1].name }).waitFor();
    const [a] = await page.selectOption("#from", { index: 0 });
    const [b] = await page.selectOption("#to", { index: 1 });
    const [from, to] = [a, b].sort();
    await page.selectOption("#direction", "undirected");
    await page.fill("#relation", "related");
    for (const [source, target] of [[to, from], [from, to]]) {
      await page.selectOption("#from", source);
      await page.selectOption("#to", target);
      await page.click("#link");
      assert.equal(await page.locator("#relations button").count(), 1);
    }
    await page.click("#relations button");
    await page.click("#editing summary");
    await page.fill("#key", "weight");
    await page.selectOption("#type", "integer");
    await page.fill("#value", "9007199254740992");
    await page.click("#save-property");
    await page.locator('#status[data-state="error"]').waitFor();
    assert.equal(await page.locator("#properties button").count(), 0);
    await page.fill("#value", "8");
    await page.click("#save-property");
    await page.click("#properties button");
    await page.click("#editing summary");
    await page.fill("#key", "verified");
    await page.selectOption("#type", "boolean");
    await page.selectOption("#boolean", "false");
    await page.click("#save-property");
    await page.click("#properties button");
    await page.click("#subject");
    assert.equal(await page.locator("#name").textContent(), "weight = 8");
    await checkWidth(page);
    refs = await download(page, "#refs");
    full = await download(page, "#full");
    const objects = parsePack(full, 2).header.objects;
    assert.deepEqual(parsePack(refs, 2).header.objects, objects);
    assert.equal(parsePack(refs, 2).contents.length, 0);
    assert.equal(Object.keys(objects).length, 5);
    const [edgeId, edge] = Object.entries(objects).find(([, o]) => o.kind === "link");
    assert.deepEqual(edge, { kind: "link", from, to, relation: "related", note: "", undirected: true });
    const [weightId, weight] = Object.entries(objects).find(([, o]) => o.key === "weight");
    assert.deepEqual(weight, { kind: "property", subject: edgeId, key: "weight", value: 8 });
    assert.deepEqual(Object.values(objects).find(o => o.key === "verified"),
      { kind: "property", subject: weightId, key: "verified", value: false });
  });
  await device(browser, width, async page => {
    await openPack(page, "properties.idpack", refs);
    await page.locator("#relations").filter({ hasText: "↔" }).waitFor();
    await page.click("#relations button");
    await page.click("#properties button");
    assert.ok(await page.locator("#properties button").filter({ hasText: "verified = false" }).isVisible());
    await checkWidth(page);
    assert.deepEqual(await download(page, "#refs"), refs);
    await openPack(page, "complete.idpack", full);
    assert.deepEqual(await download(page, "#full"), full);
  });
  console.log("Verified properties and shared links at width", width);
  return full;
}

if (process.env.ID_BROWSER_FONTS) process.env.FONTCONFIG_FILE = process.env.ID_BROWSER_FONTS;
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_PATH || process.env.CHROME_BIN });
try {
  const full = await exercise(browser, 1200);
  await exercise(browser, 360);
  const extended = await exerciseProperties(browser, 1200);
  await exerciseProperties(browser, 360);
  if (process.env.GRAPH_V2_OUT) await writeFile(process.env.GRAPH_V2_OUT, extended, { flag: "wx" });
  if (process.env.GRAPH_V2_IN) {
    const fixture = await readFile(process.env.GRAPH_V2_IN);
    assert.equal(parsePack(fixture, 2).header.full, true);
    await device(browser, 360, async page => {
      await openPack(page, "cli-v2.idpack", fixture);
      await page.locator('#status[data-state="ok"]').waitFor();
      await checkWidth(page);
      assert.deepEqual(await download(page, "#full"), fixture);
    });
  }
  if (process.env.GRAPH_BROWSER_IN) {
    const fixture = await readFile(process.env.GRAPH_BROWSER_IN);
    const { header } = parsePack(fixture);
    assert.equal(header.full, true);
    const objects = Object.values(header.objects);
    const inputs = objects.filter(obj => obj.kind === "file");
    assert.equal(inputs.length, 2);
    assert.notEqual(inputs[0].hash, inputs[1].hash);
    assert.equal(objects.length, 3);
    const edge = objects.find(obj => obj.kind === "link");
    await device(browser, 360, async page => {
      await openPack(page, "cli.idpack", fixture);
      for (const file of inputs) await page.locator("#list").filter({ hasText: file.label }).waitFor();
      await page.locator("#relations").filter({ hasText: edge.relation }).waitFor();
      await checkWidth(page);
      assert.deepEqual(await download(page, "#full"), fixture);
    });
  }
  if (process.env.GRAPH_BROWSER_OUT) await writeFile(process.env.GRAPH_BROWSER_OUT, full, { flag: "wx" });
} finally {
  await browser.close();
}
