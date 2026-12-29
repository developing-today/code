// Read-only ephemeral 127.0.0.1:0 static HTTP server + Playwright Chromium helper.
// Serves real repository source files directly without mutating any repo files.

import http from "node:http";
import { existsSync, readFileSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
export const ID_EXPLORER_DIR = path.resolve(here, "../../..");
export const PKGS_DIR = path.resolve(ID_EXPLORER_DIR, "..");
export const SPRITE_STUDIO_DIR = path.join(PKGS_DIR, "id", "apps", "sprite-studio", "studio");
export const ID_PACKAGES_DIR = path.join(PKGS_DIR, "id", "packages");
export const ROC_WEB_DIR = path.join(PKGS_DIR, "id", "examples", "roc-web-wasm", "web");

const MIME = {
  ".html": "text/html; charset=utf-8",
  ".mjs": "application/javascript; charset=utf-8",
  ".js": "application/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".wasm": "application/wasm",
  ".txt": "text/plain; charset=utf-8",
};

const EMPTY_WASM = Buffer.from([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

// Lightweight WASM host boundary adapter for Aurora Reach Free Sail in Chromium
// when prebuilt aurora-reach-web.wasm is not on disk. The real reach/app.mjs,
// reach/world.mjs, reach/sprint.mjs, reach/sea.mjs, reach/index.html run unmodified.
const REACH_RUNTIME_STUB_JS = `
export const WebWasmApp = {
  async load() { return makeStubGame(); },
  async instantiate() { return makeStubGame(); },
};
function makeStubGame() {
  const st = { x: 16, y: 16, h: 0, z: 0, tx: 24, ty: 24, distance: 16, score: 0, visits: 0, message: "Clear skies." };
  const moves = [];
  window.__reachStubMoves = moves;
  window.__reachStubState = st;
  return {
    records() { return { ...st }; },
    update(_kind, line) {
      moves.push(String(line));
      if (line === "w") { st.y -= 1; st.h = 0; }
      else if (line === "d") { st.x += 1; st.h = 1; }
      else if (line === "s") { st.y += 1; st.h = 2; }
      else if (line === "a") { st.x -= 1; st.h = 3; }
      else if (String(line).startsWith("sail ")) {
        const parts = String(line).split(" ");
        const nx = Number(parts[1]), ny = Number(parts[2]);
        if (Number.isFinite(nx) && Number.isFinite(ny)) { st.x = nx; st.y = ny; }
      }
      st.visits += 1;
      st.distance = Math.abs(st.tx - st.x) + Math.abs(st.ty - st.y);
      return "";
    },
    snapshot() { return JSON.stringify({ x: st.x, y: st.y, h: st.h }); },
    restore(s) {
      try { const d = JSON.parse(s); if (Number.isFinite(d.x)) st.x = d.x; if (Number.isFinite(d.y)) st.y = d.y; } catch {}
    },
    reset() { st.x = 16; st.y = 16; st.visits = 0; },
  };
}
`;

// Lightweight WASM host boundary adapter for player/index.html + player/player.mjs
// when prebuilt apps/*.wasm files are not staged. Re-exports real runtime helpers
// from /__real_runtime__.mjs and runs real player.mjs/default-controls.mjs/hold.mjs/virtual-stick.mjs unmodified.
const PLAYER_RUNTIME_STUB_JS = `
export {
  computeWasmSha256,
  parseView,
  parseTickIntervals,
  wantsPlayers,
  encodeKeyEvent,
} from "/__real_runtime__.mjs";

const SOKOBAN_VIEW = [
  "SOKOBAN episode 1/7 Loft seed=0",
  "  #####",
  "###   #",
  "#.@$  #",
  "### $.#",
  "#.##$ #",
  "# # . #",
  "#######",
  "Moves 0 - pushes 0",
].join("\\n");

const CODENAMES_VIEW = [
  "CODENAMES  Turn 1  Red 8  Blue 8",
  "[APPLE] [RIVER] [CLOUD] [IRON]",
  "Enter clue or guess.",
].join("\\n");

export const WebWasmApp = {
  async load(_url, seed = 0n) { return makePlayerStub(seed); },
  async instantiate(_bytes, seed = 0n) { return makePlayerStub(seed); },
};

function makePlayerStub(seed = 0n) {
  const params = new URLSearchParams(location.search);
  const appId = params.get("app") || "sokoban";
  const inputs = [];
  window.__playerStubInputs = inputs;
  let moves = 0;
  const viewText = () => (appId === "codenames" ? CODENAMES_VIEW : SOKOBAN_VIEW.replace("Moves 0", "Moves " + moves));
  return {
    abiVersion() { return 2; },
    lastError() { return ""; },
    reset() { moves = 0; return viewText(); },
    update(_participant, text) {
      inputs.push(String(text));
      moves++;
      return viewText();
    },
    updateBytes(_participant, bytes) {
      const txt = new TextDecoder().decode(bytes);
      inputs.push(txt);
      moves++;
      return viewText();
    },
    sendHostEvent(ev) {
      if (ev && typeof ev === "object") inputs.push(ev.key ?? ev.type ?? JSON.stringify(ev));
      return viewText();
    },
    view() { return viewText(); },
    layout() { return ""; },
    recordsRaw() { return "{}"; },
    records() { return { appId, moves, seed: String(seed) }; },
    wantsRaw() { return "{}"; },
    wants() { return {}; },
    snapshot() { return JSON.stringify({ moves }); },
    restore(s) { try { const d = JSON.parse(s); if (Number.isFinite(d.moves)) moves = d.moves; } catch {} },
  };
}
`;

function safeJoin(root, rel) {
  const resolved = path.resolve(root, rel.replace(/^\/+/, ""));
  if (resolved !== root && !resolved.startsWith(root + path.sep)) return null;
  return resolved;
}

function resolveFilePath(pathname) {
  if (pathname === "/pkgs/id-explorer/runtime.mjs" || pathname === "/try/runtime.mjs") {
    return { stub: REACH_RUNTIME_STUB_JS, contentType: MIME[".mjs"] };
  }
  if (pathname.startsWith("/pkgs/")) {
    const file = safeJoin(PKGS_DIR, pathname.slice("/pkgs/".length));
    return file ? { file } : null;
  }
  if (pathname.startsWith("/try/sprites/")) {
    const file = safeJoin(SPRITE_STUDIO_DIR, pathname.slice("/try/sprites/".length));
    return file ? { file } : null;
  }
  if (pathname.startsWith("/id-packages/")) {
    const file = safeJoin(ID_PACKAGES_DIR, pathname.slice("/id-packages/".length));
    return file ? { file } : null;
  }
  if (pathname.startsWith("/try/")) {
    const rel = pathname.slice("/try/".length);
    const direct = safeJoin(ID_EXPLORER_DIR, rel);
    if (direct && existsSync(direct)) return { file: direct };
    const fromRoc = safeJoin(ROC_WEB_DIR, path.basename(rel));
    if (fromRoc && existsSync(fromRoc)) return { file: fromRoc };
    return direct ? { file: direct } : null;
  }
  return null;
}

export async function startStaticServer({ reachRuntimeStub = false, playerRuntimeStub = false } = {}) {
  const server = http.createServer((req, res) => {
    let pathname;
    try {
      const url = new URL(req.url || "/", "http://127.0.0.1");
      pathname = decodeURIComponent(url.pathname);
    } catch {
      res.writeHead(400, { "content-type": "text/plain; charset=utf-8" });
      res.end("Bad Request");
      return;
    }
    if (pathname.endsWith("/")) pathname += "index.html";

    // Minimal Chromium mounting harness for super/rally.mjs and super/backroom.mjs
    if (pathname === "/__e2e_harness__") {
      res.writeHead(200, { "content-type": MIME[".html"] });
      res.end(
        '<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><link rel="stylesheet" href="/pkgs/id-explorer/super/fixtures.css"></head><body><div id="host" style="width:480px;max-width:100%"></div></body></html>',
      );
      return;
    }

    // Real roc-web-wasm runtime.mjs for re-export by playerRuntimeStub
    if (pathname === "/__real_runtime__.mjs") {
      const realRuntime = path.join(ROC_WEB_DIR, "runtime.mjs");
      if (existsSync(realRuntime)) {
        res.writeHead(200, { "content-type": MIME[".mjs"] });
        res.end(readFileSync(realRuntime));
        return;
      }
    }

    // Stub non-static API endpoints for offline browser tests
    if (pathname === "/try/store/auth") {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({ google: false, signedIn: false }));
      return;
    }
    if (pathname === "/try/store/api") {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({ items: [] }));
      return;
    }
    if (pathname === "/try/player/profile") {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({}));
      return;
    }
    if (pathname === "/try/graph/api") {
      res.writeHead(200, { "content-type": "application/json" });
      res.end(JSON.stringify({ items: [], sprites: [] }));
      return;
    }

    if (playerRuntimeStub) {
      if (pathname === "/try/player/catalog.json") {
        const pkgJson = path.join(ID_EXPLORER_DIR, "src", "packaged.json");
        res.writeHead(200, { "content-type": MIME[".json"] });
        res.end(readFileSync(pkgJson));
        return;
      }
      if (pathname.startsWith("/try/player/apps/") && pathname.endsWith(".wasm")) {
        res.writeHead(200, { "content-type": MIME[".wasm"] });
        res.end(EMPTY_WASM);
        return;
      }
      if (pathname === "/try/player/runtime.mjs") {
        res.writeHead(200, { "content-type": MIME[".mjs"] });
        res.end(PLAYER_RUNTIME_STUB_JS);
        return;
      }
    }

    if (reachRuntimeStub && (pathname === "/pkgs/id-explorer/runtime.mjs" || pathname === "/try/runtime.mjs")) {
      res.writeHead(200, { "content-type": MIME[".mjs"] });
      res.end(REACH_RUNTIME_STUB_JS);
      return;
    }

    const target = resolveFilePath(pathname);
    if (!target) {
      res.writeHead(404);
      res.end("Not found");
      return;
    }
    if (target.stub && !reachRuntimeStub) {
      // Serve real roc-web-wasm runtime.mjs when stub is disabled
      const realRuntime = path.join(ROC_WEB_DIR, "runtime.mjs");
      if (existsSync(realRuntime)) {
        res.writeHead(200, { "content-type": MIME[".mjs"] });
        res.end(readFileSync(realRuntime));
        return;
      }
    }
    if (target.stub) {
      res.writeHead(200, { "content-type": target.contentType });
      res.end(target.stub);
      return;
    }
    let file = target.file;
    if (existsSync(file) && statSync(file).isDirectory()) {
      file = path.join(file, "index.html");
    }
    if (!existsSync(file)) {
      res.writeHead(404);
      res.end("Not found: " + pathname);
      return;
    }
    const ext = path.extname(file);
    res.writeHead(200, { "content-type": MIME[ext] || "application/octet-stream" });
    res.end(readFileSync(file));
  });

  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  const baseUrl = `http://127.0.0.1:${port}`;
  return {
    baseUrl,
    port,
    async close() {
      await new Promise(resolve => {
        server.close(() => resolve());
        server.closeAllConnections?.();
      });
    },
  };
}

export async function launchBrowser() {
  const { chromium } = await import("playwright-core");
  const executablePath = process.env.CHROME_BIN || (existsSync("/usr/bin/google-chrome") ? "/usr/bin/google-chrome" : undefined);
  const browser = await chromium.launch({
    executablePath,
    headless: true,
    args: ["--no-sandbox", "--disable-gpu"],
  });
  return browser;
}

export async function withBrowserHarness(t, serverOpts = {}) {
  let server = null;
  let browser = null;
  // Register teardown hook BEFORE awaiting either fallible resource so partial startup
  // never leaks the HTTP server, and teardown always runs in strict LIFO order (browser -> server)
  // with independent error isolation.
  if (t && typeof t.after === "function") {
    t.after(async () => {
      let firstErr = null;
      if (browser) {
        try { await browser.close(); } catch (err) { firstErr = firstErr ?? err; }
      }
      if (server) {
        try { await server.close(); } catch (err) { firstErr = firstErr ?? err; }
      }
      if (firstErr) throw firstErr;
    });
  }
  server = await startStaticServer(serverOpts);
  browser = await launchBrowser();
  return { server, browser };
}
