import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { profiles } from "../platforms/profiles.mjs";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");

const EXPECTED_PLATFORM_TITLES = {
  "web-wasm": "Web Runtime",
  "roc-world": "Plaza World",
  "roc-world-pure": "Pure World",
  "roc-stdio": "Terminal",
  "roc-html": "HTML",
  "roc-gopher": "Gopher",
  "roc-gemini": "Gemini",
  "roc-telnet": "Telnet",
  "roc-ssh": "SSH",
  "roc-egui": "egui",
  "roc-iced": "Iced",
};

const CABINET_SVG_IDS = [
  "web-wasm",
  "roc-world",
  "roc-world-pure",
  "roc-stdio",
  "roc-html",
  "roc-gopher",
  "roc-gemini",
  "roc-telnet",
  "roc-ssh",
];

test("oracle: profiles.mjs exposes clean platform display titles and upstreamNames without Roc prefix", () => {
  for (const p of profiles) {
    assert.doesNotMatch(p.title, /^Roc\s+/i, `${p.id} title should not start with 'Roc '`);
    assert.doesNotMatch(p.upstreamName ?? "", /^Roc\s+/i, `${p.id} upstreamName should not start with 'Roc '`);
    if (Object.hasOwn(EXPECTED_PLATFORM_TITLES, p.id)) {
      assert.equal(p.title, EXPECTED_PLATFORM_TITLES[p.id], `${p.id} title`);
      assert.equal(p.upstreamName, EXPECTED_PLATFORM_TITLES[p.id], `${p.id} upstreamName`);
    }
  }
  const byId = new Map(profiles.map((p) => [p.id, p]));
  assert.equal(byId.get("roc-world").kind, "platform");
  assert.equal(byId.get("roc-world").rocAppPlatform, true);
  assert.equal(byId.get("roc-stdio").runtimeKind, "id-roc-platform");
  assert.equal(byId.get("roc-egui").kind, "fixture-subset");
  assert.equal(byId.get("roc-iced").kind, "fixture-subset");
});

test("oracle: src/store.mjs web-wasm seed uses Web Runtime and App developers", () => {
  const src = readFileSync(resolve(root, "src/store.mjs"), "utf8");
  assert.doesNotMatch(src, /"Roc Web Platform"/, "src/store.mjs must not contain 'Roc Web Platform'");
  assert.doesNotMatch(src, /"Roc developers"/, "src/store.mjs must not contain 'Roc developers'");
  assert.match(src, /\["web-wasm",\s*"Web Runtime"/);
  assert.match(src, /upstreamName:\s*"Web Runtime"/);
});

test("oracle: cabinet icon SVGs contain clean platform marquee titles without Roc prefix", () => {
  for (const id of CABINET_SVG_IDS) {
    const svg = readFileSync(resolve(root, `store/cabinet-icons/${id}.svg`), "utf8");
    const expected = EXPECTED_PLATFORM_TITLES[id];
    assert.doesNotMatch(svg, /\bROC\s+(WORLD|STDIO|HTML|GOPHER|GEMINI|TELNET|SSH|WEB)\b/i, `${id}.svg marquee`);
    assert.ok(
      svg.includes(`aria-label="${expected}`),
      `${id}.svg should have aria-label starting with "${expected}"`,
    );
  }
});

test("oracle: store/store.mjs otherHosts labels omit raw roc-* IDs from user markup", () => {
  const src = readFileSync(resolve(root, "store/store.mjs"), "utf8");
  assert.match(src, /"roc-world":\s*"Plaza World"/);
  assert.match(src, /"roc-web-wasm":\s*"Web"/);
  assert.doesNotMatch(src, /otherHosts\[name\]\s*\+\s*"\s*·\s*"\s*\+\s*name/, "compatibility badge must not append raw roc-* ID");
  assert.match(src, /span\.dataset\.platformId\s*=\s*name/, "technical platform ID should remain in data-platform-id");
});

test("oracle: navigation links in public.ts, haven/dock.mjs, and community/palette.mjs drop stale competitor IDs", () => {
  for (const rel of ["src/public.ts", "haven/dock.mjs", "community/palette.mjs"]) {
    const content = readFileSync(resolve(root, rel), "utf8");
    assert.doesNotMatch(content, /\?app=(phpbb|obsidian|jira|notion|twitter|instagram|pastebin)\b/, `${rel} stale ?app= link`);
  }
  const palette = readFileSync(resolve(root, "community/palette.mjs"), "utf8");
  assert.doesNotMatch(palette, /phpBB/i, "community/palette.mjs should not label Forums as phpBB");
});
