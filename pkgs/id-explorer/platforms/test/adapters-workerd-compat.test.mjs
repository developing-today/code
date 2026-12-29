import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { build } from "esbuild";

import { sha256Hex } from "../sha256.mjs";
import { createRecordedAdapter, encodeVmReplayToRunFrames } from "../vm-replay.mjs";
import { VM_CORE_SYSTEM_MAP } from "../../src/vm-score-verifier.mjs";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const PLATFORMS_DIR = path.resolve(__dirname, "..");
const ADAPTERS_DIR = path.join(PLATFORMS_DIR, "adapters");
const FIXTURES_DIR = path.join(PLATFORMS_DIR, "fixtures");
const EXPLORER_DIR = path.resolve(PLATFORMS_DIR, "..");
const SRC_DIR = path.join(EXPLORER_DIR, "src");

const GUARDED_URL_ADAPTERS = Object.freeze([
  ["chip8.mjs", "CHIP8_CORE_WASM_URL"],
  ["dos.mjs", "DOS_CORE_WASM_URL"],
  ["gba.mjs", "GBA_CORE_WASM_URL"],
  ["genesis.mjs", "GENESIS_CORE_WASM_URL"],
  ["glulx.mjs", "GLULX_CORE_WASM_URL"],
  ["lowres-nx.mjs", "LOWRES_NX_CORE_WASM_URL"],
  ["makecode-arcade.mjs", "ARCADE_CORE_WASM_URL"],
  ["n64.mjs", "N64_CORE_WASM_URL"],
  ["psx.mjs", "PSX_CORE_WASM_URL"],
  ["snes.mjs", "SNES_CORE_WASM_URL"],
  ["uxn.mjs", "UXN_CORE_WASM_URL"],
  ["vircon32.mjs", "V32_CORE_WASM_URL"],
  ["zmachine.mjs", "ZM_CORE_WASM_URL"],
  ["zzt.mjs", "ZZT_CORE_WASM_URL"],
]);

const ZIG_VM_SPECS = Object.freeze([
  { systemId: "chip8", file: "chip8.mjs", fixture: "chip8/base_smoke.ch8", opts: { profileId: "chip8" }, missingCode: "missing_vm_host" },
  { systemId: "superchip", file: "chip8.mjs", fixture: "chip8/base_smoke.ch8", opts: { profileId: "superchip" }, missingCode: "missing_vm_host" },
  { systemId: "xochip", file: "chip8.mjs", fixture: "chip8/base_smoke.ch8", opts: { profileId: "xochip" }, missingCode: "missing_vm_host" },
  { systemId: "dos", file: "dos.mjs", fixture: "dos/homebrew.com", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "gb", file: "gb.mjs", fixture: "gb/homebrew.gb", opts: { systemId: "gb" }, missingCode: "missing_core_wasm" },
  { systemId: "gbc", file: "gb.mjs", fixture: "gb/homebrew.gb", opts: { systemId: "gbc" }, missingCode: "missing_core_wasm" },
  { systemId: "gba", file: "gba.mjs", fixture: "gba/homebrew.gba", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "genesis", file: "genesis.mjs", fixture: "genesis/homebrew.md", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "glulx", file: "glulx.mjs", fixture: "glulx/beacon.gblorb", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "liko12", file: "liko12.mjs", fixture: "liko12/scout.lk12", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "lowres-nx", file: "lowres-nx.mjs", fixture: "lowres-nx/starbox.nx", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "makecode-arcade", file: "makecode-arcade.mjs", fixture: "makecode-arcade/sprite_dash.mkcd", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "n64", file: "n64.mjs", fixture: "n64/homebrew.z64", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "nes", file: "nes.mjs", fixture: "nes/homebrew.nes", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "pico8", file: "pico8.mjs", fixture: "pico8/beacon.p8", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "psx", file: "psx.mjs", fixture: "psx/homebrew.exe", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "pyxel", file: "pyxel.mjs", fixture: "pyxel/beacon.pyxapp", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "snes", file: "snes.mjs", fixture: "snes/homebrew.sfc", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "tic80", file: "tic80.mjs", fixture: "tic80/beacon.tic", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "uxn", file: "uxn.mjs", fixture: "uxn/beacon.rom", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "vircon32", file: "vircon32.mjs", fixture: "vircon32/beacon.v32", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "zmachine", file: "zmachine.mjs", fixture: "zmachine/beacon.z3", opts: {}, missingCode: "missing_core_wasm" },
  { systemId: "zzt", file: "zzt.mjs", fixture: "zzt/beacon_hall.zzt", opts: {}, missingCode: "missing_core_wasm" },
]);

