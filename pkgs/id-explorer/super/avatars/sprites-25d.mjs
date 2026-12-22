import {
  decodePortrait,
  portraitColors,
  portraitFor,
  portraitTraits,
} from "../../community/portraits.mjs";
import {
  displayName as formatIdentityName,
  personID,
  pickedColor,
  trueColor,
  validHue,
  validName,
} from "../../player/club/identity.mjs";

export const SCALE_FACTORS = Object.freeze({
  small: 0.82,
  medium: 1.0,
  large: 1.28,
});

export const FACINGS = Object.freeze(["N", "NE", "E", "SE", "S", "SW", "W", "NW"]);
const FACING_SET = new Set(FACINGS);

export const POSTURES = Object.freeze([
  "stand",
  "walk",
  "run",
  "jump",
  "sit",
  "fall",
  "dance",
  "drunk",
  "tube_smoosh",
  "tube_flat",
  "tube_rise",
]);
const POSTURE_SET = new Set(POSTURES);

const INK = "#17243b";
const WHITE = "#fff9e9";
const GOLD = "#ffcc58";
const PINK = "#ff957f";
const DARK = "#354059";
const HONEY = "#eda663";
const COCOA = "#a46142";
const MIST = "#a4bbcb";
const MILK = "#ffdfad";
const LEAF = "#8ad694";

const SPECIES_RAW = {
  Otter: { coat: "#be7548", ears: "round", markings: "otter", muzzle: "snout", tail: "otter", brightEyes: false },
  Dolphin: { coat: "#76cfef", ears: "fin", markings: "chin", muzzle: "dolphin", tail: "dolphin", brightEyes: false },
  Parakeet: { coat: LEAF, ears: "crest", markings: "parakeet", muzzle: "beak", tail: "bird", brightEyes: false },
  Fox: { coat: "#ec7643", ears: "pointed", markings: "tufts", muzzle: "snout", tail: "fox", brightEyes: false },
  Cat: { coat: "primary", ears: "pointed", markings: "stripes", muzzle: "snout", tail: "cat", brightEyes: false },
  Rabbit: { coat: WHITE, ears: "long", markings: "cheek", muzzle: "snout", tail: "bob", brightEyes: false },
  Panda: { coat: WHITE, ears: "round", markings: "mask", muzzle: "snout", tail: "bob", brightEyes: true },
  Koala: { coat: MIST, ears: "koala", markings: "brows", muzzle: "koala", tail: "none", brightEyes: false },
  Bear: { coat: COCOA, ears: "round", markings: "muzzlePatch", muzzle: "snout", tail: "bob", brightEyes: false },
  Raccoon: { coat: MIST, ears: "pointed", markings: "bandit", muzzle: "snout", tail: "fox", brightEyes: true },
  Tiger: { coat: "#ffa64b", ears: "round", markings: "stripes", muzzle: "snout", tail: "cat", brightEyes: false },
  Lion: { coat: GOLD, ears: "round", markings: "mane", muzzle: "snout", tail: "cat", brightEyes: false },
  Dog: { coat: MILK, ears: "floppy", markings: "spot", muzzle: "snout", tail: "dog", brightEyes: false },
  Mouse: { coat: MIST, ears: "mouse", markings: "cheek", muzzle: "mouse", tail: "mouse", brightEyes: false },
  Deer: { coat: HONEY, ears: "antlers", markings: "spots", muzzle: "snout", tail: "bob", brightEyes: false },
  Wolf: { coat: "#8297b0", ears: "pointed", markings: "wolf", muzzle: "snout", tail: "fox", brightEyes: false },
  Bat: { coat: DARK, ears: "batWings", markings: "cheek", muzzle: "fangs", tail: "bat", brightEyes: true },
  "Red panda": { coat: "#c9623c", ears: "pointed", markings: "redPanda", muzzle: "snout", tail: "fox", brightEyes: true },
  Cow: { coat: WHITE, ears: "horns", markings: "cowSpots", muzzle: "cow", tail: "cat", brightEyes: true },
  Sheep: { coat: "#86675f", ears: "floppy", markings: "wool", muzzle: "snout", tail: "bob", brightEyes: true },
  Pig: { coat: "#ffb5b9", ears: "pointed", markings: "cheek", muzzle: "pig", tail: "pig", brightEyes: false },
  Frog: { coat: LEAF, ears: "none", markings: "frogeyes", muzzle: "smile", tail: "none", brightEyes: false },
  Dragon: { coat: "primary", ears: "horns", markings: "dragon", muzzle: "fangs", tail: "dragon", brightEyes: false },
  Axolotl: { coat: "#ffccd3", ears: "gills", markings: "cheek", muzzle: "smile", tail: "otter", brightEyes: false },
  Turtle: { coat: LEAF, ears: "none", markings: "shell", muzzle: "smile", tail: "bob", brightEyes: false },
  Seal: { coat: "#d8e4eb", ears: "fin", markings: "spots", muzzle: "snout", tail: "dolphin", brightEyes: false },
  Shark: { coat: MIST, ears: "fin", markings: "gills", muzzle: "shark", tail: "dolphin", brightEyes: false },
  Narwhal: { coat: "#9fdbea", ears: "tusk", markings: "chin", muzzle: "smile", tail: "dolphin", brightEyes: false },
  Owl: { coat: COCOA, ears: "crest", markings: "owl", muzzle: "beak", tail: "bird", brightEyes: false },
  Penguin: { coat: DARK, ears: "none", markings: "penguin", muzzle: "beak", tail: "bird", brightEyes: false },
  Duck: { coat: GOLD, ears: "crest", markings: "cheek", muzzle: "bill", tail: "bird", brightEyes: false },
  Puffin: { coat: INK, ears: "none", markings: "puffin", muzzle: "puffinBeak", tail: "bird", brightEyes: false },
  Bee: { coat: GOLD, ears: "antennae", markings: "beeStripes", muzzle: "smile", tail: "bee", brightEyes: false },
  Moth: { coat: "highlight", ears: "moth", markings: "mask", muzzle: "smile", tail: "none", brightEyes: true },
  Octopus: { coat: "#ff9486", ears: "none", markings: "tentacles", muzzle: "octopus", tail: "tentacles", brightEyes: false },
  Robot: { coat: "highlight", ears: "robotEars", markings: "visor", muzzle: "visor", tail: "antenna", brightEyes: true },
};

for (const entry of Object.values(SPECIES_RAW)) Object.freeze(entry);
export const SPECIES_LOOKS = Object.freeze(SPECIES_RAW);

export const HAT_STYLES = Object.freeze({
  None: Object.freeze({ id: "None", height: 0, brimWidth: 0 }),
  Wizard: Object.freeze({ id: "Wizard", height: 18, brimWidth: 26 }),
  Miner: Object.freeze({ id: "Miner", height: 12, brimWidth: 22 }),
  Crown: Object.freeze({ id: "Crown", height: 12, brimWidth: 16 }),
  Beret: Object.freeze({ id: "Beret", height: 10, brimWidth: 20 }),
  Sailor: Object.freeze({ id: "Sailor", height: 10, brimWidth: 20 }),
  Sprout: Object.freeze({ id: "Sprout", height: 14, brimWidth: 12 }),
  Beanie: Object.freeze({ id: "Beanie", height: 13, brimWidth: 20 }),
  "Top hat": Object.freeze({ id: "Top hat", height: 18, brimWidth: 24 }),
  "Sun hat": Object.freeze({ id: "Sun hat", height: 11, brimWidth: 30 }),
  Goggles: Object.freeze({ id: "Goggles", height: 8, brimWidth: 20 }),
  Bow: Object.freeze({ id: "Bow", height: 9, brimWidth: 16 }),
  Pilot: Object.freeze({ id: "Pilot", height: 12, brimWidth: 22 }),
  Flower: Object.freeze({ id: "Flower", height: 10, brimWidth: 14 }),
  "Ball cap": Object.freeze({ id: "Ball cap", height: 11, brimWidth: 24 }),
  Chef: Object.freeze({ id: "Chef", height: 16, brimWidth: 20 }),
});

export const OUTFIT_STYLES = Object.freeze({
  Scarf: Object.freeze({ id: "Scarf", backDrape: false }),
  Cape: Object.freeze({ id: "Cape", backDrape: true }),
  Overalls: Object.freeze({ id: "Overalls", backDrape: false }),
  Sailor: Object.freeze({ id: "Sailor", backDrape: false }),
  Jacket: Object.freeze({ id: "Jacket", backDrape: false }),
  "Bow tie": Object.freeze({ id: "Bow tie", backDrape: false }),
  Poncho: Object.freeze({ id: "Poncho", backDrape: true }),
  Turtleneck: Object.freeze({ id: "Turtleneck", backDrape: false }),
  Sweater: Object.freeze({ id: "Sweater", backDrape: false }),
  Kimono: Object.freeze({ id: "Kimono", backDrape: false }),
  Tunic: Object.freeze({ id: "Tunic", backDrape: false }),
  "Space suit": Object.freeze({ id: "Space suit", backDrape: true }),
});

export const GEAR_STYLES = Object.freeze({
  None: Object.freeze({ id: "None", glow: false }),
  "Star wand": Object.freeze({ id: "Star wand", glow: true }),
  Tea: Object.freeze({ id: "Tea", glow: false }),
  Satchel: Object.freeze({ id: "Satchel", glow: false }),
  "Field book": Object.freeze({ id: "Field book", glow: false }),
  Lantern: Object.freeze({ id: "Lantern", glow: true }),
  Paintbrush: Object.freeze({ id: "Paintbrush", glow: false }),
  Leaf: Object.freeze({ id: "Leaf", glow: false }),
  Camera: Object.freeze({ id: "Camera", glow: false }),
  Compass: Object.freeze({ id: "Compass", glow: false }),
  Telescope: Object.freeze({ id: "Telescope", glow: false }),
  Crystal: Object.freeze({ id: "Crystal", glow: true }),
});

export const POSE_STYLES = Object.freeze({
  Smile: Object.freeze({ id: "Smile", tiltRad: 0, liftPx: 0, winkRight: false, eyesClosed: false, blush: false }),
  Curious: Object.freeze({ id: "Curious", tiltRad: 0.19, liftPx: 0, winkRight: false, eyesClosed: false, blush: false }),
  Wink: Object.freeze({ id: "Wink", tiltRad: -0.1, liftPx: 0, winkRight: true, eyesClosed: false, blush: false }),
  Dreaming: Object.freeze({ id: "Dreaming", tiltRad: -0.05, liftPx: 0, winkRight: false, eyesClosed: true, blush: false }),
  Delighted: Object.freeze({ id: "Delighted", tiltRad: 0.08, liftPx: -1, winkRight: false, eyesClosed: true, blush: true }),
  Surprised: Object.freeze({ id: "Surprised", tiltRad: 0, liftPx: -2, winkRight: false, eyesClosed: false, blush: false }),
  Shy: Object.freeze({ id: "Shy", tiltRad: -0.18, liftPx: 1.5, winkRight: true, eyesClosed: false, blush: true }),
  Proud: Object.freeze({ id: "Proud", tiltRad: 0.12, liftPx: -1, winkRight: false, eyesClosed: false, blush: false }),
});

export const EFFECT_STYLES = Object.freeze({
  None: Object.freeze({ id: "None", count: 0 }),
  Sparkles: Object.freeze({ id: "Sparkles", count: 3 }),
  Bubbles: Object.freeze({ id: "Bubbles", count: 3 }),
  Hearts: Object.freeze({ id: "Hearts", count: 2 }),
  Confetti: Object.freeze({ id: "Confetti", count: 4 }),
  Snow: Object.freeze({ id: "Snow", count: 4 }),
  Fireflies: Object.freeze({ id: "Fireflies", count: 3 }),
  Petals: Object.freeze({ id: "Petals", count: 3 }),
});

export const BACKGROUND_STYLES = Object.freeze({
  Sunburst: Object.freeze({ id: "Sunburst" }),
  Hills: Object.freeze({ id: "Hills" }),
  Waves: Object.freeze({ id: "Waves" }),
  Orbit: Object.freeze({ id: "Orbit" }),
  Dunes: Object.freeze({ id: "Dunes" }),
  Dusk: Object.freeze({ id: "Dusk" }),
  Forest: Object.freeze({ id: "Forest" }),
  Clouds: Object.freeze({ id: "Clouds" }),
  Tiles: Object.freeze({ id: "Tiles" }),
  Arches: Object.freeze({ id: "Arches" }),
});

function finite(value, fallback = 0) {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback;
}

function clamp01(value, fallback = 0) {
  const n = finite(value, fallback);
  return Math.max(0, Math.min(1, n));
}

function fnv32(text) {
  let h = 2166136261;
  const s = String(text);
  for (let i = 0; i < s.length; i++) {
    h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  }
  return h >>> 0;
}

function safeGuestName(id) {
  const cleaned = String(id).replace(/[^a-zA-Z0-9 _.-]/g, "").trim().slice(0, 12);
  if (cleaned && validName(cleaned)) return cleaned;
  return "Guest " + fnv32(id).toString(16).slice(0, 4);
}

