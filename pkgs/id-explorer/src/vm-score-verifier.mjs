// Server-side deterministic VM replay verifier & Ed25519 receipt minter (F9).
// Verifies all 25 cartridge-machine VMs:
// - 23 Zig-backed zero-import WASM cores via precompiled WebAssembly.Module
//   (env.VM_CORE_MODULES in workerd, or lazy node:fs/promises fallback in Node)
// - 2 native guest-WASM consoles (wasm4, microw8) in Node/Container runtime, or
//   structured `requires_container_verifier` in restricted workerd.
// NEVER imports `src/realms-release.ts`, `*.wasm`, or static `node:*` modules so
// `esbuild` bundling of `src/public.ts` stays 100% portable and zero-error.
import { canonicalRunJson, sha256HexSync } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { matchesRunIssuer } from "../player/club/score-proof.mjs";
import {
  VM_REPLAY_DEFAULT_MAX_FRAMES,
  VM_REPLAY_MAX_FRAMES_CAP,
  VM_REPLAY_SCHEMA,
  decodeRunFramesToVmReplay,
  replayVmRecording,
  validateVmReplayRecording,
} from "../platforms/vm-replay.mjs";
import {
  findWatchDescriptor,
  listWatchDescriptors,
  resolveWatchDescriptor,
  validateWatchDescriptor,
} from "../platforms/vm-watch.mjs";
import {
  DEFAULT_BOARD_ID,
  KNOWN_VM_SYSTEM_IDS,
  getBoardSpec,
  isPoolExcludedScope,
  isValidAppScope,
  isValidBoardId,
} from "./board-specs.mjs";
import { isPoolExcluded as isBasePoolApp } from "./pool-id.mjs";
import packagedApps from "./packaged.json" with { type: "json" };
import vendoredCartridgesIndex from "./vendored-cartridges.json" with { type: "json" };

const SHA256_RE = /^[0-9a-f]{64}$/;
const ED25519_SIG_RE = /^[0-9a-f]{128}$/;
const MAX_ROM_BYTES = 16 * 1024 * 1024;
const FORBIDDEN_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const KNOWN_VM_SYSTEM_SET = new Set(KNOWN_VM_SYSTEM_IDS);
function normalizeNativeAppIdKey(rawId) {
  if (typeof rawId !== "string") return "";
  return rawId.trim().toLowerCase().replace(/_/g, "-");
}

const NATIVE_NON_CARTRIDGE_APPS = new Set(
  (Array.isArray(packagedApps) ? packagedApps : [])
    .filter((a) => a && typeof a.id === "string" && a.id.length > 0 && a.kind !== "cartridge")
    .map((a) => normalizeNativeAppIdKey(a.id))
    .filter((id) => id.length > 0),
);

const KNOWN_VM_SYSTEM_IDS_LONGEST_FIRST = Object.freeze(
  [...KNOWN_VM_SYSTEM_IDS].sort((a, b) => b.length - a.length),
);

function sanitizeCartridgeAppIdKey(rawId) {
  if (typeof rawId !== "string") return "";
  return rawId
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 80);
}

function addAuthoritativeEntry(map, key, entry) {
  if (typeof key !== "string" || key.length === 0) return;
  let list = map.get(key);
  if (!list) {
    list = [];
    map.set(key, list);
  }
  const alreadyPresent = list.some(
    (e) => e.systemId === entry.systemId && e.cartridgeSha256 === entry.cartridgeSha256,
  );
  if (!alreadyPresent) {
    list.push(entry);
  }
}

function matchesAuthoritativeEntry(authList, systemId, romSha) {
  return Array.isArray(authList) && authList.some((e) => e.systemId === systemId && e.cartridgeSha256 === romSha);
}

let authoritativeCartridgeCache = null;

function getAuthoritativeCartridgeRegistry() {
  if (authoritativeCartridgeCache) return authoritativeCartridgeCache;
  const map = new Map();
  const vendored = Array.isArray(vendoredCartridgesIndex?.cartridges) ? vendoredCartridgesIndex.cartridges : [];
  for (const c of vendored) {
    if (
      c &&
      typeof c.cartridgeId === "string" &&
      c.cartridgeId.length > 0 &&
      typeof c.systemId === "string" &&
      KNOWN_VM_SYSTEM_SET.has(c.systemId) &&
      typeof c.sha256 === "string" &&
      SHA256_RE.test(c.sha256.toLowerCase())
    ) {
      const entry = Object.freeze({
        id: c.cartridgeId,
        systemId: c.systemId,
        cartridgeSha256: c.sha256.toLowerCase(),
        source: "vendored",
      });
      addAuthoritativeEntry(map, c.cartridgeId, entry);
      const sanitized = sanitizeCartridgeAppIdKey(c.cartridgeId);
      if (sanitized && sanitized !== c.cartridgeId) {
        addAuthoritativeEntry(map, sanitized, entry);
      }
    }
  }
  for (const d of listWatchDescriptors()) {
    if (
      d &&
      typeof d.systemId === "string" &&
      KNOWN_VM_SYSTEM_SET.has(d.systemId) &&
      typeof d.cartridgeSha256 === "string" &&
      SHA256_RE.test(d.cartridgeSha256.toLowerCase())
    ) {
      const sha = d.cartridgeSha256.toLowerCase();
      for (const key of [d.cartridgeId, d.descriptorId]) {
        if (typeof key === "string" && key.length > 0) {
          const entry = Object.freeze({
            id: key,
            systemId: d.systemId,
            cartridgeSha256: sha,
            source: "ram-watch",
          });
          addAuthoritativeEntry(map, key, entry);
          const sanitized = sanitizeCartridgeAppIdKey(key);
          if (sanitized && sanitized !== key) {
            addAuthoritativeEntry(map, sanitized, entry);
          }
        }
      }
    }
  }
  const containerVariantSuffixRe = /-(?:wasm|uw8|smc|sfc|z3|z5|ulx|gblorb)$/;
  for (const d of listWatchDescriptors()) {
    if (
      d &&
      typeof d.systemId === "string" &&
      KNOWN_VM_SYSTEM_SET.has(d.systemId) &&
      typeof d.cartridgeSha256 === "string" &&
      SHA256_RE.test(d.cartridgeSha256.toLowerCase())
    ) {
      const sha = d.cartridgeSha256.toLowerCase();
      for (const key of [d.cartridgeId, d.descriptorId]) {
        if (typeof key === "string" && containerVariantSuffixRe.test(key)) {
          const baseKey = key.replace(containerVariantSuffixRe, "");
          const existingBase = map.get(baseKey);
          if (existingBase && existingBase.some((e) => e.source === "ram-watch" && e.systemId === d.systemId)) {
            const variantEntry = Object.freeze({
              id: key,
              systemId: d.systemId,
              cartridgeSha256: sha,
              source: "ram-watch",
            });
            addAuthoritativeEntry(map, baseKey, variantEntry);
            const sanitizedBase = sanitizeCartridgeAppIdKey(baseKey);
            if (sanitizedBase && sanitizedBase !== baseKey) {
              addAuthoritativeEntry(map, sanitizedBase, variantEntry);
            }
          }
        }
      }
    }
  }
  for (const [key, list] of map.entries()) {
    map.set(key, Object.freeze(list));
  }
  authoritativeCartridgeCache = map;
  return map;
}

function extractExplicitVmSystemPrefix(id) {
  if (typeof id !== "string" || id.length === 0) return null;
  const lower = id.trim().toLowerCase();
  const hyphenated = lower.replace(/_/g, "-");
  if (KNOWN_VM_SYSTEM_SET.has(lower)) return lower;
  if (KNOWN_VM_SYSTEM_SET.has(hyphenated)) return hyphenated;
  for (const sys of KNOWN_VM_SYSTEM_IDS_LONGEST_FIRST) {
    const sysUnder = sys.replace(/-/g, "_");
    if (
      lower.startsWith(`${sys}/`) ||
      lower.startsWith(`${sys}-`) ||
      lower.startsWith(`${sys}_`) ||
      (sysUnder !== sys &&
        (lower.startsWith(`${sysUnder}/`) ||
          lower.startsWith(`${sysUnder}-`) ||
          lower.startsWith(`${sysUnder}_`)))
    ) {
      return sys;
    }
  }
  return null;
}

function normalizeResolvedAuthoritativeEntry(id, raw, source) {
  if (
    raw &&
    typeof raw.systemId === "string" &&
    KNOWN_VM_SYSTEM_SET.has(raw.systemId) &&
    typeof raw.cartridgeSha256 === "string" &&
    SHA256_RE.test(raw.cartridgeSha256.toLowerCase())
  ) {
    return Object.freeze({
      id: typeof raw.id === "string" && raw.id.length > 0 ? raw.id : id,
      systemId: raw.systemId,
      cartridgeSha256: raw.cartridgeSha256.toLowerCase(),
      source,
    });
  }
  return null;
}

async function lookupAuthoritativeCartridgesById(id, env) {
  if (typeof id !== "string" || id.length === 0) return null;
  const registry = getAuthoritativeCartridgeRegistry();
  const staticEntries = registry.get(id);
  if (staticEntries && staticEntries.length > 0) return staticEntries;
  const sanitizedId = sanitizeCartridgeAppIdKey(id);
  if (sanitizedId && sanitizedId !== id) {
    const sanitizedEntries = registry.get(sanitizedId);
    if (sanitizedEntries && sanitizedEntries.length > 0) return sanitizedEntries;
  }

  if (typeof env?.resolveAuthoritativeCartridge === "function") {
    try {
      const res = await env.resolveAuthoritativeCartridge({ id });
      const rawItems = Array.isArray(res) ? res : res ? [res] : [];
      const normalized = [];
      for (const item of rawItems) {
        const entry = normalizeResolvedAuthoritativeEntry(id, item, "env");
        if (entry) normalized.push(entry);
      }
      if (normalized.length > 0) return Object.freeze(normalized);
    } catch {
      // fall through
    }
  }

  if (env?.PACKAGES && typeof env.PACKAGES.get === "function") {
    const candidateKeys = [];
    if (!id.includes("..") && !id.startsWith("/")) candidateKeys.push(id);
    if (sanitizedId && sanitizedId !== id && !sanitizedId.includes("..") && !sanitizedId.startsWith("/")) {
      candidateKeys.push(sanitizedId);
    }
    for (const metaId of candidateKeys) {
      try {
        const obj = await env.PACKAGES.get(`cartridges/meta/${metaId}.json`);
        if (!obj) continue;
        const text = typeof obj.text === "function"
          ? await obj.text()
          : typeof obj.arrayBuffer === "function"
            ? new TextDecoder("utf-8", { fatal: true }).decode(await obj.arrayBuffer())
            : null;
        if (text && text.length <= 65536) {
          const parsed = JSON.parse(text);
          const rawItems = Array.isArray(parsed)
            ? parsed.slice(0, 32)
            : isPlainObj(parsed)
              ? [parsed]
              : [];
          const normalized = [];
          for (const item of rawItems) {
            if (!isPlainObj(item) || hasForbiddenKeys(item)) continue;
            const entry = normalizeResolvedAuthoritativeEntry(metaId, item, "packages-meta");
            if (entry) normalized.push(entry);
          }
          if (normalized.length > 0) return Object.freeze(normalized);
        }
      } catch {
        // fall through
      }
    }
  }

  return null;
}

// Canonical 16 keys permitted by M1's `decodeRunFramesToVmReplay`.
const CANONICAL_RUN_HEADER_KEYS = new Set([
  "format",
  "runId",
  "appId",
  "appVersion",
  "buildSha256",
  "modeRoot",
  "worldId",
  "cabinetId",
  "instanceId",
  "seed",
  "settings",
  "settingsHash",
  "startedAt",
  "participants",
  "offline",
  "consent",
]);

