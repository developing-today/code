import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, statSync } from "node:fs";
import http from "node:http";
import path from "node:path";
import test from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";

import { storeActor, storeResponse } from "../../src/store.mjs";
import { catalogDb } from "../../test/catalog-db.mjs";
import { defaultRegistry } from "../system-registry.mjs";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const EXPLORER_ROOT = path.resolve(HERE, "../..");
const REPO_ROOT = path.resolve(EXPLORER_ROOT, "../..");
const WEB_RUNTIME_ROOT = path.join(REPO_ROOT, "pkgs/id/examples/roc-web-wasm/web");
const DEFAULT_PYTHON_PLAYWRIGHT_DRIVER =
  "/opt/pyenv/versions/3.12.16/lib/python3.12/site-packages/playwright/driver/package/index.mjs";

const MIME = Object.freeze({
  ".html": "text/html; charset=utf-8",
  ".mjs": "text/javascript; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".css": "text/css; charset=utf-8",
  ".wasm": "application/wasm",
  ".json": "application/json; charset=utf-8",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ch8": "application/octet-stream",
  ".tic": "application/octet-stream",
  ".v32": "application/octet-stream",
  ".nes": "application/octet-stream",
  ".gb": "application/octet-stream",
});

// Minimal valid W3C WASM module importing env.memory (1..1 page) and exporting start() & update()
// for testing /try/platforms/?id=wasm-4 without prebuilt built/try/platforms/trail.wasm.
const TEST_TRAIL_WASM = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x02, 0x10, 0x01, 0x03, 0x65, 0x6e, 0x76, 0x06, 0x6d, 0x65, 0x6d, 0x6f, 0x72, 0x79, 0x02, 0x01, 0x01, 0x01,
  0x03, 0x03, 0x02, 0x00, 0x00,
  0x07, 0x12, 0x02,
  0x05, 0x73, 0x74, 0x61, 0x72, 0x74, 0x00, 0x00,
  0x06, 0x75, 0x70, 0x64, 0x61, 0x74, 0x65, 0x00, 0x01,
  0x0a, 0x07, 0x02, 0x02, 0x00, 0x0b, 0x02, 0x00, 0x0b,
]);

// Minimal valid Plaza ABI v1 WASM module for /try/platforms/?id=roc-html when built/ is absent.
// Exports: memory, plaza_alloc, plaza_free, plaza_init, plaza_update, plaza_view, plaza_records, plaza_out_len.
const TEST_STORE_RUNTIME_SHIM = `
export class WebWasmApp {
  constructor(url) {
    this.url = url;
    this.items = [];
    this.idx = 0;
    this.cycles = 0;
    this.v0 = 0;
  }
  static async load(url) {
    return new WebWasmApp(url);
  }
  update(_participant, command) {
    const cmd = String(command ?? "");
    if (this.url.includes("chip8")) {
      if (cmd.startsWith("load ")) { this.cycles = 0; this.v0 = 0; return; }
      if (cmd === "step") { this.cycles += 1; this.v0 += 1; return; }
      return;
    }
    if (cmd === "clear") { this.items = []; this.idx = 0; return; }
    if (cmd.startsWith("add\\t")) {
      const id = cmd.split("\\t")[1];
      if (id) this.items.push(id);
      return;
    }
    if (cmd.startsWith("select\\t")) {
      const id = cmd.split("\\t")[1];
      const pos = this.items.indexOf(id);
      if (pos >= 0) this.idx = pos;
      return;
    }
    if (cmd === "next" && this.items.length) this.idx = (this.idx + 1) % this.items.length;
    if (cmd === "prev" && this.items.length) this.idx = (this.idx - 1 + this.items.length) % this.items.length;
  }
  snapshot() {
    return this.items[this.idx] ?? "";
  }
  records() {
    return { cycles: this.cycles, pc: 0x200 + this.cycles * 2, v: [this.v0], error: "" };
  }
}
`;