function parseCssNumber(tok) {
  return /^[+-]?(?:\d+(?:\.\d+)?|\.\d+)$/.test(tok) ? Number(tok) : NaN;
}

function parseRgbVal(tok) {
  const s = tok.trim();
  if (s.endsWith("%")) {
    const n = parseCssNumber(s.slice(0, -1));
    return Number.isFinite(n) ? Math.max(0, Math.min(255, Math.round((n / 100) * 255))) : NaN;
  }
  const n = parseCssNumber(s);
  return Number.isFinite(n) ? Math.max(0, Math.min(255, Math.round(n))) : NaN;
}

function parseAlphaVal(tok) {
  const s = tok.trim();
  if (s.endsWith("%")) {
    const n = parseCssNumber(s.slice(0, -1));
    return Number.isFinite(n) ? Math.max(0, Math.min(1, n / 100)) : NaN;
  }
  const n = parseCssNumber(s);
  return Number.isFinite(n) ? Math.max(0, Math.min(1, n)) : NaN;
}

function toGrayscaleColor(color) {
  if (typeof color !== "string") return "#808080";
  const trimmed = color.trim();
  if (trimmed.toLowerCase() === "transparent") return "transparent";

  const hslMatch = /^hsla?\(\s*([^()]+)\s*\)$/i.exec(trimmed);
  if (hslMatch) {
    const inner = hslMatch[1].trim();
    let parts;
    let alphaRaw;
    if (inner.includes(",")) {
      parts = inner.split(",").map(s => s.trim());
      if (parts.length === 4) alphaRaw = parts[3];
    } else {
      const slashParts = inner.split("/");
      parts = slashParts[0].trim().split(/\s+/).filter(Boolean);
      if (slashParts.length === 2) alphaRaw = slashParts[1].trim();
    }
    if (parts && (parts.length === 3 || parts.length === 4)) {
      const hueRaw = parts[0].toLowerCase().endsWith("deg") ? parts[0].slice(0, -3) : parts[0];
      const hVal = parseCssNumber(hueRaw);
      const lRaw = parts[2].endsWith("%") ? parts[2].slice(0, -1) : parts[2];
      const lVal = parseCssNumber(lRaw);
      if (Number.isFinite(hVal) && Number.isFinite(lVal)) {
        const h = Math.round(((hVal % 360) + 360) % 360);
        const l = Math.round(Math.max(0, Math.min(100, lVal)));
        if (alphaRaw !== undefined) {
          const a = parseAlphaVal(alphaRaw);
          if (Number.isFinite(a)) return `hsla(${h},0%,${l}%,${a})`;
        } else {
          return `hsl(${h},0%,${l}%)`;
        }
      }
    }
  }

  const rgbMatch = /^rgba?\(\s*([^()]+)\s*\)$/i.exec(trimmed);
  if (rgbMatch) {
    const inner = rgbMatch[1].trim();
    let parts;
    let alphaRaw;
    if (inner.includes(",")) {
      parts = inner.split(",").map(s => s.trim());
      if (parts.length === 4) alphaRaw = parts[3];
    } else {
      const slashParts = inner.split("/");
      parts = slashParts[0].trim().split(/\s+/).filter(Boolean);
      if (slashParts.length === 2) alphaRaw = slashParts[1].trim();
    }
    if (parts && (parts.length === 3 || parts.length === 4)) {
      const r = parseRgbVal(parts[0]);
      const g = parseRgbVal(parts[1]);
      const b = parseRgbVal(parts[2]);
      if (Number.isFinite(r) && Number.isFinite(g) && Number.isFinite(b)) {
        const lum = Math.max(0, Math.min(255, Math.round(0.2126 * r + 0.7152 * g + 0.0722 * b)));
        if (alphaRaw !== undefined) {
          const a = parseAlphaVal(alphaRaw);
          if (Number.isFinite(a)) return `rgba(${lum}, ${lum}, ${lum}, ${a})`;
        } else {
          return `rgb(${lum}, ${lum}, ${lum})`;
        }
      }
    }
  }

  const hex = /^#([0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.exec(trimmed);
  if (hex) {
    const raw = hex[1];
    let r, g, b, a = "";
    if (raw.length === 3 || raw.length === 4) {
      r = parseInt(raw[0] + raw[0], 16);
      g = parseInt(raw[1] + raw[1], 16);
      b = parseInt(raw[2] + raw[2], 16);
      if (raw.length === 4) a = (raw[3] + raw[3]).toLowerCase();
    } else {
      r = parseInt(raw.slice(0, 2), 16);
      g = parseInt(raw.slice(2, 4), 16);
      b = parseInt(raw.slice(4, 6), 16);
      if (raw.length === 8) a = raw.slice(6, 8).toLowerCase();
    }
    const lum = Math.max(0, Math.min(255, Math.round(0.2126 * r + 0.7152 * g + 0.0722 * b)));
    const ch = lum.toString(16).padStart(2, "0");
    return `#${ch}${ch}${ch}${a}`;
  }
  return "#8a8a8a";
}

const HEX_COLOR_RE = /^#(?:[0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const UNSAFE_CSS_RE = /url\(|expression\(|javascript:|<|>|;|\\|\{|\}/i;
const FORBIDDEN_TEXT_RE = /[\u0000-\u001f\u007f-\u009f\u2028\u2029\p{Bidi_Control}\p{Cs}]/u;
const NUM_RE = /^(?:\d+(?:\.\d+)?|\.\d+)$/;
const SIGNED_NUM_RE = /^[+-]?(?:\d+(?:\.\d+)?|\.\d+)$/;

function hasLoneSurrogate(str) {
  if (typeof str.isWellFormed === "function") return !str.isWellFormed();
  for (let i = 0; i < str.length; i++) {
    const code = str.charCodeAt(i);
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = str.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) i += 1;
      else return true;
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      return true;
    }
  }
  return false;
}

function parseCssAlphaToken(tok) {
  if (tok.endsWith("%")) {
    const raw = tok.slice(0, -1);
    if (!NUM_RE.test(raw)) return false;
    const v = Number(raw);
    return Number.isFinite(v) && v >= 0 && v <= 100;
  }
  if (!NUM_RE.test(tok)) return false;
  const v = Number(tok);
  return Number.isFinite(v) && v >= 0 && v <= 1;
}

function parseCssRgbChannel(tok) {
  if (tok.endsWith("%")) {
    const raw = tok.slice(0, -1);
    if (!NUM_RE.test(raw)) return false;
    const v = Number(raw);
    return Number.isFinite(v) && v >= 0 && v <= 100;
  }
  if (!NUM_RE.test(tok)) return false;
  const v = Number(tok);
  return Number.isFinite(v) && v >= 0 && v <= 255;
}

function parseCssPercent(tok) {
  if (!tok.endsWith("%")) return false;
  const raw = tok.slice(0, -1);
  if (!NUM_RE.test(raw)) return false;
  const v = Number(raw);
  return Number.isFinite(v) && v >= 0 && v <= 100;
}

function parseCssHue(tok) {
  const raw = tok.toLowerCase().endsWith("deg") ? tok.slice(0, -3) : tok;
  if (!SIGNED_NUM_RE.test(raw)) return false;
  const v = Number(raw);
  return Number.isFinite(v) && Math.abs(v) <= 3600;
}

function isSafeColor(value, allowTransparent = true) {
  if (typeof value !== "string") return false;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > 64) return false;
  if (FORBIDDEN_TEXT_RE.test(trimmed) || hasLoneSurrogate(trimmed) || UNSAFE_CSS_RE.test(trimmed)) return false;
  if (trimmed.toLowerCase() === "transparent") return allowTransparent;
  if (HEX_COLOR_RE.test(trimmed)) return true;
  const m = /^(rgb|rgba|hsl|hsla)\(\s*([^()]+?)\s*\)$/i.exec(trimmed);
  if (!m) return false;
  const fn = m[1].toLowerCase();
  const inner = m[2].trim();
  let args;
  let alpha = null;
  if (inner.includes(",")) {
    if (inner.includes("/")) return false;
    args = inner.split(",").map(s => s.trim());
    if (args.length !== 3 && args.length !== 4) return false;
    if (args.length === 4) alpha = args[3];
  } else {
    const slashParts = inner.split("/");
    if (slashParts.length > 2) return false;
    args = slashParts[0].trim().split(/\s+/).filter(Boolean);
    if (args.length !== 3) return false;
    if (slashParts.length === 2) {
      alpha = slashParts[1].trim();
      if (!alpha) return false;
    }
  }
  if (alpha !== null && !parseCssAlphaToken(alpha)) return false;
  if (fn === "rgb" || fn === "rgba") {
    return parseCssRgbChannel(args[0]) && parseCssRgbChannel(args[1]) && parseCssRgbChannel(args[2]);
  }
  return parseCssHue(args[0]) && parseCssPercent(args[1]) && parseCssPercent(args[2]);
}

function normalizeFacing(rawFacing, legacyFace) {
  if (typeof rawFacing === "string") {
    if (FACING_SET.has(rawFacing)) return rawFacing;
    const upper = rawFacing.trim().toUpperCase();
    if (FACING_SET.has(upper)) return upper;
    if (upper === "UP") return "N";
    if (upper === "RIGHT") return "E";
    if (upper === "DOWN") return "S";
    if (upper === "LEFT") return "W";
  }
  if (legacyFace === -1) return "W";
  if (legacyFace === 1) return "E";
  return "S";
}

const THEME_SPRITE_CACHE_ONLINE = new WeakMap();
const THEME_SPRITE_CACHE_OFFLINE = new WeakMap();

function pickThemeColor(val, offline) {
  if (!isSafeColor(val)) return null;
  const trimmed = val.trim();
  return offline ? toGrayscaleColor(trimmed) : trimmed;
}

function resolveThemeSpriteOverride(theme, offline = false) {
  if (!theme || typeof theme !== "object") return null;
  const overrides = theme.spriteOverrides;
  if (!overrides || typeof overrides !== "object") return null;
  const trim = overrides.avatarTrim && typeof overrides.avatarTrim === "object" ? overrides.avatarTrim : null;
  const canCache =
    Object.isFrozen(theme) &&
    Object.isFrozen(overrides) &&
    (!trim || Object.isFrozen(trim)) &&
    (!overrides.speciesColors || Object.isFrozen(overrides.speciesColors)) &&
    (!overrides.outfitColors || Object.isFrozen(overrides.outfitColors));
  if (canCache) {
    const cache = offline ? THEME_SPRITE_CACHE_OFFLINE : THEME_SPRITE_CACHE_ONLINE;
    const cached = cache.get(theme);
    if (cached !== undefined) return cached;
  }

  const explicitTint =
    pickThemeColor(trim?.tintColor, offline) ??
    pickThemeColor(overrides.tintColor, offline) ??
    pickThemeColor(trim?.glow, offline) ??
    pickThemeColor(overrides.glow, offline);
  const accentColor =
    pickThemeColor(overrides.accentColor, offline) ??
    pickThemeColor(trim?.accentColor, offline);
  const tintColor = explicitTint ?? accentColor ?? null;
  const defaultAlpha = explicitTint ? 0.14 : 0;
  const rawAlpha = trim?.tintAlpha !== undefined ? trim.tintAlpha : overrides.tintAlpha;
  const tintAlpha = Number.isFinite(rawAlpha) ? Math.max(0, Math.min(1, rawAlpha)) : defaultAlpha;
  const outlineColor =
    pickThemeColor(trim?.outlineColor, offline) ??
    pickThemeColor(overrides.outlineColor, offline) ??
    pickThemeColor(overrides.outline, offline) ??
    pickThemeColor(trim?.outline, offline);
  const hatBadge = trim?.hatBadge ?? overrides.hatBadge ?? null;
  const festiveHat = trim?.festiveHat ?? overrides.festiveHat ?? hatBadge ?? trim?.badgeIcon ?? overrides.badgeIcon ?? null;
  const effectOverlay = trim?.effectOverlay ?? overrides.effectOverlay ?? null;
  const drawOverlay =
    typeof overrides.drawOverlay === "function"
      ? overrides.drawOverlay
      : typeof trim?.drawOverlay === "function"
        ? trim.drawOverlay
        : null;
  const speciesColors =
    (overrides.speciesColors && typeof overrides.speciesColors === "object" ? overrides.speciesColors : null) ??
    (trim?.speciesColors && typeof trim.speciesColors === "object" ? trim.speciesColors : null);
  const outfitColors =
    (overrides.outfitColors && typeof overrides.outfitColors === "object" ? overrides.outfitColors : null) ??
    (trim?.outfitColors && typeof trim.outfitColors === "object" ? trim.outfitColors : null);

  const resolved = {
    primary: pickThemeColor(trim?.primary ?? overrides.primary, offline),
    secondary: pickThemeColor(trim?.secondary ?? overrides.secondary, offline),
    trim: pickThemeColor(trim?.trim ?? overrides.trim, offline),
    glow: pickThemeColor(trim?.glow ?? overrides.glow, offline),
    outline: pickThemeColor(trim?.outline ?? overrides.outline, offline),
    badgeIcon: trim?.badgeIcon ?? overrides.badgeIcon ?? null,
    hatBadge,
    accentColor,
    tintColor,
    tintAlpha,
    outlineColor,
    festiveHat,
    effectOverlay,
    drawOverlay,
    speciesColors,
    outfitColors,
  };

  if (canCache) {
    const cache = offline ? THEME_SPRITE_CACHE_OFFLINE : THEME_SPRITE_CACHE_ONLINE;
    cache.set(theme, Object.freeze(resolved));
  }
  return resolved;
}