// M2 additive top-level header keys that must agree with `header.settings` before stripping.
const ADDITIVE_HEADER_KEYS = ["boardId", "sortDirection", "systemId", "cartridgeSha256"];

// Minimal valid 8-byte WebAssembly module header used to probe dynamic compilation support.
const MINIMAL_WASM_MODULE_BYTES = Uint8Array.of(0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00);

export const GUEST_WASM_SYSTEMS = Object.freeze(["wasm4", "microw8"]);
const GUEST_WASM_SYSTEM_SET = new Set(GUEST_WASM_SYSTEMS);

// Relative paths from `pkgs/id-explorer/src/` to all 20 zero-import Zig WASM cores (23 VMs).
export const VM_CORE_SYSTEM_MAP = Object.freeze({
  chip8: "../platforms/fixtures/chip8/core/chip8_core.wasm",
  superchip: "../platforms/fixtures/chip8/core/chip8_core.wasm",
  xochip: "../platforms/fixtures/chip8/core/chip8_core.wasm",
  dos: "../platforms/fixtures/dos/core/dos_core.wasm",
  gb: "../platforms/fixtures/gb/core/gb_core.wasm",
  gbc: "../platforms/fixtures/gb/core/gb_core.wasm",
  gba: "../platforms/fixtures/gba/core/gba_core.wasm",
  genesis: "../platforms/fixtures/genesis/core/genesis_core.wasm",
  glulx: "../platforms/fixtures/glulx/core/glulx_core.wasm",
  liko12: "../platforms/fixtures/liko12/core/liko12_core.wasm",
  "lowres-nx": "../platforms/fixtures/lowres-nx/core/lowres_nx_core.wasm",
  "makecode-arcade": "../platforms/fixtures/makecode-arcade/core/makecode_arcade_core.wasm",
  n64: "../platforms/fixtures/n64/core/n64_core.wasm",
  nes: "../platforms/fixtures/nes/core/nes_core.wasm",
  pico8: "../platforms/fixtures/pico8/core/pico8_core.wasm",
  psx: "../platforms/fixtures/psx/core/psx_core.wasm",
  pyxel: "../platforms/fixtures/pyxel/core/pyxel_core.wasm",
  snes: "../platforms/fixtures/snes/core/snes_core.wasm",
  tic80: "../platforms/fixtures/tic80/core/tic80_core.wasm",
  uxn: "../platforms/fixtures/uxn/core/uxn_core.wasm",
  vircon32: "../platforms/fixtures/vircon32/core/vircon32_core.wasm",
  zmachine: "../platforms/fixtures/zmachine/core/zmachine_core.wasm",
  zzt: "../platforms/fixtures/zzt/core/zzt_core.wasm",
});

// Pinned canonical SHA-256 digests for all 20 zero-import Zig WASM cores (23 Zig-backed VMs).
export const VM_CORE_SHA256_MAP = Object.freeze({
  chip8: "7e80e24a837aa246f8468f908899f03aef897fa6bbd92874d5f893335796c110",
  superchip: "7e80e24a837aa246f8468f908899f03aef897fa6bbd92874d5f893335796c110",
  xochip: "7e80e24a837aa246f8468f908899f03aef897fa6bbd92874d5f893335796c110",
  dos: "3ce00c16b4e49d84b80e5edba2a101bdd2e4ceb11f34d4fb94bf61568ff7d9e4",
  gb: "6c9266ba38f6f610cbe1791af2ba4888c2915e4a4e938bb2dd6f9357d9e2a16d",
  gbc: "6c9266ba38f6f610cbe1791af2ba4888c2915e4a4e938bb2dd6f9357d9e2a16d",
  gba: "008e1651cbe76ad4bb2fbd98fe4970187bbbeae331e0f7f557ddd8b827603485",
  genesis: "5c0660131caa7e3aef0cd5764cbe4809e1a3e46ad7cd4595cea617de4022219c",
  glulx: "ae4490e08ec0bbc8a6421c90e89c4e7920b17632f3ef051053e69e98e34c7db4",
  liko12: "49b50e6befc227262dc11a0c9eb5535efd795e8a28d8793337742a918fe9844b",
  "lowres-nx": "98879ecef3f3f8d8c319058ad7bd6cda8beb939d5c92c28605e56c60af4c7096",
  "makecode-arcade": "f80582e91e210a4e3ead5b49a1e9ac0bb57be90f2aa2487e01037c798c9c2330",
  n64: "305e513092c09cc847fc9656987644cecb66435d45f099f694fdd15181b0384a",
  nes: "dc973dff4e19e0e6b243fb44f2e73019b041e78f3245e35ed5ebe355a124d3c6",
  pico8: "1937cbfbc4d69a2852f90ab45691ce652b0d25913b83acc6bac1576448af60da",
  psx: "3694120de19df7d780f6fca2fa3fb717c6db2a10bdb7dffeb485a916c18d9127",
  pyxel: "5636ea753206aebd5f0c3e50ff14ed5b4657f3a561fe2aa3179067a3858d1d7e",
  snes: "8435207b4bb78b877f2f3bd6949886c4281c4b251ce75a0d8daf551f3a4177f0",
  tic80: "80aae10c768eb141b8841a4501b721495cd0e67d595f5d39ce8de9c73340c237",
  uxn: "252aacf7ce3af8b91f59b6c4c532dc7fdf0921c80c6e08c5d4ac780429a3b775",
  vircon32: "83bfad1a82434f80c76d2948b8bba19e827bd6b0e1b4aa37033371f6c834179e",
  zmachine: "0cea482563a268267b3ab7299050a657421fbb1ccc771eaf22dc18d3551d5fd2",
  zzt: "25a8cc576099d7a717b492ecb40c682bac5e25de8b401e9461d9b77c7ea67133",
});

const ALLOWED_VM_VERIFICATION_TIERS = new Set(["verified_replay", "verified_ram_watch", "verified_host_abi"]);
const ALLOWED_VM_ABIS = new Set(["id.vm-replay/v1", "id.vm-watch/v1", "id.vm-telemetry/v1"]);

const TYPED_ARRAY_PROTO = Object.getPrototypeOf(Uint8Array.prototype);
const GET_TYPED_ARRAY_BUFFER = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "buffer")?.get;
const GET_TYPED_ARRAY_BYTE_OFFSET = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "byteOffset")?.get;
const GET_TYPED_ARRAY_BYTE_LENGTH = Object.getOwnPropertyDescriptor(TYPED_ARRAY_PROTO, "byteLength")?.get;
const GET_DATAVIEW_BUFFER = Object.getOwnPropertyDescriptor(DataView.prototype, "buffer")?.get;
const GET_DATAVIEW_BYTE_OFFSET = Object.getOwnPropertyDescriptor(DataView.prototype, "byteOffset")?.get;
const GET_DATAVIEW_BYTE_LENGTH = Object.getOwnPropertyDescriptor(DataView.prototype, "byteLength")?.get;
const GET_ARRAYBUFFER_BYTE_LENGTH = Object.getOwnPropertyDescriptor(ArrayBuffer.prototype, "byteLength")?.get;

// Static-string lazy loaders covering all 25 VMs across 22 adapter files.
// Lazy imports prevent top-level `new URL(..., import.meta.url)` execution on Worker boot
// while keeping every adapter statically bundlable by esbuild/wrangler.
const ADAPTER_LOADERS = Object.freeze({
  chip8: () => import("../platforms/adapters/chip8.mjs"),
  superchip: () => import("../platforms/adapters/chip8.mjs"),
  xochip: () => import("../platforms/adapters/chip8.mjs"),
  dos: () => import("../platforms/adapters/dos.mjs"),
  gb: () => import("../platforms/adapters/gb.mjs"),
  gbc: () => import("../platforms/adapters/gb.mjs"),
  gba: () => import("../platforms/adapters/gba.mjs"),
  genesis: () => import("../platforms/adapters/genesis.mjs"),
  glulx: () => import("../platforms/adapters/glulx.mjs"),
  liko12: () => import("../platforms/adapters/liko12.mjs"),
  "lowres-nx": () => import("../platforms/adapters/lowres-nx.mjs"),
  "makecode-arcade": () => import("../platforms/adapters/makecode-arcade.mjs"),
  microw8: () => import("../platforms/adapters/microw8.mjs"),
  n64: () => import("../platforms/adapters/n64.mjs"),
  nes: () => import("../platforms/adapters/nes.mjs"),
  pico8: () => import("../platforms/adapters/pico8.mjs"),
  psx: () => import("../platforms/adapters/psx.mjs"),
  pyxel: () => import("../platforms/adapters/pyxel.mjs"),
  snes: () => import("../platforms/adapters/snes.mjs"),
  tic80: () => import("../platforms/adapters/tic80.mjs"),
  uxn: () => import("../platforms/adapters/uxn.mjs"),
  vircon32: () => import("../platforms/adapters/vircon32.mjs"),
  wasm4: () => import("../platforms/adapters/wasm4.mjs"),
  zmachine: () => import("../platforms/adapters/zmachine.mjs"),
  zzt: () => import("../platforms/adapters/zzt.mjs"),
});

// Module-scoped cache for Node fs fallback compiled Zig cores (keyed by relative core path).
const nodeCompiledCoreCache = new Map();

const isPlainObj = (value) =>
  value !== null &&
  typeof value === "object" &&
  !Array.isArray(value) &&
  (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null);

function hasForbiddenKeys(obj) {
  if (!isPlainObj(obj)) return false;
  for (const key of Object.getOwnPropertyNames(obj)) {
    if (FORBIDDEN_KEYS.has(key)) return true;
  }
  return false;
}

// Single-read TOCTOU-safe deep plain-JSON snapshot.
// Rejects accessor properties (get/set), symbol keys, forbidden prototype keys,
// non-plain objects, circular references, and excessive depth/node counts.
function snapshotPlainValue(value, { maxDepth = 32, maxNodes = 2_000_000 } = {}) {
  let nodes = 0;
  const active = new Set();

  function walk(val, depth) {
    nodes += 1;
    if (nodes > maxNodes) {
      throw new Error("Input exceeds maximum structural node budget.");
    }
    if (val === null || val === undefined) return val;
    const t = typeof val;
    if (t === "boolean" || t === "string" || t === "number") return val;
    if (t !== "object") {
      throw new Error(`Disallowed non-JSON value type '${t}'.`);
    }
    if (depth > maxDepth) {
      throw new Error("Input exceeds maximum nesting depth.");
    }
    if (active.has(val)) {
      throw new Error("Circular reference detected in input.");
    }
    if (Object.getOwnPropertySymbols(val).length > 0) {
      throw new Error("Symbol keys are not allowed in input.");
    }

    if (Array.isArray(val)) {
      const len = val.length;
      const ownNames = Object.getOwnPropertyNames(val);
      if (ownNames.length !== len + 1) {
        throw new Error("Array must be dense with no extra own properties.");
      }
      active.add(val);
      const out = new Array(len);
      for (let i = 0; i < len; i++) {
        const key = String(i);
        const desc = Object.getOwnPropertyDescriptor(val, key);
        if (!desc || desc.get !== undefined || desc.set !== undefined || !("value" in desc)) {
          active.delete(val);
          throw new Error(`Disallowed accessor or sparse element at array index ${i}.`);
        }
        out[i] = walk(desc.value, depth + 1);
      }
      active.delete(val);
      return out;
    }

    const proto = Object.getPrototypeOf(val);
    if (proto !== Object.prototype && proto !== null) {
      throw new Error("Input contains a non-plain object.");
    }
    active.add(val);
    const out = {};
    for (const key of Object.getOwnPropertyNames(val)) {
      if (FORBIDDEN_KEYS.has(key)) {
        active.delete(val);
        throw new Error(`Forbidden key '${key}' in input.`);
      }
      const desc = Object.getOwnPropertyDescriptor(val, key);
      if (!desc || desc.get !== undefined || desc.set !== undefined || !("value" in desc)) {
        active.delete(val);
        throw new Error(`Disallowed accessor property '${key}' in input.`);
      }
      Object.defineProperty(out, key, {
        value: walk(desc.value, depth + 1),
        enumerable: true,
        writable: true,
        configurable: true,
      });
    }
    active.delete(val);
    return out;
  }

  try {
    return { ok: true, value: walk(value, 0) };
  } catch (err) {
    return {
      ok: false,
      reason: err instanceof Error ? err.message : "Input failed plain-JSON snapshot validation.",
    };
  }
}

