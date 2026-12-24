#!/usr/bin/env node
/**
 * Real headless Google Chrome screenshot capture utility for ID Store,
 * Super Arcade/Warehouse, Multi-Replay Overlay, and app cabinet previews.
 *
 * Argument contract (#3352):
 *   node scripts/capture-app-screenshots.mjs [--out <dir>] [--only <id1,id2>]
 *   Unknown flags or stray positionals exit with code 2.
 */

import http from "node:http";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { extname, join, resolve } from "node:path";
import { chromePath, launchChrome, cdpConnect } from "../test/replay-browser.mjs";

const EXPLORER_ROOT = resolve(import.meta.dirname, "..");
const REPO_ROOT = resolve(EXPLORER_ROOT, "../..");
const DEFAULT_OUT = join(REPO_ROOT, "doc/roc-arcade-program/media/screenshots");

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".wasm": "application/wasm",
  ".webmanifest": "application/manifest+json",
};

function parseArgs(argv) {
  let outDir = DEFAULT_OUT;
  let only = null;
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--out" && i + 1 < argv.length) {
      outDir = resolve(argv[++i]);
    } else if (arg === "--only" && i + 1 < argv.length) {
      only = new Set(argv[++i].split(",").map((s) => s.trim()).filter(Boolean));
    } else {
      console.error(`Usage: node scripts/capture-app-screenshots.mjs [--out <dir>] [--only <id1,id2>] (unexpected: ${arg})`);
      process.exit(2);
    }
  }
  return { outDir, only };
}

function resolveStatic(pathname) {
  // Minimal mock routes for static previews of Store, Super, and Player.
  const clean = pathname.split("?")[0];
  if (clean.startsWith("/try/store/")) {
    const rel = clean.slice("/try/store/".length) || "index.html";
    if (rel === "api" || rel === "catalog" || rel === "api/catalog") return { json: buildMockStoreCatalog() };
    if (rel === "runtime.mjs") {
      return {
        js: `export const WebWasmApp = {
  async load() {
    let cur = "";
    const list = [];
    return {
      update(_pid, cmd) {
        if (cmd === "clear") { list.length = 0; cur = ""; }
        else if (cmd.startsWith("add\\t")) {
          const id = cmd.split("\\t")[1];
          list.push(id);
          if (!cur) cur = id;
        } else if (cmd.startsWith("select\\t")) {
          cur = cmd.split("\\t")[1];
        }
      },
      snapshot() { return cur || list[0] || ""; },
      records() { return { launch: cur || list[0] || "" }; },
    };
  },
};
`,
      };
    }
    const candidate = join(EXPLORER_ROOT, "store", rel);
    if (existsSync(candidate)) return { file: candidate };
  }
  if (clean.startsWith("/try/super/")) {
    const rel = clean.slice("/try/super/".length) || "index.html";
    const candidate = join(EXPLORER_ROOT, "super", rel);
    if (existsSync(candidate)) return { file: candidate };
  }
  if (clean.startsWith("/try/player/")) {
    const rel = clean.slice("/try/player/".length) || "index.html";
    if (rel === "catalog.json") {
      const pkg = JSON.parse(readFileSync(join(EXPLORER_ROOT, "src/packaged.json"), "utf8"));
      return { json: pkg.filter((r) => !r.service) };
    }
    const candidate = join(EXPLORER_ROOT, "player", rel);
    if (existsSync(candidate)) return { file: candidate };
    const webFallback = join(REPO_ROOT, "pkgs/id/examples/roc-web-wasm/web", rel);
    if (existsSync(webFallback)) return { file: webFallback };
  }
  if (clean.startsWith("/try/community/")) {
    const rel = clean.slice("/try/community/".length);
    const candidate = join(EXPLORER_ROOT, "community", rel);
    if (existsSync(candidate)) return { file: candidate };
  }
  if (clean.startsWith("/try/src/")) {
    const rel = clean.slice("/try/src/".length);
    const candidate = join(EXPLORER_ROOT, "src", rel);
    if (existsSync(candidate)) return { file: candidate };
  }
  if (clean === "/try/runtime.mjs") {
    const candidate = join(REPO_ROOT, "pkgs/id/examples/roc-web-wasm/web/runtime.mjs");
    if (existsSync(candidate)) return { file: candidate };
  }
  return null;
}

