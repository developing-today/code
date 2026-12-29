import assert from "node:assert/strict";
import { existsSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import test from "node:test";
import {
  GENRE_CATALOG,
  discoverApp,
  discoverCatalog,
  genreFallbackIcon,
  isValidGenreSlug,
  storeActor,
  storeResponse,
} from "../src/store.mjs";
import { CABINET_REGISTRY } from "../super/cabinet-registry.mjs";
import { catalogDb } from "./catalog-db.mjs";

const PKG_DIR = resolve(import.meta.dirname, "..");
const STORE_DIR = join(PKG_DIR, "store");

function assertLocalStoreAsset(urlPath, label) {
  assert.equal(typeof urlPath, "string", `${label} must be a string`);
  assert.ok(urlPath.startsWith("/try/store/"), `${label} must start with /try/store/: ${urlPath}`);
  assert.equal(/[\s?#\0\\]/.test(urlPath), false, `${label} contains unsafe chars: ${urlPath}`);
  const parts = urlPath.split("/").slice(1);
  assert.ok(parts.every((seg) => seg.length > 0 && seg !== "." && seg !== ".."), `${label} unsafe segment: ${urlPath}`);
  const diskPath = join(STORE_DIR, urlPath.slice("/try/store/".length));
  assert.ok(existsSync(diskPath), `${label} missing on disk: ${diskPath}`);
  assert.ok(statSync(diskPath).size > 0, `${label} empty on disk: ${diskPath}`);
  return diskPath;
}

function assertValidSvg(diskPath, label) {
  const raw = readFileSync(diskPath, "utf8").trim();
  assert.ok(raw.startsWith("<svg"), `${label} must start with <svg: ${diskPath}`);
  assert.ok(raw.includes("</svg>"), `${label} must end with </svg>: ${diskPath}`);
  assert.ok(/aria-label="[^"]+"/.test(raw), `${label} must define non-empty aria-label: ${diskPath}`);
}

test("oracle: every /try/store/ asset across all 405 API listings and 406 discovery entries exists and uses bespoke icons", async (t) => {
  const db = catalogDb();
  t.after(db.close);
  const actor = await storeActor("issuer/subject", "owner@example.org", "owner@example.org");
  const res = await storeResponse(new Request("https://id.test/try/store/api"), db, actor);
  assert.equal(res.status, 200);
  const { listings } = await res.json();
  assert.ok(listings.length >= 405, `expected >= 405 API listings, got ${listings.length}`);

  const full = discoverCatalog({ includeWorldOnly: true, includeFixtures: true });
  assert.ok(full.appCount >= 406, `expected >= 406 discovery entries, got ${full.appCount}`);

  for (const [surface, items] of [["store-api", listings], ["discoverCatalog", full.apps]]) {
    for (const item of items) {
      assert.ok(item.cabinetIcon, `${surface}:${item.id} missing cabinetIcon`);
      assert.equal(
        item.cabinetIcon.startsWith("/try/store/cabinet-icons/genres/"),
        false,
        `${surface}:${item.id} must use a bespoke cabinetIcon, got ${item.cabinetIcon}`,
      );
      const iconPath = assertLocalStoreAsset(item.cabinetIcon, `${surface}:${item.id}.cabinetIcon`);
      assertValidSvg(iconPath, `${surface}:${item.id}.cabinetIcon`);

      for (const mediaField of ["screenshot", "image"]) {
        if (item[mediaField]) {
          assertLocalStoreAsset(item[mediaField], `${surface}:${item.id}.${mediaField}`);
        }
      }
    }
  }
});

test("oracle: every GENRE_CATALOG slug plus default has a valid non-empty genre fallback SVG", () => {
  for (const slug of [...GENRE_CATALOG, "default"]) {
    const iconUrl = genreFallbackIcon(slug);
    assert.equal(iconUrl, `/try/store/cabinet-icons/genres/${slug}.svg`);
    const diskPath = assertLocalStoreAsset(iconUrl, `genre:${slug}`);
    assertValidSvg(diskPath, `genre:${slug}`);
  }
});

test("oracle: store/sw.js PRECACHE_URLS static files all exist under pkgs/id-explorer/", () => {
  const swSource = readFileSync(join(STORE_DIR, "sw.js"), "utf8");
  const m = swSource.match(/const PRECACHE_URLS = \[([\s\S]*?)\];/);
  assert.ok(m, "PRECACHE_URLS not found in store/sw.js");
  const urls = [...m[1].matchAll(/"([^"]+)"/g)].map((x) => x[1]);
  assert.ok(urls.length >= 10, `expected >= 10 precache URLs, got ${urls.length}`);
  for (const urlPath of urls) {
    if (urlPath.endsWith("/")) continue;
    assert.ok(urlPath.startsWith("/try/"), `unexpected precache prefix: ${urlPath}`);
    const rel = urlPath.slice("/try/".length);
    const diskPath = join(PKG_DIR, rel);
    assert.ok(existsSync(diskPath), `PRECACHE_URLS target missing: ${urlPath} -> ${diskPath}`);
    assert.ok(statSync(diskPath).size > 0, `PRECACHE_URLS target empty: ${diskPath}`);
  }
});

test("oracle: every playable web app seed is pinned in CABINET_REGISTRY with zero duplicates", () => {
  assert.equal(new Set(CABINET_REGISTRY).size, CABINET_REGISTRY.length, "duplicate IDs in CABINET_REGISTRY");
  const pinned = new Set(CABINET_REGISTRY);
  const full = discoverCatalog({ includeWorldOnly: true, includeFixtures: false });
  const unpinned = full.apps
    .filter((a) => a.kind === "app" && a.id !== "super" && a.programKind !== "local-service")
    .filter((a) => !pinned.has(a.id))
    .map((a) => a.id);
  assert.deepEqual(unpinned, [], `unpinned web apps missing from CABINET_REGISTRY: ${unpinned.join(", ")}`);
});

test("pbt: 250 randomized/adversarial inputs never produce unsafe or escaping cabinet icon paths", () => {
  let seed = 0x5eed1234;
  const next = () => {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    return seed;
  };
  const alphabet = "abcdefghijklmnopqrstuvwxyz0123456789-_./\\?#@ %ABCDEFGHIJKLMNOPQRSTUVWXYZ";
  const adversarial = [
    "", "   ", "__proto__", "constructor", "prototype", "toString", "valueOf",
    "../secret", "../../etc/passwd", "/try/store/../secret.svg", "javascript:alert(1)",
    "//evil.example/a.svg", "https://evil.example/a.svg", "/try/store/a.svg?x=1",
    "/try/store/a.svg#frag", "/try/store/a\\b.svg", "bad\0slug", "A-Z", "-lead", "trail-",
  ];
  const samples = [...adversarial];
  for (let i = 0; i < 230; i++) {
    const len = next() % 24;
    let s = "";
    for (let j = 0; j < len; j++) s += alphabet[next() % alphabet.length];
    samples.push(s);
  }
  for (const input of samples) {
    const fallback = genreFallbackIcon(input);
    assert.ok(fallback.startsWith("/try/store/cabinet-icons/genres/"), `bad prefix for ${JSON.stringify(input)}`);
    assert.ok(fallback.endsWith(".svg"), `bad suffix for ${JSON.stringify(input)}`);
    assert.equal(fallback.includes(".."), false, `traversal in fallback for ${JSON.stringify(input)}`);
    assert.equal(/[\s?#\0\\]/.test(fallback), false, `unsafe char in fallback for ${JSON.stringify(input)}`);
    if (!isValidGenreSlug(input) || !GENRE_CATALOG.includes(input)) {
      assert.equal(fallback, "/try/store/cabinet-icons/genres/default.svg");
    }
    const app = discoverApp({
      id: "pbt-app",
      title: "PBT App",
      primaryGenre: input,
      genres: [input],
      cabinetIcon: input,
    });
    assert.ok(app.cabinetIcon.startsWith("/try/store/cabinet-icons/"), `bad app.cabinetIcon for ${JSON.stringify(input)}`);
    assert.equal(app.cabinetIcon.includes(".."), false, `traversal in app.cabinetIcon for ${JSON.stringify(input)}`);
    assert.equal(/[\s?#\0\\]/.test(app.cabinetIcon), false, `unsafe char in app.cabinetIcon for ${JSON.stringify(input)}`);
  }
});

test("oracle: every backticked pkgs/id-explorer or local module path in README.md exists on disk", () => {
  const readme = readFileSync(join(PKG_DIR, "README.md"), "utf8");
  const repoRoot = resolve(PKG_DIR, "../..");
  const matches = [...readme.matchAll(/`((?:pkgs\/id-explorer|src|platforms|store|super|player|test)\/[A-Za-z0-9._/-]+\.(?:mjs|js|ts|py|json|md|sh|sql|css|html|svg))`/g)];
  assert.ok(matches.length > 0, "expected file path citations in pkgs/id-explorer/README.md");
  const missing = [];
  for (const [, p] of matches) {
    if (p.includes("*") || p.includes("<")) continue;
    const diskPath = p.startsWith("pkgs/id-explorer/") ? join(repoRoot, p) : join(PKG_DIR, p);
    if (!existsSync(diskPath)) missing.push(p);
  }
  assert.deepEqual(missing, [], `broken paths in pkgs/id-explorer/README.md: ${missing.join(", ")}`);
});