export function resolveReducedMotion(opts = {}) {
  const safeOpts = opts && typeof opts === "object" ? opts : {};
  if (typeof safeOpts.reducedMotion === "boolean") return safeOpts.reducedMotion;
  if (typeof safeOpts.prefersReducedMotion === "boolean") return safeOpts.prefersReducedMotion;
  try {
    return typeof globalThis.matchMedia === "function" &&
      Boolean(globalThis.matchMedia("(prefers-reduced-motion: reduce)")?.matches);
  } catch {
    return false;
  }
}

const APPEARANCE_CACHE = new Map();
const MAX_APPEARANCE_CACHE = 256;
const VALID_ROLES = new Set(["receptionist", "bartender", "shopkeeper", "referee", "curator", "guest"]);
const IDENTITY_COLORIZE = c => c;
const SOBER_DRUNK_TELL = Object.freeze({
  active: false,
  degree: 0,
  rosyAlpha: 0,
  swayRad: 0,
  swayX: 0,
  hiccup: false,
});

function sanitizeAchText(str, maxLen = 64) {
  if (typeof str !== "string") return "";
  if (FORBIDDEN_TEXT_RE.test(str) || hasLoneSurrogate(str)) return "";
  return str.trim().slice(0, maxLen);
}

function resolveBaseAppearance(rawId, rawDisplayName, rawAlias, rawPortrait, rawHue, rawColorMode, offline, theme) {
  // Validate primitives BEFORE building cacheKey so Symbol / Object.create(null) never throw TypeError.
  const validInputHue =
    typeof rawHue === "number" && Number.isInteger(rawHue) && rawHue >= 0 && rawHue < 360
      ? rawHue
      : "";
  const colorMode = rawColorMode === "soft" || rawColorMode === "bold" ? rawColorMode : "standard";
  const cacheKey = JSON.stringify([
    rawId,
    rawDisplayName,
    rawAlias,
    rawPortrait,
    validInputHue,
    colorMode,
    offline ? 1 : 0,
  ]);

  let core = APPEARANCE_CACHE.get(cacheKey);
  if (!core) {
    const isOfficialUser = personID(rawId);
    const safeHue = validInputHue !== ""
      ? validInputHue
      : isOfficialUser
        ? pickedColor(rawId, undefined, true)
        : fnv32(rawId) % 360;

    let safeDisplayName;
    if (validName(rawDisplayName)) {
      safeDisplayName = rawDisplayName;
    } else if (isOfficialUser) {
      const alias = validName(rawAlias) ? rawAlias : "";
      // Never pass or leak private `pet` nicknames into shared world avatar labels.
      safeDisplayName = formatIdentityName(rawId, alias, "");
    } else {
      safeDisplayName = validName(rawAlias) ? rawAlias : safeGuestName(rawId);
    }

    const decoded = decodePortrait(rawPortrait);
    const traits = decoded || portraitFor(rawId);

    let avatarFormat = "fallback";
    if (decoded) avatarFormat = "p2";
    else if (rawPortrait === "") avatarFormat = "auto";
    else if (rawPortrait === "p1") avatarFormat = "p1";
    else if (rawPortrait.length === 4096 && /^[A-Za-z0-9+/]+$/.test(rawPortrait)) avatarFormat = "photo";
    else if ([...rawPortrait].length === 1) avatarFormat = "symbol";

    const baseColors = portraitColors(rawId, traits, safeHue, colorMode);
    const colorize = offline ? toGrayscaleColor : IDENTITY_COLORIZE;
    const colors = Object.freeze(offline ? baseColors.map(colorize) : baseColors);

    const speciesLook = Object.hasOwn(SPECIES_LOOKS, traits.base) ? SPECIES_LOOKS[traits.base] : SPECIES_LOOKS.Otter;
    const baseCoatColor = speciesLook.coat === "primary"
      ? colors[0]
      : speciesLook.coat === "highlight"
        ? colors[2]
        : speciesLook.coat === "dark"
          ? colors[4]
          : colorize(speciesLook.coat);
    const baseOutlineColor = colorize(INK);
    const hashPhase = (fnv32(rawId) % 360) * (Math.PI / 180);

    core = Object.freeze({
      id: rawId,
      isOfficialUser,
      displayName: safeDisplayName,
      portraitCode: decoded ? rawPortrait : null,
      avatarFormat,
      traits,
      hue: safeHue,
      colorMode,
      colors,
      baseCoatColor,
      baseOutfitPrimary: colors[1],
      baseOutlineColor,
      coatColor: baseCoatColor,
      outfitPrimary: colors[1],
      outlineColor: baseOutlineColor,
      speciesLook,
      offline,
      themeSprite: null,
      colorize,
      hashPhase,
    });

    if (APPEARANCE_CACHE.size >= MAX_APPEARANCE_CACHE) {
      APPEARANCE_CACHE.delete(APPEARANCE_CACHE.keys().next().value);
    }
    APPEARANCE_CACHE.set(cacheKey, core);
  }

  // Resolve themeSprite dynamically outside APPEARANCE_CACHE so re-registered themes / drawOverlay always take effect.
  const themeSprite = resolveThemeSpriteOverride(theme, offline);
  if (!themeSprite) return core;

  const { colorize, traits } = core;
  let coatColor = core.baseCoatColor;
  if (themeSprite.speciesColors && Object.hasOwn(themeSprite.speciesColors, traits.base)) {
    const c = themeSprite.speciesColors[traits.base];
    if (isSafeColor(c)) coatColor = colorize(c.trim());
  }
  let outfitPrimary = core.baseOutfitPrimary;
  if (themeSprite.outfitColors && Object.hasOwn(themeSprite.outfitColors, traits.outfit)) {
    const c = themeSprite.outfitColors[traits.outfit];
    if (isSafeColor(c)) outfitPrimary = colorize(c.trim());
  }
  const outlineColor = themeSprite.outlineColor || core.baseOutlineColor;

  return {
    id: core.id,
    isOfficialUser: core.isOfficialUser,
    displayName: core.displayName,
    portraitCode: core.portraitCode,
    avatarFormat: core.avatarFormat,
    traits: core.traits,
    hue: core.hue,
    colorMode: core.colorMode,
    colors: core.colors,
    coatColor,
    outfitPrimary,
    outlineColor,
    speciesLook: core.speciesLook,
    offline: core.offline,
    themeSprite,
    colorize,
    hashPhase: core.hashPhase,
  };
}

// Canonical Backroom Pool Table aliases (aligned with src/league.mjs POOL_IDS;
// kept local here because marks.mjs bundles avatars/ without server modules).
const POOL_APP_IDS = new Set([
  "pool",
  "super-backroom-pool",
  "backroom-pool",
  "super-pool",
  "pool-table",
  "backroom-pool-table",
  "super-pool-table",
  "super-backroom-pool-table",
]);
const POOL_APP_IDS_FLAT = new Set([...POOL_APP_IDS].map((id) => id.replace(/-/g, "")));
const POOL_FAST_STRIP_RE = /[\u0000-\u001f\u007f-\u009f\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u200b-\u200f\u202a-\u202e\u2060-\u2069\u2800\u3164\ufeff\uffa0]+/g;
const POOL_STRIP_RE = /[\p{M}\p{Cc}\p{Cf}\u00ad\u061c\u115f\u1160\u17b4\u17b5\u2800\u3164\uffa0]+/gu;
const POOL_SEP_RE = /[\s_./\\:\-+\p{Pd}\u2043\u2212\u3002\uff61]+/gu;
const MAX_PERCENT_DECODE_ROUNDS = 16;
const POOL_WORD_RE = /(?:^|[^a-z0-9])pool(?:$|[^a-z0-9])/;

function stripPoolChars(text) {
  return text.replace(POOL_FAST_STRIP_RE, "").replace(POOL_STRIP_RE, "");
}

function normalizePoolInternal(value, { splitCamel = false } = {}) {
  if (typeof value !== "string") return { norm: "", residualPercent: false };
  let text = stripPoolChars(value);
  for (let i = 0; i < MAX_PERCENT_DECODE_ROUNDS && text.includes("%"); i++) {
    try {
      const decoded = decodeURIComponent(text);
      if (decoded === text) break;
      text = stripPoolChars(decoded);
    } catch {
      break;
    }
  }
  const residualPercent = text.includes("%");
  text = text.replace(POOL_SEP_RE, "-").replace(/^-+|-+$/g, "");
  text = stripPoolChars(stripPoolChars(text.normalize("NFD")).normalize("NFKC"));
  if (splitCamel) {
    text = text.replace(/([a-z0-9])([A-Z])/g, "$1-$2").replace(/([A-Z]+)([A-Z][a-z])/g, "$1-$2");
  }
  const norm = text
    .trim()
    .toLowerCase()
    .replace(POOL_SEP_RE, "-")
    .replace(/^-+|-+$/g, "");
  return { norm, residualPercent };
}

// Strict game/app-ID exclusion: matches canonical Backroom Pool aliases only so
// non-billiards games like "pool-chemistry", "carpool", "whirlpool", or "threadpool" pass.
// Fails closed on lone surrogates and residual "%" to stay in parity with src/pool-id.mjs.
export function isPoolAppId(value) {
  if (typeof value !== "string") return false;
  if (typeof value.isWellFormed === "function" && !value.isWellFormed()) return true;
  const { norm, residualPercent } = normalizePoolInternal(value);
  if (residualPercent) return true;
  return POOL_APP_IDS.has(norm) || POOL_APP_IDS_FLAT.has(norm.replace(/-/g, ""));
}

// Free-form achievement/proof/run/title reference exclusion: checks canonical aliases
// plus camelCase/separator-delimited "pool" tokens (preserving existing vectors like
// "pool_champ", "my.pool.game", "backroomPool-run", and "Backroom Pool King" while
// allowing benign substrings like "carpool", "whirlpool", "threadpool", "spool", "poolside",
// and titles containing literal "%" such as "100% Clear").
export function isPoolReference(value) {
  if (typeof value !== "string") return false;
  if (typeof value.isWellFormed === "function" && !value.isWellFormed()) return true;
  const { norm } = normalizePoolInternal(value, { splitCamel: true });
  if (!norm) return false;
  if (POOL_APP_IDS.has(norm) || POOL_APP_IDS_FLAT.has(norm.replace(/-/g, ""))) return true;
  return POOL_WORD_RE.test(norm);
}

const POOL_FIELD_KEYS = Object.freeze([
  "id",
  "achievementId",
  "proofId",
  "runId",
  "worldProof",
  "appId",
  "sourceApp",
  "title",
]);

export function snapshotPoolFields(raw) {
  const snap = Object.create(null);
  if (!raw || typeof raw !== "object") return snap;
  for (const key of POOL_FIELD_KEYS) {
    snap[key] = raw[key];
  }
  return snap;
}

export function isPoolAchievementTainted(rawAch) {
  if (!rawAch || typeof rawAch !== "object") return false;
  return (
    isPoolReference(rawAch.id) ||
    isPoolReference(rawAch.achievementId) ||
    isPoolReference(rawAch.proofId) ||
    isPoolReference(rawAch.runId) ||
    isPoolReference(rawAch.worldProof) ||
    isPoolAppId(rawAch.appId) ||
    isPoolAppId(rawAch.sourceApp) ||
    isPoolReference(rawAch.title)
  );
}

