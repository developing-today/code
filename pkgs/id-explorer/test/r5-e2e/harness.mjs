// Shared opaque-box E2E test harness for Round 5 (F2–F12).
// Provides contract module loading, all-25-VM adapter & WASM helpers,
// DO/D1/R2/Ed25519 backend harnesses, upgraded Fake DOM, and isolated Python helpers.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath, pathToFileURL } from "node:url";

import * as liveSessionApi from "../../../id/examples/roc-web-wasm/web/live-session.mjs";
import { defaultRegistry } from "../../platforms/system-registry.mjs";
export { liveSessionApi };
const { canonicalRunJson, sha256HexSync } = liveSessionApi;
import { leagueResponse } from "../../src/league.mjs";
import { runServices } from "../../src/run-evidence.mjs";
import { routeRuns, runsPublicSchemaSql, serveRuns } from "../../src/runs.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
export const ID_EXPLORER_ROOT = resolve(HERE, "../..");
export const REPO_ROOT = resolve(ID_EXPLORER_ROOT, "../..");

// ---------------------------------------------------------------------------
// 1. Path & Opaque-Box Contract Module Helpers
// ---------------------------------------------------------------------------

export function resolveExplorerPath(relPath) {
  return resolve(ID_EXPLORER_ROOT, relPath);
}

export function fileExists(relPath) {
  return existsSync(resolveExplorerPath(relPath));
}

export async function readExplorerFile(relPath) {
  return readFile(resolveExplorerPath(relPath), "utf8");
}

export async function readExplorerBytes(relPath) {
  const buf = await readFile(resolveExplorerPath(relPath));
  return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
}

/**
 * Dynamically imports a contracted module relative to pkgs/id-explorer/.
 * Throws a descriptive AssertionError if the file does not exist or any
 * required public export is missing. Never skips or swallows errors.
 */
export async function loadContractModule(relPath, requiredExports = []) {
  const abs = resolveExplorerPath(relPath);
  if (!existsSync(abs)) {
    throw new assert.AssertionError({
      message: `Contract module not yet implemented: ${relPath} (expected at ${abs})`,
      operator: "fileExists",
    });
  }
  const mod = await import(pathToFileURL(abs).href);
  for (const name of requiredExports) {
    if (!(name in mod) || mod[name] === undefined) {
      throw new assert.AssertionError({
        message: `Missing contracted export "${name}" in ${relPath}. Available exports: [${Object.keys(mod).join(", ")}]`,
        operator: "hasExport",
      });
    }
  }
  return mod;
}

/**
 * Loads the self-contained DISCOVERY_HELPERS block (isReplayCapable, replayOverlayURL, etc.)
 * from store/store.mjs without triggering browser-only staged imports (../player/midway.mjs).
 */
export async function loadStoreDiscoveryHelpers() {
  const src = await readExplorerFile("store/store.mjs");
  const startMarker = "// BEGIN_DISCOVERY_HELPERS";
  const endMarker = "// END_DISCOVERY_HELPERS";
  const start = src.indexOf(startMarker);
  const end = src.indexOf(endMarker, start);
  assert.ok(start >= 0 && end > start, "Could not locate DISCOVERY_HELPERS markers in store/store.mjs");
  const code =
    src.slice(start, end) +
    "\nexport { isReplayCapable, replayOverlayURL, isNonAppItem, REPLAY_EXCLUDED_IDS };";
  return import("data:text/javascript;base64," + Buffer.from(code, "utf8").toString("base64"));
}

/**
 * Strips JavaScript single-line (`//...`) and multi-line (`/*...* /`) comments
 * while preserving string literals (`'...'`, `"..."`, `` `...` ``).
 */
export function stripJsComments(src) {
  const s = String(src ?? "");
  let out = "";
  let i = 0;
  while (i < s.length) {
    const ch = s[i];
    const next = s[i + 1];
    if (ch === "'" || ch === '"' || ch === "`") {
      const quote = ch;
      out += ch;
      i += 1;
      while (i < s.length) {
        const c = s[i];
        out += c;
        i += 1;
        if (c === "\\" && i < s.length) {
          out += s[i];
          i += 1;
        } else if (c === quote) {
          break;
        }
      }
      continue;
    }
    if (ch === "/" && next === "/") {
      i += 2;
      while (i < s.length && s[i] !== "\n") i += 1;
      continue;
    }
    if (ch === "/" && next === "*") {
      i += 2;
      while (i < s.length && !(s[i] === "*" && s[i + 1] === "/")) {
        if (s[i] === "\n") out += "\n";
        i += 1;
      }
      i += 2;
      continue;
    }
    out += ch;
    i += 1;
  }
  return out;
}

/**
 * Strips HTML comments (`<!-- ... -->`) from an HTML source string.
 */
export function stripHtmlComments(src) {
  return String(src ?? "").replace(/<!--[\s\S]*?-->/g, "");
}

/**
 * Seeds `document.body` from an HTML file's `<body>` preserving full DOM nesting,
 * attributes (including boolean attributes), and text nodes while skipping
 * `<script>`, `<style>`, `<noscript>`, and HTML comments.
 */
const VOID_HTML_TAGS = new Set([
  "area",
  "base",
  "br",
  "col",
  "embed",
  "hr",
  "img",
  "input",
  "link",
  "meta",
  "param",
  "source",
  "track",
  "wbr",
]);

export function seedDomFromHtmlBody(document, htmlText) {
  const bodyMatch = String(htmlText ?? "").match(/<body([^>]*)>([\s\S]*?)<\/body>/i);
  if (bodyMatch && bodyMatch[1]) {
    const bodyAttrRe = /([a-zA-Z0-9_:-]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?/g;
    let bm;
    while ((bm = bodyAttrRe.exec(bodyMatch[1])) !== null) {
      const k = bm[1];
      if (!k || k === "/") continue;
      const v = bm[2] ?? bm[3] ?? bm[4] ?? "";
      document.body.setAttribute(k, v);
    }
  }
  const rawBody = bodyMatch ? bodyMatch[2] : String(htmlText ?? "");
  const cleaned = stripHtmlComments(rawBody)
    .replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi, "")
    .replace(/<style\b[^>]*>[\s\S]*?<\/style>/gi, "")
    .replace(/<noscript\b[^>]*>[\s\S]*?<\/noscript>/gi, "");

  const stack = [document.body];
  const tokenRe = /<(\/)?([a-z][a-z0-9-]*)([^>]*?)>|([^<]+)/gi;
  let m;
  while ((m = tokenRe.exec(cleaned)) !== null) {
    if (m[4] !== undefined) {
      const text = m[4];
      if (text.trim().length > 0 && stack.length > 1) {
        stack[stack.length - 1].appendChild(document.createTextNode(text));
      }
      continue;
    }
    const isClose = Boolean(m[1]);
    const tag = m[2].toLowerCase();
    const attrsStr = m[3] || "";
    if (isClose) {
      for (let i = stack.length - 1; i >= 1; i--) {
        if (stack[i].tagName.toLowerCase() === tag) {
          stack.length = i;
          break;
        }
      }
      continue;
    }
    const selfClosing = /\/\s*$/.test(attrsStr) || VOID_HTML_TAGS.has(tag);
    const cleanAttrs = attrsStr.replace(/\/\s*$/, "");
    const el = document.createElement(tag);
    const attrRe = /([a-zA-Z0-9_:-]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+)))?/g;
    let am;
    while ((am = attrRe.exec(cleanAttrs)) !== null) {
      const k = am[1];
      if (!k || k === "/") continue;
      const v = am[2] ?? am[3] ?? am[4] ?? "";
      el.setAttribute(k, v);
    }
    stack[stack.length - 1].appendChild(el);
    if (!selfClosing) {
      stack.push(el);
    }
  }
}

const VIRTUAL_STORE_RUNTIME_SHIM = `
export class WebWasmApp {
  static async load(_url) {
    let ids = [];
    let selectedId = "";
    let launchedId = "";
    return {
      snapshot() {
        return selectedId;
      },
      update(_kind, cmd) {
        const s = String(cmd ?? "");
        if (s === "clear") {
          ids = [];
          selectedId = "";
        } else if (s.startsWith("add\\t")) {
          const id = s.split("\\t")[1] ?? "";
          if (id) {
            ids.push(id);
            if (!selectedId) selectedId = id;
          }
        } else if (s.startsWith("select\\t")) {
          const id = s.split("\\t")[1] ?? "";
          if (ids.includes(id)) selectedId = id;
        } else if (s === "prev" && ids.length) {
          const i = ids.indexOf(selectedId);
          selectedId = ids[(i <= 0 ? ids.length : i) - 1];
        } else if (s === "next" && ids.length) {
          const i = ids.indexOf(selectedId);
          selectedId = ids[(i + 1) % ids.length];
        } else if (s === "launch") {
          launchedId = selectedId;
        }
      },
      records() {
        return { launch: launchedId || selectedId };
      },
    };
  }
}
`;

/**
 * Bundles and dynamically imports store/store.mjs in memory using esbuild with a
 * staged shim plugin resolving staged-only imports (midway.mjs, virtual runtime.mjs
 * WebWasmApp state shim, device-id.mjs) without writing anything to disk.
 */
export async function loadBundledStoreModule(cacheTag = "default") {
  const esbuildPath = resolve(ID_EXPLORER_ROOT, "node_modules/esbuild/lib/main.js");
  const esbuild = await import(pathToFileURL(esbuildPath).href);
  let result;
  try {
    result = await esbuild.build({
      entryPoints: [resolve(ID_EXPLORER_ROOT, "store/store.mjs")],
      bundle: true,
      format: "esm",
      platform: "browser",
      write: false,
      plugins: [
        {
          name: "r5-e2e-staged-shims",
          setup(b) {
            b.onResolve({ filter: /\/midway\.mjs$/ }, () => ({
              path: resolve(REPO_ROOT, "pkgs/id/examples/roc-web-wasm/web/midway.mjs"),
            }));
            b.onResolve({ filter: /\/runtime\.mjs$/ }, (args) => {
              if (args.path === "./runtime.mjs") {
                return {
                  path: "r5-e2e-runtime-shim.mjs",
                  namespace: "r5-e2e-runtime-shim",
                };
              }
              return {
                path: resolve(REPO_ROOT, "pkgs/id/examples/roc-web-wasm/web/runtime.mjs"),
              };
            });
            b.onLoad({ filter: /.*/, namespace: "r5-e2e-runtime-shim" }, () => ({
              contents: VIRTUAL_STORE_RUNTIME_SHIM,
              loader: "js",
            }));
            b.onResolve({ filter: /^\/try\/store\/device-id\.mjs$/ }, () => ({
              path: resolve(ID_EXPLORER_ROOT, "store/device-id.mjs"),
            }));
            b.onResolve({ filter: /\.\.\/(live\/river|player\/club\/openings)\.mjs$/ }, (args) => ({
              path: args.path,
              external: true,
            }));
          },
        },
      ],
    });
  } finally {
    if (typeof esbuild.stop === "function") {
      await esbuild.stop();
    }
  }
  assert.ok(result.outputFiles?.length > 0, "esbuild must emit bundled store/store.mjs output");
  const code = `/* r5-store:${cacheTag} */\n` + result.outputFiles[0].text;
  return import("data:text/javascript;base64," + Buffer.from(code, "utf8").toString("base64"));
}

