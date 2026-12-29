import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { assertAdapterContract, validateDiagnostics } from "../adapter-contract.mjs";
import {
  createMakeCodeArcadeAdapter,
  parseArcadeBundle,
  validateMakeCodeArcadeCoreWasm,
  ARCADE_WIDTH,
  ARCADE_HEIGHT,
  ARCADE_BUTTON,
  ARCADE_MAX_BYTES,
  ARCADE_DEFAULT_FUEL_PER_FRAME,
  ARCADE_CORE_MAX_MEMORY_BYTES,
  MAKECODE_ARCADE_SYSTEM_DESCRIPTOR,
} from "../adapters/makecode-arcade.mjs";
import { validateCartridgeManifest } from "../cartridge-manifest.mjs";
import { sha256Hex } from "../sha256.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const adapterPath = path.resolve(here, "../adapters/makecode-arcade.mjs");
const fixturesDir = path.resolve(here, "../fixtures/makecode-arcade");
const readFx = (name) => new Uint8Array(fs.readFileSync(path.join(fixturesDir, name)));

const coreWasmBytes = readFx("core/makecode_arcade_core.wasm");
const badImportWasm = readFx("bad-import.wasm");
const oversizedMemWasm = readFx("oversized-mem.wasm");
const startSectionWasm = readFx("start-section.wasm");

const spriteDash = readFx("sprite_dash.mkcd");
const protoPollution = readFx("proto-pollution.mkcd");
const networkUrl = readFx("network-url.mkcd");
const deepNested = readFx("deep-nested.mkcd");
const hugeSprite = readFx("huge-sprite.mkcd");
const infLoop = readFx("infinite-loop.mkcd");
const badSchema = readFx("bad-schema.mkcd");
const manifest = JSON.parse(fs.readFileSync(path.join(fixturesDir, "manifest.json"), "utf8"));

const makeAdapter = () => createMakeCodeArcadeAdapter({ coreWasmBytes });

test("Arcade Block Simulator WASM core exports plaza_abi_version() === 1, zero imports, and rejects negative WASM fixtures (oracle: Plaza ABI v1)", () => {
  const check = validateMakeCodeArcadeCoreWasm(coreWasmBytes);
  assert.equal(check.ok, true, check.ok ? "" : check.reason);
  assert.equal(check.declaredPages * 65536 <= ARCADE_CORE_MAX_MEMORY_BYTES, true);

  const mod = new WebAssembly.Module(coreWasmBytes);
  assert.equal(WebAssembly.Module.imports(mod).length, 0);
  const inst = new WebAssembly.Instance(mod, {});
  assert.equal(inst.exports.plaza_abi_version(), 1);

  // Negative WASM fixtures rejected by validator and adapter factory/load.
  assert.equal(validateMakeCodeArcadeCoreWasm(badImportWasm).code, "imports_forbidden");
  assert.equal(validateMakeCodeArcadeCoreWasm(oversizedMemWasm).code, "memory_too_large");
  assert.equal(validateMakeCodeArcadeCoreWasm(startSectionWasm).code, "start_section_forbidden");

  assert.throws(() => createMakeCodeArcadeAdapter({ coreWasmBytes: badImportWasm }), /Invalid MakeCode Arcade coreWasmBytes/);
  assert.throws(() => createMakeCodeArcadeAdapter({ coreWasmBytes: oversizedMemWasm }), /Invalid MakeCode Arcade coreWasmBytes/);
  assert.throws(() => createMakeCodeArcadeAdapter({ coreWasmBytes: startSectionWasm }), /Invalid MakeCode Arcade coreWasmBytes/);

  // Fail closed when coreWasmBytes is omitted.
  const noCore = createMakeCodeArcadeAdapter();
  const res = noCore.load(spriteDash);
  assert.equal(res.ok, false);
  assert.equal(res.code, "missing_core_wasm");
});

