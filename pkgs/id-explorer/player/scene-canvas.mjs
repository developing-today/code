// Standalone declarative 2D sprite, tilemap, and HUD canvas renderer.
// Pure, zero-dependency, CSP-safe ES module (strictly Canvas2D API calls only).
// Natively understands records.scene payloads from star-swarm, girder-climb,
// bubble-keep, ember-quest, and generic declarative scene/tilemap objects.
// Works seamlessly with both real browser <canvas> / OffscreenCanvas and minimal
// mock Canvas2D contexts in Node tests.

// --- Hard safety & DoS bounds ------------------------------------------------

export const MAX_SCENE_BYTES = 65536; // 64 KiB serialized JSON cap
export const MAX_ENTITIES = 256;
export const MAX_PARTICLES = 128;
export const MAX_PROJECTILES = 128;
export const MAX_BEAMS = 64;
export const MAX_LAYERS = 8;
export const MAX_TILE_DIM = 128;
export const MAX_TILE_CELLS = 4096;
export const MAX_ATLAS_SPRITES = 256;
export const MAX_BITMAP_CACHE = 512;
export const MAX_SPRITE_DIM = 64;
export const MAX_BOARD_DIM = 256;
export const MAX_COORD = 10000;
export const MAX_HP = 10000;
export const MAX_DPR = 4;

const DEFAULT_BOARD_W = 48;
const DEFAULT_BOARD_H = 24;
const DEFAULT_LETTERBOX = "#090d1b";
const MAX_CANVAS_DIM = 8192;
const MAX_SCAN_FACTOR = 4;
const HEX_COLOR_RE = /^#(?:[0-9a-fA-F]{3}|[0-9a-fA-F]{6})$/;
const CONTROL_CHAR_RE = /[\x00-\x1f\x7f]/g;
const FORBIDDEN_KEYS = new Set(["__proto__", "constructor", "prototype"]);
const NORMALIZED_SCENES = new WeakSet();
const TEXT_ENCODER = typeof TextEncoder === "function" ? new TextEncoder() : null;

// --- Canonical Grove 33-color palette & theme ramps (id-sprites/web/art.mjs) -

function makePalette(hexList) {
  return Object.freeze(["", ...hexList.trim().split(/\s+/).map((h) => "#" + h.toLowerCase())]);
}

export const PALETTE_THEMES = Object.freeze({
  grove: makePalette(`
    15182f 303753 596482 9dacc2 fff9e4 48283b 905041 d8864e ffd499
    802e49 e44948 ff8837 ffc94c fff191 114844 20805b 6ab844 c4ea75
    103f60 107986 35d6bd abffee 253677 3e68ce 5bbaf8 c2eaff
    4b276d 9252b6 d497ff ffd4e7 b83377 ff7ca6`),
  ember: makePalette(`
    230f25 412141 754158 bb7980 fff4cc 512130 9a3931 e66336 ffb36d
    a92834 ee3542 ff7225 ffb537 ffe784 712539 ab512a f58c40 ffd571
    432355 923559 ef6573 ffc6a6 362056 784080 bc73a8 fdd9d8
    621943 b52663 ff6792 ffd3b9 ca2457 ff8a89`),
  tide: makePalette(`
    061730 103457 286987 84bcca effffd 1f3855 456776 73a191 f1d898
    952d52 e0505f ff8f62 ffc854 fff6a0 063d53 08666c 25b991 a0f6a2
    0c396d 0767a0 00bbdd 97ffef 152361 294fbd 419de3 c3edfb
    332679 7361d1 adafff f8e0ff b94086 ff92bd`),
  dusk: makePalette(`
    110e30 241c4c 564b84 8b83bc fff6eb 411f4e 834176 cd6991 ffaea6
    752050 d23864 ff6d5c ffb582 fff0bf 1b2955 41528d 749bae b0e3c9
    1c366c 4064a8 72bcef c4f6ff 211e67 5746b8 9d88ff dbd4ff
    4a1f79 964bca e882ff ffd8fc b93190 ff8cc0`),
  orchid: makePalette(`
    201835 51335b 936484 cf9fbb fffff5 552845 965161 d17d7d ffd1b6
    9e2454 ef3d6c ff7861 ffb464 fff188 411f62 8b3897 d56ebb f2bdea
    25455c 237473 51cec3 d4ffdb 3c347a 7760bc aa98f7 ebe3ff
    721c63 c74090 ff9cd2 ffe4ee b93076 ff7f9c`),
  frost: makePalette(`
    081932 1e3a58 516f91 a2bfd8 ffffff 303655 646789 b4a5b7 f0d3c6
    663d78 d66894 fe9a94 ffcd94 fff2cf 143858 236499 59b3c6 c4f8e1
    0b4479 1984b5 55def5 c5fcff 202f71 4c65bf 97b8fa e5f2ff
    42356e 8362b3 cbb4fa ffe8fe ad5489 f6acce`),
  copper: makePalette(`
    211411 473328 7d5e41 c7a877 fff4c2 482115 864328 d47939 ffc383
    792720 c63f23 f47d27 fdbb3f fff28a 3d3821 79632d bba440 f1e079
    233c3b 44644e 99b578 e5f6b1 2c3032 596059 b5b296 f1eccb
    4c2530 914737 d98554 ffe1a4 a64229 f69658`),
  moon: makePalette(`
    0d1126 1c263e 37445d 71869f e3f6ff 27223f 494265 837a9c c0bbd1
    572e67 a14181 ea7992 f5bea3 fff7c0 102c43 215365 569399 afe4da
    143754 1d617b 3dbdc8 b2ffff 152865 3854a1 698add bdd9ff
    382667 6043a1 9d85e8 f7e1ff 863271 e873b8`),
});

export const GROVE_PALETTE = PALETTE_THEMES.grove;

// --- Validation & sanitization helpers ---------------------------------------

function hasOwn(obj, key) {
  return Object.prototype.hasOwnProperty.call(obj, key);
}

function isPlainObject(value) {
  if (value === null || typeof value !== "object" || Array.isArray(value)) {
    return false;
  }
  let proto;
  try {
    proto = Object.getPrototypeOf(value);
  } catch {
    return false;
  }
  return proto === Object.prototype || proto === null;
}

function readOwn(obj, key) {
  if (FORBIDDEN_KEYS.has(key) || !isPlainObject(obj) || !hasOwn(obj, key)) {
    return undefined;
  }
  return obj[key];
}

function readOpt(obj, key, fallback = undefined) {
  if (FORBIDDEN_KEYS.has(key)) return fallback;
  try {
    return obj && hasOwn(obj, key) ? obj[key] : fallback;
  } catch {
    return fallback;
  }
}

function utf8ByteLength(str) {
  if (TEXT_ENCODER) return TEXT_ENCODER.encode(str).length;
  return str.length * 3;
}

export function snapInt(value) {
  if (typeof value !== "number" || !Number.isFinite(value)) return 0;
  const rounded = Math.round(value);
  return rounded === 0 ? 0 : rounded;
}

function clampNumber(value, min, max, fallback = 0) {
  if (typeof value !== "number" || !Number.isFinite(value)) return fallback;
  if (value < min) return min;
  if (value > max) return max;
  return value;
}

function clampInt(value, min, max, fallback = 0) {
  if (typeof value !== "number" || !Number.isFinite(value)) return fallback;
  const n = Math.trunc(value);
  if (n < min) return min;
  if (n > max) return max;
  return n === 0 ? 0 : n;
}

function toBoolFlag(value) {
  if (typeof value === "string") {
    const bounded = value.length > 16 ? value.slice(0, 16) : value;
    const lower = bounded.trim().toLowerCase();
    return lower === "true" || lower === "1" || lower === "yes";
  }
  return Boolean(value);
}

function safeString(value, maxLen = 64, fallback = "") {
  if (typeof value !== "string") return fallback;
  const bounded = value.length > maxLen * 4 ? value.slice(0, maxLen * 4) : value;
  const clean = bounded.replace(CONTROL_CHAR_RE, "").trim();
  if (!clean) return fallback;
  return clean.length > maxLen ? clean.slice(0, maxLen) : clean;
}

function safeSpriteName(value) {
  if (typeof value !== "string") return "";
  const bounded = value.length > 256 ? value.slice(0, 256) : value;
  const clean = bounded.replace(CONTROL_CHAR_RE, "").trim();
  if (!clean || clean.length > 64 || FORBIDDEN_KEYS.has(clean)) return "";
  return clean;
}

/**
 * Strictly validate a CSS hex color (#RGB or #RRGGBB).
 * Returns normalized lowercase #rrggbb or `fallback` (default null).
 * Rejects rgb(), url(), semicolons, whitespace-injected strings, 4/8-digit alpha, etc.
 */
export function validateColor(value, fallback = null) {
  if (typeof value !== "string") return fallback;
  if (value.length !== 4 && value.length !== 7) return fallback;
  if (!HEX_COLOR_RE.test(value)) return fallback;
  const lower = value.toLowerCase();
  if (lower.length === 4) {
    return "#" + lower[1] + lower[1] + lower[2] + lower[2] + lower[3] + lower[3];
  }
  return lower;
}

/**
 * Resolve a palette from a theme name or array of up to 33 hex entries.
 * Index 0 is always "" (transparent). Invalid entries fall back to Grove.
 */
export function resolvePalette(input, themeHint = "grove") {
  const base =
    typeof themeHint === "string" && hasOwn(PALETTE_THEMES, themeHint)
      ? PALETTE_THEMES[themeHint]
      : GROVE_PALETTE;
  if (typeof input === "string") {
    const key = (input.length > 64 ? input.slice(0, 64) : input).trim().toLowerCase();
    return hasOwn(PALETTE_THEMES, key) ? [...PALETTE_THEMES[key]] : [...base];
  }
  if (!Array.isArray(input)) {
    return [...base];
  }
  const out = [...base];
  out[0] = "";
  const limit = Math.min(input.length, 33);
  for (let i = 1; i < limit; i++) {
    if (!hasOwn(input, i)) continue;
    const valid = validateColor(input[i], null);
    if (valid !== null) out[i] = valid;
  }
  return out;
}

function safeJsonParse(raw) {
  if (typeof raw !== "string") return { ok: false, value: null };
  if (raw.length === 0 || raw.length > MAX_SCENE_BYTES) return { ok: false, value: null };
  if (utf8ByteLength(raw) > MAX_SCENE_BYTES) return { ok: false, value: null };
  try {
    const value = JSON.parse(raw, (key, val) => {
      if (FORBIDDEN_KEYS.has(key)) return undefined;
      return val;
    });
    return { ok: true, value };
  } catch {
    return { ok: false, value: null };
  }
}

function hasDangerousKeys(obj) {
  if (!obj || typeof obj !== "object") return false;
  for (const key of FORBIDDEN_KEYS) {
    if (hasOwn(obj, key)) return true;
  }
  return false;
}

// --- Sprite atlas cache & indexed pixel decoder ------------------------------

/**
 * Decode an ASCII-encoded indexed sprite string (ember-quest / id-sprites format:
 * byte - 48 => palette index 0..32). Invalid/out-of-range chars decode to 0.
 */
export function decodeAsciiPixels(str, expectedLen) {
  if (typeof str !== "string" || !Number.isInteger(expectedLen) || expectedLen < 1) {
    return null;
  }
  if (str.length !== expectedLen) return null;
  const out = new Uint8Array(expectedLen);
  for (let i = 0; i < expectedLen; i++) {
    const idx = str.charCodeAt(i) - 48;
    out[i] = idx >= 1 && idx <= 32 ? idx : 0;
  }
  return out;
}