function isPoolApp(id) {
  if (typeof id !== "string" || !id) return false;
  return isBasePoolApp(id) || isPoolExcludedScope(id);
}

function failResult(status, reason, extra = {}) {
  return {
    ok: false,
    verified: false,
    replayed: extra.replayed ?? false,
    status,
    reason,
    receipt: null,
    ...extra,
  };
}

// Creates a genuinely fresh owned Uint8Array copy via intrinsic slot getters,
// immune to untrusted own `.slice()`, `.buffer`, `.byteOffset`, `.byteLength`, or Symbol.species overrides.
function copyOwnedBytes(value) {
  if (!value || typeof value !== "object") return null;
  try {
    if (value instanceof ArrayBuffer) {
      const byteLength = GET_ARRAYBUFFER_BYTE_LENGTH.call(value);
      if (byteLength <= 0 || byteLength > MAX_ROM_BYTES) return null;
      const out = new Uint8Array(byteLength);
      out.set(new Uint8Array(value, 0, byteLength));
      return out;
    }
    if (value instanceof DataView) {
      const buf = GET_DATAVIEW_BUFFER.call(value);
      if (!(buf instanceof ArrayBuffer)) return null;
      const byteOffset = GET_DATAVIEW_BYTE_OFFSET.call(value);
      const byteLength = GET_DATAVIEW_BYTE_LENGTH.call(value);
      if (byteLength <= 0 || byteLength > MAX_ROM_BYTES) return null;
      const out = new Uint8Array(byteLength);
      out.set(new Uint8Array(buf, byteOffset, byteLength));
      return out;
    }
    if (ArrayBuffer.isView(value)) {
      const buf = GET_TYPED_ARRAY_BUFFER.call(value);
      if (!(buf instanceof ArrayBuffer)) return null;
      const byteOffset = GET_TYPED_ARRAY_BYTE_OFFSET.call(value);
      const byteLength = GET_TYPED_ARRAY_BYTE_LENGTH.call(value);
      if (byteLength <= 0 || byteLength > MAX_ROM_BYTES) return null;
      const out = new Uint8Array(byteLength);
      out.set(new Uint8Array(buf, byteOffset, byteLength));
      return out;
    }
  } catch {
    return null;
  }
  return null;
}

function toUint8Array(value) {
  return copyOwnedBytes(value);
}

export function isVmRunHeader(header, row = null) {
  if (!header || typeof header !== "object") return false;
  const settings = isPlainObj(header.settings) ? header.settings : null;
  if (settings?.vmReplaySchema === VM_REPLAY_SCHEMA) return true;
  if (header.modeRoot === "system") return true;
  const sysId = header.systemId ?? settings?.systemId ?? row?.system_id ?? null;
  if (typeof sysId === "string" && KNOWN_VM_SYSTEM_SET.has(sysId)) return true;
  if (typeof header.appId === "string" && header.appId.includes("/")) {
    const prefix = header.appId.split("/", 1)[0];
    if (KNOWN_VM_SYSTEM_SET.has(prefix)) return true;
  }
  return false;
}

function canCompileDynamicWasm() {
  try {
    const mod = new WebAssembly.Module(MINIMAL_WASM_MODULE_BYTES);
    return mod instanceof WebAssembly.Module;
  } catch {
    return false;
  }
}

// These deployed cores remain selectable only by a complete pin for the
// same system. The short suffix names the static Worker import, never the
// identity of a recording. Keep historical keys out of the public VM list.
export const VM_HISTORICAL_CORES = Object.freeze([
  ["zzt", "5452a1a55271eaf77f33011dd1f78d984d73c15fb59a5a240aaa9e3c88f7120b"],
  ["liko12", "f8bf4850ffd93a6e781401384160b602d82d821e28ba30c2d738862826f34fad"],
  ["liko12", "330df629513f32c2967258bae44bd922a701f11b8e9b4dd8f19bd3ec6a111296"],
].map(([systemId, sha256]) => {
  const key = systemId + "-" + sha256.slice(0, 8);
  return Object.freeze({ systemId, sha256, key, path: "./historical/" + key + ".wasm" });
}));

export async function resolveVmCoreModule(systemId, { vmCoreModules = null, env = null, corePin = null } = {}) {
  if (
    typeof systemId !== "string" ||
    !Object.hasOwn(VM_CORE_SYSTEM_MAP, systemId) ||
    !Object.hasOwn(VM_CORE_SHA256_MAP, systemId)
  ) {
    return { ok: false, status: "unsupported_system", reason: `No Zig core registered for system '${String(systemId)}'` };
  }
  // During a rollback the active import can itself serve a retained pin.
  // The release inventory requires just that one import in that case.
  const archive = corePin === VM_CORE_SHA256_MAP[systemId]
    ? undefined
    : VM_HISTORICAL_CORES.find(item => item.systemId === systemId && item.sha256 === corePin);
  const relPath = archive?.path ?? VM_CORE_SYSTEM_MAP[systemId];
  const pinnedSha256 = archive?.sha256 ?? VM_CORE_SHA256_MAP[systemId];
  const key = archive?.key ?? systemId;

  const injectedFromOpt =
    vmCoreModules && typeof vmCoreModules === "object" && Object.hasOwn(vmCoreModules, key)
      ? vmCoreModules[key]
      : null;
  const injectedFromEnv =
    env?.VM_CORE_MODULES && typeof env.VM_CORE_MODULES === "object" && Object.hasOwn(env.VM_CORE_MODULES, key)
      ? env.VM_CORE_MODULES[key]
      : null;
  let mod = injectedFromOpt ?? injectedFromEnv ?? null;
  let coreSha256 = pinnedSha256;

  if (!mod) {
    const cached = nodeCompiledCoreCache.get(relPath);
    if (cached) {
      mod = cached.module;
      coreSha256 = cached.coreSha256;
    } else if (typeof import.meta?.url === "string") {
      try {
        const fsPromises = await import("node:fs/promises");
        const bytes = await fsPromises.readFile(new URL(relPath, import.meta.url));
        const actualSha = sha256HexSync(new Uint8Array(bytes.buffer, bytes.byteOffset, bytes.byteLength));
        if (actualSha !== pinnedSha256) {
          return {
            ok: false,
            status: "core_mismatch",
            reason: `Zig core '${relPath}' digest '${actualSha}' does not match pinned SHA-256 '${pinnedSha256}'.`,
          };
        }
        const compiled = new WebAssembly.Module(bytes);
        if (WebAssembly.Module.imports(compiled).length !== 0) {
          return {
            ok: false,
            status: "unsafe_core_module",
            reason: `Zig core '${relPath}' declares disallowed WASM imports`,
          };
        }
        nodeCompiledCoreCache.set(relPath, { module: compiled, coreSha256: actualSha });
        mod = compiled;
        coreSha256 = actualSha;
      } catch {
        mod = null;
      }
    }
  }

  if (!(mod instanceof WebAssembly.Module)) {
    return {
      ok: false,
      status: "core_module_unavailable",
      reason: `Precompiled WebAssembly.Module unavailable for system '${systemId}'`,
    };
  }
  if (WebAssembly.Module.imports(mod).length !== 0) {
    return {
      ok: false,
      status: "unsafe_core_module",
      reason: `Core WebAssembly.Module for '${systemId}' must declare 0 imports`,
    };
  }
  return { ok: true, module: mod, coreSha256 };
}

async function readR2ObjectBytes(bucket, key) {
  if (!bucket || typeof bucket.get !== "function") return null;
  try {
    const obj = await bucket.get(key);
    if (!obj) return null;
    if (Number.isSafeInteger(obj.size) && (obj.size <= 0 || obj.size > MAX_ROM_BYTES)) return null;
    if (typeof obj.arrayBuffer === "function") {
      const buf = await obj.arrayBuffer();
      if (buf.byteLength <= 0 || buf.byteLength > MAX_ROM_BYTES) return null;
      return new Uint8Array(buf);
    }
    const direct = toUint8Array(obj);
    if (direct && direct.byteLength <= MAX_ROM_BYTES) return direct;
  } catch {
    return null;
  }
  return null;
}

const SAFE_BLOB_SEGMENT_RE = /^[a-zA-Z0-9_-]{1,128}$/;

async function sha256HexAsync(bytes) {
  if (globalThis.crypto?.subtle?.digest) {
    try {
      const digest = await globalThis.crypto.subtle.digest("SHA-256", bytes);
      return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
    } catch {
      // fall back to sync
    }
  }
  return sha256HexSync(bytes);
}

async function resolvePinnedRomBytes({ romBytes, env, systemId, cartridgeSha256, cartridgeId, appId, owner, runId }) {
  const direct = toUint8Array(romBytes);
  if (direct) {
    return direct.byteLength <= MAX_ROM_BYTES ? { bytes: direct, source: "direct" } : null;
  }

  if (typeof env?.resolveRomBytes === "function") {
    try {
      const resolved = await env.resolveRomBytes({ systemId, cartridgeSha256, cartridgeId, appId });
      const bytes = toUint8Array(resolved);
      if (bytes && bytes.byteLength <= MAX_ROM_BYTES) return { bytes, source: "resolver" };
    } catch {
      // fall through
    }
  }

  for (const store of [env?.VM_CARTRIDGES, env?.CARTRIDGE_STORE]) {
    if (!store) continue;
    const keys = [cartridgeSha256, `${systemId}/${cartridgeSha256}`, `cartridges/sha256/${cartridgeSha256}`];
    if (store instanceof Map) {
      for (const k of keys) {
        const bytes = toUint8Array(store.get(k));
        if (bytes && bytes.byteLength <= MAX_ROM_BYTES) {
          return { bytes, source: "content_addressed_bucket" };
        }
      }
    } else if (typeof store.get === "function") {
      for (const k of keys) {
        const bytes = await readR2ObjectBytes(store, k);
        if (bytes) return { bytes, source: "content_addressed_bucket" };
      }
    } else if (isPlainObj(store)) {
      for (const k of keys) {
        if (Object.hasOwn(store, k)) {
          const bytes = toUint8Array(store[k]);
          if (bytes && bytes.byteLength <= MAX_ROM_BYTES) {
            return { bytes, source: "content_addressed_bucket" };
          }
        }
      }
    }
  }

  if (env?.PACKAGES && typeof env.PACKAGES.get === "function") {
    const candidateKeys = [
      `cartridges/sha256/${cartridgeSha256}`,
      `cartridges/${cartridgeSha256}`,
      `cartridges/v1/${cartridgeSha256}`,
      `cartridges/v1/${systemId}/${cartridgeSha256}`,
    ];
    for (const key of candidateKeys) {
      const bytes = await readR2ObjectBytes(env.PACKAGES, key);
      if (bytes) return { bytes, source: "content_addressed_bucket" };
    }
  }

  if (
    env?.GRAPH_BLOBS &&
    typeof env.GRAPH_BLOBS.get === "function" &&
    typeof owner === "string" &&
    SAFE_BLOB_SEGMENT_RE.test(owner) &&
    typeof runId === "string" &&
    SAFE_BLOB_SEGMENT_RE.test(runId) &&
    typeof cartridgeSha256 === "string" &&
    SHA256_RE.test(cartridgeSha256)
  ) {
    const uploadedKey = `runs/v1/${owner}/${runId}/rom/${cartridgeSha256}`;
    const bytes = await readR2ObjectBytes(env.GRAPH_BLOBS, uploadedKey);
    if (bytes) {
      const actualSha = await sha256HexAsync(bytes);
      if (actualSha === cartridgeSha256) {
        return { bytes, source: "uploaded_run_rom" };
      }
    }
  }

  return null;
}