test("Arcade Block Simulator adapter satisfies Contract #3 with neutral non-affiliated naming and browser-wasm-sync tier (oracle: adapter-contract.mjs)", () => {
  const adapter = makeAdapter();
  const desc = assertAdapterContract(adapter);
  assert.equal(desc.systemId, "makecode-arcade");
  assert.equal(desc.profileId, "pxt-arcade-subset-v1");
  assert.equal(desc.runtimeId, "arcade-sim-cleanroom");
  assert.equal(desc.capabilities.stepMode, "frame");
  assert.equal(desc.cabinetRoute, "/try/system/makecode-arcade/");
  assert.equal(desc.displayName, "Arcade Block Simulator (compatible subset)");
  assert.equal(/microsoft/i.test(desc.displayName), false);

  const diag = adapter.getDiagnostics();
  assert.equal(validateDiagnostics(diag).ok, true);
  assert.equal(diag.executionTier, "browser-wasm-sync");
  assert.equal(diag.instructionStep, false);
  assert.equal(Object.isFrozen(MAKECODE_ARCADE_SYSTEM_DESCRIPTOR), true);
});

test("Arcade adapter contains zero forbidden host/eval/wall-clock APIs (oracle: sandbox policy)", () => {
  const src = fs
    .readFileSync(adapterPath, "utf8")
    .replace(/^\s*\/\/.*$/gm, "")
    .replace(/const FORBIDDEN_TOKEN_RE = .*;/, "");
  for (const pat of [
    /\bnode:/,
    /\brequire\s*\(/,
    /\bimport\s*\(/,
    /\beval\s*\(/,
    /new\s+Function\b/,
    /\bchild_process\b/,
    /\bfetch\s*\(/,
    /\bXMLHttpRequest\b/,
    /\bWebSocket\b/,
    /\bDate\.now\b/,
    /\bperformance\.now\b/,
  ]) {
    assert.equal(pat.test(src), false, `unexpected forbidden pattern ${pat} in makecode-arcade.mjs`);
  }
});

test("parseArcadeBundle rejects proto pollution, embedded URLs, nesting bombs, oversized sprites, bad schema, and oversized payloads (oracle: offline bundle policy)", () => {
  assert.equal(parseArcadeBundle(spriteDash).ok, true);
  assert.equal(parseArcadeBundle(protoPollution).code, "forbidden_key");
  assert.equal(parseArcadeBundle(networkUrl).code, "forbidden_url");
  assert.equal(parseArcadeBundle(deepNested).code, "json_too_deep");
  assert.equal(parseArcadeBundle(hugeSprite).code, "sprite_too_large");
  assert.equal(parseArcadeBundle(badSchema).code, "schema_mismatch");
  assert.equal(parseArcadeBundle(new Uint8Array(ARCADE_MAX_BYTES + 1)).code, "bundle_too_large");
  assert.equal(parseArcadeBundle(new Uint8Array(0)).code, "empty_bundle");
});

test("sprite_dash.mkcd renders 160x120 sprites, handles controller movement, scores on collision, emits muted tone, exposes Contract #4 debug state, and snapshots cleanly (oracle: sprite_dash.mkcd)", () => {
  const adapter = makeAdapter();
  const mutableCopy = new Uint8Array(spriteDash);
  assert.equal(adapter.load(mutableCopy, { cartId: "makecode-arcade/sprite-dash" }).ok, true);
  mutableCopy.fill(0);

  // Atomic load failure preserves active cart.
  assert.equal(adapter.load(protoPollution).ok, false);
  assert.equal(adapter.getDiagnostics().loaded, true);

  const f1 = adapter.runFrame();
  assert.equal(f1.ok, true);
  assert.equal(f1.frameCount, 1);

  const frame = adapter.getFrame();
  assert.equal(frame.width, ARCADE_WIDTH);
  assert.equal(frame.height, ARCADE_HEIGHT);
  assert.equal(frame.rgba.length, ARCADE_WIDTH * ARCADE_HEIGHT * 4);
  // Blue background color 8 = [0x00, 0x3f, 0xad, 0xff] at interior empty cell (10, 10).
  const idx = (10 * ARCADE_WIDTH + 10) * 4;
  assert.deepEqual([frame.rgba[idx], frame.rgba[idx + 1], frame.rgba[idx + 2], frame.rgba[idx + 3]], [0x00, 0x3f, 0xad, 0xff]);

  // Contract #4 debugger inspection
  const dbg = adapter.getDebugState();
  assert.equal(dbg.pc, 0);
  assert.equal(dbg.registers.bgColor, 8);
  assert.equal(dbg.registers.entityCount, 2);
  assert.equal(dbg.registers.varCount, 1);
  assert.equal(dbg.flags.started, true);
  assert.equal(dbg.memorySize, ARCADE_WIDTH * ARCADE_HEIGHT);
  assert.equal(adapter.readMemory(10 * ARCADE_WIDTH + 10, 1)[0], 8);
  const vram = adapter.getVramSnapshot();
  assert.equal(vram.width, ARCADE_WIDTH);
  assert.equal(vram.height, ARCADE_HEIGHT);
  assert.equal(vram.pixels.length, ARCADE_WIDTH * ARCADE_HEIGHT * 4);

  // Pause guard.
  adapter.pause();
  assert.equal(adapter.runFrame().paused, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);
  adapter.resume();

  // Save snapshot before moving right into coin.
  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);

  // Move right twice to strictly overlap coin (starts at x=20 w=8 -> x=24 touches 32 -> x=28 overlaps coin at x=32).
  adapter.setInput({ buttons: ARCADE_BUTTON.RIGHT });
  assert.equal(adapter.runFrame().ok, true);
  assert.equal(adapter.runFrame().ok, true);
  assert.equal(adapter.getGameState().score >= 10, true);
  assert.equal(adapter.getAudioEvents().length >= 1, true);
  assert.equal(adapter.getAudioEvents()[0].freq, 523);

  // Restore rewinds cleanly.
  assert.equal(adapter.restore(snap.envelope).ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 1);

  // Reject mismatched envelopes without mutating state.
  assert.equal(adapter.restore({ ...snap.envelope, systemId: "zzt" }).ok, false);
  assert.equal(adapter.restore({ ...snap.envelope, profileId: "other" }).ok, false);
  assert.equal(adapter.restore({ ...snap.envelope, sha256: "a".repeat(64) }).ok, false);
  assert.equal(adapter.restore({ ...snap.envelope, stateVersion: 42 }).ok, false);
  assert.equal(adapter.getDiagnostics().frameCount, 1);

  // resetSameRom reloads cleanly.
  assert.equal(adapter.resetSameRom().ok, true);
  assert.equal(adapter.getDiagnostics().frameCount, 0);
});

test("Arcade adapter halts cleanly on infinite while(true) loop (oracle: fuel_exhausted guard)", () => {
  const adapter = makeAdapter();
  assert.equal(adapter.load(infLoop, { cartId: "makecode-arcade/infinite-loop" }).ok, true);
  const res = adapter.runFrame();
  assert.equal(res.ok, false);
  assert.equal(res.code, "fuel_exhausted");
  assert.equal(adapter.getDiagnostics().halted, true);
});

test("Arcade fixtures manifest matches schema and on-disk SHA-256 digests (oracle: cartridge-manifest.schema.json)", () => {
  const map = {
    "makecode-arcade/sprite-dash": spriteDash,
    "makecode-arcade/proto-pollution": protoPollution,
    "makecode-arcade/network-url": networkUrl,
    "makecode-arcade/deep-nested": deepNested,
    "makecode-arcade/huge-sprite": hugeSprite,
    "makecode-arcade/infinite-loop": infLoop,
    "makecode-arcade/bad-schema": badSchema,
  };
  assert.equal(manifest.length, 7);
  for (const entry of manifest) {
    const res = validateCartridgeManifest(entry);
    assert.equal(res.ok, true, res.ok ? "" : res.errors.join("; "));
    const bytes = map[entry.cartridgeId];
    assert.equal(entry.sizeBytes, bytes.length);
    assert.equal(entry.sha256, sha256Hex(bytes));
  }
});

const encJson = (obj) => new TextEncoder().encode(JSON.stringify(obj));

test("Arcade clips huge scene.drawRect without CPU freeze (oracle: viewport clipping DoS guard)", () => {
  const bundle = encJson({
    schema: "id.arcade-bundle/v1",
    title: "Big Rect",
    sprites: {},
    onStart: [{ op: "scene.drawRect", x: -100_000, y: -100_000, w: 50_000_000, h: 50_000_000, color: 2 }],
    onUpdate: [],
  });
  const adapter = makeAdapter();
  assert.equal(adapter.load(bundle).ok, true);
  const t0 = performance.now();
  const res = adapter.runFrame();
  const elapsedMs = performance.now() - t0;
  assert.equal(res.ok, true);
  assert.equal(elapsedMs < 100, true, `huge drawRect took ${elapsedMs}ms`);
});

test("Arcade rejects Unicode-escaped keys/vars, ftp/file/vbscript/blob/tab URLs, eval/function()/window./document. tokens, and non-object sprites while allowing benign prose (oracle: offline sandbox policy)", () => {
  const raw = (text) => new TextEncoder().encode(text);

  // Unicode-escaped URL & eval as object keys.
  assert.equal(parseArcadeBundle(raw('{"schema":"id.arcade-bundle/v1","title":"OK","sprites":{},"onStart":[],"onUpdate":[],"\\u0068ttps://evil.example":1}')).code, "forbidden_url");
  assert.equal(parseArcadeBundle(raw('{"schema":"id.arcade-bundle/v1","title":"OK","sprites":{},"onStart":[],"onUpdate":[],"\\u0065val":1}')).code, "forbidden_token");
  // Unicode-escaped __proto__ as variable name.
  assert.equal(parseArcadeBundle(raw('{"schema":"id.arcade-bundle/v1","title":"OK","sprites":{},"onStart":[{"op":"set","name":"\\u005f_proto__","value":1}],"onUpdate":[]}')).code, "forbidden_key");
  // Expanded URL schemes & control-char obfuscation.
  for (const url of ["ftp://evil.example", "file:///etc/passwd", "vbscript:msgbox(1)", "blob:x", "ht\ttp://evil.example"]) {
    assert.equal(parseArcadeBundle(encJson({ schema: "id.arcade-bundle/v1", title: url, sprites: {}, onStart: [], onUpdate: [] })).code, "forbidden_url", `expected reject for ${url}`);
  }
  // Dangerous code tokens & identifiers.
  for (const tok of ["eval", "function(){}", "FETCH('x')", "window.location", "document.cookie"]) {
    assert.equal(parseArcadeBundle(encJson({ schema: "id.arcade-bundle/v1", title: tok, sprites: {}, onStart: [], onUpdate: [] })).code, "forbidden_token", `expected reject for ${tok}`);
  }
  assert.equal(parseArcadeBundle(encJson({ schema: "id.arcade-bundle/v1", title: "OK", sprites: {}, onStart: [{ op: "set", name: "window", value: 1 }], onUpdate: [] })).code, "forbidden_token");
  // Benign prose containing "window" stays allowed.
  assert.equal(parseArcadeBundle(encJson({ schema: "id.arcade-bundle/v1", title: "Open the window", sprites: {}, onStart: [], onUpdate: [] })).ok, true);
  // Non-object sprites rejected when key present.
  assert.equal(parseArcadeBundle(encJson({ schema: "id.arcade-bundle/v1", title: "OK", sprites: "", onStart: [], onUpdate: [] })).code, "invalid_sprites");
  assert.equal(parseArcadeBundle(encJson({ schema: "id.arcade-bundle/v1", title: "OK", sprites: null, onStart: [], onUpdate: [] })).code, "invalid_sprites");
});

test("Arcade inc enforces ARCADE_MAX_VARS cap (oracle: variable bound guard)", () => {
  const cmds = [];
  for (let i = 0; i < 257; i++) {
    cmds.push({ op: "inc", name: `v${i}`, by: 1 });
  }
  const bundle = encJson({
    schema: "id.arcade-bundle/v1",
    title: "Many Vars",
    sprites: {},
    onStart: cmds,
    onUpdate: [],
  });
  const adapter = makeAdapter();
  assert.equal(adapter.load(bundle).ok, true);
  const res = adapter.runFrame();
  assert.equal(res.ok, false);
  assert.equal(res.code, "var_limit_exceeded");
});

test("Arcade restore validates inner varsJson/entitiesJson/fbBase64/errorCode/TOCTOU and isolates getFrame().rgba and halted/paused (oracle: security hardening)", () => {
  const adapter = makeAdapter();
  assert.equal(adapter.getDiagnostics().halted, false);
  assert.equal(adapter.load(spriteDash).ok, true);
  assert.equal(adapter.runFrame().ok, true);

  adapter.pause();
  assert.equal(adapter.getDiagnostics().paused, true);
  assert.equal(adapter.getDiagnostics().halted, false);
  adapter.resume();

  // getFrame().rgba must return an isolated copy.
  const f1 = adapter.getFrame();
  const orig = f1.rgba[0];
  f1.rgba[0] = (orig ^ 0xff) & 0xff;
  const f2 = adapter.getFrame();
  assert.notEqual(f1.rgba, f2.rgba);
  assert.equal(f2.rgba[0], orig);

  const snap = adapter.snapshot();
  assert.equal(snap.ok, true);
  const cloneEnv = (mut) => {
    const e = structuredClone(snap.envelope);
    mut(e);
    return e;
  };
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.errorCode = "x".repeat(65); })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.errorCode = 99; })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.varsJson = '[["__proto__",1]]'; })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => {
    e.payload.varsJson = JSON.stringify(Array.from({ length: 257 }, (_, i) => [`k${i}`, i]));
  })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => {
    e.payload.entitiesJson = JSON.stringify(Array.from({ length: 65 }, (_, i) => ({ id: `e${i}`, sprite: "p", x: 0, y: 0, vx: 0, vy: 0, say: "" })));
  })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => {
    e.payload.entitiesJson = JSON.stringify([{ id: "e0", sprite: "p", x: null, y: 0, vx: 0, vy: 0, say: "" }]);
  })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => {
    e.payload.entitiesJson = JSON.stringify([{ id: "e0", sprite: "p", x: 0, y: 0, vx: 0, vy: 0, say: "a".repeat(25) }]);
  })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => { e.payload.fbBase64 = "A".repeat(30_000); })).ok, false);

  // TOCTOU getter on envelope.payload is read strictly once (single-read snapshot)
  // so post-read mutations are never observed and cannot poison restored state.
  let reads = 0;
  const toctouEnv = {
    ...snap.envelope,
    get payload() {
      reads += 1;
      if (reads > 1) return { ...snap.envelope.payload, errorCode: "x".repeat(99) };
      return snap.envelope.payload;
    },
  };
  assert.equal(adapter.restore(toctouEnv).ok, true);
  assert.equal(reads, 1, "envelope.payload getter must be read exactly once");
  assert.equal(adapter.getDiagnostics().lastErrorCode, snap.envelope.payload.errorCode ?? null);

  // Oversized sprite / kind and non-string kind rejected in restore().
  assert.equal(adapter.restore(cloneEnv((e) => {
    e.payload.entitiesJson = JSON.stringify([{ id: "e0", sprite: "s".repeat(65), x: 0, y: 0, vx: 0, vy: 0, say: "" }]);
  })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => {
    e.payload.entitiesJson = JSON.stringify([{ id: "e0", sprite: "p", kind: "k".repeat(65), x: 0, y: 0, vx: 0, vy: 0, say: "" }]);
  })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => {
    e.payload.entitiesJson = JSON.stringify([{ id: "e0", sprite: "p", kind: 42, x: 0, y: 0, vx: 0, vy: 0, say: "" }]);
  })).ok, false);
  // Oversized entity id, var key, and string var value rejected in restore().
  assert.equal(adapter.restore(cloneEnv((e) => {
    e.payload.entitiesJson = JSON.stringify([{ id: "i".repeat(65), sprite: "p", x: 0, y: 0, vx: 0, vy: 0, say: "" }]);
  })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => {
    e.payload.varsJson = JSON.stringify([["k".repeat(65), 1]]);
  })).ok, false);
  assert.equal(adapter.restore(cloneEnv((e) => {
    e.payload.varsJson = JSON.stringify([["k", "v".repeat(257)]]);
  })).ok, false);
});

