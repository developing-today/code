import { MUSIC_THEMES } from "../../community/audio.mjs";
import { THEME_PRESETS } from "./presets.mjs";

const FORBIDDEN_KEYS = new Set([
  "__proto__",
  "constructor",
  "prototype",
  "toString",
  "valueOf",
  "hasOwnProperty",
]);

const THEME_ID_RE = /^[a-z0-9][a-z0-9_-]{0,47}$/;
const HEX_COLOR_RE = /^#(?:[0-9a-f]{3}|[0-9a-f]{4}|[0-9a-f]{6}|[0-9a-f]{8})$/i;
const UNSAFE_CSS_RE = /url\(|expression\(|javascript:|<|>|;|\\|\{|\}/i;
const FORBIDDEN_TEXT_RE = /[\u0000-\u001f\u007f-\u009f\u2028\u2029\p{Bidi_Control}\p{Cs}]/u;
const NUM_RE = /^(?:\d+(?:\.\d+)?|\.\d+)$/;
const SIGNED_NUM_RE = /^[+-]?(?:\d+(?:\.\d+)?|\.\d+)$/;

const TILE_PATTERNS = new Set(["plank", "stone", "tile", "turf", "rave", "snow", "petal", "circuit"]);
const AUDIO_WAVES = new Set(["sine", "triangle", "square", "sawtooth"]);
const STEP_PATTERN_RE = /^[.1-9]{16}$/;

function isPlainObject(val) {
  if (!val || typeof val !== "object" || Array.isArray(val)) return false;
  const proto = Object.getPrototypeOf(val);
  return proto === Object.prototype || proto === null;
}

function isSafeKey(key) {
  return typeof key === "string" && key.length > 0 && key.length <= 64 && !FORBIDDEN_KEYS.has(key) && !FORBIDDEN_TEXT_RE.test(key);
}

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

export function sanitizeThemeText(value, maxLen = 64) {
  if (typeof value !== "string") return null;
  if (value.length > 512 || hasLoneSurrogate(value)) return null;
  if (FORBIDDEN_TEXT_RE.test(value)) return null;
  const cleaned = value.normalize("NFC").trim().replace(/\s+/gu, " ");
  if (!cleaned || !/[^\s\p{Cf}]/u.test(cleaned)) return null;
  const cps = Array.from(cleaned);
  if (cps.length > maxLen) return null;
  return cleaned;
}

function parseAlphaToken(tok) {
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

function parseRgbChannel(tok) {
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

function parsePercent0to100(tok) {
  if (!tok.endsWith("%")) return false;
  const raw = tok.slice(0, -1);
  if (!NUM_RE.test(raw)) return false;
  const v = Number(raw);
  return Number.isFinite(v) && v >= 0 && v <= 100;
}

function parseHueToken(tok) {
  const raw = tok.toLowerCase().endsWith("deg") ? tok.slice(0, -3) : tok;
  if (!SIGNED_NUM_RE.test(raw)) return false;
  const v = Number(raw);
  return Number.isFinite(v) && Math.abs(v) <= 3600;
}

function isValidFuncColor(trimmed) {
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
  if (alpha !== null && !parseAlphaToken(alpha)) return false;
  if (fn === "rgb" || fn === "rgba") {
    return parseRgbChannel(args[0]) && parseRgbChannel(args[1]) && parseRgbChannel(args[2]);
  }
  return parseHueToken(args[0]) && parsePercent0to100(args[1]) && parsePercent0to100(args[2]);
}

export function isSafeColor(value) {
  if (typeof value !== "string") return false;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > 64) return false;
  if (FORBIDDEN_TEXT_RE.test(trimmed) || hasLoneSurrogate(trimmed) || UNSAFE_CSS_RE.test(trimmed)) return false;
  if (trimmed === "transparent") return true;
  return HEX_COLOR_RE.test(trimmed) || isValidFuncColor(trimmed);
}

function sanitizeColor(value) {
  return isSafeColor(value) ? value.trim() : null;
}

function deepFreeze(value) {
  if (!value || typeof value !== "object") return value;
  for (const v of Object.values(value)) {
    if (v && typeof v === "object") deepFreeze(v);
  }
  return Object.freeze(value);
}

function cleanEntries(rawObj, warnings, sectionName) {
  if (rawObj === undefined) return [];
  if (!isPlainObject(rawObj)) {
    warnings.push(`${sectionName}: expected plain object`);
    return [];
  }
  const entries = [];
  for (const key of Object.keys(rawObj)) {
    if (!isSafeKey(key)) {
      warnings.push(`${sectionName}: skipped unsafe key`);
      continue;
    }
    entries.push([key, rawObj[key]]);
  }
  return entries;
}

function validateTileOverrides(raw, warnings) {
  const out = {};
  for (const [key, val] of cleanEntries(raw, warnings, "tilesheetOverrides")) {
    if (!isPlainObject(val)) {
      warnings.push(`tilesheetOverrides.${key}: expected object`);
      continue;
    }
    const fill = sanitizeColor(val.fill);
    if (!fill) {
      warnings.push(`tilesheetOverrides.${key}: invalid fill color`);
      continue;
    }
    const tile = { fill };
    const accent = sanitizeColor(val.accent);
    if (accent) tile.accent = accent;
    const trim = sanitizeColor(val.trim);
    if (trim) tile.trim = trim;
    if (typeof val.pattern === "string" && TILE_PATTERNS.has(val.pattern)) tile.pattern = val.pattern;
    if (val.tileW !== undefined) {
      if (Number.isFinite(val.tileW) && val.tileW > 0 && val.tileW <= 512) tile.tileW = val.tileW;
      else warnings.push(`tilesheetOverrides.${key}.tileW: invalid dimension`);
    }
    if (val.tileH !== undefined) {
      if (Number.isFinite(val.tileH) && val.tileH > 0 && val.tileH <= 512) tile.tileH = val.tileH;
      else warnings.push(`tilesheetOverrides.${key}.tileH: invalid dimension`);
    }
    if (val.alpha !== undefined) {
      if (Number.isFinite(val.alpha) && val.alpha >= 0 && val.alpha <= 1) tile.alpha = val.alpha;
      else warnings.push(`tilesheetOverrides.${key}.alpha: invalid alpha`);
    }
    out[key] = tile;
  }
  return out;
}

function validateColorMap(rawMap, warnings, label) {
  const out = {};
  for (const [k, v] of cleanEntries(rawMap, warnings, label)) {
    const c = sanitizeColor(v);
    if (c) out[k] = c;
    else warnings.push(`${label}.${k}: invalid color`);
  }
  return out;
}

const TOP_LEVEL_SPRITE_COLORS = new Set(["tintColor", "outlineColor", "accentColor", "glow", "outline"]);
const TOP_LEVEL_SPRITE_TEXTS = new Set(["hatBadge", "effectOverlay", "badgeIcon"]);
const PER_SPRITE_COLORS = ["primary", "secondary", "trim", "glow", "outline", "outlineColor", "accentColor", "tintColor"];
const PER_SPRITE_TEXTS = ["badgeIcon", "hatBadge", "effectOverlay"];

function validateSpriteOverrides(raw, warnings) {
  const out = {};
  for (const [key, val] of cleanEntries(raw, warnings, "spriteOverrides")) {
    if (val === undefined) continue;

    if (TOP_LEVEL_SPRITE_COLORS.has(key)) {
      const c = sanitizeColor(val);
      if (c) out[key] = c;
      else warnings.push(`spriteOverrides.${key}: invalid color`);
      continue;
    }
    if (key === "tintAlpha") {
      if (typeof val === "number" && Number.isFinite(val) && val >= 0 && val <= 1) {
        out.tintAlpha = val;
      } else {
        warnings.push("spriteOverrides.tintAlpha: invalid alpha");
      }
      continue;
    }
    if (TOP_LEVEL_SPRITE_TEXTS.has(key)) {
      const t = sanitizeThemeText(val, 32);
      if (t) out[key] = t;
      else warnings.push(`spriteOverrides.${key}: invalid text`);
      continue;
    }
    if (key === "festiveHat") {
      if (typeof val === "boolean") {
        out.festiveHat = val;
      } else {
        const t = sanitizeThemeText(val, 32);
        if (t) out.festiveHat = t;
        else warnings.push("spriteOverrides.festiveHat: invalid value");
      }
      continue;
    }
    if (key === "speciesColors" || key === "outfitColors") {
      const colorMap = validateColorMap(val, warnings, `spriteOverrides.${key}`);
      if (Object.keys(colorMap).length > 0) out[key] = colorMap;
      continue;
    }

    if (!isPlainObject(val)) {
      warnings.push(`spriteOverrides.${key}: expected object`);
      continue;
    }

    const sprite = {};
    for (const cKey of PER_SPRITE_COLORS) {
      if (!Object.hasOwn(val, cKey) || val[cKey] === undefined) continue;
      const c = sanitizeColor(val[cKey]);
      if (c) sprite[cKey] = c;
      else if (cKey === "primary") warnings.push(`spriteOverrides.${key}: invalid primary color`);
      else warnings.push(`spriteOverrides.${key}.${cKey}: invalid color`);
    }

    if (key !== "avatarTrim" && Object.hasOwn(val, "primary") && val.primary !== undefined && !sprite.primary) {
      continue;
    }

    if (Object.hasOwn(val, "tintAlpha") && val.tintAlpha !== undefined) {
      if (typeof val.tintAlpha === "number" && Number.isFinite(val.tintAlpha) && val.tintAlpha >= 0 && val.tintAlpha <= 1) {
        sprite.tintAlpha = val.tintAlpha;
      } else {
        warnings.push(`spriteOverrides.${key}.tintAlpha: invalid alpha`);
      }
    }
    for (const tKey of PER_SPRITE_TEXTS) {
      if (!Object.hasOwn(val, tKey) || val[tKey] === undefined) continue;
      const t = sanitizeThemeText(val[tKey], 32);
      if (t) sprite[tKey] = t;
      else warnings.push(`spriteOverrides.${key}.${tKey}: invalid text`);
    }
    if (Object.hasOwn(val, "festiveHat") && val.festiveHat !== undefined) {
      if (typeof val.festiveHat === "boolean") {
        sprite.festiveHat = val.festiveHat;
      } else {
        const t = sanitizeThemeText(val.festiveHat, 32);
        if (t) sprite.festiveHat = t;
        else warnings.push(`spriteOverrides.${key}.festiveHat: invalid value`);
      }
    }
    if (Array.isArray(val.neonPalette)) {
      const palette = [];
      for (const item of val.neonPalette.slice(0, 12)) {
        const c = sanitizeColor(item);
        if (c) palette.push(c);
        else warnings.push(`spriteOverrides.${key}.neonPalette: invalid color`);
      }
      if (palette.length) sprite.neonPalette = palette;
    }
    if (Object.hasOwn(val, "speciesColors") && val.speciesColors !== undefined) {
      const colorMap = validateColorMap(val.speciesColors, warnings, `spriteOverrides.${key}.speciesColors`);
      if (Object.keys(colorMap).length > 0) sprite.speciesColors = colorMap;
    }
    if (Object.hasOwn(val, "outfitColors") && val.outfitColors !== undefined) {
      const colorMap = validateColorMap(val.outfitColors, warnings, `spriteOverrides.${key}.outfitColors`);
      if (Object.keys(colorMap).length > 0) sprite.outfitColors = colorMap;
    }
    if (Object.keys(sprite).length > 0) {
      out[key] = sprite;
    }
  }
  return out;
}

function validateAudioStems(raw, warnings) {
  const out = {};
  for (const [key, val] of cleanEntries(raw, warnings, "audioStems")) {
    if (!isPlainObject(val)) {
      warnings.push(`audioStems.${key}: expected object`);
      continue;
    }
    const baseTheme = typeof val.baseTheme === "string" && MUSIC_THEMES.includes(val.baseTheme)
      ? val.baseTheme
      : null;
    if (!baseTheme) {
      warnings.push(`audioStems.${key}: invalid baseTheme`);
      continue;
    }
    const stem = { baseTheme };
    if (val.tempoBpm !== undefined) {
      if (Number.isFinite(val.tempoBpm) && val.tempoBpm >= 40 && val.tempoBpm <= 220) {
        stem.tempoBpm = Math.round(val.tempoBpm);
      } else {
        warnings.push(`audioStems.${key}.tempoBpm: invalid tempo`);
      }
    }
    if (typeof val.notes === "string" && STEP_PATTERN_RE.test(val.notes)) stem.notes = val.notes;
    if (typeof val.bass === "string" && STEP_PATTERN_RE.test(val.bass)) stem.bass = val.bass;
    if (val.volume !== undefined) {
      if (Number.isFinite(val.volume) && val.volume >= 0 && val.volume <= 1) stem.volume = val.volume;
      else warnings.push(`audioStems.${key}.volume: invalid volume`);
    }
    const caption = sanitizeThemeText(val.caption, 64);
    if (caption) stem.caption = caption;
    out[key] = stem;
  }
  return out;
}

function validateSfxOverrides(raw, warnings) {
  const out = {};
  for (const [key, val] of cleanEntries(raw, warnings, "sfxOverrides")) {
    if (!isPlainObject(val)) {
      warnings.push(`sfxOverrides.${key}: expected object`);
      continue;
    }
    const sfx = {};
    const baseCue = sanitizeThemeText(val.baseCue, 32);
    if (baseCue) sfx.baseCue = baseCue;
    if (Array.isArray(val.freqs)) {
      const freqs = val.freqs
        .slice(0, 8)
        .filter(f => typeof f === "number" && Number.isFinite(f) && f >= 20 && f <= 20000);
      if (freqs.length) sfx.freqs = freqs;
    }
    if (typeof val.wave === "string" && AUDIO_WAVES.has(val.wave)) sfx.wave = val.wave;
    if (val.duration !== undefined) {
      if (Number.isFinite(val.duration) && val.duration >= 0.01 && val.duration <= 2.5) {
        sfx.duration = val.duration;
      } else {
        warnings.push(`sfxOverrides.${key}.duration: invalid duration`);
      }
    }
    if (val.gain !== undefined) {
      if (Number.isFinite(val.gain) && val.gain >= 0.001 && val.gain <= 1) sfx.gain = val.gain;
      else warnings.push(`sfxOverrides.${key}.gain: invalid gain`);
    }
    const caption = sanitizeThemeText(val.caption, 64);
    if (caption) sfx.caption = caption;
    if (Object.keys(sfx).length > 0) out[key] = sfx;
  }
  return out;
}

function validateItemNames(raw, warnings) {
  const out = {};
  for (const [key, val] of cleanEntries(raw, warnings, "itemNames")) {
    const clean = sanitizeThemeText(val, 64);
    if (!clean) {
      warnings.push(`itemNames.${key}: invalid item label`);
      continue;
    }
    out[key] = clean;
  }
  return out;
}

function validateSkyboxTint(raw, warnings) {
  const out = {};
  if (raw === undefined) return out;
  if (!isPlainObject(raw)) {
    warnings.push("skyboxTint: expected plain object");
    return out;
  }
  for (const key of [
    "dayTint",
    "duskTint",
    "nightTint",
    "stormTint",
    "skylightColor",
    "windowGlow",
    "lightningColor",
    "ambientOverlay",
  ]) {
    if (!Object.hasOwn(raw, key)) continue;
    const c = sanitizeColor(raw[key]);
    if (c) out[key] = c;
    else warnings.push(`skyboxTint.${key}: invalid color`);
  }
  if (Object.hasOwn(raw, "skylightAlpha")) {
    if (Number.isFinite(raw.skylightAlpha) && raw.skylightAlpha >= 0 && raw.skylightAlpha <= 1) {
      out.skylightAlpha = raw.skylightAlpha;
    } else {
      warnings.push("skyboxTint.skylightAlpha: invalid alpha");
    }
  }
  return out;
}

function validateUiChrome(raw, warnings) {
  const out = {};
  if (raw === undefined) return out;
  if (!isPlainObject(raw)) {
    warnings.push("uiChrome: expected plain object");
    return out;
  }
  for (const key of [
    "bg",
    "panel",
    "raised",
    "border",
    "text",
    "muted",
    "accent",
    "link",
    "warm",
    "danger",
    "onAccent",
    "hudBg",
    "hudBorder",
    "badgeBg",
    "badgeText",
  ]) {
    if (!Object.hasOwn(raw, key)) continue;
    const c = sanitizeColor(raw[key]);
    if (c) out[key] = c;
    else warnings.push(`uiChrome.${key}: invalid color`);
  }
  if (Object.hasOwn(raw, "radiusPx")) {
    if (Number.isFinite(raw.radiusPx) && raw.radiusPx >= 0 && raw.radiusPx <= 28) {
      out.radiusPx = Math.round(raw.radiusPx);
    } else {
      warnings.push("uiChrome.radiusPx: invalid radius");
    }
  }
  return out;
}

export function validateThemeManifest(raw) {
  const errors = [];
  const warnings = [];

  if (!isPlainObject(raw)) {
    return { ok: false, theme: null, warnings, errors: ["manifest must be a plain object"] };
  }
  if (typeof raw.themeId !== "string" || !THEME_ID_RE.test(raw.themeId) || FORBIDDEN_KEYS.has(raw.themeId)) {
    errors.push("invalid themeId");
    return { ok: false, theme: null, warnings, errors };
  }

  const cleanLabel = sanitizeThemeText(raw.label ?? raw.themeId, 64);
  if (!cleanLabel) {
    warnings.push("label: defaulted to themeId");
  }

  const normalized = deepFreeze({
    themeId: raw.themeId,
    label: cleanLabel || raw.themeId,
    tilesheetOverrides: validateTileOverrides(raw.tilesheetOverrides, warnings),
    spriteOverrides: validateSpriteOverrides(raw.spriteOverrides, warnings),
    audioStems: validateAudioStems(raw.audioStems, warnings),
    sfxOverrides: validateSfxOverrides(raw.sfxOverrides, warnings),
    itemNames: validateItemNames(raw.itemNames, warnings),
    skyboxTint: validateSkyboxTint(raw.skyboxTint, warnings),
    uiChrome: validateUiChrome(raw.uiChrome, warnings),
  });

  return { ok: true, theme: normalized, warnings, errors };
}

function lookupSection(section, key) {
  if (!isSafeKey(key)) return null;
  return section && Object.hasOwn(section, key) ? section[key] : null;
}

export function createThemeRegistry({ presets = THEME_PRESETS, initialThemeId = "default" } = {}) {
  const store = new Map();
  const resolvedCache = new Map();
  const presetIds = new Set();
  const listeners = new Set();

  // Seed immutable default first, verifying presets.default has themeId === "default"
  const safePresets = isPlainObject(presets) ? presets : THEME_PRESETS;
  const candidateDefault =
    isPlainObject(safePresets.default) && safePresets.default.themeId === "default"
      ? validateThemeManifest(safePresets.default)
      : { ok: false };
  const defaultValidated = candidateDefault.ok
    ? candidateDefault
    : validateThemeManifest(THEME_PRESETS.default);
  if (!defaultValidated.ok) {
    throw new Error("Default preset manifest is invalid");
  }
  store.set("default", defaultValidated.theme);
  resolvedCache.set("default", defaultValidated.theme);
  presetIds.add("default");

  function buildResolvedTheme(id) {
    const base = store.get("default");
    const active = store.get(id) || base;
    if (active === base) return base;
    const mergedSfx = { ...base.sfxOverrides };
    for (const [cueKey, override] of Object.entries(active.sfxOverrides)) {
      mergedSfx[cueKey] = Object.hasOwn(base.sfxOverrides, cueKey)
        ? { ...base.sfxOverrides[cueKey], ...override }
        : { ...override };
    }
    const mergedSprites = { ...base.spriteOverrides };
    for (const [spriteKey, override] of Object.entries(active.spriteOverrides)) {
      const baseEntry = Object.hasOwn(base.spriteOverrides, spriteKey) ? base.spriteOverrides[spriteKey] : null;
      if (isPlainObject(baseEntry) && isPlainObject(override)) {
        const next = { ...baseEntry, ...override };
        if (isPlainObject(baseEntry.speciesColors) && isPlainObject(override.speciesColors)) {
          next.speciesColors = { ...baseEntry.speciesColors, ...override.speciesColors };
        }
        if (isPlainObject(baseEntry.outfitColors) && isPlainObject(override.outfitColors)) {
          next.outfitColors = { ...baseEntry.outfitColors, ...override.outfitColors };
        }
        mergedSprites[spriteKey] = next;
      } else {
        mergedSprites[spriteKey] = isPlainObject(override) ? { ...override } : override;
      }
    }
    return deepFreeze({
      themeId: active.themeId,
      label: active.label,
      tilesheetOverrides: { ...base.tilesheetOverrides, ...active.tilesheetOverrides },
      spriteOverrides: mergedSprites,
      audioStems: { ...base.audioStems, ...active.audioStems },
      sfxOverrides: mergedSfx,
      itemNames: { ...base.itemNames, ...active.itemNames },
      skyboxTint: { ...base.skyboxTint, ...active.skyboxTint },
      uiChrome: { ...base.uiChrome, ...active.uiChrome },
    });
  }

  for (const [id, manifest] of Object.entries(safePresets)) {
    if (id === "default" || manifest?.themeId === "default") continue;
    const v = validateThemeManifest(manifest);
    if (v.ok && v.theme.themeId !== "default") {
      store.set(v.theme.themeId, v.theme);
      resolvedCache.set(v.theme.themeId, buildResolvedTheme(v.theme.themeId));
      presetIds.add(v.theme.themeId);
    }
  }

  let activeThemeId = store.has(initialThemeId) ? initialThemeId : "default";
  let resolvedSnapshot = resolvedCache.get(activeThemeId) || buildResolvedTheme(activeThemeId);
  resolvedCache.set(activeThemeId, resolvedSnapshot);

  function getResolved(id) {
    let snap = resolvedCache.get(id);
    if (!snap) {
      snap = buildResolvedTheme(id);
      resolvedCache.set(id, snap);
    }
    return snap;
  }

  function notifyListeners(previousThemeId) {
    if (listeners.size === 0) return;
    const snapshot = resolvedSnapshot;
    for (const listener of Array.from(listeners)) {
      try {
        listener({
          themeId: activeThemeId,
          previousThemeId,
          theme: snapshot,
        });
      } catch {
        // Isolate subscriber errors so theme hot-swap and other listeners remain intact.
      }
    }
  }

  function registerTheme(manifest) {
    if (manifest && typeof manifest === "object" && manifest.themeId === "default") {
      return { ok: false, themeId: "default", error: "default_theme_immutable", warnings: [] };
    }
    const validated = validateThemeManifest(manifest);
    if (!validated.ok) {
      return {
        ok: false,
        themeId: typeof manifest?.themeId === "string" ? manifest.themeId : null,
        error: validated.errors[0] || "invalid_manifest",
        warnings: validated.warnings,
      };
    }
    const { themeId } = validated.theme;
    store.set(themeId, validated.theme);
    const resolved = buildResolvedTheme(themeId);
    resolvedCache.set(themeId, resolved);
    if (activeThemeId === themeId) {
      resolvedSnapshot = resolved;
      notifyListeners(themeId);
    }
    return {
      ok: true,
      themeId,
      warnings: validated.warnings,
      theme: resolved,
    };
  }

  function setActiveTheme(themeId) {
    const previousThemeId = activeThemeId;
    if (typeof themeId !== "string" || !isSafeKey(themeId) || !store.has(themeId)) {
      activeThemeId = "default";
      resolvedSnapshot = getResolved("default");
      if (previousThemeId !== "default") notifyListeners(previousThemeId);
      return {
        ok: false,
        activeThemeId: "default",
        previousThemeId,
        fallbackUsed: true,
        theme: resolvedSnapshot,
      };
    }
    activeThemeId = themeId;
    resolvedSnapshot = getResolved(activeThemeId);
    if (previousThemeId !== activeThemeId) notifyListeners(previousThemeId);
    return {
      ok: true,
      activeThemeId,
      previousThemeId,
      fallbackUsed: false,
      theme: resolvedSnapshot,
    };
  }

  function getActiveTheme() {
    return resolvedSnapshot;
  }

  function listThemes() {
    const rows = [];
    for (const [id, manifest] of store.entries()) {
      rows.push(Object.freeze({ themeId: id, label: manifest.label, preset: presetIds.has(id) }));
    }
    return Object.freeze(rows);
  }

  function subscribe(listener) {
    if (typeof listener !== "function") return () => false;
    listeners.add(listener);
    return () => listeners.delete(listener);
  }

  function resolveTileOverride(tileKey) {
    return lookupSection(resolvedSnapshot.tilesheetOverrides, tileKey);
  }

  function resolveSpriteOverride(spriteKey) {
    return lookupSection(resolvedSnapshot.spriteOverrides, spriteKey);
  }

  function resolveAudioStem(zoneKey) {
    return lookupSection(resolvedSnapshot.audioStems, zoneKey);
  }

  function resolveSfxOverride(cueKey) {
    return lookupSection(resolvedSnapshot.sfxOverrides, cueKey);
  }

  function resolveItemName(itemKey) {
    return lookupSection(resolvedSnapshot.itemNames, itemKey);
  }

  function resolveSkyboxTint() {
    return resolvedSnapshot.skyboxTint;
  }

  function resolveUiChrome() {
    return resolvedSnapshot.uiChrome;
  }

  function resolveAudioBridgeParams(zoneKey, opts = {}) {
    const stem = resolveAudioStem(zoneKey);
    const theme = stem && MUSIC_THEMES.includes(stem.baseTheme) ? stem.baseTheme : "harbor";
    return Object.freeze({
      theme,
      stage: opts.stage === 2 ? 2 : 1,
      intensity: Number.isFinite(opts.intensity) ? Math.max(0, Math.min(1, opts.intensity)) : 0.5,
      tempoBpm: stem?.tempoBpm ?? 112,
      notes: stem?.notes ?? null,
      bass: stem?.bass ?? null,
      volume: stem?.volume ?? 0.42,
      caption: stem?.caption ?? null,
    });
  }

  return {
    registerTheme,
    setActiveTheme,
    getActiveTheme,
    listThemes,
    subscribe,
    resolveTileOverride,
    resolveSpriteOverride,
    resolveAudioStem,
    resolveSfxOverride,
    resolveItemName,
    resolveSkyboxTint,
    resolveUiChrome,
    resolveAudioBridgeParams,
    get activeThemeId() {
      return activeThemeId;
    },
  };
}

let defaultRegistry = createThemeRegistry();

export function registerTheme(manifest) {
  return defaultRegistry.registerTheme(manifest);
}

export function setActiveTheme(themeId) {
  return defaultRegistry.setActiveTheme(themeId);
}

export function getActiveTheme() {
  return defaultRegistry.getActiveTheme();
}

export function listThemes() {
  return defaultRegistry.listThemes();
}

export function subscribe(listener) {
  return defaultRegistry.subscribe(listener);
}

export function resolveTileOverride(tileKey) {
  return defaultRegistry.resolveTileOverride(tileKey);
}

export function resolveSpriteOverride(spriteKey) {
  return defaultRegistry.resolveSpriteOverride(spriteKey);
}

export function resolveAudioStem(zoneKey) {
  return defaultRegistry.resolveAudioStem(zoneKey);
}

export function resolveSfxOverride(cueKey) {
  return defaultRegistry.resolveSfxOverride(cueKey);
}

export function resolveItemName(itemKey) {
  return defaultRegistry.resolveItemName(itemKey);
}

export function resolveSkyboxTint() {
  return defaultRegistry.resolveSkyboxTint();
}

export function resolveUiChrome() {
  return defaultRegistry.resolveUiChrome();
}

export function resolveAudioBridgeParams(zoneKey, opts = {}) {
  return defaultRegistry.resolveAudioBridgeParams(zoneKey, opts);
}

export function resetThemeRegistryForTests() {
  defaultRegistry = createThemeRegistry();
  return defaultRegistry;
}
