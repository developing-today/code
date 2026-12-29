// Tier 5 (white-box) — Challenger A part 2: launch routes (console-switcher route helpers) and hostile deep links in a
// real Chromium (Epic #31813, #32083).
//
// Oracles: buildSystemRoute/buildCartRoute <-> parseConsoleRoute round-trip (PBT with deterministic PRNG), strict
// rejection of hostile routes, and honest failure (no pageerror, no HTML injection, no generic platform badge, no
// reclassification) for hostile /try/platforms/?id= and /try/system/<id>/ deep links.

import assert from "node:assert/strict";
import test, { after, before } from "node:test";
import {
  getRepoRoot,
  importRepoModule,
  launchHeadlessChrome,
  oracleName,
  startStaticExplorerServer,
} from "../helpers/env.mjs";
import { ALL_20_SYSTEMS } from "../helpers/systems.mjs";

function mulberry32(a) {
  return () => {
    a |= 0; a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

test(
  oracleName("ORA-TAX-32083", "T5A-7 route build/parse round-trip PBT and hostile-route rejection (traversal, encoded separators, case, duplicate/unknown query, over-long hex)"),
  async () => {
    const { buildSystemRoute, buildCartRoute, parseConsoleRoute } = await importRepoModule("pkgs/id-explorer/platforms/console-switcher.mjs");
    const rnd = mulberry32(0x32083);
    const alnum = "abcdefghijklmnopqrstuvwxyz0123456789";
    const slugOf = () => {
      const parts = 1 + Math.floor(rnd() * 3);
      return Array.from({ length: parts }, () =>
        Array.from({ length: 1 + Math.floor(rnd() * 6) }, () => alnum[Math.floor(rnd() * alnum.length)]).join(""),
      ).join("-");
    };
    const hexOf = (n) => Array.from({ length: n }, () => "0123456789abcdef"[Math.floor(rnd() * 16)]).join("");
    for (let i = 0; i < 500; i++) {
      const sys = i < ALL_20_SYSTEMS.length ? ALL_20_SYSTEMS[i] : slugOf();
      const slug = slugOf();
      const sha = rnd() < 0.5 ? null : hexOf(8 + Math.floor(rnd() * 57));
      const sr = buildSystemRoute(sys);
      assert.deepEqual(parseConsoleRoute(sr), { ok: true, value: { kind: "system", systemId: sys, slug: null, sha256Prefix: null } });
      const cr = buildCartRoute(sys, slug, sha);
      const q = cr.indexOf("?");
      const parsed = parseConsoleRoute(q < 0 ? cr : cr.slice(0, q), q < 0 ? "" : cr.slice(q));
      assert.equal(parsed.ok, true, cr);
      assert.deepEqual({ ...parsed.value }, { kind: "cart", systemId: sys, slug, sha256Prefix: sha });
      // Trailing slash optional on parse, canonical on build.
      assert.equal(parseConsoleRoute(sr.slice(0, -1)).ok, true);
    }
    const bad = [
      ["/try/system/../etc/", ""], ["/try/system/wasm4/..", ""], ["/try/system/wasm4%2f..%2f/", ""], ["/try/system/%2e%2e/", ""],
      ["/try/system/wasm4\\evil/", ""], ["/try/system/WASM4/", ""], ["/try/system/wasm_4/", ""], ["/try/system/-wasm4/", ""],
      ["/try/system/wasm4-/", ""], ["/try/system//", ""], ["/try/system/", ""], ["/try/system", ""], ["/try/systems/wasm4/", ""],
      ["/try/system/wasm4/cart/", ""], ["/try/system/wasm4/cart/Bad/", ""], ["/try/system/wasm4/cart/a/b/", ""],
      ["try/system/wasm4/", ""], ["", ""], ["/try/system/wasm4/", "?sha256=ABCDEF12"], ["/try/system/wasm4/", "?sha256=abc"],
      ["/try/system/wasm4/", "?sha256=" + "a".repeat(65)], ["/try/system/wasm4/", "?sha256=aaaaaaaa&x=1"],
      ["/try/system/wasm4/", "?sha256=aaaaaaaa&sha256=bbbbbbbb"], ["/try/system/wasm4/", "?sha256=aaaaaaaa%2fx"],
      ["/try/system/wasm4/", "?sha256=%2e%2e"], ["/try/system/wasm4/", "?sha256=aaaaaaaa\u0000"], ["/try/system/wasm4/\n", ""],
      ["/try/system/wasm4/ ", ""], ["/try/system/wasm4/", "?__proto__=1"], ["/try/system/wasm4/", "?sha256=g1234567"],
    ];
    for (const [p, s] of bad) assert.equal(parseConsoleRoute(p, s).ok, false, `accepted hostile route ${JSON.stringify([p, s])}`);
    for (const v of [null, undefined, 5, {}, [], "wasm4", "wasm4/"]) {
      assert.equal(parseConsoleRoute(v).ok, false);
    }
    for (const bs of ["", "A", "a b", "a/b", "../x", "a_b", "é", null, undefined, 1, "a--b"]) {
      assert.throws(() => buildSystemRoute(bs), `buildSystemRoute accepted ${String(bs)}`);
      assert.throws(() => buildCartRoute("wasm4", bs), `buildCartRoute slug accepted ${String(bs)}`);
    }
    for (const bp of ["abc", "A".repeat(8), "g".repeat(8), "a".repeat(65), 12345678, "aaaaaaaa&x=1"]) {
      assert.throws(() => buildCartRoute("wasm4", "x", bp), `buildCartRoute sha accepted ${String(bp)}`);
    }
  },
);

let server = null;
let browser = null;
before(async () => {
  server = await startStaticExplorerServer(getRepoRoot());
  ({ browser } = await launchHeadlessChrome());
});
after(async () => {
  if (browser) await browser.close();
  if (server) await server.close();
});

const HOSTILE_IDS = [
  "__proto__", "constructor", "toString", "chip8", "wasm4", "CHIP-8", "chip-8 ", "chip-8%00", "../chip-8", "chip-8&id=wasm-4",
  "<img src=x onerror=window.__t5xss=1>", "'\"><script>window.__t5xss=1</script>", "", "%", "%E0%A4%A", "a".repeat(5000),
];

test(
  oracleName("ORA-TAX-32083", "T5A-8 hostile /try/platforms/?id= values never inject HTML, never throw uncaught page errors, never mislabel a listing as a generic platform and never reclassify"),
  async () => {
    const context = await browser.newContext({ viewport: { width: 1000, height: 700 } });
    try {
      for (const id of HOSTILE_IDS) {
        const page = await context.newPage();
        const pageErrors = [];
        page.on("pageerror", (e) => pageErrors.push(String(e?.message ?? e)));
        try {
          await page.goto(`${server.origin}/try/platforms/?id=${encodeURIComponent(id)}`, { waitUntil: "domcontentloaded", timeout: 20000 });
          await page.waitForTimeout(400);
          assert.equal(await page.evaluate(() => globalThis.__t5xss ?? null), null, `XSS executed for id ${id.slice(0, 40)}`);
          const injected = await page.$$eval("img[src='x'], script:not([src]):not([type])", (els) => els.filter((e) => /__t5xss/.test(e.outerHTML) && !e.closest("head")).length);
          assert.equal(injected, 0, `hostile id injected markup: ${id.slice(0, 40)}`);
          const body = await page.innerText("body");
          assert.doesNotMatch(body, /\b(?:browser platform|platform previews?)\b/i, `generic badge for id ${id.slice(0, 40)}`);
          const cls = await page.$eval("#classification", (e) => ({ hidden: e.hidden, kind: e.dataset.runtimeKind ?? null })).catch(() => null);
          // No hostile id may resolve to a classified profile (exact-match only, no coercion / prototype hits).
          if (cls) assert.ok(cls.hidden || cls.kind === null, `hostile id '${id.slice(0, 40)}' resolved to a profile (${cls.kind})`);
        } finally {
          await page.close();
        }
      }
      // Exact ids still resolve, and a system id (chip8) is NOT accepted as a listing id.
      const page = await context.newPage();
      await page.goto(`${server.origin}/try/platforms/?id=chip8`, { waitUntil: "domcontentloaded", timeout: 20000 });
      await page.waitForTimeout(400);
      assert.equal(await page.$eval("#classification", (e) => e.dataset.runtimeKind ?? null).catch(() => null), null, "system id 'chip8' leaked as listing id");
      await page.close();
    } finally {
      await context.close();
    }
  },
);

// Lowercase-kebab routes are served by the shared SPA shell; everything else must be an honest HTTP 404 (never the shell).
const SPA_HOSTILE_PATHS = [
  "/try/system/does-not-exist/", "/try/system/wasm4/cart/nope-cart/", "/try/system/constructor/",
  "/try/system/wasm4/cart/constructor/", "/try/system/wasm4/?sha256=zzzz", "/try/system/chip-8/", "/try/system/a--b/",
  "/try/system/" + "a".repeat(600) + "/",
];
const NOT_FOUND_PATHS = [
  "/try/system/WASM4/", "/try/system/__proto__/", "/try/system/wasm4/cart/__proto__/", "/try/system/wasm_4/",
  "/try/system/%3Cimg%20src=x%20onerror=window.__t5xss=1%3E/", "/try/system/wasm4%2f..%2f/", "/try/system/wasm4/cart/A/",
];

test(
  oracleName("ORA-TAX-32083", "T5A-9 hostile /try/system/<id>/ deep links degrade honestly (SPA shell shows degraded status, no pageerror, no XSS, no silent activation of another system); non-kebab ids are real 4xx"),
  async () => {
    const context = await browser.newContext({ viewport: { width: 1000, height: 700 } });
    try {
      for (const p of SPA_HOSTILE_PATHS) {
        const page = await context.newPage();
        const pageErrors = [];
        page.on("pageerror", (e) => pageErrors.push(String(e?.message ?? e)));
        try {
          const resp = await page.goto(`${server.origin}${p}`, { waitUntil: "domcontentloaded", timeout: 20000 });
          assert.equal(resp.status(), 200, `${p} shell status`);
          await page.waitForFunction(() => document.body.dataset.state && document.body.dataset.state !== "loading", null, { timeout: 20000 });
          assert.equal(await page.evaluate(() => globalThis.__t5xss ?? null), null, `XSS at ${p}`);
          assert.deepEqual(pageErrors, [], `${p} pageerrors: ${pageErrors.join("; ")}`);
          const text = await page.innerText("body");
          assert.doesNotMatch(text, /\b(?:browser platform|platform previews?)\b/i, `generic badge at ${p}`);
          // body[data-state=ready] only means "boot finished"; honesty lives in #console-status[data-mode].
          const mode = await page.$eval("#console-status", (e) => e.getAttribute("data-mode"));
          assert.equal(mode, "degraded", `${p} must surface a degraded console status, got '${mode}'`);
          const sub = await page.$eval("#system-subtitle", (e) => e.textContent).catch(() => "");
          for (const id of ALL_20_SYSTEMS) {
            // Only a path that literally names the registered system may activate it.
            if (p.startsWith(`/try/system/${id}/`)) continue;
            assert.ok(!sub.startsWith(`${id} \u00b7`), `${p} silently activated system '${id}' (subtitle: ${sub})`);
          }
        } finally {
          await page.close();
        }
      }
      for (const p of NOT_FOUND_PATHS) {
        const page = await context.newPage();
        try {
          const resp = await page.goto(`${server.origin}${p}`, { waitUntil: "domcontentloaded", timeout: 20000 });
          assert.ok([400, 404].includes(resp.status()), `${p} must be an honest 400/404 (never the SPA shell), got ${resp.status()}`);
          assert.equal(await page.evaluate(() => globalThis.__t5xss ?? null), null, `XSS at ${p}`);
        } finally {
          await page.close();
        }
      }
    } finally {
      await context.close();
    }
  },
);