function buildMockStoreCatalog() {
  const packaged = JSON.parse(readFileSync(join(EXPLORER_ROOT, "src/packaged.json"), "utf8"));
  const listings = packaged.map((row) => ({
    id: row.id,
    namespace: "id",
    name: row.id,
    title: row.title,
    version: row.version,
    description: row.description,
    kind: row.service ? "service" : "app",
    shards: 1,
    featured: row.qualityTier === "featured",
    platforms: row.platforms,
    permissions: row.permissions ?? [],
    required: row.service ? [] : ["WebAssembly"],
    optional: row.permissions ?? [],
    pages: [],
    image: "",
    video: "",
    topology: "local",
    capacity: null,
    audience: "",
    degraded: "",
    asset: null,
    filename: null,
    surface: row.surface ?? "text",
    launch: `/try/player/?app=${encodeURIComponent(row.id)}`,
    category: row.category,
    genres: row.genres,
    tags: row.tags,
    playStyle: row.playStyle,
    era: row.era,
    players: row.players,
    mechanics: row.mechanics,
    hasReplayOverlay: row.hasReplayOverlay,
    hasProgression: row.hasProgression,
    graphIntegrated: row.graphIntegrated,
    qualityTier: row.qualityTier,
    qualityScore: row.qualityScore,
    cabinetIcon: row.cabinetIcon,
    screenshot: row.screenshot,
  }));
  return {
    actor: { guest: true, id: "preview-guest", admin: false },
    listings,
    aliases: {},
    library: [],
    namespaces: [],
    saved: [],
    pins: [],
    following: [],
    groups: [],
  };
}

