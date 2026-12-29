#!/usr/bin/env node
// Deterministic clean-room fixture generator for LowRes NX (#31708).
// Run: node pkgs/id-explorer/platforms/fixtures/lowres-nx/build_fixtures.mjs
//
// Argument contract (#3352): takes NO arguments. Any argument exits with code 2.

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { sha256Hex } from "../../sha256.mjs";

if (process.argv.length > 2) {
  process.stderr.write("usage: node build_fixtures.mjs (takes no arguments)\n");
  process.exit(2);
}

const here = path.dirname(fileURLToPath(import.meta.url));
const enc = new TextEncoder();

const starboxNx = `' Starbox - Original clean-room LowRes NX fixture
PAL 0, 12, 18, 32
PAL 12, 41, 173, 255
DIM SX(3), SY(3)
FOR I = 0 TO 3
  SX(I) = 20 + I * 36
  SY(I) = 18 + (I MOD 2) * 10
NEXT I
PX = 76
PY = 64
PINGS = PEEK(0)

DO
  IF RIGHT(0) THEN PX = PX + 2
  IF LEFT(0) THEN PX = PX - 2
  IF DOWN(0) THEN PY = PY + 2
  IF UP(0) THEN PY = PY - 2
  IF BUTTON TAP(0, 0) THEN
    PINGS = PINGS + 1
    POKE 0, PINGS
    PLAY 0, 60
  END IF
  GOSUB DRAW_SCENE
  WAIT VBL
LOOP

DRAW_SCENE:
  CLS 0
  FOR I = 0 TO 3
    PLOT SX(I), SY(I), 10
  NEXT I
  BOXF 10, 12, 30, 26, 3
  BOX 10, 12, 30, 26, 7
  LINE 0, 114, 159, 114, 12
  BOXF PX, PY, PX + 7, PY + 7, 9
  INK 7
  TEXT 8, 96, "STARBOX P:" + STR$(PINGS)
  RETURN
`;

const infiniteLoopNx = `DO
  X = X + 1
LOOP
`;

const gosubOverflowNx = `BOOM:
  GOSUB BOOM
  RETURN
`;

const dimOomNx = `DIM HUGE(50000)
END
`;

const binaryNullNx = new Uint8Array([0x43, 0x4c, 0x53, 0x00, 0x30, 0x0a]);

const syntaxErrorNx = `IF 1 = 1 THEN
  CLS 0
`;

const starboxBytes = enc.encode(starboxNx);
fs.writeFileSync(path.join(here, "starbox.nx"), starboxBytes);
fs.writeFileSync(path.join(here, "infinite-loop.nx"), enc.encode(infiniteLoopNx));
fs.writeFileSync(path.join(here, "gosub-overflow.nx"), enc.encode(gosubOverflowNx));
fs.writeFileSync(path.join(here, "dim-oom.nx"), enc.encode(dimOomNx));
fs.writeFileSync(path.join(here, "binary-null.nx"), binaryNullNx);
fs.writeFileSync(path.join(here, "syntax-error.nx"), enc.encode(syntaxErrorNx));

// ---------- Negative .wasm Fixtures ----------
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

// 2. oversized-mem.wasm: declares min=129, max=129 pages (> 8 MiB = 128 pages)
const oversizedMemWasm = new Uint8Array([
  0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00,
  0x05, 0x06, 0x01, 0x01, 0x81, 0x01, 0x81, 0x01,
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

const starboxHash = sha256Hex(starboxBytes);
const manifest = [
  {
    schema: "id.cartridge-manifest/v1",
    cartridgeId: "lowres-nx/starbox",
    systemId: "lowres-nx",
    profileId: "lowres-nx-basic-v1",
    title: "Starbox",
    creator: "developing.today",
    releaseDate: "2026-12-25",
    spdx: "MIT",
    upstreamUrl: "https://github.com/developing-today/code",
    upstreamRevision: "original",
    sha256: starboxHash,
    sizeBytes: starboxBytes.length,
    description: "Original clean-room LowRes NX BASIC program exercising PAL, CLS, INK, DIM, FOR/NEXT, IF/END IF, GOSUB/RETURN, BOXF, BOX, LINE, PLOT, TEXT, UP/DOWN/LEFT/RIGHT/BUTTON TAP, POKE/PEEK persistence, muted PLAY metadata, and WAIT VBL yielding.",
    licenseEvidence: "pkgs/id-explorer/platforms/notices/lowres-nx.json",
    quirks: {
      subset: "Clean-room structured BASIC subset (160x128, 16-color mutable palette); zero upstream LGPL-3.0 code.",
    },
    keyMap: {
      ArrowUp: "Up",
      ArrowDown: "Down",
      ArrowLeft: "Left",
      ArrowRight: "Right",
      z: "Button A (ping & POKE 0)",
    },
    deepLink: `/try/system/lowres-nx/cart/starbox/?sha256=${starboxHash.slice(0, 12)}`,
  },
];
fs.writeFileSync(path.join(here, "manifest.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(`Built LowRes NX fixtures (starbox.nx=${starboxBytes.length}B sha256=${starboxHash.slice(0, 12)})`);