/**
 * Reads the RGBA framebuffer Uint8Array from a Contract #3 adapter via getFrame().
 */
export function getFrameRgba(adapter) {
  assert.equal(typeof adapter?.getFrame, "function", "Contract #3 adapter must implement getFrame()");
  const frame = adapter.getFrame();
  assert.ok(
    frame && frame.rgba instanceof Uint8Array && frame.rgba.length > 0,
    "adapter.getFrame().rgba must be a non-empty Uint8Array",
  );
  return frame.rgba;
}

/**
 * Unwraps upsertPersonalBestRecord() whether it returns { ok, envelope } or a direct envelope.
 */
export function unwrapPbUpsert(res, label = "upsertPersonalBestRecord") {
  assert.ok(res && typeof res === "object", `${label} must return an object`);
  if (Object.hasOwn(res, "ok")) {
    assert.equal(res.ok, true, `${label} failed: ${JSON.stringify(res)}`);
    assert.ok(res.envelope && typeof res.envelope === "object", `${label} missing .envelope`);
    return res.envelope;
  }
  assert.equal(res.schema, "id.vm-pb/v1", `${label} returned non-PB envelope`);
  return res;
}

/**
 * Verifies PROJECT.md Contract #2 methods on a createRecordedAdapter() wrapper so
 * missing methods always fail with an explicit AssertionError instead of TypeError.
 */
export function assertRecordedAdapterContract(wrapped) {
  for (const m of [
    "getReplayRecording",
    "exportReplayJson",
    "listCheckpoints",
    "seekToFrame",
    "getLiveWatchHud",
    "getTelemetryEvents",
  ]) {
    assert.equal(
      typeof wrapped?.[m],
      "function",
      `createRecordedAdapter() missing PROJECT.md Contract #2 method '${m}()'`,
    );
  }
  return wrapped;
}

// ---------------------------------------------------------------------------
// 2. All-25-VM Constants, Fixtures, Adapters & WASM Inspection Helpers
// ---------------------------------------------------------------------------

export const NATIVE_WASM_SYSTEMS = Object.freeze(["wasm4", "microw8"]);

export const ALL_25_SYSTEMS = Object.freeze([
  "wasm4",
  "chip8",
  "superchip",
  "xochip",
  "tic80",
  "uxn",
  "zmachine",
  "glulx",
  "pico8",
  "microw8",
  "pyxel",
  "vircon32",
  "liko12",
  "zzt",
  "makecode-arcade",
  "lowres-nx",
  "nes",
  "gb",
  "gbc",
  "gba",
  "dos",
  "snes",
  "genesis",
  "psx",
  "n64",
]);

export const ALL_23_ZIG_SYSTEMS = Object.freeze(
  ALL_25_SYSTEMS.filter((s) => !NATIVE_WASM_SYSTEMS.includes(s)),
);

export const FANTASY_VAR_SYSTEMS = Object.freeze([
  "pico8",
  "tic80",
  "liko12",
  "pyxel",
  "lowres-nx",
]);

export const LARGE_SNAPSHOT_SYSTEMS = Object.freeze(["dos", "vircon32", "psx", "n64"]);

export const CORE_WASM_REL_ALL_23 = Object.freeze({
  chip8: "chip8/core/chip8_core.wasm",
  superchip: "chip8/core/chip8_core.wasm",
  xochip: "chip8/core/chip8_core.wasm",
  tic80: "tic80/core/tic80_core.wasm",
  uxn: "uxn/core/uxn_core.wasm",
  zmachine: "zmachine/core/zmachine_core.wasm",
  glulx: "glulx/core/glulx_core.wasm",
  pico8: "pico8/core/pico8_core.wasm",
  pyxel: "pyxel/core/pyxel_core.wasm",
  vircon32: "vircon32/core/vircon32_core.wasm",
  liko12: "liko12/core/liko12_core.wasm",
  zzt: "zzt/core/zzt_core.wasm",
  "makecode-arcade": "makecode-arcade/core/makecode_arcade_core.wasm",
  "lowres-nx": "lowres-nx/core/lowres_nx_core.wasm",
  nes: "nes/core/nes_core.wasm",
  gb: "gb/core/gb_core.wasm",
  gbc: "gb/core/gb_core.wasm",
  gba: "gba/core/gba_core.wasm",
  dos: "dos/core/dos_core.wasm",
  snes: "snes/core/snes_core.wasm",
  genesis: "genesis/core/genesis_core.wasm",
  psx: "psx/core/psx_core.wasm",
  n64: "n64/core/n64_core.wasm",
});

export const POSITIVE_FIXTURES = Object.freeze({
  wasm4: "wasm4/beacon.wasm",
  microw8: "microw8/beacon.wasm",
  chip8: "chip8/base_smoke.ch8",
  superchip: "chip8/schip_hires_smoke.ch8",
  xochip: "chip8/xochip_dualplane_smoke.ch8",
  tic80: "tic80/beacon.tic",
  pico8: "pico8/beacon.p8",
  liko12: "liko12/scout.lk12",
  pyxel: "pyxel/beacon.pyxapp",
  "lowres-nx": "lowres-nx/starbox.nx",
  uxn: "uxn/beacon.rom",
  vircon32: "vircon32/beacon.v32",
  zzt: "zzt/beacon_hall.zzt",
  "makecode-arcade": "makecode-arcade/sprite_dash.mkcd",
  zmachine: "zmachine/beacon.z3",
  glulx: "glulx/beacon.ulx",
  nes: "nes/homebrew.nes",
  gb: "gb/homebrew.gb",
  gbc: "gb/homebrew.gbc",
  gba: "gba/homebrew.gba",
  dos: "dos/homebrew.com",
  snes: "snes/homebrew.sfc",
  genesis: "genesis/homebrew.md",
  psx: "psx/homebrew.exe",
  n64: "n64/homebrew.z64",
});

// Verified pre-R5 frame-2 zero-input RGBA framebuffer SHA-256 prefixes (16 hex chars)
export const PRE_R5_FB_BASELINES = Object.freeze({
  wasm4: "f428e2f9cdcd3402",
  microw8: "f2cd0c75a7654dcc",
  chip8: "0b3f040c2e25b663",
  superchip: "0b3f040c2e25b663",
  xochip: "0b3f040c2e25b663",
  tic80: "c330b6f1c4ba3708",
  pico8: "3ce54ada0027c6b2",
  liko12: "09c4745bcae1b38f",
  pyxel: "98bff8992726b683",
  "lowres-nx": "6b1a11aed7c87170",
  uxn: "2758e01bd1416449",
  vircon32: "9f02eae1bf5a52ab",
  zzt: "0a3c4820ba5e18f5",
  "makecode-arcade": "914b17f5c439cd21",
  zmachine: "fd37f50362c7223f",
  glulx: "ee3cd0529466df57",
  nes: "758e3a4e4f72f304",
  gb: "e1b49f7127ffcd27",
  gbc: "1899ec02a802fcb7",
  gba: "f83c52e7a30cd5e3",
  dos: "f7a4c50156bc5b10",
  snes: "53775e777d372ca2",
  genesis: "d286e31d81dd7863",
  psx: "71616f7589e3b9cb",
  n64: "34bf1505fa6447c6",
});

const ADAPTER_MODULE_REL = Object.freeze({
  wasm4: "platforms/adapters/wasm4.mjs",
  microw8: "platforms/adapters/microw8.mjs",
  chip8: "platforms/adapters/chip8.mjs",
  superchip: "platforms/adapters/chip8.mjs",
  xochip: "platforms/adapters/chip8.mjs",
  tic80: "platforms/adapters/tic80.mjs",
  pico8: "platforms/adapters/pico8.mjs",
  liko12: "platforms/adapters/liko12.mjs",
  pyxel: "platforms/adapters/pyxel.mjs",
  "lowres-nx": "platforms/adapters/lowres-nx.mjs",
  uxn: "platforms/adapters/uxn.mjs",
  vircon32: "platforms/adapters/vircon32.mjs",
  zzt: "platforms/adapters/zzt.mjs",
  "makecode-arcade": "platforms/adapters/makecode-arcade.mjs",
  zmachine: "platforms/adapters/zmachine.mjs",
  glulx: "platforms/adapters/glulx.mjs",
  nes: "platforms/adapters/nes.mjs",
  gb: "platforms/adapters/gb.mjs",
  gbc: "platforms/adapters/gb.mjs",
  gba: "platforms/adapters/gba.mjs",
  dos: "platforms/adapters/dos.mjs",
  snes: "platforms/adapters/snes.mjs",
  genesis: "platforms/adapters/genesis.mjs",
  psx: "platforms/adapters/psx.mjs",
  n64: "platforms/adapters/n64.mjs",
});

export function loadFixtureBytes(relPath) {
  const abs = resolveExplorerPath(join("platforms/fixtures", relPath));
  const buf = readFileSync(abs);
  return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
}

export function sha256Hex(bytes) {
  const input = typeof bytes === "string" ? Buffer.from(bytes, "utf8") : bytes;
  return createHash("sha256").update(input).digest("hex");
}

const compiledCoreModuleCache = new Map();

export function getCompiledCoreModule(systemId) {
  const coreRel = CORE_WASM_REL_ALL_23[systemId];
  assert.ok(coreRel, `No Zig core WASM path registered for systemId "${systemId}"`);
  if (!compiledCoreModuleCache.has(coreRel)) {
    const bytes = loadFixtureBytes(coreRel);
    compiledCoreModuleCache.set(coreRel, new WebAssembly.Module(bytes));
  }
  return compiledCoreModuleCache.get(coreRel);
}

/**
 * Instantiates any of the 25 VM adapters via its uniform createAdapter() export.
 * - When useCoreModule === true (for Zig VMs): passes ONLY { coreWasmModule }
 *   (plus profileId for chip8 family / systemId for gb family, and extraOpts)
 *   with ZERO raw core bytes so F2 precompiled module support is strictly verified.
 * - When useCoreModule === false: supplies core bytes using each adapter's exact
 *   option key (wasmBytes for nes, coreWasm + systemId for gb/gbc, coreWasmBytes for others).
 */