function renderCabinetGalleryHtml(packaged) {
  const featured = packaged
    .filter((r) => r.qualityTier === "featured" || r.hasReplayOverlay || r.graphIntegrated)
    .slice(0, 36);
  const cards = featured
    .map((r) => {
      const tags = (r.genres ?? []).slice(0, 3).map((t) => `<span class="tag">${t}</span>`).join("");
      const badge = r.qualityTier === "featured" ? `<span class="badge">FEATURED</span>` : "";
      return `<div class="cab">
        <img src="/try/store/cabinet-icons/${r.id}.svg" alt="${r.title}" width="64" height="80"/>
        <div class="meta">
          <div class="row"><strong>${r.title}</strong>${badge}</div>
          <small>${r.id} · ${r.playStyle ?? "solo"} · ${r.players ?? "1"}p</small>
          <div class="tags">${tags}</div>
        </div>
      </div>`;
    })
    .join("\n");
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8"/>
<title>ROC Arcade Cabinet Showcase</title>
<style>
  body { margin: 0; font-family: ui-sans-serif, system-ui, sans-serif; background: #0a101c; color: #e8eef7; padding: 28px; }
  h1 { margin: 0 0 6px; font-size: 24px; letter-spacing: 0.02em; }
  p { margin: 0 0 20px; color: #9ab0cc; font-size: 13px; }
  .grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 12px; }
  .cab { display: flex; gap: 12px; align-items: center; background: #111b2e; border: 1px solid #243554; border-radius: 10px; padding: 10px; }
  .cab img { flex-shrink: 0; border-radius: 4px; }
  .row { display: flex; align-items: center; gap: 8px; }
  .badge { font-size: 9px; font-weight: 700; padding: 2px 5px; border-radius: 4px; background: #78f0bd; color: #0a101c; }
  small { color: #7e98ba; font-size: 11px; display: block; margin: 2px 0 6px; }
  .tags { display: flex; gap: 4px; flex-wrap: wrap; }
  .tag { font-size: 10px; padding: 1px 6px; border-radius: 99px; background: #1b2d4d; color: #9bd6ff; border: 1px solid #2b4570; }
</style>
</head>
<body>
  <h1>ROC Arcade &amp; Warehouse — Featured Cabinet Gallery</h1>
  <p>Bespoke mini arcade cabinet SVG icons, genres, play styles &amp; ID Graph flags (${packaged.length} total packaged apps).</p>
  <div class="grid">${cards}</div>
</body>
</html>`;
}

function renderReplayOverlayDemoHtml() {
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8"/>
<title>Simultaneous Multi-Replay Overlay Demo</title>
<link rel="stylesheet" href="/try/player/replay.css"/>
<style>
  body { margin: 0; padding: 20px 24px; background: #090e18; color: #e8eef7; font-family: ui-sans-serif, system-ui, sans-serif; }
  h1 { margin: 0 0 6px; font-size: 20px; }
  p { margin: 0 0 12px; color: #9ab0cc; font-size: 13px; }
  #host { max-width: 960px; }
</style>
</head>
<body>
  <h1>Simultaneous Multi-Attempt Replay Overlay (Echo Spire Sample)</h1>
  <p>8 simultaneous player/attempt ghosts layered on the same stage with death markers, speed control, scrubber &amp; filters.</p>
  <div id="host"></div>
  <script type="module">
    import { mountReplayOverlay } from "/try/player/replay-overlay.mjs";
    const mkFrames = (len, fn) => Array.from({ length: len }, (_, t) => {
      const [x, y] = fn(t);
      return { tick: t, x: Number(x.toFixed(2)), y: Number(y.toFixed(2)), state: t > 0 ? "run" : "start" };
    });
    const runs = [
      { attemptId: "att-1", playerId: "p1", label: "Attempt #1", seed: 0, frames: mkFrames(14, (t) => [1 + t * 0.45, 10 - (t < 7 ? t * 0.45 : 3.15 - (t - 7) * 0.5)]), outcome: { kind: "failed", tick: 13, x: 6.85, y: 10.0, cause: "spike" } },
      { attemptId: "att-2", playerId: "p2", label: "Attempt #2", seed: 0, frames: mkFrames(19, (t) => [1 + t * 0.48, 9.5 - Math.abs(Math.sin(t * 0.35)) * 4.2]), outcome: { kind: "failed", tick: 18, x: 9.64, y: 9.3, cause: "saw" } },
      { attemptId: "att-3", playerId: "p1", label: "Attempt #3", seed: 0, frames: mkFrames(24, (t) => [1 + t * 0.5, 9 - Math.sin(t * 0.28) * 3.8]), outcome: { kind: "failed", tick: 23, x: 12.5, y: 8.6, cause: "laser" } },
      { attemptId: "att-4", playerId: "p3", label: "Attempt #4", seed: 0, frames: mkFrames(27, (t) => [1 + t * 0.5, 8.2 - Math.cos(t * 0.3) * 2.8]), outcome: { kind: "failed", tick: 26, x: 14.0, y: 8.3, cause: "spike" } },
      { attemptId: "att-5", playerId: "p2", label: "Attempt #5", seed: 0, frames: mkFrames(31, (t) => [1 + t * 0.49, 7.6 - Math.sin(t * 0.25) * 3.2]), outcome: { kind: "failed", tick: 30, x: 15.7, y: 4.5, cause: "saw" } },
      { attemptId: "att-6", playerId: "p1", label: "Attempt #6", seed: 0, frames: mkFrames(35, (t) => [1 + t * 0.48, 6.8 - Math.sin(t * 0.22) * 3.0]), outcome: { kind: "failed", tick: 34, x: 17.3, y: 4.0, cause: "laser" } },
      { attemptId: "att-7", playerId: "p3", label: "Attempt #7", seed: 0, frames: mkFrames(38, (t) => [1 + t * 0.47, 6.2 - Math.cos(t * 0.2) * 2.5]), outcome: { kind: "failed", tick: 37, x: 18.4, y: 5.1, cause: "saw" } },
      { attemptId: "att-8", playerId: "p1", label: "Attempt #8 (CLEAR!)", seed: 0, frames: mkFrames(42, (t) => [1 + t * 0.47, 8.0 - Math.sin(t * 0.16) * 4.8]), outcome: { kind: "cleared" } },
    ];
    mountReplayOverlay(document.getElementById("host"), runs, { title: "Echo Spire · Stage 3 (8 Simultaneous Attempts)", initialSpeed: 4 });
    const sc = document.querySelector(".replay-scrubber");
    if (sc) {
      sc.value = "32";
      sc.dispatchEvent(new Event("input"));
    }
  </script>
</body>
</html>`;
}

async function waitFor(ms) {
  return new Promise((r) => setTimeout(r, ms));
}

async function capturePage(page, url, outPath, { width = 1280, height = 800, settleMs = 700, evalBefore = null } = {}) {
  await page.call("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false });
  await page.call("Page.navigate", { url });
  await waitFor(settleMs);
  if (evalBefore) {
    await page.call("Runtime.evaluate", { expression: evalBefore, awaitPromise: true });
    await waitFor(400);
  }
  const { data } = await page.call("Page.captureScreenshot", { format: "png" });
  const buf = Buffer.from(data, "base64");
  if (buf.length < 4096) {
    throw new Error(`Screenshot ${outPath} suspiciously small (${buf.length} bytes)`);
  }
  writeFileSync(outPath, buf);
  return buf.length;
}

async function main() {
  const { outDir, only } = parseArgs(process.argv.slice(2));
  if (!chromePath) {
    console.error("Google Chrome not found; cannot capture screenshots.");
    process.exit(1);
  }
  mkdirSync(outDir, { recursive: true });
  const packaged = JSON.parse(readFileSync(join(EXPLORER_ROOT, "src/packaged.json"), "utf8"));

  const server = http.createServer((req, res) => {
    const pathname = (req.url || "/").split("?")[0];
    if (pathname === "/__gallery__") {
      res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
      res.end(renderCabinetGalleryHtml(packaged));
      return;
    }
    if (pathname === "/__replay_overlay__") {
      res.writeHead(200, { "content-type": "text/html; charset=utf-8" });
      res.end(renderReplayOverlayDemoHtml());
      return;
    }
    const hit = resolveStatic(pathname);
    if (!hit) {
      res.writeHead(404);
      res.end("Not found");
      return;
    }
    if (hit.js !== undefined) {
      res.writeHead(200, { "content-type": "text/javascript; charset=utf-8" });
      res.end(hit.js);
      return;
    }
    if (hit.json !== undefined) {
      res.writeHead(200, { "content-type": "application/json; charset=utf-8" });
      res.end(JSON.stringify(hit.json));
      return;
    }
    res.writeHead(200, { "content-type": MIME[extname(hit.file)] || "application/octet-stream" });
    res.end(readFileSync(hit.file));
  });

  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const baseUrl = `http://127.0.0.1:${server.address().port}`;
  const userData = mkdtempSync(join(tmpdir(), "roc-shots-"));
  let chrome = null;
  let browser = null;
  let page = null;
  try {
    chrome = launchChrome(userData);
    const browserWs = await chrome.ready;
    browser = await cdpConnect(browserWs);
    const { targetId } = await browser.call("Target.createTarget", { url: "about:blank" });
    const targetWs = browserWs.replace(/\/devtools\/browser\/.*$/, `/devtools/page/${targetId}`);
    page = await cdpConnect(targetWs);
    await page.call("Page.enable");
    await page.call("Runtime.enable");

    const targets = [
      { id: "cabinet-gallery", url: `${baseUrl}/__gallery__`, width: 1280, height: 1120, settleMs: 600 },
      { id: "replay-overlay-demo", url: `${baseUrl}/__replay_overlay__`, width: 1020, height: 740, settleMs: 700 },
      { id: "store-launchpad", url: `${baseUrl}/try/store/?id=echo-spire`, width: 1280, height: 860, settleMs: 1200 },
      { id: "super-reception", url: `${baseUrl}/try/super/`, width: 1280, height: 820, settleMs: 1200 },
      { id: "super-arcade-menu", url: `${baseUrl}/try/super/`, width: 1280, height: 820, settleMs: 1200, evalBefore: "document.getElementById('menu')?.click()" },
    ].filter((t) => !only || only.has(t.id));

    const results = [];
    for (const t of targets) {
      const outPath = join(outDir, `${t.id}.png`);
      const bytes = await capturePage(page, t.url, outPath, t);
      results.push({ id: t.id, outPath, bytes });
      console.log(`captured ${t.id}: ${bytes} bytes -> ${outPath}`);
    }
    if (results.length === 0) {
      console.error("No matching screenshot targets.");
      process.exit(2);
    }
  } finally {
    try { page?.close(); } catch {}
    try { browser?.close(); } catch {}
    await chrome?.close();
    try { server.close(); } catch {}
    rmSync(userData, { recursive: true, force: true });
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