function sanitizeHeaderForDecode(rawHeader) {
  if (!isPlainObj(rawHeader) || hasForbiddenKeys(rawHeader)) {
    return { ok: false, status: "invalid_replay", reason: "Run header must be a safe plain object." };
  }
  const settings = isPlainObj(rawHeader.settings) && !hasForbiddenKeys(rawHeader.settings) ? rawHeader.settings : null;
  if (!settings) {
    return { ok: false, status: "invalid_replay", reason: "Run header.settings must be a safe plain object." };
  }

  // Cross-check M2 additive top-level header keys against header.settings before stripping.
  for (const key of ADDITIVE_HEADER_KEYS) {
    if (Object.hasOwn(rawHeader, key) && rawHeader[key] !== undefined && rawHeader[key] !== null) {
      if (Object.hasOwn(settings, key) && settings[key] !== undefined && settings[key] !== null) {
        if (rawHeader[key] !== settings[key]) {
          return {
            ok: false,
            status: "invalid_replay",
            reason: `Header.${key} disagrees with header.settings.${key}.`,
          };
        }
      }
    }
  }

  const clean = {};
  for (const key of Object.getOwnPropertyNames(rawHeader)) {
    if (ADDITIVE_HEADER_KEYS.includes(key)) continue;
    if (!CANONICAL_RUN_HEADER_KEYS.has(key)) {
      return {
        ok: false,
        status: "invalid_replay",
        reason: `Unexpected run header key '${key}'.`,
      };
    }
    clean[key] = rawHeader[key];
  }
  return { ok: true, cleanHeader: clean };
}

function extractPlayerId(owner, header) {
  if (typeof owner === "string" && owner.trim().length > 0) return owner.trim();
  const first = Array.isArray(header?.participants) ? header.participants[0] : null;
  if (typeof first === "string" && first.trim().length > 0) return first.trim();
  if (isPlainObj(first) && typeof first.playerId === "string" && first.playerId.trim().length > 0) {
    return first.playerId.trim();
  }
  return "local";
}

function sanitizePlainMetrics(raw) {
  const out = {};
  if (!isPlainObj(raw) || hasForbiddenKeys(raw)) return out;
  for (const key of Object.keys(raw)) {
    if (FORBIDDEN_KEYS.has(key)) continue;
    const val = raw[key];
    if (typeof val === "number") {
      if (Number.isFinite(val)) out[key] = val;
    } else if (typeof val === "boolean" || typeof val === "string") {
      out[key] = val;
    } else if (Array.isArray(val) && val.every((x) => typeof x === "number" && Number.isFinite(x))) {
      out[key] = val.slice();
    }
  }
  return out;
}

function sanitizeCombat(raw) {
  if (!isPlainObj(raw) || hasForbiddenKeys(raw)) return null;
  const intOrZero = (v) => (Number.isSafeInteger(v) && v >= 0 && v <= 1_000_000 ? v : 0);
  const wins = intOrZero(raw.wins);
  const losses = intOrZero(raw.losses);
  const draws = intOrZero(raw.draws);
  const kills = intOrZero(raw.kills);
  const deaths = intOrZero(raw.deaths);
  const assists = intOrZero(raw.assists);
  const kda =
    typeof raw.kda === "number" && Number.isFinite(raw.kda)
      ? raw.kda
      : Math.round(((kills + assists) / Math.max(1, deaths)) * 1000) / 1000;
  const out = { wins, losses, draws, kills, deaths, assists, kda };
  if (typeof raw.outcome === "string" && ["win", "loss", "draw"].includes(raw.outcome)) {
    out.outcome = raw.outcome;
  } else if (wins + losses + draws === 1) {
    out.outcome = wins === 1 ? "win" : losses === 1 ? "loss" : "draw";
  }
  return out;
}

function extractTelemetryOutcome(events, requestedBoardId) {
  let lastScore = null;
  let lastFinish = null;
  let lastLevel = null;
  let lastMatch = null;
  const levels = [];

  for (const ev of events) {
    if (!ev || typeof ev !== "object") continue;
    if (ev.kind === "score" && typeof ev.value === "number" && Number.isFinite(ev.value)) {
      lastScore = ev;
    } else if (ev.kind === "finish" && typeof ev.value === "number" && Number.isFinite(ev.value)) {
      lastFinish = ev;
    } else if (ev.kind === "level" && typeof ev.value === "number" && Number.isFinite(ev.value)) {
      lastLevel = ev;
      levels.push({
        levelId: `level:${ev.value}`,
        enteredFrame: ev.frame ?? 0,
        completedFrame: ev.frame ?? 0,
        elapsedMs: Math.max(0, ev.aux1 ?? 0),
        scoreDelta: ev.aux2 ?? 0,
      });
    } else if (ev.kind === "match" && typeof ev.value === "number" && Number.isFinite(ev.value)) {
      lastMatch = ev;
    }
  }

  const metrics = { telemetryEventCount: events.length };
  if (lastFinish) metrics.timeMs = lastFinish.value;
  if (lastLevel) metrics.level = lastLevel.value;

  // Evaluate match telemetry independently so guests emitting both score and match preserve combat stats.
  let combat = null;
  if (lastMatch) {
    const outcomeCode = lastMatch.value;
    const outcome = outcomeCode === 1 ? "win" : outcomeCode === 2 ? "loss" : outcomeCode === 3 ? "draw" : null;
    if (outcome) {
      combat = sanitizeCombat({
        wins: outcome === "win" ? 1 : 0,
        losses: outcome === "loss" ? 1 : 0,
        draws: outcome === "draw" ? 1 : 0,
        kills: lastMatch.aux1 ?? 0,
        deaths: lastMatch.aux2 ?? 0,
        assists: 0,
        outcome,
      });
    }
  }

  const hasExplicitRequest = requestedBoardId !== null && requestedBoardId !== undefined;
  const resolveBoard = (ev, prefix, { isMatch = false } = {}) => {
    if (Number.isSafeInteger(ev?.boardId) && ev.boardId > 0) {
      const authoritative = `${prefix}:${ev.boardId}`;
      if (!isValidBoardId(authoritative)) {
        return { ok: false, status: "board_mismatch", reason: `Invalid telemetry boardId '${authoritative}'.` };
      }
      if (hasExplicitRequest && requestedBoardId !== DEFAULT_BOARD_ID && requestedBoardId !== authoritative) {
        return {
          ok: false,
          status: "board_mismatch",
          reason: `Requested boardId '${requestedBoardId}' conflicts with telemetry board '${authoritative}'.`,
        };
      }
      return { ok: true, boardId: authoritative };
    }
    if (isMatch) {
      if (hasExplicitRequest && requestedBoardId !== "match:kda" && requestedBoardId !== DEFAULT_BOARD_ID) {
        return {
          ok: false,
          status: "board_mismatch",
          reason: `Requested boardId '${requestedBoardId}' conflicts with match telemetry board 'match:kda'.`,
        };
      }
      return { ok: true, boardId: requestedBoardId === DEFAULT_BOARD_ID ? DEFAULT_BOARD_ID : "match:kda" };
    }
    if (hasExplicitRequest && requestedBoardId !== DEFAULT_BOARD_ID) {
      return {
        ok: false,
        status: "board_mismatch",
        reason: `Requested boardId '${requestedBoardId}' conflicts with telemetry default board 'main'.`,
      };
    }
    return { ok: true, boardId: DEFAULT_BOARD_ID };
  };

  let boardId = DEFAULT_BOARD_ID;
  let sortDirection = "desc";
  let score = null;
  let metric = "points";

  if (lastScore) {
    score = lastScore.value;
    metric = "points";
    sortDirection = "desc";
    const resolved = resolveBoard(lastScore, "board");
    if (!resolved.ok) return resolved;
    boardId = resolved.boardId;
  } else if (lastFinish) {
    score = lastFinish.value;
    metric = "ms";
    sortDirection = "asc";
    const resolved = resolveBoard(lastFinish, "track");
    if (!resolved.ok) return resolved;
    boardId = resolved.boardId;
  } else if (lastLevel) {
    score = lastLevel.value;
    metric = "level";
    sortDirection = "desc";
    const resolved = resolveBoard(lastLevel, "level");
    if (!resolved.ok) return resolved;
    boardId = resolved.boardId;
  } else if (lastMatch) {
    score = lastMatch.value;
    metric = "points";
    sortDirection = "desc";
    const resolved = resolveBoard(lastMatch, "match", { isMatch: true });
    if (!resolved.ok) return resolved;
    boardId = resolved.boardId;
  } else if (hasExplicitRequest && requestedBoardId !== DEFAULT_BOARD_ID) {
    return {
      ok: false,
      status: "board_mismatch",
      reason: `Requested boardId '${requestedBoardId}' is unsupported without matching telemetry event.`,
    };
  }

  const boards =
    score !== null
      ? [
          {
            boardId,
            label: metric === "ms" ? "Finish Time" : "Telemetry Score",
            kind: metric === "ms" ? "time_trial" : "score",
            metric,
            sort: sortDirection,
            value: score,
            eligible: true,
            tieBreakers: [],
            metrics,
          },
        ]
      : [];

  return {
    ok: true,
    boardId,
    sortDirection,
    score,
    metric,
    metrics,
    boards,
    levels,
    combat,
  };
}