export async function createSystemAdapter(
  systemId,
  { useCoreModule = false, extraOpts = {} } = {},
) {
  const modRel = ADAPTER_MODULE_REL[systemId];
  assert.ok(modRel, `Unknown systemId: ${systemId}`);
  const mod = await loadContractModule(modRel, ["createAdapter"]);

  const opts = {};
  if (systemId === "chip8" || systemId === "superchip" || systemId === "xochip") {
    opts.profileId = systemId;
  } else if (systemId === "gb" || systemId === "gbc") {
    opts.systemId = systemId;
  }

  const coreRel = CORE_WASM_REL_ALL_23[systemId];
  if (coreRel) {
    if (useCoreModule) {
      opts.coreWasmModule = getCompiledCoreModule(systemId);
    } else {
      const coreBytes = loadFixtureBytes(coreRel);
      if (systemId === "nes") {
        opts.wasmBytes = coreBytes;
        opts.coreWasmBytes = coreBytes;
      } else if (systemId === "gb" || systemId === "gbc") {
        opts.coreWasm = coreBytes;
        opts.coreWasmBytes = coreBytes;
      } else {
        opts.coreWasmBytes = coreBytes;
      }
    }
  }

  return mod.createAdapter({ ...opts, ...extraOpts });
}

// W3C WASM section canonical ordering (section 12 DataCount appears between 9 and 10)
const WASM_SECTION_ORDER = new Map([
  [1, 1],
  [2, 2],
  [3, 3],
  [4, 4],
  [5, 5],
  [6, 6],
  [7, 7],
  [8, 8],
  [9, 9],
  [12, 10],
  [10, 11],
  [11, 12],
]);

function readUleb128(bytes, offset, limit = bytes.length) {
  let result = 0;
  let shift = 0;
  let pos = offset;
  while (pos < limit) {
    const byte = bytes[pos++];
    result |= (byte & 0x7f) << shift;
    if ((byte & 0x80) === 0) {
      return { value: result >>> 0, nextOffset: pos };
    }
    shift += 7;
    if (shift > 35) throw new Error(`Invalid uLEB128 integer at offset ${offset}`);
  }
  throw new Error(`Truncated uLEB128 integer at offset ${offset}`);
}

function encodeUleb128(value) {
  const out = [];
  let v = value >>> 0;
  do {
    let byte = v & 0x7f;
    v >>>= 7;
    if (v !== 0) byte |= 0x80;
    out.push(byte);
  } while (v !== 0);
  return out;
}

function encodeSleb128(value) {
  const out = [];
  let v = Math.trunc(value);
  let more = true;
  while (more) {
    let byte = v & 0x7f;
    v >>= 7;
    const signBit = (byte & 0x40) !== 0;
    if ((v === 0 && !signBit) || (v === -1 && signBit)) {
      more = false;
    } else {
      byte |= 0x80;
    }
    out.push(byte);
  }
  return out;
}

function encodeWasmString(str) {
  const encoded = new TextEncoder().encode(str);
  return [...encodeUleb128(encoded.length), ...encoded];
}

function encodeWasmSection(id, payload) {
  return [id, ...encodeUleb128(payload.length), ...payload];
}

const WASM_HEADER = [0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];

/**
 * Independent W3C WebAssembly binary section parser + WebAssembly.Module/Instance verifier.
 * Verifies zero section-2 imports, zero section-8 start, bounded memory, and plaza_abi_version() === 1.
 */
export function inspectWasmBinary(bytes, opts = {}) {
  const errors = [];
  const sections = [];
  let memory = null;
  let imports = [];
  let exportsList = [];
  let abiVersion = null;
  let instance = null;

  const maxCoreBytes = opts.maxCoreBytes ?? null;
  const maxMemoryBytes = opts.maxMemoryBytes ?? 64 * 1024 * 1024;

  if (!(bytes instanceof Uint8Array)) {
    return { ok: false, errors: ["Expected Uint8Array WASM binary"], sections, memory, imports, exports: exportsList, abiVersion, instance };
  }
  if (maxCoreBytes !== null && bytes.length > maxCoreBytes) {
    errors.push(`WASM core size ${bytes.length} exceeds maxCoreBytes ${maxCoreBytes}`);
  }
  if (
    bytes.length < 8 ||
    bytes[0] !== 0x00 ||
    bytes[1] !== 0x61 ||
    bytes[2] !== 0x73 ||
    bytes[3] !== 0x6d ||
    bytes[4] !== 0x01 ||
    bytes[5] !== 0x00 ||
    bytes[6] !== 0x00 ||
    bytes[7] !== 0x00
  ) {
    errors.push("Invalid or truncated WASM header (expected \\0asm version 1)");
    return { ok: false, errors, sections, memory, imports, exports: exportsList, abiVersion, instance };
  }

  let offset = 8;
  let lastOrder = 0;

  try {
    while (offset < bytes.length) {
      const sectionStart = offset;
      const id = bytes[offset++];
      const { value: size, nextOffset } = readUleb128(bytes, offset);
      offset = nextOffset;
      const payloadEnd = offset + size;
      if (payloadEnd > bytes.length) {
        errors.push(`Truncated WASM section ${id} at offset ${sectionStart}`);
        break;
      }
      sections.push({ id, offset: sectionStart, size });

      if (id !== 0) {
        const order = WASM_SECTION_ORDER.get(id);
        if (order === undefined) errors.push(`Unknown WASM section id ${id}`);
        else if (order <= lastOrder) errors.push(`Out-of-order or duplicate WASM section id ${id}`);
        else lastOrder = order;
      }

      if (id === 2) {
        errors.push("Forbidden WASM import section (section 2)");
      } else if (id === 8) {
        errors.push("Forbidden WASM start section (section 8)");
      } else if (id === 5) {
        const countRes = readUleb128(bytes, offset, payloadEnd);
        const count = countRes.value;
        let memPos = countRes.nextOffset;
        if (count !== 1) errors.push(`Expected exactly 1 WASM memory in section 5, found ${count}`);
        if (count >= 1 && memPos < payloadEnd) {
          const flags = bytes[memPos++];
          const minRes = readUleb128(bytes, memPos, payloadEnd);
          const minPages = minRes.value;
          memPos = minRes.nextOffset;
          let maxPages = null;
          if ((flags & 0x01) !== 0) {
            const maxRes = readUleb128(bytes, memPos, payloadEnd);
            maxPages = maxRes.value;
          } else {
            errors.push("Unbounded WASM memory in section 5 (flags missing max pages)");
          }
          const minBytes = minPages * 65536;
          const maxBytes = maxPages !== null ? maxPages * 65536 : null;
          memory = { count, flags, minPages, maxPages, minBytes, maxBytes };
          if (maxPages !== null && maxPages < minPages) {
            errors.push(`Invalid WASM memory bounds: maxPages (${maxPages}) < minPages (${minPages})`);
          }
          if (maxBytes !== null && maxBytes > maxMemoryBytes) {
            errors.push(`WASM memory maxBytes (${maxBytes}) exceeds maxMemoryBytes (${maxMemoryBytes})`);
          }
        }
      }
      offset = payloadEnd;
    }
  } catch (err) {
    errors.push(`WASM binary parse error: ${err.message}`);
  }

  if (memory === null) errors.push("Missing WASM memory section (section 5)");

  try {
    const mod = new WebAssembly.Module(bytes);
    imports = WebAssembly.Module.imports(mod);
    exportsList = WebAssembly.Module.exports(mod).map((e) => e.name);
    if (imports.length > 0) errors.push(`Expected 0 WASM imports, found ${imports.length}`);
    if (imports.length === 0) {
      instance = new WebAssembly.Instance(mod, {});
      if (typeof instance.exports.plaza_abi_version === "function") {
        abiVersion = instance.exports.plaza_abi_version();
        if (abiVersion !== 1) errors.push(`Expected plaza_abi_version() === 1, got ${abiVersion}`);
      } else {
        errors.push("Missing required export plaza_abi_version()");
      }
    }
  } catch (err) {
    errors.push(`WebAssembly compilation/instantiation failed: ${err.message}`);
  }

  return {
    ok: errors.length === 0,
    errors,
    sections,
    memory,
    imports,
    exports: exportsList,
    abiVersion,
    instance,
  };
}

export function buildBadImportWasm() {
  const typeSection = encodeWasmSection(1, [
    0x02,
    0x60, 0x00, 0x00,
    0x60, 0x00, 0x01, 0x7f,
  ]);
  const importSection = encodeWasmSection(2, [
    0x01,
    ...encodeWasmString("env"),
    ...encodeWasmString("probe"),
    0x00,
    0x00,
  ]);
  const funcSection = encodeWasmSection(3, [0x01, 0x01]);
  const memSection = encodeWasmSection(5, [0x01, 0x01, 0x01, 0x02]);
  const exportSection = encodeWasmSection(7, [
    0x02,
    ...encodeWasmString("memory"), 0x02, 0x00,
    ...encodeWasmString("plaza_abi_version"), 0x00, 0x01,
  ]);
  const body = [0x00, 0x41, 0x01, 0x0b];
  const codeSection = encodeWasmSection(10, [0x01, ...encodeUleb128(body.length), ...body]);
  return new Uint8Array([
    ...WASM_HEADER,
    ...typeSection,
    ...importSection,
    ...funcSection,
    ...memSection,
    ...exportSection,
    ...codeSection,
  ]);
}

export function buildStartSectionWasm() {
  const typeSection = encodeWasmSection(1, [
    0x02,
    0x60, 0x00, 0x00,
    0x60, 0x00, 0x01, 0x7f,
  ]);
  const funcSection = encodeWasmSection(3, [0x02, 0x00, 0x01]);
  const memSection = encodeWasmSection(5, [0x01, 0x01, 0x01, 0x02]);
  const exportSection = encodeWasmSection(7, [
    0x02,
    ...encodeWasmString("memory"), 0x02, 0x00,
    ...encodeWasmString("plaza_abi_version"), 0x00, 0x01,
  ]);
  const startSection = encodeWasmSection(8, [0x00]);
  const startBody = [0x00, 0x0b];
  const abiBody = [0x00, 0x41, 0x01, 0x0b];
  const codeSection = encodeWasmSection(10, [
    0x02,
    ...encodeUleb128(startBody.length), ...startBody,
    ...encodeUleb128(abiBody.length), ...abiBody,
  ]);
  return new Uint8Array([
    ...WASM_HEADER,
    ...typeSection,
    ...funcSection,
    ...memSection,
    ...exportSection,
    ...startSection,
    ...codeSection,
  ]);
}

const TELEMETRY_KIND_CODES = Object.freeze({
  score: 0,
  level: 1,
  checkpoint: 2,
  finish: 3,
  match: 4,
});

/**
 * Builds a valid minimal WASM-4 guest declaring `env.memory` (1 page) and
 * opt-in `env.id_telemetry_v1(kind: i32, boardId: i32, valueLo: i32, valueHi: i32, aux: i32)`.
 * On each update() call, emits `emitCount` telemetry event(s).
 */