async function loadPlaywright() {
  for (const spec of ["playwright-core", "playwright"]) {
    try {
      const mod = await import(spec);
      return mod.chromium ? mod : mod.default;
    } catch {
      // Try next candidate.
    }
  }
  let driverPath = DEFAULT_PYTHON_PLAYWRIGHT_DRIVER;
  try {
    const detected = execFileSync(
      "python3",
      [
        "-I",
        "-c",
        "import playwright, pathlib; print(pathlib.Path(playwright.__file__).parent / 'driver/package/index.mjs')",
      ],
      { encoding: "utf8", timeout: 5000, stdio: ["ignore", "pipe", "ignore"] },
    ).trim();
    if (detected && existsSync(detected)) driverPath = detected;
  } catch {
    // Use default fallback.
  }
  if (!existsSync(driverPath)) return null;
  const mod = await import(pathToFileURL(driverPath).href);
  return mod.chromium ? mod : mod.default;
}

async function startExplorerTestServer() {
  const db = catalogDb();
  const actor = await storeActor(
    "issuer/subject",
    "owner@example.org",
    "owner@example.org",
    "owner@example.org",
  );

  const server = http.createServer(async (req, res) => {
    try {
      const url = new URL(req.url || "/", "http://127.0.0.1");
      const pathname = decodeURIComponent(url.pathname);

      // Live Store API backed by real src/store.mjs + SQLite catalogDb().
      if (pathname === "/try/store/api") {
        const chunks = [];
        for await (const chunk of req) chunks.push(chunk);
        const body = chunks.length ? Buffer.concat(chunks) : undefined;
        const headers = new Headers();
        for (const [k, v] of Object.entries(req.headers)) {
          if (typeof v === "string") headers.set(k, v);
        }
        const webReq = new Request(url.href, {
          method: req.method,
          headers,
          body: req.method === "GET" || req.method === "HEAD" ? undefined : body,
        });
        const apiRes = await storeResponse(webReq, db, actor);
        const resHeaders = {};
        for (const [k, v] of apiRes.headers.entries()) resHeaders[k] = v;
        res.writeHead(apiRes.status, resHeaders);
        res.end(Buffer.from(await apiRes.arrayBuffer()));
        return;
      }

      if (pathname === "/try/store/runtime.mjs" || pathname === "/try/runtime.mjs") {
        res.writeHead(200, { "Content-Type": "text/javascript; charset=utf-8" });
        res.end(TEST_STORE_RUNTIME_SHIM);
        return;
      }

      if (pathname === "/try/platforms/trail.wasm") {
        res.writeHead(200, { "Content-Type": "application/wasm" });
        res.end(TEST_TRAIL_WASM);
        return;
      }

      if (!pathname.startsWith("/try/")) {
        res.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
        res.end("Not found");
        return;
      }

      const rawRel = pathname.slice("/try/".length).replace(/\/+/g, "/").replace(/^\/+/, "");
      const relFile = rawRel === "" ? "index.html" : rawRel.endsWith("/") ? `${rawRel}index.html` : rawRel;

      // Virtualized roc-web-wasm helper files used by Store / System consoles.
      if (
        relFile === "player/runtime.mjs" ||
        relFile === "player/renderer.mjs" ||
        relFile === "player/midway.mjs" ||
        relFile === "player/live-session.mjs" ||
        relFile === "player/run-replay.mjs"
      ) {
        const target = path.join(WEB_RUNTIME_ROOT, relFile.slice("player/".length));
        if (existsSync(target) && statSync(target).isFile()) {
          res.writeHead(200, { "Content-Type": "text/javascript; charset=utf-8" });
          res.end(readFileSync(target));
          return;
        }
      }

      const direct = path.resolve(EXPLORER_ROOT, relFile);
      if (direct.startsWith(EXPLORER_ROOT + path.sep) && existsSync(direct) && statSync(direct).isFile()) {
        const ext = path.extname(direct).toLowerCase();
        res.writeHead(200, { "Content-Type": MIME[ext] || "application/octet-stream" });
        res.end(readFileSync(direct));
        return;
      }

      // SPA fallback for /try/system/<id>/[cart/<slug>/]
      if (/^\/try\/system\/[a-z0-9-]+(?:\/cart\/[a-z0-9-]+)?\/$/.test(pathname)) {
        res.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
        res.end(readFileSync(path.join(EXPLORER_ROOT, "system/index.html")));
        return;
      }

      res.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
      res.end("Not found");
    } catch (err) {
      res.writeHead(500, { "Content-Type": "text/plain; charset=utf-8" });
      res.end(String(err));
    }
  });

  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const addr = server.address();
  const origin = `http://127.0.0.1:${addr.port}`;
  return {
    origin,
    async close() {
      await new Promise((resolve) => server.close(resolve));
      db.close();
    },
  };
}

