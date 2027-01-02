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

// Lightweight WebWasmApp shim for /try/store/runtime.mjs and /try/runtime.mjs when built/ is absent.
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
    if (this.url.includes("study")) {
      return { day: 1, due_today: 1, front: "kilo", answer: "10^3", cards: 3 };
    }
    return { cycles: this.cycles, pc: 0x200 + this.cycles * 2, v: [this.v0], error: "" };
  }
}
`;

function cspForPath(pathname) {
  const isStore = pathname.startsWith("/try/store/");
  return [
    "default-src 'self'",
    "script-src 'self' 'wasm-unsafe-eval'",
    "style-src 'self' 'unsafe-inline'",
    "connect-src 'self'",
    isStore ? "img-src 'self' https:" : "img-src 'self'",
    "form-action 'none'",
    "base-uri 'none'",
    isStore ? "frame-src 'self'" : "frame-src 'none'",
    "frame-ancestors 'self'",
  ].join("; ");
}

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

async function startExplorerTestServer({ publicStore = false, mountPalette = false } = {}) {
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
        if (publicStore) {
          resHeaders["x-launchpad-accounts"] = "passkeys";
        }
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

      if (pathname === "/try/platforms/si-prefixes.json") {
        const deckPath = path.join(REPO_ROOT, "pkgs/id/apps/study/examples/si-prefixes.json");
        res.writeHead(200, { "Content-Type": "application/json; charset=utf-8" });
        res.end(readFileSync(deckPath));
        return;
      }

      for (const [wasmName, exampleDir] of [
        ["roc-counter.wasm", "pkgs/id/examples/roc-counter/counter.wasm"],
        ["rust-counter.wasm", "pkgs/id/examples/rust-counter/counter.wasm"],
        ["zig-counter.wasm", "pkgs/id/examples/zig-counter/counter.wasm"],
      ]) {
        if (pathname === `/try/platforms/${wasmName}`) {
          const full = path.join(REPO_ROOT, exampleDir);
          if (existsSync(full)) {
            res.writeHead(200, { "Content-Type": "application/wasm" });
            res.end(readFileSync(full));
            return;
          }
        }
      }

      if (!pathname.startsWith("/try/")) {
        res.writeHead(404, { "Content-Type": "text/plain; charset=utf-8" });
        res.end("Not found");
        return;
      }

      const previewPath = pathname === "/try/runtimes/v1/" ? "/try/platforms/" : pathname;
      const rawRel = previewPath.slice("/try/".length).replace(/\/+/g, "/").replace(/^\/+/, "");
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
        const extraHeaders = {};
        if (ext === ".html") {
          extraHeaders["Content-Security-Policy"] = cspForPath(pathname);
        }
        let payload = readFileSync(direct);
        if (mountPalette && relFile === "store/index.html") {
          payload = Buffer.from(
            payload
              .toString("utf8")
              .replace(
                "</head>",
                '<link rel="stylesheet" href="../community/palette.css" /><script type="module" src="/try/community/palette.mjs"></script></head>',
              )
              .replace(
                "</body>",
                '<button type="button" data-palette-open>Command palette</button></body>',
              ),
          );
        }
        res.writeHead(200, { "Content-Type": MIME[ext] || "application/octet-stream", ...extraHeaders });
        res.end(payload);
        return;
      }

      // SPA fallback for /try/system/<id>/[cart/<slug>/]
      if (/^\/try\/system\/[a-z0-9-]+(?:\/cart\/[a-z0-9-]+)?\/$/.test(pathname)) {
        res.writeHead(200, {
          "Content-Type": "text/html; charset=utf-8",
          "Content-Security-Policy": cspForPath(pathname),
        });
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
  "live Chromium E2E: Store, Command Palette, Platforms preview, and System Console cleanly separate ID/Roc platforms from cartridge machines with zero CSP violations (oracle: #32083 live browser invariants)",
  { timeout: 60000 },
  async (t) => {
    const pw = await loadPlaywright();
    assert.ok(pw, "Playwright driver must be available in this environment");
    const chromeBin =
      process.env.CHROME_BIN ||
      (existsSync("/usr/bin/google-chrome") ? "/usr/bin/google-chrome" : undefined);

    const server = await startExplorerTestServer({ mountPalette: true });
    t.after(() => server.close());

    const browser = await pw.chromium.launch({
      headless: true,
      ...(chromeBin ? { executablePath: chromeBin } : {}),
      args: ["--no-sandbox", "--disable-dev-shm-usage"],
    });
    t.after(() => browser.close());

    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
    const pageErrors = [];
    const cspViolations = [];
    page.on("pageerror", (err) => pageErrors.push(err.message));
    await page.addInitScript(() => {
      window.__cspViolations = [];
      document.addEventListener("securitypolicyviolation", (ev) => {
        window.__cspViolations.push(`${ev.violatedDirective}:${ev.blockedURI}`);
      });
    });

    const collectCsp = async (label) => {
      const seen = await page.evaluate(() => window.__cspViolations || []);
      for (const v of seen) cspViolations.push(`${label} -> ${v}`);
    };

    const nonPlatformIds = [
      "chip-8",
      "wasm-4",
      "flock-roc",
      "rust-world",
      "zig-sdk",
      "roc-egui",
      "roc-iced",
    ];
    const expectedPlatformIds = [
      "roc-gemini",
      "roc-gopher",
      "roc-html",
      "roc-ssh",
      "roc-stdio",
      "roc-telnet",
      "roc-world",
      "roc-world-pure",
      "web-wasm",
    ];

    // 1. Live /try/store/ verification (with destination propagation ?dns=target.example)
    await page.goto(`${server.origin}/try/store/?dns=target.example`, { waitUntil: "networkidle" });
    await page.locator("#cards button").first().waitFor({ state: "visible", timeout: 15000 });
    await collectCsp("/try/store/");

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

    // Platforms optgroup must NOT list CHIP-8, WASM-4, Desktop, or Simulation.
    const hostOptions = await page
      .locator('#platform optgroup[label="Platforms"] option')
      .allTextContents();
    for (const forbiddenOpt of ["CHIP-8", "WASM-4", "Desktop", "Simulation"]) {
      assert.equal(
        hostOptions.includes(forbiddenOpt),
        false,
        `${forbiddenOpt} leaked into Platforms optgroup`,
      );
    }

    // Platforms tab lists ONLY the 9 genuine ID/Roc platforms (excluding chip-8, wasm-4, flock-roc, rust-world, zig-sdk, roc-egui, roc-iced).
    await platformTab.click();
    const platformIds = await page
      .locator("#cards button")
      .evaluateAll((nodes) => nodes.map((n) => n.dataset.id).sort());
    assert.deepEqual(platformIds, expectedPlatformIds);

    // @example filter also matches ONLY the 9 genuine ID/Roc platforms.
    await allTab.click();
    await page.selectOption("#platform", "@example");
    const exampleIds = await page
      .locator("#cards button")
      .evaluateAll((nodes) => nodes.map((n) => n.dataset.id).sort());
    assert.deepEqual(exampleIds, expectedPlatformIds);
    await page.selectOption("#platform", "");

    // Store search honesty: searching "roc platform" or "platform" does NOT return any cartridge machine or fixture preview.
    for (const q of ["roc platform", "platform"]) {
      await page.fill("#search", q);
      const searchIds = await page
        .locator("#cards button")
        .evaluateAll((nodes) => nodes.map((n) => n.dataset.id));
      assert.ok(searchIds.includes("roc-world"), `expected roc-world in '${q}' search`);
      for (const nonPlat of nonPlatformIds) {
        assert.equal(
          searchIds.includes(nonPlat),
          false,
          `Store search '${q}' must NOT return ${nonPlat}`,
        );
      }
    }

    // Store search for "fixture preview" returns all 5 fixture-subset previews.
    await page.fill("#search", "fixture preview");
    const fixtureSearchIds = await page
      .locator("#cards button")
      .evaluateAll((nodes) => nodes.map((n) => n.dataset.id));
    for (const expectedFixture of ["rust-world", "zig-sdk", "flock-roc", "roc-egui", "roc-iced"]) {
      assert.ok(
        fixtureSearchIds.includes(expectedFixture),
        `Store search 'fixture preview' missing ${expectedFixture}: ${JSON.stringify(fixtureSearchIds)}`,
      );
    }

    // Store search for "cartridge machine" returns chip-8 and wasm-4.
    await page.fill("#search", "cartridge machine");
    const cartSearchIds = await page
      .locator("#cards button")
      .evaluateAll((nodes) => nodes.map((n) => n.dataset.id).sort());
    assert.deepEqual(cartSearchIds, ["chip-8", "wasm-4"]);
    await page.fill("#search", "");

    // Cartridge machines tab lists chip-8 and wasm-4 with honest non-Roc-platform disclosures and withTarget console link.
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
    assert.match(chip8DetailText, /Not an ID app platform/i);
    assert.match(chip8DetailText, /#21467/);
    assert.equal(
      (chip8DetailText.match(/not an id(?:\/roc)? app/gi) || []).length,
      1,
      `chip-8 store detail repeated non-platform wording: ${chip8DetailText}`,
    );
    const consoleHref = await page
      .locator('#detail a.action-link[href*="/try/system/chip8/"]')
      .getAttribute("href");
    const consoleUrl = new URL(consoleHref, server.origin);
    assert.equal(consoleUrl.pathname, "/try/system/chip8/");
    assert.equal(consoleUrl.searchParams.get("dns"), "target.example");

    // 2. Live Command Palette verification (on clean /try/store/ without ?dns= override)
    await page.goto(`${server.origin}/try/store/`, { waitUntil: "networkidle" });
    await page.locator("#cards button").first().waitFor({ state: "visible", timeout: 15000 });

    // Open via [data-palette-open] button click (must not throw recents() TypeError).
    await page.click("[data-palette-open]");
    const paletteDialog = page.locator("dialog.id-palette[open]");
    await paletteDialog.waitFor({ state: "visible", timeout: 5000 });
    const paletteInput = page.locator("dialog.id-palette .id-palette-input");

    // Wait for async catalog fetch to populate app items.
    await paletteInput.fill("cartridge machine");
    await page.waitForFunction(
      () => document.querySelectorAll("dialog.id-palette .id-palette-item").length >= 2,
      null,
      { timeout: 10000 },
    );
    const readPaletteRows = () =>
      page.locator("dialog.id-palette .id-palette-item").evaluateAll((btns) =>
        btns.map((b) => ({
          title: b.querySelector(".id-palette-title")?.textContent || "",
          meta: b.querySelector(".id-palette-meta")?.textContent || "",
        })),
      );

    const cartRows = await readPaletteRows();
    assert.ok(cartRows.some((r) => r.title === "CHIP-8" && r.meta === "Cartridge machine"));
    assert.ok(cartRows.some((r) => r.title === "WASM-4" && r.meta === "Cartridge machine"));

    // Close via Esc close button and re-open via Control+k keyboard shortcut.
    await page.click("dialog.id-palette .id-palette-close");
    await paletteDialog.waitFor({ state: "hidden", timeout: 5000 });
    await page.keyboard.press("Control+k");
    await paletteDialog.waitFor({ state: "visible", timeout: 5000 });

    // Searching "fixture preview" matches rust-world, zig-sdk, roc-egui, roc-iced, flock-roc.
    await paletteInput.fill("fixture preview");
    const fixtureRows = await readPaletteRows();
    for (const expectedTitle of ["Rust World SDK", "Zig Guest SDK", "egui", "Iced", "Flock Observatory"]) {
      assert.ok(
        fixtureRows.some((r) => r.title === expectedTitle && r.meta === "Fixture preview"),
        `Palette 'fixture preview' missing ${expectedTitle}: ${JSON.stringify(fixtureRows)}`,
      );
    }

    // Searching "roc platform" or "platform" in Palette returns genuine platforms and NEVER non-platforms.
    for (const q of ["roc platform", "platform"]) {
      await paletteInput.fill(q);
      const palettePlatRows = await readPaletteRows();
      assert.ok(
        palettePlatRows.some((r) => r.title === "Plaza World" && r.meta === "Platform"),
        `Expected Plaza World Platform in palette '${q}': ${JSON.stringify(palettePlatRows)}`,
      );
      for (const forbiddenTitle of ["CHIP-8", "WASM-4", "Rust World SDK", "Zig Guest SDK", "egui", "Iced", "Flock Observatory"]) {
        assert.equal(
          palettePlatRows.some((r) => r.title === forbiddenTitle),
          false,
          `Palette '${q}' must NOT return ${forbiddenTitle}`,
        );
      }
    }

    // App badge sanity check.
    await paletteInput.fill("chess");
    const chessRows = await readPaletteRows();
    assert.ok(chessRows.some((r) => r.title === "Chess" && r.meta === "App"));
    await page.keyboard.press("Escape");

    // 3. Live /try/platforms/?id=... verification (cartridge machines, guest SDKs, desktop previews, real platform)
    for (const [id, expectedTargetRe, expectedRuntimeKind, expectedRoc, expectedClsRe] of [
      ["chip-8", /Cartridge machine preview/i, "cartridge-machine", "false", /Not an ID app platform.*#21467/i],
      ["wasm-4", /Cartridge machine preview/i, "cartridge-machine", "false", /Not an ID app platform.*#21467/i],
      ["rust-world", /Guest SDK preview/i, "fixture-subset", "false", /Plaza ABI v1 guest SDK.*Not an ID app platform/i],
      ["zig-sdk", /Guest SDK preview/i, "fixture-subset", "false", /Plaza ABI v1 guest SDK.*Not an ID app platform/i],
      ["roc-egui", /Desktop preview/i, "fixture-subset", "false", /Desktop presenter preview.*Not an ID app platform/i],
      ["roc-iced", /Desktop preview/i, "fixture-subset", "false", /Desktop presenter preview.*Not an ID app platform/i],
      ["roc-world", /Local session/i, "id-roc-platform", "true", /^ID app platform/i],
    ]) {
      for (const route of ["/try/runtimes/v1/", "/try/platforms/"]) {
        await page.goto(`${server.origin}${route}?id=${id}`, { waitUntil: "networkidle" });
        await page.waitForFunction((expectedId) => document.body.dataset.ready === expectedId, id, {
          timeout: 15000,
        });
        await collectCsp(`${route}?id=${id}`);
        assert.match(await page.locator("#target").innerText(), expectedTargetRe, id);
        assert.equal(await page.locator("#classification").getAttribute("data-runtime-kind"), expectedRuntimeKind, id);
        assert.equal(await page.locator("#classification").getAttribute("data-roc-app-platform"), expectedRoc, id);
        const clsText = await page.locator("#classification").innerText();
        assert.match(clsText, expectedClsRe, id);
        if (expectedRoc === "false") {
          assert.equal(
            (clsText.match(/not an id(?:\/roc)? app/gi) || []).length,
            1,
            `${id} platform preview repeated non-platform wording: ${clsText}`,
          );
        }
        if (id === "chip-8") {
          assert.equal(await page.locator('#actions a[href="/try/system/chip8/"]').count(), 1);
        } else if (id === "wasm-4") {
          assert.equal(await page.locator('#actions a[href="/try/system/wasm4/"]').count(), 1);
        }
      }
    }

    // 4. Live /try/system/<id>/ verification across runtime tiers
    for (const sysId of ["wasm4", "vircon32", "tic80", "nes", "gb"]) {
      const sys = defaultRegistry.get(sysId);
      await page.goto(`${server.origin}/try/system/${sysId}/`, { waitUntil: "networkidle" });
      await page.waitForFunction(() => document.body.dataset.state === "ready", null, { timeout: 15000 });
      await collectCsp(`/try/system/${sysId}/`);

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
        scopeText.includes("Not an ID app platform (promotion requires #21467 conformance)."),
        `${sysId} missing #21467 disclosure`,
      );
      assert.doesNotMatch(scopeText, /ID\/Roc/i, `${sysId} must not display stale ID/Roc wording: ${scopeText}`);
      assert.equal(
        (scopeText.match(/not an id(?:\/roc)? app/gi) || []).length,
        1,
        `${sysId} repeated non-platform wording: ${scopeText}`,
      );
      if (sysId === "vircon32") {
        assert.match(scopeText, /NOT binary-compatible with upstream Vircon32/i);
      }
    }

    assert.deepEqual(cspViolations, [], `unexpected CSP violations: ${cspViolations.join("; ")}`);
    assert.deepEqual(pageErrors, [], `unexpected page errors: ${pageErrors.join("; ")}`);
  },
);

