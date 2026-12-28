// Clean-room bounded Arcade Block Simulator adapter (Contract #3, Epic #31813, #31707).
//
// Compatible offline subset inspired by the public arcade simulator model
// (upstream microsoft/pxt-arcade, MIT). Independent clean-room implementation;
// NOT affiliated with, endorsed by, or sponsored by Microsoft or MakeCode.
//
// Security guarantees:
// - Finite JSON bundle schema "id.arcade-bundle/v1" (<= 512 KiB, depth <= 32)
// - Raw nesting-depth check BEFORE trusting parsed structure
// - Recursive __proto__/constructor/prototype guard (raw + parsed)
// - Rejects embedded URLs (http/https/ws/wss/data/javascript), cloud/extension
//   keys, and forbidden JS host tokens
// - Zero raw JS strings, zero dynamic codegen, zero ambient FS/net/DOM/wall-clock.

import { sha256Hex } from "../sha256.mjs";
import { createSaveEnvelope, validateSaveEnvelope } from "../save-envelope.mjs";
import {
  assertDescriptorForSystem,
  deepFreeze,
  resolveSingleSystemAdapterDescriptor,
  validateSystemDescriptor,
} from "../system-registry.mjs";

export const ARCADE_SCHEMA = "id.arcade-bundle/v1";
export const ARCADE_WIDTH = 160;
export const ARCADE_HEIGHT = 120;
export const ARCADE_PIXELS = ARCADE_WIDTH * ARCADE_HEIGHT;
export const ARCADE_MAX_BYTES = 524_288; // 512 KiB
export const ARCADE_MAX_DEPTH = 32;
export const ARCADE_MAX_SPRITES = 64;
export const ARCADE_MAX_SPRITE_DIM = 64;
export const ARCADE_MAX_EXPR_DEPTH = 24;
export const ARCADE_MAX_CALL_DEPTH = 32;
export const ARCADE_MAX_VARS = 256;
export const ARCADE_DEFAULT_FUEL_PER_FRAME = 50_000;
const MAX_AUDIO_EVENTS = 256;
const MAX_VARS_JSON_LEN = 262_144;
const MAX_ENTITIES_JSON_LEN = 262_144;
const MAX_FB_B64_LEN = Math.ceil(ARCADE_PIXELS / 3) * 4;
const MAX_ERROR_CODE_LEN = 64;
const BUDGET_MS = 1000 / 30;

export const MAKECODE_ARCADE_SYSTEM_DESCRIPTOR = deepFreeze({
  systemId: "makecode-arcade",
  profileId: "pxt-arcade-subset-v1",
  displayName: "Arcade Block Simulator (compatible subset)",
  runtimeId: "arcade-sim-cleanroom",
  runtimeKind: "cartridge-machine",
  rocAppPlatform: false,
  compatibility: {
    upstreamName: "MakeCode Arcade",
    tier: "clean-room-subset",
    guestFormat: "Offline Arcade Block Simulator bundle (.mkcd, schema id.arcade-bundle/v1)",
    scope:
      "Clean-room strictly offline JSON bundle subset (id.arcade-bundle/v1, 160x120 16-color, muted-metadata audio); not affiliated with Microsoft/MakeCode and does not execute TypeScript, UF2, or PNG carts. Not an ID/Roc app platform.",
  },
  declarationPath: "pkgs/id/platforms/fantasy-console/makecode-arcade.toml",
  adapterModule: "pkgs/id-explorer/platforms/adapters/makecode-arcade.mjs",
  status: "experimental",
  extensions: [".mkcd"],
  limits: {
    maxRomBytes: ARCADE_MAX_BYTES,
    maxMemoryBytes: ARCADE_MAX_BYTES,
    maxFuelPerFrame: ARCADE_DEFAULT_FUEL_PER_FRAME,
    targetHz: 30,
    width: ARCADE_WIDTH,
    height: ARCADE_HEIGHT,
  },
  capabilities: {
    display: "framebuffer",
    displayFormat: "4bpp-16color",
    input: ["gamepad-1", "keyboard"],
    stepMode: "frame",
    audio: "muted-metadata",
    save: true,
    resetSameRom: true,
  },
  license: {
    spdx: "MIT",
    upstreamUrl: "https://github.com/microsoft/pxt-arcade",
    revision: "29da381f035c6e5278de0ee89469629e3543e1f7",
    noticesPath: "pkgs/id-explorer/platforms/notices/makecode-arcade.json",
  },
  cabinetRoute: "/try/system/makecode-arcade/",
});

export const ARCADE_BUTTON = Object.freeze({
  UP: 1 << 0,
  DOWN: 1 << 1,
  LEFT: 1 << 2,
  RIGHT: 1 << 3,
  A: 1 << 4,
  B: 1 << 5,
});

const BTN_BY_NAME = Object.freeze(Object.assign(Object.create(null), {
  up: ARCADE_BUTTON.UP,
  down: ARCADE_BUTTON.DOWN,
  left: ARCADE_BUTTON.LEFT,
  right: ARCADE_BUTTON.RIGHT,
  a: ARCADE_BUTTON.A,
  b: ARCADE_BUTTON.B,
}));

const KEY_TO_BUTTON = Object.freeze(Object.assign(Object.create(null), {
  ArrowUp: ARCADE_BUTTON.UP,
  w: ARCADE_BUTTON.UP,
  W: ARCADE_BUTTON.UP,
  ArrowDown: ARCADE_BUTTON.DOWN,
  s: ARCADE_BUTTON.DOWN,
  S: ARCADE_BUTTON.DOWN,
  ArrowLeft: ARCADE_BUTTON.LEFT,
  a: ARCADE_BUTTON.LEFT,
  A: ARCADE_BUTTON.LEFT,
  ArrowRight: ARCADE_BUTTON.RIGHT,
  d: ARCADE_BUTTON.RIGHT,
  D: ARCADE_BUTTON.RIGHT,
  z: ARCADE_BUTTON.A,
  Z: ARCADE_BUTTON.A,
  " ": ARCADE_BUTTON.A,
  x: ARCADE_BUTTON.B,
  X: ARCADE_BUTTON.B,
  Enter: ARCADE_BUTTON.B,
}));

// Classic 16-color indexed palette (index 0 transparent on sprites, dark bg when used as scene bg).
const PALETTE = Object.freeze([
  [0x00, 0x00, 0x00], // 0 transparent/black
  [0xff, 0xff, 0xff], // 1 white
  [0xff, 0x21, 0x21], // 2 red
  [0xff, 0x93, 0xc4], // 3 pink
  [0xff, 0x81, 0x35], // 4 orange
  [0xff, 0xf6, 0x09], // 5 yellow
  [0x24, 0x9c, 0xa3], // 6 teal
  [0x78, 0xdc, 0x52], // 7 green
  [0x00, 0x3f, 0xad], // 8 blue
  [0x87, 0xf2, 0xff], // 9 light blue
  [0x8e, 0x2e, 0xc4], // 10 purple
  [0xa4, 0x83, 0x9f], // 11 slate
  [0x5c, 0x40, 0x6c], // 12 dark purple
  [0xe5, 0xcd, 0xc4], // 13 tan
  [0x91, 0x46, 0x3d], // 14 brown
  [0x19, 0x1b, 0x26], // 15 charcoal
]);