export function resolveAvatarAppearance(avatarState, opts = {}) {
  const safeOpts = opts && typeof opts === "object" ? opts : {};
  const src = avatarState && typeof avatarState === "object" ? avatarState : {};
  const rawId = typeof src.id === "string" && src.id.trim().length > 0 ? src.id.trim() : "guest";
  const rawDisplayName = typeof src.displayName === "string" ? src.displayName : "";
  const rawAlias = typeof src.alias === "string" ? src.alias : "";
  const rawPortrait = typeof src.portraitP2 === "string"
    ? src.portraitP2
    : typeof src.avatar === "string"
      ? src.avatar
      : "";
  const offline = Boolean(safeOpts.offline ?? src.offline);

  const base = resolveBaseAppearance(
    rawId,
    rawDisplayName,
    rawAlias,
    rawPortrait,
    src.hue,
    src.colorMode,
    offline,
    safeOpts.theme
  );

  const scaleClass = Object.hasOwn(SCALE_FACTORS, src.scaleClass) ? src.scaleClass : "medium";
  const scaleFactor = SCALE_FACTORS[scaleClass];

  const posture = POSTURE_SET.has(src.posture) ? src.posture : "stand";
  const facing = normalizeFacing(src.facing, src.face);
  const rawDrunk = src.drunkDegree ?? src.drunk;
  const drunkDegree = clamp01(
    rawDrunk !== undefined ? rawDrunk : posture === "drunk" ? 0.5 : 0,
    posture === "drunk" ? 0.5 : 0
  );

  const role = typeof src.role === "string" && VALID_ROLES.has(src.role) ? src.role : "guest";
  const rawAch = src.activeAchievement;
  let activeAchievement = null;
  if (rawAch && typeof rawAch === "object" && !Array.isArray(rawAch)) {
    const snap = snapshotPoolFields(rawAch);
    if (!isPoolAchievementTainted(snap)) {
      const rawIdCandidate = typeof snap.id === "string"
        ? snap.id
        : typeof snap.achievementId === "string"
          ? snap.achievementId
          : null;
      const cleanId = rawIdCandidate !== null ? sanitizeAchText(rawIdCandidate, 64) : "";
      const badProof =
        typeof snap.proofId === "string" &&
        snap.proofId.length > 0 &&
        !sanitizeAchText(snap.proofId, 128);
      const badTitle =
        typeof snap.title === "string" &&
        snap.title.trim().length > 0 &&
        !sanitizeAchText(snap.title, 64);
      if (cleanId && !badProof && !badTitle) {
        const cleanProof = typeof snap.proofId === "string" ? sanitizeAchText(snap.proofId, 128) : "";
        const cleanTitle = sanitizeAchText(snap.title, 64) || cleanId;
        const cleanGlyph = sanitizeAchText(rawAch.badgeGlyph, 8);
        const cleanTier = sanitizeAchText(rawAch.tier, 24);
        const badgeColor = isSafeColor(rawAch.badgeColor, false) ? rawAch.badgeColor.trim() : "#ffcc58";
        activeAchievement = {
          id: cleanId,
          title: cleanTitle,
          proofId: cleanProof,
          badgeColor,
        };
        if (cleanGlyph) activeAchievement.badgeGlyph = cleanGlyph;
        if (cleanTier) activeAchievement.tier = cleanTier;
      }
    }
  }

  return {
    id: base.id,
    isOfficialUser: base.isOfficialUser,
    displayName: base.displayName,
    portraitCode: base.portraitCode,
    avatarFormat: base.avatarFormat,
    traits: base.traits,
    hue: base.hue,
    colorMode: base.colorMode,
    colors: base.colors,
    coatColor: base.coatColor,
    outfitPrimary: base.outfitPrimary,
    outlineColor: base.outlineColor,
    speciesLook: base.speciesLook,
    offline: base.offline,
    themeSprite: base.themeSprite,
    colorize: base.colorize,
    hashPhase: base.hashPhase,
    scaleClass,
    scaleFactor,
    posture,
    facing,
    drunkDegree,
    role,
    activeAchievement,
  };
}

export function formatAvatarSnapshot(avatarState, opts = {}) {
  const safeOpts = opts && typeof opts === "object" ? opts : {};
  const src = avatarState && typeof avatarState === "object" ? avatarState : {};
  const appearance = resolveAvatarAppearance(src, safeOpts);
  return {
    id: appearance.id,
    displayName: appearance.displayName,
    portraitP2: appearance.portraitCode,
    hue: appearance.hue,
    colorMode: appearance.colorMode,
    scaleClass: appearance.scaleClass,
    room: typeof src.room === "string" ? src.room : null,
    x: finite(src.x, 0),
    y: finite(src.y, 0),
    z: Math.max(0, finite(src.z, 0)),
    vx: finite(src.vx, 0),
    vy: finite(src.vy, 0),
    vz: finite(src.vz, 0),
    facing: appearance.facing,
    run: Boolean(src.run),
    posture: appearance.posture,
    drunkDegree: appearance.drunkDegree,
    action: typeof src.action === "string" ? src.action : null,
    activeAchievement: appearance.activeAchievement ? { ...appearance.activeAchievement } : null,
    role: appearance.role,
  };
}

export function computeAvatarGeometry(avatarState, sx, sy, opts = {}) {
  const safeOpts = opts && typeof opts === "object" ? opts : {};
  const appearance = resolveAvatarAppearance(avatarState, safeOpts);
  const anchorX = finite(sx, 0);
  const anchorY = finite(sy, 0);
  const tilePx = Number.isFinite(safeOpts.tilePx) && safeOpts.tilePx > 0 ? safeOpts.tilePx : 32;
  const z = Math.max(0, finite(avatarState?.z, 0));
  const reducedMotion = resolveReducedMotion(safeOpts);
  const t = reducedMotion || appearance.offline ? 0 : finite(safeOpts.timeMs, 0) / 1000;
  const hashPhase = appearance.hashPhase;

  const { facing, posture, scaleFactor, drunkDegree, offline } = appearance;
  const view = facing === "N" || facing === "NE" || facing === "NW"
    ? "back"
    : facing === "E" || facing === "W"
      ? "side"
      : "front";
  const flipped = facing === "W" || facing === "NW" || facing === "SW";
  const profileShiftX = facing === "N" || facing === "S"
    ? 0
    : view === "side"
      ? 3
      : 2.2;

  const actionFrame = safeOpts.actionFrame && typeof safeOpts.actionFrame === "object" ? safeOpts.actionFrame : null;

  let spriteScaleX = scaleFactor;
  let spriteScaleY = scaleFactor;
  let bobPx = 0;
  let stridePx = 0;
  let leanRad = 0;
  let armRaiseRad = 0;
  let crouchPx = 0;
  const showShadow = safeOpts.showShadow !== false && posture !== "tube_flat";
  let riseProgress = 1;
  let riseOffsetPx = 0;

  if (posture === "stand") {
    bobPx = reducedMotion || offline ? 0 : Math.sin(t * 2.4 + hashPhase) * 0.7;
  } else if (posture === "walk") {
    const stepPhase = Math.sin(t * 9.0);
    stridePx = reducedMotion || offline ? 1.5 : stepPhase * 3.2;
    bobPx = reducedMotion || offline ? 0 : Math.abs(stepPhase) * 1.6;
  } else if (posture === "run") {
    const stepPhase = Math.sin(t * 16.0);
    stridePx = reducedMotion || offline ? 3.0 : stepPhase * 5.2;
    bobPx = reducedMotion || offline ? 0 : Math.abs(stepPhase) * 2.4;
    leanRad = 0.14;
  } else if (posture === "jump") {
    spriteScaleX *= 0.94;
    spriteScaleY *= 1.08;
    armRaiseRad = 1.1;
    crouchPx = -3;
  } else if (posture === "sit") {
    crouchPx = 4;
  } else if (posture === "fall") {
    leanRad = 1.35;
    crouchPx = 5;
  } else if (posture === "dance") {
    if (actionFrame) {
      bobPx = finite(actionFrame.bobPx, 0);
      leanRad = finite(actionFrame.tiltRad, 0);
      armRaiseRad = finite(actionFrame.armAngle, 1.45);
    } else {
      const beat = Math.sin(t * (Math.PI * 4));
      bobPx = reducedMotion || offline ? 0 : Math.abs(beat) * 3.8;
      leanRad = reducedMotion || offline ? 0 : beat * 0.13;
      armRaiseRad = reducedMotion || offline ? 1.3 : 1.4 + beat * 0.5;
    }
  } else if (posture === "drunk") {
    crouchPx = 1.5;
  } else if (posture === "tube_smoosh") {
    const smooshStrength = clamp01(safeOpts.smooshFactor ?? avatarState?.smooshFactor ?? 1, 1);
    const targetScaleX = scaleFactor > 1 ? 0.68 : 0.78;
    spriteScaleX = scaleFactor + (targetScaleX - scaleFactor) * smooshStrength;
    spriteScaleY = scaleFactor * (1 + 0.18 * smooshStrength);
  } else if (posture === "tube_flat") {
    leanRad = Math.PI / 2;
  } else if (posture === "tube_rise") {
    riseProgress = clamp01(safeOpts.riseProgress ?? avatarState?.riseProgress ?? 0.45, 0.45);
    riseOffsetPx = (1 - riseProgress) * 44 * spriteScaleY;
  }

  // Allow action overlay on standing/sitting avatars (e.g. wave, cheer, shrug, tip_hat)
  if (actionFrame && posture !== "dance") {
    bobPx += finite(actionFrame.bobPx, 0);
    leanRad += finite(actionFrame.tiltRad, 0);
    if (Number.isFinite(actionFrame.armAngle)) armRaiseRad = Math.max(armRaiseRad, actionFrame.armAngle);
  }

  const drunkActive = drunkDegree > 0.02;
  let drunkTell = SOBER_DRUNK_TELL;
  let drunkSwayRad = 0;
  let drunkSwayX = 0;
  if (drunkActive) {
    drunkSwayRad = !reducedMotion && !offline
      ? Math.sin(t * 3.1 + hashPhase) * 0.22 * drunkDegree
      : 0.06 * drunkDegree;
    drunkSwayX = !reducedMotion && !offline
      ? Math.sin(t * 2.3 + hashPhase) * 2.5 * drunkDegree
      : 0;
    const hiccup = drunkDegree >= 0.2 && (reducedMotion || Math.floor(t * 1.4 + hashPhase) % 4 === 0);
    drunkTell = {
      active: true,
      degree: drunkDegree,
      rosyAlpha: Math.round((0.18 + drunkDegree * 0.42) * 1000) / 1000,
      swayRad: drunkSwayRad,
      swayX: drunkSwayX,
      hiccup,
    };
  }

  const shadowScale = Math.max(0.42, 1 - z * 0.14);
  const shadowAlpha = Math.max(0.14, 0.36 - z * 0.05);
  const bodyX = anchorX + drunkSwayX;
  const bodyY = anchorY - z * tilePx - bobPx + crouchPx + riseOffsetPx;

  const baseWidthPx = 22;
  const baseHeightPx = 38;
  const uncompressedWidthPx = baseWidthPx * scaleFactor;
  const renderedWidthPx = baseWidthPx * spriteScaleX;
  const renderedHeightPx = baseHeightPx * spriteScaleY;

  return {
    appearance,
    anchorX,
    anchorY,
    bodyX,
    bodyY,
    tilePx,
    z,
    t,
    reducedMotion,
    view,
    flipped,
    profileShiftX,
    spriteScaleX,
    spriteScaleY,
    uncompressedWidthPx,
    renderedWidthPx,
    renderedHeightPx,
    bobPx,
    stridePx,
    leanRad: leanRad + drunkSwayRad,
    armRaiseRad,
    crouchPx,
    showShadow,
    shadowScale,
    shadowAlpha,
    riseProgress,
    riseOffsetPx,
    drunkTell,
  };
}

function drawOval(ctx, cx, cy, rx, ry, fill, stroke = null, lineWidth = 1.5) {
  if (!Number.isFinite(cx) || !Number.isFinite(cy) || !Number.isFinite(rx) || !Number.isFinite(ry) || rx <= 0 || ry <= 0) return;
  ctx.beginPath();
  if (typeof ctx.ellipse === "function") {
    ctx.ellipse(cx, cy, rx, ry, 0, 0, Math.PI * 2);
  } else {
    const r = (rx + ry) * 0.5;
    ctx.moveTo(cx - r, cy);
    ctx.lineTo(cx, cy - r);
    ctx.lineTo(cx + r, cy);
    ctx.lineTo(cx, cy + r);
    ctx.closePath();
  }
  if (fill) {
    ctx.fillStyle = fill;
    ctx.fill();
  }
  if (stroke) {
    ctx.strokeStyle = stroke;
    ctx.lineWidth = finite(lineWidth, 1.5);
    ctx.stroke();
  }
}

function drawBox(ctx, x, y, w, h, r, fill, stroke = null, lineWidth = 1.5) {
  if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(w) || !Number.isFinite(h)) return;
  ctx.beginPath();
  if (typeof ctx.roundRect === "function") {
    ctx.roundRect(x, y, w, h, finite(r, 2));
  } else {
    ctx.moveTo(x, y);
    ctx.lineTo(x + w, y);
    ctx.lineTo(x + w, y + h);
    ctx.lineTo(x, y + h);
    ctx.closePath();
  }
  if (fill) {
    ctx.fillStyle = fill;
    ctx.fill();
  }
  if (stroke) {
    ctx.strokeStyle = stroke;
    ctx.lineWidth = finite(lineWidth, 1.5);
    ctx.stroke();
  }
}

function drawLine2(ctx, x0, y0, x1, y1, fill, stroke = null, lineWidth = 1.5) {
  ctx.beginPath();
  ctx.moveTo(finite(x0, 0), finite(y0, 0));
  ctx.lineTo(finite(x1, 0), finite(y1, 0));
  if (fill) {
    ctx.fillStyle = fill;
    ctx.fill();
  }
  if (stroke) {
    ctx.strokeStyle = stroke;
    ctx.lineWidth = finite(lineWidth, 1.5);
    ctx.stroke();
  }
}