test(
  "live Chromium E2E: Store, Platforms preview, and System Console cleanly separate ID/Roc platforms from cartridge machines (oracle: #32083 live browser invariants)",
  { timeout: 60000 },
  async (t) => {
    const pw = await loadPlaywright();
    assert.ok(pw, "Playwright driver must be available in this environment");
    const chromeBin =
      process.env.CHROME_BIN ||
      (existsSync("/usr/bin/google-chrome") ? "/usr/bin/google-chrome" : undefined);

    const server = await startExplorerTestServer();
    t.after(() => server.close());

    const browser = await pw.chromium.launch({
      headless: true,
      ...(chromeBin ? { executablePath: chromeBin } : {}),
      args: ["--no-sandbox", "--disable-dev-shm-usage"],
    });
    t.after(() => browser.close());

    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
    const pageErrors = [];
    page.on("pageerror", (err) => pageErrors.push(err.message));

    // 1. Live /try/store/ verification
    await page.goto(`${server.origin}/try/store/`, { waitUntil: "networkidle" });
    await page.locator("#cards button").first().waitFor({ state: "visible", timeout: 15000 });

    // Keyboard tab order invariants (store-browser.mjs parity).
    const allTab = page.locator('[data-tab="all"]');
    const featuredTab = page.locator('[data-tab="featured"]');
    const platformTab = page.locator('[data-tab="platform"]');
    const machineTab = page.locator('[data-tab="machine"]');
    const savedTab = page.locator('[data-tab="saved"]');

    await featuredTab.focus();
    await page.keyboard.press("Tab");
    assert.equal(await platformTab.evaluate((el) => document.activeElement === el), true);
    await allTab.focus();
    await page.keyboard.press("ArrowLeft");
    assert.equal(await savedTab.evaluate((el) => document.activeElement === el), true);
    await page.keyboard.press("Home");
    assert.equal(await allTab.evaluate((el) => document.activeElement === el), true);
    await page.keyboard.press("End");
    assert.equal(await savedTab.evaluate((el) => document.activeElement === el), true);

    // Platforms optgroup must NOT list CHIP-8 or WASM-4.
    const hostOptions = await page
      .locator('#platform optgroup[label="Platforms"] option')
      .allTextContents();
    assert.equal(hostOptions.includes("CHIP-8"), false, "CHIP-8 leaked into Platforms optgroup");
    assert.equal(hostOptions.includes("WASM-4"), false, "WASM-4 leaked into Platforms optgroup");

    // Platforms tab lists ONLY actual ID/Roc platforms (no chip-8, wasm-4, flock-roc, rust-world, zig-sdk).
    await platformTab.click();
    const platformIds = await page
      .locator("#cards button")
      .evaluateAll((nodes) => nodes.map((n) => n.dataset.id));
    assert.ok(platformIds.includes("web-wasm"), "expected web-wasm in Platforms tab");
    assert.ok(platformIds.includes("roc-world"), "expected roc-world in Platforms tab");
    assert.ok(platformIds.includes("roc-ssh"), "expected roc-ssh in Platforms tab");
    for (const nonPlatformId of ["chip-8", "wasm-4", "flock-roc", "rust-world", "zig-sdk"]) {
      assert.equal(
        platformIds.includes(nonPlatformId),
        false,
        `${nonPlatformId} must NOT appear under Platforms tab`,
      );
    }

    // Cartridge machines tab lists chip-8 and wasm-4 with honest non-Roc-platform disclosures.
    await machineTab.click();
    const machineIds = await page
      .locator("#cards button")
      .evaluateAll((nodes) => nodes.map((n) => n.dataset.id).sort());
    assert.deepEqual(machineIds, ["chip-8", "wasm-4"]);
    const chip8CardText = await page.locator('#cards button[data-id="chip-8"]').innerText();
    assert.match(chip8CardText, /Cartridge machine/i);
    assert.doesNotMatch(chip8CardText, /Browser platform/i);

    await page.locator('#cards button[data-id="chip-8"]').click();
    const chip8DetailText = await page.locator("#detail").innerText();
    assert.match(chip8DetailText, /Cartridge machine runtime/i);
    assert.match(chip8DetailText, /Not an ID\/Roc app platform/i);
    assert.match(chip8DetailText, /#21467/);
    assert.equal(
      await page.locator('#detail a[href="/try/system/chip8/"]').count(),
      1,
      "expected direct link to /try/system/chip8/",
    );

    // 2. Live /try/platforms/?id=chip-8 & ?id=wasm-4 verification
    await page.goto(`${server.origin}/try/platforms/?id=chip-8`, { waitUntil: "networkidle" });
    await page.waitForFunction(() => document.body.dataset.ready === "chip-8", null, { timeout: 15000 });
    assert.match(await page.locator("#target").innerText(), /Cartridge machine preview/i);
    assert.equal(await page.locator("#classification").getAttribute("data-runtime-kind"), "cartridge-machine");
    assert.equal(await page.locator("#classification").getAttribute("data-roc-app-platform"), "false");
    assert.match(await page.locator("#classification").innerText(), /Not an ID\/Roc app platform.*#21467/i);
    assert.equal(await page.locator('#actions a[href="/try/system/chip8/"]').count(), 1);

    await page.goto(`${server.origin}/try/platforms/?id=wasm-4`, { waitUntil: "networkidle" });
    await page.waitForFunction(() => document.body.dataset.ready === "wasm-4", null, { timeout: 15000 });
    assert.match(await page.locator("#target").innerText(), /Cartridge machine preview/i);
    assert.equal(await page.locator("#classification").getAttribute("data-runtime-kind"), "cartridge-machine");
    assert.equal(await page.locator("#classification").getAttribute("data-roc-app-platform"), "false");
    assert.match(await page.locator("#classification").innerText(), /Not an ID\/Roc app platform.*#21467/i);
    assert.equal(await page.locator('#actions a[href="/try/system/wasm4/"]').count(), 1);

    // 3. Live /try/system/<id>/ verification across runtime tiers
    for (const sysId of ["wasm4", "vircon32", "tic80", "nes", "gb"]) {
      const sys = defaultRegistry.get(sysId);
      await page.goto(`${server.origin}/try/system/${sysId}/`, { waitUntil: "networkidle" });
      await page.waitForFunction(() => document.body.dataset.state === "ready", null, { timeout: 15000 });

      const clsCard = page.locator("#runtime-classification");
      assert.equal(await clsCard.getAttribute("data-runtime-kind"), "cartridge-machine", sysId);
      assert.equal(await clsCard.getAttribute("data-roc-app-platform"), "false", sysId);
      assert.equal(await clsCard.getAttribute("data-compatibility-tier"), sys.compatibility.tier, sysId);

      const badgeText = await page.locator("#classification-badge").innerText();
      assert.match(badgeText, /^Cartridge Machine/, sysId);
      assert.doesNotMatch(badgeText, /ID\/Roc App Platform/i, sysId);

      const metaText = await page.locator("#compatibility-meta").innerText();
      assert.ok(metaText.includes(sys.compatibility.upstreamName), `${sysId} missing upstreamName`);
      assert.ok(metaText.includes(sys.compatibility.tier), `${sysId} missing tier`);

      const scopeText = await page.locator("#compatibility-scope").innerText();
      assert.ok(
        scopeText.includes("Not an ID/Roc app platform (promotion requires #21467 conformance)."),
        `${sysId} missing #21467 disclosure`,
      );
      if (sysId === "vircon32") {
        assert.match(scopeText, /NOT binary-compatible with upstream Vircon32/i);
      }
    }

    assert.deepEqual(pageErrors, [], `unexpected page errors: ${pageErrors.join("; ")}`);
  },
);