async function validateDelegatedContainerResult(
  rawDelegated,
  {
    env,
    systemId,
    rec,
    appId,
    expectedEvidenceSha256,
    expectedRunId,
    expectedPlayerId,
    expectedSettingsHash,
    expectedSourceAppId = null,
    expectedOffline = false,
    effectiveTelemetry = false,
    requestedBoardId = null,
  },
) {
  const snap = snapshotPlainValue(rawDelegated);
  if (!snap.ok || !isPlainObj(snap.value) || typeof snap.value.ok !== "boolean") {
    return failResult("invalid_container_receipt", "Container verifier returned an invalid or unsafe response.");
  }
  const delegated = snap.value;
  if (delegated.ok !== true) {
    const safeStatus =
      typeof delegated.status === "string" && /^[a-z0-9_]{1,64}$/.test(delegated.status)
        ? delegated.status
        : "requires_container_verifier";
    const safeReason =
      typeof delegated.reason === "string" && delegated.reason.length > 0
        ? delegated.reason.slice(0, 512)
        : "Container verifier rejected VM replay.";
    return failResult(safeStatus, safeReason, { verified: false, replayed: false, receipt: null });
  }

  if (delegated.verified !== true || !isPlainObj(delegated.receipt)) {
    return failResult("invalid_container_receipt", "Container verifier returned ok=true without a verified receipt.");
  }

  const receipt = delegated.receipt;
  if (receipt.format !== "id.run.receipt/v1") {
    return failResult("invalid_container_receipt", "Container receipt has invalid format.");
  }
  if (receipt.mode !== "replay") {
    return failResult("invalid_container_receipt", "Container receipt mode must be 'replay'.");
  }
  if (typeof receipt.abi !== "string" || !ALLOWED_VM_ABIS.has(receipt.abi)) {
    return failResult("invalid_container_receipt", "Container receipt has invalid VM abi.");
  }
  if (receipt.systemId !== systemId || receipt.cartridgeSha256 !== rec.cartridgeSha256) {
    return failResult("invalid_container_receipt", "Container receipt systemId or cartridgeSha256 does not match.");
  }
  if (typeof receipt.appId !== "string" || !receipt.appId || isPoolApp(receipt.appId) || receipt.appId !== appId) {
    return failResult("invalid_container_receipt", "Container receipt has missing, Pool-excluded, or mismatched appId.");
  }
  if (expectedSourceAppId) {
    if (
      typeof receipt.sourceAppId !== "string" ||
      isPoolApp(receipt.sourceAppId) ||
      receipt.sourceAppId !== expectedSourceAppId
    ) {
      return failResult(
        "invalid_container_receipt",
        "Container receipt has missing, Pool-excluded, or mismatched sourceAppId.",
      );
    }
  } else if (receipt.sourceAppId !== undefined) {
    return failResult(
      "invalid_container_receipt",
      "Container receipt included unexpected sourceAppId.",
    );
  }
  if (typeof receipt.playerId !== "string" || receipt.playerId !== expectedPlayerId) {
    return failResult("invalid_container_receipt", "Container receipt playerId does not match request.");
  }
  if (typeof receipt.runId !== "string" || receipt.runId !== expectedRunId) {
    return failResult("invalid_container_receipt", "Container receipt runId does not match request.");
  }
  if (typeof receipt.verificationTier !== "string" || !ALLOWED_VM_VERIFICATION_TIERS.has(receipt.verificationTier)) {
    return failResult("invalid_container_receipt", "Container receipt has invalid verificationTier.");
  }
  if (
    effectiveTelemetry === false &&
    (receipt.verificationTier === "verified_host_abi" || receipt.abi === "id.vm-telemetry/v1")
  ) {
    return failResult("invalid_container_receipt", "Container receipt claimed host telemetry while telemetry was disabled.");
  }
  if (
    typeof receipt.evidenceSha256 !== "string" ||
    !SHA256_RE.test(receipt.evidenceSha256) ||
    receipt.evidenceSha256 !== expectedEvidenceSha256
  ) {
    return failResult("invalid_container_receipt", "Container receipt evidenceSha256 does not match request.");
  }
  if (typeof receipt.settingsHash !== "string" || receipt.settingsHash !== expectedSettingsHash) {
    return failResult("invalid_container_receipt", "Container receipt settingsHash does not match request.");
  }
  if (typeof receipt.finalStateHash !== "string" || !SHA256_RE.test(receipt.finalStateHash)) {
    return failResult("invalid_container_receipt", "Container receipt missing valid finalStateHash.");
  }
  if (receipt.buildSha256 !== rec.cartridgeSha256) {
    return failResult("invalid_container_receipt", "Container receipt buildSha256 does not match cartridgeSha256.");
  }
  const receiptBoardId = receipt.boardId ?? DEFAULT_BOARD_ID;
  if (typeof receiptBoardId !== "string" || !isValidBoardId(receiptBoardId)) {
    return failResult("invalid_container_receipt", "Container receipt has invalid boardId.");
  }
  if (typeof receipt.resultId !== "string" || !SHA256_RE.test(receipt.resultId)) {
    return failResult("invalid_container_receipt", "Container receipt missing valid resultId.");
  }
  if (
    !isPlainObj(receipt.signature) ||
    receipt.signature.algorithm !== "Ed25519" ||
    typeof receipt.signature.keyId !== "string" ||
    !SHA256_RE.test(receipt.signature.keyId) ||
    typeof receipt.signature.signature !== "string" ||
    !ED25519_SIG_RE.test(receipt.signature.signature)
  ) {
    return failResult("invalid_container_receipt", "Container receipt has invalid Ed25519 signature shape.");
  }

  const expectedIssuer = env?.RUN_ISSUER ?? env?.RUN_SERVICES?.RUN_ISSUER ?? null;
  if (!expectedIssuer || !matchesRunIssuer(expectedIssuer, expectedIssuer) || receipt.issuer !== expectedIssuer) {
    return failResult("invalid_container_receipt", "Container receipt issuer does not match expected RUN_ISSUER.");
  }

  const { signature, ...signed } = receipt;
  const { resultId, ...claims } = signed;
  let computedResultId;
  let signedPayload;
  try {
    computedResultId = sha256HexSync(canonicalRunJson(claims));
    signedPayload = canonicalRunJson(signed);
  } catch {
    return failResult("invalid_container_receipt", "Container receipt could not be canonicalized.");
  }
  if (resultId !== computedResultId) {
    return failResult("invalid_container_receipt", "Container receipt resultId does not match canonical claims digest.");
  }

  const verifyRunReceipt =
    typeof env?.verifyRunReceipt === "function"
      ? env.verifyRunReceipt
      : typeof env?.RUN_SERVICES?.verifyRunReceipt === "function"
        ? env.RUN_SERVICES.verifyRunReceipt
        : null;
  if (!verifyRunReceipt) {
    return failResult("invalid_container_receipt", "Cannot verify container receipt without verifyRunReceipt.");
  }
  try {
    const sigOk = await verifyRunReceipt(signedPayload, signature);
    if (sigOk !== true) {
      return failResult("invalid_container_receipt", "Container receipt Ed25519 signature verification failed.");
    }
  } catch {
    return failResult("invalid_container_receipt", "Container receipt signature verifier threw an error.");
  }

  if (
    typeof requestedBoardId === "string" &&
    requestedBoardId.length > 0 &&
    requestedBoardId !== DEFAULT_BOARD_ID &&
    receiptBoardId !== requestedBoardId
  ) {
    return failResult(
      "board_mismatch",
      `Container receipt boardId '${receiptBoardId}' does not match requested boardId '${requestedBoardId}'.`,
    );
  }

  const score = typeof receipt.score === "number" && Number.isFinite(receipt.score) ? receipt.score : null;
  const receiptSortDirection = receipt.sortDirection === "asc" ? "asc" : "desc";
  const receiptMetric = typeof receipt.metric === "string" && receipt.metric ? receipt.metric : "points";
  const receiptMetrics = sanitizePlainMetrics(receipt.metrics);
  const offline = Boolean(expectedOffline || delegated.offline);
  const boards =
    score !== null
      ? [
          {
            boardId: receiptBoardId,
            label: receiptBoardId,
            kind: "verified",
            metric: receiptMetric,
            sort: receiptSortDirection,
            value: score,
            eligible: true,
            tieBreakers: [],
            metrics: receiptMetrics,
          },
        ]
      : [];

  return {
    ok: true,
    verified: true,
    replayed: true,
    status: "verified",
    trust: "verified",
    verificationTier: receipt.verificationTier,
    systemId: receipt.systemId,
    cartridgeSha256: receipt.cartridgeSha256,
    boardId: receiptBoardId,
    sortDirection: receiptSortDirection,
    score,
    metric: receiptMetric,
    metrics: receiptMetrics,
    boards,
    levels: Array.isArray(receipt.levels) ? receipt.levels : [],
    combat: sanitizeCombat(receipt.combat),
    finalStateHash: receipt.finalStateHash,
    offline,
    receipt,
    resultId: receipt.resultId,
    ...(typeof receipt.ramWatchId === "string" && receipt.ramWatchId ? { ramWatchId: receipt.ramWatchId } : {}),
    ...(typeof receipt.ramWatchSha256 === "string" && SHA256_RE.test(receipt.ramWatchSha256)
      ? { ramWatchSha256: receipt.ramWatchSha256 }
      : {}),
  };
}

function mapReplayFailureStatus(code) {
  switch (code) {
    case "cartridge_digest_mismatch":
      return "rom_mismatch";
    case "watch_invariant_violation":
      return "invariant_violation";
    case "checkpoint_mismatch":
    case "state_digest_mismatch":
    case "frame_digest_mismatch":
      return "state_mismatch";
    case "max_frames_exceeded":
      return "budget_exceeded";
    default:
      return code || "replay_failed";
  }
}

function bytesToBase64Chunked(bytes) {
  let binary = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(binary);
}

export async function createVmAdapter(systemId, coreWasmModule, adapterOpts = null) {
  if (typeof systemId !== "string" || !Object.hasOwn(ADAPTER_LOADERS, systemId)) {
    return { ok: false, status: "unsupported_system", reason: `Unsupported VM system '${String(systemId)}'.` };
  }
  const loader = ADAPTER_LOADERS[systemId];
  let mod;
  try {
    mod = await loader();
  } catch (err) {
    return {
      ok: false,
      status: "adapter_load_failed",
      reason: err instanceof Error ? err.message : `Failed to load adapter for '${systemId}'.`,
    };
  }
  if (typeof mod?.createAdapter !== "function") {
    return { ok: false, status: "adapter_load_failed", reason: `Adapter module for '${systemId}' missing createAdapter.` };
  }

  try {
    // Strictly obey adapter constructor option allowlists (never pass enableTelemetry here!).
    if (systemId === "chip8" || systemId === "superchip" || systemId === "xochip") {
      return { ok: true, adapter: mod.createAdapter({ profileId: systemId, coreWasmModule }) };
    }
    if (systemId === "gb" || systemId === "gbc") {
      return { ok: true, adapter: mod.createAdapter({ systemId, coreWasmModule }) };
    }
    if (GUEST_WASM_SYSTEM_SET.has(systemId)) {
      const guestOpts = adapterOpts?.forceInterpreter === true ? { forceInterpreter: true } : {};
      return { ok: true, adapter: mod.createAdapter(guestOpts) };
    }
    return { ok: true, adapter: mod.createAdapter({ coreWasmModule }) };
  } catch (err) {
    return {
      ok: false,
      status: "adapter_init_failed",
      reason: err instanceof Error ? err.message : `Failed to instantiate adapter for '${systemId}'.`,
    };
  }
}

export async function verifyVmRun(rawArgs = {}) {
  try {
    return await verifyVmRunInner(rawArgs);
  } catch (err) {
    return failResult(
      "invalid_replay",
      err instanceof Error ? err.message : "Unexpected error during VM run verification.",
    );
  }
}