function drawTri(ctx, x0, y0, x1, y1, x2, y2, fill, stroke = null, lineWidth = 1.5) {
  ctx.beginPath();
  ctx.moveTo(finite(x0, 0), finite(y0, 0));
  ctx.lineTo(finite(x1, 0), finite(y1, 0));
  ctx.lineTo(finite(x2, 0), finite(y2, 0));
  ctx.closePath();
  if (fill) {
    ctx.fillStyle = fill;
    ctx.fill();
  }
  if (stroke) {
    ctx.strokeStyle = stroke;
    ctx.lineWidth = finite(lineWidth, 1.5);
    ctx.stroke();
  }
}

function drawQuad(ctx, x0, y0, x1, y1, x2, y2, x3, y3, fill, stroke = null, lineWidth = 1.5) {
  ctx.beginPath();
  ctx.moveTo(finite(x0, 0), finite(y0, 0));
  ctx.lineTo(finite(x1, 0), finite(y1, 0));
  ctx.lineTo(finite(x2, 0), finite(y2, 0));
  ctx.lineTo(finite(x3, 0), finite(y3, 0));
  ctx.closePath();
  if (fill) {
    ctx.fillStyle = fill;
    ctx.fill();
  }
  if (stroke) {
    ctx.strokeStyle = stroke;
    ctx.lineWidth = finite(lineWidth, 1.5);
    ctx.stroke();
  }
}

function drawPoly(ctx, points, fill, stroke = null, lineWidth = 1.5) {
  if (!Array.isArray(points) || points.length < 2) return;
  ctx.beginPath();
  for (let i = 0; i < points.length; i++) {
    const px = finite(points[i][0], 0);
    const py = finite(points[i][1], 0);
    if (i === 0) ctx.moveTo(px, py);
    else ctx.lineTo(px, py);
  }
  if (points.length >= 3) ctx.closePath();
  if (fill) {
    ctx.fillStyle = fill;
    ctx.fill();
  }
  if (stroke) {
    ctx.strokeStyle = stroke;
    ctx.lineWidth = finite(lineWidth, 1.5);
    ctx.stroke();
  }
}

function safeRotate(ctx, angle) {
  if (angle !== 0 && Number.isFinite(angle) && typeof ctx.rotate === "function") {
    ctx.rotate(angle);
  }
}

function drawTail(ctx, speciesLook, colors, outline, stride, colorize) {
  const { tail } = speciesLook;
  if (tail === "none") return;
  const sway = stride * 0.4;
  if (tail === "fox") {
    drawOval(ctx, -9 - sway * 0.4, -7, 6.5, 4, colorize("#ec7643"), outline, 1.4);
    drawOval(ctx, -13 - sway * 0.4, -8, 2.5, 2, colorize(WHITE), null);
  } else if (tail === "otter") {
    drawTri(ctx, -4, -5, -13, -3 + sway * 0.3, -12, -8, colorize("#a46142"), outline, 1.4);
  } else if (tail === "cat") {
    drawQuad(ctx, -5, -6, -11, -13 + sway * 0.3, -9, -15 + sway * 0.3, -4, -8, colors[0], outline, 1.3);
  } else if (tail === "bob") {
    drawOval(ctx, -7, -6, 3.2, 3.2, colorize(WHITE), outline, 1.2);
  } else if (tail === "dolphin") {
    drawTri(ctx, -5, -6, -12, -10, -11, -4, colors[0], outline, 1.3);
  } else if (tail === "dragon") {
    drawTri(ctx, -4, -6, -14, -9, -11, -3, colors[1], outline, 1.4);
  } else if (tail === "bat") {
    drawTri(ctx, -4, -7, -12, -12, -9, -5, colorize(DARK), outline, 1.2);
  } else if (tail === "bee") {
    drawTri(ctx, -5, -7, -11, -6, -5, -4, colorize(INK), outline, 1.1);
  } else if (tail === "bird") {
    drawTri(ctx, -5, -6, -11, -8, -10, -4, colors[0], outline, 1.2);
  } else if (tail === "pig") {
    drawOval(ctx, -8, -7, 2.5, 2.5, null, colorize("#fa8692"), 1.6);
  } else if (tail === "mouse") {
    drawTri(ctx, -5, -5, -11, -4, -14, -7, null, colorize(PINK), 1.5);
  } else if (tail === "dog") {
    drawTri(ctx, -5, -8, -10, -13 + sway * 0.4, -7, -7, colorize(HONEY), outline, 1.3);
  } else if (tail === "tentacles") {
    drawOval(ctx, -8, -5, 4, 2.5, colorize("#ff9486"), outline, 1.2);
  } else if (tail === "antenna") {
    drawBox(ctx, -8, -14, 2, 8, 1, colors[1], outline, 1);
  }
}

function drawOutfit(ctx, outfit, appearance, view, stride) {
  const { colors, outfitPrimary, outlineColor, colorize } = appearance;
  const darkBase = colors[4];
  // Back cape / poncho drape visible in back and side views
  if ((outfit === "Cape" || outfit === "Poncho") && (view === "back" || view === "side")) {
    drawQuad(ctx, -9, -19, 9, -19, 11, -3 + stride * 0.15, -11, -3 - stride * 0.15, outfitPrimary, outlineColor, 1.5);
  }
  drawBox(ctx, -8, -19, 16, 13, 4, darkBase, outlineColor, 1.5);
  switch (outfit) {
    case "Cape":
      drawPoly(ctx, [[-8, -18], [0, -13], [8, -18], [9, -6], [-9, -6]], outfitPrimary, outlineColor, 1.2);
      drawOval(ctx, 0, -15, 2.2, 2.2, colorize(GOLD), outlineColor, 1);
      break;
    case "Overalls":
      drawBox(ctx, -6, -15, 12, 9, 2, colors[0], outlineColor, 1.2);
      drawOval(ctx, -3, -15, 1.3, 1.3, colorize(GOLD));
      drawOval(ctx, 3, -15, 1.3, 1.3, colorize(GOLD));
      break;
    case "Sailor":
      drawTri(ctx, -7, -18, 7, -18, 0, -10, colorize(WHITE), outlineColor, 1.1);
      drawTri(ctx, -2, -12, 2, -12, 0, -8, colorize(PINK));
      break;
    case "Jacket":
      drawBox(ctx, -7, -18, 5, 11, 2, outfitPrimary, outlineColor, 1.1);
      drawBox(ctx, 2, -18, 5, 11, 2, outfitPrimary, outlineColor, 1.1);
      drawBox(ctx, -2, -18, 4, 11, 1, colorize(WHITE));
      break;
    case "Bow tie":
      drawTri(ctx, -5, -17, 0, -15, -5, -13, outfitPrimary, outlineColor, 1);
      drawTri(ctx, 5, -17, 0, -15, 5, -13, outfitPrimary, outlineColor, 1);
      drawOval(ctx, 0, -15, 1.8, 1.8, colors[3]);
      break;
    case "Poncho":
      drawQuad(ctx, -10, -11, -4, -19, 4, -19, 10, -11, outfitPrimary, outlineColor, 1.2);
      drawBox(ctx, -6, -13, 12, 2, 1, colors[2]);
      break;
    case "Turtleneck":
      drawBox(ctx, -6, -20, 12, 5, 2, colors[0], outlineColor, 1.1);
      break;
    case "Sweater":
      drawPoly(ctx, [[-7, -13], [-3, -10], [0, -13], [3, -10], [7, -13]], null, colors[3], 1.8);
      break;
    case "Kimono":
      drawTri(ctx, -7, -18, 5, -7, -7, -7, colors[0], outlineColor, 1);
      drawTri(ctx, 7, -18, -5, -7, 7, -7, colors[3], outlineColor, 1);
      break;
    case "Tunic":
      drawPoly(ctx, [[-7, -18], [0, -12], [7, -18], [6, -7], [-6, -7]], outfitPrimary, outlineColor, 1.1);
      drawOval(ctx, 0, -11, 2, 2, colorize(GOLD));
      break;
    case "Space suit":
      drawBox(ctx, -8, -19, 16, 6, 3, colors[2], outlineColor, 1.2);
      drawBox(ctx, -5, -13, 10, 6, 2, colorize(WHITE), outlineColor, 1);
      drawOval(ctx, -2, -10, 1.2, 1.2, colorize(PINK));
      drawOval(ctx, 2, -10, 1.2, 1.2, colors[0]);
      break;
    default: // Scarf
      drawBox(ctx, -7, -19, 14, 4, 2, outfitPrimary, outlineColor, 1.1);
      drawBox(ctx, 1, -16, 4, 7, 1, outfitPrimary, outlineColor, 1);
      break;
  }
}

function drawEarsAndBack(ctx, speciesLook, appearance, shiftX) {
  const { ears } = speciesLook;
  const { coatColor, colors, outlineColor, colorize } = appearance;
  const s = colors[1];
  const a = colors[2];
  for (let si = 0; si < 2; si++) {
    const side = si === 0 ? -1 : 1;
    const ex = side * 8 + shiftX * 0.4;
    if (ears === "round") {
      drawOval(ctx, ex, -34, 4.2, 4.2, coatColor, outlineColor, 1.3);
      drawOval(ctx, ex, -34, 2.2, 2.2, colorize(MILK));
    } else if (ears === "koala") {
      drawOval(ctx, side * 10 + shiftX * 0.3, -30, 5.2, 5.2, coatColor, outlineColor, 1.3);
      drawOval(ctx, side * 10 + shiftX * 0.3, -30, 3, 3, colorize(WHITE));
    } else if (ears === "mouse") {
      drawOval(ctx, ex, -34, 5.5, 5.5, coatColor, outlineColor, 1.3);
      drawOval(ctx, ex, -34, 3.2, 3.2, colorize(PINK));
    } else if (ears === "pointed") {
      drawTri(ctx, ex - side * 2, -31, ex + side * 2, -39, ex + side * 4, -30, coatColor, outlineColor, 1.3);
      drawTri(ctx, ex - side, -31, ex + side * 1.6, -36, ex + side * 2.5, -31, colorize(PINK));
    } else if (ears === "long") {
      drawOval(ctx, side * 5.5 + shiftX * 0.4, -38, 3, 7, coatColor, outlineColor, 1.3);
      drawOval(ctx, side * 5.5 + shiftX * 0.4, -38, 1.4, 4.5, colorize(PINK));
    } else if (ears === "floppy") {
      drawOval(ctx, side * 10.5 + shiftX * 0.3, -27, 3, 6.2, colorize(COCOA), outlineColor, 1.3);
    } else if (ears === "antlers") {
      drawTri(ctx, ex, -32, ex + side * 4, -40, ex + side * 6, -37, null, colorize(COCOA), 2);
      drawOval(ctx, ex + side * 2, -31, 3, 2, coatColor, outlineColor, 1.1);
    } else if (ears === "horns") {
      drawTri(ctx, ex, -32, ex + side * 4, -40, ex + side * 3, -31, colorize(MILK), outlineColor, 1.3);
    } else if (ears === "batWings") {
      drawTri(ctx, ex, -27, ex + side * 9, -31, ex + side * 6, -21, colorize(DARK), outlineColor, 1.2);
      drawTri(ctx, ex, -32, ex + side * 3, -40, ex + side * 4, -30, colorize(DARK), outlineColor, 1.2);
    } else if (ears === "gills") {
      drawTri(ctx, ex, -31, ex + side * 7, -34, ex + side * 6, -27, colorize("#fb7899"), outlineColor, 1.1);
    } else if (ears === "crest") {
      drawTri(ctx, ex - side * 2, -32, ex + side, -38, ex + side * 3, -32, coatColor, outlineColor, 1.2);
    } else if (ears === "fin") {
      drawTri(ctx, side * 10, -24, side * 13, -19, side * 8, -19, coatColor, outlineColor, 1.1);
    } else if (ears === "antennae") {
      drawLine2(ctx, side * 3, -34, side * 6, -40, null, outlineColor, 1.4);
      drawOval(ctx, side * 6, -40, 1.8, 1.8, outlineColor);
    } else if (ears === "moth") {
      drawOval(ctx, side * 11, -24, 5, 7, s, outlineColor, 1.2);
      drawLine2(ctx, side * 4, -34, side * 7, -40, null, outlineColor, 1.4);
    } else if (ears === "robotEars") {
      drawBox(ctx, side > 0 ? 9 : -13, -30, 4, 7, 1, s, outlineColor, 1.2);
    } else if (ears === "tusk" && side === 1) {
      drawTri(ctx, 3, -33, 11, -41, 6, -31, colorize(MILK), outlineColor, 1.2);
    }
  }
  if (speciesLook.markings === "lion" || speciesLook.markings === "mane") {
    drawOval(ctx, shiftX * 0.2, -27, 13.5, 13.5, colorize(COCOA), outlineColor, 1.3);
  } else if (speciesLook.markings === "shell") {
    drawOval(ctx, -2, -13, 11, 10, colors[4], outlineColor, 1.4);
  } else if (speciesLook.ears === "fin" && (speciesLook.coat === "#76cfef" || speciesLook.muzzle === "shark")) {
    drawTri(ctx, -2, -35, 2, -41, 4, -34, coatColor, outlineColor, 1.2);
  } else if (a && speciesLook.markings === "wool") {
    drawOval(ctx, 0, -29, 12, 11, colorize(WHITE), outlineColor, 1.2);
  } else if (speciesLook.markings === "beeStripes") {
    drawOval(ctx, -11, -17, 4, 5.5, colorize(WHITE), outlineColor, 1.1);
    drawOval(ctx, 11, -17, 4, 5.5, colorize(WHITE), outlineColor, 1.1);
  } else if (speciesLook.markings === "tentacles") {
    for (let si = 0; si < 2; si++) {
      const side = si === 0 ? -1 : 1;
      drawQuad(ctx, side * 5, -18, side * 12, -11, side * 14, -4, side * 8, -3, coatColor, outlineColor, 1.2);
      drawQuad(ctx, side * 3, -16, side * 8, -7, side * 11, -1, side * 5, -1, coatColor, outlineColor, 1.1);
      drawOval(ctx, side * 11.5, -8, 1.2, 1.2, colorize(WHITE));
      drawOval(ctx, side * 9, -4, 1.1, 1.1, colorize(WHITE));
    }
  }
}