export function buildWasm4TelemetryGuest({
  kind = "score",
  boardId = 0,
  value = 420,
  aux = 0,
  emitCount = 1,
} = {}) {
  const kindCode =
    typeof kind === "number" ? kind : (TELEMETRY_KIND_CODES[kind] ?? 0);
  const valBig = BigInt(Math.trunc(value));
  const valueLo = Number(BigInt.asIntN(32, valBig & 0xffffffffn));
  const valueHi = Number(BigInt.asIntN(32, (valBig >> 32n) & 0xffffffffn));
  const rawCount = emitCount === undefined ? 1 : Math.trunc(emitCount);
  const count = Math.max(0, Math.min(256, rawCount));

  const typeSection = encodeWasmSection(1, [
    0x02,
    0x60, 0x05, 0x7f, 0x7f, 0x7f, 0x7f, 0x7f, 0x00, // type 0: (i32 x 5) -> ()
    0x60, 0x00, 0x00, // type 1: () -> ()
  ]);
  const importSection = encodeWasmSection(2, [
    0x02,
    ...encodeWasmString("env"),
    ...encodeWasmString("memory"),
    0x02, 0x01, 0x01, 0x01, // bounded memory min=1 max=1
    ...encodeWasmString("env"),
    ...encodeWasmString("id_telemetry_v1"),
    0x00, 0x00, // func import type 0 -> func index 0
  ]);
  const funcSection = encodeWasmSection(3, [
    0x01, // 1 defined function (func index 1)
    0x01, // type 1
  ]);
  const exportSection = encodeWasmSection(7, [
    0x01,
    ...encodeWasmString("update"),
    0x00, 0x01, // export func index 1
  ]);

  const instrs = [0x00]; // 0 locals
  for (let i = 0; i < count; i++) {
    instrs.push(
      0x41, ...encodeSleb128(kindCode),
      0x41, ...encodeSleb128(boardId),
      0x41, ...encodeSleb128(valueLo),
      0x41, ...encodeSleb128(valueHi),
      0x41, ...encodeSleb128(aux),
      0x10, 0x00, // call func 0 (env.id_telemetry_v1)
    );
  }
  instrs.push(0x0b); // end

  const codeSection = encodeWasmSection(10, [
    0x01,
    ...encodeUleb128(instrs.length),
    ...instrs,
  ]);

  return new Uint8Array([
    ...WASM_HEADER,
    ...typeSection,
    ...importSection,
    ...funcSection,
    ...exportSection,
    ...codeSection,
  ]);
}

/**
 * Lightweight synthetic Contract #3 mock adapter with controllable RAM, storage,
 * registers, variables, and text output for opaque-box F3 RAM-watch tests.
 */
export function createSyntheticWatchMockAdapter(opts = {}) {
  const ramSize = opts.ramSize ?? 4096;
  const storageSize = opts.storageSize ?? 1024;
  const ram = new Uint8Array(ramSize);
  const storage = new Uint8Array(storageSize);
  if (opts.initialRam) ram.set(opts.initialRam, 0);
  if (opts.initialStorage) storage.set(opts.initialStorage, 0);

  const registers = { ...(opts.registers || {}) };
  const variables = new Map(Object.entries(opts.variables || {}));
  let textOutput = String(opts.textOutput ?? "");
  let halted = Boolean(opts.halted);
  let paused = false;
  let frameCount = 0;
  let loaded = true;

  const systemId = opts.systemId ?? "nes";
  const baseDesc = defaultRegistry.get(systemId) ?? defaultRegistry.get("nes");
  const profileId = opts.profileId ?? baseDesc.profileId;
  const width = opts.width ?? baseDesc.limits.width ?? 160;
  const height = opts.height ?? baseDesc.limits.height ?? 144;
  const targetHz = opts.targetHz ?? baseDesc.limits.targetHz ?? 60;
  const desc = structuredClone({
    ...baseDesc,
    systemId,
    profileId,
    limits: {
      ...baseDesc.limits,
      targetHz,
      width,
      height,
    },
  });
  const fb = new Uint8Array(width * height * 4);

  const adapter = {
    systemId,
    profileId,
    // Test helpers on mock handle (separate from Contract #3)
    _ram: ram,
    _storage: storage,
    _registers: registers,
    _variables: variables,
    setTextOutput(txt) {
      textOutput = String(txt ?? "");
    },
    setHalted(flag) {
      halted = Boolean(flag);
    },
    setVariable(name, val) {
      variables.set(String(name), val);
    },

    // Contract #3 methods
    describe() {
      return structuredClone(desc);
    },
    validate(romBytes) {
      return { ok: true, sizeBytes: romBytes?.byteLength ?? 0 };
    },
    getCapabilities() {
      return {
        stepMode: desc.capabilities.stepMode,
        targetHz,
        saveState: true,
        debugMemory: true,
        persistentStorage: true,
        textStream: true,
      };
    },
    async load(romBytes) {
      loaded = true;
      paused = false;
      frameCount = 0;
      return { ok: true, sha256: sha256Hex(romBytes instanceof Uint8Array ? romBytes : new Uint8Array(0)) };
    },
    pause() {
      paused = true;
      return { ok: true, paused };
    },
    resume() {
      paused = false;
      return { ok: true, paused };
    },
    reset() {
      frameCount = 0;
    },
    resetSameRom() {
      frameCount = 0;
    },
    eject() {
      loaded = false;
    },
    step() {
      frameCount += 1;
      return { ok: true, frameCount };
    },
    runFrame() {
      frameCount += 1;
      return { ok: true, frameCount };
    },
    tickTimer() {
      return { ok: true };
    },
    setInput() {},
    keyDown() {},
    keyUp() {},
    sendText(line) {
      textOutput += `\n${line}`;
    },
    getFrame() {
      return { width, height, rgba: fb, dirty: true };
    },
    drainAudio() {
      return [];
    },
    getDiagnostics() {
      return {
        systemId: desc.systemId,
        profileId: desc.profileId,
        executionTier: desc.compatibility.tier,
        frameCount,
        paused,
        loaded,
        stepMode: desc.capabilities.stepMode,
        halted,
      };
    },
    getDebugState() {
      return {
        loaded,
        halted,
        frameCount,
        memorySize: ram.length,
        registers: { ...registers },
        flags: { halted },
      };
    },
    readMemory(offset, length) {
      if (!loaded || !Number.isFinite(offset) || !Number.isFinite(length) || offset < 0 || length <= 0 || offset >= ram.length) {
        return new Uint8Array(0);
      }
      const end = Math.min(ram.length, Math.trunc(offset) + Math.trunc(length));
      return ram.slice(Math.trunc(offset), end);
    },
    readMemoryDomain(domain, offset, length) {
      const buf = domain === "storage" ? storage : ram;
      if (!loaded || !Number.isFinite(offset) || !Number.isFinite(length) || offset < 0 || length <= 0 || offset >= buf.length) {
        return new Uint8Array(0);
      }
      const end = Math.min(buf.length, Math.trunc(offset) + Math.trunc(length));
      return buf.slice(Math.trunc(offset), end);
    },
    getDiskBuffer() {
      return storage.slice();
    },
    getMemoryCard() {
      return storage.slice();
    },
    readVariable(name) {
      if (typeof name !== "string" || !variables.has(name)) return undefined;
      return variables.get(name);
    },
    getTextOutput() {
      return textOutput;
    },
    snapshot() {
      return {
        ok: true,
        envelope: {
          schema: "id.vm-save/v1",
          systemId,
          profileId,
          payload: {
            frameCount,
            ramHex: Buffer.from(ram).toString("hex"),
          },
        },
      };
    },
    restore(snap) {
      const env = snap?.envelope ?? snap;
      if (!env?.payload?.ramHex) return { ok: false };
      const bytes = Buffer.from(env.payload.ramHex, "hex");
      ram.set(bytes.subarray(0, ram.length), 0);
      frameCount = env.payload.frameCount ?? 0;
      return { ok: true };
    },
    dispose() {
      loaded = false;
    },
  };

  return adapter;
}

// ---------------------------------------------------------------------------
// 3. DO / D1 / R2 / Ed25519 Backend Mocks
// ---------------------------------------------------------------------------

function bindSqliteArg(value) {
  return value instanceof ArrayBuffer ? new Uint8Array(value) : value;
}

function convertRowBuffers(row) {
  return Object.fromEntries(
    Object.entries(row).map(([key, value]) => [
      key,
      value instanceof Uint8Array ? value.slice().buffer : value,
    ]),
  );
}

/**
 * Wraps node:sqlite DatabaseSync(':memory:') matching Cloudflare DO storage.sql.exec().
 */
export function createMockCatalogDb() {
  const db = new DatabaseSync(":memory:");
  return {
    db,
    sql: {
      exec(query, ...args) {
        const bound = args.map(bindSqliteArg);
        let rows = [];
        if (bound.length === 0 && /;\s*\S/.test(query.trim())) {
          db.exec(query);
        } else {
          rows = db.prepare(query).all(...bound).map(convertRowBuffers);
        }
        return {
          toArray: () => rows,
          one: () => {
            if (rows.length !== 1) throw new Error(`Expected 1 row, got ${rows.length}`);
            return rows[0];
          },
          [Symbol.iterator]() {
            return rows[Symbol.iterator]();
          },
        };
      },
    },
    transactionSync(fn) {
      db.exec("BEGIN");
      try {
        const result = fn();
        db.exec("COMMIT");
        return result;
      } catch (error) {
        db.exec("ROLLBACK");
        throw error;
      }
    },
    close: () => db.close(),
  };
}

function createMockRunsOwnerStorage() {
  const base = createMockCatalogDb();
  const kv = new Map();
  let alarm = null;
  return {
    ...base,
    async get(key) {
      return kv.get(key);
    },
    async put(key, value) {
      kv.set(key, value);
    },
    async delete(key) {
      return kv.delete(key);
    },
    async getAlarm() {
      return alarm;
    },
    async setAlarm(ts) {
      alarm = ts;
    },
    async deleteAlarm() {
      alarm = null;
    },
  };
}

/**
 * In-memory Cloudflare D1 mock backed by node:sqlite DatabaseSync(':memory:').
 */
export function createMockD1(initSchemas = true) {
  const db = new DatabaseSync(":memory:");
  if (initSchemas) {
    for (const stmt of runsPublicSchemaSql) {
      db.exec(stmt);
    }
  }
  return {
    db,
    async batch(stmts) {
      db.exec("BEGIN");
      try {
        const results = [];
        for (const s of stmts) {
          results.push(await s.run());
        }
        db.exec("COMMIT");
        return results;
      } catch (err) {
        try {
          db.exec("ROLLBACK");
        } catch (rbErr) {
          void rbErr;
        }
        throw err;
      }
    },
    prepare(sql) {
      const make = (args) => ({
        async run() {
          const bound = args.map(bindSqliteArg);
          const info = db.prepare(sql).run(...bound);
          return {
            success: true,
            meta: { changes: Number(info.changes ?? 0) },
            changes: Number(info.changes ?? 0),
          };
        },
        async all() {
          const bound = args.map(bindSqliteArg);
          return { results: db.prepare(sql).all(...bound) };
        },
        async first(colName) {
          const bound = args.map(bindSqliteArg);
          const row = db.prepare(sql).get(...bound) ?? null;
          if (row === null) return null;
          if (colName !== undefined) return Object.hasOwn(row, colName) ? row[colName] : null;
          return row;
        },
      });
      return {
        ...make([]),
        bind: (...args) => make(args),
      };
    },
    close: () => db.close(),
  };
}

