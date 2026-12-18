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
const FUNC_COLOR_RE = /^(?:rgb|rgba|hsl|hsla)\(\s*[0-9.,%\s+-]+\)$/i;
const UNSAFE_CSS_RE = /url\(|expression\(|javascript:|<|>|;|\\|\{|\}/i;
const FORBIDDEN_TEXT_RE = /[\u0000-\u001f\u007f-\u009f\u2028\u2029\p{Bidi_Control}\p{Cs}]/u;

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

export function isSafeColor(value) {
  if (typeof value !== "string") return false;
  const trimmed = value.trim();
  if (!trimmed || trimmed.length > 64) return false;
  if (FORBIDDEN_TEXT_RE.test(trimmed) || UNSAFE_CSS_RE.test(trimmed)) return false;
  if (trimmed === "transparent") return true;
  return HEX_COLOR_RE.test(trimmed) || FUNC_COLOR_RE.test(trimmed);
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
    if (Number.isFinite(val.tileW) && val.tileW > 0 && val.tileW <= 512) tile.tileW = val.tileW;
    if (Number.isFinite(val.tileH) && val.tileH > 0 && val.tileH <= 512) tile.tileH = val.tileH;
    if (Number.isFinite(val.alpha) && val.alpha >= 0 && val.alpha <= 1) tile.alpha = val.alpha;
    out[key] = tile;
  }
  return out;
}

function validateSpriteOverrides(raw, warnings) {
  const out = {};
  for (const [key, val] of cleanEntries(raw, warnings, "spriteOverrides")) {
    if (!isPlainObject(val)) {
      warnings.push(`spriteOverrides.${key}: expected object`);
      continue;
    }
    const primary = sanitizeColor(val.primary);
    if (!primary) {
      warnings.push(`spriteOverrides.${key}: invalid primary color`);
      continue;
    }
    const sprite = { primary };
    for (const cKey of ["secondary", "trim", "glow", "outline", "accentColor", "tintColor"]) {
      const c = sanitizeColor(val[cKey]);
      if (c) sprite[cKey] = c;
    }
    if (Number.isFinite(val.tintAlpha) && val.tintAlpha >= 0 && val.tintAlpha <= 1) {
      sprite.tintAlpha = val.tintAlpha;
    }
    const badge = sanitizeThemeText(val.badgeIcon, 32);
    if (badge) sprite.badgeIcon = badge;
    if (Array.isArray(val.neonPalette)) {
      const palette = val.neonPalette.slice(0, 12).map(sanitizeColor).filter(Boolean);
      if (palette.length) sprite.neonPalette = palette;
    }
    out[key] = sprite;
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
    if (Number.isFinite(val.tempoBpm) && val.tempoBpm >= 40 && val.tempoBpm <= 220) {
      stem.tempoBpm = Math.round(val.tempoBpm);
    }
    if (typeof val.notes === "string" && STEP_PATTERN_RE.test(val.notes)) stem.notes = val.notes;
    if (typeof val.bass === "string" && STEP_PATTERN_RE.test(val.bass)) stem.bass = val.bass;
    if (Number.isFinite(val.volume) && val.volume >= 0 && val.volume <= 1) stem.volume = val.volume;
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
    if (Number.isFinite(val.duration) && val.duration >= 0.01 && val.duration <= 2.5) {
      sfx.duration = val.duration;
    }
    if (Number.isFinite(val.gain) && val.gain >= 0.001 && val.gain <= 1) sfx.gain = val.gain;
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

function mergeLookup(activeSection, defaultSection, key) {
  if (!isSafeKey(key)) return null;
  if (activeSection && Object.hasOwn(activeSection, key)) return activeSection[key];
  if (defaultSection && Object.hasOwn(defaultSection, key)) return defaultSection[key];
  return null;
}

export function createThemeRegistry({ presets = THEME_PRESETS, initialThemeId = "default" } = {}) {
  const store = new Map();
  const presetIds = new Set();
  const listeners = new Set();

  // Seed immutable default first
  const defaultValidated = validateThemeManifest(presets.default || THEME_PRESETS.default);
  if (!defaultValidated.ok) {
    throw new Error("Default preset manifest is invalid");
  }
  store.set("default", defaultValidated.theme);
  presetIds.add("default");

  for (const [id, manifest] of Object.entries(presets || {})) {
    if (id === "default") continue;
    const v = validateThemeManifest(manifest);
    if (v.ok) {
      store.set(v.theme.themeId, v.theme);
      presetIds.add(v.theme.themeId);
    }
  }

  let activeThemeId = store.has(initialThemeId) ? initialThemeId : "default";

  function buildResolvedTheme(id = activeThemeId) {
    const base = store.get("default");
    const active = store.get(id) || base;
    if (active === base) return base;
    return deepFreeze({
      themeId: active.themeId,
      label: active.label,
      tilesheetOverrides: { ...base.tilesheetOverrides, ...active.tilesheetOverrides },
      spriteOverrides: { ...base.spriteOverrides, ...active.spriteOverrides },
      audioStems: { ...base.audioStems, ...active.audioStems },
      sfxOverrides: { ...base.sfxOverrides, ...active.sfxOverrides },
      itemNames: { ...base.itemNames, ...active.itemNames },
      skyboxTint: { ...base.skyboxTint, ...active.skyboxTint },
      uiChrome: { ...base.uiChrome, ...active.uiChrome },
    });
  }

  function notifyListeners(previousThemeId) {
    const snapshot = buildResolvedTheme(activeThemeId);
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
    if (activeThemeId === themeId) {
      notifyListeners(themeId);
    }
    return {
      ok: true,
      themeId,
      warnings: validated.warnings,
      theme: buildResolvedTheme(themeId),
    };
  }

  function setActiveTheme(themeId) {
    const previousThemeId = activeThemeId;
    if (typeof themeId !== "string" || !isSafeKey(themeId) || !store.has(themeId)) {
      activeThemeId = "default";
      if (previousThemeId !== "default") notifyListeners(previousThemeId);
      return {
        ok: false,
        activeThemeId: "default",
        previousThemeId,
        fallbackUsed: true,
        theme: buildResolvedTheme("default"),
      };
    }
    activeThemeId = themeId;
    if (previousThemeId !== activeThemeId) notifyListeners(previousThemeId);
    return {
      ok: true,
      activeThemeId,
      previousThemeId,
      fallbackUsed: false,
      theme: buildResolvedTheme(activeThemeId),
    };
  }

  function getActiveTheme() {
    return buildResolvedTheme(activeThemeId);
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
    const base = store.get("default");
    const active = store.get(activeThemeId) || base;
    return mergeLookup(active.tilesheetOverrides, base.tilesheetOverrides, tileKey);
  }

  function resolveSpriteOverride(spriteKey) {
    const base = store.get("default");
    const active = store.get(activeThemeId) || base;
    return mergeLookup(active.spriteOverrides, base.spriteOverrides, spriteKey);
  }

  function resolveAudioStem(zoneKey) {
    const base = store.get("default");
    const active = store.get(activeThemeId) || base;
    return mergeLookup(active.audioStems, base.audioStems, zoneKey);
  }

  function resolveSfxOverride(cueKey) {
    const base = store.get("default");
    const active = store.get(activeThemeId) || base;
    return mergeLookup(active.sfxOverrides, base.sfxOverrides, cueKey);
  }

  function resolveItemName(itemKey) {
    const base = store.get("default");
    const active = store.get(activeThemeId) || base;
    return mergeLookup(active.itemNames, base.itemNames, itemKey);
  }

  function resolveSkyboxTint() {
    const base = store.get("default");
    const active = store.get(activeThemeId) || base;
    return Object.freeze({ ...base.skyboxTint, ...active.skyboxTint });
  }

  function resolveUiChrome() {
    const base = store.get("default");
    const active = store.get(activeThemeId) || base;
    return Object.freeze({ ...base.uiChrome, ...active.uiChrome });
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