async function verifyVmRunInner(rawArgs = {}) {
  if (!rawArgs || typeof rawArgs !== "object") {
    return failResult("invalid_replay", "verifyVmRun options must be an object.");
  }
  const {
    env = null,
    header = null,
    frames = null,
    recording = null,
    romBytes = null,
    watchDescriptor = null,
    boardId = null,
    maxFrames = undefined,
    verifyCheckpoints = true,
    hostBackend = undefined,
    allowDynamicWasm = undefined,
    allowInterpreterFallback = undefined,
    enableTelemetry = undefined,
    owner = null,
    receivedAt = null,
    vmCoreModules = null,
    untrustedRomSource = false,
  } = rawArgs;

  // 0. Take single-read TOCTOU-safe deep plain-JSON snapshots of all untrusted structured inputs FIRST.
  let snapHeader = null;
  if (header !== null && header !== undefined) {
    const snap = snapshotPlainValue(header);
    if (!snap.ok) return failResult("invalid_replay", `Invalid header: ${snap.reason}`);
    snapHeader = snap.value;
  }

  let snapFrames = null;
  if (frames !== null && frames !== undefined) {
    const snap = snapshotPlainValue(frames);
    if (!snap.ok) return failResult("invalid_replay", `Invalid frames: ${snap.reason}`);
    snapFrames = snap.value;
  }

  let snapRecording = null;
  if (recording !== null && recording !== undefined) {
    const snap = snapshotPlainValue(recording);
    if (!snap.ok) return failResult("invalid_replay", `Invalid recording: ${snap.reason}`);
    snapRecording = snap.value;
  }

  let snapWatchDescriptor = null;
  if (watchDescriptor !== null && watchDescriptor !== undefined) {
    const snap = snapshotPlainValue(watchDescriptor);
    if (!snap.ok) return failResult("invalid_watch_descriptor", `Invalid watchDescriptor: ${snap.reason}`);
    snapWatchDescriptor = snap.value;
  }

  // Copy direct romBytes immediately using intrinsic slot getters so async callers cannot mutate bytes or bypass .slice().
  const ownedDirectRom = copyOwnedBytes(romBytes);

  // 1. Pool exclusion FIRST (fail-closed before any decode, ROM load, replay, or signing).
  const candidateAppIds = [
    snapHeader?.appId,
    snapHeader?.settings?.sourceAppId,
    snapHeader?.settings?.cartridgeId,
    snapRecording?.cartridgeId,
  ];
  for (const candidate of candidateAppIds) {
    if (isPoolApp(candidate)) {
      return failResult("pool_excluded", "Pool is excluded from scores, receipts, and leaderboards.");
    }
  }

  // 2. Validate maxFrames budget strictly before decoding/replaying.
  if (maxFrames !== undefined) {
    if (!Number.isSafeInteger(maxFrames) || maxFrames < 1 || maxFrames > VM_REPLAY_MAX_FRAMES_CAP) {
      return failResult("budget_exceeded", `Invalid maxFrames budget '${String(maxFrames)}'.`);
    }
  }
  const effectiveMaxFrames = maxFrames ?? VM_REPLAY_DEFAULT_MAX_FRAMES;

  // 3. Decode input recording from (snapHeader, snapFrames) or direct id.vm-replay/v1 snapRecording.
  let rec;
  let effectiveHeader = null;
  let evidencePayload;

  if (snapHeader !== null && snapFrames !== null) {
    const cleanRes = sanitizeHeaderForDecode(snapHeader);
    if (!cleanRes.ok) {
      return failResult(cleanRes.status, cleanRes.reason);
    }
    try {
      rec = decodeRunFramesToVmReplay(cleanRes.cleanHeader, snapFrames);
    } catch (err) {
      const code = typeof err?.code === "string" ? err.code : "invalid_replay";
      return failResult(code, err instanceof Error ? err.message : "Failed to decode VM run frames.");
    }
    effectiveHeader = snapHeader;
    evidencePayload = { header: snapHeader, frames: snapFrames };
  } else if (snapRecording !== null) {
    // Validate against VM_REPLAY_MAX_FRAMES_CAP first so recordings exceeding effectiveMaxFrames
    // uniformly return `status: "budget_exceeded"` across both input paths.
    if (
      isPlainObj(snapRecording) &&
      Number.isSafeInteger(snapRecording.totalFrames) &&
      snapRecording.totalFrames > effectiveMaxFrames
    ) {
      return failResult(
        "budget_exceeded",
        `Recording frame count (${snapRecording.totalFrames}) exceeds maxFrames budget (${effectiveMaxFrames}).`,
      );
    }
    const valRes = validateVmReplayRecording(snapRecording, { maxFrames: VM_REPLAY_MAX_FRAMES_CAP });
    if (!valRes.ok) {
      return failResult(
        mapReplayFailureStatus(valRes.code),
        valRes.reason,
        valRes.mismatch ? { mismatch: valRes.mismatch } : {},
      );
    }
    rec = valRes.value;
    evidencePayload = rec;
  } else {
    return failResult("invalid_replay", "verifyVmRun requires (header, frames) or a valid id.vm-replay/v1 recording.");
  }

  // Re-check Pool against decoded cartridgeId/systemId and header settings.
  if (
    isPoolApp(rec.cartridgeId) ||
    isPoolApp(`${rec.systemId}/${rec.cartridgeId}`) ||
    isPoolApp(effectiveHeader?.appId) ||
    isPoolApp(effectiveHeader?.settings?.sourceAppId) ||
    isPoolApp(effectiveHeader?.settings?.cartridgeId)
  ) {
    return failResult("pool_excluded", "Pool cartridge is excluded from scores, receipts, and leaderboards.");
  }

  // 4. Reject 0-frame recordings (zero simulated frames must never mint a receipt).
  if (!Number.isSafeInteger(rec.totalFrames) || rec.totalFrames < 1) {
    return failResult("empty_recording", "Recording contains 0 simulated frames and cannot be verified.");
  }

  // 5. Enforce maxFrames CPU budget before instantiating VM.
  if (rec.totalFrames > effectiveMaxFrames) {
    return failResult(
      "budget_exceeded",
      `Recording frame count (${rec.totalFrames}) exceeds maxFrames budget (${effectiveMaxFrames}).`,
    );
  }

  const systemId = rec.systemId;
  if (typeof systemId !== "string" || !KNOWN_VM_SYSTEM_SET.has(systemId) || !Object.hasOwn(ADAPTER_LOADERS, systemId)) {
    return failResult("unsupported_system", `Unsupported VM system '${String(systemId)}'.`);
  }

  const hasExplicitHeaderAppId = typeof effectiveHeader?.appId === "string" && effectiveHeader.appId.length > 0;
  const sourceAppId =
    typeof effectiveHeader?.settings?.sourceAppId === "string" && effectiveHeader.settings.sourceAppId.length > 0
      ? effectiveHeader.settings.sourceAppId
      : null;
  const appId = hasExplicitHeaderAppId ? effectiveHeader.appId : (rec.cartridgeId || systemId);
  if (isPoolApp(appId)) {
    return failResult("pool_excluded", "Pool is excluded from scores, receipts, and leaderboards.");
  }

  // 5b. Fail closed if appId, settings.sourceAppId, or rec.cartridgeId is a native non-cartridge Roc app
  // (normalized case-insensitively and across underscore/hyphen forms).
  for (const idCandidate of [appId, sourceAppId, rec.cartridgeId]) {
    const normNative = normalizeNativeAppIdKey(idCandidate);
    if (
      normNative.length > 0 &&
      NATIVE_NON_CARTRIDGE_APPS.has(normNative) &&
      (hasExplicitHeaderAppId || normNative !== systemId || !KNOWN_VM_SYSTEM_SET.has(normNative))
    ) {
      return failResult(
        "unsupported_system",
        `App '${idCandidate}' is a native non-cartridge app and cannot be verified via VM replay.`,
      );
    }
  }

  // 5c. Enforce <sys>/<slug> and exact <sys> prefix consistency for appId, settings.sourceAppId, and rec.cartridgeId.
  for (const [label, idCandidate] of [
    ["App", appId],
    ["Source app", sourceAppId],
    ["Cartridge", rec.cartridgeId],
  ]) {
    const sysPrefix = extractExplicitVmSystemPrefix(idCandidate);
    if (sysPrefix && sysPrefix !== systemId) {
      return failResult(
        "system_mismatch",
        `${label} '${idCandidate}' targets VM system '${sysPrefix}' but replay executed on '${systemId}'.`,
      );
    }
  }

  // 5d. Bind appId, settings.sourceAppId, and rec.cartridgeId to authoritative server-trusted cartridge registries.
  const authByApp = await lookupAuthoritativeCartridgesById(appId, env);
  const authBySource = sourceAppId
    ? (sourceAppId === appId ? authByApp : await lookupAuthoritativeCartridgesById(sourceAppId, env))
    : null;
  const authByCart =
    typeof rec.cartridgeId === "string" && rec.cartridgeId.length > 0
      ? (rec.cartridgeId === appId ? authByApp : await lookupAuthoritativeCartridgesById(rec.cartridgeId, env))
      : null;
  for (const authList of [authByApp, authBySource, authByCart]) {
    if (!authList || authList.length === 0) continue;
    const sysMatches = authList.filter((e) => e.systemId === systemId);
    if (sysMatches.length === 0) {
      const primary = authList[0];
      return failResult(
        "system_mismatch",
        `Authoritative cartridge '${primary.id}' requires VM system '${primary.systemId}' but replay executed on '${systemId}'.`,
      );
    }
    if (!sysMatches.some((e) => e.cartridgeSha256 === rec.cartridgeSha256)) {
      const expected = sysMatches[0];
      return failResult(
        "rom_mismatch",
        `Recording cartridgeSha256 '${rec.cartridgeSha256}' does not match authoritative digest '${expected.cartridgeSha256}' for '${expected.id}'.`,
        {
          mismatch: {
            frame: 0,
            kind: "cartridge_digest",
            expected: expected.cartridgeSha256,
            actual: rec.cartridgeSha256,
          },
        },
      );
    }
  }

  // 6. Resolve ROM bytes, track provenance, make an immutable owned copy, and strictly verify SHA-256 digest pin.
  const romLookupOwner = extractPlayerId(owner, effectiveHeader);
  const romLookupRunId = typeof effectiveHeader?.runId === "string" ? effectiveHeader.runId : null;
  let resolvedRom = null;
  if (untrustedRomSource) {
    resolvedRom = await resolvePinnedRomBytes({
      romBytes: null,
      env,
      systemId,
      cartridgeSha256: rec.cartridgeSha256,
      cartridgeId: rec.cartridgeId,
      appId,
      owner: romLookupOwner,
      runId: romLookupRunId,
    });
    if (!resolvedRom && ownedDirectRom) {
      resolvedRom = { bytes: ownedDirectRom, source: "direct" };
    }
  } else {
    resolvedRom = await resolvePinnedRomBytes({
      romBytes: ownedDirectRom,
      env,
      systemId,
      cartridgeSha256: rec.cartridgeSha256,
      cartridgeId: rec.cartridgeId,
      appId,
      owner: romLookupOwner,
      runId: romLookupRunId,
    });
  }
  const resolvedRomBytes = copyOwnedBytes(resolvedRom?.bytes);
  const romSource = resolvedRom?.source ?? null;
  if (!resolvedRomBytes) {
    return failResult("missing_rom_bytes", "Pinned cartridge ROM bytes unavailable for server replay verification.");
  }
  const actualRomSha = await sha256HexAsync(resolvedRomBytes);
  if (actualRomSha !== rec.cartridgeSha256) {
    return failResult(
      "rom_mismatch",
      `ROM SHA-256 '${actualRomSha}' does not match recording cartridgeSha256 '${rec.cartridgeSha256}'.`,
      {
        mismatch: {
          frame: 0,
          kind: "cartridge_digest",
          expected: rec.cartridgeSha256,
          actual: actualRomSha,
        },
      },
    );
  }

  // 6b. Refuse untrusted HTTP romBase64, uploaded run ROMs, AND shared content-addressed bucket ROMs BEFORE container delegation
  // (Step 7) or VM replay execution (Step 9) unless appId (or its canonical sanitized sourceAppId) is
  // authoritatively pinned to (systemId, actualRomSha) or cryptographically self-certifying
  // (`sha256-${actualRomSha}`, `${systemId}-sha256-${actualRomSha}`, or `${systemId}/sha256-${actualRomSha}`).
  const effectiveUntrustedRomSource = Boolean(
    untrustedRomSource || romSource === "content_addressed_bucket" || romSource === "uploaded_run_rom",
  );
  if (effectiveUntrustedRomSource) {
    const appAuthorizedByRegistry =
      matchesAuthoritativeEntry(authByApp, systemId, actualRomSha) ||
      Boolean(
        sourceAppId &&
        matchesAuthoritativeEntry(authBySource, systemId, actualRomSha) &&
        sanitizeCartridgeAppIdKey(sourceAppId) === appId,
      );
    const isSelfCertifyingId = (candidate) =>
      candidate === `${systemId}/sha256-${actualRomSha}` ||
      candidate === `${systemId}-sha256-${actualRomSha}` ||
      candidate === `sha256-${actualRomSha}`;
    const selfCertifyingAppId =
      isSelfCertifyingId(appId) ||
      Boolean(
        sourceAppId &&
        isSelfCertifyingId(sourceAppId) &&
        sanitizeCartridgeAppIdKey(sourceAppId) === appId,
      );
    if (!appAuthorizedByRegistry && !selfCertifyingAppId) {
      return failResult(
        "rom_untrusted",
        untrustedRomSource
          ? `Untrusted HTTP romBase64 cannot mint a verified receipt for unregistered appId '${appId}'; publish the cartridge or target 'sha256-${actualRomSha}'.`
          : `Shared content-addressed ROM '${actualRomSha}' is not authoritatively bound to unregistered appId '${appId}'; publish cartridge metadata or target 'sha256-${actualRomSha}'.`,
      );
    }
  }

  const verifiedSourceAppId =
    sourceAppId &&
    sourceAppId !== appId &&
    sourceAppId.startsWith(`${systemId}/`) &&
    isValidAppScope(sourceAppId) &&
    !isPoolApp(sourceAppId) &&
    sanitizeCartridgeAppIdKey(sourceAppId) === appId
      ? sourceAppId
      : null;

  const effectiveTelemetry = enableTelemetry === false ? false : Boolean(rec.enableTelemetry);

  // 7. Handle native guest-WASM VMs (wasm4, microw8) vs 23 Zig-backed VMs, and strictly verify coreWasmSha256 & buildSha256.
  let coreWasmModule = null;
  let actualCoreSha256 = null;
  let useWasmInterpreter = false;
  if (GUEST_WASM_SYSTEM_SET.has(systemId)) {
    if (rec.coreWasmSha256 !== null && rec.coreWasmSha256 !== undefined) {
      return failResult(
        "core_mismatch",
        `Guest-WASM system '${systemId}' does not have a Zig core and cannot pin coreWasmSha256.`,
      );
    }
    if (
      effectiveHeader?.buildSha256 !== undefined &&
      effectiveHeader?.buildSha256 !== null &&
      effectiveHeader?.buildSha256 !== "" &&
      effectiveHeader?.buildSha256 !== "unpinned" &&
      effectiveHeader.buildSha256 !== rec.cartridgeSha256
    ) {
      return failResult(
        "build_mismatch",
        `Header buildSha256 '${String(effectiveHeader.buildSha256)}' does not match verified cartridgeSha256 '${rec.cartridgeSha256}'.`,
      );
    }

    const dynamicAllowed =
      hostBackend !== "workerd" &&
      hostBackend !== "workerd-container-only" &&
      allowDynamicWasm !== false &&
      canCompileDynamicWasm();
    if (!dynamicAllowed) {
      const containerHook =
        typeof hostBackend === "function"
          ? hostBackend
          : typeof hostBackend?.verifyVmRun === "function"
            ? (args) => hostBackend.verifyVmRun(args)
            : typeof env?.CONTAINER_VERIFIER?.verifyVmRun === "function"
              ? (args) => env.CONTAINER_VERIFIER.verifyVmRun(args)
              : typeof env?.CONTAINER_VERIFIER?.fetch === "function"
                ? async (args) => {
                    const { env: _ignoredEnv, romBytes: rawRom, ...rest } = args;
                    const payload = {
                      ...rest,
                      romBase64: rawRom ? bytesToBase64Chunked(rawRom) : null,
                    };
                    const resp = await env.CONTAINER_VERIFIER.fetch(
                      "https://container-verifier.internal/verify",
                      {
                        method: "POST",
                        headers: { "content-type": "application/json" },
                        body: JSON.stringify(payload),
                      },
                    );
                    if (!resp.ok) {
                      throw new Error(`Container verifier returned HTTP ${resp.status}`);
                    }
                    return await resp.json();
                  }
                : null;
      if (containerHook) {
        const rawReqBoardId =
          boardId ??
          effectiveHeader?.boardId ??
          effectiveHeader?.settings?.boardId ??
          null;
        if (
          rawReqBoardId !== null &&
          rawReqBoardId !== undefined &&
          rawReqBoardId !== "" &&
          (typeof rawReqBoardId !== "string" || !isValidBoardId(rawReqBoardId))
        ) {
          return failResult("board_mismatch", `Invalid requested boardId '${String(rawReqBoardId)}'.`);
        }
        const reqBoardId =
          typeof rawReqBoardId === "string" && rawReqBoardId.length > 0 ? rawReqBoardId : null;
        const expectedEvidenceSha256 = sha256HexSync(canonicalRunJson(evidencePayload));
        const expectedPlayerId = extractPlayerId(owner, effectiveHeader);
        const expectedRunId =
          typeof effectiveHeader?.runId === "string" && effectiveHeader.runId.length > 0
            ? effectiveHeader.runId
            : `vm_${expectedEvidenceSha256.slice(0, 24)}`;
        const expectedSettingsHash =
          typeof effectiveHeader?.settingsHash === "string" && effectiveHeader.settingsHash.length > 0
            ? effectiveHeader.settingsHash
            : sha256HexSync(canonicalRunJson(effectiveHeader?.settings ?? {}));
        const expectedOffline = Boolean(effectiveHeader?.offline);
        try {
          const delegated = await containerHook({
            env,
            header: effectiveHeader,
            frames: snapFrames,
            recording: rec,
            romBytes: copyOwnedBytes(resolvedRomBytes),
            untrustedRomSource: effectiveUntrustedRomSource,
            watchDescriptor: snapWatchDescriptor,
            boardId,
            maxFrames: effectiveMaxFrames,
            verifyCheckpoints,
            enableTelemetry: effectiveTelemetry,
            owner,
            receivedAt,
          });
          return await validateDelegatedContainerResult(delegated, {
            env,
            systemId,
            rec,
            appId,
            expectedEvidenceSha256,
            expectedRunId,
            expectedPlayerId,
            expectedSettingsHash,
            expectedSourceAppId: verifiedSourceAppId,
            expectedOffline,
            effectiveTelemetry,
            requestedBoardId: reqBoardId,
          });
        } catch (err) {
          return failResult(
            "requires_container_verifier",
            err instanceof Error ? err.message : "Container verifier delegation failed.",
          );
        }
      }
      if (allowInterpreterFallback !== false && hostBackend !== "workerd-container-only") {
        useWasmInterpreter = true;
      } else {
        return failResult(
          "requires_container_verifier",
          `System '${systemId}' executes guest WebAssembly and requires a Node/Container verifier when dynamic Wasm compilation is disabled.`,
        );
      }
    }
  } else {
    const coreRes = await resolveVmCoreModule(systemId, {
      vmCoreModules, env, corePin: rec.coreWasmSha256 ?? effectiveHeader?.buildSha256,
    });
    if (!coreRes.ok) {
      return failResult(coreRes.status, coreRes.reason);
    }
    coreWasmModule = coreRes.module;
    actualCoreSha256 = coreRes.coreSha256;

    if (rec.coreWasmSha256 !== null && rec.coreWasmSha256 !== undefined && rec.coreWasmSha256 !== actualCoreSha256) {
      return failResult(
        "core_mismatch",
        `Recording coreWasmSha256 '${rec.coreWasmSha256}' does not match verified core digest '${actualCoreSha256}'.`,
        {
          mismatch: {
            frame: 0,
            kind: "core_digest",
            expected: actualCoreSha256,
            actual: rec.coreWasmSha256,
          },
        },
      );
    }

    if (
      effectiveHeader?.buildSha256 !== undefined &&
      effectiveHeader?.buildSha256 !== null &&
      effectiveHeader?.buildSha256 !== "" &&
      effectiveHeader?.buildSha256 !== "unpinned" &&
      effectiveHeader.buildSha256 !== rec.cartridgeSha256 &&
      effectiveHeader.buildSha256 !== actualCoreSha256
    ) {
      return failResult(
        "build_mismatch",
        `Header buildSha256 '${String(effectiveHeader.buildSha256)}' matches neither cartridgeSha256 nor verified core digest.`,
      );
    }
  }

  // 8. Resolve pinned Option 1 RAM-watch descriptor (fail closed on invalid or cross-system/cartridge explicit descriptor).
  const pinnedWatch = findWatchDescriptor({
    systemId,
    cartridgeSha256: rec.cartridgeSha256,
    cartridgeId: rec.cartridgeId,
  });
  // Defense-in-depth SHA-256 pin enforcement even if a custom registry returned a mismatched descriptor.
  if (
    pinnedWatch?.cartridgeSha256 &&
    pinnedWatch.cartridgeSha256.toLowerCase() !== rec.cartridgeSha256.toLowerCase()
  ) {
    return failResult(
      "rom_mismatch",
      `Pinned watch descriptor '${pinnedWatch.descriptorId}' cartridgeSha256 does not match recording cartridgeSha256.`,
      {
        mismatch: {
          frame: 0,
          kind: "cartridge_digest",
          expected: pinnedWatch.cartridgeSha256.toLowerCase(),
          actual: rec.cartridgeSha256,
        },
      },
    );
  }
  let resolvedWatch = pinnedWatch;
  let watchIsPinned = Boolean(pinnedWatch);
  if (snapWatchDescriptor !== null) {
    try {
      if (typeof snapWatchDescriptor === "object") {
        const valWatch = validateWatchDescriptor(snapWatchDescriptor);
        if (!valWatch.ok) {
          return failResult(
            "invalid_watch_descriptor",
            `Invalid watchDescriptor: ${valWatch.errors.join("; ")}`,
          );
        }
      }
      resolvedWatch = resolveWatchDescriptor(snapWatchDescriptor);
      const watchSystemMatches =
        resolvedWatch.systemId === "*" ||
        resolvedWatch.systemId === systemId ||
        (Array.isArray(resolvedWatch.systemIds) &&
          (resolvedWatch.systemIds.includes("*") || resolvedWatch.systemIds.includes(systemId)));
      if (!watchSystemMatches) {
        return failResult(
          "invalid_watch_descriptor",
          `Watch descriptor '${resolvedWatch.descriptorId}' is incompatible with system '${systemId}'.`,
        );
      }
      if (resolvedWatch.cartridgeSha256 && resolvedWatch.cartridgeSha256 !== rec.cartridgeSha256) {
        return failResult(
          "invalid_watch_descriptor",
          `Watch descriptor '${resolvedWatch.descriptorId}' cartridgeSha256 does not match recording cartridgeSha256.`,
        );
      }
      watchIsPinned = Boolean(pinnedWatch && pinnedWatch.descriptorSha256 === resolvedWatch.descriptorSha256);
    } catch (err) {
      return failResult(
        "invalid_watch_descriptor",
        err instanceof Error ? err.message : "Failed to resolve watchDescriptor.",
      );
    }
  }

  // 9. Instantiate VM adapter & execute deterministic headless replay under try/finally cleanup.
  const adapterRes = await createVmAdapter(
    systemId,
    coreWasmModule,
    useWasmInterpreter ? { forceInterpreter: true } : null,
  );
  if (!adapterRes.ok) {
    return failResult(adapterRes.status, adapterRes.reason);
  }
  const adapter = adapterRes.adapter;

  let replayRes;
  try {
    replayRes = replayVmRecording({
      adapter,
      romBytes: resolvedRomBytes,
      recording: rec,
      watchDescriptor: resolvedWatch,
      maxFrames: effectiveMaxFrames,
      verifyCheckpoints: verifyCheckpoints !== false,
      coreWasmModule,
      enableTelemetry: effectiveTelemetry,
    });
  } catch (err) {
    return failResult(
      "replay_failed",
      err instanceof Error ? err.message : "Unexpected error during deterministic VM replay.",
    );
  } finally {
    try {
      adapter.eject?.();
    } catch {
      // best-effort cleanup
    }
    try {
      adapter.dispose?.();
    } catch {
      // best-effort cleanup
    }
  }

  if (!replayRes || !replayRes.ok) {
    const violations = Array.isArray(replayRes?.watchResult?.invariantViolations)
      ? replayRes.watchResult.invariantViolations
      : undefined;
    return failResult(
      mapReplayFailureStatus(replayRes?.code),
      replayRes?.reason || "Deterministic VM replay failed.",
      {
        ...(replayRes?.mismatch ? { mismatch: replayRes.mismatch } : {}),
        ...(violations && violations.length > 0 ? { invariantViolations: violations } : {}),
      },
    );
  }

  // Explicit defense-in-depth watch invariant check.
  const watchResult = replayRes.watchResult ?? null;
  if (
    watchResult &&
    (!watchResult.valid || (Array.isArray(watchResult.invariantViolations) && watchResult.invariantViolations.length > 0))
  ) {
    return failResult(
      "invariant_violation",
      `Watch descriptor invariant violations: ${(watchResult.invariantViolations ?? []).join(", ")}`,
      { invariantViolations: watchResult.invariantViolations ?? [] },
    );
  }

  // 10. Determine board, score, metrics, levels, combat, ABI & verificationTier.
  const rawRequestedBoardId =
    boardId ??
    effectiveHeader?.boardId ??
    effectiveHeader?.settings?.boardId ??
    null;
  if (
    rawRequestedBoardId !== null &&
    rawRequestedBoardId !== undefined &&
    rawRequestedBoardId !== "" &&
    (typeof rawRequestedBoardId !== "string" || !isValidBoardId(rawRequestedBoardId))
  ) {
    return failResult("board_mismatch", `Invalid requested boardId '${String(rawRequestedBoardId)}'.`);
  }
  const requestedBoardId =
    typeof rawRequestedBoardId === "string" && rawRequestedBoardId.length > 0
      ? rawRequestedBoardId
      : null;

  const telemetryEvents = Array.isArray(replayRes.telemetryEvents) ? replayRes.telemetryEvents : [];
  const useTelemetry = effectiveTelemetry && telemetryEvents.length > 0;

  let selectedBoardId = requestedBoardId || DEFAULT_BOARD_ID;
  let sortDirection = "desc";
  let score = null;
  let metric = "points";
  let metrics = {};
  let boards = [];
  let levels = [];
  let combat = null;
  let verificationTier = "verified_replay";
  let abi = "id.vm-replay/v1";
  let ramWatchId = null;
  let ramWatchSha256 = null;

  if (useTelemetry) {
    const tel = extractTelemetryOutcome(telemetryEvents, requestedBoardId);
    if (!tel.ok) {
      return failResult(tel.status, tel.reason, { replayed: true });
    }
    selectedBoardId = tel.boardId;
    sortDirection = tel.sortDirection;
    score = tel.score;
    metric = tel.metric;
    metrics = tel.metrics;
    boards = tel.boards;
    levels = tel.levels;
    combat = tel.combat;
    verificationTier = "verified_host_abi";
    abi = "id.vm-telemetry/v1";
  } else if (watchResult) {
    boards = Array.isArray(watchResult.boards) ? watchResult.boards : [];
    const selectedBoard =
      (requestedBoardId ? boards.find((b) => b.boardId === requestedBoardId) : null) ??
      boards.find((b) => b.eligible === true && typeof b.value === "number" && Number.isFinite(b.value)) ??
      boards.find((b) => b.boardId === DEFAULT_BOARD_ID) ??
      boards[0] ??
      null;

    selectedBoardId =
      typeof selectedBoard?.boardId === "string" && isValidBoardId(selectedBoard.boardId)
        ? selectedBoard.boardId
        : (requestedBoardId || DEFAULT_BOARD_ID);
    sortDirection = selectedBoard?.sort === "asc" ? "asc" : "desc";
    // Zero (0) is a valid finite score (e.g. Z-Machine initial score = 0) — never treat 0 as null.
    // Only mint a numeric score when the selected board is strictly eligible (`eligible === true`).
    score =
      selectedBoard &&
      selectedBoard.eligible === true &&
      typeof selectedBoard.value === "number" &&
      Number.isFinite(selectedBoard.value)
        ? selectedBoard.value
        : null;
    metric =
      typeof selectedBoard?.metric === "string" && selectedBoard.metric.length > 0
        ? selectedBoard.metric
        : "points";
    metrics = sanitizePlainMetrics(selectedBoard?.metrics);
    levels = Array.isArray(watchResult.levels) ? watchResult.levels : [];
    combat = sanitizeCombat(watchResult.combat);
    ramWatchId = typeof watchResult.descriptorId === "string" && watchResult.descriptorId ? watchResult.descriptorId : null;
    ramWatchSha256 =
      typeof watchResult.descriptorSha256 === "string" && SHA256_RE.test(watchResult.descriptorSha256)
        ? watchResult.descriptorSha256
        : null;
    verificationTier = verifyCheckpoints === false || !watchIsPinned ? "verified_ram_watch" : "verified_replay";
    abi = verificationTier === "verified_ram_watch" ? "id.vm-watch/v1" : "id.vm-replay/v1";
  } else {
    const spec = getBoardSpec(appId, selectedBoardId, {
      systemId,
      allowDynamic: true,
      allowCustomBoardId: true,
    });
    sortDirection = spec?.direction === "asc" ? "asc" : "desc";
    score = null;
    metric = "frames";
    metrics = { totalFrames: replayRes.totalFrames };
    boards = [];
    levels = [];
    combat = null;
    verificationTier = "verified_replay";
    abi = "id.vm-replay/v1";
  }

  // 11. Fail closed if issuer or Ed25519 signer is unavailable — NEVER emit an unsigned receipt.
  const signRunReceipt =
    typeof env?.signRunReceipt === "function"
      ? env.signRunReceipt
      : typeof env?.RUN_SERVICES?.signRunReceipt === "function"
        ? env.RUN_SERVICES.signRunReceipt
        : null;
  const issuer = env?.RUN_ISSUER ?? env?.RUN_SERVICES?.RUN_ISSUER ?? null;
  if (!signRunReceipt || !issuer || !matchesRunIssuer(issuer, issuer)) {
    return failResult(
      "issuer_unavailable",
      "Ed25519 run receipt issuer/signer is unavailable; refusing to mint unsigned receipt.",
      { replayed: true },
    );
  }

  const finalStateHash = replayRes.finalStateSha256 ?? replayRes.finalFbSha256;
  if (typeof finalStateHash !== "string" || !SHA256_RE.test(finalStateHash)) {
    return failResult("state_mismatch", "Replay did not produce a valid 64-hex finalStateHash.", { replayed: true });
  }

  const evidenceSha256 = sha256HexSync(canonicalRunJson(evidencePayload));
  const playerId = extractPlayerId(owner, effectiveHeader);
  const runId =
    typeof effectiveHeader?.runId === "string" && effectiveHeader.runId.length > 0
      ? effectiveHeader.runId
      : `vm_${evidenceSha256.slice(0, 24)}`;
  const buildSha256 =
    typeof effectiveHeader?.buildSha256 === "string" && SHA256_RE.test(effectiveHeader.buildSha256)
      ? effectiveHeader.buildSha256
      : (rec.coreWasmSha256 ? actualCoreSha256 : rec.cartridgeSha256);
  const verifiedCoreSha256 =
    actualCoreSha256 && (rec.coreWasmSha256 !== null || buildSha256 === actualCoreSha256)
      ? actualCoreSha256
      : null;
  const settingsHash =
    typeof effectiveHeader?.settingsHash === "string" && effectiveHeader.settingsHash.length > 0
      ? effectiveHeader.settingsHash
      : sha256HexSync(canonicalRunJson(effectiveHeader?.settings ?? {}));
  const startedAt = Number.isSafeInteger(effectiveHeader?.startedAt) ? effectiveHeader.startedAt : 0;
  const effectiveReceivedAt = Number.isSafeInteger(receivedAt) ? receivedAt : Date.now();
  const lastFrameNow = Array.isArray(snapFrames) && snapFrames.length > 0 ? snapFrames.at(-1)?.nowMs : null;
  const elapsedMs =
    Number.isSafeInteger(lastFrameNow) && Number.isSafeInteger(effectiveHeader?.startedAt)
      ? Math.max(0, lastFrameNow - effectiveHeader.startedAt)
      : Math.round((replayRes.totalFrames * 1000) / 60);
  const seed =
    typeof effectiveHeader?.seed === "string"
      ? effectiveHeader.seed
      : String(rec.seed ?? 0);
  const offline = Boolean(effectiveHeader?.offline);

  const details = {
    format: "id.run.receipt/v1",
    issuer,
    mode: "replay",
    runId,
    appId,
    ...(verifiedSourceAppId ? { sourceAppId: verifiedSourceAppId } : {}),
    playerId,
    boardId: selectedBoardId,
    sortDirection,
    score,
    metric,
    metrics,
    settingsHash,
    buildSha256,
    cartridgeSha256: rec.cartridgeSha256,
    ...(verifiedCoreSha256 ? { coreWasmSha256: verifiedCoreSha256 } : {}),
    finalStateHash,
    evidenceSha256,
    abi,
    systemId,
    verificationTier,
    ...(ramWatchId ? { ramWatchId } : {}),
    ...(ramWatchSha256 ? { ramWatchSha256 } : {}),
    ...(levels.length > 0 ? { levels } : {}),
    ...(combat ? { combat } : {}),
    startedAt,
    receivedAt: effectiveReceivedAt,
    elapsedMs,
    seed,
    replayUrl: "/try/runs/" + runId + "?format=html",
  };

  let receipt;
  try {
    const resultId = sha256HexSync(canonicalRunJson(details));
    const signed = { ...details, resultId };
    const signature = await signRunReceipt(canonicalRunJson(signed));
    if (
      signature?.algorithm !== "Ed25519" ||
      typeof signature.keyId !== "string" ||
      !SHA256_RE.test(signature.keyId) ||
      typeof signature.signature !== "string" ||
      !ED25519_SIG_RE.test(signature.signature)
    ) {
      return failResult("signature_failed", "Signer returned an invalid Ed25519 signature.", { replayed: true });
    }
    receipt = { ...signed, signature };
  } catch (err) {
    return failResult(
      "signature_failed",
      err instanceof Error ? err.message : "Failed to sign VM run receipt.",
      { replayed: true },
    );
  }

  return {
    ok: true,
    verified: true,
    replayed: true,
    status: "verified",
    trust: "verified",
    verificationTier,
    systemId,
    cartridgeSha256: rec.cartridgeSha256,
    ...(verifiedCoreSha256 ? { coreWasmSha256: verifiedCoreSha256 } : {}),
    boardId: selectedBoardId,
    sortDirection,
    score,
    metric,
    metrics,
    boards,
    levels,
    combat,
    finalStateHash,
    offline,
    receipt,
    resultId: receipt.resultId,
    ...(useWasmInterpreter ? { backend: "wasm-interpreter" } : {}),
    ...(ramWatchId ? { ramWatchId } : {}),
    ...(ramWatchSha256 ? { ramWatchSha256 } : {}),
  };
}