async function bundleAndImport(entryPoint, { define, external = [] }) {
  const res = await build({
    entryPoints: [entryPoint],
    bundle: true,
    format: "esm",
    platform: "neutral",
    mainFields: ["module", "main"],
    define,
    external,
    write: false,
  });
  assert.equal(res.errors.length, 0, `esbuild errors for ${entryPoint}: ${JSON.stringify(res.errors)}`);
  const code = res.outputFiles[0].text;
  const dataUrl = `data:text/javascript;base64,${Buffer.from(code, "utf8").toString("base64")}`;
  return import(dataUrl);
}

const bundledUndefinedCache = new Map();
async function getUndefinedBundledAdapter(file) {
  if (!bundledUndefinedCache.has(file)) {
    const mod = await bundleAndImport(path.join(ADAPTERS_DIR, file), {
      define: { "import.meta.url": "undefined" },
    });
    bundledUndefinedCache.set(file, mod);
  }
  return bundledUndefinedCache.get(file);
}

async function createEd25519Signer(issuer = "https://id.test") {
  const keyPair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const pubRaw = new Uint8Array(await crypto.subtle.exportKey("raw", keyPair.publicKey));
  const publicKey = Array.from(pubRaw, (b) => b.toString(16).padStart(2, "0")).join("");
  const keyId = sha256Hex(pubRaw);
  const utf8 = new TextEncoder();
  const prefix = (text) => utf8.encode("id.run.receipt/v1\n" + text);
  return {
    RUN_ISSUER: issuer,
    async runKey() {
      return { algorithm: "Ed25519", keyId, publicKey };
    },
    async signRunReceipt(canonicalText) {
      const sigBuf = await crypto.subtle.sign("Ed25519", keyPair.privateKey, prefix(canonicalText));
      const signature = Array.from(new Uint8Array(sigBuf), (b) => b.toString(16).padStart(2, "0")).join("");
      return { algorithm: "Ed25519", keyId, signature };
    },
    async verifyRunReceipt(canonicalText, proof) {
      if (proof?.algorithm !== "Ed25519" || proof.keyId !== keyId || !/^[a-f0-9]{128}$/.test(proof.signature ?? "")) {
        return false;
      }
      const sigBytes = Uint8Array.from(proof.signature.match(/../g) ?? [], (h) => parseInt(h, 16));
      return crypto.subtle.verify("Ed25519", keyPair.publicKey, sigBytes, prefix(canonicalText));
    },
  };
}