// Compact clean-room 4x5 uppercase/digit bitmap font for sprite.say & HUD text.
const FONT_4X5 = Object.freeze({
  " ": [0, 0, 0, 0, 0],
  "!": [4, 4, 4, 0, 4],
  ":": [0, 4, 0, 4, 0],
  "-": [0, 0, 14, 0, 0],
  ".": [0, 0, 0, 0, 4],
  "+": [0, 4, 14, 4, 0],
  "0": [14, 10, 10, 10, 14],
  "1": [4, 12, 4, 4, 14],
  "2": [14, 2, 14, 8, 14],
  "3": [14, 2, 6, 2, 14],
  "4": [10, 10, 14, 2, 2],
  "5": [14, 8, 14, 2, 14],
  "6": [14, 8, 14, 10, 14],
  "7": [14, 2, 2, 4, 4],
  "8": [14, 10, 14, 10, 14],
  "9": [14, 10, 14, 2, 14],
  A: [4, 10, 14, 10, 10],
  B: [12, 10, 12, 10, 12],
  C: [14, 8, 8, 8, 14],
  D: [12, 10, 10, 10, 12],
  E: [14, 8, 12, 8, 14],
  F: [14, 8, 12, 8, 8],
  G: [14, 8, 11, 10, 14],
  H: [10, 10, 14, 10, 10],
  I: [14, 4, 4, 4, 14],
  J: [2, 2, 2, 10, 14],
  K: [10, 10, 12, 10, 10],
  L: [8, 8, 8, 8, 14],
  M: [10, 14, 14, 10, 10],
  N: [10, 14, 14, 14, 10],
  O: [14, 10, 10, 10, 14],
  P: [14, 10, 14, 8, 8],
  Q: [14, 10, 10, 12, 6],
  R: [14, 10, 12, 10, 10],
  S: [14, 8, 14, 2, 14],
  T: [14, 4, 4, 4, 4],
  U: [10, 10, 10, 10, 14],
  V: [10, 10, 10, 10, 4],
  W: [10, 10, 14, 14, 10],
  X: [10, 10, 4, 10, 10],
  Y: [10, 10, 4, 4, 4],
  Z: [14, 2, 4, 8, 14],
});

