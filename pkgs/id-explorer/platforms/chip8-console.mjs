// CHIP-8 Cartridge Console Controller (Epic #31813 M3-B1 #31684).
//
// Portable, framework-agnostic controller reusing M1's shared contracts:
// - cartridge-manifest.mjs (strict id.cartridge-manifest/v1 catalog)
// - save-envelope.mjs (id:vm:v1:chip8:<profile>:<sha256> isolation)
// - console-switcher.mjs (canonical /try/system/chip8/cart/<slug>/?sha256= routes)
// - system-registry.mjs (commercial-safe license & descriptor invariants)
// - adapters/chip8.mjs (single Game.roc VM bridge, zero duplicated opcodes)
//
// Invariants enforced:
// - Highlight / Browse / Next / Prev NEVER insert, pause, stop, or replace the running cart.
// - Insert/Play verifies exact pinned SHA-256, sizeBytes, and supported profile BEFORE replacing.
// - Reset reboots the exact pinned ROM bytes; Eject is separate and returns to an empty console.
// - Pause stops execution completely (zero auto ticks/steps while paused).
// - Step (instructions) and Tick (60Hz timers) operate independently.
// - Super-CHIP and XO-CHIP profiles are active (#31680) inside the same Game.roc VM with strict profile_mismatch isolation.

import {
  createCartridgeCatalog,
  validateCartridgeManifest,
} from "./cartridge-manifest.mjs";
import { buildCartRoute, parseConsoleRoute } from "./console-switcher.mjs";
import {
  buildSaveKey,
  createMemorySaveStore,
  validateSaveEnvelope,
} from "./save-envelope.mjs";
import { sha256Hex } from "./sha256.mjs";
import { deepFreeze } from "./system-registry.mjs";
import {
  CHIP8_DEFAULT_TICKRATE,
  CHIP8_PROFILE_ID,
  CHIP8_SYSTEM_ID,
  buildChip8Descriptor,
  createChip8Adapter,
} from "./adapters/chip8.mjs";

export const CHIP8_PROFILES = deepFreeze([
  {
    id: "chip8",
    label: "CHIP-8",
    supported: true,
    maxRomBytes: 3584,
    memoryBytes: 4096,
    width: 64,
    height: 32,
    planes: 1,
    audioPatternBytes: 0,
    displayFormat: "1bpp-mono",
    audio: "beep",
    defaultTickrate: 10,
    reason: null,
  },
  {
    id: "superchip",
    label: "Super-CHIP",
    supported: true,
    maxRomBytes: 3584,
    memoryBytes: 4096,
    width: 128,
    height: 64,
    planes: 1,
    audioPatternBytes: 0,
    displayFormat: "1bpp-mono",
    audio: "beep",
    defaultTickrate: 20,
    reason: null,
  },
  {
    id: "xochip",
    label: "XO-CHIP",
    supported: true,
    maxRomBytes: 65024,
    memoryBytes: 65536,
    width: 128,
    height: 64,
    planes: 2,
    audioPatternBytes: 16,
    displayFormat: "2bpp-4color",
    audio: "pattern",
    defaultTickrate: 30,
    reason: null,
  },
]);

const PROFILE_BY_ID = new Map(CHIP8_PROFILES.map((p) => [p.id, p]));

export function getChip8Profile(profileId) {
  return typeof profileId === "string" ? PROFILE_BY_ID.get(profileId) ?? null : null;
}

export function extractCartridgeSlug(cartridgeId) {
  if (typeof cartridgeId !== "string") return "";
  const idx = cartridgeId.indexOf("/");
  return idx === -1 ? cartridgeId : cartridgeId.slice(idx + 1);
}

export function buildChip8DeepLink(cartridge, prefixLen = 12) {
  if (!cartridge || typeof cartridge !== "object") {
    throw new Error("buildChip8DeepLink requires a cartridge entry");
  }
  const slug = extractCartridgeSlug(cartridge.cartridgeId);
  const len = Math.max(8, Math.min(64, Math.trunc(prefixLen)));
  const targetSys = getChip8Profile(cartridge.systemId) ? cartridge.systemId : CHIP8_SYSTEM_ID;
  return buildCartRoute(targetSys, slug, cartridge.sha256.slice(0, len));
}