/**
 * Validate and normalize a sprite definition.
 * Accepts `{ name, width/w, height/h, pixels|data, frame_ms|frameMs, slot }`.
 * `pixels` may be an array/Uint8Array of palette indices (0..32), an array of
 * validated hex strings ("" for transparent), or an ASCII string (`byte - 48`).
 */
export function normalizeSpriteDef(def) {
  try {
    if (!isPlainObject(def) || hasDangerousKeys(def)) return null;
    const name = safeSpriteName(readOwn(def, "name"));
    if (!name) return null;

    const rawW = readOwn(def, "width") ?? readOwn(def, "w");
    const rawH = readOwn(def, "height") ?? readOwn(def, "h");
    if (typeof rawW !== "number" || typeof rawH !== "number") return null;
    if (!Number.isInteger(rawW) || !Number.isInteger(rawH)) return null;
    if (rawW < 1 || rawW > MAX_SPRITE_DIM || rawH < 1 || rawH > MAX_SPRITE_DIM) return null;

    const expected = rawW * rawH;
    const rawPixels = readOwn(def, "pixels") ?? readOwn(def, "data");
    let pixels = null;
    let colors = null;

    if (typeof rawPixels === "string") {
      pixels = decodeAsciiPixels(rawPixels, expected);
      if (!pixels) return null;
    } else if (Array.isArray(rawPixels) || rawPixels instanceof Uint8Array) {
      if (rawPixels.length !== expected) return null;
      let isColorArray = false;
      if (Array.isArray(rawPixels)) {
        for (let i = 0; i < expected; i++) {
          if (!hasOwn(rawPixels, i)) continue;
          if (typeof rawPixels[i] === "string") {
            isColorArray = true;
            break;
          }
        }
      }
      if (isColorArray) {
        colors = new Array(expected);
        for (let i = 0; i < expected; i++) {
          if (!hasOwn(rawPixels, i)) {
            colors[i] = "";
            continue;
          }
          const entry = rawPixels[i];
          colors[i] = entry === "" || entry === null ? "" : validateColor(entry, "");
        }
      } else {
        pixels = new Uint8Array(expected);
        for (let i = 0; i < expected; i++) {
          if (!hasOwn(rawPixels, i)) continue;
          const v = rawPixels[i];
          pixels[i] =
            typeof v === "number" && Number.isInteger(v) && v >= 1 && v <= 32 ? v : 0;
        }
      }
    } else {
      return null;
    }

    const rawFrameMs = readOwn(def, "frame_ms") ?? readOwn(def, "frameMs");
    const frameMs = clampInt(rawFrameMs, 16, 10000, 160);
    const slot = safeString(readOwn(def, "slot"), 24, "entity");

    return {
      name,
      width: rawW,
      height: rawH,
      pixels,
      colors,
      frameMs,
      slot,
    };
  } catch {
    return null;
  }
}

function buildRowRuns(sprite, palette, flipX, flipY, tint) {
  const { width, height, pixels, colors } = sprite;
  const runs = [];
  for (let row = 0; row < height; row++) {
    const sy = flipY ? height - 1 - row : row;
    let col = 0;
    while (col < width) {
      const sx = flipX ? width - 1 - col : col;
      const idx = sy * width + sx;
      const hex = colors
        ? colors[idx]
        : pixels[idx] > 0 && pixels[idx] <= 32
          ? palette[pixels[idx]]
          : "";
      if (!hex) {
        col++;
        continue;
      }
      const paint = tint || hex;
      let end = col + 1;
      while (end < width) {
        const nsx = flipX ? width - 1 - end : end;
        const nidx = sy * width + nsx;
        const nhex = colors
          ? colors[nidx]
          : pixels[nidx] > 0 && pixels[nidx] <= 32
            ? palette[pixels[nidx]]
            : "";
        if (!nhex || (tint ? tint : nhex) !== paint) break;
        end++;
      }
      runs.push({ x: col, y: row, w: end - col, h: 1, color: paint });
      col = end;
    }
  }
  return runs;
}

function hexToRgbBytes(hex) {
  const v = validateColor(hex, null);
  if (!v) return [0, 0, 0, 0];
  return [
    parseInt(v.slice(1, 3), 16),
    parseInt(v.slice(3, 5), 16),
    parseInt(v.slice(5, 7), 16),
    255,
  ];
}

function tryCreateOffscreenBitmap(sprite, palette, flipX, flipY, tint, canvasFactory) {
  if (typeof canvasFactory !== "function") return null;
  let off = null;
  try {
    off = canvasFactory(sprite.width, sprite.height);
  } catch {
    return null;
  }
  if (!off || typeof off.getContext !== "function") return null;
  const octx = off.getContext("2d");
  if (!octx) return null;

  if (typeof octx.createImageData === "function" && typeof octx.putImageData === "function") {
    try {
      const img = octx.createImageData(sprite.width, sprite.height);
      const data = img && img.data;
      if (!data) return null;
      for (let row = 0; row < sprite.height; row++) {
        const sy = flipY ? sprite.height - 1 - row : row;
        for (let col = 0; col < sprite.width; col++) {
          const sx = flipX ? sprite.width - 1 - col : col;
          const sidx = sy * sprite.width + sx;
          const hex = sprite.colors
            ? sprite.colors[sidx]
            : sprite.pixels[sidx] > 0 && sprite.pixels[sidx] <= 32
              ? palette[sprite.pixels[sidx]]
              : "";
          if (!hex) continue;
          const [r, g, b, a] = hexToRgbBytes(tint || hex);
          const didx = (row * sprite.width + col) * 4;
          data[didx] = r;
          data[didx + 1] = g;
          data[didx + 2] = b;
          data[didx + 3] = a;
        }
      }
      octx.putImageData(img, 0, 0);
      return off;
    } catch {
      return null;
    }
  }

  return null;
}

function defaultCanvasFactory(w, h) {
  if (typeof OffscreenCanvas === "function") {
    return new OffscreenCanvas(w, h);
  }
  if (typeof document !== "undefined" && typeof document.createElement === "function") {
    const c = document.createElement("canvas");
    c.width = w;
    c.height = h;
    return c;
  }
  return null;
}

/**
 * Create a bounded sprite atlas with lazy bitmap/RLE caching.
 * Safe against prototype pollution and memory exhaustion.
 */
export function createSpriteAtlas(opts = {}) {
  const safeOpts = isPlainObject(opts) ? opts : {};
  const maxSprites = clampInt(readOpt(safeOpts, "maxSprites"), 1, MAX_ATLAS_SPRITES, MAX_ATLAS_SPRITES);
  const maxCache = clampInt(readOpt(safeOpts, "maxCache"), 1, MAX_BITMAP_CACHE, MAX_BITMAP_CACHE);
  const rawCanvasFactory = readOpt(safeOpts, "canvasFactory");
  const canvasFactory =
    rawCanvasFactory === null ? null : rawCanvasFactory || defaultCanvasFactory;

  const sprites = new Map();
  const cache = new Map();

  function releaseCacheEntry(entry) {
    if (entry && entry.canvas) {
      try {
        entry.canvas.width = 0;
        entry.canvas.height = 0;
      } catch {
        // Ignore read-only/detached canvas objects during cleanup.
      }
    }
  }

  function evictCacheIfNeeded() {
    while (cache.size >= maxCache) {
      const oldest = cache.keys().next().value;
      if (oldest === undefined) break;
      releaseCacheEntry(cache.get(oldest));
      cache.delete(oldest);
    }
  }

  function register(def) {
    const norm = normalizeSpriteDef(def);
    if (!norm) return false;
    if (!sprites.has(norm.name) && sprites.size >= maxSprites) return false;
    sprites.set(norm.name, norm);
    // Invalidate stale cached variants for this sprite name.
    const prefix = norm.name + "\0";
    for (const [key, entry] of cache.entries()) {
      if (key.startsWith(prefix)) {
        releaseCacheEntry(entry);
        cache.delete(key);
      }
    }
    return true;
  }

  function registerManifest(manifest) {
    const scanCap = maxSprites * MAX_SCAN_FACTOR;
    if (Array.isArray(manifest)) {
      const limit = Math.min(manifest.length, scanCap);
      let count = 0;
      for (let i = 0; i < limit; i++) {
        if (!hasOwn(manifest, i)) continue;
        try {
          if (register(manifest[i])) count++;
        } catch {
          continue;
        }
      }
      return count;
    }
    let list;
    let defaultW;
    let defaultH;
    try {
      if (!isPlainObject(manifest) || hasDangerousKeys(manifest)) return 0;
      list = readOwn(manifest, "sprites");
      if (!Array.isArray(list)) return 0;
      defaultW = readOwn(manifest, "w") ?? readOwn(manifest, "width");
      defaultH = readOwn(manifest, "h") ?? readOwn(manifest, "height");
    } catch {
      return 0;
    }
    const limit = Math.min(list.length, scanCap);
    let count = 0;
    for (let i = 0; i < limit; i++) {
      if (!hasOwn(list, i)) continue;
      try {
        const entry = list[i];
        if (!isPlainObject(entry) || hasDangerousKeys(entry)) continue;
        const merged =
          readOwn(entry, "width") === undefined && readOwn(entry, "w") === undefined && defaultW
            ? { ...entry, w: defaultW, h: defaultH }
            : entry;
        if (register(merged)) count++;
      } catch {
        continue;
      }
    }
    return count;
  }

  function getBitmap(name, palette = GROVE_PALETTE, renderOpts = {}) {
    if (!sprites.has(name)) return null;
    const safeRenderOpts = isPlainObject(renderOpts) ? renderOpts : {};
    const sprite = sprites.get(name);
    const pal = resolvePalette(palette);
    const flipX = toBoolFlag(readOpt(safeRenderOpts, "flipX"));
    const flipY = toBoolFlag(readOpt(safeRenderOpts, "flipY"));
    const rawTint = readOpt(safeRenderOpts, "tint");
    const tint = rawTint ? validateColor(rawTint, null) : null;
    const palKey = pal.join(",");
    const cacheKey = `${name}\0${palKey}\0${tint || ""}\0${flipX ? 1 : 0}\0${flipY ? 1 : 0}`;
    if (cache.has(cacheKey)) return cache.get(cacheKey);

    evictCacheIfNeeded();
    const canvas = tryCreateOffscreenBitmap(sprite, pal, flipX, flipY, tint, canvasFactory);
    const entry = {
      name,
      width: sprite.width,
      height: sprite.height,
      canvas,
      runs: canvas ? null : buildRowRuns(sprite, pal, flipX, flipY, tint),
    };
    cache.set(cacheKey, entry);
    return entry;
  }

  return {
    register,
    registerManifest,
    has: (name) => typeof name === "string" && sprites.has(name),
    get: (name) => (typeof name === "string" ? sprites.get(name) || null : null),
    names: () => [...sprites.keys()],
    get size() {
      return sprites.size;
    },
    get cacheSize() {
      return cache.size;
    },
    getBitmap,
    clear() {
      for (const entry of cache.values()) {
        releaseCacheEntry(entry);
      }
      sprites.clear();
      cache.clear();
    },
  };
}

// --- Scene normalizer (multi-format, strictly clamped, never throws) ---------