/**
 * In-memory Cloudflare R2 bucket mock computing real SHA-256 ArrayBuffer checksums
 * (required by src/runs.mjs and src/run-evidence.mjs).
 */
export function createMockR2Bucket() {
  const r2Map = new Map();

  function toBytes(value) {
    if (value instanceof Uint8Array) return value.slice();
    if (value instanceof ArrayBuffer) return new Uint8Array(value).slice();
    if (typeof value === "string") return new TextEncoder().encode(value);
    if (ArrayBuffer.isView(value)) {
      return new Uint8Array(value.buffer, value.byteOffset, value.byteLength).slice();
    }
    return new TextEncoder().encode(String(value ?? ""));
  }

  return {
    store: r2Map,
    async put(key, value, options = {}) {
      if (options?.onlyIf?.etagDoesNotMatch === "*" && r2Map.has(key)) {
        return null;
      }
      const bytes = toBytes(value);
      const digestBuf = createHash("sha256").update(bytes).digest();
      const digestHex = digestBuf.toString("hex");
      if (options?.sha256 !== undefined) {
        const expectedHex =
          typeof options.sha256 === "string"
            ? options.sha256.toLowerCase()
            : Buffer.from(
                options.sha256 instanceof ArrayBuffer
                  ? new Uint8Array(options.sha256)
                  : options.sha256,
              ).toString("hex");
        if (expectedHex !== digestHex) {
          throw new Error(`R2 put checksum mismatch for ${key}: expected ${expectedHex}, got ${digestHex}`);
        }
      }
      const sha256Ab = digestBuf.buffer.slice(
        digestBuf.byteOffset,
        digestBuf.byteOffset + digestBuf.byteLength,
      );
      const entry = {
        key,
        bytes,
        size: bytes.byteLength,
        etag: digestHex,
        checksums: { sha256: sha256Ab },
        customMetadata: options.customMetadata ? { ...options.customMetadata } : {},
        httpMetadata: options.httpMetadata ? { ...options.httpMetadata } : {},
      };
      r2Map.set(key, entry);
      return {
        key: entry.key,
        size: entry.size,
        etag: entry.etag,
        checksums: { sha256: entry.checksums.sha256.slice(0) },
        customMetadata: { ...entry.customMetadata },
        httpMetadata: { ...entry.httpMetadata },
      };
    },
    async get(key) {
      const entry = r2Map.get(key);
      if (!entry) return null;
      return {
        key: entry.key,
        body: true,
        size: entry.size,
        etag: entry.etag,
        checksums: { sha256: entry.checksums.sha256.slice(0) },
        customMetadata: { ...entry.customMetadata },
        httpMetadata: { ...entry.httpMetadata },
        async arrayBuffer() {
          return entry.bytes.slice().buffer;
        },
        async text() {
          return new TextDecoder().decode(entry.bytes);
        },
        async json() {
          return JSON.parse(new TextDecoder().decode(entry.bytes));
        },
      };
    },
    async head(key) {
      const entry = r2Map.get(key);
      if (!entry) return null;
      return {
        key: entry.key,
        size: entry.size,
        etag: entry.etag,
        checksums: { sha256: entry.checksums.sha256.slice(0) },
        customMetadata: { ...entry.customMetadata },
        httpMetadata: { ...entry.httpMetadata },
      };
    },
    async delete(key) {
      if (Array.isArray(key)) {
        for (const k of key) r2Map.delete(k);
      } else {
        r2Map.delete(key);
      }
    },
    async list({ prefix = "", cursor = undefined, limit = 1000, delimiter = undefined } = {}) {
      const allKeys = [...r2Map.keys()].filter((k) => k.startsWith(prefix)).sort();
      let startIdx = 0;
      if (cursor) {
        const idx = allKeys.indexOf(cursor);
        startIdx = idx >= 0 ? idx + 1 : 0;
      }
      const objects = [];
      const delimitedPrefixesSet = new Set();
      let lastKey = null;
      let truncated = false;

      for (let i = startIdx; i < allKeys.length; i++) {
        const k = allKeys[i];
        if (delimiter) {
          const rest = k.slice(prefix.length);
          const dIdx = rest.indexOf(delimiter);
          if (dIdx >= 0) {
            delimitedPrefixesSet.add(prefix + rest.slice(0, dIdx + delimiter.length));
            continue;
          }
        }
        if (objects.length >= limit) {
          truncated = true;
          break;
        }
        const entry = r2Map.get(k);
        objects.push({
          key: k,
          size: entry.size,
          etag: entry.etag,
          checksums: { sha256: entry.checksums.sha256.slice(0) },
          customMetadata: { ...entry.customMetadata },
          httpMetadata: { ...entry.httpMetadata },
        });
        lastKey = k;
      }

      return {
        objects,
        truncated,
        cursor: truncated ? lastKey : undefined,
        delimitedPrefixes: [...delimitedPrefixesSet].sort(),
      };
    },
  };
}

/**
 * Authentic WebCrypto Ed25519 runServices backed by src/run-evidence.mjs.
 */
export function createMockEd25519RunServices(
  origin = "https://id.test",
  bucket = createMockR2Bucket(),
) {
  const kvMap = new Map();
  const kvStorage = {
    async get(key) {
      return kvMap.get(key);
    },
    async put(key, value) {
      kvMap.set(key, value);
    },
    async transaction(fn) {
      return fn(kvStorage);
    },
  };
  return runServices(kvStorage, bucket, origin);
}

/**
 * Full integrated League + Runs + D1 + R2 + Ed25519 test environment with automatic
 * t.after cleanup. leaguePost always sets exact UTF-8 content-length and origin.
 */
export function createLeaderboardRunsEnv(t, opts = {}) {
  const origin = opts.origin ?? "https://id.test";
  const leagueStorage = createMockCatalogDb();
  const d1 = createMockD1(true);
  const packages = createMockR2Bucket();
  const graphBlobs = createMockR2Bucket();
  const services = createMockEd25519RunServices(origin, packages);
  const ownerStates = new Map();

  const env = {
    GRAPH: d1,
    PACKAGES: packages,
    GRAPH_BLOBS: graphBlobs,
    RUN_ISSUER: services.RUN_ISSUER,
    runKey: services.runKey,
    signRunReceipt: services.signRunReceipt,
    verifyRunReceipt: services.verifyRunReceipt,
    publishRunEvidence: services.publishRunEvidence,
    RUN_SERVICES: services,
    RUN_VALIDATORS: opts.runValidators ?? {},
    ...(opts.extraEnv || {}),
  };

  env.STORE = {
    idFromName(name) {
      return { name, toString: () => name };
    },
    get(id) {
      const key = id.toString();
      let ownerState = ownerStates.get(key);
      if (!ownerState) {
        ownerState = { id, storage: createMockRunsOwnerStorage() };
        ownerStates.set(key, ownerState);
      }
      return {
        fetch: (urlOrReq, init) => {
          const req = urlOrReq instanceof Request ? urlOrReq : new Request(urlOrReq, init);
          return serveRuns(ownerState, env, req);
        },
      };
    },
  };

  if (t && typeof t.after === "function") {
    t.after(() => {
      leagueStorage.close();
      d1.close();
      for (const st of ownerStates.values()) {
        st.storage.close();
      }
      ownerStates.clear();
    });
  }

  function makeLeagueActor(index = 1, extra = {}) {
    const n = Math.max(1, Math.trunc(index));
    return {
      id: `u-${n.toString(16).padStart(64, "0")}`,
      guest: false,
      ...extra,
    };
  }

  function buildQueryString(queryParams) {
    if (!queryParams) return "";
    if (typeof queryParams === "string") {
      return queryParams.startsWith("?") ? queryParams : `?${queryParams}`;
    }
    const params = new URLSearchParams();
    for (const [k, v] of Object.entries(queryParams)) {
      if (v === undefined || v === null) continue;
      if (Array.isArray(v)) {
        for (const item of v) params.append(k, String(item));
      } else {
        params.set(k, String(v));
      }
    }
    const qs = params.toString();
    return qs ? `?${qs}` : "";
  }

  async function leagueGet(queryParams, { viewer = null, expectedStatus = 200, headers = {} } = {}) {
    const qs = buildQueryString(queryParams);
    const req = new Request(`${origin}/try/league/api${qs}`, {
      method: "GET",
      headers: { origin, ...headers },
    });
    const res = await leagueResponse(req, leagueStorage, viewer, () => true, env);
    const body = await res.json().catch(() => null);
    if (expectedStatus !== null) {
      assert.equal(
        res.status,
        expectedStatus,
        `GET /try/league/api${qs} expected HTTP ${expectedStatus}, got ${res.status}: ${JSON.stringify(body)}`,
      );
    }
    return { res, status: res.status, body };
  }

  async function leaguePost(
    queryParams,
    bodyObj,
    { viewer = makeLeagueActor(1), expectedStatus = 200, headers = {} } = {},
  ) {
    const qs = buildQueryString(queryParams);
    const jsonText = typeof bodyObj === "string" ? bodyObj : JSON.stringify(bodyObj);
    const byteLen = Buffer.byteLength(jsonText, "utf8");
    const req = new Request(`${origin}/try/league/api${qs}`, {
      method: "POST",
      headers: {
        origin,
        "content-type": "application/json",
        "content-length": String(byteLen),
        ...headers,
      },
      body: jsonText,
    });
    const res = await leagueResponse(req, leagueStorage, viewer, () => true, env);
    const body = await res.json().catch(() => null);
    if (expectedStatus !== null) {
      assert.equal(
        res.status,
        expectedStatus,
        `POST /try/league/api${qs} expected HTTP ${expectedStatus}, got ${res.status}: ${JSON.stringify(body)}`,
      );
    }
    return { res, status: res.status, body };
  }

  async function runsPost(
    subPath,
    bodyObj,
    { viewer = makeLeagueActor(1), expectedStatus = 200, headers = {}, verifyContext = {} } = {},
  ) {
    const cleanSub = String(subPath || "").replace(/^\/+/, "");
    const jsonText = typeof bodyObj === "string" ? bodyObj : JSON.stringify(bodyObj);
    const byteLen = Buffer.byteLength(jsonText, "utf8");
    const req = new Request(`${origin}/try/runs/${cleanSub}`, {
      method: "POST",
      headers: {
        origin,
        "content-type": "application/json",
        "content-length": String(byteLen),
        "x-id-viewer": viewer?.id ?? "",
        ...headers,
      },
      body: jsonText,
    });
    const res = await routeRuns(req, env, viewer, () => true, verifyContext);
    const body = await res.json().catch(() => null);
    if (expectedStatus !== null) {
      assert.equal(
        res.status,
        expectedStatus,
        `POST /try/runs/${cleanSub} expected HTTP ${expectedStatus}, got ${res.status}: ${JSON.stringify(body)}`,
      );
    }
    return { res, status: res.status, body };
  }

  async function runsGet(
    subPath = "",
    { viewer = null, expectedStatus = 200, headers = {}, verifyContext = {} } = {},
  ) {
    const cleanSub = String(subPath || "").replace(/^\/+/, "");
    const url = cleanSub
      ? (cleanSub.startsWith("?") ? `${origin}/try/runs${cleanSub}` : `${origin}/try/runs/${cleanSub}`)
      : `${origin}/try/runs`;
    const req = new Request(url, {
      method: "GET",
      headers: { origin, ...headers },
    });
    const res = await routeRuns(req, env, viewer, () => true, verifyContext);
    const body = await res.json().catch(() => null);
    if (expectedStatus !== null) {
      assert.equal(
        res.status,
        expectedStatus,
        `GET ${url} expected HTTP ${expectedStatus}, got ${res.status}: ${JSON.stringify(body)}`,
      );
    }
    return { res, status: res.status, body };
  }

  return {
    origin,
    env,
    leagueStorage,
    d1,
    packages,
    graphBlobs,
    makeLeagueActor,
    leagueGet,
    leaguePost,
    runsPost,
    runsGet,
  };
}