function normalizeEntries(input) {
  if (Array.isArray(input)) return input;
  if (input && typeof input === "object" && Array.isArray(input.cartridges)) {
    return input.cartridges;
  }
  throw new TypeError("CHIP-8 manifest must be an array or an object with a 'cartridges' array");
}

function validateChip8ManifestEntry(entry) {
  if (!entry || typeof entry !== "object" || Array.isArray(entry)) {
    return { ok: false, errors: ["manifest entry must be a plain object"] };
  }
  if (!getChip8Profile(entry.profileId)) {
    return {
      ok: false,
      errors: [`unsupported CHIP-8 profileId '${String(entry.profileId)}'`],
    };
  }
  if (entry.systemId !== CHIP8_SYSTEM_ID && entry.systemId !== entry.profileId) {
    return {
      ok: false,
      errors: [
        `manifest systemId '${String(entry.systemId)}' does not match CHIP-8 family profile '${String(entry.profileId)}'`,
      ],
    };
  }
  return validateCartridgeManifest(entry, {
    ...buildChip8Descriptor(entry.profileId),
    systemId: entry.systemId,
  });
}

/**
 * Create a validated CHIP-8 Cartridge Catalog from manifest.json or entry array.
 * Each entry is validated against its own profile descriptor (chip8 / superchip / xochip).
 */
export function createChip8Catalog(manifestOrEntries = []) {
  const entries = normalizeEntries(manifestOrEntries);
  for (const raw of entries) {
    const res = validateChip8ManifestEntry(raw);
    if (!res.ok) {
      throw new Error(`Invalid cartridge manifest '${raw?.cartridgeId}': ${res.errors.join("; ")}`);
    }
  }
  return createCartridgeCatalog(entries, null);
}

/**
 * Create a framework-agnostic CHIP-8 Cartridge Console controller.
 */