const STAR_SWARM_KINDS = ["drone", "wasp", "flagship", "queen"];
const EMBER_ENEMY_KINDS = ["slime", "octo", "knight", "ghost", "warden"];
const EMBER_PROJ_KINDS = ["pebble", "ember", "boomerang", "bomb", "slash"];
const ROLE_ORDER = Object.freeze({
  prop: 0,
  pickup: 1,
  hazard: 2,
  enemy: 3,
  boss: 4,
  npc: 5,
  player: 6,
});

function inferRole(kind, explicitRole) {
  const r = safeString(explicitRole, 16, "").toLowerCase();
  if (hasOwn(ROLE_ORDER, r)) return r;
  const k = kind.toLowerCase();
  if (k === "player" || k === "hero" || k === "climber" || k === "dual-player") return "player";
  if (k === "queen" || k === "boss" || k === "warden" || k === "king-slime" || k === "ape") {
    return "boss";
  }
  if (k === "captive" || k === "npc") return "npc";
  if (
    k === "barrel" ||
    k === "fireball" ||
    k === "spring" ||
    k === "tub" ||
    k === "ghost" ||
    k === "hazard"
  ) {
    return "hazard";
  }
  if (
    k === "pickup" ||
    k === "hammer" ||
    k === "powerup" ||
    k === "heart" ||
    k === "key" ||
    k === "rupee" ||
    k === "crown" ||
    k === "candy"
  ) {
    return "pickup";
  }
  if (k === "elevator" || k === "platform" || k === "rivet" || k === "prop") return "prop";
  return "enemy";
}

function normalizeEntity(raw, index, fallbackW, fallbackH, defaultSpritePrefix = "") {
  if (!isPlainObject(raw) || hasDangerousKeys(raw)) return null;
  const rawKind =
    readOwn(raw, "kind") ?? readOwn(raw, "k") ?? readOwn(raw, "type") ?? readOwn(raw, "t");
  const kind =
    typeof rawKind === "number" && Number.isInteger(rawKind)
      ? `entity-${rawKind}`
      : safeString(rawKind, 32, "enemy");

  const spriteRaw = readOwn(raw, "sprite") ?? readOwn(raw, "spr");
  const sprite = safeSpriteName(spriteRaw) || (defaultSpritePrefix ? `${defaultSpritePrefix}${kind}` : kind);
  const id = safeString(readOwn(raw, "id"), 32, `${kind}-${index}`);

  const x = clampNumber(readOwn(raw, "x"), -MAX_COORD, MAX_COORD, 0);
  const y = clampNumber(readOwn(raw, "y"), -MAX_COORD, MAX_COORD, 0);
  const w = clampNumber(readOwn(raw, "w") ?? readOwn(raw, "width"), 0.25, 16, fallbackW);
  const h = clampNumber(readOwn(raw, "h") ?? readOwn(raw, "height"), 0.25, 16, fallbackH);

  const rawDir = readOwn(raw, "dir") ?? readOwn(raw, "d") ?? readOwn(raw, "facing");
  let dir = 0;
  let facingFlipX = false;
  if (typeof rawDir === "number" && Number.isFinite(rawDir)) {
    dir = clampInt(rawDir, -4, 4, 0);
    if (dir < 0) facingFlipX = true;
  } else if (typeof rawDir === "string") {
    const d = (rawDir.length > 16 ? rawDir.slice(0, 16) : rawDir).trim().toLowerCase();
    if (d === "left" || d === "l" || d === "west" || d === "w" || d === "<") {
      dir = -1;
      facingFlipX = true;
    } else if (d === "right" || d === "r" || d === "east" || d === "e" || d === ">") {
      dir = 1;
    }
  }

  const flipRaw = readOwn(raw, "flip");
  const flipX =
    toBoolFlag(readOwn(raw, "flipX") ?? readOwn(raw, "flip_x")) ||
    flipRaw === true ||
    flipRaw === "x" ||
    flipRaw === "h" ||
    flipRaw === "xy" ||
    facingFlipX;
  const flipY =
    toBoolFlag(readOwn(raw, "flipY") ?? readOwn(raw, "flip_y")) ||
    flipRaw === "y" ||
    flipRaw === "v" ||
    flipRaw === "xy";

  const frame = clampInt(readOwn(raw, "frame") ?? readOwn(raw, "f"), 0, 1024, 0);
  const hp = clampNumber(readOwn(raw, "hp"), 0, MAX_HP, 0);
  const maxHpRaw = readOwn(raw, "maxHp") ?? readOwn(raw, "max_hp");
  const maxHp =
    typeof maxHpRaw === "number" && Number.isFinite(maxHpRaw)
      ? Math.max(hp, clampNumber(maxHpRaw, 0, MAX_HP, hp))
      : hp;
  const state = clampInt(readOwn(raw, "state") ?? readOwn(raw, "s"), 0, 64, 0);
  const tint = validateColor(readOwn(raw, "tint") ?? readOwn(raw, "color"), null);
  const flash = Boolean(readOwn(raw, "flash"));
  const captured = Boolean(readOwn(raw, "cap") ?? readOwn(raw, "captured"));
  const angry = Boolean(readOwn(raw, "a") ?? readOwn(raw, "angry"));
  const telegraph = clampNumber(readOwn(raw, "tg") ?? readOwn(raw, "telegraph"), 0, 100, 0);
  const shield = Boolean(readOwn(raw, "shield"));
  const role = inferRole(kind, readOwn(raw, "role"));

  return {
    id,
    kind,
    sprite,
    x,
    y,
    w,
    h,
    dir,
    flipX,
    flipY,
    frame,
    hp,
    maxHp,
    state,
    tint,
    flash,
    captured,
    angry,
    telegraph,
    shield,
    role,
  };
}

function normalizeProjectile(raw) {
  if (!isPlainObject(raw) || hasDangerousKeys(raw)) return null;
  const x = clampNumber(readOwn(raw, "x"), -MAX_COORD, MAX_COORD, NaN);
  const y = clampNumber(readOwn(raw, "y"), -MAX_COORD, MAX_COORD, NaN);
  if (!Number.isFinite(x) || !Number.isFinite(y)) return null;
  return {
    kind: safeString(readOwn(raw, "kind") ?? readOwn(raw, "k") ?? "bolt", 24, "bolt"),
    x,
    y,
    w: clampNumber(readOwn(raw, "w"), 0.15, 4, 0.5),
    h: clampNumber(readOwn(raw, "h"), 0.15, 4, 0.5),
    dx: clampNumber(readOwn(raw, "dx") ?? readOwn(raw, "vx"), -10, 10, 0),
    dy: clampNumber(readOwn(raw, "dy") ?? readOwn(raw, "vy"), -10, 10, 0),
    color: validateColor(readOwn(raw, "color") ?? readOwn(raw, "tint"), null),
    trapped: safeString(readOwn(raw, "t") ?? readOwn(raw, "trapped"), 24, ""),
    angry: Boolean(readOwn(raw, "a") ?? readOwn(raw, "angry")),
    special: safeString(readOwn(raw, "sp") ?? readOwn(raw, "special"), 24, ""),
  };
}

function normalizeBeam(raw) {
  if (!isPlainObject(raw) || hasDangerousKeys(raw)) return null;
  const x = clampNumber(readOwn(raw, "x"), -MAX_COORD, MAX_COORD, NaN);
  const y = clampNumber(readOwn(raw, "y"), -MAX_COORD, MAX_COORD, NaN);
  const w = clampNumber(readOwn(raw, "w") ?? readOwn(raw, "width"), 0.1, MAX_BOARD_DIM, 1);
  const h = clampNumber(readOwn(raw, "h") ?? readOwn(raw, "height"), 0.1, MAX_BOARD_DIM, 1);
  if (!Number.isFinite(x) || !Number.isFinite(y)) return null;
  const kindRaw = safeString(readOwn(raw, "kind"), 16, "beam").toLowerCase();
  const kind =
    kindRaw === "rect" || kindRaw === "shadow" || kindRaw === "glow" ? kindRaw : "beam";
  return {
    x,
    y,
    w,
    h,
    color: validateColor(readOwn(raw, "color") ?? readOwn(raw, "tint"), "#35d6bd"),
    alpha: clampNumber(readOwn(raw, "alpha"), 0, 1, kind === "shadow" ? 0.35 : 0.45),
    kind,
  };
}

function normalizeParticle(raw) {
  if (!isPlainObject(raw) || hasDangerousKeys(raw)) return null;
  const x = clampNumber(readOwn(raw, "x"), -MAX_COORD, MAX_COORD, NaN);
  const y = clampNumber(readOwn(raw, "y"), -MAX_COORD, MAX_COORD, NaN);
  if (!Number.isFinite(x) || !Number.isFinite(y)) return null;
  const shapeRaw = safeString(readOwn(raw, "shape"), 16, "square").toLowerCase();
  const shape = shapeRaw === "spark" || shapeRaw === "ring" ? shapeRaw : "square";
  return {
    x,
    y,
    vx: clampNumber(readOwn(raw, "vx"), -50, 50, 0),
    vy: clampNumber(readOwn(raw, "vy"), -50, 50, 0),
    size: clampNumber(readOwn(raw, "size") ?? readOwn(raw, "s"), 0.1, 4, 0.35),
    color: validateColor(readOwn(raw, "color") ?? readOwn(raw, "tint"), "#ffc94c"),
    alpha: clampNumber(readOwn(raw, "alpha"), 0, 1, 0.9),
    shape,
  };
}

function normalizeTileLayer(raw, index, sceneW, sceneH, remainingBudget) {
  if (!isPlainObject(raw) || hasDangerousKeys(raw) || remainingBudget <= 0) return null;
  const rawCells = readOwn(raw, "cells") ?? readOwn(raw, "rows") ?? readOwn(raw, "data");
  if (!Array.isArray(rawCells) || rawCells.length === 0) return null;

  let width = clampInt(readOwn(raw, "w") ?? readOwn(raw, "width"), 1, MAX_TILE_DIM, sceneW);
  let height = clampInt(readOwn(raw, "h") ?? readOwn(raw, "height"), 1, MAX_TILE_DIM, sceneH);
  const cells = [];

  if (typeof rawCells[0] === "string") {
    // Array of row strings (ASCII tilemap)
    height = Math.min(rawCells.length, MAX_TILE_DIM);
    width = Math.min(rawCells[0].length || sceneW, MAX_TILE_DIM);
    for (let r = 0; r < height && cells.length < remainingBudget; r++) {
      const line = typeof rawCells[r] === "string" ? rawCells[r] : "";
      for (let c = 0; c < width && cells.length < remainingBudget; c++) {
        cells.push(c < line.length ? line[c] : " ");
      }
    }
  } else if (Array.isArray(rawCells[0])) {
    // 2D matrix of tile indices or strings
    height = Math.min(rawCells.length, MAX_TILE_DIM);
    width = Math.min(rawCells[0].length || sceneW, MAX_TILE_DIM);
    for (let r = 0; r < height && cells.length < remainingBudget; r++) {
      const row = Array.isArray(rawCells[r]) ? rawCells[r] : [];
      for (let c = 0; c < width && cells.length < remainingBudget; c++) {
        const v = row[c];
        cells.push(
          typeof v === "number" && Number.isInteger(v)
            ? clampInt(v, 0, 32, 0)
            : typeof v === "string"
              ? v.slice(0, 1)
              : 0
        );
      }
    }
  } else {
    // 1D flat array
    const limit = Math.min(rawCells.length, width * height, remainingBudget);
    for (let i = 0; i < limit; i++) {
      const v = rawCells[i];
      cells.push(
        typeof v === "number" && Number.isInteger(v)
          ? clampInt(v, 0, 32, 0)
          : typeof v === "string"
            ? v.slice(0, 1)
            : 0
      );
    }
  }

  if (cells.length === 0) return null;

  let tileColors = null;
  const rawColors = readOwn(raw, "tileColors") ?? readOwn(raw, "colors");
  if (isPlainObject(rawColors) && !hasDangerousKeys(rawColors)) {
    tileColors = Object.create(null);
    const seenChars = new Set();
    let matched = 0;
    for (let i = 0; i < cells.length && matched < 64; i++) {
      const ch = cells[i];
      if (typeof ch !== "string" || ch.length !== 1 || seenChars.has(ch)) continue;
      seenChars.add(ch);
      if (FORBIDDEN_KEYS.has(ch) || !hasOwn(rawColors, ch)) continue;
      const valid = validateColor(rawColors[ch], null);
      if (valid) {
        tileColors[ch] = valid;
        matched++;
      }
    }
  }

  return {
    name: safeString(readOwn(raw, "name"), 32, `layer-${index}`),
    offsetX: clampNumber(readOwn(raw, "offsetX") ?? readOwn(raw, "x"), -MAX_COORD, MAX_COORD, 0),
    offsetY: clampNumber(readOwn(raw, "offsetY") ?? readOwn(raw, "y"), -MAX_COORD, MAX_COORD, 0),
    width,
    height,
    cells,
    tileColors,
  };
}