/**
 * Opaque-box helper extracting leaderboard rows from id.leaderboard/v1 whether
 * returned under `entries` (Contract #5) or `rows` (legacy alias).
 */
export function extractBoardRows(data) {
  if (!data || typeof data !== "object") return [];
  if (Array.isArray(data.entries)) return data.entries;
  if (Array.isArray(data.rows)) return data.rows;
  return [];
}

/**
 * Seeds a cryptographically authentic Ed25519-signed verified VM run row directly
 * into ctx.d1 (`runs_public`) using ctx.env.signRunReceipt and canonicalRunJson.
 */
export async function seedVerifiedVmRunRow(
  ctx,
  {
    scope,
    actor,
    score = 222,
    boardId = "main",
    sortDirection = "desc",
    metric = "points",
    verificationTier = "verified_replay",
    systemId = "zzt",
    cartridgeSha256 = "a".repeat(64),
    runId = `r5_seed_${Math.abs(Math.trunc(score))}_${Date.now()}`,
    metrics = null,
  },
) {
  const now = Date.now();
  const finalStateHash = sha256Hex(`${runId}:${scope}:${score}:${boardId}`);
  const claims = {
    issuer: ctx.env.RUN_ISSUER,
    format: "id.run.receipt/v1",
    mode: "replay",
    abi: "id.vm-replay/v1",
    playerId: actor.id,
    runId,
    appId: scope,
    score,
    metric,
    boardId,
    sortDirection,
    verificationTier,
    systemId,
    cartridgeSha256,
    settingsHash: "default",
    buildSha256: cartridgeSha256,
    finalStateHash,
    ...(metrics ? { metrics } : {}),
  };
  const resultId = sha256HexSync(canonicalRunJson(claims));
  const signed = { ...claims, resultId };
  const signature = await ctx.env.signRunReceipt(canonicalRunJson(signed));
  const receipt = { ...signed, signature };
  const headerJson = JSON.stringify({
    format: "id.run/v1",
    runId,
    appId: scope,
    boardId,
    modeRoot: "system",
    scoreProof: { receipt },
  });

  ctx.d1.db
    .prepare(
      `INSERT INTO runs_public (
        run_id, owner, app_id, app_version, build_sha256, mode_root,
        seed, settings_hash, started_at, ended_at, status,
        frame_count, total_bytes, ticks, rounds,
        offline, next_tick_assisted, settings_changed, restarted,
        trust, replayed, score, metric, final_state_hash,
        header_json, updated_at, board_id, sort_direction,
        metrics_json, verification_tier, system_id, cartridge_sha256
      ) VALUES (
        ?, ?, ?, ?, ?, ?,
        ?, ?, ?, ?, ?,
        ?, ?, ?, ?,
        ?, ?, ?, ?,
        ?, ?, ?, ?, ?,
        ?, ?, ?, ?,
        ?, ?, ?, ?
      )`,
    )
    .run(
      runId,
      actor.id,
      scope,
      "1.0.0",
      cartridgeSha256,
      "system",
      "0",
      "default",
      now - 1000,
      now,
      "ended",
      10,
      256,
      10,
      1,
      0,
      0,
      0,
      0,
      "verified",
      1,
      score,
      metric,
      finalStateHash,
      headerJson,
      now,
      boardId,
      sortDirection,
      metrics ? JSON.stringify(metrics) : null,
      verificationTier,
      systemId,
      cartridgeSha256,
    );

  return { runId, receipt };
}

// ---------------------------------------------------------------------------
// 4. Upgraded Fake DOM & Isolated Python Subprocess Helpers
// ---------------------------------------------------------------------------