test("Arcade scene.text spam halts on fuel bound (<250ms), drawLine/bg charge proportional fuel, and sprite_dash stays under budget (oracle: proportional GPU fuel)", () => {
  // Loop 1000 times drawing 32-char text inside a single frame (cost = 80 per call -> halts at ~588 calls, well before 1000).
  const textDos = encJson({
    schema: "id.arcade-bundle/v1",
    title: "Text DoS",
    sprites: {},
    onStart: [],
    onUpdate: [
      {
        op: "repeat",
        count: 1000,
        body: [{ op: "scene.text", text: "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW", x: 0, y: 0, color: 1 }],
      },
    ],
  });
  const aText = makeAdapter();
  assert.equal(aText.load(textDos).ok, true);
  const t0 = performance.now();
  const rText = aText.runFrame();
  const elapsedMs = performance.now() - t0;
  assert.equal(rText.ok, false);
  assert.equal(rText.code, "fuel_exhausted");
  assert.equal(rText.fuelUsed <= ARCADE_DEFAULT_FUEL_PER_FRAME, true, `expected fuelUsed <= ${ARCADE_DEFAULT_FUEL_PER_FRAME}, got ${rText.fuelUsed}`);
  assert.equal(aText.getDiagnostics().cycles, 0);
  assert.equal(elapsedMs < 250, true, `scene.text DoS took ${elapsedMs.toFixed(2)}ms (expected <250ms)`);

  // scene.drawLine and scene.bg charge proportional fuel.
  const drawBundle = encJson({
    schema: "id.arcade-bundle/v1",
    title: "Draw Fuel",
    sprites: {},
    onStart: [],
    onUpdate: [
      { op: "scene.bg", color: 1 },
      { op: "scene.drawLine", x0: 0, y0: 0, x1: 159, y1: 119, color: 2 },
    ],
  });
  const aDraw = makeAdapter();
  assert.equal(aDraw.load(drawBundle).ok, true);
  const rDraw = aDraw.runFrame();
  assert.equal(rDraw.ok, true);
  // bg = 160*120/16 = 1200, line = ceil(160/4) = 40, plus op/expr fuel > 1240.
  assert.equal(rDraw.fuelUsed >= 1240, true, `expected >=1240 fuel, got ${rDraw.fuelUsed}`);

  // sprite_dash.mkcd stays comfortably under fuel budget.
  const aDash = makeAdapter();
  assert.equal(aDash.load(spriteDash).ok, true);
  const rDash = aDash.runFrame();
  assert.equal(rDash.ok, true);
  assert.equal(rDash.fuelUsed < 50_000, true, `sprite_dash used ${rDash.fuelUsed} fuel`);
});