export function createChip8Console({
  manifest = [],
  adapter = null,
  host = null,
  saveStore = createMemorySaveStore(),
} = {}) {
  const catalog = createChip8Catalog(manifest);
  const vm = adapter ?? createChip8Adapter({ host });

  let activeProfileId = CHIP8_PROFILE_ID;
  let filterState = { query: "", creator: "", profileId: CHIP8_PROFILE_ID };
  let highlightedId = catalog.list()[0]?.cartridgeId ?? null;
  let insertedCart = null;
  let lastError = null;

  function filteredList(overrides = {}) {
    const q = String(overrides.query ?? filterState.query ?? "").trim().toLowerCase();
    const creator = String(overrides.creator ?? filterState.creator ?? "").trim().toLowerCase();
    const prof = overrides.profileId === undefined ? filterState.profileId : overrides.profileId;
    return catalog.list().filter((entry) => {
      if (prof && prof !== "all" && entry.profileId !== prof) return false;
      if (creator && !entry.creator.toLowerCase().includes(creator)) return false;
      if (!q) return true;
      return (
        entry.title.toLowerCase().includes(q) ||
        entry.creator.toLowerCase().includes(q) ||
        entry.cartridgeId.toLowerCase().includes(q) ||
        entry.description.toLowerCase().includes(q)
      );
    });
  }

  function browse(rawOpts) {
    const opts = rawOpts !== null && typeof rawOpts === "object" ? rawOpts : {};
    if ("query" in opts || "creator" in opts || "profileId" in opts) {
      filterState = {
        query: opts.query ?? filterState.query,
        creator: opts.creator ?? filterState.creator,
        profileId: opts.profileId ?? filterState.profileId,
      };
    }
    const items = filteredList();
    if (!items.some((e) => e.cartridgeId === highlightedId)) {
      highlightedId = items[0]?.cartridgeId ?? null;
    }
    return Object.freeze(items);
  }

  function highlight(cartridgeId) {
    const found = catalog.get(cartridgeId);
    if (!found) {
      return { ok: false, code: "unknown_cartridge", reason: `Unknown cartridge '${String(cartridgeId)}'` };
    }
    highlightedId = found.cartridgeId;
    return { ok: true, highlightedCart: found };
  }

  function moveHighlight(delta) {
    const items = filteredList();
    if (items.length === 0) {
      highlightedId = null;
      return { ok: true, highlightedCart: null };
    }
    const curIdx = items.findIndex((e) => e.cartridgeId === highlightedId);
    const nextIdx =
      curIdx === -1
        ? delta >= 0
          ? 0
          : items.length - 1
        : (curIdx + delta + items.length) % items.length;
    highlightedId = items[nextIdx].cartridgeId;
    return { ok: true, highlightedCart: items[nextIdx] };
  }

  function saveCurrent() {
    if (!insertedCart) {
      return { ok: true, skipped: true, key: null };
    }
    const snap = vm.snapshot();
    if (!snap || !snap.ok || !snap.envelope) {
      return {
        ok: false,
        code: snap?.code || "snapshot_failed",
        reason: snap?.reason || "Failed to snapshot active CHIP-8 cartridge",
      };
    }
    const putRes = saveStore.put(snap.envelope);
    if (!putRes.ok) return putRes;
    return { ok: true, skipped: false, key: putRes.key, envelope: snap.envelope };
  }

  function restoreSave(envelope) {
    if (!insertedCart) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    if (insertedCart.profileId !== activeProfileId) {
      lastError = "profile_mismatch";
      return {
        ok: false,
        code: "profile_mismatch",
        reason: `Active profile '${activeProfileId}' does not match inserted cartridge profile '${insertedCart.profileId}'`,
      };
    }
    const expected = {
      systemId: CHIP8_SYSTEM_ID,
      profileId: activeProfileId,
      sha256: insertedCart.sha256,
      cartId: insertedCart.cartridgeId,
    };
    const check = validateSaveEnvelope(envelope, expected);
    if (!check.ok) {
      lastError = check.code;
      return check;
    }
    const res = vm.restore(check.value);
    if (!res.ok) {
      lastError = res.code;
      return res;
    }
    lastError = null;
    return { ok: true, restored: true, records: res.records ?? null };
  }

  function selectProfile(profileId) {
    const profile = getChip8Profile(profileId);
    if (!profile) {
      return {
        ok: false,
        code: "unknown_profile",
        reason: `Unknown CHIP-8 profile '${String(profileId)}'`,
      };
    }
    // Pause and save cleanly before changing profile selection.
    if (insertedCart) {
      vm.pause();
    }
    const saveRes = insertedCart ? saveCurrent() : { ok: true, skipped: true };
    activeProfileId = profile.id;
    filterState = { ...filterState, profileId: profile.id };
    if (!profile.supported) {
      lastError = "unsupported_profile";
      return {
        ok: false,
        code: "unsupported_profile",
        playable: false,
        profile,
        reason: profile.reason,
        ...(saveRes.ok ? {} : { saveError: saveRes }),
      };
    }
    lastError = null;
    return {
      ok: true,
      playable: true,
      profile,
      ...(saveRes.ok ? {} : { saveError: saveRes }),
    };
  }

  function insertCartridge(rawInsertOpts) {
    const {
      cartridgeId,
      romBytes,
      tickrate = CHIP8_DEFAULT_TICKRATE,
      restoreExistingSave = true,
    } = rawInsertOpts !== null && typeof rawInsertOpts === "object" ? rawInsertOpts : {};
    const profile = getChip8Profile(activeProfileId);
    if (!profile || !profile.supported) {
      lastError = "unsupported_profile";
      return {
        ok: false,
        code: "unsupported_profile",
        reason: profile?.reason ?? `Profile '${activeProfileId}' is unsupported`,
      };
    }
    const entry = catalog.get(cartridgeId);
    if (!entry) {
      lastError = "unknown_cartridge";
      return {
        ok: false,
        code: "unknown_cartridge",
        reason: `Unknown cartridge '${String(cartridgeId)}'`,
      };
    }
    if (entry.profileId !== activeProfileId) {
      lastError = "profile_mismatch";
      return {
        ok: false,
        code: "profile_mismatch",
        reason: `Cartridge '${entry.cartridgeId}' requires profile '${entry.profileId}', active profile is '${activeProfileId}'`,
      };
    }
    if (!(romBytes instanceof Uint8Array)) {
      lastError = "invalid_rom_type";
      return {
        ok: false,
        code: "invalid_rom_type",
        reason: "ROM bytes must be a Uint8Array",
      };
    }
    if (romBytes.byteLength === 0) {
      lastError = "empty_rom";
      return { ok: false, code: "empty_rom", reason: "ROM must not be empty" };
    }
    if (romBytes.byteLength > profile.maxRomBytes) {
      lastError = "rom_too_large";
      return {
        ok: false,
        code: "rom_too_large",
        reason: `ROM is ${romBytes.byteLength} bytes; max ${profile.label} size is ${profile.maxRomBytes}`,
      };
    }
    if (romBytes.byteLength !== entry.sizeBytes) {
      lastError = "size_mismatch";
      return {
        ok: false,
        code: "size_mismatch",
        reason: `ROM length ${romBytes.byteLength} does not match manifest sizeBytes ${entry.sizeBytes}`,
      };
    }
    const digest = sha256Hex(romBytes);
    if (digest !== entry.sha256) {
      lastError = "digest_mismatch";
      return {
        ok: false,
        code: "digest_mismatch",
        reason: `ROM SHA-256 '${digest}' does not match manifest '${entry.sha256}'`,
      };
    }

    // Validate with adapter BEFORE touching current cartridge or save store.
    const val = vm.validate(romBytes, {
      profileId: entry.profileId,
      expectedSha256: entry.sha256,
    });
    if (!val.ok) {
      lastError = val.code;
      return val;
    }

    // Pause and checkpoint previous cart under its own isolated key before swapping.
    if (insertedCart) {
      vm.pause();
    }
    const saveRes = insertedCart ? saveCurrent() : { ok: true, skipped: true };

    const loadRes = vm.load(romBytes, {
      cartId: entry.cartridgeId,
      profileId: entry.profileId,
      expectedSha256: entry.sha256,
      tickrate,
    });
    if (!loadRes.ok) {
      lastError = loadRes.code;
      return loadRes;
    }

    insertedCart = entry;
    highlightedId = entry.cartridgeId;
    lastError = null;

    let restored = false;
    if (restoreExistingSave) {
      const existing = saveStore.get(CHIP8_SYSTEM_ID, entry.profileId, entry.sha256);
      if (existing) {
        const rr = vm.restore(existing);
        restored = Boolean(rr && rr.ok);
      }
    }

    return {
      ok: true,
      cartridge: entry,
      saveKey: buildSaveKey(CHIP8_SYSTEM_ID, entry.profileId, entry.sha256),
      restored,
      deepLink: buildChip8DeepLink(entry),
      ...(saveRes.ok ? {} : { saveError: saveRes }),
    };
  }

  function playCartridge(opts) {
    const ins = insertCartridge(opts);
    if (!ins.ok) return ins;
    const res = resume();
    if (!res.ok) return res;
    return { ...ins, running: true };
  }

  function resolveDeepLink(pathname, search = "") {
    const parsed = parseConsoleRoute(pathname, search);
    if (!parsed.ok) {
      return { ok: false, code: "invalid_route", reason: parsed.reason };
    }
    const { kind, systemId, slug, sha256Prefix } = parsed.value;
    if (!getChip8Profile(systemId) || kind !== "cart" || !slug) {
      return {
        ok: false,
        code: "invalid_route",
        reason: "Expected /try/system/<chip8|superchip|xochip>/cart/<slug>/?sha256=<prefix>",
      };
    }
    if (!sha256Prefix) {
      return {
        ok: false,
        code: "missing_digest_prefix",
        reason: "Cartridge deep link must pin a sha256 prefix",
      };
    }
    const slugMatches = catalog
      .list()
      .filter((e) => e.systemId === systemId && extractCartridgeSlug(e.cartridgeId) === slug);
    if (slugMatches.length === 0) {
      return { ok: false, code: "not_found", reason: `No cartridge found for slug '${slug}'` };
    }
    const matches = slugMatches.filter((e) => e.sha256.startsWith(sha256Prefix));
    if (matches.length === 0) {
      return {
        ok: false,
        code: "digest_mismatch",
        reason: `Digest prefix '${sha256Prefix}' does not match cartridge '${slug}'`,
      };
    }
    if (matches.length > 1) {
      return {
        ok: false,
        code: "ambiguous_digest",
        reason: `Digest prefix '${sha256Prefix}' matches ${matches.length} cartridges`,
      };
    }
    return {
      ok: true,
      cartridge: matches[0],
      deepLink: buildChip8DeepLink(matches[0]),
    };
  }

  function resume() {
    const profile = getChip8Profile(activeProfileId);
    if (!profile || !profile.supported) {
      lastError = "unsupported_profile";
      return {
        ok: false,
        code: "unsupported_profile",
        reason: profile?.reason ?? `Profile '${activeProfileId}' is unsupported`,
      };
    }
    if (!insertedCart) {
      lastError = "no_cartridge";
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    if (insertedCart.profileId !== activeProfileId) {
      lastError = "profile_mismatch";
      return {
        ok: false,
        code: "profile_mismatch",
        reason: `Cannot resume '${insertedCart.cartridgeId}' (${insertedCart.profileId}) while active profile is '${activeProfileId}'`,
      };
    }
    const res = vm.resume();
    lastError = res.ok ? null : res.code;
    return res;
  }

  function pause() {
    const res = vm.pause();
    return res;
  }

  function step(count = 1) {
    if (!insertedCart) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    return vm.step(count);
  }

  function tickTimer(count = 1) {
    if (!insertedCart) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    return vm.tickTimer(count);
  }

  function runFrame(opts = {}) {
    if (!insertedCart) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    const profile = getChip8Profile(activeProfileId);
    if (!profile || !profile.supported) {
      return {
        ok: false,
        code: "unsupported_profile",
        reason: profile?.reason ?? `Profile '${activeProfileId}' is unsupported`,
      };
    }
    if (insertedCart.profileId !== activeProfileId) {
      lastError = "profile_mismatch";
      return {
        ok: false,
        code: "profile_mismatch",
        reason: `Cannot run '${insertedCart.cartridgeId}' (${insertedCart.profileId}) while active profile is '${activeProfileId}'`,
      };
    }
    return vm.runFrame(opts);
  }

  function resetSameRom() {
    if (!insertedCart) {
      return { ok: false, code: "no_cartridge", reason: "No cartridge inserted" };
    }
    lastError = null;
    return vm.resetSameRom();
  }

  function eject() {
    vm.pause();
    const saveRes = insertedCart ? saveCurrent() : { ok: true, skipped: true };
    vm.eject();
    insertedCart = null;
    lastError = null;
    return {
      ok: true,
      ejected: true,
      ...(saveRes.ok ? {} : { saveError: saveRes }),
    };
  }

  function getConsoleState() {
    const profile = getChip8Profile(activeProfileId) ?? CHIP8_PROFILES[0];
    const diag = vm.getDiagnostics();
    const rec = typeof vm.getRecords === "function" ? vm.getRecords() : null;
    const highlightedCart = highlightedId ? catalog.get(highlightedId) : null;
    const hasSave = insertedCart
      ? saveStore.has(CHIP8_SYSTEM_ID, insertedCart.profileId, insertedCart.sha256)
      : false;
    const running = Boolean(insertedCart && !diag.paused && !diag.halted && profile.supported);
    return deepFreeze({
      systemId: CHIP8_SYSTEM_ID,
      profileId: activeProfileId,
      profileSupported: profile.supported,
      profileReason: profile.reason,
      supportedProfiles: CHIP8_PROFILES,
      highlightedCart,
      insertedCart,
      running,
      paused: Boolean(diag.paused),
      halted: Boolean(diag.halted),
      error: lastError ?? diag.lastErrorCode ?? null,
      pc: diag.pc,
      cycles: diag.cycles,
      dt: typeof rec?.dt === "number" ? rec.dt : diag.timers,
      st: typeof rec?.st === "number" ? rec.st : 0,
      sp: typeof rec?.sp === "number" ? rec.sp : 0,
      hasSave,
      deepLink: insertedCart ? buildChip8DeepLink(insertedCart) : null,
      vmRecords: rec,
    });
  }

  return Object.freeze({
    catalog,
    adapter: vm,
    saveStore,
    browse,
    highlight,
    highlightNext: () => moveHighlight(1),
    highlightPrevious: () => moveHighlight(-1),
    insertCartridge,
    playCartridge,
    resolveDeepLink,
    buildDeepLink: buildChip8DeepLink,
    selectProfile,
    run: resume,
    resume,
    pause,
    stop: pause,
    step,
    tickTimer,
    runFrame,
    resetSameRom,
    eject,
    saveCurrent,
    restoreSave,
    getConsoleState,
    validateManifestEntry: validateChip8ManifestEntry,
  });
}