test(
  "live Chromium E2E: .public-store (X-Launchpad-Accounts: passkeys) 5-tab nav has zero overflow, zero clipping, single-line labels across 320..1280px, and single-row desktop layout (oracle: #32083 R2 + store-browser.mjs:128-132)",
  { timeout: 60000 },
  async (t) => {
    const pw = await loadPlaywright();
    assert.ok(pw, "Playwright driver must be available in this environment");
    const chromeBin =
      process.env.CHROME_BIN ||
      (existsSync("/usr/bin/google-chrome") ? "/usr/bin/google-chrome" : undefined);

    const server = await startExplorerTestServer({ publicStore: true });
    t.after(() => server.close());

    const browser = await pw.chromium.launch({
      headless: true,
      ...(chromeBin ? { executablePath: chromeBin } : {}),
      args: ["--no-sandbox", "--disable-dev-shm-usage"],
    });
    t.after(() => browser.close());

    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
    const pageErrors = [];
    const cspViolations = [];
    page.on("pageerror", (err) => pageErrors.push(err.message));
    await page.addInitScript(() => {
      window.__cspViolations = [];
      document.addEventListener("securitypolicyviolation", (ev) => {
        window.__cspViolations.push(`${ev.violatedDirective}:${ev.blockedURI}`);
      });
    });

    await page.goto(`${server.origin}/try/store/`, { waitUntil: "networkidle" });
    await page.locator("#cards button").first().waitFor({ state: "visible", timeout: 15000 });
    await page.waitForFunction(() => document.body.classList.contains("public-store"), null, {
      timeout: 10000,
    });

    for (const width of [320, 360, 375, 390, 540, 768, 1200, 1280]) {
      await page.setViewportSize({ width, height: 844 });
      const metrics = await page.evaluate(() => {
        const docScrollW = document.documentElement.scrollWidth;
        const innerW = window.innerWidth;
        const hasPublicStore = document.body.classList.contains("public-store");
        const buttons = Array.from(document.querySelectorAll(".tools nav button")).map((button) => {
          const range = document.createRange();
          range.selectNodeContents(button);
          const rect = button.getBoundingClientRect();
          return {
            tab: button.dataset.tab,
            text: button.textContent.trim(),
            scrollW: button.scrollWidth,
            clientW: button.clientWidth,
            rectCount: range.getClientRects().length,
            top: Math.round(rect.top),
            height: Math.round(rect.height),
          };
        });
        return { docScrollW, innerW, hasPublicStore, buttons };
      });

      assert.equal(metrics.hasPublicStore, true, `expected .public-store at width=${width}`);
      assert.equal(metrics.buttons.length, 5, `expected 5 browse tabs at width=${width}`);
      assert.ok(
        metrics.docScrollW <= metrics.innerW,
        `Horizontal overflow at width=${width}: scrollWidth=${metrics.docScrollW} > innerWidth=${metrics.innerW}`,
      );
      for (const b of metrics.buttons) {
        assert.ok(
          b.scrollW <= b.clientW,
          `Clipped button '${b.text}' at width=${width}: scrollW=${b.scrollW} > clientW=${b.clientW}`,
        );
        assert.equal(
          b.rectCount,
          1,
          `Wrapped label '${b.text}' at width=${width}: getClientRects=${b.rectCount}`,
        );
      }
      if (width >= 768) {
        const tops = metrics.buttons.map((b) => b.top);
        assert.ok(
          Math.max(...tops) - Math.min(...tops) <= 2,
          `Desktop width=${width} must keep all 5 tabs on a single row (got tops=${JSON.stringify(tops)})`,
        );
      }
    }

    const seenCsp = await page.evaluate(() => window.__cspViolations || []);
    for (const v of seenCsp) cspViolations.push(v);
    assert.deepEqual(cspViolations, [], `unexpected CSP violations: ${cspViolations.join("; ")}`);
    assert.deepEqual(pageErrors, [], `unexpected page errors: ${pageErrors.join("; ")}`);
  },
);