function unwrapSceneInput(raw) {
  let obj = raw;
  if (typeof obj === "string") {
    const parsed = safeJsonParse(obj);
    if (!parsed.ok) return null;
    obj = parsed.value;
  }
  if (!isPlainObject(obj) || hasDangerousKeys(obj)) return null;

  // Accept either a records envelope ({ scene: ... }) or a direct scene object.
  if (hasOwn(obj, "scene")) {
    let inner = readOwn(obj, "scene");
    if (typeof inner === "string") {
      const parsedInner = safeJsonParse(inner);
      if (!parsedInner.ok) return null;
      inner = parsedInner.value;
    }
    if (!isPlainObject(inner) || hasDangerousKeys(inner)) return null;
    return { scene: inner, envelope: obj };
  }
  return { scene: obj, envelope: null };
}

function looksLikeScene(obj) {
  if (!isPlainObject(obj)) return false;
  const markers = [
    "w",
    "h",
    "entities",
    "layers",
    "tilemap",
    "tiles",
    "hazards",
    "bubbles",
    "enemies",
    "projs",
    "projectiles",
    "particles",
    "beams",
    "px",
    "player",
  ];
  let hasDim = typeof readOwn(obj, "w") === "number" && typeof readOwn(obj, "h") === "number";
  if (hasDim) return true;
  for (const key of markers) {
    if (key !== "w" && key !== "h" && hasOwn(obj, key)) return true;
  }
  return false;
}

function detectFormat(obj) {
  if (hasOwn(obj, "px") && Array.isArray(readOwn(obj, "entities")) && hasOwn(obj, "dual")) {
    return "star-swarm";
  }
  if (hasOwn(obj, "ape") && hasOwn(obj, "rivets") && Array.isArray(readOwn(obj, "hazards"))) {
    return "girder-climb";
  }
  if (Array.isArray(readOwn(obj, "bubbles")) && hasOwn(obj, "ghost")) {
    return "bubble-keep";
  }
  if (
    hasOwn(obj, "room") &&
    Array.isArray(readOwn(obj, "player")) &&
    Array.isArray(readOwn(obj, "enemies"))
  ) {
    return "ember-quest";
  }
  return "declarative";
}

function freezeNormalizedScene(norm) {
  Object.freeze(norm.camera);
  Object.freeze(norm.palette);
  Object.freeze(norm.hud);
  Object.freeze(norm.meta);
  for (const layer of norm.layers) {
    Object.freeze(layer.cells);
    if (layer.tileColors) Object.freeze(layer.tileColors);
    Object.freeze(layer);
  }
  Object.freeze(norm.layers);
  for (const ent of norm.entities) Object.freeze(ent);
  Object.freeze(norm.entities);
  for (const p of norm.projectiles) Object.freeze(p);
  Object.freeze(norm.projectiles);
  for (const b of norm.beams) Object.freeze(b);
  Object.freeze(norm.beams);
  for (const pt of norm.particles) Object.freeze(pt);
  Object.freeze(norm.particles);
  return Object.freeze(norm);
}

/**
 * Normalize an untrusted records.scene payload (JSON string, scene object, or
 * full records envelope) into a strictly bounded, immutable-shaped scene model.
 * Never throws. Returns `null` when input is malformed or not renderable.
 */
