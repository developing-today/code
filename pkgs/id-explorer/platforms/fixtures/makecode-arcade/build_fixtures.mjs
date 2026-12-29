#!/usr/bin/env node
// Reproducible clean-room Arcade Block Simulator fixture generator (#31707).
// Produces sprite_dash.mkcd and negative security/bounds fixtures
// (proto-pollution.mkcd, network-url.mkcd, deep-nested.mkcd, huge-sprite.mkcd,
// infinite-loop.mkcd, bad-schema.mkcd) plus manifest.json.
// CLI contract (#3352): accepts zero arguments; any argument exits 2.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";
import { ARCADE_SCHEMA } from "../../adapters/makecode-arcade.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs\n");
  process.exit(2);
}

const here = path.dirname(fileURLToPath(import.meta.url));
const enc = (obj) => new TextEncoder().encode(`${JSON.stringify(obj, null, 2)}\n`);
const encRaw = (str) => new TextEncoder().encode(str);

// Clean self-contained fixture: sprite_dash.mkcd
const spriteDash = {
  schema: ARCADE_SCHEMA,
  title: "Sprite Dash",
  bgColor: 8,
  sprites: {
    hero: {
      rows: [
        "..7777..",
        ".777777.",
        ".71f71f.",
        ".777777.",
        ".777777.",
        "..7..7..",
        "..7..7..",
        ".44..44.",
      ],
    },
    coin: {
      rows: [
        "..55..",
        ".5555.",
        "551155",
        "551155",
        ".5555.",
        "..55..",
      ],
    },
  },
  onStart: [
    { op: "set", name: "speed", value: 4 },
    { op: "info.setScore", value: 0 },
    { op: "sprite.create", id: "player", sprite: "hero", x: 20, y: 56, kind: "player" },
    { op: "sprite.create", id: "coin", sprite: "coin", x: 32, y: 57, kind: "food" },
    { op: "sprite.say", id: "player", text: "GO!" },
  ],
  onUpdate: [
    { op: "scene.bg", color: 8 },
    { op: "scene.drawRect", x: 2, y: 2, w: 156, h: 116, color: 9 },
    {
      op: "if",
      cond: { btn: "left" },
      then: [{ op: "sprite.move", id: "player", dx: { bin: ["-", 0, { var: "speed" }] }, dy: 0 }],
    },
    {
      op: "if",
      cond: { btn: "right" },
      then: [{ op: "sprite.move", id: "player", dx: { var: "speed" }, dy: 0 }],
    },
    {
      op: "if",
      cond: { btn: "up" },
      then: [{ op: "sprite.move", id: "player", dx: 0, dy: { bin: ["-", 0, { var: "speed" }] } }],
    },
    {
      op: "if",
      cond: { btn: "down" },
      then: [{ op: "sprite.move", id: "player", dx: 0, dy: { var: "speed" } }],
    },
    { op: "sprite.clamp", id: "player" },
    {
      op: "if",
      cond: { overlaps: ["player", "coin"] },
      then: [
        { op: "info.changeScore", by: 10 },
        { op: "sprite.setPos", id: "coin", x: { rand: [16, 136] }, y: { rand: [16, 96] } },
        { op: "sprite.say", id: "player", text: "NICE!" },
        { op: "music.playTone", freq: 523, durationMs: 80 },
      ],
    },
    { op: "scene.text", text: "DASH", x: 8, y: 6, color: 1 },
  ],
};

// Negative: proto-pollution.mkcd (raw JSON string so __proto__ is emitted as own key)
const protoPollutionRaw = `{\n  "schema": "${ARCADE_SCHEMA}",\n  "title": "Proto Probe",\n  "__proto__": { "polluted": true },\n  "sprites": {},\n  "onStart": [],\n  "onUpdate": []\n}\n`;

// Negative: network-url.mkcd
const networkUrl = {
  schema: ARCADE_SCHEMA,
  title: "Net Probe",
  sprites: {},
  onStart: [{ op: "sprite.say", id: "x", text: "https://example.invalid/exfil" }],
  onUpdate: [],
};

// Negative: deep-nested.mkcd (depth > 32)
const depthBomb = `${"{".repeat(40)}"a":1${"}".repeat(40)}\n`;

// Negative: huge-sprite.mkcd (dimension > 64)
const hugeSprite = {
  schema: ARCADE_SCHEMA,
  title: "Huge Sprite",
  sprites: {
    giant: {
      rows: Array.from({ length: 70 }, () => "1".repeat(70)),
    },
  },
  onStart: [],
  onUpdate: [],
};

// Negative: infinite-loop.mkcd
const infiniteLoop = {
  schema: ARCADE_SCHEMA,
  title: "Infinite Loop Guard",
  sprites: {},
  onStart: [],
  onUpdate: [{ op: "while", cond: true, body: [{ op: "inc", name: "n", by: 1 }] }],
};