const DANGEROUS_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const IDENT_FIELDS = new Set(["op", "name", "id", "var", "sprite", "kind", "prop"]);
const FORBIDDEN_TOP_KEYS = new Set(["extensions", "packages", "cloud", "dependencies", "pxt", "github", "url", "cdn"]);
const FORBIDDEN_URL_RE = /(?:https?:|wss?:|ftp:|file:|vbscript:|blob:|javascript:|data:)/i;
const FORBIDDEN_PROTO_REL_URL_RE = /(?:^|[\s"'(=])\/\/[a-z0-9.-]+\.[a-z]{2,}(?:[/:?#\s"')>,;]|$)/i;
const FORBIDDEN_TOKEN_RE = /\b(?:eval|Function|fetch|XMLHttpRequest|WebSocket|globalThis|localStorage|require|import|cookie)\b/;
const FORBIDDEN_CALL_RE = /\b(?:eval|function|fetch|xmlhttprequest|websocket|globalthis|localstorage|require|import)\s*\(|\b(?:window|document|process|globalthis|localstorage)\s*[.\[]|\b(?:eval|xmlhttprequest|websocket|globalthis|localstorage)\b/i;
const FORBIDDEN_IDENT_RE = /\b(?:window|document|process|eval|function|fetch|xmlhttprequest|websocket|globalthis|localstorage|require|import|cookie)\b/i;
const HEX_ROW_RE = /^[0-9a-fA-F.]+$/;

function hasForbiddenUrl(str) {
  const noCtrl = str.replace(/[\x00-\x1f\x7f-\x9f\p{Cf}]+/gu, "");
  const compact = noCtrl.replace(/\s+/g, "");
  return FORBIDDEN_URL_RE.test(compact) || FORBIDDEN_PROTO_REL_URL_RE.test(noCtrl);
}

function hasForbiddenToken(str) {
  const stripped = str.replace(/[\x00-\x1f\x7f-\x9f\p{Cf}]+/gu, "").replace(/\/\*[\s\S]*?\*\//g, " ");
  return (
    FORBIDDEN_TOKEN_RE.test(str) ||
    FORBIDDEN_CALL_RE.test(str) ||
    FORBIDDEN_TOKEN_RE.test(stripped) ||
    FORBIDDEN_CALL_RE.test(stripped)
  );
}

function hasDangerousKeysRecursive(val, depth = 0) {
  if (depth > ARCADE_MAX_DEPTH) return true;
  if (val === null || typeof val !== "object") return false;
  if (Array.isArray(val)) {
    for (let i = 0; i < val.length; i++) {
      if (hasDangerousKeysRecursive(val[i], depth + 1)) return true;
    }
    return false;
  }
  const keys = Object.getOwnPropertyNames(val);
  for (let i = 0; i < keys.length; i++) {
    const k = keys[i];
    if (DANGEROUS_KEYS.has(k)) return true;
    if (hasDangerousKeysRecursive(val[k], depth + 1)) return true;
  }
  return false;
}

function toBytes(input) {
  if (input instanceof Uint8Array) return input;
  if (input instanceof ArrayBuffer) return new Uint8Array(input);
  if (ArrayBuffer.isView(input)) {
    return new Uint8Array(input.buffer, input.byteOffset, input.byteLength);
  }
  return null;
}

function bytesToBase64(bytes) {
  let bin = "";
  const step = 0x8000;
  for (let i = 0; i < bytes.length; i += step) {
    bin += String.fromCharCode(...bytes.subarray(i, i + step));
  }
  return btoa(bin);
}

function base64ToBytes(b64, maxLen = MAX_FB_B64_LEN) {
  if (typeof b64 !== "string" || b64.length > maxLen) {
    throw new Error("base64 length exceeds limit");
  }
  const bin = atob(b64);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

// Fast raw JSON structural scanner: enforces nesting depth <= maxDepth and catches
// raw "__proto__", "constructor", "prototype" keys BEFORE JSON.parse.
function preflightJsonScan(text, maxDepth = ARCADE_MAX_DEPTH) {
  let depth = 0;
  let inStr = false;
  let esc = false;
  let strStart = -1;
  for (let i = 0; i < text.length; i++) {
    const ch = text.charCodeAt(i);
    if (inStr) {
      if (esc) {
        esc = false;
      } else if (ch === 0x5c) {
        esc = true;
      } else if (ch === 0x22) {
        const token = text.slice(strStart + 1, i);
        if (DANGEROUS_KEYS.has(token)) {
          return { ok: false, code: "forbidden_key", reason: `forbidden key '${token}' in bundle` };
        }
        if (hasForbiddenUrl(token)) {
          return { ok: false, code: "forbidden_url", reason: "embedded URL/scheme rejected in offline bundle" };
        }
        if (hasForbiddenToken(token)) {
          return { ok: false, code: "forbidden_token", reason: "forbidden host/script token in bundle" };
        }
        inStr = false;
      }
      continue;
    }
    if (ch === 0x22) {
      inStr = true;
      strStart = i;
    } else if (ch === 0x7b || ch === 0x5b) {
      depth += 1;
      if (depth > maxDepth) {
        return { ok: false, code: "json_too_deep", reason: `JSON nesting exceeds max depth ${maxDepth}` };
      }
    } else if (ch === 0x7d || ch === 0x5d) {
      depth -= 1;
      if (depth < 0) return { ok: false, code: "invalid_json", reason: "unbalanced closing bracket" };
    }
  }
  if (inStr || depth !== 0) {
    return { ok: false, code: "invalid_json", reason: "truncated or unbalanced JSON" };
  }
  return { ok: true };
}

function validateSpriteMap(rawSprites) {
  if (!rawSprites || typeof rawSprites !== "object" || Array.isArray(rawSprites)) {
    return { ok: false, code: "invalid_sprites", reason: "sprites must be an object map" };
  }
  const names = Object.keys(rawSprites);
  if (names.length > ARCADE_MAX_SPRITES) {
    return { ok: false, code: "too_many_sprites", reason: `sprite count ${names.length} exceeds ${ARCADE_MAX_SPRITES}` };
  }
  const sprites = new Map();
  for (const name of names) {
    if (DANGEROUS_KEYS.has(name)) {
      return { ok: false, code: "forbidden_key", reason: `forbidden sprite key '${name}'` };
    }
    const def = rawSprites[name];
    if (!def || typeof def !== "object" || !Array.isArray(def.rows) || def.rows.length === 0) {
      return { ok: false, code: "invalid_sprite", reason: `sprite '${name}' must have non-empty rows array` };
    }
    const h = def.rows.length;
    if (h > ARCADE_MAX_SPRITE_DIM) {
      return { ok: false, code: "sprite_too_large", reason: `sprite '${name}' height ${h} exceeds ${ARCADE_MAX_SPRITE_DIM}` };
    }
    const w = typeof def.rows[0] === "string" ? def.rows[0].length : 0;
    if (w === 0 || w > ARCADE_MAX_SPRITE_DIM) {
      return { ok: false, code: "sprite_too_large", reason: `sprite '${name}' width ${w} out of bounds [1, ${ARCADE_MAX_SPRITE_DIM}]` };
    }
    const pixels = new Uint8Array(w * h);
    for (let y = 0; y < h; y++) {
      const row = def.rows[y];
      if (typeof row !== "string" || row.length !== w || !HEX_ROW_RE.test(row)) {
        return { ok: false, code: "invalid_sprite", reason: `sprite '${name}' row ${y} invalid` };
      }
      for (let x = 0; x < w; x++) {
        const ch = row[x];
        pixels[y * w + x] = ch === "." ? 0 : Number.parseInt(ch, 16) & 0x0f;
      }
    }
    sprites.set(name, { name, width: w, height: h, pixels });
  }
  return { ok: true, sprites };
}

function validateNoDangerousRecursive(val, depth = 0, parentKey = "") {
  if (depth > ARCADE_MAX_DEPTH) {
    return { ok: false, code: "json_too_deep", reason: "bundle object nesting too deep" };
  }
  if (val === null || typeof val !== "object") {
    if (typeof val === "string") {
      if (IDENT_FIELDS.has(parentKey)) {
        if (DANGEROUS_KEYS.has(val)) {
          return { ok: false, code: "forbidden_key", reason: `forbidden identifier '${val}'` };
        }
        if (FORBIDDEN_IDENT_RE.test(val)) {
          return { ok: false, code: "forbidden_token", reason: "forbidden identifier token rejected" };
        }
      }
      if (hasForbiddenUrl(val)) return { ok: false, code: "forbidden_url", reason: "embedded URL rejected" };
      if (hasForbiddenToken(val)) return { ok: false, code: "forbidden_token", reason: "forbidden token rejected" };
    }
    return { ok: true };
  }
  if (Array.isArray(val)) {
    for (const item of val) {
      const r = validateNoDangerousRecursive(item, depth + 1, parentKey);
      if (!r.ok) return r;
    }
    return { ok: true };
  }
  for (const key of Object.getOwnPropertyNames(val)) {
    if (DANGEROUS_KEYS.has(key)) return { ok: false, code: "forbidden_key", reason: `forbidden key '${key}'` };
    if (hasForbiddenUrl(key)) return { ok: false, code: "forbidden_url", reason: "embedded URL rejected in key" };
    if (hasForbiddenToken(key) || FORBIDDEN_IDENT_RE.test(key)) {
      return { ok: false, code: "forbidden_token", reason: "forbidden token rejected in key" };
    }
    const r = validateNoDangerousRecursive(val[key], depth + 1, key);
    if (!r.ok) return r;
  }
  return { ok: true };
}

/**
 * Strictly validate and parse an offline Arcade Block Simulator .mkcd JSON bundle.
 */
export function parseArcadeBundle(rawInput, { maxRomBytes = ARCADE_MAX_BYTES } = {}) {
  const bytes = toBytes(rawInput);
  if (!bytes) {
    return { ok: false, code: "invalid_input", reason: "bundle must be Uint8Array or ArrayBuffer" };
  }
  if (bytes.length === 0) {
    return { ok: false, code: "empty_bundle", reason: "arcade bundle is empty" };
  }
  if (bytes.length > maxRomBytes) {
    return { ok: false, code: "bundle_too_large", reason: `bundle ${bytes.length} exceeds ${maxRomBytes}` };
  }
  let text;
  try {
    text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    return { ok: false, code: "invalid_utf8", reason: "arcade bundle must be valid UTF-8 JSON" };
  }

  const scan = preflightJsonScan(text, ARCADE_MAX_DEPTH);
  if (!scan.ok) return scan;

  let data;
  try {
    data = JSON.parse(text);
  } catch {
    return { ok: false, code: "invalid_json", reason: "arcade bundle JSON parse failed" };
  }
  if (!data || typeof data !== "object" || Array.isArray(data)) {
    return { ok: false, code: "invalid_schema", reason: "arcade bundle root must be an object" };
  }

  const recCheck = validateNoDangerousRecursive(data, 0);
  if (!recCheck.ok) return recCheck;

  for (const key of Object.keys(data)) {
    if (FORBIDDEN_TOP_KEYS.has(key.toLowerCase())) {
      return { ok: false, code: "forbidden_field", reason: `forbidden offline bundle field '${key}'` };
    }
  }
  if (data.schema !== ARCADE_SCHEMA) {
    return { ok: false, code: "schema_mismatch", reason: `expected schema '${ARCADE_SCHEMA}', got '${String(data.schema)}'` };
  }
  if (typeof data.title !== "string" || !data.title.trim() || data.title.length > 64) {
    return { ok: false, code: "invalid_title", reason: "bundle title must be 1..64 chars" };
  }
  const spritesInput = "sprites" in data ? data.sprites : {};
  const sprRes = validateSpriteMap(spritesInput);
  if (!sprRes.ok) return sprRes;

  if (!Array.isArray(data.onStart) || !Array.isArray(data.onUpdate)) {
    return { ok: false, code: "invalid_program", reason: "bundle must provide onStart and onUpdate command arrays" };
  }
  const functions = new Map();
  if (data.functions && typeof data.functions === "object" && !Array.isArray(data.functions)) {
    for (const [k, v] of Object.entries(data.functions)) {
      if (!Array.isArray(v)) {
        return { ok: false, code: "invalid_program", reason: `function '${k}' must be a command array` };
      }
      functions.set(k, v);
    }
  }

  return {
    ok: true,
    digest: sha256Hex(bytes),
    sizeBytes: bytes.length,
    title: data.title.trim(),
    bgColor: Number.isInteger(data.bgColor) ? data.bgColor & 0x0f : 15,
    sprites: sprRes.sprites,
    onStart: data.onStart,
    onUpdate: data.onUpdate,
    functions,
  };
}

function createInitialState(parsed) {
  return {
    title: parsed.title,
    spriteDefs: parsed.sprites,
    onStart: parsed.onStart,
    onUpdate: parsed.onUpdate,
    functions: parsed.functions,
    vars: new Map(),
    entities: new Map(),
    fb: new Uint8Array(ARCADE_PIXELS),
    bgColor: parsed.bgColor,
    buttons: 0,
    score: 0,
    rng: 0x2468_ace1 >>> 0,
    audioEvents: [],
    started: false,
    halted: false,
    errorCode: null,
    frameCount: 0,
    fuelUsed: 0,
    frameDirty: true,
  };
}

export function createMakeCodeArcadeAdapter(systemDescriptor = MAKECODE_ARCADE_SYSTEM_DESCRIPTOR) {
  const descriptor = assertDescriptorForSystem(
    systemDescriptor,
    "makecode-arcade",
    "MakeCode Arcade",
  );
  const maxFuel = descriptor.limits.maxFuelPerFrame;
  const rgbaOut = new Uint8Array(ARCADE_PIXELS * 4);

  let state = null;
  let pinnedBytes = null;
  let loadedSha256 = null;
  let loadedCartId = null;
  let loaded = false;
  let paused = false;
  let lastErrorCode = null;

  function nextRand() {
    let x = state.rng >>> 0;
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    state.rng = x >>> 0;
    return x >>> 0;
  }

  function setPixel(x, y, col) {
    const xi = x | 0;
    const yi = y | 0;
    if (xi < 0 || xi >= ARCADE_WIDTH || yi < 0 || yi >= ARCADE_HEIGHT) return;
    state.fb[yi * ARCADE_WIDTH + xi] = col & 0x0f;
    state.frameDirty = true;
  }

  function fillRect(x, y, w, h, col, budget = null) {
    const c = col & 0x0f;
    const x0 = Math.max(0, x | 0);
    const y0 = Math.max(0, y | 0);
    const x1 = Math.min(ARCADE_WIDTH, (x | 0) + Math.max(0, w | 0));
    const y1 = Math.min(ARCADE_HEIGHT, (y | 0) + Math.max(0, h | 0));
    const area = Math.max(0, x1 - x0) * Math.max(0, y1 - y0);
    if (budget && area > 0) {
      const cost = Math.ceil(area / 64);
      if (budget.used + cost > budget.limit) throw new Error("fuel_exhausted");
      budget.used += cost;
    }
    for (let py = y0; py < y1; py++) {
      const row = py * ARCADE_WIDTH;
      for (let px = x0; px < x1; px++) state.fb[row + px] = c;
    }
    state.frameDirty = true;
  }

  function drawRect(x, y, w, h, col, budget = null) {
    const xi = x | 0;
    const yi = y | 0;
    const wi = Math.max(0, w | 0);
    const hi = Math.max(0, h | 0);
    if (wi === 0 || hi === 0) return;
    const xEnd = xi + wi - 1;
    const yEnd = yi + hi - 1;
    const cx0 = Math.max(0, xi);
    const cx1 = Math.min(ARCADE_WIDTH - 1, xEnd);
    const cy0 = Math.max(0, yi);
    const cy1 = Math.min(ARCADE_HEIGHT - 1, yEnd);
    if (cx0 > cx1 && cy0 > cy1) return;
    const topIn = yi >= 0 && yi < ARCADE_HEIGHT;
    const botIn = yEnd >= 0 && yEnd < ARCADE_HEIGHT;
    const leftIn = xi >= 0 && xi < ARCADE_WIDTH;
    const rightIn = xEnd >= 0 && xEnd < ARCADE_WIDTH;
    const spanX = cx0 <= cx1 ? cx1 - cx0 + 1 : 0;
    const spanY = cy0 <= cy1 ? cy1 - cy0 + 1 : 0;
    const pixels = (topIn ? spanX : 0) + (botIn ? spanX : 0) + (leftIn ? spanY : 0) + (rightIn ? spanY : 0);
    if (budget && pixels > 0) {
      const cost = Math.ceil(pixels / 64);
      if (budget.used + cost > budget.limit) throw new Error("fuel_exhausted");
      budget.used += cost;
    }
    if (cx0 <= cx1) {
      if (topIn) {
        for (let px = cx0; px <= cx1; px++) setPixel(px, yi, col);
      }
      if (botIn && yEnd !== yi) {
        for (let px = cx0; px <= cx1; px++) setPixel(px, yEnd, col);
      }
    }
    if (cy0 <= cy1) {
      if (leftIn) {
        for (let py = cy0; py <= cy1; py++) setPixel(xi, py, col);
      }
      if (rightIn && xEnd !== xi) {
        for (let py = cy0; py <= cy1; py++) setPixel(xEnd, py, col);
      }
    }
  }

  function drawLine(x0, y0, x1, y1, col, budget = null) {
    let cx = x0 | 0;
    let cy = y0 | 0;
    const tx = x1 | 0;
    const ty = y1 | 0;
    const dx = Math.abs(tx - cx);
    const dy = -Math.abs(ty - cy);
    const sx = cx < tx ? 1 : -1;
    const sy = cy < ty ? 1 : -1;
    let err = dx + dy;
    let guard = ARCADE_WIDTH + ARCADE_HEIGHT + 4;
    if (budget) {
      const steps = Math.min(guard, Math.max(dx, -dy) + 1);
      const cost = Math.max(1, Math.ceil(steps / 4));
      if (budget.used + cost > budget.limit) throw new Error("fuel_exhausted");
      budget.used += cost;
    }
    while (guard-- > 0) {
      setPixel(cx, cy, col);
      if (cx === tx && cy === ty) break;
      const e2 = err * 2;
      if (e2 >= dy) { err += dy; cx += sx; }
      if (e2 <= dx) { err += dx; cy += sy; }
    }
  }

  function drawText(text, x, y, col, budget = null) {
    const up = String(text).slice(0, 32).toUpperCase();
    if (budget && up.length > 0) {
      const cost = Math.max(1, Math.ceil((up.length * 20) / 8));
      if (budget.used + cost > budget.limit) throw new Error("fuel_exhausted");
      budget.used += cost;
    }
    let cx = x | 0;
    const cy = y | 0;
    for (let i = 0; i < up.length; i++) {
      const glyph = FONT_4X5[up[i]] || FONT_4X5[" "];
      for (let gy = 0; gy < 5; gy++) {
        const row = glyph[gy];
        for (let gx = 0; gx < 4; gx++) {
          if ((row >> (3 - gx)) & 1) setPixel(cx + gx, cy + gy, col);
        }
      }
      cx += 5;
    }
  }

  function drawSpriteEntity(ent) {
    const def = state.spriteDefs.get(ent.sprite);
    if (!def) return;
    const bx = Math.round(ent.x);
    const by = Math.round(ent.y);
    for (let sy = 0; sy < def.height; sy++) {
      const py = by + sy;
      if (py < 0 || py >= ARCADE_HEIGHT) continue;
      for (let sx = 0; sx < def.width; sx++) {
        const px = bx + sx;
        if (px < 0 || px >= ARCADE_WIDTH) continue;
        const c = def.pixels[sy * def.width + sx];
        if (c !== 0) state.fb[py * ARCADE_WIDTH + px] = c;
      }
    }
    if (ent.say) {
      const tx = Math.max(2, Math.min(ARCADE_WIDTH - ent.say.length * 5 - 4, bx));
      const ty = Math.max(2, by - 9);
      fillRect(tx - 1, ty - 1, ent.say.length * 5 + 1, 7, 1);
      drawText(ent.say, tx, ty, 15);
    }
  }

  function spritesOverlap(idA, idB) {
    const a = state.entities.get(idA);
    const b = state.entities.get(idB);
    if (!a || !b) return false;
    const da = state.spriteDefs.get(a.sprite);
    const db = state.spriteDefs.get(b.sprite);
    if (!da || !db) return false;
    return (
      a.x < b.x + db.width &&
      a.x + da.width > b.x &&
      a.y < b.y + db.height &&
      a.y + da.height > b.y
    );
  }

  function evalExpr(expr, budget, depth = 0) {
    if (depth > ARCADE_MAX_EXPR_DEPTH) {
      throw new Error("expr_depth_exceeded");
    }
    if (budget.used >= budget.limit) throw new Error("fuel_exhausted");
    budget.used += 1;

    if (expr === null || typeof expr === "number" || typeof expr === "boolean" || typeof expr === "string") {
      return expr;
    }
    if (typeof expr !== "object" || Array.isArray(expr)) return 0;

    if ("var" in expr) return state.vars.get(String(expr.var)) ?? 0;
    if ("score" in expr) return state.score;
    if ("btn" in expr) {
      const mask = BTN_BY_NAME[String(expr.btn).toLowerCase()] || 0;
      return (state.buttons & mask) !== 0;
    }
    if ("rand" in expr && Array.isArray(expr.rand)) {
      const lo = Number(evalExpr(expr.rand[0], budget, depth + 1)) | 0;
      const hi = Number(evalExpr(expr.rand[1], budget, depth + 1)) | 0;
      if (hi <= lo) return lo;
      return lo + (nextRand() % (hi - lo + 1));
    }
    if ("prop" in expr && Array.isArray(expr.prop)) {
      const ent = state.entities.get(String(expr.prop[0]));
      const field = String(expr.prop[1]);
      if (!ent) return 0;
      if (field === "x" || field === "y" || field === "vx" || field === "vy") return ent[field];
      return 0;
    }
    if ("overlaps" in expr && Array.isArray(expr.overlaps)) {
      return spritesOverlap(String(expr.overlaps[0]), String(expr.overlaps[1]));
    }
    if ("not" in expr) {
      return !evalExpr(expr.not, budget, depth + 1);
    }
    if ("bin" in expr && Array.isArray(expr.bin) && expr.bin.length === 3) {
      const op = expr.bin[0];
      const l = evalExpr(expr.bin[1], budget, depth + 1);
      const r = evalExpr(expr.bin[2], budget, depth + 1);
      switch (op) {
        case "+": return Number(l) + Number(r);
        case "-": return Number(l) - Number(r);
        case "*": return Number(l) * Number(r);
        case "/": return Number(r) === 0 ? 0 : Number(l) / Number(r);
        case "%": return Number(r) === 0 ? 0 : Number(l) % Number(r);
        case "==": return l === r;
        case "!=": return l !== r;
        case "<": return Number(l) < Number(r);
        case "<=": return Number(l) <= Number(r);
        case ">": return Number(l) > Number(r);
        case ">=": return Number(l) >= Number(r);
        case "&&": return Boolean(l) && Boolean(r);
        case "||": return Boolean(l) || Boolean(r);
        default: return 0;
      }
    }
    return 0;
  }

  function execBlock(cmds, budget, callDepth = 0) {
    if (!Array.isArray(cmds)) return;
    for (const cmd of cmds) {
      if (budget.used >= budget.limit) throw new Error("fuel_exhausted");
      budget.used += 1;
      if (!cmd || typeof cmd !== "object") continue;

      switch (cmd.op) {
        case "set": {
          const name = String(cmd.name || "");
          if (DANGEROUS_KEYS.has(name)) {
            throw new Error("forbidden_key");
          }
          if (!state.vars.has(name) && state.vars.size >= ARCADE_MAX_VARS) {
            throw new Error("var_limit_exceeded");
          }
          state.vars.set(name, evalExpr(cmd.value, budget));
          break;
        }
        case "inc": {
          const name = String(cmd.name || "");
          if (DANGEROUS_KEYS.has(name)) {
            throw new Error("forbidden_key");
          }
          if (!state.vars.has(name) && state.vars.size >= ARCADE_MAX_VARS) {
            throw new Error("var_limit_exceeded");
          }
          const cur = Number(state.vars.get(name) ?? 0);
          const by = Number(evalExpr(cmd.by ?? 1, budget));
          state.vars.set(name, cur + by);
          break;
        }
        case "if": {
          if (evalExpr(cmd.cond, budget)) execBlock(cmd.then, budget, callDepth);
          else if (cmd.else) execBlock(cmd.else, budget, callDepth);
          break;
        }
        case "repeat": {
          const count = Math.max(0, Math.min(maxFuel, Number(evalExpr(cmd.count, budget)) | 0));
          for (let i = 0; i < count; i++) {
            execBlock(cmd.body, budget, callDepth);
          }
          break;
        }
        case "while": {
          while (evalExpr(cmd.cond, budget)) {
            execBlock(cmd.body, budget, callDepth);
          }
          break;
        }
        case "call": {
          if (callDepth >= ARCADE_MAX_CALL_DEPTH) throw new Error("call_depth_exceeded");
          const fn = state.functions.get(String(cmd.name || ""));
          if (fn) execBlock(fn, budget, callDepth + 1);
          break;
        }
        case "scene.bg": {
          const color = Number(evalExpr(cmd.color, budget)) & 0x0f;
          const cost = Math.ceil((ARCADE_WIDTH * ARCADE_HEIGHT) / 16);
          if (budget.used + cost > budget.limit) throw new Error("fuel_exhausted");
          budget.used += cost;
          state.bgColor = color;
          state.fb.fill(state.bgColor);
          state.frameDirty = true;
          break;
        }
        case "scene.pixel": {
          setPixel(
            evalExpr(cmd.x, budget),
            evalExpr(cmd.y, budget),
            evalExpr(cmd.color, budget)
          );
          break;
        }
        case "scene.fillRect": {
          fillRect(
            evalExpr(cmd.x, budget),
            evalExpr(cmd.y, budget),
            evalExpr(cmd.w, budget),
            evalExpr(cmd.h, budget),
            evalExpr(cmd.color, budget),
            budget
          );
          break;
        }
        case "scene.drawRect": {
          drawRect(
            evalExpr(cmd.x, budget),
            evalExpr(cmd.y, budget),
            evalExpr(cmd.w, budget),
            evalExpr(cmd.h, budget),
            evalExpr(cmd.color, budget),
            budget
          );
          break;
        }
        case "scene.drawLine": {
          drawLine(
            evalExpr(cmd.x0, budget),
            evalExpr(cmd.y0, budget),
            evalExpr(cmd.x1, budget),
            evalExpr(cmd.y1, budget),
            evalExpr(cmd.color, budget),
            budget
          );
          break;
        }
        case "scene.text": {
          drawText(
            evalExpr(cmd.text, budget),
            evalExpr(cmd.x, budget),
            evalExpr(cmd.y, budget),
            evalExpr(cmd.color ?? 1, budget),
            budget
          );
          break;
        }
        case "sprite.create": {
          const id = String(cmd.id || "");
          if (!state.entities.has(id) && state.entities.size >= ARCADE_MAX_SPRITES) {
            throw new Error("sprite_limit_exceeded");
          }
          state.entities.set(id, {
            id,
            sprite: String(cmd.sprite || ""),
            kind: String(cmd.kind || "player"),
            x: Number(evalExpr(cmd.x ?? 0, budget)),
            y: Number(evalExpr(cmd.y ?? 0, budget)),
            vx: 0,
            vy: 0,
            say: "",
          });
          break;
        }
        case "sprite.move": {
          const ent = state.entities.get(String(cmd.id || ""));
          if (ent) {
            ent.x += Number(evalExpr(cmd.dx ?? 0, budget));
            ent.y += Number(evalExpr(cmd.dy ?? 0, budget));
          }
          break;
        }
        case "sprite.setPos": {
          const ent = state.entities.get(String(cmd.id || ""));
          if (ent) {
            ent.x = Number(evalExpr(cmd.x ?? ent.x, budget));
            ent.y = Number(evalExpr(cmd.y ?? ent.y, budget));
          }
          break;
        }
        case "sprite.setVel": {
          const ent = state.entities.get(String(cmd.id || ""));
          if (ent) {
            ent.vx = Number(evalExpr(cmd.vx ?? ent.vx, budget));
            ent.vy = Number(evalExpr(cmd.vy ?? ent.vy, budget));
          }
          break;
        }
        case "sprite.say": {
          const ent = state.entities.get(String(cmd.id || ""));
          if (ent) ent.say = String(evalExpr(cmd.text ?? "", budget)).slice(0, 24);
          break;
        }
        case "sprite.clamp": {
          const ent = state.entities.get(String(cmd.id || ""));
          if (ent) {
            const def = state.spriteDefs.get(ent.sprite);
            const w = def ? def.width : 8;
            const h = def ? def.height : 8;
            ent.x = Math.max(0, Math.min(ARCADE_WIDTH - w, ent.x));
            ent.y = Math.max(0, Math.min(ARCADE_HEIGHT - h, ent.y));
          }
          break;
        }
        case "info.setScore": {
          state.score = Number(evalExpr(cmd.value ?? 0, budget)) | 0;
          break;
        }
        case "info.changeScore": {
          state.score += Number(evalExpr(cmd.by ?? 1, budget)) | 0;
          break;
        }
        case "music.playTone": {
          if (state.audioEvents.length >= MAX_AUDIO_EVENTS) state.audioEvents.shift();
          state.audioEvents.push({
            frame: state.frameCount,
            freq: Number(evalExpr(cmd.freq ?? 440, budget)),
            durationMs: Number(evalExpr(cmd.durationMs ?? 120, budget)),
          });
          break;
        }
        default:
          throw new Error("unknown_command");
      }
    }
  }

  function initFromBytes(clonedBytes) {
    const parsed = parseArcadeBundle(clonedBytes, { maxRomBytes: descriptor.limits.maxRomBytes });
    if (!parsed.ok) return parsed;
    state = createInitialState(parsed);
    pinnedBytes = clonedBytes;
    loadedSha256 = parsed.digest;
    loaded = true;
    paused = false;
    lastErrorCode = null;
    return { ok: true, sha256: parsed.digest, sizeBytes: parsed.sizeBytes, title: parsed.title };
  }

  return Object.freeze({
    describe: () => descriptor,
    validate(rawBytes) {
      const res = parseArcadeBundle(rawBytes, { maxRomBytes: descriptor.limits.maxRomBytes });
      if (!res.ok) return res;
      return { ok: true, digest: res.digest, sizeBytes: res.sizeBytes, profileId: descriptor.profileId, title: res.title };
    },
    load(rawBytes, rawMeta) {
      const meta = rawMeta !== null && typeof rawMeta === "object" ? rawMeta : {};
      const bytes = toBytes(rawBytes);
      if (!bytes) return { ok: false, code: "invalid_input", reason: "bundle must be Uint8Array or ArrayBuffer" };
      const cloned = new Uint8Array(bytes);
      const res = initFromBytes(cloned);
      if (!res.ok) return res;
      loadedCartId =
        typeof meta.cartId === "string" && meta.cartId.trim()
          ? meta.cartId.trim()
          : `makecode-arcade/${res.sha256.slice(0, 12)}`;
      return { ...res, cartId: loadedCartId };
    },
    runFrame() {
      if (!loaded || !state) return { ok: false, code: "not_loaded", reason: "no arcade bundle loaded" };
      if (paused) return { ok: true, paused: true, ran: false, frameCount: state.frameCount, fuelUsed: 0 };
      if (state.halted) {
        return { ok: state.errorCode === null, halted: true, ran: false, code: state.errorCode, frameCount: state.frameCount };
      }
      const budget = { used: 0, limit: maxFuel };
      try {
        if (!state.started) {
          state.fb.fill(state.bgColor);
          execBlock(state.onStart, budget, 0);
          state.started = true;
        }
        execBlock(state.onUpdate, budget, 0);
      } catch (err) {
        const code = err && typeof err.message === "string" ? err.message : "runtime_error";
        state.halted = true;
        state.errorCode = code;
        lastErrorCode = code;
        state.fuelUsed = budget.used;
        return { ok: false, code, fuelUsed: budget.used, frameCount: state.frameCount };
      }
      for (const ent of state.entities.values()) {
        ent.x += ent.vx;
        ent.y += ent.vy;
        drawSpriteEntity(ent);
      }
      state.fuelUsed = budget.used;
      state.frameCount += 1;
      state.frameDirty = true;
      return { ok: true, ran: true, frameCount: state.frameCount, fuelUsed: budget.used, frameDirty: true };
    },
    step() {
      return this.runFrame();
    },
    tickTimer() {
      if (!loaded || !state || paused || state.halted) return { ok: true, ticked: false, paused };
      return { ok: true, ticked: true, frameCount: state.frameCount };
    },
    setInput(rawInput) {
      const input = rawInput !== null && typeof rawInput === "object" ? rawInput : {};
      if (!loaded || !state) return;
      if (typeof input.buttons === "number") state.buttons = input.buttons & 0x3f;
    },
    keyDown(key) {
      if (!loaded || !state) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      state.buttons |= mask;
      return true;
    },
    keyUp(key) {
      if (!loaded || !state) return false;
      const mask = KEY_TO_BUTTON[key];
      if (!mask) return false;
      state.buttons &= ~mask;
      return true;
    },
    sendText() {
      return { ok: false, reason: "arcade simulator uses gamepad/keyboard events, not text stream input" };
    },
    getFrame() {
      if (!loaded || !state) {
        return { width: ARCADE_WIDTH, height: ARCADE_HEIGHT, rgba: new Uint8Array(ARCADE_PIXELS * 4), dirty: false };
      }
      let o = 0;
      for (let i = 0; i < ARCADE_PIXELS; i++) {
        const rgb = PALETTE[state.fb[i] & 0x0f];
        rgbaOut[o++] = rgb[0];
        rgbaOut[o++] = rgb[1];
        rgbaOut[o++] = rgb[2];
        rgbaOut[o++] = 255;
      }
      return { width: ARCADE_WIDTH, height: ARCADE_HEIGHT, rgba: rgbaOut.slice(), dirty: state.frameDirty };
    },
    pause() { paused = true; },
    resume() { paused = false; },
    resetSameRom() {
      if (!pinnedBytes) return { ok: false, code: "not_loaded", reason: "no arcade bundle pinned to reset" };
      const res = initFromBytes(new Uint8Array(pinnedBytes));
      return res.ok ? { ...res, cartId: loadedCartId } : res;
    },
    eject() {
      state = null;
      pinnedBytes = null;
      loadedSha256 = null;
      loadedCartId = null;
      rgbaOut.fill(0);
      loaded = false;
      paused = false;
      lastErrorCode = null;
    },
    snapshot() {
      if (!loaded || !state || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "no active arcade bundle to snapshot" };
      }
      const envelope = createSaveEnvelope({
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        cartId: loadedCartId,
        sha256: loadedSha256,
        stateVersion: 1,
        payload: {
          varsJson: JSON.stringify(Array.from(state.vars.entries())),
          entitiesJson: JSON.stringify(Array.from(state.entities.values())),
          fbBase64: bytesToBase64(state.fb),
          bgColor: state.bgColor,
          buttons: state.buttons,
          score: state.score,
          rng: state.rng,
          started: state.started,
          halted: state.halted,
          errorCode: state.errorCode,
          frameCount: state.frameCount,
          fuelUsed: state.fuelUsed,
          paused,
        },
      });
      return { ok: true, envelope };
    },
    restore(envelope) {
      if (!loaded || !state || !loadedSha256) {
        return { ok: false, code: "not_loaded", reason: "load matching arcade bundle before restoring" };
      }
      const check = validateSaveEnvelope(envelope, {
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        sha256: loadedSha256,
      });
      if (!check.ok) {
        lastErrorCode = check.code;
        return check;
      }
      const env = check.value;
      if (env.stateVersion !== 1) {
        lastErrorCode = "unsupported_state_version";
        return { ok: false, code: "unsupported_state_version", reason: `unsupported arcade save version ${env.stateVersion}` };
      }
      const p = env.payload;
      if (
        !p ||
        typeof p.varsJson !== "string" ||
        p.varsJson.length > MAX_VARS_JSON_LEN ||
        typeof p.entitiesJson !== "string" ||
        p.entitiesJson.length > MAX_ENTITIES_JSON_LEN ||
        typeof p.fbBase64 !== "string" ||
        p.fbBase64.length > MAX_FB_B64_LEN ||
        !Number.isInteger(p.frameCount) ||
        p.frameCount < 0 ||
        typeof p.halted !== "boolean" ||
        typeof p.paused !== "boolean" ||
        !(p.errorCode === null || p.errorCode === undefined || (typeof p.errorCode === "string" && p.errorCode.length <= MAX_ERROR_CODE_LEN))
      ) {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "arcade save payload invalid" };
      }
      let nextVars, nextEntities, nextFb;
      try {
        nextFb = base64ToBytes(p.fbBase64, MAX_FB_B64_LEN);
        if (nextFb.length !== ARCADE_PIXELS) throw new Error("bad fb length");
        const vArr = JSON.parse(p.varsJson);
        const eArr = JSON.parse(p.entitiesJson);
        if (hasDangerousKeysRecursive(vArr) || hasDangerousKeysRecursive(eArr)) {
          throw new Error("forbidden key in arcade save payload");
        }
        if (!Array.isArray(vArr) || vArr.length > ARCADE_MAX_VARS) {
          throw new Error("bad vars array");
        }
        if (!Array.isArray(eArr) || eArr.length > ARCADE_MAX_SPRITES) {
          throw new Error("bad entities array");
        }
        nextVars = new Map();
        for (const entry of vArr) {
          if (
            !Array.isArray(entry) ||
            entry.length !== 2 ||
            typeof entry[0] !== "string" ||
            entry[0].length > 64 ||
            DANGEROUS_KEYS.has(entry[0]) ||
            (typeof entry[1] === "string" && entry[1].length > 256)
          ) {
            throw new Error("bad var entry");
          }
          nextVars.set(entry[0], entry[1]);
        }
        nextEntities = new Map();
        for (const e of eArr) {
          if (
            !e ||
            typeof e !== "object" ||
            Array.isArray(e) ||
            typeof e.id !== "string" ||
            e.id.length > 64 ||
            DANGEROUS_KEYS.has(e.id) ||
            typeof e.sprite !== "string" ||
            e.sprite.length > 64 ||
            (e.kind !== undefined && (typeof e.kind !== "string" || e.kind.length > 64)) ||
            !Number.isFinite(e.x) ||
            !Number.isFinite(e.y) ||
            !Number.isFinite(e.vx) ||
            !Number.isFinite(e.vy) ||
            (e.say !== undefined && (typeof e.say !== "string" || e.say.length > 24))
          ) {
            throw new Error("bad entity entry");
          }
          nextEntities.set(e.id, {
            id: e.id,
            sprite: e.sprite,
            kind: e.kind ?? "player",
            x: e.x,
            y: e.y,
            vx: e.vx,
            vy: e.vy,
            say: e.say ?? "",
          });
        }
      } catch {
        lastErrorCode = "invalid_payload";
        return { ok: false, code: "invalid_payload", reason: "corrupt arcade save payload data" };
      }
      // Atomic commit.
      state.vars = nextVars;
      state.entities = nextEntities;
      state.fb.set(nextFb);
      state.bgColor = (Number(p.bgColor) || 0) & 0x0f;
      state.buttons = (Number(p.buttons) || 0) & 0x3f;
      state.score = Number.isFinite(Number(p.score)) ? Number(p.score) : 0;
      state.rng = (Number(p.rng) >>> 0) || 1;
      state.started = Boolean(p.started);
      state.halted = p.halted;
      state.errorCode = typeof p.errorCode === "string" ? p.errorCode : null;
      state.frameCount = p.frameCount;
      state.fuelUsed = Number.isFinite(Number(p.fuelUsed)) ? Math.max(0, Number(p.fuelUsed)) : 0;
      paused = p.paused;
      state.frameDirty = true;
      lastErrorCode = state.errorCode;
      return { ok: true };
    },
    getDiagnostics() {
      return Object.freeze({
        runtimeId: descriptor.runtimeId,
        systemId: descriptor.systemId,
        profileId: descriptor.profileId,
        guestHash: loaded ? loadedSha256 : null,
        executionTier: "browser-js-interpreter",
        frameCount: state ? state.frameCount : 0,
        loadMs: 0,
        frameMs: 0,
        guestMs: 0,
        abiMs: 0,
        renderMs: 0,
        budgetMs: BUDGET_MS,
        budgetMisses: 0,
        fuelUsed: state ? state.fuelUsed : 0,
        memBytes: state ? ARCADE_PIXELS + state.entities.size * 64 + state.vars.size * 16 : 0,
        cycles: state ? state.frameCount : 0,
        pc: 0,
        timers: 0,
        audioUnderruns: 0,
        halted: !state ? false : state.halted,
        frameDirty: state ? state.frameDirty : false,
        audioEvents: state ? state.audioEvents.length : 0,
        paused,
        loaded,
        stepMode: "frame",
        instructionStep: false,
        lastErrorCode,
      });
    },
    getAudioEvents() {
      return Object.freeze(state ? state.audioEvents.map((ev) => Object.freeze({ ...ev })) : []);
    },
    getGameState() {
      if (!state) return null;
      return Object.freeze({
        title: state.title,
        score: state.score,
        frameCount: state.frameCount,
        vars: Object.fromEntries(state.vars.entries()),
        entities: Array.from(state.entities.values()).map((e) => Object.freeze({ ...e })),
      });
    },
    getDebugState() {
      if (!loaded || !state) {
        return {
          pc: 0,
          registers: {},
          flags: {},
          cycleCount: 0,
          frameCount: 0,
          memorySize: 0,
          vramSize: ARCADE_PIXELS,
          regions: [],
        };
      }
      return {
        pc: 0,
        registers: {
          score: state.score,
          bgColor: state.bgColor,
          buttons: state.buttons,
          entityCount: state.entities.size,
          varCount: state.vars.size,
          rng: state.rng,
          fuelUsed: state.fuelUsed,
        },
        flags: {
          started: state.started,
          halted: state.halted,
          paused,
        },
        cycleCount: state.frameCount,
        frameCount: state.frameCount,
        memorySize: state.fb.length,
        vramSize: state.fb.length,
        regions: [{ name: "framebuffer", offset: 0, size: state.fb.length }],
      };
    },
    readMemory(offset, length) {
      if (!loaded || !state) return new Uint8Array(0);
      const totalSize = state.fb.length;
      if (!Number.isFinite(offset) || !Number.isFinite(length) || totalSize <= 0) {
        return new Uint8Array(0);
      }
      const start = Math.trunc(offset);
      const len = Math.trunc(length);
      if (start < 0 || len <= 0 || start >= totalSize) {
        return new Uint8Array(0);
      }
      const end = Math.min(totalSize, start + len);
      return state.fb.slice(start, end);
    },
    getVramSnapshot() {
      return {
        width: ARCADE_WIDTH,
        height: ARCADE_HEIGHT,
        pixels: loaded && state ? new Uint8Array(rgbaOut) : new Uint8Array(0),
      };
    },
  });
}

export function createAdapter(options) {
  const { descriptor } = resolveSingleSystemAdapterDescriptor(
    options,
    "makecode-arcade",
    "MakeCode Arcade",
    MAKECODE_ARCADE_SYSTEM_DESCRIPTOR,
  );
  return createMakeCodeArcadeAdapter(descriptor);
}