export function normalizeScene(raw) {
  try {
    const unwrapped = unwrapSceneInput(raw);
    if (!unwrapped || !looksLikeScene(unwrapped.scene)) return null;
    const obj = unwrapped.scene;
    const envelope = unwrapped.envelope;

    const format = detectFormat(obj);
    const w = clampInt(readOwn(obj, "w") ?? readOwn(obj, "width"), 1, MAX_BOARD_DIM, DEFAULT_BOARD_W);
    const h = clampInt(readOwn(obj, "h") ?? readOwn(obj, "height"), 1, MAX_BOARD_DIM, DEFAULT_BOARD_H);

    const stageVal = readOwn(obj, "stage");
    const stage =
      typeof stageVal === "number" && Number.isFinite(stageVal)
        ? String(clampInt(stageVal, 0, 999, 1))
        : safeString(stageVal, 32, "");

    const defaultZone =
      format === "star-swarm"
        ? "space"
        : format === "ember-quest"
          ? safeString(readOwn(obj, "zone"), 24, "overworld")
          : "arcade";
    const zone = safeString(readOwn(obj, "zone"), 24, defaultZone);

    const defaultTheme =
      format === "ember-quest" && zone === "dungeon"
        ? "ember"
        : format === "bubble-keep"
          ? "dusk"
          : "grove";
    const themeRaw = safeString(readOwn(obj, "theme"), 24, defaultTheme).toLowerCase();
    const theme = hasOwn(PALETTE_THEMES, themeRaw) ? themeRaw : defaultTheme;
    const palette = resolvePalette(readOwn(obj, "palette"), theme);

    const defaultBg =
      format === "star-swarm"
        ? "#0c1024"
        : format === "girder-climb"
          ? "#15182f"
          : format === "bubble-keep"
            ? "#110e30"
            : format === "ember-quest" && zone === "dungeon"
              ? "#230f25"
              : palette[1] || "#15182f";
    const bg = validateColor(readOwn(obj, "bg") ?? readOwn(obj, "background"), defaultBg);

    const loop = clampInt(readOwn(obj, "loop"), 1, 999, 1);
    const roomRaw = readOwn(obj, "room");
    const room =
      typeof roomRaw === "number" && Number.isFinite(roomRaw)
        ? clampInt(roomRaw, 0, 9999, 0)
        : null;

    const camRaw = readOwn(obj, "camera") ?? readOwn(obj, "cam");
    const camera =
      isPlainObject(camRaw) && !hasDangerousKeys(camRaw)
        ? {
            x: clampNumber(readOwn(camRaw, "x"), -MAX_COORD, MAX_COORD, 0),
            y: clampNumber(readOwn(camRaw, "y"), -MAX_COORD, MAX_COORD, 0),
          }
        : { x: 0, y: 0 };

    const entities = [];
    const projectiles = [];
    const beams = [];
    const particles = [];
    const layers = [];
    let droppedCount = 0;

    const hud = {
      bossHp: 0,
      bossMaxHp: 0,
      bossLabel: "",
      rivets: null,
      dual: false,
      shield: false,
      slash: false,
      hammer: 0,
    };

    const spritesHint = safeString(readOwn(obj, "sprites"), 32, "");
    const starfield =
      readOwn(obj, "starfield") !== undefined
        ? Boolean(readOwn(obj, "starfield"))
        : format === "star-swarm" || zone === "space";

    const pushEntity = (ent) => {
      if (!ent) return;
      if (entities.length >= MAX_ENTITIES) {
        droppedCount++;
        return;
      }
      entities.push(ent);
    };

    if (format === "star-swarm") {
      const px = clampNumber(readOwn(obj, "px"), 0, w - 1, Math.floor(w / 2));
      const dual = Boolean(readOwn(obj, "dual"));
      const shield = Boolean(readOwn(obj, "shield"));
      const waveRaw = readOwn(obj, "wave") ?? readOwn(envelope, "wave");
      const waveNum =
        typeof waveRaw === "number" && Number.isFinite(waveRaw) && waveRaw >= 1
          ? clampInt(waveRaw, 1, 999, 0)
          : 0;
      const queenDefaultMaxHp = waveNum > 0 ? 10 + waveNum * 2 : 18;
      hud.dual = dual;
      hud.shield = shield;
      pushEntity({
        id: "player",
        kind: dual ? "dual-player" : "player",
        sprite: dual ? "star-swarm/dual-player" : "star-swarm/player",
        x: px,
        y: Math.max(0, h - 2),
        w: dual ? 2.4 : 1.6,
        h: 1.5,
        dir: 0,
        flipX: false,
        flipY: false,
        frame: 0,
        hp: 1,
        maxHp: 1,
        state: 0,
        tint: null,
        flash: false,
        captured: false,
        angry: false,
        telegraph: 0,
        shield,
        role: "player",
      });

      const rawEntities = readOwn(obj, "entities");
      const limit = Math.min(rawEntities.length, MAX_ENTITIES * MAX_SCAN_FACTOR);
      let i = 0;
      for (; i < limit; i++) {
        if (entities.length >= MAX_ENTITIES) break;
        if (!hasOwn(rawEntities, i)) continue;
        const e = rawEntities[i];
        if (!isPlainObject(e) || hasDangerousKeys(e)) continue;
        const kindIdx = clampInt(readOwn(e, "t"), 0, STAR_SWARM_KINDS.length - 1, 0);
        const kind = STAR_SWARM_KINDS[kindIdx];
        const ex = clampNumber(readOwn(e, "x"), 0, w, 0);
        const ey = clampNumber(readOwn(e, "y"), 0, h, 0);
        const ehp = clampNumber(readOwn(e, "hp"), 0, MAX_HP, 1);
        const st = clampInt(readOwn(e, "s"), 0, 16, 0);
        const cap = Boolean(readOwn(e, "cap"));
        const isQueen = kind === "queen";
        const maxHp = isQueen
          ? Math.max(ehp, queenDefaultMaxHp)
          : kind === "flagship"
            ? Math.max(ehp, 2)
            : Math.max(ehp, 1);

        pushEntity({
          id: `${kind}-${i}`,
          kind,
          sprite: `star-swarm/${kind}`,
          x: ex,
          y: ey,
          w: isQueen ? 3.2 : kind === "flagship" ? 1.8 : 1.4,
          h: isQueen ? 2.4 : 1.3,
          dir: 0,
          flipX: false,
          flipY: false,
          frame: 0,
          hp: ehp,
          maxHp,
          state: st,
          tint: null,
          flash: false,
          captured: cap,
          angry: isQueen && ehp <= maxHp * 0.5,
          telegraph: st === 2 ? 1 : 0,
          shield: false,
          role: isQueen ? "boss" : "enemy",
        });

        if (isQueen && ehp > 0) {
          hud.bossHp = ehp;
          hud.bossMaxHp = maxHp;
          hud.bossLabel = "SWARM QUEEN";
        }
        // Tractor beam state (st === 2 in star-swarm/game/Game.roc), centered on flagship (ex + 0.9)
        if (st === 2 && beams.length < MAX_BEAMS) {
          beams.push({
            x: ex - 0.8,
            y: ey + 1,
            w: 3.4,
            h: Math.max(1, h - ey - 2),
            color: "#35d6bd",
            alpha: 0.35,
            kind: "beam",
          });
        }
      }
      if (i < rawEntities.length) droppedCount += rawEntities.length - i;
    } else if (format === "girder-climb") {
      const pRaw = readOwn(obj, "player");
      if (isPlainObject(pRaw) && !hasDangerousKeys(pRaw)) {
        const hammer = clampInt(readOwn(pRaw, "hammer"), 0, 999, 0);
        hud.hammer = hammer;
        pushEntity(
          normalizeEntity(
            {
              id: "player",
              kind: "climber",
              sprite: "hero",
              x: readOwn(pRaw, "x"),
              y: readOwn(pRaw, "y"),
              facing: readOwn(pRaw, "facing"),
              role: "player",
              tint: hammer > 0 ? "#ffc94c" : null,
            },
            0,
            1.4,
            1.6
          )
        );
      }
      const ape = readOwn(obj, "ape");
      if (isPlainObject(ape) && !hasDangerousKeys(ape)) {
        const pound = clampInt(readOwn(ape, "pound"), 0, 100, 0);
        pushEntity(
          normalizeEntity(
            {
              id: "ape",
              kind: "ape",
              sprite: "ape",
              x: readOwn(ape, "x"),
              y: readOwn(ape, "y"),
              role: "boss",
              telegraph: pound > 0 ? 1 : 0,
              w: 2.6,
              h: 2.2,
            },
            0,
            2.6,
            2.2
          )
        );
      }
      const captive = readOwn(obj, "captive");
      if (isPlainObject(captive) && !hasDangerousKeys(captive)) {
        pushEntity(
          normalizeEntity(
            {
              id: "captive",
              kind: "captive",
              sprite: "captive",
              x: readOwn(captive, "x"),
              y: readOwn(captive, "y"),
              role: "npc",
            },
            0,
            1.2,
            1.4
          )
        );
      }
      hud.rivets = clampInt(readOwn(obj, "rivets"), 0, 64, 0);
      const elevators = readOwn(obj, "elevators");
      // Elevators exist only on Stage 3 in girder-climb/game/Game.roc (cols 7..8 and 18..19).
      if (stage === "3" && Array.isArray(elevators)) {
        for (let i = 0; i < Math.min(elevators.length, 4); i++) {
          if (!hasOwn(elevators, i)) continue;
          const ey = clampNumber(elevators[i], 0, h, NaN);
          if (Number.isFinite(ey) && ey > 0) {
            pushEntity(
              normalizeEntity(
                { id: `elev-${i}`, kind: "elevator", x: i === 0 ? 7 : 18, y: ey, role: "prop", w: 2, h: 0.7 },
                i,
                2,
                0.7
              )
            );
          }
        }
      }
      const hazards = readOwn(obj, "hazards");
      const hzLimit = Math.min(hazards.length, MAX_ENTITIES * MAX_SCAN_FACTOR);
      let hi = 0;
      for (; hi < hzLimit; hi++) {
        if (entities.length >= MAX_ENTITIES) break;
        if (!hasOwn(hazards, hi)) continue;
        const hz = hazards[hi];
        if (!isPlainObject(hz) || hasDangerousKeys(hz)) continue;
        pushEntity(normalizeEntity({ ...hz, role: "hazard" }, hi, 1.1, 1.1));
      }
      if (hi < hazards.length) droppedCount += hazards.length - hi;

      const hammers = readOwn(obj, "hammers");
      if (Array.isArray(hammers)) {
        const hmLimit = Math.min(hammers.length, MAX_ENTITIES * MAX_SCAN_FACTOR);
        let mi = 0;
        for (; mi < hmLimit; mi++) {
          if (entities.length >= MAX_ENTITIES) break;
          if (!hasOwn(hammers, mi)) continue;
          const hm = hammers[mi];
          if (!isPlainObject(hm) || hasDangerousKeys(hm)) continue;
          pushEntity(normalizeEntity({ ...hm, kind: "hammer", role: "pickup" }, mi, 1.1, 1.1));
        }
        if (mi < hammers.length) droppedCount += hammers.length - mi;
      }
    } else if (format === "bubble-keep") {
      const pRaw = readOwn(obj, "player");
      if (isPlainObject(pRaw) && !hasDangerousKeys(pRaw)) {
        pushEntity(
          normalizeEntity(
            {
              id: "player",
              kind: "player",
              sprite: "hero",
              x: readOwn(pRaw, "x"),
              y: readOwn(pRaw, "y"),
              dir: readOwn(pRaw, "dir"),
              role: "player",
            },
            0,
            1.4,
            1.5
          )
        );
      }
      const boss = readOwn(obj, "boss");
      if (isPlainObject(boss) && !hasDangerousKeys(boss)) {
        const bhp = clampNumber(readOwn(boss, "hp"), 0, MAX_HP, 0);
        if (bhp > 0) {
          const bossMaxRaw =
            readOwn(boss, "max_hp") ??
            readOwn(boss, "maxHp") ??
            readOwn(obj, "boss_max_hp") ??
            readOwn(envelope, "boss_max_hp");
          const bossDefaultMax = 6 + (loop - 1) * 2;
          const bossMaxHp =
            typeof bossMaxRaw === "number" && Number.isFinite(bossMaxRaw) && bossMaxRaw > 0
              ? Math.max(bhp, clampNumber(bossMaxRaw, 1, MAX_HP, bossDefaultMax))
              : Math.max(bhp, bossDefaultMax);
          hud.bossHp = bhp;
          hud.bossMaxHp = bossMaxHp;
          hud.bossLabel = "KING SLIME";
          pushEntity(
            normalizeEntity(
              {
                id: "boss",
                kind: "king-slime",
                sprite: "boss",
                x: readOwn(boss, "x"),
                y: readOwn(boss, "y"),
                hp: bhp,
                maxHp: bossMaxHp,
                role: "boss",
              },
              0,
              2.8,
              2.4
            )
          );
        }
      }
      const ghost = readOwn(obj, "ghost");
      if (isPlainObject(ghost) && !hasDangerousKeys(ghost) && readOwn(ghost, "on")) {
        pushEntity(
          normalizeEntity(
            {
              id: "ghost",
              kind: "ghost",
              sprite: "ghost",
              x: readOwn(ghost, "x"),
              y: readOwn(ghost, "y"),
              role: "hazard",
              telegraph: 1,
            },
            0,
            1.5,
            1.5
          )
        );
      }
      const rawEnemies = readOwn(obj, "enemies");
      if (Array.isArray(rawEnemies)) {
        const enLimit = Math.min(rawEnemies.length, MAX_ENTITIES * MAX_SCAN_FACTOR);
        let ei = 0;
        for (; ei < enLimit; ei++) {
          if (entities.length >= MAX_ENTITIES) break;
          if (!hasOwn(rawEnemies, ei)) continue;
          const en = rawEnemies[ei];
          if (!isPlainObject(en) || hasDangerousKeys(en)) continue;
          pushEntity(normalizeEntity({ ...en, role: "enemy" }, ei, 1.3, 1.3));
        }
        if (ei < rawEnemies.length) droppedCount += rawEnemies.length - ei;
      }
      const rawBubbles = readOwn(obj, "bubbles");
      if (Array.isArray(rawBubbles)) {
        const bLimit = Math.min(rawBubbles.length, MAX_PROJECTILES * MAX_SCAN_FACTOR);
        let bi = 0;
        for (; bi < bLimit; bi++) {
          if (projectiles.length >= MAX_PROJECTILES) break;
          if (!hasOwn(rawBubbles, bi)) continue;
          const b = rawBubbles[bi];
          if (!isPlainObject(b) || hasDangerousKeys(b)) continue;
          const spVal = safeString(readOwn(b, "sp") ?? readOwn(b, "special"), 24, "");
          const isSpecial = spVal !== "" && spVal.toLowerCase() !== "normal";
          const p = normalizeProjectile({
            ...b,
            kind: "bubble",
            w: 1.2,
            h: 1.2,
            color: readOwn(b, "a") ? "#ff7ca6" : isSpecial ? "#ffc94c" : "#5bbaf8",
          });
          if (p) projectiles.push(p);
        }
        if (bi < rawBubbles.length) droppedCount += rawBubbles.length - bi;
      }
    } else if (format === "ember-quest") {
      const pTuple = readOwn(obj, "player");
      const shield = Boolean(readOwn(obj, "shield"));
      const slash = Boolean(readOwn(obj, "slash"));
      hud.shield = shield;
      hud.slash = slash;
      const px = clampNumber(pTuple[0], 0, w, Math.floor(w / 2));
      const py = clampNumber(pTuple[1], 0, h, Math.floor(h / 2));
      const pdir = clampInt(pTuple[2], 0, 3, 0);
      pushEntity({
        id: "hero",
        kind: "player",
        sprite: slash ? "hero_slash" : "hero",
        x: px,
        y: py,
        w: 1.3,
        h: 1.3,
        dir: pdir,
        flipX: pdir === 3,
        flipY: false,
        frame: 0,
        hp: 1,
        maxHp: 1,
        state: 0,
        tint: null,
        flash: false,
        captured: false,
        angry: false,
        telegraph: 0,
        shield,
        role: "player",
      });
      const questRaw = readOwn(obj, "quest") ?? readOwn(envelope, "quest");
      const questNum =
        typeof questRaw === "number" && Number.isFinite(questRaw) && questRaw > 1
          ? clampInt(questRaw, 1, 999, 1)
          : 1;
      const wardenMaxRaw =
        readOwn(obj, "boss_max_hp") ??
        readOwn(obj, "bossMaxHp") ??
        readOwn(envelope, "boss_max_hp") ??
        readOwn(envelope, "bossMaxHp");
      const wardenDefaultMax = 12 + (questNum - 1) * 4;
      const wardenMaxCap =
        typeof wardenMaxRaw === "number" && Number.isFinite(wardenMaxRaw) && wardenMaxRaw > 0
          ? clampNumber(wardenMaxRaw, 1, MAX_HP, wardenDefaultMax)
          : wardenDefaultMax;

      const rawEnemies = readOwn(obj, "enemies");
      const enLimit = Math.min(rawEnemies.length, MAX_ENTITIES * MAX_SCAN_FACTOR);
      let ei = 0;
      for (; ei < enLimit; ei++) {
        if (entities.length >= MAX_ENTITIES) break;
        if (!hasOwn(rawEnemies, ei)) continue;
        const tuple = rawEnemies[ei];
        if (!Array.isArray(tuple) || tuple.length < 3) continue;
        const kindIdx = clampInt(tuple[0], 0, EMBER_ENEMY_KINDS.length - 1, 0);
        const kind = EMBER_ENEMY_KINDS[kindIdx];
        const ehp = clampNumber(tuple[3], 0, MAX_HP, 1);
        const isWarden = kind === "warden";
        const maxHp = isWarden ? Math.max(ehp, wardenMaxCap) : Math.max(ehp, 1);
        if (isWarden && ehp > 0) {
          hud.bossHp = ehp;
          hud.bossMaxHp = maxHp;
          hud.bossLabel = "EMBER WARDEN";
        }
        pushEntity({
          id: `${kind}-${ei}`,
          kind,
          sprite: kind,
          x: clampNumber(tuple[1], 0, w, 0),
          y: clampNumber(tuple[2], 0, h, 0),
          w: isWarden ? 2.1 : 1.2,
          h: isWarden ? 2.1 : 1.2,
          dir: 0,
          flipX: false,
          flipY: false,
          frame: 0,
          hp: ehp,
          maxHp,
          state: 0,
          tint: null,
          flash: false,
          captured: false,
          angry: false,
          telegraph: 0,
          shield: false,
          role: isWarden ? "boss" : "enemy",
        });
      }
      if (ei < rawEnemies.length) droppedCount += rawEnemies.length - ei;

      const rawProjs = readOwn(obj, "projs");
      if (Array.isArray(rawProjs)) {
        const pLimit = Math.min(rawProjs.length, MAX_PROJECTILES * MAX_SCAN_FACTOR);
        let pi = 0;
        for (; pi < pLimit; pi++) {
          if (projectiles.length >= MAX_PROJECTILES) break;
          if (!hasOwn(rawProjs, pi)) continue;
          const tuple = rawProjs[pi];
          if (!Array.isArray(tuple) || tuple.length < 3) continue;
          const kIdx = clampInt(tuple[0], 0, EMBER_PROJ_KINDS.length - 1, 0);
          const p = normalizeProjectile({
            kind: EMBER_PROJ_KINDS[kIdx],
            x: tuple[1],
            y: tuple[2],
          });
          if (p) projectiles.push(p);
        }
        if (pi < rawProjs.length) droppedCount += rawProjs.length - pi;
      }
    } else {
      // Generic declarative scene format
      const rawLayers = readOwn(obj, "layers");
      let cellBudget = MAX_TILE_CELLS;
      if (Array.isArray(rawLayers)) {
        const cap = Math.min(rawLayers.length, MAX_LAYERS);
        droppedCount += Math.max(0, rawLayers.length - cap);
        for (let i = 0; i < cap; i++) {
          if (!hasOwn(rawLayers, i)) continue;
          if (cellBudget <= 0) {
            droppedCount++;
            continue;
          }
          const layer = normalizeTileLayer(rawLayers[i], i, w, h, cellBudget);
          if (layer) {
            layers.push(layer);
            cellBudget -= layer.cells.length;
          }
        }
      } else {
        const singleMap = readOwn(obj, "tilemap") ?? readOwn(obj, "tiles");
        if (isPlainObject(singleMap) && !hasDangerousKeys(singleMap)) {
          const layer = normalizeTileLayer(singleMap, 0, w, h, cellBudget);
          if (layer) layers.push(layer);
        } else if (Array.isArray(singleMap)) {
          const layer = normalizeTileLayer({ cells: singleMap, w, h }, 0, w, h, cellBudget);
          if (layer) layers.push(layer);
        }
      }

      const rawPlayer = readOwn(obj, "player");
      if (isPlainObject(rawPlayer) && !hasDangerousKeys(rawPlayer)) {
        pushEntity(normalizeEntity({ id: "player", kind: "player", role: "player", ...rawPlayer }, 0, 1.3, 1.3));
      }

      const rawEntities = readOwn(obj, "entities") ?? readOwn(obj, "sprites");
      if (Array.isArray(rawEntities)) {
        const enLimit = Math.min(rawEntities.length, MAX_ENTITIES * MAX_SCAN_FACTOR);
        let ei = 0;
        for (; ei < enLimit; ei++) {
          if (entities.length >= MAX_ENTITIES) break;
          if (!hasOwn(rawEntities, ei)) continue;
          pushEntity(normalizeEntity(rawEntities[ei], ei, 1, 1));
        }
        if (ei < rawEntities.length) droppedCount += rawEntities.length - ei;
      }

      const rawProjs = readOwn(obj, "projectiles") ?? readOwn(obj, "bullets") ?? readOwn(obj, "projs");
      if (Array.isArray(rawProjs)) {
        const pLimit = Math.min(rawProjs.length, MAX_PROJECTILES * MAX_SCAN_FACTOR);
        let pi = 0;
        for (; pi < pLimit; pi++) {
          if (projectiles.length >= MAX_PROJECTILES) break;
          if (!hasOwn(rawProjs, pi)) continue;
          const p = normalizeProjectile(rawProjs[pi]);
          if (p) projectiles.push(p);
        }
        if (pi < rawProjs.length) droppedCount += rawProjs.length - pi;
      }

      const rawBeams = readOwn(obj, "beams") ?? readOwn(obj, "rects");
      if (Array.isArray(rawBeams)) {
        const bLimit = Math.min(rawBeams.length, MAX_BEAMS * MAX_SCAN_FACTOR);
        let bi = 0;
        for (; bi < bLimit; bi++) {
          if (beams.length >= MAX_BEAMS) break;
          if (!hasOwn(rawBeams, bi)) continue;
          const b = normalizeBeam(rawBeams[bi]);
          if (b) beams.push(b);
        }
        if (bi < rawBeams.length) droppedCount += rawBeams.length - bi;
      }

      const rawParticles = readOwn(obj, "particles");
      if (Array.isArray(rawParticles)) {
        const ptLimit = Math.min(rawParticles.length, MAX_PARTICLES * MAX_SCAN_FACTOR);
        let pti = 0;
        for (; pti < ptLimit; pti++) {
          if (particles.length >= MAX_PARTICLES) break;
          if (!hasOwn(rawParticles, pti)) continue;
          const pt = normalizeParticle(rawParticles[pti]);
          if (pt) particles.push(pt);
        }
        if (pti < rawParticles.length) droppedCount += rawParticles.length - pti;
      }

      const rawHud = readOwn(obj, "hud");
      if (isPlainObject(rawHud) && !hasDangerousKeys(rawHud)) {
        hud.bossHp = clampNumber(readOwn(rawHud, "bossHp") ?? readOwn(rawHud, "boss_hp"), 0, MAX_HP, 0);
        hud.bossMaxHp = clampNumber(
          readOwn(rawHud, "bossMaxHp") ?? readOwn(rawHud, "boss_max_hp"),
          0,
          MAX_HP,
          hud.bossHp
        );
        hud.bossLabel = safeString(readOwn(rawHud, "bossLabel") ?? readOwn(rawHud, "boss_label"), 32, "BOSS");
      } else {
        const bossEnt = entities.find((e) => e.role === "boss" && e.hp > 0);
        if (bossEnt) {
          hud.bossHp = bossEnt.hp;
          hud.bossMaxHp = Math.max(bossEnt.maxHp, bossEnt.hp);
          hud.bossLabel = bossEnt.kind.toUpperCase();
        }
      }
    }

    // Also allow optional beams/particles/layers on specialized formats.
    if (format !== "declarative") {
      const extraParticles = readOwn(obj, "particles");
      if (Array.isArray(extraParticles)) {
        const ptLimit = Math.min(extraParticles.length, MAX_PARTICLES * MAX_SCAN_FACTOR);
        let pti = 0;
        for (; pti < ptLimit; pti++) {
          if (particles.length >= MAX_PARTICLES) break;
          if (!hasOwn(extraParticles, pti)) continue;
          const pt = normalizeParticle(extraParticles[pti]);
          if (pt) particles.push(pt);
        }
        if (pti < extraParticles.length) droppedCount += extraParticles.length - pti;
      }
      const extraBeams = readOwn(obj, "beams") ?? readOwn(obj, "rects");
      if (Array.isArray(extraBeams)) {
        const bLimit = Math.min(extraBeams.length, MAX_BEAMS * MAX_SCAN_FACTOR);
        let bi = 0;
        for (; bi < bLimit; bi++) {
          if (beams.length >= MAX_BEAMS) break;
          if (!hasOwn(extraBeams, bi)) continue;
          const b = normalizeBeam(extraBeams[bi]);
          if (b) beams.push(b);
        }
        if (bi < extraBeams.length) droppedCount += extraBeams.length - bi;
      }
    }

    const normalized = {
      version: 1,
      valid: true,
      w,
      h,
      stage,
      zone,
      theme,
      bg,
      loop,
      room,
      camera,
      palette,
      layers,
      entities,
      projectiles,
      beams,
      particles,
      starfield,
      hud,
      meta: {
        sourceFormat: format,
        spritesHint,
        droppedCount,
      },
    };
    freezeNormalizedScene(normalized);
    NORMALIZED_SCENES.add(normalized);
    return normalized;
  } catch {
    return null;
  }
}

