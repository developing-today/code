import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { DatabaseSync } from "node:sqlite";
import { build } from "esbuild";

import { canonicalRunJson, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { verifyPeerReceipt } from "../player/club/score-proof.mjs";
import {
  VM_REPLAY_SCHEMA,
  computeRecordingSha256,
  createRecordedAdapter,
  encodeVmReplayToRunFrames,
} from "../platforms/vm-replay.mjs";
import {
  findWatchDescriptor,
  listWatchDescriptors,
  listWatchPatterns,
  resolveWatchDescriptor,
} from "../platforms/vm-watch.mjs";
import { createAdapter as createChip8Adapter } from "../platforms/adapters/chip8.mjs";
import { createAdapter as createMakecodeAdapter } from "../platforms/adapters/makecode-arcade.mjs";
import { createAdapter as createMicrow8Adapter } from "../platforms/adapters/microw8.mjs";
import { createAdapter as createWasm4Adapter } from "../platforms/adapters/wasm4.mjs";
import { createAdapter as createZmachineAdapter } from "../platforms/adapters/zmachine.mjs";
import { createAdapter as createZztAdapter } from "../platforms/adapters/zzt.mjs";

import {
  GUEST_WASM_SYSTEMS,
  VM_CORE_SHA256_MAP,
  VM_CORE_SYSTEM_MAP,
  VM_HISTORICAL_CORES,
  isVmRunHeader,
  resolveVmCoreModule,
  verifyVmRun,
} from "../src/vm-score-verifier.mjs";
import {
  scoreGame,
  verifyScore,
  verifyVmRun as reexportedVerifyVmRun,
  isVmRunHeader as reexportedIsVmRunHeader,
} from "../src/score-verifier.mjs";
import {
  publicReplayCounts,
  routeRuns,
  runsPublicSchemaSql,
  serveRuns,
} from "../src/runs.mjs";
import { invalidateLeagueCache, leagueResponse, mergeShardStandings } from "../src/league.mjs";
import { catalogDb } from "./catalog-db.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const explorerRoot = resolve(here, "..");
const origin = "https://id.test";

const utf8 = new TextEncoder();
const hex = (bytes) => Array.from(new Uint8Array(bytes), (b) => b.toString(16).padStart(2, "0")).join("");
const unhex = (str) => Uint8Array.from(str.match(/../g), (p) => parseInt(p, 16));

function loadFixture(relPath) {
  return new Uint8Array(readFileSync(resolve(explorerRoot, "platforms/fixtures", relPath)));
}

function loadCoreModule(systemId) {
  const rel = VM_CORE_SYSTEM_MAP[systemId];
  return new WebAssembly.Module(readFileSync(resolve(explorerRoot, "src", rel)));
}

function makeActor(n = 1) {
  return { id: "u-" + n.toString(16).padStart(64, "0"), guest: false };
}

function makeR2Bucket() {
  const map = new Map();
  return {
    async put(key, val) {
      const bytes =
        val instanceof Uint8Array
          ? val.slice()
          : typeof val === "string"
            ? utf8.encode(val)
            : new Uint8Array(val);
      map.set(key, bytes);
    },
    async get(key) {
      const bytes = map.get(key);
      if (!bytes) return null;
      return {
        key,
        size: bytes.byteLength,
        async arrayBuffer() {
          return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength);
        },
        async text() {
          return new TextDecoder().decode(bytes);
        },
      };
    },
    async delete(key) {
      map.delete(key);
    },
  };
}

function makeD1(t) {
  const db = new DatabaseSync(":memory:");
  t.after(() => db.close());
  for (const stmt of runsPublicSchemaSql) db.exec(stmt);
  const prepare = (sql) => {
    const withArgs = (args) => ({
      async all() {
        const stmt = db.prepare(sql);
        if (/^\s*(SELECT|PRAGMA)/i.test(sql)) return { results: stmt.all(...args) };
        stmt.run(...args);
        return { results: [] };
      },
      async first() {
        return db.prepare(sql).get(...args) ?? null;
      },
      async run() {
        const res = db.prepare(sql).run(...args);
        return { success: true, meta: { changes: Number(res.changes ?? 0) } };
      },
    });
    return { ...withArgs([]), bind: (...args) => withArgs(args) };
  };
  return {
    db,
    prepare,
    async batch(stmts) {
      const out = [];
      for (const s of stmts) out.push(await s.run());
      return out;
    },
  };
}

async function createEd25519RunServices(issuer = origin) {
  const pair = await crypto.subtle.generateKey("Ed25519", true, ["sign", "verify"]);
  const publicKey = hex(await crypto.subtle.exportKey("raw", pair.publicKey));
  const keyId = sha256HexSync(unhex(publicKey));
  const prefix = (text) => utf8.encode("id.run.receipt/v1\n" + text);
  return {
    RUN_ISSUER: issuer,
    async runKey() {
      return { algorithm: "Ed25519", keyId, publicKey };
    },
    async signRunReceipt(text) {
      const sig = hex(await crypto.subtle.sign("Ed25519", pair.privateKey, prefix(text)));
      return { algorithm: "Ed25519", keyId, signature: sig };
    },
    async verifyRunReceipt(text, proof) {
      if (proof?.algorithm !== "Ed25519" || proof.keyId !== keyId || !/^[a-f0-9]{128}$/.test(proof.signature ?? "")) {
        return false;
      }
      return crypto.subtle.verify("Ed25519", pair.publicKey, unhex(proof.signature), prefix(text));
    },
  };
}

async function createTestHarness(t) {
  const runStorage = catalogDb();
  const leagueStorage = catalogDb();
  t.after(() => {
    runStorage.close();
    leagueStorage.close();
  });
  const d1 = makeD1(t);
  const packages = makeR2Bucket();
  const blobs = makeR2Bucket();
  const runServices = await createEd25519RunServices(origin);
  const tenantStates = new Map();

  const env = {
    ...runServices,
    RUN_SERVICES: runServices,
    GRAPH: d1,
    PACKAGES: packages,
    GRAPH_BLOBS: blobs,
    STORE: {
      idFromName(name) {
        return { toString: () => name };
      },
      get(id) {
        const key = id.toString();
        if (!tenantStates.has(key)) {
          const st = catalogDb();
          t.after(() => st.close());
          tenantStates.set(key, { id, storage: st });
        }
        const state = tenantStates.get(key);
        return {
          fetch: (url, init) => serveRuns(state, env, new Request(url, init)),
        };
      },
    },
  };

  async function runsPost(subpath, body, { viewer, verifyContext = {}, rawBody = undefined } = {}) {
    const req = new Request(`${origin}/try/runs/${subpath}`, {
      method: "POST",
      headers: { origin, "content-type": "application/json" },
      body: rawBody !== undefined ? rawBody : JSON.stringify(body),
    });
    const res = await routeRuns(req, env, viewer, null, verifyContext);
    return { status: res.status, body: await res.json() };
  }

  async function leagueGet(params = {}) {
    const qs = new URLSearchParams(params).toString();
    const res = await leagueResponse(new Request(`${origin}/try/league/api?${qs}`), leagueStorage, null, () => true, env);
    return { status: res.status, body: await res.json() };
  }

  async function leaguePost(params, body, viewer) {
    const qs = new URLSearchParams(params).toString();
    const payload = JSON.stringify(body);
    const res = await leagueResponse(
      new Request(`${origin}/try/league/api?${qs}`, {
        method: "POST",
        headers: {
          origin,
          "content-type": "application/json",
          "content-length": String(Buffer.byteLength(payload)),
        },
        body: payload,
      }),
      leagueStorage,
      viewer,
      () => true,
      env,
    );
    return { status: res.status, body: await res.json() };
  }

  return { env, d1, packages, blobs, leagueStorage, runStorage, runsPost, leagueGet, leaguePost };
}

// Build a minimal valid WASM-4 guest cartridge that calls optional env.id_telemetry_v1(kind, boardId, valueLo, valueHi, aux1, aux2, flags).
function buildWasm4TelemetryGuest({ kind = 0, boardId = 0, value = 500, aux1 = 0, aux2 = 0, flags = 0 } = {}) {
  const leb = (n) => {
    const out = [];
    let v = n >>> 0;
    do {
      let b = v & 0x7f;
      v >>>= 7;
      if (v !== 0) b |= 0x80;
      out.push(b);
    } while (v !== 0);
    return out;
  };
  const sleb = (n) => {
    const out = [];
    let v = n | 0;
    let more = true;
    while (more) {
      let b = v & 0x7f;
      v >>= 7;
      if ((v === 0 && (b & 0x40) === 0) || (v === -1 && (b & 0x40) !== 0)) {
        more = false;
      } else {
        b |= 0x80;
      }
      out.push(b);
    }
    return out;
  };
  const str = (s) => {
    const b = [...utf8.encode(s)];
    return [...leb(b.length), ...b];
  };
  const sec = (id, payload) => [id, ...leb(payload.length), ...payload];

  // Type 0: (i32 x 7) -> () ; Type 1: () -> ()
  const typeSec = sec(1, [2, 0x60, 7, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0, 0x60, 0, 0]);
  // Imports: env.memory (min 1 page) + env.id_telemetry_v1 (type 0)
  const importSec = sec(2, [
    2,
    ...str("env"),
    ...str("memory"),
    0x02,
    0x00,
    1,
    ...str("env"),
    ...str("id_telemetry_v1"),
    0x00,
    0,
  ]);
  // Function 1 (index 1 after import 0): type 1 (update)
  const funcSec = sec(3, [1, 1]);
  // Export "update" -> func 1
  const exportSec = sec(7, [1, ...str("update"), 0x00, 1]);
  // Body: call id_telemetry_v1(kind, boardId, valueLo, valueHi, aux1, aux2, flags)
  const valueLo = value | 0;
  const valueHi = Math.floor(value / 0x100000000) | 0;
  const body = [
    0, // 0 locals
    0x41,
    ...sleb(kind),
    0x41,
    ...sleb(boardId),
    0x41,
    ...sleb(valueLo),
    0x41,
    ...sleb(valueHi),
    0x41,
    ...sleb(aux1),
    0x41,
    ...sleb(aux2),
    0x41,
    ...sleb(flags),
    0x10,
    0, // call func 0 (id_telemetry_v1)
    0x0b,
  ];
  const codeSec = sec(10, [1, ...leb(body.length), ...body]);
  return new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, ...typeSec, ...importSec, ...funcSec, ...exportSec, ...codeSec]);
}

function recordZztRun({
  frames = 2,
  moveRight = true,
  appId = "zzt-beacon-hall",
  cartridgeId = "zzt/beacon-hall",
  coreWasmSha256 = undefined,
  coreWasmModule = loadCoreModule("zzt"),
} = {}) {
  const rom = loadFixture("zzt/beacon_hall.zzt");
  const romSha = sha256HexSync(rom);
  const watchDesc = findWatchDescriptor({ systemId: "zzt", cartridgeSha256: romSha });
  assert.ok(watchDesc, "Expected built-in pinned watch descriptor for zzt/beacon_hall.zzt");
  const raw = createZztAdapter({ coreWasmModule });
  const wrapped = createRecordedAdapter(raw, {
    systemId: "zzt",
    profileId: raw.describe().profileId,
    cartridgeId,
    cartridgeSha256: romSha,
    ...(coreWasmSha256 ? { coreWasmSha256 } : {}),
    watchDescriptor: watchDesc,
    keyframeInterval: 1,
  });
  try {
    assert.equal(wrapped.load(rom).ok, true);
    wrapped.runFrame();
    if (moveRight) wrapped.setInput({ dir: "right" });
    for (let i = 1; i < frames; i++) wrapped.runFrame();
    const recording = wrapped.getReplayRecording();
    const encoded = encodeVmReplayToRunFrames(recording, { appId, modeRoot: "system", boardId: "main" });
    return { rom, romSha, watchDesc, recording, encoded };
  } finally {
    wrapped.dispose?.();
  }
}

// ===========================================================================
// 1. Static Zig WASM Core Coverage & 0-Import Verification (realms-release.ts)
// ===========================================================================

test("1.1 — realms-release.ts statically imports all 20 zero-import Zig WASM cores covering 23 VMs (<= 2 MiB)", async () => {
  const src = readFileSync(resolve(explorerRoot, "src/realms-release.ts"), "utf8");
  const stripped = src.replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|[^:])\/\/.*$/gm, "$1");

  const systemIds = Object.keys(VM_CORE_SYSTEM_MAP);
  assert.equal(systemIds.length, 23, "VM_CORE_SYSTEM_MAP must cover all 23 Zig-backed VM profiles");
  assert.deepEqual([...GUEST_WASM_SYSTEMS].sort(), ["microw8", "wasm4"]);

  const uniquePaths = [...new Set(Object.values(VM_CORE_SYSTEM_MAP))];
  assert.equal(uniquePaths.length, 20, "Expected 20 unique Zig WASM core binaries");

  let totalBytes = 0;
  for (const relPath of uniquePaths) {
    const filename = relPath.split("/").at(-1);
    const re = new RegExp(`(?:^|\\n)\\s*import\\b[^;\\n]*['"][^'"\\n]*${filename.replace(/\./g, "\\.")}['"]`);
    assert.match(stripped, re, `realms-release.ts missing active static import for ${filename}`);
    const fullPath = resolve(explorerRoot, "src", relPath);
    const bytes = readFileSync(fullPath);
    totalBytes += bytes.byteLength;
    const mod = new WebAssembly.Module(bytes);
    assert.equal(WebAssembly.Module.imports(mod).length, 0, `${filename} must declare 0 WASM imports`);
  }
  const retained = [
    ["zzt", "5452a1a55271eaf77f33011dd1f78d984d73c15fb59a5a240aaa9e3c88f7120b", "previousZztCore"],
    ["liko12", "f8bf4850ffd93a6e781401384160b602d82d821e28ba30c2d738862826f34fad", "previousLiko12Core"],
    ["liko12", "330df629513f32c2967258bae44bd922a701f11b8e9b4dd8f19bd3ec6a111296", "diskOsLiko12Core"],
  ];
  assert.deepEqual(VM_HISTORICAL_CORES.map(({ systemId, sha256 }) => [systemId, sha256]),
    retained.map(([id, pin]) => [id, pin]));
  for (const [id, pin, alias] of retained) {
    const key = id + "-" + pin.slice(0, 8);
    const previous = "historical/" + key + ".wasm";
    assert.ok(stripped.includes('import ' + alias + ' from "./' + previous + '";'));
    assert.ok(stripped.includes('"' + key + '": ' + alias + ','));
    const bytes = readFileSync(resolve(explorerRoot, "src", previous));
    assert.equal(sha256HexSync(bytes), pin);
    assert.equal(WebAssembly.Module.imports(new WebAssembly.Module(bytes)).length, 0);
    totalBytes += bytes.byteLength;
  }
  assert.ok(totalBytes <= 2 * 1024 * 1024, "Current and historical Zig modules exceed 2 MiB at " + totalBytes + " B");

  // Verify resolveVmCoreModule loads every single one of the 23 Zig-backed VMs with 0 imports.
  for (const sysId of systemIds) {
    const res = await resolveVmCoreModule(sysId);
    assert.equal(res.ok, true, `resolveVmCoreModule failed for ${sysId}: ${res.reason}`);
    assert.ok(res.module instanceof WebAssembly.Module);
    assert.equal(WebAssembly.Module.imports(res.module).length, 0);
  }
});

test("ZZT replays select the exact current or historical module in Node and hosted bindings", async (t) => {
  const h = await createTestHarness(t);
  const bytes = readFileSync(resolve(explorerRoot, "src/historical/zzt-5452a1a5.wasm"));
  const oldPin = "5452a1a55271eaf77f33011dd1f78d984d73c15fb59a5a240aaa9e3c88f7120b";
  assert.equal(sha256HexSync(bytes), oldPin);
  assert.notEqual(VM_CORE_SHA256_MAP.zzt, oldPin);
  const previous = new WebAssembly.Module(bytes);
  const current = loadCoreModule("zzt");
  const VM_CORE_MODULES = { zzt: current, "zzt-5452a1a5": previous };
  for (const [coreWasmSha256, coreWasmModule] of [[oldPin, previous], [VM_CORE_SHA256_MAP.zzt, current]]) {
    const { rom, encoded } = recordZztRun({ coreWasmSha256, coreWasmModule });
    const hosted = await resolveVmCoreModule("zzt", { env: { VM_CORE_MODULES }, corePin: coreWasmSha256 });
    assert.equal(hosted.module, coreWasmModule);
    assert.equal(hosted.coreSha256, coreWasmSha256);
    for (const env of [h.env, { ...h.env, VM_CORE_MODULES }]) {
      const res = await verifyVmRun({ env, header: encoded.header, frames: encoded.frames, romBytes: rom });
      assert.equal(res.ok, true, res.reason);
      assert.equal(res.verificationTier, "verified_replay");
      assert.equal(res.receipt.coreWasmSha256, coreWasmSha256);
      assert.equal(res.score, 10);
    }
  }
  const unsupported = await resolveVmCoreModule("zzt-5452a1a5", { env: { VM_CORE_MODULES } });
  assert.equal(unsupported.status, "unsupported_system");
});

test("Lua replay verification selects the exact deployed or current module and rejects near matches", async t => {
  const h = await createTestHarness(t);
  const fixtures = { liko12: "scout.lk12", pico8: "beacon.p8", tic80: "beacon.tic" };
  for (const { systemId, sha256, path, key } of VM_HISTORICAL_CORES) {
    if (systemId === "zzt") continue;
    const { createAdapter } = await import("../platforms/adapters/" + systemId + ".mjs");
    const rom = loadFixture(systemId + "/" + fixtures[systemId]);
    const id = fixtures[systemId].split(".")[0];
    const previous = new WebAssembly.Module(readFileSync(resolve(explorerRoot, "src", path)));
    const current = loadCoreModule(systemId);
    const VM_CORE_MODULES = { [systemId]: current, [key]: previous };
    assert.notEqual(sha256, VM_CORE_SHA256_MAP[systemId]);
    assert.equal((await resolveVmCoreModule(key, { vmCoreModules: VM_CORE_MODULES })).status, "unsupported_system");

    function record(coreWasmModule, coreWasmSha256) {
      const raw = createAdapter({ coreWasmModule });
      const wrapped = createRecordedAdapter(raw, {
        systemId, profileId: raw.describe().profileId,
        cartridgeId: systemId + "/" + id, cartridgeSha256: sha256HexSync(rom), keyframeInterval: 1,
        ...(coreWasmSha256 ? { coreWasmSha256 } : {}),
      });
      try {
        assert.equal(wrapped.load(rom).ok, true);
        for (let i = 0; i < 3; i++) assert.equal(wrapped.runFrame().ok, true);
        return encodeVmReplayToRunFrames(wrapped.getReplayRecording(), { appId: systemId + "-" + id });
      } finally {
        wrapped.dispose?.();
      }
    }

    const nearMatch = sha256.slice(0, -1) + (sha256.endsWith("0") ? "1" : "0");
    const otherSystem = VM_HISTORICAL_CORES.find(entry => entry.systemId !== systemId).sha256;
    const rejectedPins = [nearMatch, otherSystem, "0".repeat(64)].map(pin => record(previous, pin));
    const actor = makeActor(31);
    for (const [index, { header, frames }] of rejectedPins.entries()) {
      const runId = "vm_archive_" + key + "_" + index;
      await h.runsPost("start", {
        header: { ...header, runId, participants: [actor.id], consent: { privateArchive: true, publicGraph: true } },
      }, { viewer: actor });
      await h.runsPost(runId + "/frames", { frames }, { viewer: actor });
      const response = await h.runsPost(runId + "/verify",
        { romBase64: Buffer.from(rom).toString("base64") }, { viewer: actor });
      assert.equal(response.status, 422);
      assert.equal(response.body.status, "core_mismatch");
      assert.equal(response.body.receipt, null);
    }
    const headerOnly = record(previous);
    for (const [pin, module] of [[sha256, previous], [VM_CORE_SHA256_MAP[systemId], current]]) {
      const encoded = record(module, pin);
      const resolved = await resolveVmCoreModule(systemId, { vmCoreModules: VM_CORE_MODULES, corePin: pin });
      assert.equal(resolved.module, module);
      assert.equal(resolved.coreSha256, pin);
      for (const env of [h.env, { ...h.env, VM_CORE_MODULES }]) {
        const verify = ({ header, frames }) => verifyVmRun({ env, header, frames, romBytes: rom });
        const outcome = await verify(encoded);
        assert.equal(outcome.ok, true, outcome.reason);
        assert.equal(outcome.receipt.coreWasmSha256, pin);
        if (pin !== sha256) continue;
        const archived = await verify({
          header: { ...headerOnly.header, buildSha256: pin }, frames: headerOnly.frames,
        });
        assert.equal(archived.ok, true, archived.reason);
        assert.equal(archived.receipt.coreWasmSha256, pin);
        for (const recording of rejectedPins) {
          const rejected = await verify(recording);
          assert.equal(rejected.status, "core_mismatch");
          assert.equal(rejected.receipt, null);
        }
        const conflicted = await verify({
          header: { ...encoded.header, buildSha256: VM_CORE_SHA256_MAP[systemId] }, frames: encoded.frames,
        });
        assert.equal(conflicted.status, "build_mismatch");
        assert.equal(conflicted.receipt, null);
      }
    }
  }
});