export function createFakeDom({ href = "https://id.test/", fetchImpl = null } = {}) {
  const makeCtx2d = () => {
    const ops = [];
    const record =
      (op) =>
      (...args) => {
        ops.push({ op, args });
      };
    return {
      ops,
      fillStyle: "#000000",
      strokeStyle: "#000000",
      lineWidth: 1,
      lineCap: "butt",
      lineJoin: "miter",
      globalAlpha: 1,
      font: "12px sans-serif",
      textAlign: "left",
      textBaseline: "alphabetic",
      clearRect: record("clearRect"),
      fillRect: record("fillRect"),
      strokeRect: record("strokeRect"),
      beginPath: record("beginPath"),
      closePath: record("closePath"),
      moveTo: record("moveTo"),
      lineTo: record("lineTo"),
      rect: record("rect"),
      roundRect: record("roundRect"),
      arc: record("arc"),
      arcTo: record("arcTo"),
      ellipse: record("ellipse"),
      quadraticCurveTo: record("quadraticCurveTo"),
      bezierCurveTo: record("bezierCurveTo"),
      clip: record("clip"),
      fill: record("fill"),
      stroke: record("stroke"),
      fillText: record("fillText"),
      strokeText: record("strokeText"),
      measureText: (text) => ({ width: String(text).length * 7 }),
      save: record("save"),
      restore: record("restore"),
      translate: record("translate"),
      scale: record("scale"),
      rotate: record("rotate"),
      setTransform: record("setTransform"),
      setLineDash: record("setLineDash"),
      drawImage: record("drawImage"),
      createImageData: (w, h) => new FakeImageData(w, h),
      putImageData: record("putImageData"),
    };
  };

  class FakeImageData {
    constructor(dataOrWidth, widthOrHeight, maybeHeight) {
      if (dataOrWidth instanceof Uint8ClampedArray) {
        this.data = dataOrWidth;
        this.width = widthOrHeight;
        this.height = maybeHeight ?? Math.floor(dataOrWidth.length / (widthOrHeight * 4));
      } else {
        this.width = dataOrWidth;
        this.height = widthOrHeight;
        this.data = new Uint8ClampedArray(this.width * this.height * 4);
      }
    }
  }

  let activeElement = null;

  class FakeElement {
    constructor(tagName) {
      this.tagName = String(tagName || "div").toUpperCase();
      this.nodeName = this.tagName;
      this.id = "";
      this.className = "";
      this.style = {};
      this.dataset = {};
      this.attributes = new Map();
      this.children = [];
      this.parentNode = null;
      this.listeners = new Map();
      this.value = "";
      this.checked = false;
      this.disabled = false;
      this.hidden = false;
      this.open = false;
      this.selected = false;
      this.type = "";
      this.name = "";
      this.href = "";
      this.src = "";
      this.rel = "";
      this.target = "";
      this.width = 800;
      this.height = 600;
      this.onclick = null;
      this.onchange = null;
      this.oninput = null;
      this.onsubmit = null;
      this.onkeydown = null;
      this._textContent = "";
      this._innerHTML = "";
      this._ctx2d = null;
      this.classList = {
        add: (...cls) => {
          const set = new Set(this.className.split(/\s+/).filter(Boolean));
          for (const c of cls) set.add(c);
          this.className = [...set].join(" ");
        },
        remove: (...cls) => {
          const set = new Set(this.className.split(/\s+/).filter(Boolean));
          for (const c of cls) set.delete(c);
          this.className = [...set].join(" ");
        },
        toggle: (c, force) => {
          const has = this.classList.contains(c);
          const next = force !== undefined ? Boolean(force) : !has;
          if (next) this.classList.add(c);
          else this.classList.remove(c);
          return next;
        },
        contains: (c) => this.className.split(/\s+/).filter(Boolean).includes(c),
      };
    }

    get childNodes() {
      return this.children;
    }

    get options() {
      return this.children.filter((c) => c.tagName === "OPTION");
    }

    get isConnected() {
      let cur = this;
      while (cur) {
        if (cur === documentElement) return true;
        cur = cur.parentNode;
      }
      return false;
    }

    contains(node) {
      let cur = node;
      while (cur) {
        if (cur === this) return true;
        cur = cur.parentNode;
      }
      return false;
    }

    get textContent() {
      if (this.children.length === 0) return this._textContent;
      return this._textContent + this.children.map((c) => c.textContent).join("");
    }

    set textContent(val) {
      this._textContent = String(val ?? "");
      this._innerHTML = "";
      this.children = [];
    }

    get innerHTML() {
      if (this.children.length > 0) {
        return escapeHtmlText(this._textContent) + this.children.map(serializeNode).join("");
      }
      if (this._innerHTML) return this._innerHTML;
      return escapeHtmlText(this._textContent);
    }

    set innerHTML(val) {
      this._innerHTML = String(val ?? "");
      this.children = [];
      this._textContent = "";
    }

    get validity() {
      return { valid: true };
    }

    get valueAsNumber() {
      return Number(this.value);
    }

    scrollIntoView() {}

    showModal() {
      this.open = true;
    }

    close() {
      this.open = false;
    }

    appendChild(child) {
      if (!child) return child;
      this._innerHTML = "";
      if (child.tagName === "#FRAGMENT") {
        for (const grand of [...child.children]) {
          this.appendChild(grand);
        }
        child.children = [];
        return child;
      }
      child.parentNode = this;
      this.children.push(child);
      return child;
    }

    add(option) {
      return this.appendChild(option);
    }

    append(...nodes) {
      this._innerHTML = "";
      for (const node of nodes) {
        if (typeof node === "string") {
          const textEl = document.createTextNode(node);
          this.appendChild(textEl);
        } else if (node) {
          this.appendChild(node);
        }
      }
    }

    prepend(...nodes) {
      this._innerHTML = "";
      for (const node of [...nodes].reverse()) {
        if (typeof node === "string") {
          const textEl = document.createTextNode(node);
          textEl.parentNode = this;
          this.children.unshift(textEl);
        } else if (node) {
          node.parentNode = this;
          this.children.unshift(node);
        }
      }
    }

    after(...nodes) {
      if (!this.parentNode) return;
      this.parentNode._innerHTML = "";
      const siblings = this.parentNode.children;
      let idx = siblings.indexOf(this);
      if (idx === -1) return;
      for (const node of nodes) {
        if (typeof node === "string") {
          const textEl = document.createTextNode(node);
          textEl.parentNode = this.parentNode;
          siblings.splice(++idx, 0, textEl);
        } else if (node) {
          node.parentNode = this.parentNode;
          siblings.splice(++idx, 0, node);
        }
      }
    }

    before(...nodes) {
      if (!this.parentNode) return;
      this.parentNode._innerHTML = "";
      const siblings = this.parentNode.children;
      let idx = siblings.indexOf(this);
      if (idx === -1) return;
      for (const node of nodes) {
        if (typeof node === "string") {
          const textEl = document.createTextNode(node);
          textEl.parentNode = this.parentNode;
          siblings.splice(idx++, 0, textEl);
        } else if (node) {
          node.parentNode = this.parentNode;
          siblings.splice(idx++, 0, node);
        }
      }
    }

    insertBefore(newNode, refNode) {
      this._innerHTML = "";
      const idx = this.children.indexOf(refNode);
      newNode.parentNode = this;
      if (idx === -1) this.children.push(newNode);
      else this.children.splice(idx, 0, newNode);
      return newNode;
    }

    removeChild(child) {
      this._innerHTML = "";
      const idx = this.children.indexOf(child);
      if (idx !== -1) {
        this.children.splice(idx, 1);
        child.parentNode = null;
      }
      return child;
    }

    replaceChildren(...nodes) {
      this._innerHTML = "";
      this.children = [];
      this._textContent = "";
      this.append(...nodes);
    }

    remove() {
      if (this.parentNode) this.parentNode.removeChild(this);
    }

    focus() {
      activeElement = this;
    }

    blur() {
      if (activeElement === this) activeElement = body;
    }

    setAttribute(name, value) {
      const str = String(value);
      this.attributes.set(name, str);
      if (name === "id") this.id = str;
      else if (name === "class") this.className = str;
      else if (name === "hidden") this.hidden = true;
      else if (name === "open") this.open = true;
      else if (name === "disabled") this.disabled = true;
      else if (name === "href") this.href = str;
      else if (name === "src") this.src = str;
      else if (name === "type") this.type = str;
      else if (name === "name") this.name = str;
      else if (name.startsWith("data-")) {
        const key = name.slice(5).replace(/-([a-z])/g, (_, ch) => ch.toUpperCase());
        this.dataset[key] = str;
      }
    }

    getAttribute(name) {
      if (name === "id") return this.id || null;
      if (name === "class") return this.className || null;
      if (name === "hidden") return this.hidden ? (this.attributes.get("hidden") ?? "") : null;
      if (name === "open") return this.open ? (this.attributes.get("open") ?? "") : null;
      if (name === "disabled") return this.disabled ? (this.attributes.get("disabled") ?? "") : null;
      if (name === "type") return this.type || (this.attributes.has("type") ? this.attributes.get("type") : null);
      if (name === "name") return this.name || (this.attributes.has("name") ? this.attributes.get("name") : null);
      if (name === "href" && this.href) return this.href;
      if (name === "src" && this.src) return this.src;
      return this.attributes.has(name) ? this.attributes.get(name) : null;
    }

    removeAttribute(name) {
      this.attributes.delete(name);
      if (name === "id") this.id = "";
      else if (name === "class") this.className = "";
      else if (name === "hidden") this.hidden = false;
      else if (name === "open") this.open = false;
      else if (name === "disabled") this.disabled = false;
      else if (name === "href") this.href = "";
      else if (name === "src") this.src = "";
      else if (name === "type") this.type = "";
      else if (name === "name") this.name = "";
      else if (name.startsWith("data-")) {
        const key = name.slice(5).replace(/-([a-z])/g, (_, ch) => ch.toUpperCase());
        delete this.dataset[key];
      }
    }

    hasAttribute(name) {
      if (name === "hidden") return Boolean(this.hidden);
      if (name === "open") return Boolean(this.open);
      if (name === "disabled") return Boolean(this.disabled);
      if (name === "id") return Boolean(this.id);
      if (name === "class") return Boolean(this.className);
      if (name === "type") return Boolean(this.type) || this.attributes.has("type");
      if (name === "name") return Boolean(this.name) || this.attributes.has("name");
      if (name === "href") return Boolean(this.href) || this.attributes.has("href");
      if (name === "src") return Boolean(this.src) || this.attributes.has("src");
      return this.attributes.has(name);
    }

    addEventListener(type, listener) {
      if (!this.listeners.has(type)) this.listeners.set(type, new Set());
      this.listeners.get(type).add(listener);
    }

    removeEventListener(type, listener) {
      this.listeners.get(type)?.delete(listener);
    }

    dispatchEvent(event) {
      const ev = typeof event === "string" ? { type: event } : { ...event };
      ev.target = ev.target ?? this;
      ev.currentTarget = this;
      ev.preventDefault = ev.preventDefault ?? (() => {});
      ev.stopPropagation = ev.stopPropagation ?? (() => {});
      const inlineHandler = this[`on${ev.type}`];
      if (typeof inlineHandler === "function") {
        inlineHandler.call(this, ev);
      }
      for (const fn of this.listeners.get(ev.type) ?? []) {
        fn.call(this, ev);
      }
      return true;
    }

    click() {
      this.dispatchEvent({ type: "click" });
    }

    getContext(kind) {
      if (kind === "2d") {
        if (!this._ctx2d) this._ctx2d = makeCtx2d();
        return this._ctx2d;
      }
      return null;
    }

    getBoundingClientRect() {
      return { left: 0, top: 0, right: this.width, bottom: this.height, width: this.width, height: this.height };
    }

    matches(selector) {
      const sel = String(selector || "").trim();
      if (!sel) return false;
      const parts = splitTopLevelCommas(sel);
      if (parts.length > 1) {
        return parts.some((part) => this.matches(part));
      }
      return matchComplexSelector(this, parts[0]);
    }

    querySelectorAll(selector) {
      const out = [];
      const walk = (node) => {
        for (const child of node.children) {
          if (child.tagName !== "#TEXT" && child.matches(selector)) out.push(child);
          walk(child);
        }
      };
      walk(this);
      return out;
    }

    querySelector(selector) {
      return this.querySelectorAll(selector)[0] ?? null;
    }

    closest(selector) {
      let cur = this;
      while (cur) {
        if (cur.tagName !== "#TEXT" && cur.matches(selector)) return cur;
        cur = cur.parentNode;
      }
      return null;
    }
  }

  const VOID_TAGS = new Set([
    "AREA", "BASE", "BR", "COL", "EMBED", "HR", "IMG", "INPUT",
    "LINK", "META", "PARAM", "SOURCE", "TRACK", "WBR",
  ]);

  function escapeHtmlText(str) {
    return String(str ?? "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;");
  }

  function escapeHtmlAttr(str) {
    return escapeHtmlText(str).replace(/"/g, "&quot;");
  }

  function serializeNode(node) {
    if (!node) return "";
    if (node.tagName === "#TEXT") return escapeHtmlText(node._textContent);
    const tag = node.tagName.toLowerCase();
    const attrs = [];
    const seen = new Set();
    const pushAttr = (k, v) => {
      seen.add(k);
      attrs.push(v === "" ? k : `${k}="${escapeHtmlAttr(v)}"`);
    };
    if (node.id) pushAttr("id", node.id);
    if (node.className) pushAttr("class", node.className);
    if (node.href) pushAttr("href", node.href);
    if (node.src) pushAttr("src", node.src);
    if (node.type) pushAttr("type", node.type);
    if (node.name) pushAttr("name", node.name);
    if (node.hidden) pushAttr("hidden", "");
    if (node.open) pushAttr("open", "");
    if (node.disabled) pushAttr("disabled", "");
    for (const [k, v] of node.attributes.entries()) {
      if (!seen.has(k)) pushAttr(k, v);
    }
    const attrStr = attrs.length ? " " + attrs.join(" ") : "";
    if (VOID_TAGS.has(node.tagName)) return `<${tag}${attrStr}>`;
    const inner = node.innerHTML;
    return `<${tag}${attrStr}>${inner}</${tag}>`;
  }

  function splitTopLevelCommas(sel) {
    const out = [];
    let depth = 0;
    let quote = null;
    let start = 0;
    for (let i = 0; i < sel.length; i++) {
      const ch = sel[i];
      if (quote) {
        if (ch === quote && sel[i - 1] !== "\\") quote = null;
      } else if (ch === '"' || ch === "'") {
        quote = ch;
      } else if (ch === "[") {
        depth += 1;
      } else if (ch === "]") {
        depth = Math.max(0, depth - 1);
      } else if (ch === "," && depth === 0) {
        out.push(sel.slice(start, i).trim());
        start = i + 1;
      }
    }
    out.push(sel.slice(start).trim());
    return out.filter(Boolean);
  }

  function parseCombinatorChain(sel) {
    const tokens = [];
    let i = 0;
    let pendingCombinator = null;
    const n = sel.length;
    while (i < n) {
      while (i < n && /\s/.test(sel[i])) {
        if (tokens.length > 0 && pendingCombinator === null) pendingCombinator = " ";
        i += 1;
      }
      if (i >= n) break;
      if (sel[i] === ">") {
        if (tokens.length === 0) return null;
        pendingCombinator = ">";
        i += 1;
        while (i < n && /\s/.test(sel[i])) i += 1;
        continue;
      }
      let start = i;
      let bracketDepth = 0;
      let quote = null;
      while (i < n) {
        const ch = sel[i];
        if (quote) {
          if (ch === quote && sel[i - 1] !== "\\") quote = null;
        } else if (ch === '"' || ch === "'") {
          quote = ch;
        } else if (ch === "[") {
          bracketDepth += 1;
        } else if (ch === "]") {
          bracketDepth = Math.max(0, bracketDepth - 1);
        } else if (bracketDepth === 0 && (/\s/.test(ch) || ch === ">")) {
          break;
        }
        i += 1;
      }
      const compound = sel.slice(start, i);
      if (!compound) return null;
      tokens.push({ combinator: pendingCombinator, compound });
      pendingCombinator = null;
    }
    if (pendingCombinator === ">") return null;
    return tokens.length > 0 ? tokens : null;
  }

  function matchCompoundSelector(el, compound) {
    if (!el || el.tagName === "#TEXT") return false;
    let pos = 0;
    const len = compound.length;
    if (len === 0) return false;

    const tagMatch = compound.match(/^([a-zA-Z*][a-zA-Z0-9_-]*)/);
    if (tagMatch) {
      const tag = tagMatch[1];
      if (tag !== "*" && el.tagName !== tag.toUpperCase()) return false;
      pos = tag.length;
    }

    while (pos < len) {
      const rest = compound.slice(pos);
      if (rest[0] === "#") {
        const m = rest.match(/^#([a-zA-Z0-9_-]+)/);
        if (!m) return false;
        if (el.id !== m[1]) return false;
        pos += m[0].length;
      } else if (rest[0] === ".") {
        const m = rest.match(/^\.([a-zA-Z0-9_-]+)/);
        if (!m) return false;
        if (!el.classList.contains(m[1])) return false;
        pos += m[0].length;
      } else if (rest[0] === "[") {
        const m = rest.match(/^\[([a-zA-Z0-9_:-]+)(?:=(?:"([^"]*)"|'([^']*)'|([^\]]*)))?\]/);
        if (!m) return false;
        const attrName = m[1];
        const expected = m[2] ?? m[3] ?? m[4];
        const actual = el.getAttribute(attrName);
        if (expected === undefined) {
          if (actual === null && !el.hasAttribute(attrName)) return false;
        } else if (actual !== expected) {
          return false;
        }
        pos += m[0].length;
      } else if (rest[0] === ":") {
        const m = rest.match(/^:([a-zA-Z-]+)/);
        if (!m) return false;
        if (m[1] === "checked") {
          if (!el.checked) return false;
        } else if (m[1] === "disabled") {
          if (!el.disabled) return false;
        } else {
          return false;
        }
        pos += m[0].length;
      } else {
        return false;
      }
    }
    return true;
  }

  function matchComplexSelector(el, sel) {
    const chain = parseCombinatorChain(sel);
    if (!chain) return false;
    const matchAt = (node, idx) => {
      if (!node || !matchCompoundSelector(node, chain[idx].compound)) return false;
      if (idx === 0) return true;
      const comb = chain[idx].combinator;
      if (comb === ">") {
        return matchAt(node.parentNode, idx - 1);
      }
      let cur = node.parentNode;
      while (cur) {
        if (matchAt(cur, idx - 1)) return true;
        cur = cur.parentNode;
      }
      return false;
    };
    return matchAt(el, chain.length - 1);
  }

  class FakeOption extends FakeElement {
    constructor(text = "", value = text, defaultSelected = false, selected = false) {
      super("option");
      this.textContent = text;
      this.value = String(value ?? "");
      this.defaultSelected = Boolean(defaultSelected);
      this.selected = Boolean(selected);
    }
  }

  const head = new FakeElement("head");
  const body = new FakeElement("body");
  const documentElement = new FakeElement("html");
  documentElement.appendChild(head);
  documentElement.appendChild(body);
  activeElement = body;

  const makeStorage = () => {
    const m = new Map();
    return {
      get length() {
        return m.size;
      },
      key: (i) => {
        const keys = [...m.keys()];
        return i >= 0 && i < keys.length ? keys[i] : null;
      },
      getItem: (k) => (m.has(String(k)) ? m.get(String(k)) : null),
      setItem: (k, v) => m.set(String(k), String(v)),
      removeItem: (k) => m.delete(String(k)),
      clear: () => m.clear(),
    };
  };
  const localStorage = makeStorage();
  const sessionStorage = makeStorage();
  const getComputedStyle = () => ({ direction: "ltr" });

  const docListeners = new Map();
  const document = {
    head,
    body,
    documentElement,
    hidden: false,
    get activeElement() {
      return activeElement;
    },
    createElement: (tag) => new FakeElement(tag),
    createElementNS: (_ns, tag) => new FakeElement(tag),
    createTextNode: (text) => {
      const el = new FakeElement("#text");
      el.textContent = text;
      return el;
    },
    createDocumentFragment: () => new FakeElement("#fragment"),
    getElementById: (id) => documentElement.querySelector(`#${id}`),
    querySelector: (sel) => documentElement.querySelector(sel),
    querySelectorAll: (sel) => documentElement.querySelectorAll(sel),
    addEventListener: (type, fn) => {
      if (!docListeners.has(type)) docListeners.set(type, new Set());
      docListeners.get(type).add(fn);
    },
    removeEventListener: (type, fn) => docListeners.get(type)?.delete(fn),
    hasListener: (type) => (docListeners.get(type)?.size ?? 0) > 0,
    dispatchEvent: (ev) => {
      const e = typeof ev === "string" ? { type: ev } : { ...ev };
      e.preventDefault = e.preventDefault ?? (() => {});
      e.stopPropagation = e.stopPropagation ?? (() => {});
      for (const fn of docListeners.get(e.type) ?? []) fn(e);
      return true;
    },
  };

  const nativeSetTimeout = globalThis.setTimeout;
  const nativeClearTimeout = globalThis.clearTimeout;
  const nativeSetInterval = globalThis.setInterval;
  const nativeClearInterval = globalThis.clearInterval;
  const activeTimeouts = new Set();
  const activeIntervals = new Set();

  const trackedSetTimeout = (fn, ms, ...args) => {
    const id = nativeSetTimeout(() => {
      activeTimeouts.delete(id);
      if (typeof fn === "function") fn(...args);
    }, ms);
    activeTimeouts.add(id);
    return id;
  };
  const trackedClearTimeout = (id) => {
    activeTimeouts.delete(id);
    return nativeClearTimeout(id);
  };
  const trackedSetInterval = (fn, ms, ...args) => {
    const id = nativeSetInterval(fn, ms, ...args);
    activeIntervals.add(id);
    return id;
  };
  const trackedClearInterval = (id) => {
    activeIntervals.delete(id);
    return nativeClearInterval(id);
  };

  let rafId = 1;
  const rafTimers = new Map();
  const requestAnimationFrame = (cb) => {
    const id = rafId++;
    const timer = nativeSetTimeout(() => {
      rafTimers.delete(id);
      cb(performance.now());
    }, 0);
    rafTimers.set(id, timer);
    return id;
  };
  const cancelAnimationFrame = (id) => {
    const timer = rafTimers.get(id);
    if (timer) {
      nativeClearTimeout(timer);
      rafTimers.delete(id);
    }
  };

  const loc = new URL(href);
  const location = {
    get href() { return loc.href; },
    set href(v) {
      const next = new URL(v, loc.href);
      loc.href = next.href;
    },
    get origin() { return loc.origin; },
    get protocol() { return loc.protocol; },
    get host() { return loc.host; },
    get hostname() { return loc.hostname; },
    get port() { return loc.port; },
    get pathname() { return loc.pathname; },
    get search() { return loc.search; },
    get hash() { return loc.hash; },
    assign(v) { loc.href = new URL(v, loc.href).href; },
    replace(v) { loc.href = new URL(v, loc.href).href; },
    reload() {},
    toString() { return loc.href; },
  };

  const history = {
    state: null,
    replaceState(state, _title, url) {
      this.state = state;
      if (url) loc.href = new URL(url, loc.href).href;
    },
    pushState(state, _title, url) {
      this.state = state;
      if (url) loc.href = new URL(url, loc.href).href;
    },
  };

  const winListeners = new Map();
  const window = {
    document,
    localStorage,
    sessionStorage,
    getComputedStyle,
    location,
    history,
    innerWidth: 1280,
    innerHeight: 800,
    devicePixelRatio: 1,
    setTimeout: trackedSetTimeout,
    clearTimeout: trackedClearTimeout,
    setInterval: trackedSetInterval,
    clearInterval: trackedClearInterval,
    requestAnimationFrame,
    cancelAnimationFrame,
    HTMLElement: FakeElement,
    Option: FakeOption,
    ImageData: FakeImageData,
    matchMedia: () => ({ matches: false, addEventListener() {}, removeEventListener() {} }),
    addEventListener: (type, fn) => {
      if (!winListeners.has(type)) winListeners.set(type, new Set());
      winListeners.get(type).add(fn);
    },
    removeEventListener: (type, fn) => winListeners.get(type)?.delete(fn),
    hasListener: (type) => (winListeners.get(type)?.size ?? 0) > 0,
    dispatchEvent: (ev) => {
      const e = typeof ev === "string" ? { type: ev } : { ...ev };
      e.preventDefault = e.preventDefault ?? (() => {});
      e.stopPropagation = e.stopPropagation ?? (() => {});
      for (const fn of winListeners.get(e.type) ?? []) fn(e);
      return true;
    },
  };
  window.window = window;
  window.self = window;
  window.top = window;

  const keysToSwap = [
    ["document", document],
    ["window", window],
    ["location", location],
    ["history", history],
    ["localStorage", localStorage],
    ["sessionStorage", sessionStorage],
    ["getComputedStyle", getComputedStyle],
    ["setTimeout", trackedSetTimeout],
    ["clearTimeout", trackedClearTimeout],
    ["setInterval", trackedSetInterval],
    ["clearInterval", trackedClearInterval],
    ["requestAnimationFrame", requestAnimationFrame],
    ["cancelAnimationFrame", cancelAnimationFrame],
    ["HTMLElement", FakeElement],
    ["Option", FakeOption],
    ["ImageData", FakeImageData],
  ];
  if (fetchImpl !== null) {
    keysToSwap.push(["fetch", fetchImpl]);
    window.fetch = fetchImpl;
  }

  const prev = new Map();
  for (const [k, v] of keysToSwap) {
    prev.set(k, Object.getOwnPropertyDescriptor(globalThis, k));
    Object.defineProperty(globalThis, k, {
      value: v,
      configurable: true,
      writable: true,
      enumerable: true,
    });
  }

  const restore = () => {
    for (const timer of rafTimers.values()) nativeClearTimeout(timer);
    rafTimers.clear();
    for (const id of activeTimeouts) nativeClearTimeout(id);
    activeTimeouts.clear();
    for (const id of activeIntervals) nativeClearInterval(id);
    activeIntervals.clear();
    docListeners.clear();
    winListeners.clear();
    for (const [k, desc] of prev.entries()) {
      if (desc === undefined) delete globalThis[k];
      else Object.defineProperty(globalThis, k, desc);
    }
  };

  return { document, window, location, localStorage, sessionStorage, FakeElement, FakeImageData, restore };
}

/**
 * Executes a repository Python script in isolated mode (`python3 -I`).
 */
export function runPython(scriptRelPath, args = [], opts = {}) {
  const abs = resolve(REPO_ROOT, scriptRelPath);
  const res = spawnSync("python3", ["-I", abs, ...args], {
    cwd: opts.cwd ?? REPO_ROOT,
    encoding: "utf8",
    timeout: opts.timeout ?? 30_000,
    env: opts.env ?? process.env,
    input: opts.input,
  });
  return {
    status: res.status,
    stdout: res.stdout ?? "",
    stderr: res.stderr ?? "",
    error: res.error ?? null,
  };
}

/**
 * Executes inline Python code in isolated mode (`python3 -I -c ...`).
 */
export function runPythonInline(code, opts = {}) {
  const res = spawnSync("python3", ["-I", "-c", code], {
    cwd: opts.cwd ?? REPO_ROOT,
    encoding: "utf8",
    timeout: opts.timeout ?? 30_000,
    env: opts.env ?? process.env,
    input: opts.input,
  });
  return {
    status: res.status,
    stdout: res.stdout ?? "",
    stderr: res.stderr ?? "",
    error: res.error ?? null,
  };
}

/**
 * Creates a temporary directory with automatic recursive cleanup via t.after().
 */
export function createTempDir(t, prefix = "id-e2e-r5-") {
  const dir = mkdtempSync(join(tmpdir(), prefix));
  if (t && typeof t.after === "function") {
    t.after(() => {
      rmSync(dir, { recursive: true, force: true });
    });
  }
  return dir;
}