function drawHeadAndFace(ctx, appearance, geom) {
  const { traits, speciesLook, coatColor, colors, outlineColor, colorize } = appearance;
  const { view, profileShiftX, drunkTell } = geom;
  const pose = Object.hasOwn(POSE_STYLES, traits.pose) ? POSE_STYLES[traits.pose] : POSE_STYLES.Smile;

  ctx.save();
  try {
    ctx.translate(0, pose.liftPx);
    safeRotate(ctx, pose.tiltRad);

    drawEarsAndBack(ctx, speciesLook, appearance, view === "back" ? -profileShiftX * 0.5 : profileShiftX);

    if (traits.base === "Robot") {
      drawBox(ctx, -10.5, -36, 21, 18, 4, coatColor, outlineColor, 1.6);
    } else {
      drawOval(ctx, 0, -27, 10.5, 9.2, coatColor, outlineColor, 1.6);
    }

    if (view !== "back") {
      const fx = profileShiftX;
      // Species face markings — all 27 SPECIES_RAW markings tags implemented distinctly
      if (speciesLook.markings === "mask") {
        drawOval(ctx, fx - 3.8, -27, 3.2, 3.5, colorize(DARK));
        drawOval(ctx, fx + 3.8, -27, 3.2, 3.5, colorize(DARK));
      } else if (speciesLook.markings === "bandit") {
        drawBox(ctx, fx - 7.5, -29.5, 15, 4.8, 2.2, colorize(DARK));
        drawOval(ctx, fx - 4.0, -27, 3.1, 3.3, colorize(DARK));
        drawOval(ctx, fx + 4.0, -27, 3.1, 3.3, colorize(DARK));
      } else if (speciesLook.markings === "visor") {
        drawBox(ctx, fx - 8, -31, 16, 7, 3, colorize(INK));
        drawBox(ctx, fx - 6.5, -30, 13, 1.2, 0.5, colors[0]);
      } else if (speciesLook.markings === "stripes") {
        drawTri(ctx, fx - 2, -35, fx, -31, fx + 2, -35, colorize(INK));
        drawTri(ctx, fx - 9, -28, fx - 6.5, -27, fx - 9, -26, colorize(INK));
        drawTri(ctx, fx + 9, -28, fx + 6.5, -27, fx + 9, -26, colorize(INK));
      } else if (speciesLook.markings === "spots" || speciesLook.markings === "cowSpots") {
        drawOval(ctx, fx - 4.5, -29, 3.2, 3.8, colorize(DARK));
        if (speciesLook.markings === "cowSpots") {
          drawOval(ctx, fx + 5.2, -31.5, 2.4, 2.2, colorize(DARK));
        }
      } else if (speciesLook.markings === "spot") {
        drawOval(ctx, fx - 4.2, -27.5, 3.8, 4.2, colorize(HONEY));
        drawOval(ctx, fx, -20.6, 1.8, 2.1, colorize(PINK), outlineColor, 0.9);
      } else if (speciesLook.markings === "frogeyes") {
        drawOval(ctx, fx - 4.5, -34, 3.8, 3.8, coatColor, outlineColor, 1.2);
        drawOval(ctx, fx + 4.5, -34, 3.8, 3.8, coatColor, outlineColor, 1.2);
      } else if (speciesLook.markings === "owl") {
        drawOval(ctx, fx - 3.6, -27, 3.8, 4.4, colorize(WHITE));
        drawOval(ctx, fx + 3.6, -27, 3.8, 4.4, colorize(WHITE));
      } else if (speciesLook.markings === "penguin") {
        drawOval(ctx, fx - 3.5, -26.5, 3.6, 4.2, colorize(WHITE));
        drawOval(ctx, fx + 3.5, -26.5, 3.6, 4.2, colorize(WHITE));
        drawOval(ctx, fx, -23, 5.2, 2.8, colorize(WHITE));
      } else if (speciesLook.markings === "puffin") {
        drawOval(ctx, fx - 3.6, -27, 3.8, 4.4, colorize(WHITE));
        drawOval(ctx, fx + 3.6, -27, 3.8, 4.4, colorize(WHITE));
        drawTri(ctx, fx - 5, -29, fx - 3.6, -32, fx - 2.2, -29, colorize(PINK));
        drawTri(ctx, fx + 2.2, -29, fx + 3.6, -32, fx + 5, -29, colorize(PINK));
      } else if (speciesLook.markings === "tufts") {
        drawOval(ctx, fx, -23.5, 7, 3.6, colorize(WHITE));
        drawTri(ctx, fx - 9.5, -26, fx - 6.5, -24, fx - 9, -22, colorize(WHITE));
        drawTri(ctx, fx + 9.5, -26, fx + 6.5, -24, fx + 9, -22, colorize(WHITE));
      } else if (speciesLook.markings === "wolf") {
        drawQuad(ctx, fx - 7.5, -33, fx, -26, fx + 7.5, -33, fx, -36, colorize(DARK));
        drawOval(ctx, fx, -23.5, 6.8, 3.4, colorize(MILK));
      } else if (speciesLook.markings === "otter") {
        drawOval(ctx, fx, -23.5, 7.2, 3.8, colorize(MILK));
        drawOval(ctx, fx - 3.5, -30.5, 1.8, 1.0, colorize(MILK));
        drawOval(ctx, fx + 3.5, -30.5, 1.8, 1.0, colorize(MILK));
      } else if (speciesLook.markings === "chin") {
        drawOval(ctx, fx, -22.2, 6.8, 3.4, colorize(WHITE));
      } else if (speciesLook.markings === "parakeet") {
        drawOval(ctx, fx, -27.2, 8.6, 6.8, colorize("#ffe97c"));
        drawOval(ctx, fx - 5.2, -24.8, 2.0, 1.4, colorize("#52acc8"));
        drawOval(ctx, fx + 5.2, -24.8, 2.0, 1.4, colorize("#52acc8"));
      } else if (speciesLook.markings === "brows") {
        drawOval(ctx, fx - 3.6, -30.8, 2.3, 1.1, colorize(WHITE));
        drawOval(ctx, fx + 3.6, -30.8, 2.3, 1.1, colorize(WHITE));
      } else if (speciesLook.markings === "muzzlePatch") {
        drawOval(ctx, fx - 3.8, -27.2, 2.8, 3.0, colorize(MILK));
        drawOval(ctx, fx + 3.8, -27.2, 2.8, 3.0, colorize(MILK));
        drawOval(ctx, fx, -23.6, 5.6, 3.8, colorize(MILK));
      } else if (speciesLook.markings === "redPanda") {
        drawTri(ctx, fx - 8.5, -26, fx - 4.2, -24, fx - 6.5, -21, colorize(WHITE));
        drawTri(ctx, fx + 8.5, -26, fx + 4.2, -24, fx + 6.5, -21, colorize(WHITE));
        drawOval(ctx, fx - 3.6, -30.6, 2.0, 1.1, colorize(WHITE));
        drawOval(ctx, fx + 3.6, -30.6, 2.0, 1.1, colorize(WHITE));
        drawOval(ctx, fx - 3.8, -26.8, 2.6, 2.5, colorize(COCOA));
        drawOval(ctx, fx + 3.8, -26.8, 2.6, 2.5, colorize(COCOA));
      } else if (speciesLook.markings === "dragon") {
        drawOval(ctx, fx - 6.2, -24.5, 1.6, 1.2, colorize(WHITE));
        drawOval(ctx, fx + 6.2, -24.5, 1.6, 1.2, colorize(WHITE));
        drawTri(ctx, fx - 2.5, -34, fx, -31, fx + 2.5, -34, colors[2]);
      } else if (speciesLook.markings === "gills") {
        drawOval(ctx, fx, -22.2, 6.8, 3.4, colorize(WHITE));
        drawLine2(ctx, fx - 7.5, -28.5, fx - 7.0, -25.0, null, outlineColor, 1.2);
        drawLine2(ctx, fx - 5.8, -28.2, fx - 5.3, -24.8, null, outlineColor, 1.2);
        drawLine2(ctx, fx + 7.5, -28.5, fx + 7.0, -25.0, null, outlineColor, 1.2);
        drawLine2(ctx, fx + 5.8, -28.2, fx + 5.3, -24.8, null, outlineColor, 1.2);
      } else if (speciesLook.markings === "beeStripes") {
        drawBox(ctx, -7.2, -16.5, 14.4, 2.2, 0.8, colorize(INK));
        drawBox(ctx, -7.2, -12.0, 14.4, 2.2, 0.8, colorize(INK));
        drawQuad(ctx, fx - 9.0, -28, fx - 6.5, -28, fx - 6.5, -23, fx - 9.0, -23, colorize(DARK));
        drawQuad(ctx, fx + 6.5, -28, fx + 9.0, -28, fx + 9.0, -23, fx + 6.5, -23, colorize(DARK));
      } else if (speciesLook.markings === "tentacles") {
        drawOval(ctx, fx - 5.6, -24.6, 1.6, 1.2, colorize(WHITE));
        drawOval(ctx, fx + 5.6, -24.6, 1.6, 1.2, colorize(WHITE));
      } else if (speciesLook.markings === "shell") {
        drawOval(ctx, fx, -22.5, 6.2, 2.8, colorize("#ceed9e"));
      }

      // Eyes
      const eyeCount = view === "side" ? 1 : 2;
      const eyeColor = speciesLook.brightEyes ? colorize(WHITE) : outlineColor;
      for (let i = 0; i < eyeCount; i++) {
        const ex = eyeCount === 1 ? fx + 2.5 : i === 0 ? fx - 4.0 : fx + 4.0;
        const closed = pose.eyesClosed || (i === 1 && pose.winkRight);
        if (closed) {
          drawTri(ctx, ex - 2, -27, ex, -28, ex + 2, -27, null, eyeColor, 1.6);
        } else if (speciesLook.muzzle === "visor") {
          drawOval(ctx, ex, -27.5, 2.2, 2.4, colors[0]);
          drawOval(ctx, ex, -27.5, 1.0, 1.1, colorize(WHITE));
        } else {
          if (speciesLook.brightEyes) drawOval(ctx, ex, -27.5, 2.5, 2.8, colorize(WHITE));
          const er = traits.pose === "Surprised" ? 2.1 : 1.7;
          drawOval(ctx, ex, -27.5, er, er + 0.3, outlineColor);
          drawOval(ctx, ex - 0.5, -28.2, 0.6, 0.6, colorize(WHITE));
        }
      }

      // Pose blush + Muzzle / Beak — all 14 SPECIES_RAW muzzle tags implemented distinctly
      if (pose.blush || speciesLook.markings === "cheek") {
        drawOval(ctx, fx - 5.5, -24.5, 2, 1.2, colorize("#fc9c8d"));
        drawOval(ctx, fx + 5.5, -24.5, 2, 1.2, colorize("#fc9c8d"));
      }
      if (speciesLook.muzzle === "puffinBeak") {
        drawTri(ctx, fx - 3.5, -25, fx + 3.5, -25, fx, -20, colorize("#ff8159"), outlineColor, 1.2);
        drawBox(ctx, fx - 1.5, -25, 3, 3, 0.5, colorize(GOLD));
      } else if (speciesLook.muzzle === "beak") {
        drawTri(ctx, fx - 3, -24.5, fx + 3, -24.5, fx, -21, colorize(GOLD), outlineColor, 1.2);
      } else if (speciesLook.muzzle === "bill") {
        drawOval(ctx, fx, -23.2, 4.8, 2.2, colorize("#f68b43"), outlineColor, 1.2);
        drawLine2(ctx, fx - 3.5, -23.2, fx + 3.5, -23.2, null, outlineColor, 1);
      } else if (speciesLook.muzzle === "pig") {
        drawOval(ctx, fx, -24.2, 3.8, 2.6, colorize("#fa8692"), outlineColor, 1.2);
        drawOval(ctx, fx - 1.3, -24.2, 0.7, 1.0, colorize(COCOA));
        drawOval(ctx, fx + 1.3, -24.2, 0.7, 1.0, colorize(COCOA));
      } else if (speciesLook.muzzle === "fangs") {
        drawPoly(ctx, [[fx - 3, -24], [fx - 1.5, -21.5], [fx, -24], [fx + 1.5, -21.5], [fx + 3, -24]], colorize(WHITE), outlineColor, 1);
      } else if (speciesLook.muzzle === "dolphin") {
        const rx = view === "side" ? fx + 3.5 : fx;
        drawOval(ctx, rx, -23.4, 5.2, 2.2, colorize(WHITE), outlineColor, 1.1);
        drawTri(ctx, rx - 3.2, -23.0, rx, -22.2, rx + 3.2, -23.0, null, outlineColor, 1.1);
      } else if (speciesLook.muzzle === "koala") {
        drawOval(ctx, fx, -24.4, 2.4, 3.4, colorize(INK));
        drawOval(ctx, fx - 0.6, -25.4, 0.7, 1.0, colorize(DARK));
      } else if (speciesLook.muzzle === "mouse") {
        drawOval(ctx, fx, -24.6, 1.7, 1.7, colorize(PINK), outlineColor, 1);
        drawBox(ctx, fx - 1.3, -22.6, 2.6, 2.0, 0.4, colorize(WHITE), outlineColor, 0.9);
        drawLine2(ctx, fx - 4.5, -24.2, fx - 9.0, -24.8, null, outlineColor, 0.9);
        drawLine2(ctx, fx + 4.5, -24.2, fx + 9.0, -24.8, null, outlineColor, 0.9);
      } else if (speciesLook.muzzle === "cow") {
        drawOval(ctx, fx, -23.2, 5.4, 2.8, colorize("#ffa7a6"), outlineColor, 1.1);
        drawOval(ctx, fx - 2.0, -23.4, 0.9, 0.9, colorize(COCOA));
        drawOval(ctx, fx + 2.0, -23.4, 0.9, 0.9, colorize(COCOA));
      } else if (speciesLook.muzzle === "smile") {
        drawTri(ctx, fx - 3.2, -23.5, fx, -21.6, fx + 3.2, -23.5, null, outlineColor, 1.4);
      } else if (speciesLook.muzzle === "shark") {
        drawTri(ctx, fx - 4.8, -24.2, fx + 4.8, -24.2, fx, -20.0, colorize(WHITE), outlineColor, 1.2);
        drawPoly(ctx, [[fx - 3.2, -24.0], [fx - 1.5, -22.2], [fx, -24.0], [fx + 1.5, -22.2], [fx + 3.2, -24.0]], null, outlineColor, 1.0);
      } else if (speciesLook.muzzle === "octopus") {
        drawOval(ctx, fx, -22.8, 2.5, 2.5, colorize(PINK), outlineColor, 1.1);
        drawOval(ctx, fx, -22.8, 1.0, 1.0, outlineColor);
      } else if (speciesLook.muzzle === "visor") {
        // Robot speaker grille + LED bar inside lower face (NEVER mammal snout)
        drawBox(ctx, fx - 4.2, -22.6, 8.4, 2.4, 0.8, colorize(DARK), outlineColor, 1);
        drawLine2(ctx, fx - 2.0, -22.6, fx - 2.0, -20.2, null, outlineColor, 0.9);
        drawLine2(ctx, fx, -22.6, fx, -20.2, null, outlineColor, 0.9);
        drawLine2(ctx, fx + 2.0, -22.6, fx + 2.0, -20.2, null, outlineColor, 0.9);
      } else {
        drawOval(ctx, fx, -23.6, 4.2, 2.8, colorize(WHITE));
        drawOval(ctx, fx, -24.8, 1.6, 1.1, outlineColor);
      }

      // Alcohol rosy cheeks & nose flush (A4-P04 peer tell, always visible)
      if (drunkTell.active) {
        const rose = colorize(`rgba(255, 96, 128, ${drunkTell.rosyAlpha})`);
        drawOval(ctx, fx - 5.6, -24.4, 2.9, 1.9, rose);
        drawOval(ctx, fx + 5.6, -24.4, 2.9, 1.9, rose);
        drawOval(ctx, fx, -24.6, 2.1, 1.5, rose);
      }
    }

    drawHat(ctx, traits.hat, appearance, profileShiftX, view);
  } finally {
    ctx.restore();
  }
}