/**
 * Predicate returning true iff `records` (envelope or direct scene, object or JSON string)
 * can be safely normalized and rendered by `scene-canvas.mjs`. Never throws.
 */
export function canRenderScene(records) {
  return normalizeScene(records) !== null;
}

// --- Viewport / DPR letterbox transform math ---------------------------------

/**
 * Compute integer-snapped, aspect-preserving letterbox viewport metrics.
 */
export function computeViewport(canvasW, canvasH, sceneW, sceneH, dpr = 1) {
  const safeDpr = clampNumber(dpr, 1, MAX_DPR, 1);
  const w = Math.max(1, snapInt(clampNumber(canvasW, 1, MAX_CANVAS_DIM, 320)));
  const h = Math.max(1, snapInt(clampNumber(canvasH, 1, MAX_CANVAS_DIM, 240)));
  const sw = Math.max(1, snapInt(clampNumber(sceneW, 1, MAX_BOARD_DIM, DEFAULT_BOARD_W)));
  const sh = Math.max(1, snapInt(clampNumber(sceneH, 1, MAX_BOARD_DIM, DEFAULT_BOARD_H)));

  const rawScale = Math.min(w / sw, h / sh);
  const scale = rawScale >= 1 ? Math.floor(rawScale) || rawScale : rawScale;
  const drawW = Math.max(1, snapInt(sw * scale));
  const drawH = Math.max(1, snapInt(sh * scale));
  const offsetX = snapInt((w - drawW) / 2);
  const offsetY = snapInt((h - drawH) / 2);

  return {
    width: w,
    height: h,
    dpr: safeDpr,
    sceneW: sw,
    sceneH: sh,
    scale,
    cellSize: scale,
    offsetX,
    offsetY,
    drawW,
    drawH,
  };
}

// --- Crisp drawing helpers & fallback geometric sprites ----------------------

function fillBox(ctx, x, y, w, h, color) {
  const ix = snapInt(x);
  const iy = snapInt(y);
  const iw = Math.max(1, snapInt(w));
  const ih = Math.max(1, snapInt(h));
  ctx.fillStyle = color;
  ctx.fillRect(ix, iy, iw, ih);
}

function setAlphaSafe(ctx, alpha) {
  if ("globalAlpha" in ctx) {
    ctx.globalAlpha = clampNumber(alpha, 0, 1, 1);
  }
}

function drawStarfield(ctx, vp, camera, tick, palette) {
  const count = 48;
  const drift = snapInt(tick * 0.5);
  const dimColor = palette[3] || "#596482";
  const midColor = palette[4] || "#9dacc2";
  const brightColor = palette[5] || "#fff9e4";

  for (let i = 1; i <= count; i++) {
    const speed = (i % 3) + 1;
    const rawX = (i * 197 + snapInt(-camera.x * speed * 2)) % vp.drawW;
    const rawY = (i * i * 7 + i * 131 + drift * speed + snapInt(-camera.y * speed * 2)) % vp.drawH;
    const x = vp.offsetX + ((rawX + vp.drawW) % vp.drawW);
    const y = vp.offsetY + ((rawY + vp.drawH) % vp.drawH);
    const sz = i % 5 === 0 ? 2 : 1;
    const color = speed === 1 ? dimColor : speed === 2 ? midColor : brightColor;
    fillBox(ctx, x, y, sz, sz, color);
  }
}