// Negative: bad-schema.mkcd
const badSchema = {
  schema: "wrong.schema/v99",
  title: "Bad Schema",
  sprites: {},
  onStart: [],
  onUpdate: [],
};

const fixtures = [
  {
    file: "sprite_dash.mkcd",
    bytes: enc(spriteDash),
    cartridgeId: "makecode-arcade/sprite-dash",
    title: "Sprite Dash",
    description:
      "Original clean-room offline arcade block bundle with pixel-art hero and coin sprites, controller movement, collision scoring, sprite.say bubble, muted tone metadata, and arena border rendering.",
    quirks: {},
    keyMap: {
      ArrowLeft: "Move hero left",
      ArrowRight: "Move hero right",
      ArrowUp: "Move hero up",
      ArrowDown: "Move hero down",
    },
  },
  {
    file: "proto-pollution.mkcd",
    bytes: encRaw(protoPollutionRaw),
    cartridgeId: "makecode-arcade/proto-pollution",
    title: "Prototype Pollution Negative Fixture",
    description: "Negative security fixture embedding a raw __proto__ key.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
  {
    file: "network-url.mkcd",
    bytes: enc(networkUrl),
    cartridgeId: "makecode-arcade/network-url",
    title: "Embedded URL Negative Fixture",
    description: "Negative security fixture embedding an https:// URL rejected by offline bundle validation.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
  {
    file: "deep-nested.mkcd",
    bytes: encRaw(depthBomb),
    cartridgeId: "makecode-arcade/deep-nested",
    title: "Deep Nesting Negative Fixture",
    description: "Negative parser fixture exceeding the 32-level JSON nesting depth guard.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
  {
    file: "huge-sprite.mkcd",
    bytes: enc(hugeSprite),
    cartridgeId: "makecode-arcade/huge-sprite",
    title: "Oversized Sprite Negative Fixture",
    description: "Negative bounds fixture declaring a 70x70 sprite exceeding the 64x64 limit.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
  {
    file: "infinite-loop.mkcd",
    bytes: enc(infiniteLoop),
    cartridgeId: "makecode-arcade/infinite-loop",
    title: "Infinite Loop Guard",
    description: "Negative fuel-budget fixture running while(true) to verify deterministic fuel_exhausted cutoff.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
  {
    file: "bad-schema.mkcd",
    bytes: enc(badSchema),
    cartridgeId: "makecode-arcade/bad-schema",
    title: "Bad Schema Negative Fixture",
    description: "Negative validation fixture with an unsupported schema identifier.",
    quirks: { negativeFixture: true },
    keyMap: {},
  },
];

const manifest = [];
for (const fx of fixtures) {
  fs.writeFileSync(path.join(here, fx.file), fx.bytes);
  const sha = sha256Hex(fx.bytes);
  manifest.push({
    schema: "id.cartridge-manifest/v1",
    cartridgeId: fx.cartridgeId,
    systemId: "makecode-arcade",
    profileId: "pxt-arcade-subset-v1",
    title: fx.title,
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: sha,
    sizeBytes: fx.bytes.length,
    description: fx.description,
    licenseEvidence: "pkgs/id-explorer/platforms/notices/makecode-arcade.json",
    quirks: fx.quirks,
    keyMap: fx.keyMap,
    deepLink: `/try/system/makecode-arcade/cart/${fx.cartridgeId.split("/")[1]}/?sha256=${sha.slice(0, 12)}`,
  });
}

fs.writeFileSync(path.join(here, "manifest.json"), `${JSON.stringify(manifest, null, 2)}\n`);

// ---------- Negative .wasm Fixtures (not listed in manifest.json; manifest stays length 7) ----------
// 1. bad-import.wasm: imports env.forbidden () -> ()
const badImportWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x02, 0x11, 0x01,
  0x03, 0x65, 0x6e, 0x76,
  0x09, 0x66, 0x6f, 0x72, 0x62, 0x69, 0x64, 0x64, 0x65, 0x6e,
  0x00, 0x00,
]);
fs.writeFileSync(path.join(here, "bad-import.wasm"), badImportWasm);

// 2. oversized-mem.wasm: declares min=257, max=257 pages (> 4 MiB = 64 pages)
const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x06, 0x01, 0x01, 0x81, 0x02, 0x81, 0x02,
]);
fs.writeFileSync(path.join(here, "oversized-mem.wasm"), oversizedMemWasm);

// 3. start-section.wasm: contains forbidden start section (id 8)
const startSectionWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x01, 0x04, 0x01, 0x60, 0x00, 0x00,
  0x03, 0x02, 0x01, 0x00,
  0x08, 0x01, 0x00,
  0x0a, 0x04, 0x01, 0x02, 0x00, 0x0b,
]);
fs.writeFileSync(path.join(here, "start-section.wasm"), startSectionWasm);

process.stdout.write(`Wrote ${fixtures.length} Arcade Block Simulator fixtures, 3 negative WASM fixtures, and manifest.json\n`);