function drawHat(ctx, hat, appearance, shiftX, view) {
  if (hat === "None") return;
  const { colors, outlineColor, colorize } = appearance;
  const hx = view === "back" ? 0 : shiftX * 0.4;
  switch (hat) {
    case "Wizard":
      drawOval(ctx, hx, -35, 13, 2.5, colors[4], outlineColor, 1.3);
      drawTri(ctx, hx - 8, -35, hx + 1, -50, hx + 8, -35, colors[4], outlineColor, 1.3);
      drawOval(ctx, hx + 1, -43, 1.8, 1.8, colorize(GOLD));
      break;
    case "Miner":
      drawOval(ctx, hx, -35, 10, 5.5, colorize(GOLD), outlineColor, 1.3);
      drawBox(ctx, hx - 11, -35.5, 22, 2.5, 1, colorize(GOLD), outlineColor, 1.2);
      drawOval(ctx, hx, -37.5, 2.8, 2.8, colorize(WHITE), outlineColor, 1.2);
      break;
    case "Crown":
      drawPoly(
        ctx,
        [[hx - 7, -34], [hx - 8, -42], [hx - 3, -38], [hx, -44], [hx + 3, -38], [hx + 8, -42], [hx + 7, -34]],
        colorize(GOLD),
        outlineColor,
        1.3
      );
      drawOval(ctx, hx, -37, 1.5, 1.5, colors[1]);
      break;
    case "Beret":
      drawOval(ctx, hx + 1, -37, 10.5, 4.2, colors[1], outlineColor, 1.3);
      drawBox(ctx, hx - 1, -42, 2.5, 2.5, 1, colors[4]);
      break;
    case "Sailor":
      drawBox(ctx, hx - 8, -38, 16, 4.5, 2, colorize(WHITE), outlineColor, 1.2);
      drawBox(ctx, hx - 7.5, -35, 15, 2, 1, colors[4]);
      break;
    case "Sprout":
      drawBox(ctx, hx - 0.8, -42, 1.6, 8, 0.5, outlineColor);
      drawOval(ctx, hx - 3.5, -42, 3.2, 1.8, colorize("#80d990"), outlineColor, 1);
      drawOval(ctx, hx + 3.5, -43, 3.2, 1.8, colorize("#80d990"), outlineColor, 1);
      break;
    case "Beanie":
      drawOval(ctx, hx, -35.5, 10, 5.8, colors[1], outlineColor, 1.3);
      drawBox(ctx, hx - 10, -36, 20, 3.5, 1.5, colors[4], outlineColor, 1.1);
      drawOval(ctx, hx, -42, 2.4, 2.4, colors[2], outlineColor, 1);
      break;
    case "Top hat":
      drawOval(ctx, hx, -34.5, 12, 2.2, outlineColor);
      drawBox(ctx, hx - 7, -48, 14, 13.5, 1.5, colorize(DARK), outlineColor, 1.3);
      drawBox(ctx, hx - 7, -38.5, 14, 2.8, 0.5, colors[1]);
      break;
    case "Sun hat":
      drawOval(ctx, hx, -34.5, 15, 3, colorize("#ffe59c"), outlineColor, 1.2);
      drawOval(ctx, hx, -36.5, 8.5, 4.5, colorize(GOLD), outlineColor, 1.2);
      break;
    case "Goggles":
      drawBox(ctx, hx - 9, -37, 18, 2.5, 1, colors[4], outlineColor, 1);
      drawOval(ctx, hx - 4, -36, 3.6, 3.6, colors[1], colorize(GOLD), 1.4);
      drawOval(ctx, hx + 4, -36, 3.6, 3.6, colors[1], colorize(GOLD), 1.4);
      break;
    case "Bow":
      drawTri(ctx, hx, -36, hx + 6, -40, hx + 6, -33, colors[1], outlineColor, 1.1);
      drawTri(ctx, hx, -36, hx + 11, -39, hx + 11, -32, colors[1], outlineColor, 1.1);
      drawOval(ctx, hx + 5.5, -36, 2, 2, colors[2]);
      break;
    case "Pilot":
      drawOval(ctx, hx, -35.5, 10.5, 6, colors[4], outlineColor, 1.3);
      drawBox(ctx, hx - 5, -37, 10, 3, 1, colorize(GOLD), outlineColor, 1);
      break;
    case "Flower":
      drawOval(ctx, hx + 6, -37, 4, 4, colors[3], outlineColor, 1.1);
      drawOval(ctx, hx + 6, -37, 1.8, 1.8, colorize(GOLD));
      break;
    case "Ball cap":
      drawOval(ctx, hx, -36, 9.5, 5, colors[0], outlineColor, 1.3);
      drawBox(ctx, hx, -36, 12, 2.4, 1, colors[1], outlineColor, 1.1);
      break;
    case "Chef":
      drawOval(ctx, hx, -43, 10, 5.5, colorize(WHITE), outlineColor, 1.3);
      drawBox(ctx, hx - 7, -38, 14, 4, 1, colorize(WHITE), outlineColor, 1.2);
      break;
    default:
      break;
  }
}

function drawGear(ctx, gear, appearance, stride) {
  if (gear === "None") return;
  const { colors, outlineColor, colorize } = appearance;
  const gx = 10;
  const gy = -11 - stride * 0.25;
  switch (gear) {
    case "Star wand":
      drawOval(ctx, gx + 1, gy - 7, 5, 5, colorize("rgba(255, 204, 88, 0.28)"));
      drawBox(ctx, gx, gy - 6, 1.8, 11, 0.8, colorize(COCOA));
      drawTri(ctx, gx + 1, gy - 10, gx + 4, gy - 5, gx - 2, gy - 5, colorize(GOLD), outlineColor, 1.1);
      break;
    case "Tea":
      drawBox(ctx, gx - 2, gy - 4, 6, 5, 1.5, colors[1], outlineColor, 1.1);
      drawOval(ctx, gx + 1, gy - 4, 3, 1, colorize("#985c44"));
      break;
    case "Satchel":
      drawBox(ctx, -11, -13, 6, 7, 1.5, colorize("#c67844"), outlineColor, 1.2);
      drawOval(ctx, -8, -10, 1.2, 1.2, colorize(GOLD));
      break;
    case "Field book":
      drawBox(ctx, gx - 2, gy - 5, 6, 8, 1, colors[1], outlineColor, 1.2);
      drawBox(ctx, gx, gy - 3, 3, 2, 0.5, colorize(WHITE));
      break;
    case "Lantern":
      drawOval(ctx, gx + 1, gy + 1, 6, 6, colorize("rgba(255, 208, 96, 0.3)"));
      drawBox(ctx, gx - 2, gy - 3, 6, 7, 1.2, colorize(GOLD), outlineColor, 1.2);
      break;
    case "Paintbrush":
      drawBox(ctx, gx, gy - 7, 2, 10, 0.8, colorize(GOLD), outlineColor, 1);
      drawOval(ctx, gx + 1, gy - 8, 2.5, 3, colors[1], outlineColor, 1);
      break;
    case "Leaf":
      drawOval(ctx, gx + 1, gy - 5, 3.5, 5.5, colorize("#85dd8f"), outlineColor, 1.1);
      break;
    case "Camera":
      drawBox(ctx, gx - 4, gy - 4, 8, 6, 1.5, colorize(DARK), outlineColor, 1.2);
      drawOval(ctx, gx, gy - 1, 2.2, 2.2, colors[2]);
      break;
    case "Compass":
      drawOval(ctx, gx + 1, gy - 2, 4, 4, colorize(GOLD), outlineColor, 1.2);
      drawOval(ctx, gx + 1, gy - 2, 2.6, 2.6, colorize(WHITE));
      drawTri(ctx, gx + 1, gy - 4, gx + 2, gy - 1, gx, gy - 1, colorize(PINK));
      break;
    case "Telescope":
      drawBox(ctx, gx - 1, gy - 9, 3.5, 11, 1, colorize(GOLD), outlineColor, 1.2);
      break;
    case "Crystal":
      drawOval(ctx, gx + 1, gy - 4, 5.5, 6.5, colorize("rgba(118, 207, 239, 0.3)"));
      drawQuad(ctx, gx + 1, gy - 10, gx + 4.5, gy - 4, gx + 1, gy + 2, gx - 2.5, gy - 4, colors[1], outlineColor, 1.2);
      break;
    default:
      break;
  }
}