function defaultTileColor(cell, palette) {
  if (typeof cell === "number") {
    if (cell <= 0 || cell > 32) return null;
    return palette[cell];
  }
  switch (cell) {
    case "#":
    case "W":
      return palette[2] || "#303753";
    case "=":
    case "-":
      return palette[8] || "#d8864e";
    case "H":
    case ":":
      return palette[13] || "#ffc94c";
    case "~":
      return palette[20] || "#107986";
    case ".":
    case ",":
      return palette[15] || "#114844";
    case "+":
    case "*":
      return palette[17] || "#6ab844";
    default:
      return null;
  }
}

function drawTileLayers(ctx, layers, vp, camera, palette) {
  let tilesDrawn = 0;
  const s = vp.scale;
  for (const layer of layers) {
    const lw = layer.width;
    const lh = layer.height;
    for (let i = 0; i < layer.cells.length; i++) {
      const cell = layer.cells[i];
      if (cell === 0 || cell === " " || cell === "") continue;
      const col = i % lw;
      const row = Math.floor(i / lw);
      if (row >= lh) break;

      const wx = col + layer.offsetX - camera.x;
      const wy = row + layer.offsetY - camera.y;
      if (wx + 1 < 0 || wy + 1 < 0 || wx > vp.sceneW || wy > vp.sceneH) continue;

      const custom = layer.tileColors && typeof cell === "string" ? layer.tileColors[cell] : null;
      const color = custom || defaultTileColor(cell, palette);
      if (!color) continue;

      const px = vp.offsetX + wx * s;
      const py = vp.offsetY + wy * s;
      fillBox(ctx, px, py, s, s, color);
      // Subtle top bevel for crisp retro readability when cells are >= 4px
      if (s >= 4 && (cell === "#" || cell === "W" || cell === "=" || (typeof cell === "number" && cell > 0))) {
        setAlphaSafe(ctx, 0.22);
        fillBox(ctx, px, py, s, Math.max(1, Math.floor(s * 0.2)), "#fff9e4");
        setAlphaSafe(ctx, 1);
      }
      tilesDrawn++;
    }
  }
  return tilesDrawn;
}

function drawFallbackEntity(ctx, ent, x, y, w, h, palette) {
  const accent = ent.tint || (ent.flash ? "#fff9e4" : null);
  const k = ent.kind.toLowerCase();
  const unitX = w / 8;
  const unitY = h / 8;
  const r = (gx, gy, gw, gh, color) => {
    fillBox(ctx, x + gx * unitX, y + gy * unitY, gw * unitX, gh * unitY, color);
  };

  if (ent.role === "player" || k === "player" || k === "dual-player" || k === "climber") {
    const body = accent || palette[25] || "#5bbaf8";
    const trim = palette[13] || "#ffc94c";
    const core = palette[5] || "#fff9e4";
    const engine = palette[12] || "#ff8837";
    if (k === "dual-player") {
      r(1, 2, 2, 4, body);
      r(5, 2, 2, 4, body);
      r(3, 3, 2, 2, trim);
      r(1, 0, 1, 2, core);
      r(6, 0, 1, 2, core);
      r(1, 6, 1, 2, engine);
      r(6, 6, 1, 2, engine);
    } else {
      r(3, 0, 2, 2, core);
      r(2, 2, 4, 3, body);
      r(0, 4, 8, 2, body);
      r(3, 2, 2, 2, trim);
      r(3, 6, 2, 2, engine);
    }
    return;
  }

  if (ent.role === "boss" || k === "queen" || k === "warden" || k === "king-slime" || k === "ape") {
    const body = accent || (ent.angry ? "#ff7ca6" : palette[11] || "#e44948");
    const crown = palette[13] || "#ffc94c";
    const eye = palette[1] || "#15182f";
    r(1, 0, 1, 2, crown);
    r(3, 0, 2, 1, crown);
    r(6, 0, 1, 2, crown);
    r(0, 2, 8, 4, body);
    r(1, 1, 6, 6, body);
    r(2, 3, 1, 1, eye);
    r(5, 3, 1, 1, eye);
    r(2, 5, 4, 1, crown);
    return;
  }

  if (ent.role === "pickup") {
    const c = accent || palette[13] || "#ffc94c";
    r(2, 1, 4, 6, c);
    r(1, 2, 6, 4, c);
    r(3, 2, 2, 2, palette[5] || "#fff9e4");
    return;
  }

  if (ent.role === "npc") {
    const c = accent || palette[32] || "#ff7ca6";
    r(2, 1, 4, 2, palette[9] || "#ffd499");
    r(2, 3, 4, 4, c);
    r(3, 4, 2, 1, palette[5] || "#fff9e4");
    return;
  }

  if (ent.role === "prop") {
    const c = accent || palette[4] || "#9dacc2";
    r(0, 2, 8, 4, c);
    r(0, 2, 8, 1, palette[5] || "#fff9e4");
    return;
  }

  if (k === "ghost") {
    const c = accent || palette[26] || "#c2eaff";
    r(1, 1, 6, 5, c);
    r(1, 6, 2, 1, c);
    r(5, 6, 2, 1, c);
    r(2, 3, 1, 1, palette[1] || "#15182f");
    r(5, 3, 1, 1, palette[1] || "#15182f");
    return;
  }

  if (k === "barrel" || k === "tub") {
    const c = accent || palette[8] || "#d8864e";
    r(1, 1, 6, 6, c);
    r(1, 2, 6, 1, palette[7] || "#905041");
    r(1, 5, 6, 1, palette[7] || "#905041");
    return;
  }

  if (k === "drone") {
    const c = accent || palette[11] || "#e44948";
    r(2, 1, 4, 5, c);
    r(0, 3, 8, 2, c);
    r(2, 2, 1, 1, palette[14] || "#fff191");
    r(5, 2, 1, 1, palette[14] || "#fff191");
    return;
  }

  if (k === "wasp") {
    const c = accent || palette[13] || "#ffc94c";
    r(1, 2, 6, 3, c);
    r(0, 1, 2, 2, palette[25] || "#5bbaf8");
    r(6, 1, 2, 2, palette[25] || "#5bbaf8");
    r(3, 5, 2, 2, palette[12] || "#ff8837");
    return;
  }

  if (k === "flagship") {
    const c = accent || palette[17] || "#6ab844";
    r(1, 1, 6, 4, c);
    r(0, 3, 8, 2, palette[18] || "#c4ea75");
    r(2, 5, 1, 2, palette[13] || "#ffc94c");
    r(5, 5, 1, 2, palette[13] || "#ffc94c");
    return;
  }

  if (k === "slime") {
    const c = accent || palette[17] || "#6ab844";
    r(1, 3, 6, 4, c);
    r(2, 2, 4, 2, palette[18] || "#c4ea75");
    r(2, 4, 1, 1, palette[1] || "#15182f");
    r(5, 4, 1, 1, palette[1] || "#15182f");
    return;
  }

  // Generic crisp enemy / hazard badge
  const body = accent || (ent.angry ? palette[32] || "#ff7ca6" : palette[29] || "#d497ff");
  r(1, 1, 6, 6, body);
  r(2, 3, 1, 1, palette[5] || "#fff9e4");
  r(5, 3, 1, 1, palette[5] || "#fff9e4");
}

function drawHealthBar(ctx, x, y, w, hp, maxHp, isBoss, palette) {
  if (!(maxHp > 0)) return;
  const ratio = clampNumber(hp / maxHp, 0, 1, 0);
  const bh = isBoss ? 4 : 2;
  const by = y - bh - 2;
  fillBox(ctx, x - 1, by - 1, w + 2, bh + 2, palette[1] || "#15182f");
  const fillCol = ratio > 0.5 ? palette[17] || "#6ab844" : ratio > 0.25 ? palette[13] || "#ffc94c" : palette[11] || "#e44948";
  if (ratio > 0) {
    fillBox(ctx, x, by, Math.max(1, w * ratio), bh, fillCol);
  }
}

function drawTelegraphBox(ctx, x, y, w, h, tick) {
  const pulse = tick % 2 === 0 ? "#ff725c" : "#fff191";
  const t = 1;
  fillBox(ctx, x - 2, y - 2, w + 4, t, pulse);
  fillBox(ctx, x - 2, y + h + 1, w + 4, t, pulse);
  fillBox(ctx, x - 2, y - 2, t, h + 4, pulse);
  fillBox(ctx, x + w + 1, y - 2, t, h + 4, pulse);
}

function drawBossHud(ctx, vp, hud, palette) {
  if (!(hud.bossHp > 0 && hud.bossMaxHp > 0)) return;
  if (vp.drawW < 24 || vp.drawH < 24) return;
  const barW = Math.max(1, Math.min(Math.max(1, snapInt(vp.drawW * 0.55)), vp.drawW - 16));
  const barH = Math.max(4, Math.min(8, snapInt(vp.drawH * 0.03)));
  const bx = vp.offsetX + snapInt((vp.drawW - barW) / 2);
  const by = vp.offsetY + 6;
  const ratio = clampNumber(hud.bossHp / hud.bossMaxHp, 0, 1, 0);

  fillBox(ctx, bx - 2, by - 2, barW + 4, barH + 4, palette[1] || "#15182f");
  fillBox(ctx, bx - 1, by - 1, barW + 2, barH + 2, palette[3] || "#596482");
  if (ratio > 0) {
    const col = ratio <= 0.5 ? palette[32] || "#ff7ca6" : palette[11] || "#e44948";
    fillBox(ctx, bx, by, Math.max(1, barW * ratio), barH, col);
  }
  if (typeof ctx.fillText === "function" && hud.bossLabel) {
    try {
      ctx.fillStyle = palette[5] || "#fff9e4";
      ctx.fillText(hud.bossLabel, bx, by + barH + 10);
    } catch {
      // Degrade gracefully when text rendering fails on constrained/mock contexts.
    }
  }
}

// --- Core frame renderer -----------------------------------------------------

function emptyRenderResult(reason) {
  return {
    rendered: false,
    reason,
    entitiesDrawn: 0,
    projectilesDrawn: 0,
    particlesDrawn: 0,
    beamsDrawn: 0,
    tilesDrawn: 0,
    spritesUsed: 0,
    fallbacksUsed: 0,
    viewport: null,
    sourceFormat: null,
  };
}

/**
 * Render one frame of a normalized (or raw) scene onto a Canvas2D context.
 * Never mutates the input scene object. Balances save()/restore() cleanly.
 */