test(
  "live Chromium E2E: non-public workspace Launchpad 5-tab nav has zero overflow, zero clipping, single-line labels, and usable #search width (>=140px) across 320..1280px (oracle: #32083 R3 + store-browser.mjs:128-132)",
  { timeout: 60000 },
  async (t) => {
    const pw = await loadPlaywright();
    assert.ok(pw, "Playwright driver must be available in this environment");
    const chromeBin =
      process.env.CHROME_BIN ||
      (existsSync("/usr/bin/google-chrome") ? "/usr/bin/google-chrome" : undefined);

    const server = await startExplorerTestServer({ publicStore: false });
    t.after(() => server.close());

    const browser = await pw.chromium.launch({
      headless: true,
      ...(chromeBin ? { executablePath: chromeBin } : {}),
      args: ["--no-sandbox", "--disable-dev-shm-usage"],
    });
    t.after(() => browser.close());

    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
    const pageErrors = [];
    const cspViolations = [];
    page.on("pageerror", (err) => pageErrors.push(err.message));
    await page.addInitScript(() => {
      window.__cspViolations = [];
      document.addEventListener("securitypolicyviolation", (ev) => {
        window.__cspViolations.push(`${ev.violatedDirective}:${ev.blockedURI}`);
      });
    });

    await page.goto(`${server.origin}/try/store/`, { waitUntil: "networkidle" });
    await page.locator("#cards button").first().waitFor({ state: "visible", timeout: 15000 });

    for (const width of [320, 360, 540, 768, 920, 921, 925, 1000, 1120, 1121, 1200, 1280]) {
      await page.setViewportSize({ width, height: 844 });
      const metrics = await page.evaluate(() => {
        const docScrollW = document.documentElement.scrollWidth;
        const innerW = window.innerWidth;
        const hasPublicStore = document.body.classList.contains("public-store");
        const searchEl = document.querySelector("#search");
        const searchWidth = searchEl ? Math.round(searchEl.getBoundingClientRect().width) : 0;
        const buttons = Array.from(document.querySelectorAll(".tools nav button")).map((button) => {
          const range = document.createRange();
          range.selectNodeContents(button);
          const rect = button.getBoundingClientRect();
          return {
            tab: button.dataset.tab,
            text: button.textContent.trim(),
            scrollW: button.scrollWidth,
            clientW: button.clientWidth,
            rectCount: range.getClientRects().length,
            top: Math.round(rect.top),
            height: Math.round(rect.height),
          };
        });
        return { docScrollW, innerW, hasPublicStore, searchWidth, buttons };
      });

      assert.equal(metrics.hasPublicStore, false, `expected non-public store at width=${width}`);
      assert.equal(metrics.buttons.length, 5, `expected 5 browse tabs at width=${width}`);
      assert.ok(
        metrics.docScrollW <= metrics.innerW,
        `Horizontal overflow at width=${width}: scrollWidth=${metrics.docScrollW} > innerWidth=${metrics.innerW}`,
      );
      assert.ok(
        metrics.searchWidth >= 140,
        `#search too narrow at width=${width}: width=${metrics.searchWidth}px < 140px`,
      );
      for (const b of metrics.buttons) {
        assert.ok(
          b.scrollW <= b.clientW,
          `Clipped button '${b.text}' at width=${width}: scrollW=${b.scrollW} > clientW=${b.clientW}`,
        );
        assert.equal(
          b.rectCount,
          1,
          `Wrapped label '${b.text}' at width=${width}: getClientRects=${b.rectCount}`,
        );
      }
      if (width >= 768) {
        const tops = metrics.buttons.map((b) => b.top);
        assert.ok(
          Math.max(...tops) - Math.min(...tops) <= 2,
          `Desktop width=${width} must keep all 5 tabs on a single row (got tops=${JSON.stringify(tops)})`,
        );
      }
    }

    const seenCsp = await page.evaluate(() => window.__cspViolations || []);
    for (const v of seenCsp) cspViolations.push(v);
    assert.deepEqual(cspViolations, [], `unexpected CSP violations: ${cspViolations.join("; ")}`);
    assert.deepEqual(pageErrors, [], `unexpected page errors: ${pageErrors.join("; ")}`);
  },
);