function drawEffect(ctx, effectName, geom, appearance) {
  if (!effectName || effectName === "None") return;
  const { t, reducedMotion, anchorX, bodyY } = geom;
  const { scaleFactor, colors, colorize } = appearance;
  const count = EFFECT_STYLES[effectName]?.count ?? 2;
  const baseAngle = reducedMotion ? 0 : t * 1.8;
  for (let i = 0; i < count; i++) {
    const a = baseAngle + i * ((Math.PI * 2) / 3);
    const px = anchorX + Math.cos(a) * 16 * scaleFactor;
    const py = bodyY - 22 * scaleFactor + Math.sin(a) * 6 * scaleFactor;
    if (effectName === "Sparkles" || effectName === "Confetti") {
      drawQuad(ctx, px, py - 3, px + 2.5, py, px, py + 3, px - 2.5, py, i % 2 ? colors[1] : colorize(WHITE));
    } else if (effectName === "Bubbles") {
      drawOval(ctx, px, py, 2.6, 2.6, colors[2], colorize(WHITE), 1);
    } else if (effectName === "Hearts") {
      drawOval(ctx, px - 1.2, py, 1.8, 1.8, colorize(PINK));
      drawOval(ctx, px + 1.2, py, 1.8, 1.8, colorize(PINK));
      drawTri(ctx, px - 2.8, py + 0.5, px + 2.8, py + 0.5, px, py + 3.8, colorize(PINK));
    } else if (effectName === "Snow") {
      drawOval(ctx, px, py, 2, 2, colorize(WHITE));
    } else if (effectName === "Fireflies") {
      drawOval(ctx, px, py, 3, 3, colorize("rgba(255, 204, 88, 0.35)"));
      drawOval(ctx, px, py, 1.5, 1.5, colorize(GOLD));
    } else if (effectName === "Petals") {
      drawOval(ctx, px, py, 2.6, 1.4, colors[3]);
    }
  }
}

export function drawAvatar25D(ctx, avatarState, sx, sy, opts = {}) {
  const safeOpts = opts && typeof opts === "object" ? opts : {};
  const geom = computeAvatarGeometry(avatarState, sx, sy, safeOpts);
  const { appearance, anchorX, bodyX, bodyY, spriteScaleX, spriteScaleY, leanRad, flipped, view, stridePx, armRaiseRad, riseOffsetPx, drunkTell, showShadow, shadowScale, shadowAlpha, reducedMotion } = geom;
  const { traits, speciesLook, colors, outlineColor, themeSprite, colorize } = appearance;

  // 1. Z-elevation ground shadow (drawn at floor anchor before Z-lift)
  if (showShadow) {
    ctx.save();
    try {
      ctx.globalAlpha = shadowAlpha;
      drawOval(
        ctx,
        anchorX,
        geom.anchorY,
        11 * appearance.scaleFactor * shadowScale,
        4.5 * appearance.scaleFactor * shadowScale,
        colorize("#101428")
      );
    } finally {
      ctx.restore();
    }
  }

  // Optional tube iris rim when rising from underground
  if (appearance.posture === "tube_rise") {
    ctx.save();
    try {
      drawOval(ctx, anchorX, geom.anchorY, 13, 5.5, null, outlineColor, 2);
    } finally {
      ctx.restore();
    }
  }

  // 2. Body / limbs / head / hat / gear (wrapped in balanced save/restore)
  ctx.save();
  try {
    if (appearance.posture === "tube_rise" && typeof ctx.clip === "function") {
      // Translate to ground iris plane first, clip strictly to [-64*sy, 2] above the iris, then shift body down by riseOffsetPx so head emerges first.
      ctx.translate(bodyX, bodyY - riseOffsetPx);
      ctx.beginPath();
      const clipTop = -64 * spriteScaleY;
      const clipBottom = 2;
      const clipW = 56 * spriteScaleX;
      if (typeof ctx.rect === "function") {
        ctx.rect(-clipW * 0.5, clipTop, clipW, clipBottom - clipTop);
      } else {
        ctx.moveTo(-clipW * 0.5, clipTop);
        ctx.lineTo(clipW * 0.5, clipTop);
        ctx.lineTo(clipW * 0.5, clipBottom);
        ctx.lineTo(-clipW * 0.5, clipBottom);
        ctx.closePath();
      }
      ctx.clip();
      if (riseOffsetPx !== 0) {
        ctx.translate(0, riseOffsetPx);
      }
    } else {
      ctx.translate(bodyX, bodyY);
    }

    safeRotate(ctx, leanRad);
    ctx.scale(flipped ? -spriteScaleX : spriteScaleX, spriteScaleY);

    // Tail behind torso (front view shows subtly at side; back/side clearly)
    if (view !== "front") drawTail(ctx, speciesLook, colors, outlineColor, stridePx, colorize);

    // Feet & legs
    const legDrop = appearance.posture === "jump" ? -4 : appearance.posture === "sit" ? -2 : 0;
    for (let si = 0; si < 2; si++) {
      const side = si === 0 ? -1 : 1;
      const lx = side * 4.5 + (view === "side" ? side * stridePx : 0);
      const ly = -7 + legDrop - (side === 1 ? Math.max(0, stridePx * 0.5) : Math.max(0, -stridePx * 0.5));
      drawBox(ctx, lx - 2.5, ly, 5, 7, 2, colorize(DARK), outlineColor, 1.3);
      drawBox(ctx, lx - 2.5, ly + 4, 5.5, 3, 1.2, colors[1], outlineColor, 1.2);
    }

    // Torso / Outfit
    drawOutfit(ctx, traits.outfit, appearance, view, stridePx);

    // Arms
    for (let si = 0; si < 2; si++) {
      const side = si === 0 ? -1 : 1;
      ctx.save();
      try {
        ctx.translate(side * 8.5, -17);
        const armAngle = armRaiseRad > 0 ? -side * armRaiseRad : side * (0.14 + stridePx * 0.08);
        safeRotate(ctx, armAngle);
        drawBox(ctx, -2, 0, 4, 9, 2, appearance.coatColor, outlineColor, 1.2);
      } finally {
        ctx.restore();
      }
    }

    // Head, face & hat
    drawHeadAndFace(ctx, appearance, geom);

    // Handheld gear
    drawGear(ctx, traits.gear, appearance, stridePx);

    // EventTheme festive badge / tint overlay (never mutates p2:)
    if (themeSprite) {
      if (themeSprite.tintColor && themeSprite.tintAlpha > 0) {
        ctx.save();
        try {
          ctx.globalAlpha = Math.min(0.45, Math.max(0, themeSprite.tintAlpha));
          drawOval(ctx, 0, -20, 14, 20, colorize(themeSprite.tintColor));
        } finally {
          ctx.restore();
        }
      }
      if (themeSprite.festiveHat) {
        drawOval(ctx, 8, -38, 3.2, 3.2, colorize(themeSprite.accentColor || GOLD), outlineColor, 1.1);
      }
      if (typeof themeSprite.drawOverlay === "function") {
        themeSprite.drawOverlay(ctx, avatarState, geom);
      }
    }
  } finally {
    ctx.restore();
  }

  // 3. Particle Effects (unmirrored world space)
  if (safeOpts.showEffects !== false) {
    ctx.save();
    try {
      drawEffect(ctx, traits.effect, geom, appearance);
      if (themeSprite?.effectOverlay && themeSprite.effectOverlay !== "None") {
        drawEffect(ctx, themeSprite.effectOverlay, geom, appearance);
      }
    } finally {
      ctx.restore();
    }
  }

  // 4. Unmirrored text indicators (fall dizzy stars, drunk hiccup tell, optional nameplate)
  ctx.save();
  try {
    if (appearance.posture === "fall") {
      ctx.fillStyle = colorize(GOLD);
      ctx.font = "bold 10px sans-serif";
      ctx.textAlign = "center";
      const spin = reducedMotion ? 0 : Math.sin(geom.t * 4) * 3;
      ctx.fillText("★", bodyX + spin, bodyY - 26 * spriteScaleY);
    }
    if (drunkTell.hiccup) {
      ctx.fillStyle = colorize("#ff9eb3");
      ctx.font = "bold 10px sans-serif";
      ctx.textAlign = "center";
      ctx.fillText("hic", bodyX + 10, bodyY - 40 * spriteScaleY);
    }
    if (safeOpts.showLabel) {
      ctx.fillStyle = appearance.offline ? "#d0d0d0" : colorize(WHITE);
      ctx.font = "bold 11px sans-serif";
      ctx.textAlign = "center";
      ctx.fillText(appearance.displayName, bodyX, bodyY - 48 * spriteScaleY);
    }
  } finally {
    ctx.restore();
  }

  return geom;
}

function drawMedallionBackground(ctx, bgName, r, colors, colorize) {
  drawOval(ctx, 0, 0, r, r, colors[0]);
  switch (bgName) {
    case "Hills":
      drawOval(ctx, 0, r * 0.65, r * 0.9, r * 0.55, colors[1]);
      break;
    case "Waves":
      drawBox(ctx, -r, r * 0.2, r * 2, r * 0.8, 2, colors[4]);
      break;
    case "Orbit":
      drawOval(ctx, 0, 0, r * 0.62, r * 0.62, colors[4]);
      drawOval(ctx, r * 0.35, -r * 0.35, 1.8, 1.8, colors[2]);
      break;
    case "Dunes":
      drawTri(ctx, -r, r, -r * 0.2, 0, r, r, colors[1]);
      break;
    case "Dusk":
      drawOval(ctx, 0, 0, r, r, colors[4]);
      drawOval(ctx, r * 0.3, -r * 0.3, r * 0.28, r * 0.28, colors[2]);
      break;
    case "Forest":
      drawTri(ctx, -r * 0.7, r * 0.8, -r * 0.35, -r * 0.3, 0, r * 0.8, colors[4]);
      drawTri(ctx, 0, r * 0.8, r * 0.4, -r * 0.2, r * 0.8, r * 0.8, colors[1]);
      break;
    case "Clouds":
      drawOval(ctx, -r * 0.35, -r * 0.25, r * 0.35, r * 0.2, colorize(WHITE));
      drawOval(ctx, r * 0.3, r * 0.3, r * 0.4, r * 0.22, colors[2]);
      break;
    case "Tiles":
      drawBox(ctx, -r * 0.7, -r * 0.7, r * 0.7, r * 0.7, 0, colors[2]);
      drawBox(ctx, 0, 0, r * 0.7, r * 0.7, 0, colors[2]);
      break;
    case "Arches":
      drawOval(ctx, 0, r * 0.25, r * 0.65, r * 0.7, colors[1]);
      break;
    default: // Sunburst
      drawTri(ctx, 0, 0, -r * 0.45, -r, r * 0.45, -r, colors[2]);
      break;
  }
}

export function drawAvatarMapIcon(ctx, avatarState, x, y, size = 16, opts = {}) {
  const safeOpts = opts && typeof opts === "object" ? opts : {};
  const appearance = resolveAvatarAppearance(avatarState, safeOpts);
  const cx = finite(x, 0);
  const cy = finite(y, 0);
  const s = Math.max(8, finite(size, 16));
  const r = s * 0.5;
  const { traits, speciesLook, coatColor, colors, outlineColor, colorize } = appearance;

  ctx.save();
  try {
    ctx.translate(cx, cy);
    if (safeOpts.includeBackground !== false) {
      drawMedallionBackground(ctx, traits.background, r, colors, colorize);
    }
    drawOval(ctx, 0, 0, r, r, null, outlineColor, Math.max(1, s * 0.09));

    const headR = r * 0.64;
    if (speciesLook.ears !== "none") {
      drawOval(ctx, -headR * 0.7, -headR * 0.7, headR * 0.32, headR * 0.32, coatColor, outlineColor, 1);
      drawOval(ctx, headR * 0.7, -headR * 0.7, headR * 0.32, headR * 0.32, coatColor, outlineColor, 1);
    }
    drawOval(ctx, 0, headR * 0.1, headR, headR * 0.88, coatColor, outlineColor, 1.1);
    drawOval(ctx, -headR * 0.35, 0, Math.max(1, s * 0.07), Math.max(1, s * 0.07), outlineColor);
    drawOval(ctx, headR * 0.35, 0, Math.max(1, s * 0.07), Math.max(1, s * 0.07), outlineColor);

    if (traits.hat !== "None") {
      drawBox(ctx, -headR * 0.65, -headR * 1.15, headR * 1.3, headR * 0.45, 1, colors[1], outlineColor, 1);
    }
    if (appearance.avatarFormat === "p1" || appearance.avatarFormat === "symbol") {
      drawOval(ctx, r * 0.72, r * 0.72, Math.max(2, s * 0.2), Math.max(2, s * 0.2), colors[3], outlineColor, 1);
    }
    if (safeOpts.showFacing) {
      const idx = FACINGS.indexOf(appearance.facing);
      const rad = ((idx - 2) * Math.PI) / 4;
      drawOval(ctx, Math.cos(rad) * (r + 2.5), Math.sin(rad) * (r + 2.5), 2, 2, colorize(GOLD), outlineColor, 1);
    }
    if (safeOpts.showName) {
      ctx.fillStyle = appearance.offline ? "#d0d0d0" : colorize(WHITE);
      ctx.font = "bold 9px sans-serif";
      ctx.textAlign = "center";
      ctx.fillText(appearance.displayName, 0, r + 10);
    }
  } finally {
    ctx.restore();
  }
  return appearance;
}