test("1.2 — resolveVmCoreModule fails closed on WASM module declaring imports", async () => {
  const importfulBytes = buildWasm4TelemetryGuest({ value: 1 });
  const importfulMod = new WebAssembly.Module(importfulBytes);
  assert.ok(WebAssembly.Module.imports(importfulMod).length > 0);
  const res = await resolveVmCoreModule("zzt", { vmCoreModules: { zzt: importfulMod } });
  assert.equal(res.ok, false);
  assert.equal(res.status, "unsafe_core_module");
});

// ===========================================================================
// 2. Multi-VM Deterministic Replay & Ed25519 Receipt Minting
// ===========================================================================

test("2.1 — Z-Machine (beacon.z3), ZZT (beacon_hall.zzt), MakeCode Arcade (sprite_dash.mkcd), and resumed CHIP-8 verify & mint Ed25519 receipts", async (t) => {
  const h = await createTestHarness(t);
  const keyInfo = await h.env.runKey();

  // Z-Machine (score === 0 must be preserved, never turned into null!)
  {
    const rom = loadFixture("zmachine/beacon.z3");
    const romSha = sha256HexSync(rom);
    const watchDesc = findWatchDescriptor({ systemId: "zmachine", cartridgeSha256: romSha });
    const raw = createZmachineAdapter({ coreWasmModule: loadCoreModule("zmachine") });
    const wrapped = createRecordedAdapter(raw, {
      systemId: "zmachine",
      profileId: raw.describe().profileId,
      cartridgeId: "zmachine/beacon-z3",
      cartridgeSha256: romSha,
      watchDescriptor: watchDesc,
      keyframeInterval: 1,
    });
    let encoded;
    try {
      assert.equal(wrapped.load(rom).ok, true);
      wrapped.runFrame();
      wrapped.sendText("look");
      wrapped.runFrame();
      encoded = encodeVmReplayToRunFrames(wrapped.getReplayRecording(), { appId: "zmachine-beacon", modeRoot: "system" });
    } finally {
      wrapped.dispose?.();
    }
    const res = await verifyVmRun({ env: h.env, header: encoded.header, frames: encoded.frames, romBytes: rom });
    assert.equal(res.ok, true, JSON.stringify(res));
    assert.equal(res.score, 0, "Zero score must be preserved as finite 0");
    assert.equal(res.verificationTier, "verified_replay");
    assert.equal(res.receipt.systemId, "zmachine");
    assert.ok(res.receipt.ramWatchId);
    assert.equal(await verifyPeerReceipt(res.receipt, keyInfo.publicKey, canonicalRunJson), true);
  }

  // ZZT (score === 10 + verifyCheckpoints:false -> verified_ram_watch)
  {
    const { rom, encoded } = recordZztRun();
    const res = await verifyVmRun({ env: h.env, header: encoded.header, frames: encoded.frames, romBytes: rom });
    assert.equal(res.ok, true);
    assert.equal(res.score, 10);
    assert.equal(res.verificationTier, "verified_replay");
    assert.equal(await verifyPeerReceipt(res.receipt, keyInfo.publicKey, canonicalRunJson), true);

    const watchTierRes = await verifyVmRun({
      env: h.env,
      header: encoded.header,
      frames: encoded.frames,
      romBytes: rom,
      verifyCheckpoints: false,
    });
    assert.equal(watchTierRes.ok, true);
    assert.equal(watchTierRes.verificationTier, "verified_ram_watch");
    assert.equal(watchTierRes.receipt.abi, "id.vm-watch/v1");
  }

  // MakeCode Arcade (sprite_dash.mkcd)
  {
    const rom = loadFixture("makecode-arcade/sprite_dash.mkcd");
    const romSha = sha256HexSync(rom);
    const watchDesc = findWatchDescriptor({ systemId: "makecode-arcade", cartridgeSha256: romSha });
    const raw = createMakecodeAdapter({ coreWasmModule: loadCoreModule("makecode-arcade") });
    const wrapped = createRecordedAdapter(raw, {
      systemId: "makecode-arcade",
      profileId: raw.describe().profileId,
      cartridgeId: "makecode-arcade/sprite-dash",
      cartridgeSha256: romSha,
      watchDescriptor: watchDesc,
      keyframeInterval: 1,
    });
    let encoded;
    try {
      assert.equal(wrapped.load(rom).ok, true);
      wrapped.runFrame();
      wrapped.runFrame();
      encoded = encodeVmReplayToRunFrames(wrapped.getReplayRecording(), {
        appId: "makecode-arcade/sprite-dash",
        modeRoot: "system",
      });
    } finally {
      wrapped.dispose?.();
    }
    const res = await verifyVmRun({ env: h.env, header: encoded.header, frames: encoded.frames, romBytes: rom });
    assert.equal(res.ok, true, JSON.stringify(res));
    assert.equal(res.receipt.systemId, "makecode-arcade");
    assert.ok(res.receipt.ramWatchId);
    assert.equal(await verifyPeerReceipt(res.receipt, keyInfo.publicKey, canonicalRunJson), true);
  }

  // CHIP-8 (explicitly resumed so frames actually simulate!)
  {
    const rom = loadFixture("chip8/base_smoke.ch8");
    const romSha = sha256HexSync(rom);
    const coreRes = await resolveVmCoreModule("chip8");
    assert.equal(coreRes.ok, true);
    const raw = createChip8Adapter({ profileId: "chip8", coreWasmModule: coreRes.module });
    const wrapped = createRecordedAdapter(raw, {
      systemId: "chip8",
      profileId: "chip8",
      cartridgeSha256: romSha,
      keyframeInterval: 2,
    });
    let recording;
    try {
      assert.equal(wrapped.load(rom).ok, true);
      wrapped.resume();
      for (let i = 0; i < 4; i++) wrapped.runFrame();
      recording = wrapped.getReplayRecording();
    } finally {
      wrapped.dispose?.();
    }
    assert.equal(recording.totalFrames, 4);
    // Test direct `recording` input (without header/frames)!
    const res = await verifyVmRun({
      env: h.env,
      recording,
      romBytes: rom,
      vmCoreModules: { chip8: coreRes.module },
    });
    assert.equal(res.ok, true, JSON.stringify(res));
    assert.equal(res.receipt.systemId, "chip8");
    assert.equal(await verifyPeerReceipt(res.receipt, keyInfo.publicKey, canonicalRunJson), true);
  }
});