export function renderSceneFrame(ctx, sceneOrRaw, opts = {}) {
  const safeOpts = isPlainObject(opts) ? opts : {};
  const scene =
    sceneOrRaw && typeof sceneOrRaw === "object" && NORMALIZED_SCENES.has(sceneOrRaw)
      ? sceneOrRaw
      : normalizeScene(sceneOrRaw);

  if (!ctx || !scene) {
    return emptyRenderResult(!ctx ? "no_context" : "invalid_scene");
  }

  let canvasW = readOpt(safeOpts, "width");
  let canvasH = readOpt(safeOpts, "height");
  try {
    if (canvasW === undefined) canvasW = ctx.canvas ? ctx.canvas.width : 320;
    if (canvasH === undefined) canvasH = ctx.canvas ? ctx.canvas.height : 240;
  } catch {
    return emptyRenderResult("ctx_error");
  }
  const dpr = readOpt(safeOpts, "dpr") ?? 1;
  const tick = clampInt(readOpt(safeOpts, "tick"), 0, 1000000, 0);
  const atlas = readOpt(safeOpts, "atlas") || null;
  const letterbox = validateColor(readOpt(safeOpts, "letterboxColor"), DEFAULT_LETTERBOX);
  const showHud = readOpt(safeOpts, "showHud") !== false;
  const vp = computeViewport(canvasW, canvasH, scene.w, scene.h, dpr);
  const palette = scene.palette || GROVE_PALETTE;
  const cam = scene.camera || { x: 0, y: 0 };

  let saved = false;
  try {
    if (typeof ctx.save === "function") {
      ctx.save();
      saved = true;
    }
  } catch {
    return emptyRenderResult("ctx_error");
  }

  try {
    if ("imageSmoothingEnabled" in ctx) ctx.imageSmoothingEnabled = false;

    // 1. Letterbox backing + arena background fill
    fillBox(ctx, 0, 0, vp.width, vp.height, letterbox);
    fillBox(ctx, vp.offsetX, vp.offsetY, vp.drawW, vp.drawH, scene.bg);

    // 2. Parallax starfield
    if (scene.starfield) {
      drawStarfield(ctx, vp, cam, tick, palette);
    }

    // 3. Tilemap / grid layers
    const tilesDrawn = drawTileLayers(ctx, scene.layers, vp, cam, palette);

    // 4. Beams, rects, glows, shadows
    let beamsDrawn = 0;
    for (const beam of scene.beams) {
      const bx = vp.offsetX + (beam.x - cam.x) * vp.scale;
      const by = vp.offsetY + (beam.y - cam.y) * vp.scale;
      const bw = beam.w * vp.scale;
      const bh = beam.h * vp.scale;
      setAlphaSafe(ctx, beam.alpha);
      fillBox(ctx, bx, by, bw, bh, beam.color);
      beamsDrawn++;
    }
    setAlphaSafe(ctx, 1);

    // 5. Entities sorted stably by role depth
    const sorted = [...scene.entities].sort(
      (a, b) => (ROLE_ORDER[a.role] ?? 3) - (ROLE_ORDER[b.role] ?? 3)
    );
    let entitiesDrawn = 0;
    let spritesUsed = 0;
    let fallbacksUsed = 0;

    for (const ent of sorted) {
      const dw = Math.max(2, snapInt(ent.w * vp.scale));
      const dh = Math.max(2, snapInt(ent.h * vp.scale));
      const dx = vp.offsetX + snapInt((ent.x - cam.x) * vp.scale);
      const dy = vp.offsetY + snapInt((ent.y - cam.y) * vp.scale);

      // Telegraph danger outline before sprite body
      if (ent.telegraph > 0) {
        drawTelegraphBox(ctx, dx, dy, dw, dh, tick);
      }

      // Subtle shield halo
      if (ent.shield) {
        setAlphaSafe(ctx, 0.35);
        fillBox(ctx, dx - 2, dy - 2, dw + 4, dh + 4, palette[25] || "#5bbaf8");
        setAlphaSafe(ctx, 1);
      }

      const spriteKey =
        atlas && atlas.has(ent.sprite)
          ? ent.sprite
          : atlas && atlas.has(ent.kind)
            ? ent.kind
            : null;

      if (spriteKey) {
        const bitmap = atlas.getBitmap(spriteKey, palette, {
          flipX: ent.flipX,
          flipY: ent.flipY,
          tint: ent.flash ? "#fff9e4" : ent.tint,
        });
        if (bitmap && bitmap.canvas && typeof ctx.drawImage === "function") {
          try {
            ctx.drawImage(bitmap.canvas, dx, dy, dw, dh);
            spritesUsed++;
          } catch {
            drawFallbackEntity(ctx, ent, dx, dy, dw, dh, palette);
            fallbacksUsed++;
          }
        } else if (bitmap && Array.isArray(bitmap.runs)) {
          const sx = dw / bitmap.width;
          const sy = dh / bitmap.height;
          for (const run of bitmap.runs) {
            fillBox(ctx, dx + run.x * sx, dy + run.y * sy, run.w * sx, run.h * sy, run.color);
          }
          spritesUsed++;
        } else {
          drawFallbackEntity(ctx, ent, dx, dy, dw, dh, palette);
          fallbacksUsed++;
        }
      } else {
        drawFallbackEntity(ctx, ent, dx, dy, dw, dh, palette);
        fallbacksUsed++;
      }

      // Entity HP bar when damaged or boss
      if (ent.maxHp > 1 && ent.hp > 0 && (ent.hp < ent.maxHp || ent.role === "boss")) {
        drawHealthBar(ctx, dx, dy, dw, ent.hp, ent.maxHp, ent.role === "boss", palette);
      }

      entitiesDrawn++;
    }

    // 6. Projectiles (bolts, pebbles, embers, bubbles, bombs, boomerangs)
    let projectilesDrawn = 0;
    for (const p of scene.projectiles) {
      const px = vp.offsetX + snapInt((p.x - cam.x) * vp.scale);
      const py = vp.offsetY + snapInt((p.y - cam.y) * vp.scale);
      const pw = Math.max(2, snapInt(p.w * vp.scale));
      const ph = Math.max(2, snapInt(p.h * vp.scale));
      const col =
        p.color ||
        (p.kind === "bomb" || p.kind === "ember"
          ? palette[12] || "#ff8837"
          : p.kind === "boomerang"
            ? palette[13] || "#ffc94c"
            : p.kind === "pebble"
              ? palette[4] || "#9dacc2"
              : palette[14] || "#fff191");

      if (p.kind === "bubble") {
        setAlphaSafe(ctx, 0.55);
        fillBox(ctx, px, py, pw, ph, col);
        setAlphaSafe(ctx, 1);
        fillBox(ctx, px + 1, py + 1, Math.max(1, Math.floor(pw * 0.3)), 1, "#fff9e4");
      } else {
        fillBox(ctx, px, py, pw, ph, col);
      }
      projectilesDrawn++;
    }

    // 7. Particles
    let particlesDrawn = 0;
    for (const pt of scene.particles) {
      const px = vp.offsetX + snapInt((pt.x - cam.x) * vp.scale);
      const py = vp.offsetY + snapInt((pt.y - cam.y) * vp.scale);
      const ps = Math.max(1, snapInt(pt.size * vp.scale));
      setAlphaSafe(ctx, pt.alpha);
      if (pt.shape === "ring" && ps >= 3) {
        fillBox(ctx, px, py, ps, 1, pt.color);
        fillBox(ctx, px, py + ps - 1, ps, 1, pt.color);
        fillBox(ctx, px, py, 1, ps, pt.color);
        fillBox(ctx, px + ps - 1, py, 1, ps, pt.color);
      } else {
        fillBox(ctx, px, py, ps, ps, pt.color);
      }
      particlesDrawn++;
    }
    setAlphaSafe(ctx, 1);

    // 8. Top Boss HUD bar
    if (showHud && scene.hud && scene.hud.bossHp > 0 && scene.hud.bossMaxHp > 0) {
      drawBossHud(ctx, vp, scene.hud, palette);
    }

    return {
      rendered: true,
      entitiesDrawn,
      projectilesDrawn,
      particlesDrawn,
      beamsDrawn,
      tilesDrawn,
      spritesUsed,
      fallbacksUsed,
      viewport: vp,
      sourceFormat: scene.meta.sourceFormat,
    };
  } catch {
    return emptyRenderResult("ctx_error");
  } finally {
    if (saved) {
      try {
        if (typeof ctx.restore === "function") {
          ctx.restore();
        }
      } catch {
        // Ignore broken context restore() during teardown.
      }
    }
  }
}

// --- Stateful renderer controller with DPR scaling & dispose() ---------------

/**
 * Create a reusable declarative scene renderer bound to a canvas element
 * (or mock canvas object providing `getContext("2d")`).
 */
export function createSceneRenderer(canvas, opts = {}) {
  const safeOpts = isPlainObject(opts) ? opts : {};
  let target = canvas || null;
  let ctx = null;
  if (target) {
    try {
      ctx = typeof target.getContext === "function" ? target.getContext("2d") : null;
    } catch {
      ctx = null;
    }
  }
  let disposed = false;
  let globalDpr = 1;
  try {
    if (typeof globalThis.devicePixelRatio === "number") {
      globalDpr = globalThis.devicePixelRatio;
    }
  } catch {
    globalDpr = 1;
  }
  let dpr = clampNumber(readOpt(safeOpts, "dpr") ?? globalDpr, 1, MAX_DPR, 1);
  let lastStats = null;

  const optAtlas = readOpt(safeOpts, "atlas");
  const ownsAtlas = !optAtlas;
  const optAtlasOpts = readOpt(safeOpts, "atlasOpts");
  const atlas = optAtlas || createSpriteAtlas(isPlainObject(optAtlasOpts) ? optAtlasOpts : {});
  const optSprites = readOpt(safeOpts, "sprites");
  if (optSprites) {
    atlas.registerManifest(optSprites);
  }

  function resize(cssWidth, cssHeight, nextDpr = dpr) {
    if (disposed || !target) return null;
    dpr = clampNumber(nextDpr, 1, MAX_DPR, 1);
    const rawW = Math.max(1, snapInt(clampNumber(cssWidth, 1, 1e9, 320)) * dpr);
    const rawH = Math.max(1, snapInt(clampNumber(cssHeight, 1, 1e9, 240)) * dpr);
    const clampScale = Math.min(1, MAX_CANVAS_DIM / rawW, MAX_CANVAS_DIM / rawH);
    target.width = Math.max(1, Math.min(MAX_CANVAS_DIM, Math.floor(rawW * clampScale)));
    target.height = Math.max(1, Math.min(MAX_CANVAS_DIM, Math.floor(rawH * clampScale)));
    return { width: target.width, height: target.height, dpr };
  }

  function render(sceneOrRaw, frameOpts = {}) {
    if (disposed || !ctx) {
      return { rendered: false, disposed, reason: disposed ? "disposed" : "no_context" };
    }
    const safeFrameOpts = isPlainObject(frameOpts) ? frameOpts : {};
    let width;
    let height;
    try {
      width = readOpt(safeFrameOpts, "width") ?? (target ? target.width : undefined);
      height = readOpt(safeFrameOpts, "height") ?? (target ? target.height : undefined);
    } catch {
      const errStats = emptyRenderResult("ctx_error");
      lastStats = errStats;
      return errStats;
    }
    const stats = renderSceneFrame(ctx, sceneOrRaw, {
      width,
      height,
      dpr: readOpt(safeFrameOpts, "dpr") ?? dpr,
      tick: readOpt(safeFrameOpts, "tick") ?? 0,
      atlas,
      letterboxColor: readOpt(safeFrameOpts, "letterboxColor") ?? readOpt(safeOpts, "letterboxColor"),
      showHud: readOpt(safeFrameOpts, "showHud") ?? readOpt(safeOpts, "showHud"),
    });
    lastStats = stats;
    return stats;
  }

  function dispose() {
    if (disposed) return;
    disposed = true;
    if (ownsAtlas) atlas.clear();
    target = null;
    ctx = null;
    lastStats = null;
  }

  return {
    atlas,
    resize,
    render,
    dispose,
    get disposed() {
      return disposed;
    },
    get lastStats() {
      return lastStats;
    },
    registerSprite: (def) => (disposed ? false : atlas.register(def)),
    registerManifest: (manifest) => (disposed ? 0 : atlas.registerManifest(manifest)),
  };
}