test("1. Static & Node-ESM invariant across all 22 adapter files (oracle: zero unguarded import.meta.url, zero static node:* imports, Node URL preserved)", async () => {
  const files = fs
    .readdirSync(ADAPTERS_DIR)
    .filter((f) => f.endsWith(".mjs"))
    .sort();
  assert.equal(files.length, 22, `Expected exactly 22 adapter files, got ${files.length}: ${files.join(", ")}`);

  const staticNodeImportRe = /^\s*import\b[^;]*["']node:[^"']+["']/m;
  const urlWithImportMetaRe = /new\s+URL\s*\([^;]*?import\.meta\.url/gs;
  const guardRe = /typeof\s+import\.meta(?:\?\.|\.)url\s*===\s*["']string["']/;

  for (const file of files) {
    const src = fs.readFileSync(path.join(ADAPTERS_DIR, file), "utf8");
    assert.equal(staticNodeImportRe.test(src), false, `${file} must not contain static node:* imports`);

    for (const m of src.matchAll(urlWithImportMetaRe)) {
      const lookbehind = src.slice(Math.max(0, m.index - 160), m.index);
      assert.ok(
        guardRe.test(lookbehind),
        `${file} has unguarded new URL(..., import.meta.url) near offset ${m.index}`,
      );
    }
  }

  for (const [file, exportName] of GUARDED_URL_ADAPTERS) {
    const mod = await import(pathToFileURL(path.join(ADAPTERS_DIR, file)).href);
    assert.ok(
      mod[exportName] instanceof URL,
      `Node ESM import of ${file} must keep ${exportName} as a URL instance`,
    );
  }
});

test("2. workerd-mode esbuild bundle & eval under import.meta.url=undefined and import.meta={} across all 22 adapters (oracle: zero throw, *_CORE_WASM_URL === null, createAdapter exported)", async () => {
  const files = fs
    .readdirSync(ADAPTERS_DIR)
    .filter((f) => f.endsWith(".mjs"))
    .sort();
  assert.equal(files.length, 22);

  for (const file of files) {
    const mod = await getUndefinedBundledAdapter(file);
    assert.equal(typeof mod.createAdapter, "function", `${file} bundled module must export createAdapter`);
    for (const [k, v] of Object.entries(mod)) {
      if (k.endsWith("_CORE_WASM_URL")) {
        assert.equal(v, null, `${file} ${k} must evaluate strictly to null when import.meta.url is undefined`);
      }
    }
  }

  // Second pass matching workerd's runtime `import.meta = {}` object shape across all 14 guarded adapters
  for (const [file, exportName] of GUARDED_URL_ADAPTERS) {
    const mod = await bundleAndImport(path.join(ADAPTERS_DIR, file), {
      define: { "import.meta": "{}" },
    });
    assert.equal(typeof mod.createAdapter, "function", `${file} (import.meta={}) must export createAdapter`);
    assert.equal(mod[exportName], null, `${file} ${exportName} must be null when import.meta is {}`);
  }
});

test("3. All 23 Zig-backed VMs instantiate, load valid fixture ROM, step, and fail-closed without core from workerd-simulated bundles (oracle: Contract #3 & fail-closed load)", async () => {
  assert.equal(ZIG_VM_SPECS.length, 23);

  const coreModCache = new Map();
  const loadCore = (systemId) => {
    const rel = VM_CORE_SYSTEM_MAP[systemId];
    assert.ok(rel, `Missing VM_CORE_SYSTEM_MAP entry for ${systemId}`);
    if (!coreModCache.has(rel)) {
      const bytes = fs.readFileSync(path.resolve(SRC_DIR, rel));
      coreModCache.set(rel, new WebAssembly.Module(bytes));
    }
    return coreModCache.get(rel);
  };

  for (const spec of ZIG_VM_SPECS) {
    const mod = await getUndefinedBundledAdapter(spec.file);
    const coreWasmModule = loadCore(spec.systemId);
    const romBytes = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, spec.fixture)));

    // Positive path: precompiled coreWasmModule loads & steps cleanly with import.meta.url=undefined
    const adapter = mod.createAdapter({ ...spec.opts, coreWasmModule });
    try {
      const lr = adapter.load(romBytes);
      assert.equal(lr?.ok, true, `${spec.systemId} load failed: ${JSON.stringify(lr)}`);
      const sr = typeof adapter.step === "function" ? adapter.step(1) : adapter.runFrame();
      assert.notEqual(sr?.ok, false, `${spec.systemId} step/runFrame failed: ${JSON.stringify(sr)}`);
    } finally {
      adapter.dispose?.();
    }

    // Negative fail-closed path: omitting coreWasmModule & coreWasmBytes returns structured error, never throws
    const noCore = mod.createAdapter({ ...spec.opts });
    try {
      const failRes = noCore.load(romBytes);
      assert.equal(failRes?.ok, false, `${spec.systemId} without core must fail closed`);
      assert.equal(
        failRes?.code,
        spec.missingCode,
        `${spec.systemId} without core expected code '${spec.missingCode}', got '${failRes?.code}'`,
      );
    } finally {
      noCore.dispose?.();
    }
  }
});