test("2.2 — Native guest-WASM (wasm4 & microw8): Node replay, workerd wasm-interpreter bit-identical parity, Option 3 telemetry, and explicit container-only requires_container_verifier", async (t) => {
  const h = await createTestHarness(t);
  const keyInfo = await h.env.runKey();

  for (const [sysId, factory] of [
    ["wasm4", createWasm4Adapter],
    ["microw8", createMicrow8Adapter],
  ]) {
    const rom = loadFixture(`${sysId}/beacon.wasm`);
    const raw = factory();
    const wrapped = createRecordedAdapter(raw, {
      systemId: sysId,
      profileId: raw.describe().profileId,
      cartridgeSha256: sha256HexSync(rom),
      keyframeInterval: 1,
    });
    let encoded;
    try {
      assert.equal(wrapped.load(rom).ok, true);
      wrapped.runFrame();
      wrapped.runFrame();
      encoded = encodeVmReplayToRunFrames(wrapped.getReplayRecording(), { appId: `${sysId}-beacon`, modeRoot: "system" });
    } finally {
      wrapped.dispose?.();
    }

    const fixedReceivedAt = 1_735_000_000_000;

    // Node deterministic replay succeeds
    const nodeRes = await verifyVmRun({
      env: h.env,
      header: encoded.header,
      frames: encoded.frames,
      romBytes: rom,
      receivedAt: fixedReceivedAt,
    });
    assert.equal(nodeRes.ok, true, JSON.stringify(nodeRes));
    assert.equal(nodeRes.verificationTier, "verified_replay");
    assert.equal(await verifyPeerReceipt(nodeRes.receipt, keyInfo.publicKey, canonicalRunJson), true);

    // Production workerd simulation (without CONTAINER_VERIFIER) succeeds via pure-ESM wasm-interpreter
    // and produces bit-identical finalStateHash, score, and resultId to native Node WebAssembly.Instance!
    const workerdRes = await verifyVmRun({
      env: h.env,
      header: encoded.header,
      frames: encoded.frames,
      romBytes: rom,
      hostBackend: "workerd",
      receivedAt: fixedReceivedAt,
    });
    assert.equal(workerdRes.ok, true, JSON.stringify(workerdRes));
    assert.equal(workerdRes.backend, "wasm-interpreter");
    assert.equal(workerdRes.verificationTier, nodeRes.verificationTier);
    assert.equal(workerdRes.finalStateHash, nodeRes.finalStateHash);
    assert.equal(workerdRes.score, nodeRes.score);
    assert.equal(workerdRes.resultId, nodeRes.resultId);
    assert.equal(await verifyPeerReceipt(workerdRes.receipt, keyInfo.publicKey, canonicalRunJson), true);

    // allowDynamicWasm: false without CONTAINER_VERIFIER also uses wasm-interpreter with bit-identical hash/score
    const noDynRes = await verifyVmRun({
      env: h.env,
      header: encoded.header,
      frames: encoded.frames,
      romBytes: rom,
      allowDynamicWasm: false,
      receivedAt: fixedReceivedAt,
    });
    assert.equal(noDynRes.ok, true, JSON.stringify(noDynRes));
    assert.equal(noDynRes.backend, "wasm-interpreter");
    assert.equal(noDynRes.finalStateHash, nodeRes.finalStateHash);
    assert.equal(noDynRes.score, nodeRes.score);

    // Explicit opt-out (allowInterpreterFallback: false) fails closed with requires_container_verifier
    const optOutRes = await verifyVmRun({
      env: h.env,
      header: encoded.header,
      frames: encoded.frames,
      romBytes: rom,
      allowDynamicWasm: false,
      allowInterpreterFallback: false,
    });
    assert.equal(optOutRes.ok, false);
    assert.equal(optOutRes.status, "requires_container_verifier");
    assert.equal(optOutRes.receipt, null);

    // Explicit hostBackend: "workerd-container-only" fails closed with requires_container_verifier
    const containerOnlyRes = await verifyVmRun({
      env: h.env,
      header: encoded.header,
      frames: encoded.frames,
      romBytes: rom,
      hostBackend: "workerd-container-only",
    });
    assert.equal(containerOnlyRes.ok, false);
    assert.equal(containerOnlyRes.status, "requires_container_verifier");
    assert.equal(containerOnlyRes.receipt, null);

    // Container verifier hook delegation takes priority over interpreter fallback when dynamic Wasm is disallowed
    let delegatedCalled = false;
    const delegated = await verifyVmRun({
      env: h.env,
      header: encoded.header,
      frames: encoded.frames,
      romBytes: rom,
      allowDynamicWasm: false,
      hostBackend: async (args) => {
        delegatedCalled = true;
        return verifyVmRun({ ...args, allowDynamicWasm: true });
      },
    });
    assert.equal(delegatedCalled, true);
    assert.equal(delegated.ok, true);
    assert.equal(delegated.receipt.systemId, sysId);
  }

  // Option 3 Telemetry (finish time ASC -> verified_host_abi) in both native and workerd interpreter modes
  const finishRom = buildWasm4TelemetryGuest({ kind: 3, boardId: 2, value: 42150 });
  const aTel = createWasm4Adapter({ enableTelemetry: true });
  const wTel = createRecordedAdapter(aTel, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256HexSync(finishRom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let encTel;
  try {
    assert.equal(wTel.load(finishRom).ok, true);
    wTel.runFrame();
    encTel = encodeVmReplayToRunFrames(wTel.getReplayRecording(), { appId: "wasm4-race-tel", modeRoot: "system" });
  } finally {
    wTel.dispose?.();
  }
  const telRes = await verifyVmRun({ env: h.env, header: encTel.header, frames: encTel.frames, romBytes: finishRom });
  assert.equal(telRes.ok, true, JSON.stringify(telRes));
  assert.equal(telRes.verificationTier, "verified_host_abi");
  assert.equal(telRes.receipt.abi, "id.vm-telemetry/v1");
  assert.equal(telRes.score, 42150);
  assert.equal(telRes.sortDirection, "asc");
  assert.equal(telRes.boardId, "track:2");
  assert.equal(await verifyPeerReceipt(telRes.receipt, keyInfo.publicKey, canonicalRunJson), true);

  const telWorkerdRes = await verifyVmRun({
    env: h.env,
    header: encTel.header,
    frames: encTel.frames,
    romBytes: finishRom,
    hostBackend: "workerd",
  });
  assert.equal(telWorkerdRes.ok, true, JSON.stringify(telWorkerdRes));
  assert.equal(telWorkerdRes.backend, "wasm-interpreter");
  assert.equal(telWorkerdRes.verificationTier, "verified_host_abi");
  assert.equal(telWorkerdRes.score, 42150);
  assert.equal(telWorkerdRes.finalStateHash, telRes.finalStateHash);
  assert.equal(await verifyPeerReceipt(telWorkerdRes.receipt, keyInfo.publicKey, canonicalRunJson), true);
});

// ===========================================================================
// 3. Fail-Closed Security Boundaries
// ===========================================================================

test("3.1 — Fail-closed boundaries: 0-frame empty_recording, 20-frame maxFrames=5 budget_exceeded, ROM mismatch, checkpoint tamper, invariant violation, Pool, missing/broken signer, header conflict", async (t) => {
  const h = await createTestHarness(t);

  // 20 real ZZT frames rejected under maxFrames=5
  const zzt20 = recordZztRun({ frames: 20 });
  const budgetRes = await verifyVmRun({
    env: h.env,
    header: zzt20.encoded.header,
    frames: zzt20.encoded.frames,
    romBytes: zzt20.rom,
    maxFrames: 5,
  });
  assert.equal(budgetRes.ok, false);
  assert.equal(budgetRes.status, "budget_exceeded");
  assert.equal(budgetRes.receipt, null);

  // Invalid maxFrames <= 0 rejected
  const badBudget = await verifyVmRun({
    env: h.env,
    header: zzt20.encoded.header,
    frames: zzt20.encoded.frames,
    romBytes: zzt20.rom,
    maxFrames: 0,
  });
  assert.equal(badBudget.ok, false);
  assert.equal(badBudget.status, "budget_exceeded");
  assert.equal(badBudget.receipt, null);

  // 0-frame recording rejected as empty_recording
  const chip8Rom = loadFixture("chip8/base_smoke.ch8");
  const rawC8 = createChip8Adapter({ profileId: "chip8", coreWasmModule: loadCoreModule("chip8") });
  const wC8 = createRecordedAdapter(rawC8, { systemId: "chip8", profileId: "chip8", cartridgeSha256: sha256HexSync(chip8Rom) });
  let emptyEnc;
  try {
    wC8.load(chip8Rom);
    emptyEnc = encodeVmReplayToRunFrames(wC8.getReplayRecording(), { appId: "chip8-zero", modeRoot: "system" });
  } finally {
    wC8.dispose?.();
  }
  const emptyRes = await verifyVmRun({ env: h.env, header: emptyEnc.header, frames: emptyEnc.frames, romBytes: chip8Rom });
  assert.equal(emptyRes.ok, false);
  assert.equal(emptyRes.status, "empty_recording");
  assert.equal(emptyRes.receipt, null);

  // Missing ROM bytes
  const zzt2 = recordZztRun({ frames: 2 });
  const noRom = await verifyVmRun({ env: h.env, header: zzt2.encoded.header, frames: zzt2.encoded.frames });
  assert.equal(noRom.ok, false);
  assert.equal(noRom.status, "missing_rom_bytes");
  assert.equal(noRom.receipt, null);

  // Tampered ROM bytes
  const flippedRom = zzt2.rom.slice();
  flippedRom[0] ^= 0xff;
  const badRom = await verifyVmRun({ env: h.env, header: zzt2.encoded.header, frames: zzt2.encoded.frames, romBytes: flippedRom });
  assert.equal(badRom.ok, false);
  assert.equal(badRom.status, "rom_mismatch");
  assert.equal(badRom.mismatch?.kind, "cartridge_digest");
  assert.equal(badRom.receipt, null);

  // Tampered checkpoint state hash
  const tamperedFrames = structuredClone(zzt2.encoded.frames);
  const cpFrame = tamperedFrames.find((f) => f.kind === "checkpoint" && f.payload?.stateSha256);
  assert.ok(cpFrame, "Expected checkpoint frame");
  cpFrame.payload.stateSha256 = (cpFrame.payload.stateSha256[0] === "0" ? "1" : "0") + cpFrame.payload.stateSha256.slice(1);
  if (cpFrame.stateHash) cpFrame.stateHash = cpFrame.payload.stateSha256;
  const badState = await verifyVmRun({ env: h.env, header: zzt2.encoded.header, frames: tamperedFrames, romBytes: zzt2.rom });
  assert.equal(badState.ok, false);
  assert.equal(badState.receipt, null);

  // Watch descriptor digest mismatch (recording pinned to built-in descriptor, caller passes different descriptor)
  const strictWatch = resolveWatchDescriptor({
    schema: "id.vm-watch/v1",
    descriptorId: "test/zzt-strict-cap",
    systemId: "zzt",
    fields: { score: { domain: "register", name: "score" } },
    invariants: [{ kind: "deltaMax", ref: "score", maxDelta: 5 }],
    boards: [{ boardId: "main", label: "Score", kind: "score", metric: "points", sort: "desc", value: { ref: "score" } }],
  });
  const descMismatch = await verifyVmRun({
    env: h.env,
    header: zzt2.encoded.header,
    frames: zzt2.encoded.frames,
    romBytes: zzt2.rom,
    watchDescriptor: strictWatch,
  });
  assert.equal(descMismatch.ok, false);
  assert.equal(descMismatch.status, "descriptor_digest_mismatch");
  assert.equal(descMismatch.receipt, null);

  // Watch invariant violation (recording bound to strictWatch triggers deltaMax invariant failure on replay)
  const rawZztInv = createZztAdapter({ coreWasmModule: loadCoreModule("zzt") });
  const wZztInv = createRecordedAdapter(rawZztInv, {
    systemId: "zzt",
    profileId: rawZztInv.describe().profileId,
    cartridgeSha256: zzt2.romSha,
    watchDescriptor: strictWatch,
    keyframeInterval: 1,
  });
  let invEnc;
  try {
    assert.equal(wZztInv.load(zzt2.rom).ok, true);
    wZztInv.runFrame();
    wZztInv.setInput({ dir: "right" });
    wZztInv.runFrame();
    invEnc = encodeVmReplayToRunFrames(wZztInv.getReplayRecording(), { appId: "zzt-inv-check", modeRoot: "system" });
  } finally {
    wZztInv.dispose?.();
  }
  const invRes = await verifyVmRun({
    env: h.env,
    header: invEnc.header,
    frames: invEnc.frames,
    romBytes: zzt2.rom,
    watchDescriptor: strictWatch,
  });
  assert.equal(invRes.ok, false);
  assert.equal(invRes.status, "invariant_violation");
  assert.equal(invRes.receipt, null);

  // Pool & slash-Pool exclusion
  for (const poolId of ["pool", "super-backroom-pool", "nes/pool", "zmachine/super-backroom-pool"]) {
    const poolRes = await verifyVmRun({
      env: h.env,
      header: { ...zzt2.encoded.header, appId: poolId },
      frames: zzt2.encoded.frames,
      romBytes: zzt2.rom,
    });
    assert.equal(poolRes.ok, false);
    assert.equal(poolRes.status, "pool_excluded");
    assert.equal(poolRes.receipt, null);
  }

  // Conflicting M2 additive top-level header key fails closed
  const conflictRes = await verifyVmRun({
    env: h.env,
    header: { ...zzt2.encoded.header, systemId: "nes" },
    frames: zzt2.encoded.frames,
    romBytes: zzt2.rom,
  });
  assert.equal(conflictRes.ok, false);
  assert.equal(conflictRes.status, "invalid_replay");
  assert.equal(conflictRes.receipt, null);

  // Matching M2 additive top-level header keys pass cleanly
  const matchingAdditiveRes = await verifyVmRun({
    env: h.env,
    header: {
      ...zzt2.encoded.header,
      boardId: "main",
      sortDirection: "desc",
      systemId: "zzt",
      cartridgeSha256: zzt2.romSha,
    },
    frames: zzt2.encoded.frames,
    romBytes: zzt2.rom,
  });
  assert.equal(matchingAdditiveRes.ok, true);

  // Missing signer -> issuer_unavailable; invalid signature -> signature_failed
  const noSigner = await verifyVmRun({
    env: { ...h.env, signRunReceipt: undefined, RUN_SERVICES: undefined },
    header: zzt2.encoded.header,
    frames: zzt2.encoded.frames,
    romBytes: zzt2.rom,
  });
  assert.equal(noSigner.ok, false);
  assert.equal(noSigner.status, "issuer_unavailable");
  assert.equal(noSigner.receipt, null);

  const badSigner = await verifyVmRun({
    env: { ...h.env, signRunReceipt: async () => ({ algorithm: "Ed25519", keyId: "bad", signature: "bad" }) },
    header: zzt2.encoded.header,
    frames: zzt2.encoded.frames,
    romBytes: zzt2.rom,
  });
  assert.equal(badSigner.ok, false);
  assert.equal(badSigner.status, "signature_failed");
  assert.equal(badSigner.receipt, null);

  // score-verifier.mjs re-exports & delegation preserve Roc scoreGame
  assert.equal(reexportedVerifyVmRun, verifyVmRun);
  assert.equal(reexportedIsVmRunHeader, isVmRunHeader);
  assert.equal(scoreGame("bricks"), true);
  assert.equal(scoreGame("zzt-beacon-hall"), false);
  const delegatedScore = await verifyScore({ header: zzt2.encoded.header, frames: zzt2.encoded.frames }, h.env, {
    romBytes: zzt2.rom,
  });
  assert.equal(delegatedScore.statusCode, 200);
  assert.equal(delegatedScore.result.ok, true);
  assert.equal(delegatedScore.result.score, 10);
});

// ===========================================================================
// 4. Full /try/runs -> D1 -> publicReplayCounts -> /try/league/api Pipeline
// ===========================================================================

test("4.1 — /try/runs pipeline with romBase64 body, coreWasmSha256 != cartridgeSha256, publicReplayCounts, default cohort, D1 tamper rejection, and verified combat attestation", async (t) => {
  const h = await createTestHarness(t);
  const actor = makeActor(1);
  const scope = "zzt/beacon-hall";
  const coreSha = sha256HexSync(readFileSync(resolve(explorerRoot, "src", VM_CORE_SYSTEM_MAP.zzt)));
  const { rom, encoded } = recordZztRun({ appId: scope, coreWasmSha256: coreSha });

  const header = {
    ...encoded.header,
    runId: "vm_e2e_unit_run_0001",
    appId: scope,
    participants: [actor.id],
    consent: { privateArchive: true, publicGraph: true },
  };

  // Start & frames (no ROM in R2 PACKAGES yet -> /frames ends unverified, then /verify with romBase64 upgrades!)
  const startRes = await h.runsPost("start", { header }, { viewer: actor });
  assert.equal(startRes.status, 200);
  const framesRes = await h.runsPost(`${header.runId}/frames`, { frames: encoded.frames }, { viewer: actor });
  assert.equal(framesRes.status, 200);
  assert.equal(framesRes.body.ended, true);
  assert.equal(framesRes.body.verified, false);

  // Reject malformed romBase64 over HTTP /verify with 400
  const badBase64Res = await h.runsPost(
    `${header.runId}/verify`,
    { romBase64: "not-valid-base64!!!" },
    { viewer: actor },
  );
  assert.equal(badBase64Res.status, 400);

  // Supply romBase64 + forged client watchDescriptor in /verify body:
  // server MUST ignore client watchDescriptor, use ONLY server-pinned watch descriptor, and mint score 10!
  const romBase64 = Buffer.from(rom).toString("base64");
  const verRes = await h.runsPost(
    `${header.runId}/verify`,
    {
      romBase64,
      boardId: "main",
      watchDescriptor: {
        schema: "id.vm-watch/v1",
        descriptorId: "evil/forged-score",
        systemId: "zzt",
        fields: {},
        boards: [{ boardId: "main", label: "Forged", kind: "score", metric: "points", sort: "desc", value: 999999 }],
      },
    },
    { viewer: actor },
  );
  assert.equal(verRes.status, 200, JSON.stringify(verRes.body));
  assert.equal(verRes.body.ok, true);
  assert.equal(verRes.body.verified, true);
  assert.equal(verRes.body.score, 10);
  assert.notEqual(verRes.body.receipt?.ramWatchId, "evil/forged-score");
  assert.ok(verRes.body.receipt);
  assert.equal(verRes.body.receipt.coreWasmSha256, coreSha);
  assert.notEqual(verRes.body.receipt.coreWasmSha256, verRes.body.receipt.cartridgeSha256);

  const keyInfo = await h.env.runKey();
  assert.equal(await verifyPeerReceipt(verRes.body.receipt, keyInfo.publicKey, canonicalRunJson), true);

  // publicReplayCounts increments to 1
  const counts = await publicReplayCounts(h.d1);
  assert.equal(counts.get(scope), 1);

  // Default GET /try/league/api (cohort=default, trust=verified_tier) verifies coreWasmSha256 receipt!
  const lb = await h.leagueGet({ scope });
  assert.equal(lb.status, 200);
  const lbRows = lb.body.rows ?? lb.body.entries ?? [];
  assert.equal(lbRows.length, 1);
  assert.equal(lbRows[0].score, 10);
  assert.equal(lbRows[0].verificationTier, "verified_replay");

  // Tamper runs_public score directly in D1 -> fails closed to 0 entries!
  h.d1.db.prepare("UPDATE runs_public SET score = 999999 WHERE run_id = ?").run(header.runId);
  invalidateLeagueCache(h.leagueStorage);
  const lbTampered = await h.leagueGet({ scope });
  assert.equal(lbTampered.status, 200);
  assert.equal((lbTampered.body.rows ?? lbTampered.body.entries ?? []).length, 0);

  // Verified combat match attestation via VM receipt with combat fields
  const matchRom = buildWasm4TelemetryGuest({ kind: 4, boardId: 0, value: 1, aux1: 7, aux2: 2 });
  const aMatch = createWasm4Adapter({ enableTelemetry: true });
  const wMatch = createRecordedAdapter(aMatch, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256HexSync(matchRom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let encMatch;
  try {
    assert.equal(wMatch.load(matchRom).ok, true);
    wMatch.runFrame();
    encMatch = encodeVmReplayToRunFrames(wMatch.getReplayRecording(), {
      appId: "wasm4/arena-test",
      modeRoot: "system",
      boardId: "match:kda",
    });
  } finally {
    wMatch.dispose?.();
  }
  const matchRomSha = sha256HexSync(matchRom);
  await h.packages.put(`cartridges/sha256/${matchRomSha}`, matchRom);
  await h.packages.put(
    "cartridges/meta/wasm4/arena-test.json",
    JSON.stringify({ systemId: "wasm4", cartridgeSha256: matchRomSha }),
  );
  const matchHeader = {
    ...encMatch.header,
    runId: "vm_match_attest_0001",
    appId: "wasm4/arena-test",
    participants: [actor.id],
    consent: { privateArchive: true, publicGraph: true },
  };
  await h.runsPost("start", { header: matchHeader }, { viewer: actor });
  const matchFramesRes = await h.runsPost(`${matchHeader.runId}/frames`, { frames: encMatch.frames }, { viewer: actor });
  assert.equal(matchFramesRes.status, 200);
  assert.equal(matchFramesRes.body.verified, true);
  assert.equal(matchFramesRes.body.verificationTier, "verified_host_abi");
  assert.equal(matchFramesRes.body.receipt?.combat?.outcome, "win");
  assert.equal(matchFramesRes.body.receipt?.combat?.kills, 7);
  assert.equal(matchFramesRes.body.receipt?.combat?.deaths, 0);

  const matchPost = await h.leaguePost(
    { scope: "wasm4/arena-test" },
    {
      op: "record_match",
      boardId: "match:kda",
      cohort: matchHeader.settingsHash,
      runId: matchHeader.runId,
      outcome: "win",
      kills: 7,
      deaths: 0,
      assists: 0,
    },
    actor,
  );
  assert.equal(matchPost.status, 200, JSON.stringify(matchPost.body));
  assert.equal(matchPost.body.matchStats?.verificationTier, "verified_host_abi");
  assert.equal(matchPost.body.matchStats?.kills, 7);
  assert.equal(matchPost.body.matchStats?.wins, 1);
});

// ===========================================================================
// 5. esbuild Bundling Checks + Read-Only GET /try/ram-watch/ Endpoint
// ===========================================================================

test("5.1 — esbuild bundles src/public.ts (no .wasm) & src/realms-release.ts cleanly, and GET /try/ram-watch/ serves pinned descriptors", async () => {
  const pubBundle = await build({
    absWorkingDir: explorerRoot,
    entryPoints: ["src/public.ts"],
    bundle: true,
    format: "esm",
    write: false,
    external: ["cloudflare:*", "node:*"],
  });
  assert.equal(pubBundle.errors.length, 0);
  const pubCode = pubBundle.outputFiles[0].text;
  assert.ok(pubCode.includes("ramWatchResponse"), "Bundled public.ts must export ramWatchResponse");
  assert.doesNotMatch(pubCode, /from\s+["'][^"']*\.wasm["']/, "public.ts bundle must not contain static .wasm imports");

  // Dynamically import the esbuild-bundled public.ts via data URL? No — test realms-release.ts esbuild bundle too!
  const releaseBundle = await build({
    absWorkingDir: explorerRoot,
    entryPoints: ["src/realms-release.ts"],
    bundle: true,
    format: "esm",
    write: false,
    external: ["cloudflare:*", "node:*", "*.wasm", "../built/*"],
  });
  assert.equal(releaseBundle.errors.length, 0);
  assert.ok(releaseBundle.outputFiles[0].text.includes("VM_CORE_MODULES"));

  // Test ramWatchResponse directly by loading bundled public.ts with tiny stubbed cloudflare externals?
  // Better: import ramWatchResponse via a tiny esbuild transform of src/public.ts? No — Node 22 supports
  // direct dynamic import or we can evaluate via esbuild with only ramWatchResponse! Actually Node runs
  // `.ts` via `--experimental-transform-types`, or we can test `public.ts` in Miniflare or import the
  // compiled module. Let's use `esbuild` on a 1-line wrapper or import the bundled text via `data:`?
  // Wait: `src/public.ts` has `import ... from "cloudflare:..."`? No, it has zero `cloudflare:` imports!
  // Let's verify by importing via data URI or checking imports!
  const modUrl = `data:text/javascript;base64,${Buffer.from(pubCode, "utf8").toString("base64")}`;
  const pubMod = await import(modUrl);
  assert.equal(typeof pubMod.ramWatchResponse, "function");

  // 1. Index endpoint (GET & HEAD)
  const idxRes = pubMod.ramWatchResponse(new Request(`${origin}/try/ram-watch/`));
  assert.equal(idxRes.status, 200);
  assert.equal(idxRes.headers.get("x-content-type-options"), "nosniff");
  assert.match(idxRes.headers.get("cache-control") ?? "", /public/);
  const idxBody = await idxRes.json();
  assert.equal(idxBody.schema, "id.vm-watch/v1");
  assert.equal(idxBody.patternCount, listWatchPatterns().length);
  assert.equal(idxBody.descriptorCount, listWatchDescriptors().length);

  const headRes = pubMod.ramWatchResponse(new Request(`${origin}/try/ram-watch`, { method: "HEAD" }));
  assert.equal(headRes.status, 200);
  assert.equal(await headRes.text(), "");

  // 2. Lookup by systemId + cartridgeSha256
  const zztRomSha = sha256HexSync(loadFixture("zzt/beacon_hall.zzt"));
  const lookupRes = pubMod.ramWatchResponse(
    new Request(`${origin}/try/ram-watch/?systemId=zzt&cartridgeSha256=${zztRomSha}`),
  );
  assert.equal(lookupRes.status, 200);
  const lookupBody = await lookupRes.json();
  assert.equal(lookupBody.found, true);
  assert.equal(lookupBody.match?.systemId, "zzt");

  // 3. Direct descriptor ID lookup (URL-encoded pattern & fixture descriptor)
  const patRes = pubMod.ramWatchResponse(
    new Request(`${origin}/try/ram-watch/${encodeURIComponent("pattern:zmachine-v3-standard")}`),
  );
  assert.equal(patRes.status, 200);
  const patBody = await patRes.json();
  assert.equal(patBody.descriptor?.descriptorId, "pattern:zmachine-v3-standard");

  // 4. Error boundaries: 400 (unknown param, bad sha, traversal), 404 (unknown ID), 405 (POST)
  assert.equal(pubMod.ramWatchResponse(new Request(`${origin}/try/ram-watch/?evil=1`)).status, 400);
  assert.equal(pubMod.ramWatchResponse(new Request(`${origin}/try/ram-watch/?cartridgeSha256=not-a-sha`)).status, 400);
  assert.equal(pubMod.ramWatchResponse(new Request(`${origin}/try/ram-watch/..%2Fsecret`)).status, 400);
  assert.equal(pubMod.ramWatchResponse(new Request(`${origin}/try/ram-watch/does-not-exist-999`)).status, 404);
  const postRes = pubMod.ramWatchResponse(new Request(`${origin}/try/ram-watch/`, { method: "POST" }));
  assert.equal(postRes.status, 405);
  assert.equal(postRes.headers.get("allow"), "GET, HEAD");
});

// ===========================================================================
// 6. Iteration 2 Hardening Regressions (All 13 Reviewer + Challenger Findings)
// ===========================================================================

function buildWasm4MultiTelemetryGuest(calls) {
  const leb = (n) => {
    const out = [];
    let v = n >>> 0;
    do {
      let b = v & 0x7f;
      v >>>= 7;
      if (v !== 0) b |= 0x80;
      out.push(b);
    } while (v !== 0);
    return out;
  };
  const sleb = (n) => {
    const out = [];
    let v = n | 0;
    let more = true;
    while (more) {
      let b = v & 0x7f;
      v >>= 7;
      if ((v === 0 && (b & 0x40) === 0) || (v === -1 && (b & 0x40) !== 0)) {
        more = false;
      } else {
        b |= 0x80;
      }
      out.push(b);
    }
    return out;
  };
  const str = (s) => {
    const b = [...utf8.encode(s)];
    return [...leb(b.length), ...b];
  };
  const sec = (id, payload) => [id, ...leb(payload.length), ...payload];

  const typeSec = sec(1, [2, 0x60, 7, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0, 0x60, 0, 0]);
  const importSec = sec(2, [
    2,
    ...str("env"),
    ...str("memory"),
    0x02,
    0x00,
    1,
    ...str("env"),
    ...str("id_telemetry_v1"),
    0x00,
    0,
  ]);
  const funcSec = sec(3, [1, 1]);
  const exportSec = sec(7, [1, ...str("update"), 0x00, 1]);
  const body = [0]; // 0 locals
  for (const { kind = 0, boardId = 0, value = 0, aux1 = 0, aux2 = 0, flags = 0 } of calls) {
    const valueLo = value | 0;
    const valueHi = Math.floor(value / 0x100000000) | 0;
    body.push(
      0x41, ...sleb(kind),
      0x41, ...sleb(boardId),
      0x41, ...sleb(valueLo),
      0x41, ...sleb(valueHi),
      0x41, ...sleb(aux1),
      0x41, ...sleb(aux2),
      0x41, ...sleb(flags),
      0x10, 0,
    );
  }
  body.push(0x0b);
  const codeSec = sec(10, [1, ...leb(body.length), ...body]);
  return new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, ...typeSec, ...importSec, ...funcSec, ...exportSec, ...codeSec]);
}

test("6.1 — Fix #1: TOCTOU getters, throwing getters, and async romBytes mutation fail closed safely", async (t) => {
  const h = await createTestHarness(t);
  const { rom, encoded, recording } = recordZztRun();

  // 1. Getter on header.appId attempting TOCTOU Pool bypass
  let appIdReads = 0;
  const trappedHeader = { ...encoded.header };
  delete trappedHeader.appId;
  Object.defineProperty(trappedHeader, "appId", {
    enumerable: true,
    configurable: true,
    get() {
      appIdReads += 1;
      return appIdReads <= 2 ? "zzt-beacon-hall" : "pool";
    },
  });
  const getterPoolRes = await verifyVmRun({ env: h.env, header: trappedHeader, frames: encoded.frames, romBytes: rom });
  assert.equal(getterPoolRes.ok, false);
  assert.equal(getterPoolRes.status, "invalid_replay");
  assert.equal(getterPoolRes.receipt, null);
  assert.equal(appIdReads, 0, "snapshotPlainValue must reject getter via property descriptor without invoking it");

  // 2. Getter on frames[last].nowMs attempting post-decode evidenceSha256/elapsedMs drift
  let nowReads = 0;
  const trappedFrames = encoded.frames.map((f) => ({ ...f }));
  const origNow = trappedFrames.at(-1).nowMs;
  delete trappedFrames.at(-1).nowMs;
  Object.defineProperty(trappedFrames.at(-1), "nowMs", {
    enumerable: true,
    configurable: true,
    get() {
      nowReads += 1;
      return nowReads === 1 ? origNow : origNow + 999999;
    },
  });
  const frameTrapRes = await verifyVmRun({ env: h.env, header: encoded.header, frames: trappedFrames, romBytes: rom });
  assert.equal(frameTrapRes.ok, false);
  assert.equal(frameTrapRes.status, "invalid_replay");
  assert.equal(frameTrapRes.receipt, null);
  assert.equal(nowReads, 0);

  // 3. Throwing getters on header.appId, recording.cartridgeId, and top-level options NEVER escape uncaught
  const throwHeader = {};
  Object.defineProperty(throwHeader, "appId", {
    enumerable: true,
    get() {
      throw new Error("boom-header");
    },
  });
  const throwRes1 = await verifyVmRun({ env: h.env, header: throwHeader, frames: encoded.frames, romBytes: rom });
  assert.equal(throwRes1.ok, false);
  assert.equal(throwRes1.status, "invalid_replay");
  assert.equal(throwRes1.receipt, null);

  const throwRec = { ...recording };
  delete throwRec.cartridgeId;
  Object.defineProperty(throwRec, "cartridgeId", {
    enumerable: true,
    get() {
      throw new Error("boom-rec");
    },
  });
  const throwRes2 = await verifyVmRun({ env: h.env, recording: throwRec, romBytes: rom });
  assert.equal(throwRes2.ok, false);
  assert.equal(throwRes2.status, "invalid_replay");
  assert.equal(throwRes2.receipt, null);

  const throwTop = {};
  Object.defineProperty(throwTop, "header", {
    enumerable: true,
    get() {
      throw new Error("boom-top");
    },
  });
  const throwRes3 = await verifyVmRun(throwTop);
  assert.equal(throwRes3.ok, false);
  assert.equal(throwRes3.status, "invalid_replay");
  assert.equal(throwRes3.receipt, null);

  // 4. Direct romBytes copy protects against caller mutating their buffer during async steps
  const mutableRom = rom.slice();
  const mutEnv = {
    ...h.env,
    async signRunReceipt(text) {
      mutableRom.fill(0xff);
      return h.env.signRunReceipt(text);
    },
  };
  const copyRes = await verifyVmRun({ env: mutEnv, header: encoded.header, frames: encoded.frames, romBytes: mutableRom });
  assert.equal(copyRes.ok, true);
  assert.equal(copyRes.score, 10);
});

test("6.2 — Fix #2: Pool exclusion closes settings.sourceAppId & settings.cartridgeId bypasses in verifyVmRun and /try/runs/*", async (t) => {
  const h = await createTestHarness(t);
  const actor = makeActor(21);
  const { rom, recording } = recordZztRun();
  await h.packages.put(`cartridges/sha256/${sha256HexSync(rom)}`, rom);

  // Cases where encodeVmReplayToRunFrames sanitizes Pool appId into header.settings.sourceAppId
  for (const [idx, rawAppId] of ["nes/pool", "%70ool", "zmachine/super-backroom-pool"].entries()) {
    const enc = encodeVmReplayToRunFrames(recording, { appId: rawAppId, modeRoot: "system", boardId: "main" });
    assert.equal(enc.header.settings.sourceAppId, rawAppId);

    const directRes = await verifyVmRun({ env: h.env, header: enc.header, frames: enc.frames, romBytes: rom });
    assert.equal(directRes.ok, false);
    assert.equal(directRes.status, "pool_excluded");
    assert.equal(directRes.receipt, null);

    const hdr = {
      ...enc.header,
      runId: `vm_pool_bypass_src_${idx}_001`,
      participants: [actor.id],
      consent: { privateArchive: true, publicGraph: true },
    };
    const startRes = await h.runsPost("start", { header: hdr }, { viewer: actor });
    assert.equal(startRes.status, 200);
    assert.equal(startRes.body.leaderboard?.disabled, true);
    const framesRes = await h.runsPost(`${hdr.runId}/frames`, { frames: enc.frames }, { viewer: actor });
    assert.equal(framesRes.status, 200);
    assert.equal(framesRes.body.receipt, undefined);
    assert.equal(framesRes.body.leaderboard?.disabled, true);
    const verifyRes = await h.runsPost(`${hdr.runId}/verify`, { romBase64: Buffer.from(rom).toString("base64") }, { viewer: actor });
    assert.equal(verifyRes.body.ok, false);
    assert.equal(verifyRes.body.status, "pool_excluded");
    assert.equal(verifyRes.body.receipt, null);
  }

  // Case where recording.cartridgeId is Pool while appId is benign ("zzt-normal")
  const poolCartRun = recordZztRun({ appId: "zzt-normal", cartridgeId: "zmachine/super-backroom-pool" });
  const encCart = poolCartRun.encoded;
  const directCartRes = await verifyVmRun({ env: h.env, header: encCart.header, frames: encCart.frames, romBytes: rom });
  assert.equal(directCartRes.ok, false);
  assert.equal(directCartRes.status, "pool_excluded");
  assert.equal(directCartRes.receipt, null);

  const cartHdr = {
    ...encCart.header,
    runId: "vm_pool_bypass_cart_0001",
    participants: [actor.id],
    consent: { privateArchive: true, publicGraph: true },
  };
  await h.runsPost("start", { header: cartHdr }, { viewer: actor });
  await h.runsPost(`${cartHdr.runId}/frames`, { frames: encCart.frames }, { viewer: actor });

  // NONE of the Pool runs may ever sync to runs_public or increment publicReplayCounts!
  const counts = await publicReplayCounts(h.d1);
  assert.equal(counts.size, 0, `Expected empty publicReplayCounts for Pool runs, got ${JSON.stringify([...counts])}`);
});

test("6.3 — Fix #3: Pinned VM_CORE_SHA256_MAP rejects forged coreWasmSha256 and header.buildSha256 with core_mismatch / build_mismatch (HTTP 422)", async (t) => {
  const h = await createTestHarness(t);
  const actor = makeActor(22);

  // All 23 Zig-backed profiles pinned in VM_CORE_SHA256_MAP match exact on-disk core binaries
  assert.equal(Object.keys(VM_CORE_SHA256_MAP).length, 23);
  for (const [sysId, relPath] of Object.entries(VM_CORE_SYSTEM_MAP)) {
    const bytes = readFileSync(resolve(explorerRoot, "src", relPath));
    assert.equal(VM_CORE_SHA256_MAP[sysId], sha256HexSync(new Uint8Array(bytes)), `Pinned SHA mismatch for ${sysId}`);
  }

  // 1. Forged coreWasmSha256 on Zig-backed ZZT -> core_mismatch (HTTP 422 over /verify)
  const forgedCore = recordZztRun({ coreWasmSha256: "d".repeat(64) });
  const coreRes = await verifyVmRun({
    env: h.env,
    header: forgedCore.encoded.header,
    frames: forgedCore.encoded.frames,
    romBytes: forgedCore.rom,
  });
  assert.equal(coreRes.ok, false);
  assert.equal(coreRes.status, "core_mismatch");
  assert.equal(coreRes.receipt, null);

  const coreHdr = {
    ...forgedCore.encoded.header,
    runId: "vm_forged_core_run_0001",
    participants: [actor.id],
    consent: { privateArchive: true, publicGraph: true },
  };
  await h.runsPost("start", { header: coreHdr }, { viewer: actor });
  await h.runsPost(`${coreHdr.runId}/frames`, { frames: forgedCore.encoded.frames }, { viewer: actor });
  const coreHttpRes = await h.runsPost(
    `${coreHdr.runId}/verify`,
    { romBase64: Buffer.from(forgedCore.rom).toString("base64") },
    { viewer: actor },
  );
  assert.equal(coreHttpRes.status, 422);
  assert.equal(coreHttpRes.body.status, "core_mismatch");
  assert.equal(coreHttpRes.body.receipt, null);

  // 2. Non-null coreWasmSha256 on guest-WASM (wasm4) -> core_mismatch
  const w4Rom = loadFixture("wasm4/beacon.wasm");
  const w4Raw = createWasm4Adapter({});
  const w4Wrap = createRecordedAdapter(w4Raw, {
    systemId: "wasm4",
    profileId: w4Raw.describe().profileId,
    cartridgeSha256: sha256HexSync(w4Rom),
    coreWasmSha256: "d".repeat(64),
    keyframeInterval: 1,
  });
  let w4Rec;
  try {
    assert.equal(w4Wrap.load(w4Rom).ok, true);
    w4Wrap.runFrame();
    w4Rec = w4Wrap.getReplayRecording();
  } finally {
    w4Wrap.dispose?.();
  }
  const w4CoreRes = await verifyVmRun({ env: h.env, recording: w4Rec, romBytes: w4Rom });
  assert.equal(w4CoreRes.ok, false);
  assert.equal(w4CoreRes.status, "core_mismatch");
  assert.equal(w4CoreRes.receipt, null);

  // 3. Forged header.buildSha256 (matching neither cartridgeSha256 nor verified core digest) -> build_mismatch (HTTP 422)
  const validZzt = recordZztRun();
  const forgedBuildHeader = { ...validZzt.encoded.header, buildSha256: "b".repeat(64) };
  const buildRes = await verifyVmRun({
    env: h.env,
    header: forgedBuildHeader,
    frames: validZzt.encoded.frames,
    romBytes: validZzt.rom,
  });
  assert.equal(buildRes.ok, false);
  assert.equal(buildRes.status, "build_mismatch");
  assert.equal(buildRes.receipt, null);

  const buildHdr = {
    ...forgedBuildHeader,
    runId: "vm_forged_build_run_001",
    participants: [actor.id],
    consent: { privateArchive: true, publicGraph: true },
  };
  await h.runsPost("start", { header: buildHdr }, { viewer: actor });
  await h.runsPost(`${buildHdr.runId}/frames`, { frames: validZzt.encoded.frames }, { viewer: actor });
  const buildHttpRes = await h.runsPost(
    `${buildHdr.runId}/verify`,
    { romBase64: Buffer.from(validZzt.rom).toString("base64") },
    { viewer: actor },
  );
  assert.equal(buildHttpRes.status, 422);
  assert.equal(buildHttpRes.body.status, "build_mismatch");
  assert.equal(buildHttpRes.body.receipt, null);
});

test("6.4 — Fix #4: Container verifier / hostBackend outputs are strictly validated fail-closed", async (t) => {
  const h = await createTestHarness(t);
  const rom = loadFixture("wasm4/beacon.wasm");
  const raw = createWasm4Adapter({});
  const wrapped = createRecordedAdapter(raw, {
    systemId: "wasm4",
    profileId: raw.describe().profileId,
    cartridgeSha256: sha256HexSync(rom),
    keyframeInterval: 1,
  });
  let enc;
  try {
    assert.equal(wrapped.load(rom).ok, true);
    wrapped.runFrame();
    enc = encodeVmReplayToRunFrames(wrapped.getReplayRecording(), { appId: "wasm4-container-test", modeRoot: "system" });
  } finally {
    wrapped.dispose?.();
  }

  // 1. Unsigned ok=true with receipt: null -> invalid_container_receipt
  const unsignedRes = await verifyVmRun({
    env: h.env,
    header: enc.header,
    frames: enc.frames,
    romBytes: rom,
    allowDynamicWasm: false,
    hostBackend: async () => ({ ok: true, verified: true, score: 999999, receipt: null }),
  });
  assert.equal(unsignedRes.ok, false);
  assert.equal(unsignedRes.status, "invalid_container_receipt");
  assert.equal(unsignedRes.receipt, null);

  // 2. Fake receipt object -> invalid_container_receipt
  const fakeRes = await verifyVmRun({
    env: h.env,
    header: enc.header,
    frames: enc.frames,
    romBytes: rom,
    allowDynamicWasm: false,
    hostBackend: async () => ({ ok: true, verified: true, receipt: { fake: true } }),
  });
  assert.equal(fakeRes.ok, false);
  assert.equal(fakeRes.status, "invalid_container_receipt");
  assert.equal(fakeRes.receipt, null);

  // 3. Failure response carrying forged receipt -> normalized failResult with receipt: null
  const forgedFailRes = await verifyVmRun({
    env: h.env,
    header: enc.header,
    frames: enc.frames,
    romBytes: rom,
    allowDynamicWasm: false,
    hostBackend: async () => ({ ok: false, status: "tampered", reason: "rejected", receipt: { forged: true } }),
  });
  assert.equal(forgedFailRes.ok, false);
  assert.equal(forgedFailRes.verified, false);
  assert.equal(forgedFailRes.replayed, false);
  assert.equal(forgedFailRes.status, "tampered");
  assert.equal(forgedFailRes.receipt, null);

  // 4. Genuine receipt signed by a DIFFERENT Ed25519 key -> signature check fails closed!
  const rogueServices = await createEd25519RunServices(origin);
  const rogueEnv = { ...h.env, ...rogueServices, RUN_SERVICES: rogueServices };
  const rogueContainerRes = await verifyVmRun({
    env: h.env,
    header: enc.header,
    frames: enc.frames,
    romBytes: rom,
    allowDynamicWasm: false,
    hostBackend: async (args) => verifyVmRun({ ...args, env: rogueEnv, allowDynamicWasm: true }),
  });
  assert.equal(rogueContainerRes.ok, false);
  assert.equal(rogueContainerRes.status, "invalid_container_receipt");
  assert.equal(rogueContainerRes.receipt, null);

  // 5. Missing verifyRunReceipt in env -> fails closed even for genuine container receipt
  const envNoVerifier = { RUN_ISSUER: h.env.RUN_ISSUER, signRunReceipt: h.env.signRunReceipt };
  const noVerifierRes = await verifyVmRun({
    env: envNoVerifier,
    header: enc.header,
    frames: enc.frames,
    romBytes: rom,
    allowDynamicWasm: false,
    hostBackend: async (args) => verifyVmRun({ ...args, env: h.env, allowDynamicWasm: true }),
  });
  assert.equal(noVerifierRes.ok, false);
  assert.equal(noVerifierRes.status, "invalid_container_receipt");
  assert.equal(noVerifierRes.receipt, null);
});

test("6.5 — Fix #5 & #11: Option 3 telemetry blocks cross-board spoofing (board_mismatch / HTTP 422), preserves dual score+match combat, and honors enableTelemetry: false", async (t) => {
  const h = await createTestHarness(t);
  const actor = makeActor(23);

  // 1. Finish event on boardId: 2 (track:2) cannot be spoofed onto track:99
  const finishRom = buildWasm4TelemetryGuest({ kind: 3, boardId: 2, value: 12345 });
  const a1 = createWasm4Adapter({ enableTelemetry: true });
  const w1 = createRecordedAdapter(a1, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256HexSync(finishRom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let encFinish;
  try {
    assert.equal(w1.load(finishRom).ok, true);
    w1.runFrame();
    encFinish = encodeVmReplayToRunFrames(w1.getReplayRecording(), { appId: "wasm4-track-spoof", modeRoot: "system" });
  } finally {
    w1.dispose?.();
  }
  const spoofTrackRes = await verifyVmRun({
    env: h.env,
    header: encFinish.header,
    frames: encFinish.frames,
    romBytes: finishRom,
    boardId: "track:99",
  });
  assert.equal(spoofTrackRes.ok, false);
  assert.equal(spoofTrackRes.status, "board_mismatch");
  assert.equal(spoofTrackRes.receipt, null);

  // Verify HTTP 422 over /try/runs/:runId/verify on board_mismatch
  const spoofHdr = {
    ...encFinish.header,
    runId: "vm_board_spoof_run_0001",
    participants: [actor.id],
    consent: { privateArchive: true, publicGraph: true },
  };
  // Register synthetic test cartridge metadata so pre-execution untrustedRomSource check (T5-A1)
  // authorizes the cartridge and lets HTTP /verify reach board_mismatch (HTTP 422).
  await h.packages.put(
    "cartridges/meta/wasm4-track-spoof.json",
    JSON.stringify({ systemId: "wasm4", cartridgeSha256: sha256HexSync(finishRom) }),
  );
  await h.runsPost("start", { header: spoofHdr }, { viewer: actor });
  await h.runsPost(`${spoofHdr.runId}/frames`, { frames: encFinish.frames }, { viewer: actor });
  const spoofHttp = await h.runsPost(
    `${spoofHdr.runId}/verify`,
    { romBase64: Buffer.from(finishRom).toString("base64"), boardId: "track:99" },
    { viewer: actor },
  );
  assert.equal(spoofHttp.status, 422);
  assert.equal(spoofHttp.body.status, "board_mismatch");
  assert.equal(spoofHttp.body.receipt, null);

  // 2. Score event on boardId: 0 (main) cannot be re-targeted onto level:boss
  const scoreRom = buildWasm4TelemetryGuest({ kind: 0, boardId: 0, value: 777 });
  const a2 = createWasm4Adapter({ enableTelemetry: true });
  const w2 = createRecordedAdapter(a2, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256HexSync(scoreRom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let recScore;
  try {
    assert.equal(w2.load(scoreRom).ok, true);
    w2.runFrame();
    recScore = w2.getReplayRecording();
  } finally {
    w2.dispose?.();
  }
  const spoofMainRes = await verifyVmRun({
    env: h.env,
    recording: recScore,
    romBytes: scoreRom,
    boardId: "level:boss",
  });
  assert.equal(spoofMainRes.ok, false);
  assert.equal(spoofMainRes.status, "board_mismatch");
  assert.equal(spoofMainRes.receipt, null);

  // 3. Fix #11: Explicit enableTelemetry: false suppresses verified_host_abi even when rec.enableTelemetry === true
  const disabledTelRes = await verifyVmRun({
    env: h.env,
    recording: recScore,
    romBytes: scoreRom,
    enableTelemetry: false,
  });
  assert.equal(disabledTelRes.ok, true);
  assert.equal(disabledTelRes.verificationTier, "verified_replay");
  assert.equal(disabledTelRes.score, null);

  // 4. Dual score + match telemetry preserves combat stats cleanly!
  const dualRom = buildWasm4MultiTelemetryGuest([
    { kind: 0, boardId: 0, value: 500 },
    { kind: 4, boardId: 0, value: 1, aux1: 6, aux2: 2 },
  ]);
  const a3 = createWasm4Adapter({ enableTelemetry: true });
  const w3 = createRecordedAdapter(a3, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256HexSync(dualRom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let recDual;
  try {
    assert.equal(w3.load(dualRom).ok, true);
    w3.runFrame();
    recDual = w3.getReplayRecording();
  } finally {
    w3.dispose?.();
  }
  const dualRes = await verifyVmRun({ env: h.env, recording: recDual, romBytes: dualRom });
  assert.equal(dualRes.ok, true, JSON.stringify(dualRes));
  assert.equal(dualRes.verificationTier, "verified_host_abi");
  assert.equal(dualRes.boardId, "main");
  assert.equal(dualRes.score, 500);
  assert.equal(dualRes.combat?.outcome, "win");
  assert.equal(dualRes.combat?.wins, 1);
  assert.equal(dualRes.combat?.kills, 6);
  assert.equal(dualRes.receipt?.combat?.outcome, "win");
});

test("6.6 — Fix #6, #10 & #13a: Ineligible watch boards mint score=null, cross-system/cartridge watchDescriptors fail closed, and direct recording maxFrames returns budget_exceeded", async (t) => {
  const h = await createTestHarness(t);
  const { rom, romSha, recording } = recordZztRun({ frames: 4 });

  // 1. Fix #6: Watch board with eligible: false (eligibleWhen unsatisfied) MUST mint score: null
  const rawZzt = createZztAdapter({ coreWasmModule: loadCoreModule("zzt") });
  const ineligibleWatch = {
    schema: "id.vm-watch/v1",
    descriptorId: "test/zzt-ineligible-dnf",
    systemId: "zzt",
    fields: {
      score: { domain: "register", name: "score" },
    },
    boards: [
      {
        boardId: "main",
        label: "Speedrun",
        kind: "time_trial",
        metric: "ms",
        sort: "asc",
        value: { ref: "score" },
        eligibleWhen: { op: "gte", left: { ref: "score" }, right: 1000 },
      },
    ],
  };
  const wInel = createRecordedAdapter(rawZzt, {
    systemId: "zzt",
    profileId: rawZzt.describe().profileId,
    cartridgeSha256: romSha,
    watchDescriptor: ineligibleWatch,
    keyframeInterval: 1,
  });
  let recInel;
  try {
    assert.equal(wInel.load(rom).ok, true);
    wInel.runFrame();
    wInel.setInput({ dir: "right" });
    wInel.runFrame();
    recInel = wInel.getReplayRecording();
  } finally {
    wInel.dispose?.();
  }
  const inelRes = await verifyVmRun({
    env: h.env,
    recording: recInel,
    romBytes: rom,
    watchDescriptor: ineligibleWatch,
  });
  assert.equal(inelRes.ok, true, JSON.stringify(inelRes));
  assert.equal(inelRes.boards[0]?.eligible, false);
  assert.equal(inelRes.score, null, "Ineligible watch board MUST never mint a numeric score");
  assert.equal(inelRes.receipt?.score, null);

  // 2. Fix #10: Cross-system & cross-cartridge watchDescriptor fail closed (using genuine recording with descriptorSha256: null)
  const rawZztNoWatch = createZztAdapter({ coreWasmModule: loadCoreModule("zzt") });
  const wNoWatch = createRecordedAdapter(rawZztNoWatch, {
    systemId: "zzt",
    profileId: rawZztNoWatch.describe().profileId,
    cartridgeSha256: romSha,
    keyframeInterval: 1,
  });
  let recNoWatch;
  try {
    assert.equal(wNoWatch.load(rom).ok, true);
    wNoWatch.runFrame();
    wNoWatch.runFrame();
    recNoWatch = wNoWatch.getReplayRecording();
  } finally {
    wNoWatch.dispose?.();
  }
  const nesWatch = {
    schema: "id.vm-watch/v1",
    descriptorId: "test/nes-only-watch",
    systemId: "nes",
    fields: { pts: { domain: "ram", addr: 0, type: "u8" } },
    boards: [{ boardId: "main", label: "NES", kind: "score", metric: "points", sort: "desc", value: { ref: "pts" } }],
  };
  const crossSysRes = await verifyVmRun({
    env: h.env,
    recording: recNoWatch,
    romBytes: rom,
    watchDescriptor: nesWatch,
  });
  assert.equal(crossSysRes.ok, false);
  assert.equal(crossSysRes.status, "invalid_watch_descriptor");
  assert.equal(crossSysRes.receipt, null);

  // Cross-cartridgeSha256 watchDescriptor fails closed
  const wrongCartWatch = {
    schema: "id.vm-watch/v1",
    descriptorId: "test/zzt-wrong-cart-watch",
    systemId: "zzt",
    cartridgeSha256: "e".repeat(64),
    fields: { pts: { domain: "register", name: "score" } },
    boards: [{ boardId: "main", label: "ZZT", kind: "score", metric: "points", sort: "desc", value: { ref: "pts" } }],
  };
  const crossCartRes = await verifyVmRun({
    env: h.env,
    recording: recNoWatch,
    romBytes: rom,
    watchDescriptor: wrongCartWatch,
  });
  assert.equal(crossCartRes.ok, false);
  assert.equal(crossCartRes.status, "invalid_watch_descriptor");
  assert.equal(crossCartRes.receipt, null);

  // 3. Fix #13a: Direct recording exceeding maxFrames uniformly returns status: "budget_exceeded"
  const budgetDirectRes = await verifyVmRun({
    env: h.env,
    recording,
    romBytes: rom,
    maxFrames: 2,
  });
  assert.equal(budgetDirectRes.ok, false);
  assert.equal(budgetDirectRes.status, "budget_exceeded");
  assert.equal(budgetDirectRes.receipt, null);
});

test("6.7 — Fix #7, #8, #9, #12 & #13b: VM cohort=default deduplication, D1 verification_tier & record_match tamper rejection, duplicate participant rejection, and vmDefaultCohortSql defense-in-depth", async (t) => {
  const h = await createTestHarness(t);
  const actor = makeActor(24);
  const scope = "zzt/beacon-hall";

  // 1. Fix #12: POST /try/runs/start rejects duplicate string & mixed participant IDs with HTTP 400
  const { rom, encoded: encBase } = recordZztRun({ appId: scope, moveRight: false, frames: 2 });
  await h.packages.put(`cartridges/sha256/${sha256HexSync(rom)}`, rom);

  const dupStrRes = await h.runsPost(
    "start",
    { header: { ...encBase.header, runId: "vm_dup_part_str_0001", appId: scope, participants: ["alice", "alice"] } },
    { viewer: actor },
  );
  assert.equal(dupStrRes.status, 400);
  assert.match(dupStrRes.body.error ?? "", /duplicate participant/i);

  const dupMixRes = await h.runsPost(
    "start",
    {
      header: {
        ...encBase.header,
        runId: "vm_dup_part_mix_0001",
        appId: scope,
        participants: ["alice", { seat: 2, playerId: " alice " }],
      },
    },
    { viewer: actor },
  );
  assert.equal(dupMixRes.status, 400);
  assert.match(dupMixRes.body.error ?? "", /duplicate participant/i);

  // 2. Fix #7: Same player submitting 2 verified ZZT runs (score 0 and score 10) under cohort=default -> 1 single best row!
  const runLow = recordZztRun({ appId: scope, moveRight: false, frames: 2 });
  const runHigh = recordZztRun({ appId: scope, moveRight: true, frames: 3 });
  const hdrLow = {
    ...runLow.encoded.header,
    runId: "vm_dedup_zzt_low_001",
    appId: scope,
    participants: [actor.id],
    consent: { privateArchive: true, publicGraph: true },
  };
  const hdrHigh = {
    ...runHigh.encoded.header,
    runId: "vm_dedup_zzt_high_01",
    appId: scope,
    participants: [actor.id],
    consent: { privateArchive: true, publicGraph: true },
  };
  assert.notEqual(hdrLow.settingsHash, hdrHigh.settingsHash, "Different VM runs have distinct settingsHash");

  await h.runsPost("start", { header: hdrLow }, { viewer: actor });
  const fLow = await h.runsPost(`${hdrLow.runId}/frames`, { frames: runLow.encoded.frames }, { viewer: actor });
  assert.equal(fLow.status, 200);
  assert.equal(fLow.body.verified, true);
  assert.equal(fLow.body.score, 0);

  await h.runsPost("start", { header: hdrHigh }, { viewer: actor });
  const fHigh = await h.runsPost(`${hdrHigh.runId}/frames`, { frames: runHigh.encoded.frames }, { viewer: actor });
  assert.equal(fHigh.status, 200);
  assert.equal(fHigh.body.verified, true);
  assert.equal(fHigh.body.score, 10);

  invalidateLeagueCache(h.leagueStorage);
  const lb = await h.leagueGet({ scope });
  assert.equal(lb.status, 200);
  const rows = lb.body.rows ?? [];
  assert.equal(rows.length, 1, `Expected 1 deduplicated best row for same player, got ${rows.length}`);
  assert.equal(rows[0].score, 10);
  assert.equal(rows[0].runId, hdrHigh.runId);
  assert.equal(rows[0].cohort, "default");

  // mergeShardStandings also deduplicates verified VM runs with distinct receipt.settingsHash
  const mergedShards = mergeShardStandings(
    [
      [{ scope, playerId: actor.id, score: 0, trust: "verified", cohort: "default", receipt: fLow.body.receipt, updatedAt: 100 }],
      [{ scope, playerId: actor.id, score: 10, trust: "verified", cohort: "default", receipt: fHigh.body.receipt, updatedAt: 200 }],
    ],
    { trust: "verified_tier" },
  );
  assert.equal(mergedShards.length, 1);
  assert.equal(mergedShards[0].score, 10);

  // 3. Fix #8: Post-verification tampering of D1 runs_public.verification_tier is rejected by officialProof()
  h.d1.db.prepare("UPDATE runs_public SET verification_tier = 'verified_host_abi' WHERE run_id = ?").run(hdrHigh.runId);
  invalidateLeagueCache(h.leagueStorage);
  const lbTierTampered = await h.leagueGet({ scope });
  assert.equal(lbTierTampered.status, 200);
  const afterTamper = lbTierTampered.body.rows ?? [];
  assert.equal(afterTamper.length, 1, "Tampered high run must be dropped, leaving only untampered low run");
  assert.equal(afterTamper[0].runId, hdrLow.runId);

  // 4. Fix #9: record_match rejects tampered system_id / cartridge_sha256 in runs_public
  const matchRom = buildWasm4TelemetryGuest({ kind: 4, boardId: 0, value: 1, aux1: 5, aux2: 1 });
  const aM = createWasm4Adapter({ enableTelemetry: true });
  const wM = createRecordedAdapter(aM, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256HexSync(matchRom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let encM;
  try {
    assert.equal(wM.load(matchRom).ok, true);
    wM.runFrame();
    encM = encodeVmReplayToRunFrames(wM.getReplayRecording(), {
      appId: "wasm4/tamper-match",
      modeRoot: "system",
      boardId: "match:kda",
    });
  } finally {
    wM.dispose?.();
  }
  const matchRomSha = sha256HexSync(matchRom);
  await h.packages.put(`cartridges/sha256/${matchRomSha}`, matchRom);
  await h.packages.put(
    "cartridges/meta/wasm4/tamper-match.json",
    JSON.stringify({ systemId: "wasm4", cartridgeSha256: matchRomSha }),
  );
  const mHdr = {
    ...encM.header,
    runId: "vm_match_tamper_0001",
    appId: "wasm4/tamper-match",
    participants: [actor.id],
    consent: { privateArchive: true, publicGraph: true },
  };
  await h.runsPost("start", { header: mHdr }, { viewer: actor });
  const mFrames = await h.runsPost(`${mHdr.runId}/frames`, { frames: encM.frames }, { viewer: actor });
  assert.equal(mFrames.body.verified, true);

  // Tamper D1 system_id and cartridge_sha256
  h.d1.db
    .prepare("UPDATE runs_public SET system_id = 'nes', cartridge_sha256 = ? WHERE run_id = ?")
    .run("a".repeat(64), mHdr.runId);
  const tamperedMatchPost = await h.leaguePost(
    { scope: "wasm4/tamper-match" },
    {
      op: "record_match",
      boardId: "match:kda",
      cohort: mHdr.settingsHash,
      runId: mHdr.runId,
      outcome: "win",
      kills: 5,
      deaths: 0,
      assists: 0,
    },
    actor,
  );
  // Must NEVER promote tampered row to verified tier (either demoted to self_reported or rejected)!
  if (tamperedMatchPost.status === 200) {
    assert.equal(tamperedMatchPost.body.matchStats?.verificationTier, "self_reported");
  } else {
    assert.equal(tamperedMatchPost.status, 400);
  }

  // 5. Fix #13b: Forged unverified non-VM row in runs_public cannot match cohort=default even under trust=self_reported
  const now = Date.now();
  h.d1.db
    .prepare(`
      INSERT INTO runs_public(
        run_id, owner, app_id, app_version, build_sha256, mode_root,
        seed, settings_hash, started_at, ended_at, status, frame_count, total_bytes, ticks, rounds,
        offline, next_tick_assisted, settings_changed, restarted, trust, replayed, score, metric,
        final_state_hash, header_json, updated_at, board_id, sort_direction, verification_tier, system_id, cartridge_sha256
      ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
    `)
    .run(
      "forged_unverified_vm_01",
      actor.id,
      "driftline",
      "1",
      "c".repeat(64),
      "player",
      "0",
      "custom_settings_hash_xyz",
      now - 1000,
      now,
      "ended",
      10,
      100,
      10,
      1,
      0,
      0,
      0,
      0,
      "self_reported",
      0,
      9999,
      "points",
      "d".repeat(64),
      JSON.stringify({ settings: { vmReplaySchema: "id.vm-replay/v1" } }),
      now,
      "main",
      "desc",
      "self_reported",
      "zzt",
      "e".repeat(64),
    );
  invalidateLeagueCache(h.leagueStorage);
  const forgedSelfLb = await h.leagueGet({
    scope: "driftline",
    cohort: "default",
    trust: "self_reported",
    includeSelfReported: "1",
  });
  assert.equal(forgedSelfLb.status, 200);
  assert.equal((forgedSelfLb.body.rows ?? []).length, 0);
  assert.equal((forgedSelfLb.body.selfReportedRows ?? []).length, 0);
});

// ===========================================================================
// 7. Iteration 3 Hardening Regressions (All 4 Surgical Fixes)
// ===========================================================================

function buildWasm4CountdownFinishGuest({ boardId = 1 } = {}) {
  const leb = (n) => {
    const out = [];
    let v = n >>> 0;
    do {
      let b = v & 0x7f;
      v >>>= 7;
      if (v !== 0) b |= 0x80;
      out.push(b);
    } while (v !== 0);
    return out;
  };
  const sleb = (n) => {
    const out = [];
    let v = n | 0;
    let more = true;
    while (more) {
      let b = v & 0x7f;
      v >>= 7;
      if ((v === 0 && (b & 0x40) === 0) || (v === -1 && (b & 0x40) !== 0)) {
        more = false;
      } else {
        b |= 0x80;
      }
      out.push(b);
    }
    return out;
  };
  const str = (s) => {
    const b = [...utf8.encode(s)];
    return [...leb(b.length), ...b];
  };
  const sec = (id, payload) => [id, ...leb(payload.length), ...payload];

  const typeSec = sec(1, [2, 0x60, 7, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0, 0x60, 0, 0]);
  const importSec = sec(2, [
    2,
    ...str("env"),
    ...str("memory"),
    0x02,
    0x00,
    1,
    ...str("env"),
    ...str("id_telemetry_v1"),
    0x00,
    0,
  ]);
  const funcSec = sec(3, [1, 1]);
  const exportSec = sec(7, [1, ...str("update"), 0x00, 1]);
  // 1 local i32 (frame counter stored at memory[0x2000]); emits finish(boardId, 6000 - counter * 1000)
  const body = [
    1, 1, 0x7f, // 1 local of type i32
    0x41, ...sleb(0x2000),
    0x41, ...sleb(0x2000),
    0x28, 0x02, 0x00, // i32.load
    0x41, 0x01,
    0x6a, // i32.add
    0x22, 0x00, // local.tee 0
    0x36, 0x02, 0x00, // i32.store
    0x41, ...sleb(3), // kind = finish
    0x41, ...sleb(boardId),
    0x41, ...sleb(6000),
    0x20, 0x00, // local.get 0
    0x41, ...sleb(1000),
    0x6c, // i32.mul
    0x6b, // i32.sub -> 5000 (1f), 4000 (2f), 3000 (3f)
    0x41, 0x00, // valueHi
    0x41, 0x00, // aux1
    0x41, 0x00, // aux2
    0x41, 0x00, // flags
    0x10, 0x00, // call id_telemetry_v1
    0x0b,
  ];
  const codeSec = sec(10, [1, ...leb(body.length), ...body]);
  return new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, ...typeSec, ...importSec, ...funcSec, ...exportSec, ...codeSec]);
}

test("7.1 — Fix 1: validateDelegatedContainerResult enforces full request-to-receipt binding (C1/C2/C3/C5/C6, mode, abi, settingsHash)", async (t) => {
  const h = await createTestHarness(t);
  const alice = makeActor(31);
  const bob = makeActor(32);

  // Score telemetry guest (score = 777 on boardId 0 -> main)
  const scoreRom = buildWasm4TelemetryGuest({ kind: 0, boardId: 0, value: 777 });
  const scoreRomSha = sha256HexSync(scoreRom);
  const recordScore = (frameCount, appId, runId, playerId, { offline = false } = {}) => {
    const raw = createWasm4Adapter({ enableTelemetry: true });
    const wrap = createRecordedAdapter(raw, {
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartridgeSha256: scoreRomSha,
      enableTelemetry: true,
      keyframeInterval: 1,
    });
    try {
      assert.equal(wrap.load(scoreRom).ok, true);
      for (let i = 0; i < frameCount; i++) wrap.runFrame();
      const enc = encodeVmReplayToRunFrames(wrap.getReplayRecording(), { appId, modeRoot: "system" });
      return {
        header: {
          ...enc.header,
          runId,
          appId,
          participants: [playerId],
          offline,
        },
        frames: enc.frames,
      };
    } finally {
      wrap.dispose?.();
    }
  };

  const runA = recordScore(2, "wasm4-game-a", "vm_container_run_a_001", alice.id);
  const runB = recordScore(3, "wasm4-game-b", "vm_container_run_b_002", bob.id);

  // Mint genuine Ed25519 receipt for Run A
  const validA = await verifyVmRun({
    env: h.env,
    header: runA.header,
    frames: runA.frames,
    romBytes: scoreRom,
    owner: alice.id,
  });
  assert.equal(validA.ok, true, JSON.stringify(validA));
  assert.equal(validA.score, 777);

  // C1: Cross-run / cross-player / cross-appId / cross-evidence swap (Run A receipt returned for Run B) -> invalid_container_receipt
  const c1 = await verifyVmRun({
    env: h.env,
    header: runB.header,
    frames: runB.frames,
    romBytes: scoreRom,
    owner: bob.id,
    allowDynamicWasm: false,
    hostBackend: async () => validA,
  });
  assert.equal(c1.ok, false);
  assert.equal(c1.status, "invalid_container_receipt");
  assert.equal(c1.receipt, null);

  // C1b: Same cartridge & app & frames, but different owner (playerId swap) -> invalid_container_receipt
  const c1Player = await verifyVmRun({
    env: h.env,
    header: runA.header,
    frames: runA.frames,
    romBytes: scoreRom,
    owner: bob.id,
    allowDynamicWasm: false,
    hostBackend: async () => validA,
  });
  assert.equal(c1Player.ok, false);
  assert.equal(c1Player.status, "invalid_container_receipt");
  assert.equal(c1Player.receipt, null);

  // C2: Cross-board swap (caller requests boardId: "track:1", container returns genuinely signed receipt for same run with boardId: "track:2") -> board_mismatch
  const finishTrack2Rom = buildWasm4TelemetryGuest({ kind: 3, boardId: 2, value: 42150 });
  const aT2 = createWasm4Adapter({ enableTelemetry: true });
  const wT2 = createRecordedAdapter(aT2, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256HexSync(finishTrack2Rom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let recT2;
  try {
    assert.equal(wT2.load(finishTrack2Rom).ok, true);
    wT2.runFrame();
    recT2 = wT2.getReplayRecording();
  } finally {
    wT2.dispose?.();
  }
  const c2 = await verifyVmRun({
    env: h.env,
    recording: recT2,
    romBytes: finishTrack2Rom,
    owner: alice.id,
    boardId: "track:1",
    allowDynamicWasm: false,
    hostBackend: async (args) => verifyVmRun({ ...args, boardId: "track:2", allowDynamicWasm: true }),
  });
  assert.equal(c2.ok, false);
  assert.equal(c2.status, "board_mismatch");
  assert.equal(c2.receipt, null);

  // C3: Explicit enableTelemetry: false MUST reject delegated verified_host_abi / id.vm-telemetry/v1 receipt
  const c3 = await verifyVmRun({
    env: h.env,
    header: runA.header,
    frames: runA.frames,
    romBytes: scoreRom,
    owner: alice.id,
    enableTelemetry: false,
    allowDynamicWasm: false,
    hostBackend: async () => validA,
  });
  assert.equal(c3.ok, false);
  assert.equal(c3.status, "invalid_container_receipt");
  assert.equal(c3.receipt, null);

  // C5: Forged unsigned delegated.boards MUST NEVER pass through; boards derived strictly from signed receipt
  const c5 = await verifyVmRun({
    env: h.env,
    header: runA.header,
    frames: runA.frames,
    romBytes: scoreRom,
    owner: alice.id,
    allowDynamicWasm: false,
    hostBackend: async () => ({
      ...validA,
      boards: [{ boardId: "main", label: "Forged", kind: "score", metric: "points", sort: "desc", value: 999999, eligible: true }],
    }),
  });
  assert.equal(c5.ok, true, JSON.stringify(c5));
  assert.equal(c5.score, 777);
  assert.equal(c5.boards.length, 1);
  assert.equal(c5.boards[0].value, 777);
  assert.equal(c5.boards[0].boardId, "main");
  assert.equal(c5.boards[0].kind, "verified");

  // C6: header.offline: true MUST NEVER be cleared by delegated.offline: false,
  // AND trust remains "verified" (matching local verifyVmRun & Roc score-verifier) so verified offline container runs rank on the default leaderboard!
  const runOffline = recordScore(2, "wasm4-game-off", "vm_container_off_0001", alice.id, { offline: true });
  const validOffline = await verifyVmRun({
    env: h.env,
    header: runOffline.header,
    frames: runOffline.frames,
    romBytes: scoreRom,
    owner: alice.id,
  });
  assert.equal(validOffline.ok, true);
  assert.equal(validOffline.offline, true);
  assert.equal(validOffline.trust, "verified");
  const c6 = await verifyVmRun({
    env: h.env,
    header: runOffline.header,
    frames: runOffline.frames,
    romBytes: scoreRom,
    owner: alice.id,
    allowDynamicWasm: false,
    hostBackend: async () => ({ ...validOffline, offline: false, trust: "verified" }),
  });
  assert.equal(c6.ok, true, JSON.stringify(c6));
  assert.equal(c6.offline, true);
  assert.equal(c6.trust, "verified");

  // End-to-end parity: offline container-delegated WASM-4 run ranks identically to local offline run on GET /try/league/api
  const offScope = "wasm4/offline-parity";
  await h.packages.put(`cartridges/sha256/${scoreRomSha}`, scoreRom);
  await h.packages.put(
    `cartridges/meta/${offScope}.json`,
    JSON.stringify({ systemId: "wasm4", cartridgeSha256: scoreRomSha }),
  );
  const aliceOffRun = recordScore(2, offScope, "vm_off_local_alice_01", alice.id, { offline: true });
  const bobOffRun = recordScore(2, offScope, "vm_off_cont_bob_0002", bob.id, { offline: true });
  const aliceOffHdr = { ...aliceOffRun.header, consent: { privateArchive: true, publicGraph: true } };
  const bobOffHdr = { ...bobOffRun.header, consent: { privateArchive: true, publicGraph: true } };

  assert.equal((await h.runsPost("start", { header: aliceOffHdr }, { viewer: alice })).status, 200);
  const aliceOffFrames = await h.runsPost(`${aliceOffHdr.runId}/frames`, { frames: aliceOffRun.frames }, { viewer: alice });
  assert.equal(aliceOffFrames.status, 200, JSON.stringify(aliceOffFrames.body));
  assert.equal(aliceOffFrames.body.verified, true);

  assert.equal((await h.runsPost("start", { header: bobOffHdr }, { viewer: bob })).status, 200);
  const bobOffFrames = await h.runsPost(
    `${bobOffHdr.runId}/frames`,
    { frames: bobOffRun.frames },
    {
      viewer: bob,
      verifyContext: {
        allowDynamicWasm: false,
        hostBackend: async (args) => verifyVmRun({ ...args, allowDynamicWasm: true }),
      },
    },
  );
  assert.equal(bobOffFrames.status, 200, JSON.stringify(bobOffFrames.body));
  assert.equal(bobOffFrames.body.verified, true);

  invalidateLeagueCache(h.leagueStorage);
  const offLb = await h.leagueGet({ scope: offScope, boardId: "main", cohort: "default" });
  assert.equal(offLb.status, 200, JSON.stringify(offLb.body));
  const offRows = offLb.body.rows ?? [];
  assert.equal(offRows.length, 2, `Expected both local & container offline runs on default board, got ${JSON.stringify(offRows)}`);
  const aliceRow = offRows.find((r) => r.playerId === alice.id);
  const bobRow = offRows.find((r) => r.playerId === bob.id);
  assert.ok(aliceRow, "Local offline run must rank on default verified board");
  assert.ok(bobRow, "Container-delegated offline run must rank identically on default verified board");
  assert.equal(aliceRow.trust, "verified");
  assert.equal(aliceRow.recordedOffline, true);
  assert.equal(aliceRow.score, 777);
  assert.equal(bobRow.trust, "verified");
  assert.equal(bobRow.recordedOffline, true);
  assert.equal(bobRow.score, 777);

  // Bad mode ("live") and bad abi ("id.roc-web-wasm/v1") rejected even with valid Ed25519 signature
  const mintCustomReceipt = async (overrides) => {
    const { signature: _sig, resultId: _rid, ...baseClaims } = validA.receipt;
    const claims = { ...baseClaims, ...overrides };
    const resultId = sha256HexSync(canonicalRunJson(claims));
    const signed = { ...claims, resultId };
    const signature = await h.env.signRunReceipt(canonicalRunJson(signed));
    return { ...validA, receipt: { ...signed, signature }, resultId };
  };
  const badModeRes = await verifyVmRun({
    env: h.env,
    header: runA.header,
    frames: runA.frames,
    romBytes: scoreRom,
    owner: alice.id,
    allowDynamicWasm: false,
    hostBackend: async () => mintCustomReceipt({ mode: "live" }),
  });
  assert.equal(badModeRes.ok, false);
  assert.equal(badModeRes.status, "invalid_container_receipt");
  assert.equal(badModeRes.receipt, null);

  const badAbiRes = await verifyVmRun({
    env: h.env,
    header: runA.header,
    frames: runA.frames,
    romBytes: scoreRom,
    owner: alice.id,
    allowDynamicWasm: false,
    hostBackend: async () => mintCustomReceipt({ abi: "id.roc-web-wasm/v1" }),
  });
  assert.equal(badAbiRes.ok, false);
  assert.equal(badAbiRes.status, "invalid_container_receipt");
  assert.equal(badAbiRes.receipt, null);

  const badSettingsHashRes = await verifyVmRun({
    env: h.env,
    header: runA.header,
    frames: runA.frames,
    romBytes: scoreRom,
    owner: alice.id,
    allowDynamicWasm: false,
    hostBackend: async () => mintCustomReceipt({ settingsHash: "f".repeat(64) }),
  });
  assert.equal(badSettingsHashRes.ok, false);
  assert.equal(badSettingsHashRes.status, "invalid_container_receipt");
  assert.equal(badSettingsHashRes.receipt, null);
});

test("7.2 — Fix 2: Verified ASC time-trial VM board (track:1) ranks ascending, deduplicates fastest time, and rejects D1 sort_direction tamper", async (t) => {
  const h = await createTestHarness(t);
  const p1 = makeActor(41);
  const p2 = makeActor(42);
  const scope = "wasm4/racer-x";

  const racerRom = buildWasm4CountdownFinishGuest({ boardId: 1 });
  const racerSha = sha256HexSync(racerRom);
  await h.packages.put(`cartridges/sha256/${racerSha}`, racerRom);
  await h.packages.put(
    `cartridges/meta/${scope}.json`,
    JSON.stringify([{ systemId: "wasm4", cartridgeSha256: racerSha }]),
  );

  const submitRacerRun = async (actor, runId, frameCount) => {
    const raw = createWasm4Adapter({ enableTelemetry: true });
    const wrap = createRecordedAdapter(raw, {
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartridgeSha256: racerSha,
      enableTelemetry: true,
      keyframeInterval: 1,
    });
    let enc;
    try {
      assert.equal(wrap.load(racerRom).ok, true);
      for (let i = 0; i < frameCount; i++) wrap.runFrame();
      enc = encodeVmReplayToRunFrames(wrap.getReplayRecording(), {
        appId: scope,
        modeRoot: "system",
        boardId: "track:1",
      });
    } finally {
      wrap.dispose?.();
    }
    const header = {
      ...enc.header,
      runId,
      appId: scope,
      participants: [actor.id],
      consent: { privateArchive: true, publicGraph: true },
    };
    const s = await h.runsPost("start", { header }, { viewer: actor });
    assert.equal(s.status, 200);
    const f = await h.runsPost(`${runId}/frames`, { frames: enc.frames }, { viewer: actor });
    assert.equal(f.status, 200, JSON.stringify(f.body));
    assert.equal(f.body.verified, true);
    assert.equal(f.body.boardId, "track:1");
    assert.equal(f.body.sortDirection, "asc");
    return f.body;
  };

  // Player 1 submits 5000ms (1 frame) then 3000ms (3 frames); Player 2 submits 4000ms (2 frames)
  const p1Slow = await submitRacerRun(p1, "vm_racer_p1_5000ms_01", 1);
  assert.equal(p1Slow.score, 5000);
  const p1Fast = await submitRacerRun(p1, "vm_racer_p1_3000ms_02", 3);
  assert.equal(p1Fast.score, 3000);
  const p2Mid = await submitRacerRun(p2, "vm_racer_p2_4000ms_03", 2);
  assert.equal(p2Mid.score, 4000);

  // GET /try/league/api?scope=wasm4/racer-x&boardId=track:1&cohort=default
  // MUST resolve boardSpec.direction === "asc", dedupe P1 to 3000ms (#1), and rank P2 at 4000ms (#2)!
  invalidateLeagueCache(h.leagueStorage);
  const lb = await h.leagueGet({ scope, boardId: "track:1", cohort: "default" });
  assert.equal(lb.status, 200, JSON.stringify(lb.body));
  assert.equal(lb.body.boardSpec?.direction, "asc");
  const rows = lb.body.rows ?? [];
  assert.equal(rows.length, 2, `Expected 2 deduplicated players, got ${JSON.stringify(rows)}`);
  assert.equal(rows[0].rank, 1);
  assert.equal(rows[0].playerId, p1.id);
  assert.equal(rows[0].score, 3000);
  assert.equal(rows[0].runId, "vm_racer_p1_3000ms_02");
  assert.equal(rows[1].rank, 2);
  assert.equal(rows[1].playerId, p2.id);
  assert.equal(rows[1].score, 4000);
  assert.equal(rows[1].runId, "vm_racer_p2_4000ms_03");

  // Post-hijack: unprivileged Option 4 submit_self_reported MUST NOT invert verified ASC track:1!
  const p3 = makeActor(43);
  const hijackDesc = await h.leaguePost(
    { scope },
    { op: "submit_self_reported", boardId: "track:1", score: 1, sortDirection: "desc" },
    p3,
  );
  assert.equal(hijackDesc.status, 400, `Expected 400 rejecting conflicting sortDirection on verified ASC board, got ${JSON.stringify(hijackDesc)}`);

  const hijackOmit = await h.leaguePost(
    { scope },
    { op: "submit_self_reported", boardId: "track:1", score: 1 },
    p3,
  );
  assert.equal(hijackOmit.status, 200, JSON.stringify(hijackOmit));
  invalidateLeagueCache(h.leagueStorage);
  const lbAfterPostHijack = await h.leagueGet({ scope, boardId: "track:1", cohort: "default" });
  assert.equal(lbAfterPostHijack.status, 200);
  assert.equal(lbAfterPostHijack.body.boardSpec?.direction, "asc");
  assert.equal((lbAfterPostHijack.body.rows ?? []).length, 2);
  assert.equal(lbAfterPostHijack.body.rows[0].playerId, p1.id);
  assert.equal(lbAfterPostHijack.body.rows[0].score, 3000);
  assert.equal(lbAfterPostHijack.body.rows[1].playerId, p2.id);
  assert.equal(lbAfterPostHijack.body.rows[1].score, 4000);

  // Pre-squat: submit_self_reported on track:2 BEFORE any verified runs exist MUST NOT flip subsequent verified ASC runs!
  const squatPost = await h.leaguePost(
    { scope },
    { op: "submit_self_reported", boardId: "track:2", score: 1 },
    p3,
  );
  assert.equal(squatPost.status, 200, JSON.stringify(squatPost));

  const racer2Rom = buildWasm4CountdownFinishGuest({ boardId: 2 });
  const racer2Sha = sha256HexSync(racer2Rom);
  await h.packages.put(`cartridges/sha256/${racer2Sha}`, racer2Rom);
  await h.packages.put(
    `cartridges/meta/${scope}.json`,
    JSON.stringify([
      { systemId: "wasm4", cartridgeSha256: racerSha },
      { systemId: "wasm4", cartridgeSha256: racer2Sha },
    ]),
  );
  const submitTrack2Run = async (actor, runId, frameCount) => {
    const raw = createWasm4Adapter({ enableTelemetry: true });
    const wrap = createRecordedAdapter(raw, {
      systemId: "wasm4",
      profileId: "wasm4-v1",
      cartridgeSha256: racer2Sha,
      enableTelemetry: true,
      keyframeInterval: 1,
    });
    let enc;
    try {
      assert.equal(wrap.load(racer2Rom).ok, true);
      for (let i = 0; i < frameCount; i++) wrap.runFrame();
      enc = encodeVmReplayToRunFrames(wrap.getReplayRecording(), {
        appId: scope,
        modeRoot: "system",
        boardId: "track:2",
      });
    } finally {
      wrap.dispose?.();
    }
    const header = {
      ...enc.header,
      runId,
      appId: scope,
      participants: [actor.id],
      consent: { privateArchive: true, publicGraph: true },
    };
    assert.equal((await h.runsPost("start", { header }, { viewer: actor })).status, 200);
    const f = await h.runsPost(`${runId}/frames`, { frames: enc.frames }, { viewer: actor });
    assert.equal(f.status, 200, JSON.stringify(f.body));
    assert.equal(f.body.verified, true);
    assert.equal(f.body.boardId, "track:2");
    assert.equal(f.body.sortDirection, "asc");
    return f.body;
  };
  await submitTrack2Run(p1, "vm_racer2_p1_5000ms_01", 1);
  await submitTrack2Run(p1, "vm_racer2_p1_3000ms_02", 3);
  await submitTrack2Run(p2, "vm_racer2_p2_4000ms_03", 2);

  invalidateLeagueCache(h.leagueStorage);
  const lbTrack2 = await h.leagueGet({ scope, boardId: "track:2", cohort: "default" });
  assert.equal(lbTrack2.status, 200, JSON.stringify(lbTrack2.body));
  assert.equal(lbTrack2.body.boardSpec?.direction, "asc");
  const rowsTrack2 = lbTrack2.body.rows ?? [];
  assert.equal(rowsTrack2.length, 2, `Expected 2 verified players on pre-squatted track:2, got ${JSON.stringify(rowsTrack2)}`);
  assert.equal(rowsTrack2[0].rank, 1);
  assert.equal(rowsTrack2[0].playerId, p1.id);
  assert.equal(rowsTrack2[0].score, 3000);
  assert.equal(rowsTrack2[1].rank, 2);
  assert.equal(rowsTrack2[1].playerId, p2.id);
  assert.equal(rowsTrack2[1].score, 4000);

  // Subsequent conflicting sortDirection: "desc" on track:2 is also rejected now that verified ASC runs exist
  const track2Conflict = await h.leaguePost(
    { scope },
    { op: "submit_self_reported", boardId: "track:2", score: 2, sortDirection: "desc" },
    p3,
  );
  assert.equal(track2Conflict.status, 400);

  // Oldest D1 row tamper: tampering the OLDEST verified row (vm_racer_p1_5000ms_01) MUST NOT flip boardSpec.direction!
  // resolveVerifiedD1BoardDirection MUST skip the tampered oldest row (rejected by officialProof) and resolve 'asc' from remaining verified rows!
  h.d1.db
    .prepare("UPDATE runs_public SET sort_direction = 'desc' WHERE run_id = ?")
    .run("vm_racer_p1_5000ms_01");
  invalidateLeagueCache(h.leagueStorage);
  const lbAfterOldestTamper = await h.leagueGet({ scope, boardId: "track:1", cohort: "default" });
  assert.equal(lbAfterOldestTamper.status, 200);
  assert.equal(lbAfterOldestTamper.body.boardSpec?.direction, "asc");
  const rowsAfterOldestTamper = lbAfterOldestTamper.body.rows ?? [];
  assert.equal(rowsAfterOldestTamper.length, 2);
  assert.equal(rowsAfterOldestTamper[0].rank, 1);
  assert.equal(rowsAfterOldestTamper[0].playerId, p1.id);
  assert.equal(rowsAfterOldestTamper[0].score, 3000);
  assert.equal(rowsAfterOldestTamper[0].runId, "vm_racer_p1_3000ms_02");
  assert.equal(rowsAfterOldestTamper[1].rank, 2);
  assert.equal(rowsAfterOldestTamper[1].playerId, p2.id);
  assert.equal(rowsAfterOldestTamper[1].score, 4000);
  assert.equal(rowsAfterOldestTamper[1].runId, "vm_racer_p2_4000ms_03");

  // Restore oldest row, then tamper the second (fastest) row AFTER warming verifiedProofs LRU cache!
  // Cache MUST invalidate (PROOF_FIELDS includes sort_direction) and officialProof() MUST reject the tampered row!
  h.d1.db
    .prepare("UPDATE runs_public SET sort_direction = 'asc' WHERE run_id = ?")
    .run("vm_racer_p1_5000ms_01");
  h.d1.db
    .prepare("UPDATE runs_public SET sort_direction = 'desc' WHERE run_id = ?")
    .run("vm_racer_p1_3000ms_02");
  invalidateLeagueCache(h.leagueStorage);
  const lbAfterTamper = await h.leagueGet({ scope, boardId: "track:1", cohort: "default" });
  assert.equal(lbAfterTamper.status, 200);
  const rowsAfterTamper = lbAfterTamper.body.rows ?? [];
  assert.equal(lbAfterTamper.body.boardSpec?.direction, "asc");
  assert.equal(rowsAfterTamper.length, 2);
  assert.equal(rowsAfterTamper[0].rank, 1);
  assert.equal(rowsAfterTamper[0].playerId, p2.id);
  assert.equal(rowsAfterTamper[0].score, 4000);
  assert.equal(rowsAfterTamper[1].rank, 2);
  assert.equal(rowsAfterTamper[1].playerId, p1.id);
  assert.equal(rowsAfterTamper[1].score, 5000);
  assert.equal(rowsAfterTamper[1].runId, "vm_racer_p1_5000ms_01");

  // Also verify verifyRunOwnershipForSubmission (record_match) selects sort_direction and rejects tampered sort_direction!
  const matchRom = buildWasm4TelemetryGuest({ kind: 4, boardId: 0, value: 1, aux1: 4, aux2: 1 });
  const aM = createWasm4Adapter({ enableTelemetry: true });
  const wM = createRecordedAdapter(aM, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256HexSync(matchRom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let encM;
  try {
    assert.equal(wM.load(matchRom).ok, true);
    wM.runFrame();
    encM = encodeVmReplayToRunFrames(wM.getReplayRecording(), {
      appId: "wasm4/sort-tamper-match",
      modeRoot: "system",
      boardId: "match:kda",
    });
  } finally {
    wM.dispose?.();
  }
  const sortTamperMatchSha = sha256HexSync(matchRom);
  await h.packages.put(`cartridges/sha256/${sortTamperMatchSha}`, matchRom);
  await h.packages.put(
    "cartridges/meta/wasm4/sort-tamper-match.json",
    JSON.stringify({ systemId: "wasm4", cartridgeSha256: sortTamperMatchSha }),
  );
  const mHdr = {
    ...encM.header,
    runId: "vm_sort_tamper_match_01",
    appId: "wasm4/sort-tamper-match",
    participants: [p1.id],
    consent: { privateArchive: true, publicGraph: true },
  };
  await h.runsPost("start", { header: mHdr }, { viewer: p1 });
  const mf = await h.runsPost(`${mHdr.runId}/frames`, { frames: encM.frames }, { viewer: p1 });
  assert.equal(mf.body.verified, true);

  h.d1.db.prepare("UPDATE runs_public SET sort_direction = 'asc' WHERE run_id = ?").run(mHdr.runId);
  const matchPost = await h.leaguePost(
    { scope: "wasm4/sort-tamper-match" },
    {
      op: "record_match",
      boardId: "match:kda",
      cohort: mHdr.settingsHash,
      runId: mHdr.runId,
      outcome: "win",
      kills: 4,
      deaths: 0,
      assists: 0,
    },
    p1,
  );
  if (matchPost.status === 200) {
    assert.equal(matchPost.body.matchStats?.verificationTier, "self_reported");
  } else {
    assert.equal(matchPost.status, 400);
  }
});

test("7.3 — Fix 3: resolveVmCoreModule guards against prototype-chain lookups (toString/constructor/__proto__)", async () => {
  const zztCoreMod = loadCoreModule("zzt");

  for (const protoKey of ["toString", "constructor", "__proto__", "valueOf", "hasOwnProperty"]) {
    const bare = await resolveVmCoreModule(protoKey);
    assert.equal(bare.ok, false);
    assert.equal(bare.status, "unsupported_system", `Expected unsupported_system for bare '${protoKey}'`);

    const withOpt = await resolveVmCoreModule(protoKey, { vmCoreModules: { [protoKey]: zztCoreMod } });
    assert.equal(withOpt.ok, false);
    assert.equal(withOpt.status, "unsupported_system", `Expected unsupported_system for injected '${protoKey}'`);

    const withEnv = await resolveVmCoreModule(protoKey, { env: { VM_CORE_MODULES: { [protoKey]: zztCoreMod } } });
    assert.equal(withEnv.ok, false);
    assert.equal(withEnv.status, "unsupported_system", `Expected unsupported_system for env injected '${protoKey}'`);
  }

  // Inherited property on vmCoreModules / env.VM_CORE_MODULES must NOT be treated as an own injected module
  const inheritedModules = Object.create({ zzt: { notAWasmModule: true } });
  const validRes = await resolveVmCoreModule("zzt", { vmCoreModules: inheritedModules });
  assert.equal(validRes.ok, true);
  assert.equal(validRes.coreSha256, VM_CORE_SHA256_MAP.zzt);
});

test("7.4 — Fix 4: romBytes own-.slice() override cannot break copy isolation, and enableTelemetry forwards through verifyScore", async (t) => {
  const h = await createTestHarness(t);
  const { rom, encoded } = recordZztRun({ frames: 2 });

  // 1. Uint8Array with own overridden .slice() { return this } mutated synchronously immediately after calling verifyVmRun
  const evilRom = new Uint8Array(rom);
  Object.defineProperty(evilRom, "slice", {
    configurable: true,
    value() {
      return this;
    },
  });
  const pending = verifyVmRun({
    env: h.env,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: evilRom,
  });
  evilRom.fill(0x55);
  const res = await pending;
  assert.equal(res.ok, true, JSON.stringify(res));
  assert.equal(res.score, 10);

  // 2. Uint8Array with BOTH own .slice() override AND deceptive own .buffer getter still copies genuine internal slot bytes
  const evilRom2 = new Uint8Array(rom);
  Object.defineProperty(evilRom2, "slice", { value() { return this; } });
  Object.defineProperty(evilRom2, "buffer", { get() { return new ArrayBuffer(rom.byteLength); } });
  const pending2 = verifyVmRun({
    env: h.env,
    header: encoded.header,
    frames: encoded.frames,
    romBytes: evilRom2,
  });
  evilRom2.fill(0xaa);
  const res2 = await pending2;
  assert.equal(res2.ok, true, JSON.stringify(res2));
  assert.equal(res2.score, 10);

  // 3. enableTelemetry: false forwarding through verifyScore
  const scoreRom = buildWasm4TelemetryGuest({ kind: 0, boardId: 0, value: 888 });
  const rawW4 = createWasm4Adapter({ enableTelemetry: true });
  const wrapW4 = createRecordedAdapter(rawW4, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256HexSync(scoreRom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let encW4;
  try {
    assert.equal(wrapW4.load(scoreRom).ok, true);
    wrapW4.runFrame();
    encW4 = encodeVmReplayToRunFrames(wrapW4.getReplayRecording(), { appId: "wasm4-fwd-tel", modeRoot: "system" });
  } finally {
    wrapW4.dispose?.();
  }
  const forwardedRes = await verifyScore(
    { header: encW4.header, frames: encW4.frames },
    h.env,
    { romBytes: scoreRom, enableTelemetry: false },
  );
  assert.equal(forwardedRes.statusCode, 200);
  assert.equal(forwardedRes.result.ok, true);
  assert.equal(forwardedRes.result.verificationTier, "verified_replay");
  assert.equal(forwardedRes.result.score, null);
});

test("7.5 — M6 Phase 1: listAvailableBoardsForScope reconciles pre-squatted custom board direction and lists D1-only verified custom boards", async (t) => {
  const h = await createTestHarness(t);
  const squatter = makeActor(31);
  const runner1 = makeActor(32);
  const runner2 = makeActor(33);
  const scope = "wasm4/boards-reconcile-test";

  // 1. Unverified Option 4 squatter pre-squats custom board "track:2" in DO with direction "desc"
  const squatPost = await h.leaguePost(
    { scope },
    {
      op: "submit_self_reported",
      boardId: "track:2",
      sortDirection: "desc",
      score: 99999,
    },
    squatter,
  );
  assert.equal(squatPost.status, 200, JSON.stringify(squatPost.body));

  // 2. Verified Option 3 finish replay establishes "track:2" as ASC in D1 runs_public
  const track2Rom = buildWasm4TelemetryGuest({ kind: 3, boardId: 2, value: 12345 });
  const track2Sha = sha256HexSync(track2Rom);
  await h.packages.put(`cartridges/sha256/${track2Sha}`, track2Rom);
  await h.packages.put(
    `cartridges/meta/${scope}.json`,
    JSON.stringify([{ systemId: "wasm4", cartridgeSha256: track2Sha }]),
  );
  const a2 = createWasm4Adapter({ enableTelemetry: true });
  const w2 = createRecordedAdapter(a2, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256HexSync(track2Rom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let enc2;
  try {
    assert.equal(w2.load(track2Rom).ok, true);
    w2.runFrame();
    enc2 = encodeVmReplayToRunFrames(w2.getReplayRecording(), { appId: scope, modeRoot: "system", boardId: "track:2" });
  } finally {
    w2.dispose?.();
  }
  const hdr2 = {
    ...enc2.header,
    runId: "vm_boards_track2_0001",
    appId: scope,
    participants: [runner1.id],
    consent: { privateArchive: true, publicGraph: true },
  };
  await h.runsPost("start", { header: hdr2 }, { viewer: runner1 });
  const f2 = await h.runsPost(`${hdr2.runId}/frames`, { frames: enc2.frames }, { viewer: runner1 });
  assert.equal(f2.status, 200);
  assert.equal(f2.body.verified, true);
  assert.equal(f2.body.boardId, "track:2");
  assert.equal(f2.body.sortDirection, "asc");

  // 3. Verified Option 3 finish replay creates a D1-only custom board "track:3" (zero DO rows)
  const track3Rom = buildWasm4TelemetryGuest({ kind: 3, boardId: 3, value: 8765 });
  const track3Sha = sha256HexSync(track3Rom);
  await h.packages.put(`cartridges/sha256/${track3Sha}`, track3Rom);
  await h.packages.put(
    `cartridges/meta/${scope}.json`,
    JSON.stringify([
      { systemId: "wasm4", cartridgeSha256: track2Sha },
      { systemId: "wasm4", cartridgeSha256: track3Sha },
    ]),
  );
  const a3 = createWasm4Adapter({ enableTelemetry: true });
  const w3 = createRecordedAdapter(a3, {
    systemId: "wasm4",
    profileId: "wasm4-v1",
    cartridgeSha256: sha256HexSync(track3Rom),
    enableTelemetry: true,
    keyframeInterval: 1,
  });
  let enc3;
  try {
    assert.equal(w3.load(track3Rom).ok, true);
    w3.runFrame();
    enc3 = encodeVmReplayToRunFrames(w3.getReplayRecording(), { appId: scope, modeRoot: "system", boardId: "track:3" });
  } finally {
    w3.dispose?.();
  }
  const hdr3 = {
    ...enc3.header,
    runId: "vm_boards_track3_0001",
    appId: scope,
    participants: [runner2.id],
    consent: { privateArchive: true, publicGraph: true },
  };
  await h.runsPost("start", { header: hdr3 }, { viewer: runner2 });
  const f3 = await h.runsPost(`${hdr3.runId}/frames`, { frames: enc3.frames }, { viewer: runner2 });
  assert.equal(f3.status, 200);
  assert.equal(f3.body.verified, true);
  assert.equal(f3.body.boardId, "track:3");
  assert.equal(f3.body.sortDirection, "asc");

  // Query main board (so track:2 and track:3 are NOT activeBoardSpec): both must appear in boards[] with verified "asc"
  const mainGet = await h.leagueGet({ scope, boardId: "main" });
  assert.equal(mainGet.status, 200);
  const bTrack2 = mainGet.body.boards.find((b) => b.boardId === "track:2");
  const bTrack3 = mainGet.body.boards.find((b) => b.boardId === "track:3");
  assert.ok(bTrack2, `Expected pre-squatted track:2 in boards[], got ${JSON.stringify(mainGet.body.boards)}`);
  assert.equal(bTrack2.direction, "asc", "Verified D1 receipt must override pre-squatted DO desc direction in boards[]");
  assert.ok(bTrack3, `Expected D1-only verified track:3 in boards[], got ${JSON.stringify(mainGet.body.boards)}`);
  assert.equal(bTrack3.direction, "asc");

  // Query track:2 directly: boardSpec.direction and boards[] entry must agree ("asc")
  const track2Get = await h.leagueGet({ scope, boardId: "track:2" });
  assert.equal(track2Get.status, 200);
  assert.equal(track2Get.body.boardSpec.direction, "asc");
  assert.equal(track2Get.body.boards.find((b) => b.boardId === "track:2")?.direction, "asc");
});

test("7.6 — M6 Phase 1 Iter 4 security: verifyVmRun fails closed against CHIP-8 LoadHex ROM-swap, CHIP-8 RunFrame maxFrames bypass, ZZT/TIC-80 step bypass, and DOS excessive step budget bypass", async (t) => {
  const h = await createTestHarness(t);

  // Helper to construct a forged id.run/v1 (header, frames) bundle bypassing encodeVmReplayToRunFrames validation
  const makeForgedRunBundle = (rec, appId) => {
    const recSha = computeRecordingSha256(rec);
    const settings = {
      vmReplaySchema: VM_REPLAY_SCHEMA,
      vmReplayCodecVersion: 1,
      systemId: rec.systemId,
      profileId: rec.profileId,
      cartridgeId: rec.cartridgeId,
      cartridgeSha256: rec.cartridgeSha256,
      coreWasmSha256: null,
      enableTelemetry: false,
      totalFrames: rec.totalFrames,
      finalStateSha256: null,
      finalFbSha256: null,
      descriptorSha256: null,
      recordingSha256: recSha,
      boardId: "main",
    };
    const header = {
      format: "id.run/v1",
      runId: `vm-forged-${recSha.slice(0, 24)}`,
      appId,
      appVersion: "1",
      buildSha256: rec.cartridgeSha256,
      modeRoot: "system",
      seed: "0",
      settings,
      settingsHash: sha256HexSync(canonicalRunJson(settings)),
      startedAt: 0,
      participants: [{ seat: 1, playerId: "local" }],
      offline: false,
      consent: { privateArchive: true, publicGraph: true },
    };
    const frames = [];
    let seq = 1;
    frames.push({
      seq: seq++,
      kind: "start",
      dtMs: 0,
      nowMs: 0,
      seat: 0,
      offline: false,
      payload: {
        vmReplaySchema: VM_REPLAY_SCHEMA,
        systemId: rec.systemId,
        profileId: rec.profileId,
        cartridgeSha256: rec.cartridgeSha256,
        totalFrames: rec.totalFrames,
      },
    });
    for (const ev of rec.events) {
      const payload = { vmFrame: ev.frame, vmKind: ev.kind };
      if (ev.kind === "sendText") payload.text = ev.text;
      if (ev.kind === "step") payload.count = ev.count ?? 1;
      if (ev.kind === "keyDown") payload.key = ev.key;
      frames.push({
        seq: seq++,
        kind: "input",
        dtMs: 0,
        nowMs: 0,
        seat: 1,
        offline: false,
        payload,
      });
    }
    const dtMs = rec.totalFrames * 16;
    frames.push({
      seq: seq++,
      kind: "tick",
      mode: "play",
      dtMs,
      nowMs: dtMs,
      seat: 0,
      offline: false,
      payload: { vmFrames: rec.totalFrames, toFrame: rec.totalFrames },
    });
    frames.push({
      seq: seq++,
      kind: "end",
      dtMs: 0,
      nowMs: dtMs,
      seat: 0,
      offline: false,
      payload: {
        vmReplaySchema: VM_REPLAY_SCHEMA,
        totalFrames: rec.totalFrames,
        finalStateSha256: null,
        finalFbSha256: null,
        recordingSha256: recSha,
      },
    });
    return { header, frames, recording: { ...rec, recordingSha256: recSha } };
  };

  // 1. Forged CHIP-8 / Super-CHIP / XO-CHIP LoadHex ROM-swap attack must fail closed with disallowed_send_text & receipt: null
  for (const { systemId, romFile, cartId, loadHex } of [
    {
      systemId: "chip8",
      romFile: "chip8/beacon.ch8",
      cartId: "chip8/beacon",
      loadHex: JSON.stringify({ kind: "LoadHex", hex: "65ff1200" }),
    },
    {
      systemId: "superchip",
      romFile: "chip8/beacon-schip.sc8",
      cartId: "superchip/beacon-schip",
      loadHex: JSON.stringify({ kind: "LoadHex", hex: "64fe1200", profile: "superchip" }),
    },
    {
      systemId: "xochip",
      romFile: "chip8/beacon-xochip.xo8",
      cartId: "xochip/beacon-xochip",
      loadHex: JSON.stringify({ kind: "LoadHex", hex: "64fe1200", profile: "xochip" }),
    },
  ]) {
    const rom = loadFixture(romFile);
    const romSha = sha256HexSync(rom);
    const coreMod = loadCoreModule(systemId);
    const forgedRec = {
      schema: VM_REPLAY_SCHEMA,
      systemId,
      profileId: systemId,
      cartridgeId: cartId,
      cartridgeSha256: romSha,
      seed: 0,
      enableTelemetry: false,
      totalFrames: 1,
      events: [{ frame: 0, kind: "sendText", text: loadHex }],
      checkpoints: [],
    };
    const bundle = makeForgedRunBundle(forgedRec, `${systemId}-beacon`);

    const directRes = await verifyVmRun({
      env: h.env,
      recording: bundle.recording,
      romBytes: rom,
      vmCoreModules: { [systemId]: coreMod },
    });
    assert.equal(directRes.ok, false, `${systemId} LoadHex direct recording must fail closed`);
    assert.equal(directRes.status, "disallowed_send_text");
    assert.equal(directRes.receipt, null);

    const frameRes = await verifyVmRun({
      env: h.env,
      header: bundle.header,
      frames: bundle.frames,
      romBytes: rom,
      vmCoreModules: { [systemId]: coreMod },
    });
    assert.equal(frameRes.ok, false, `${systemId} LoadHex run frames must fail closed`);
    assert.equal(frameRes.status, "disallowed_send_text");
    assert.equal(frameRes.receipt, null);
  }

  // 2. Forged CHIP-8 RunFrame maxFrames: 1 bypass attack must fail closed with disallowed_send_text & receipt: null
  {
    const rom = loadFixture("chip8/beacon.ch8");
    const romSha = sha256HexSync(rom);
    const coreMod = loadCoreModule("chip8");
    const runFrameEvents = Array.from({ length: 50 }, () => ({
      frame: 0,
      kind: "sendText",
      text: JSON.stringify({ kind: "RunFrame", force: true }),
    }));
    const forgedRec = {
      schema: VM_REPLAY_SCHEMA,
      systemId: "chip8",
      profileId: "chip8",
      cartridgeId: "chip8/beacon",
      cartridgeSha256: romSha,
      seed: 0,
      enableTelemetry: false,
      totalFrames: 1,
      events: runFrameEvents,
      checkpoints: [],
    };
    const bundle = makeForgedRunBundle(forgedRec, "chip8-beacon");

    const directRes = await verifyVmRun({
      env: h.env,
      recording: bundle.recording,
      romBytes: rom,
      maxFrames: 1,
      vmCoreModules: { chip8: coreMod },
    });
    assert.equal(directRes.ok, false);
    assert.equal(directRes.status, "disallowed_send_text");
    assert.equal(directRes.receipt, null);

    const frameRes = await verifyVmRun({
      env: h.env,
      header: bundle.header,
      frames: bundle.frames,
      romBytes: rom,
      maxFrames: 1,
      vmCoreModules: { chip8: coreMod },
    });
    assert.equal(frameRes.ok, false);
    assert.equal(frameRes.status, "disallowed_send_text");
    assert.equal(frameRes.receipt, null);
  }

  // 3. Forged ZZT & TIC-80 ev.kind === "step" maxFrames bypass attacks must fail closed with unsupported_step_event & receipt: null
  for (const { systemId, romFile, cartId, events } of [
    {
      systemId: "zzt",
      romFile: "zzt/beacon_hall.zzt",
      cartId: "zzt/beacon-hall",
      events: [{ frame: 0, kind: "step", count: 500 }],
    },
    {
      systemId: "tic80",
      romFile: "tic80/beacon.tic",
      cartId: "tic80/beacon",
      events: [
        { frame: 0, kind: "keyDown", key: "z" },
        { frame: 0, kind: "step", count: 50 },
      ],
    },
  ]) {
    const rom = loadFixture(romFile);
    const romSha = sha256HexSync(rom);
    const coreMod = loadCoreModule(systemId);
    const forgedRec = {
      schema: VM_REPLAY_SCHEMA,
      systemId,
      profileId: systemId,
      cartridgeId: cartId,
      cartridgeSha256: romSha,
      seed: 0,
      enableTelemetry: false,
      totalFrames: 1,
      events,
      checkpoints: [],
    };
    const bundle = makeForgedRunBundle(forgedRec, `${systemId}-beacon`);

    const directRes = await verifyVmRun({
      env: h.env,
      recording: bundle.recording,
      romBytes: rom,
      maxFrames: 1,
      vmCoreModules: { [systemId]: coreMod },
    });
    assert.equal(directRes.ok, false, `${systemId} forged step direct recording must fail closed`);
    assert.equal(directRes.status, "unsupported_step_event");
    assert.equal(directRes.receipt, null);

    const frameRes = await verifyVmRun({
      env: h.env,
      header: bundle.header,
      frames: bundle.frames,
      romBytes: rom,
      maxFrames: 1,
      vmCoreModules: { [systemId]: coreMod },
    });
    assert.equal(frameRes.ok, false, `${systemId} forged step run frames must fail closed`);
    assert.equal(frameRes.status, "unsupported_step_event");
    assert.equal(frameRes.receipt, null);
  }

  // 4. Forged DOS excessive ev.kind === "step" budget-bypass attack under maxFrames: 1 must fail closed with step_budget_exceeded & receipt: null
  {
    const rom = loadFixture("dos/homebrew.com");
    const romSha = sha256HexSync(rom);
    const coreMod = loadCoreModule("dos");
    const forgedRec = {
      schema: VM_REPLAY_SCHEMA,
      systemId: "dos",
      profileId: "dos",
      cartridgeId: "dos/homebrew",
      cartridgeSha256: romSha,
      seed: 0,
      enableTelemetry: false,
      totalFrames: 1,
      events: [
        { frame: 0, kind: "step", count: 10_000 },
        { frame: 0, kind: "step", count: 10_000 },
      ],
      checkpoints: [],
    };
    const bundle = makeForgedRunBundle(forgedRec, "dos-homebrew");

    const directRes = await verifyVmRun({
      env: h.env,
      recording: bundle.recording,
      romBytes: rom,
      maxFrames: 1,
      vmCoreModules: { dos: coreMod },
    });
    assert.equal(directRes.ok, false, "DOS excessive step direct recording must fail closed");
    assert.equal(directRes.status, "step_budget_exceeded");
    assert.equal(directRes.receipt, null);

    const frameRes = await verifyVmRun({
      env: h.env,
      header: bundle.header,
      frames: bundle.frames,
      romBytes: rom,
      maxFrames: 1,
      vmCoreModules: { dos: coreMod },
    });
    assert.equal(frameRes.ok, false, "DOS excessive step run frames must fail closed");
    assert.equal(frameRes.status, "step_budget_exceeded");
    assert.equal(frameRes.receipt, null);
  }
});

test("7.7 — M6 Phase 1 Iter 5 security: verifyVmRun fails closed on CHIP-8 parser-differential sendText payloads and zmachine/glulx turn-executing sendText maxFrames bypasses (direct & id.run/v1)", async (t) => {
  const h = await createTestHarness(t);

  const makeForgedRunBundle = (rec, appId) => {
    const recSha = computeRecordingSha256(rec);
    const settings = {
      vmReplaySchema: VM_REPLAY_SCHEMA,
      vmReplayCodecVersion: 1,
      systemId: rec.systemId,
      profileId: rec.profileId,
      cartridgeId: rec.cartridgeId,
      cartridgeSha256: rec.cartridgeSha256,
      coreWasmSha256: null,
      enableTelemetry: false,
      totalFrames: rec.totalFrames,
      finalStateSha256: null,
      finalFbSha256: null,
      descriptorSha256: null,
      recordingSha256: recSha,
      boardId: "main",
    };
    const header = {
      format: "id.run/v1",
      runId: `vm-forged-i5-${recSha.slice(0, 20)}`,
      appId,
      appVersion: "1",
      buildSha256: rec.cartridgeSha256,
      modeRoot: "system",
      seed: "0",
      settings,
      settingsHash: sha256HexSync(canonicalRunJson(settings)),
      startedAt: 0,
      participants: [{ seat: 1, playerId: "local" }],
      offline: false,
      consent: { privateArchive: true, publicGraph: true },
    };
    const frames = [];
    let seq = 1;
    frames.push({
      seq: seq++,
      kind: "start",
      dtMs: 0,
      nowMs: 0,
      seat: 0,
      offline: false,
      payload: {
        vmReplaySchema: VM_REPLAY_SCHEMA,
        systemId: rec.systemId,
        profileId: rec.profileId,
        cartridgeSha256: rec.cartridgeSha256,
        totalFrames: rec.totalFrames,
      },
    });
    for (const ev of rec.events) {
      const payload = { vmFrame: ev.frame, vmKind: ev.kind };
      if (ev.kind === "sendText") payload.text = ev.text;
      frames.push({
        seq: seq++,
        kind: "input",
        dtMs: 0,
        nowMs: 0,
        seat: 1,
        offline: false,
        payload,
      });
    }
    const dtMs = rec.totalFrames * 16;
    frames.push({
      seq: seq++,
      kind: "tick",
      mode: "play",
      dtMs,
      nowMs: dtMs,
      seat: 0,
      offline: false,
      payload: { vmFrames: rec.totalFrames, toFrame: rec.totalFrames },
    });
    frames.push({
      seq: seq++,
      kind: "end",
      dtMs: 0,
      nowMs: dtMs,
      seat: 0,
      offline: false,
      payload: {
        vmReplaySchema: VM_REPLAY_SCHEMA,
        totalFrames: rec.totalFrames,
        finalStateSha256: null,
        finalFbSha256: null,
        recordingSha256: recSha,
      },
    });
    return { header, frames, recording: { ...rec, recordingSha256: recSha } };
  };

  // 1. CHIP-8 duplicate-key / unicode-escape / non-canonical lexeme parser-differential payloads fail closed with disallowed_send_text & receipt: null
  {
    const rom = loadFixture("chip8/beacon.ch8");
    const romSha = sha256HexSync(rom);
    const coreMod = loadCoreModule("chip8");
    const payloads = [
      '{"kind":"Challenge","kind":"KeyDown","key":5}',
      '{"kind":"RunFrame","kind":"KeyDown","key":5}',
      '{"kind":"KeyDown","key":0,"key":5}',
      '{"kind":"KeyDown","key":-0}',
      '{"kind":"KeyDown","key":" 5 "}',
      '{"\\u006bind":"Reset","kind":"KeyDown","key":5}',
    ];
    for (const payload of payloads) {
      const forgedRec = {
        schema: VM_REPLAY_SCHEMA,
        systemId: "chip8",
        profileId: "chip8",
        cartridgeId: "chip8/beacon",
        cartridgeSha256: romSha,
        seed: 0,
        enableTelemetry: false,
        totalFrames: 1,
        events: [{ frame: 0, kind: "sendText", text: payload }],
        checkpoints: [],
      };
      const bundle = makeForgedRunBundle(forgedRec, "chip8-beacon");

      const directRes = await verifyVmRun({
        env: h.env,
        recording: bundle.recording,
        romBytes: rom,
        vmCoreModules: { chip8: coreMod },
      });
      assert.equal(directRes.ok, false, `CHIP-8 parser-diff direct recording must fail closed: ${payload}`);
      assert.equal(directRes.status, "disallowed_send_text");
      assert.equal(directRes.receipt, null);

      const frameRes = await verifyVmRun({
        env: h.env,
        header: bundle.header,
        frames: bundle.frames,
        romBytes: rom,
        vmCoreModules: { chip8: coreMod },
      });
      assert.equal(frameRes.ok, false, `CHIP-8 parser-diff run frames must fail closed: ${payload}`);
      assert.equal(frameRes.status, "disallowed_send_text");
      assert.equal(frameRes.receipt, null);
    }
  }

  // 2. zmachine & glulx 500x turn-executing sendText packed into totalFrames: 1 under maxFrames: 1 must fail closed with budget_exceeded & receipt: null
  for (const { systemId, romFile, cartId } of [
    { systemId: "zmachine", romFile: "zmachine/beacon.z3", cartId: "zmachine/beacon" },
    { systemId: "glulx", romFile: "glulx/beacon.ulx", cartId: "glulx/beacon" },
  ]) {
    const rom = loadFixture(romFile);
    const romSha = sha256HexSync(rom);
    const coreMod = loadCoreModule(systemId);
    const events = [
      { frame: 0, kind: "sendText", text: "take" },
      { frame: 0, kind: "sendText", text: "go" },
      ...Array.from({ length: 498 }, () => ({ frame: 0, kind: "sendText", text: "look" })),
    ];
    const forgedRec = {
      schema: VM_REPLAY_SCHEMA,
      systemId,
      profileId: systemId,
      cartridgeId: cartId,
      cartridgeSha256: romSha,
      seed: 0,
      enableTelemetry: false,
      totalFrames: 1,
      events,
      checkpoints: [],
    };
    const bundle = makeForgedRunBundle(forgedRec, `${systemId}-beacon`);

    const directRes = await verifyVmRun({
      env: h.env,
      recording: bundle.recording,
      romBytes: rom,
      maxFrames: 1,
      vmCoreModules: { [systemId]: coreMod },
    });
    assert.equal(directRes.ok, false, `${systemId} 500x sendText direct recording must fail closed under maxFrames:1`);
    assert.equal(directRes.status, "budget_exceeded");
    assert.equal(directRes.receipt, null);

    const frameRes = await verifyVmRun({
      env: h.env,
      header: bundle.header,
      frames: bundle.frames,
      romBytes: rom,
      maxFrames: 1,
      vmCoreModules: { [systemId]: coreMod },
    });
    assert.equal(frameRes.ok, false, `${systemId} 500x sendText run frames must fail closed under maxFrames:1`);
    assert.equal(frameRes.status, "budget_exceeded");
    assert.equal(frameRes.receipt, null);
  }
});

test("7.8 — M6 Phase 1 Iter 6 security & regressions: ZZT 5-turn sendText passes verifyVmRun at maxFrames:5 with valid Ed25519 receipt, and DOS step(10,000) fails closed with replay_wall_timeout & receipt:null", async (t) => {
  const h = await createTestHarness(t);
  const keyInfo = await h.env.runKey();

  // 1. Real zzt/beacon_hall 5-turn sendText("north") + runFrame() under maxFrames: 5 passes verifyVmRun (direct & id.run/v1) with real Ed25519 receipt
  {
    const zztRom = loadFixture("zzt/beacon_hall.zzt");
    const zztSha = sha256HexSync(zztRom);
    const zztMod = loadCoreModule("zzt");

    const recSend = createRecordedAdapter(createZztAdapter({ coreWasmModule: zztMod }), {
      systemId: "zzt",
      profileId: "zzt",
      cartridgeId: "zzt/beacon_hall",
      cartridgeSha256: zztSha,
      maxFrames: 5,
      keyframeInterval: 1,
    });
    assert.equal(recSend.load(zztRom).ok, true);
    for (let i = 0; i < 5; i++) {
      assert.equal(recSend.sendText("north").ok, true);
      recSend.runFrame();
    }
    const zztSendRec = recSend.getReplayRecording();
    assert.equal(zztSendRec.totalFrames, 5);
    assert.equal(zztSendRec.truncated, false);

    const directRes = await verifyVmRun({
      env: h.env,
      recording: zztSendRec,
      romBytes: zztRom,
      maxFrames: 5,
      vmCoreModules: { zzt: zztMod },
    });
    assert.equal(directRes.ok, true, `ZZT 5-turn sendText direct verifyVmRun failed: ${directRes.status}: ${directRes.reason}`);
    assert.equal(directRes.status, "verified");
    assert.ok(directRes.receipt, "expected Ed25519 receipt for ZZT 5-turn sendText direct run");
    assert.equal(await verifyPeerReceipt(directRes.receipt, keyInfo.publicKey, canonicalRunJson), true);

    const encoded = encodeVmReplayToRunFrames(zztSendRec, { appId: "zzt-beacon-hall", modeRoot: "system" });
    const frameRes = await verifyVmRun({
      env: h.env,
      header: encoded.header,
      frames: encoded.frames,
      romBytes: zztRom,
      maxFrames: 5,
      vmCoreModules: { zzt: zztMod },
    });
    assert.equal(frameRes.ok, true, `ZZT 5-turn sendText id.run/v1 verifyVmRun failed: ${frameRes.status}: ${frameRes.reason}`);
    assert.equal(frameRes.status, "verified");
    assert.ok(frameRes.receipt, "expected Ed25519 receipt for ZZT 5-turn sendText id.run/v1 run");
    assert.equal(await verifyPeerReceipt(frameRes.receipt, keyInfo.publicKey, canonicalRunJson), true);
  }

  // 2. DOS step(10,000) under verifyVmRun({ maxFrames: 1 }) fails closed quickly with status: "replay_wall_timeout" & receipt: null
  // Note: verifyVmRun invokes replayVmRecording with its default 15,000ms maxWallMs; a scoped virtual clock (+2,000ms/call)
  // deterministically triggers the inner step-loop deadline after executing real DOS instructions without sleeping 15s.
  {
    const dosRom = loadFixture("dos/homebrew.com");
    const dosSha = sha256HexSync(dosRom);
    const dosMod = loadCoreModule("dos");

    const rawRec = {
      schema: VM_REPLAY_SCHEMA,
      systemId: "dos",
      profileId: "dos",
      cartridgeId: "dos/homebrew",
      cartridgeSha256: dosSha,
      seed: 0,
      enableTelemetry: false,
      totalFrames: 1,
      events: [{ frame: 0, kind: "step", count: 10_000 }],
      checkpoints: [],
    };
    const recSha = computeRecordingSha256(rawRec);
    const rec = { ...rawRec, recordingSha256: recSha };
    const encoded = encodeVmReplayToRunFrames(rec, { appId: "dos-homebrew", modeRoot: "system" });

    const runWithSteppedClock = async (fn) => {
      const origNow = performance.now.bind(performance);
      let tick = 1000;
      performance.now = () => {
        tick += 2000;
        return tick;
      };
      try {
        return await fn();
      } finally {
        performance.now = origNow;
      }
    };

    const tDirect = Date.now();
    const directRes = await runWithSteppedClock(() =>
      verifyVmRun({
        env: h.env,
        recording: rec,
        romBytes: dosRom,
        maxFrames: 1,
        maxWallMs: 5,
        vmCoreModules: { dos: dosMod },
      }),
    );
    assert.equal(directRes.ok, false, "DOS step(10,000) direct verifyVmRun must fail closed on wall timeout");
    assert.equal(directRes.status, "replay_wall_timeout");
    assert.equal(directRes.receipt, null);
    assert.ok(Date.now() - tDirect < 1000, `expected quick wall-timeout abort, took ${Date.now() - tDirect}ms`);

    const tFrame = Date.now();
    const frameRes = await runWithSteppedClock(() =>
      verifyVmRun({
        env: h.env,
        header: encoded.header,
        frames: encoded.frames,
        romBytes: dosRom,
        maxFrames: 1,
        maxWallMs: 5,
        vmCoreModules: { dos: dosMod },
      }),
    );
    assert.equal(frameRes.ok, false, "DOS step(10,000) id.run/v1 verifyVmRun must fail closed on wall timeout");
    assert.equal(frameRes.status, "replay_wall_timeout");
    assert.equal(frameRes.receipt, null);
    assert.ok(Date.now() - tFrame < 1000, `expected quick wall-timeout abort, took ${Date.now() - tFrame}ms`);
  }
});

test("8.1 — R8 M4: VM_CORE_SHA256_MAP matches all 23/23 on-disk Zig WASM cores and resolvePinnedRomBytes reads & verifies GRAPH_BLOBS uploaded run ROMs", async (t) => {
  const systems = Object.keys(VM_CORE_SYSTEM_MAP).sort();
  assert.equal(systems.length, 23);
  for (const sysId of systems) {
    const absPath = resolve(explorerRoot, "src", VM_CORE_SYSTEM_MAP[sysId]);
    const actualSha = sha256HexSync(new Uint8Array(readFileSync(absPath)));
    assert.equal(
      VM_CORE_SHA256_MAP[sysId],
      actualSha,
      `VM_CORE_SHA256_MAP[${sysId}] must match on-disk ${VM_CORE_SYSTEM_MAP[sysId]}`,
    );
  }

  // Verify GRAPH_BLOBS uploaded run ROM resolution + SHA-256 tamper rejection on read
  const rom = new Uint8Array([0x12, 0x00, 0x00, 0x00]);
  const romSha = sha256HexSync(rom);
  const raw = createChip8Adapter({ profileId: "chip8", coreWasmModule: loadCoreModule("chip8") });
  t.after(() => raw.eject?.());
  const recorded = createRecordedAdapter(raw, {
    systemId: "chip8",
    profileId: "chip8",
    cartridgeSha256: romSha,
    keyframeInterval: 1,
  });
  assert.equal(recorded.load(rom).ok, true);
  recorded.runFrame();
  recorded.runFrame();
  const owner = makeActor(88).id;
  const runId = "vm_graph_blobs_rom_01";
  const scope = `chip8-sha256-${romSha}`;
  const encoded = encodeVmReplayToRunFrames(recorded.getReplayRecording(), { appId: scope });
  const header = { ...encoded.header, runId, appId: scope, participants: [owner] };

  const h = await createTestHarness(t);
  const blobKey = `runs/v1/${owner}/${runId}/rom/${romSha}`;

  // Tampered blob in GRAPH_BLOBS must fail closed (ignored on read -> missing_rom_bytes)
  await h.env.GRAPH_BLOBS.put(blobKey, new Uint8Array([0xff, 0xff, 0xff, 0xff]));
  const tamperedRes = await verifyVmRun({
    env: h.env,
    header,
    frames: encoded.frames,
    owner,
  });
  assert.equal(tamperedRes.ok, false);
  assert.equal(tamperedRes.status, "missing_rom_bytes");

  // Valid SHA-matched blob in GRAPH_BLOBS verifies and mints Ed25519 receipt without romBase64
  await h.env.GRAPH_BLOBS.put(blobKey, rom);
  const validRes = await verifyVmRun({
    env: h.env,
    header,
    frames: encoded.frames,
    owner,
  });
  assert.equal(validRes.ok, true, JSON.stringify(validRes));
  assert.equal(validRes.verified, true);
  assert.ok(validRes.receipt);
});