test("Arcade offline filter rejects zero-width URLs, protocol-relative URLs, comment-bypass calls, and bracket member access (oracle: offline security)", () => {
  const urlCases = [
    "ht\u200btps://evil.example/x.js",
    "\ufeffhttps://evil.example/x.js",
    "ht\u00adtps://evil.example/x.js",
    "//evil.example/x.js",
    "src='//evil.example/x.js'",
    "//\u200bevil.example/x.js",
  ];
  for (const s of urlCases) {
    assert.equal(
      parseArcadeBundle(encJson({ schema: "id.arcade-bundle/v1", title: s, sprites: {}, onStart: [], onUpdate: [] })).code,
      "forbidden_url",
      `expected forbidden_url for ${JSON.stringify(s)}`
    );
  }

  const tokCases = [
    "FETCH/*x*/('x')",
    "FUNCTION/*x*/(){}",
    "IMPORT/*x*/('fs')",
    "REQUIRE/*x*/('fs')",
    "window['location']",
    "process['env']",
    'f\u0000etch("x")',
    'e\u0000val("x")',
    'ev\u0080al("x")',
    'window\u0000["location"]',
  ];
  for (const s of tokCases) {
    assert.equal(
      parseArcadeBundle(encJson({ schema: "id.arcade-bundle/v1", title: s, sprites: {}, onStart: [], onUpdate: [] })).code,
      "forbidden_token",
      `expected forbidden_token for ${JSON.stringify(s)}`
    );
  }

  // Benign titles stay allowed.
  for (const s of ["hello world", "a / b", "Open the window"]) {
    assert.equal(
      parseArcadeBundle(encJson({ schema: "id.arcade-bundle/v1", title: s, sprites: {}, onStart: [], onUpdate: [] })).ok,
      true,
      `expected ok for benign title ${JSON.stringify(s)}`
    );
  }
});

test("Arcade rand over full i32 range [-2147483648, 2147483647] and near-i32::MAX scene.text x never trap (oracle: u64 span arithmetic)", () => {
  const bundle = encJson({
    schema: "id.arcade-bundle/v1",
    title: "rand-full-i32",
    sprites: {},
    onStart: [
      { op: "set", name: "x", value: { rand: [-2147483648, 2147483647] } },
      { op: "scene.text", text: "HI", x: 2147483647, y: 0, color: 1 },
    ],
    onUpdate: [
      { op: "set", name: "y", value: { rand: [-2147483648, 2147483647] } },
    ],
  });
  const adapter = makeAdapter();
  assert.equal(adapter.load(bundle).ok, true);
  const res = adapter.runFrame();
  assert.equal(res.ok, true, `expected ok without wasm_trap, got ${JSON.stringify(res)}`);
  const gs = adapter.getGameState();
  assert.equal(Number.isInteger(gs.vars.x), true);
  assert.equal(gs.vars.x >= -2147483648 && gs.vars.x <= 2147483647, true);
  assert.equal(Number.isInteger(gs.vars.y), true);
  assert.equal(gs.vars.y >= -2147483648 && gs.vars.y <= 2147483647, true);
});