test("4. Bundled src/vm-score-verifier.mjs under import.meta.url=undefined loads guarded adapters and mints verified Ed25519 receipts end-to-end (oracle: workerd server-side verifier)", async () => {
  const verifierMod = await bundleAndImport(path.join(SRC_DIR, "vm-score-verifier.mjs"), {
    define: { "import.meta.url": "undefined" },
    external: ["node:*"],
  });
  assert.equal(typeof verifierMod.verifyVmRun, "function");

  const signer = await createEd25519Signer("https://id.test");

  // Exercise two previously-broken guarded adapters: zzt (Option 1 RAM watch score) and dos (verified_replay)
  const zztCore = new WebAssembly.Module(fs.readFileSync(path.resolve(SRC_DIR, VM_CORE_SYSTEM_MAP.zzt)));
  const dosCore = new WebAssembly.Module(fs.readFileSync(path.resolve(SRC_DIR, VM_CORE_SYSTEM_MAP.dos)));
  const vmCoreModules = { zzt: zztCore, dos: dosCore };
  const env = { ...signer, VM_CORE_MODULES: vmCoreModules };

  // 4A. ZZT run recorded via bundled zzt adapter -> verified by bundled vm-score-verifier.mjs
  {
    const zztMod = await getUndefinedBundledAdapter("zzt.mjs");
    const zztRom = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "zzt/beacon_hall.zzt")));
    const raw = zztMod.createAdapter({ coreWasmModule: zztCore });
    const wrapped = createRecordedAdapter(raw, {
      systemId: "zzt",
      profileId: raw.describe().profileId,
      cartridgeSha256: sha256Hex(zztRom),
      keyframeInterval: 1,
    });
    let encoded;
    try {
      assert.equal(wrapped.load(zztRom).ok, true);
      wrapped.runFrame();
      wrapped.setInput({ dir: "right" });
      wrapped.runFrame();
      encoded = encodeVmReplayToRunFrames(wrapped.getReplayRecording(), {
        appId: "zzt/beacon-hall",
        modeRoot: "system",
      });
    } finally {
      wrapped.dispose?.();
    }
    const verRes = await verifierMod.verifyVmRun({
      env,
      header: encoded.header,
      frames: encoded.frames,
      romBytes: zztRom,
    });
    assert.equal(verRes.ok, true, `Bundled verifier failed on zzt: ${JSON.stringify(verRes)}`);
    assert.equal(verRes.verificationTier, "verified_replay");
    assert.equal(verRes.score, 10);
    assert.ok(verRes.receipt?.ramWatchId, "Expected ramWatchId on verified ZZT receipt");
    assert.ok(verRes.receipt?.signature || verRes.receipt?.proof?.signature, "Expected signed Ed25519 receipt for zzt");
  }

  // 4B. DOS run recorded via bundled dos adapter -> verified by bundled vm-score-verifier.mjs
  {
    const dosMod = await getUndefinedBundledAdapter("dos.mjs");
    const dosRom = new Uint8Array(fs.readFileSync(path.join(FIXTURES_DIR, "dos/homebrew.com")));
    const raw = dosMod.createAdapter({ coreWasmModule: dosCore });
    const wrapped = createRecordedAdapter(raw, {
      systemId: "dos",
      profileId: raw.describe().profileId,
      cartridgeSha256: sha256Hex(dosRom),
      keyframeInterval: 1,
    });
    let encoded;
    try {
      assert.equal(wrapped.load(dosRom).ok, true);
      wrapped.runFrame();
      wrapped.runFrame();
      encoded = encodeVmReplayToRunFrames(wrapped.getReplayRecording(), {
        appId: "dos/homebrew",
        modeRoot: "system",
      });
    } finally {
      wrapped.dispose?.();
    }
    const verRes = await verifierMod.verifyVmRun({
      env,
      header: encoded.header,
      frames: encoded.frames,
      romBytes: dosRom,
    });
    assert.equal(verRes.ok, true, `Bundled verifier failed on dos: ${JSON.stringify(verRes)}`);
    assert.equal(verRes.verificationTier, "verified_replay");
    assert.ok(verRes.receipt?.signature || verRes.receipt?.proof?.signature, "Expected signed Ed25519 receipt for dos");
  }
});
